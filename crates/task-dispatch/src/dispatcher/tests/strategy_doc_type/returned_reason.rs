//! 再現（task 01M9Z1XY8X1MKDSJEQMCE2E082 の unit retry-reason）: ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-16
//! （pivot-fix8）D2 の試験（接頭辞 `returned_reason_next_run_`）。実 LLM の C11 new の 8 回目の s2 では、文書の task の書き手の
//! 最初の 3 本の run の prompt が同じ長さで、文書の検査で返した理由を含まなかった（理由は run の `WorkerFinished.outcome` の文に
//! だけ残り、prompt に入る経路が無い）。書き手は同じ誤りの v2 を出し直した。
//!
//! 作りは親 module と同じ（木を有効にした dispatcher、承認済みの v1、v2 を書く文書の task）。worker の run は親の [`V2Writer`]
//! が書き、[`Recorder`] が各 run の prompt（claude-code・codex・pi・acp の全 harness が通る `claude_code::build_prompt`）を残す。
//! 1 本目の run は型に合わない v2（`rejected_by` が文字列）を書き、承認の要求の options から approve・reject を外す（1 回の検査が
//! 違反 2 件〈型の誤りと options の誤り〉を返す）。2 本目の run は正しい v2 を書く。試験はどの決定にも答えない。LLM・外部の通信は
//! 使わない。
use super::*;
use crate::dispatcher::tests::tree::{leaf, stage, v3_plan};

/// 前回の run が返された理由の節の見出し（`task_worker::claude_code` の prompt）。
const HEADING: &str = "## 前回の run が返された理由";

/// 親の [`V2Writer`] の run の前に prompt を残し、1 本目の書き手の run の承認の要求の options から approve・reject を外す worker。
struct Recorder {
    inner: V2Writer,
    /// planner でない run の (run id, prompt)。
    prompts: StdMutex<Vec<(String, String)>>,
}

#[async_trait]
impl WorkerAdapter for Recorder {
    fn id(&self) -> &str {
        self.inner.id()
    }
    async fn run(
        &self,
        req: RunRequest,
        run_id: &str,
        limits: RunLimits,
        sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        let planner = req.context.execution_planner.is_some();
        let first = !planner && self.inner.written.lock().unwrap().is_empty();
        if !planner {
            let prompt = task_worker::claude_code::build_prompt(
                &req.task,
                &req.context,
                run_id,
                "artifacts",
            );
            self.prompts
                .lock()
                .unwrap()
                .push((run_id.to_string(), prompt));
        }
        let path = req.artifacts_dir.join("result.json");
        let outcome = self.inner.run(req, run_id, limits, sink).await?;
        if first {
            let text = std::fs::read_to_string(&path).unwrap();
            let mut result: Value = serde_json::from_str(&text).unwrap();
            result["decisions"][0]["options"] = json!([
                {"key": "yes", "label": "v2 を承認して B を実行する"},
                {"key": "no", "label": "v2 を却下して書き直させる"}
            ]);
            result["decisions"][0]["recommended"] = json!("yes");
            std::fs::write(&path, result.to_string()).unwrap();
        }
        Ok(outcome)
    }
}

/// `setup` の文書の task で、1 本目の run が型に合わない v2、2 本目の run が正しい v2 を書くまで回す（`plan` は文書の task が木の
/// root のときの planner の計画）。(setup, v2 を書いた (run, bytes), planner でない run の (run, prompt)) を返す。
async fn run_recorded(
    setup: Setup,
    plan: Option<String>,
) -> (Setup, Vec<(String, Vec<u8>)>, Vec<(String, String)>) {
    let adapter = Arc::new(Recorder {
        inner: V2Writer {
            plan,
            templates: vec![
                strategy_v2(&setup, "", RejectedBy::String),
                strategy_v2(&setup, "", RejectedBy::List),
            ],
            written: StdMutex::new(Vec::new()),
        },
        prompts: StdMutex::new(Vec::new()),
    });
    let mut d = tree_dispatcher(&setup.store, adapter.clone());
    assert!(d.config.execution.limits.tree.enabled);
    run_until_quiet(&mut d, &setup.store).await;
    d.abort_all_runs();
    let written = adapter.inner.written.lock().unwrap().clone();
    let prompts = adapter.prompts.lock().unwrap().clone();
    (setup, written, prompts)
}

/// 1 本目の run が返され（outcome に返した理由と違反 2 件）、その次の run（2 本目）の prompt に「前回の run が返された理由」の節が
/// あり、違反 2 件がその節に載る。1 本目の run の prompt にはその節が無い。
fn assert_reason_reaches_next_run(
    setup: &Setup,
    written: &[(String, Vec<u8>)],
    prompts: &[(String, String)],
) {
    let runs: Vec<&str> = prompts.iter().map(|(r, _)| r.as_str()).collect();
    assert_eq!(written.len(), 2, "two writer runs; prompts of {runs:?}");
    let prompt_of = |run: &str| {
        (prompts.iter().find(|(r, _)| r == run))
            .map(|(_, p)| p.clone())
            .unwrap_or_else(|| panic!("no prompt for {run}; {runs:?}"))
    };
    let (bad_run, _) = &written[0];
    let (good_run, _) = &written[1];
    let options = format!(
        "{} と {} の両方が要る",
        strategy::APPROVE_OPTION,
        strategy::REJECT_OPTION
    );
    // 前提: 1 本目の run は文書の検査で返され、outcome の文に返した理由と違反 2 件がある。
    let events = setup.store.events_for(setup.v2_task.id).unwrap();
    let outcome = (events.iter())
        .find_map(|(_, e)| match e {
            Event::WorkerFinished {
                run_id, outcome, ..
            } if run_id == bad_run => Some(outcome.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no WorkerFinished for {bad_run}"));
    assert!(
        outcome.contains(task_core::decision::RETURNED_PREFIX)
            && outcome.contains(NOT_A_SEQUENCE)
            && outcome.contains(&options),
        "{outcome}"
    );
    assert!(
        !prompt_of(bad_run).contains(HEADING),
        "the first run has no previous run"
    );
    let next = prompt_of(good_run);
    let section = next
        .split_once(HEADING)
        .map(|(_, rest)| rest.split("\n## ").next().unwrap_or_default())
        .unwrap_or_else(|| panic!("the next run's prompt has no {HEADING:?}:\n{next}"));
    assert!(section.contains(NOT_A_SEQUENCE), "{section}");
    assert!(section.contains(&options), "{section}");
}

/// 不変条件: atomic の文書の task（計画の無い Execute の非対話の task。`run_settlement::settle_task_run_decisions` の経路）で、文書の
/// 検査で返された run の次の run の prompt に、返した理由（1 回の検査が返した違反の全部）が載る。
///
/// 既存の試験で検出できない理由: `strategy_rewrite_approve_` の試験は retry の回数・task の状態・決定の行・上限の問いの文だけを見て、
/// 次の run の prompt を見ない。`work_unit_check_failures` の試験は WU の check の不合格（`WorkUnitChecksFailed`）だけを次の run に
/// 渡すことを見て、atomic の run にも、文書の検査で返した理由（outcome の文）にも触れない。
#[tokio::test]
async fn returned_reason_next_run_atomic_prompt_carries_all_violations() {
    let (setup, written, prompts) = run_recorded(setup(), None).await;
    assert!(setup.v2_task.tree.is_none());
    assert_reason_reaches_next_run(&setup, &written, &prompts);
}

/// 不変条件: 木の root の文書の task の leaf（WU）の run（`run_settlement::return_to_writer` の経路）で、文書の検査で返された run の
/// 次の run（同じ leaf の retry）の prompt に、返した理由（違反の全部）が載る。
///
/// 既存の試験で検出できない理由: `strategy_rewrite_approve_leaf_` の試験は WU の retry の数え・決定の行・木が最終レビューに進まない
/// ことだけを見て、次の run の prompt を見ない。WU の前回の run の節（ADR-0079 付記 R7-5 D3）は `WorkUnitChecksFailed` だけを読み、
/// check が通って返された run には何も出さなかった。
#[tokio::test]
async fn returned_reason_next_run_leaf_prompt_carries_all_violations() {
    let setup = setup_with(compound_task);
    let plan = v3_plan(vec![stage("s1", false)], vec![leaf("doc", "s1", &[])]);
    let (setup, written, prompts) = run_recorded(setup, Some(plan)).await;
    assert_reason_reaches_next_run(&setup, &written, &prompts);
}
