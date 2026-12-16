//! pivot-fix7 の再現（unit repro-question）。実 LLM の C11 new の 7 回目（2026-12-15）の試行 1 で、strategy-replan の v2 を
//! 書く task の worker が `result.json` の `decisions` で `strategy-approve-v2` を出した。v2 は記録済みで型も合っていたが、
//! 問いは「戦略 c11-pilot の v2（strategy/c11-pilot/v2.json、sha256:<64hex>）を承認するか。…」で、name と sha256 の間が
//! `、` だった（[`strategy::approval_question`] は `strategy/<id>/v<n>.json（sha256:<64hex>）`）。[`strategy::approval_subject`]
//! は name と sha256 を 1 回ずつ探すだけなのでこの問いを通し、決定は worker の問いのまま開いた。driver の代役の
//! `APPROVAL_SUBJECT`（`scripts/dev/long-horizon-pilot/driver.py`）は `v<n>.json（sha256:` の並びを求めるので当たらず、
//! op strategy_v2_unanswered（question_names_no_v2_document）のまま上限まで待った。
//!
//! 作りは親 module と同じ（木を有効にした dispatcher、承認済みの v1、v2 を書く文書の task）。worker の run は親の
//! [`V2Writer`] がそのまま書き、[`Edit`] が `result.json` の決定の要求だけを書き換える。LLM・外部の通信は使わない。
//! driver の正規表現は `driver.py` の `APPROVAL_SUBJECT` の行を読み、その行を `python3 -I` で実行して当てる（写さない）。
use super::*;

/// 7 回目の試行 1 の worker の問いの形（raw `ops/eb0e3c7b6e54e246.json` の op strategy_v2_unanswered の `question`。
/// root の id だけを除いた）。
fn trial7_question(sha: &str) -> String {
    format!(
        "戦略 {SID} の v2（{}、sha256:{sha}）を承認するか。{A} は root の計測（value 320、threshold 8）で反証済みで、\
         v2 は「chunk を少数の file にまとめて fsync を減らす」候補に切り替える。決めないと o1 の次の実行が止まる。",
        strategy::artifact_name(SID, 2)
    )
}

/// 親の [`V2Writer`] の run の後に、`result.json` の最初の決定の要求を `edit` で書き換える worker。
struct Edit {
    inner: V2Writer,
    edit: fn(&mut Value),
}

#[async_trait]
impl WorkerAdapter for Edit {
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
        let path = req.artifacts_dir.join("result.json");
        let outcome = self.inner.run(req, run_id, limits, sink).await?;
        if let Ok(text) = std::fs::read_to_string(&path) {
            let mut result: Value = serde_json::from_str(&text).unwrap();
            if let Some(ask) = result["decisions"].get_mut(0) {
                (self.edit)(ask);
            }
            std::fs::write(&path, result.to_string()).unwrap();
        }
        Ok(outcome)
    }
}

/// 問いを 7 回目の試行 1 の形にする（sha256 は親が書いた `approval_question` から取る）。
fn as_trial7(ask: &mut Value) {
    let subject = strategy::approval_subject(ask["question"].as_str().unwrap()).unwrap();
    ask["question"] = json!(trial7_question(&subject.sha256));
}

/// options の key から approve・reject を外す（label と問いは変えない）。
fn without_approve_reject(ask: &mut Value) {
    ask["options"] = json!([
        {"key": "yes", "label": "v2 を承認して B を実行する"},
        {"key": "no", "label": "v2 を却下して書き直させる"}
    ]);
    ask["recommended"] = json!("yes");
}

/// v2 を書く文書の task の worker の run を 1 本走らせ（要求は `edit` で書き換える）、落ち着くまで回す。
/// (setup, v2 を書いた run, v2 の bytes) を返す。
async fn run_edited(edit: fn(&mut Value)) -> (Setup, String, Vec<u8>) {
    let setup = setup();
    let adapter = Arc::new(Edit {
        inner: V2Writer {
            plan: None,
            templates: vec![strategy_v2(&setup, "", RejectedBy::List)],
            written: StdMutex::new(Vec::new()),
        },
        edit,
    });
    let mut d = tree_dispatcher(&setup.store, adapter.clone());
    assert!(d.config.execution.limits.tree.enabled);
    run_until_quiet(&mut d, &setup.store).await;
    d.abort_all_runs();
    let written = adapter.inner.written.lock().unwrap().clone();
    assert_eq!(written.len(), 1, "the v2 writer wrote v2 once");
    let (run_id, bytes) = written.into_iter().next().unwrap();
    (setup, run_id, bytes)
}

/// driver.py の `APPROVAL_SUBJECT` を `question` に当てた (name, 版, sha256)。当たらなければ `None`。
/// driver.py の `APPROVAL_SUBJECT = re.compile(...)` の行をそのまま `python3 -I` で実行する。
fn driver_approval_subject(question: &str) -> Option<(String, String, String)> {
    let driver = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/dev/long-horizon-pilot/driver.py");
    let text = std::fs::read_to_string(&driver).unwrap();
    let line = text
        .lines()
        .find(|l| l.starts_with("APPROVAL_SUBJECT = re.compile("))
        .expect("driver.py defines APPROVAL_SUBJECT on one line");
    let script = format!(
        "import re, sys\n{line}\nm = APPROVAL_SUBJECT.search(sys.argv[1])\n\
         print('none' if m is None else '\\t'.join((m.group(1), m.group(2), m.group(3))))\n"
    );
    let out = std::process::Command::new("python3")
        .arg("-I")
        .arg("-c")
        .arg(script)
        .arg(question)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "python3: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let mut parts = stdout.trim_end().split('\t').map(str::to_owned);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(name), Some(version), Some(sha)) => Some((name, version, sha)),
        _ => None,
    }
}

/// 不変条件: worker が記録済みの型の合う v2 を成果物にし、7 回目の試行 1 と同じ形の問い（name と sha256 の間が `、`）で
/// `strategy-approve-v2` を出したとき、開く決定の問いは検証した文書の id・版・sha256 から組み立てた
/// [`strategy::approval_question`] と一致し、driver の `APPROVAL_SUBJECT` に当たる（代役が答えられる形で開く）。
/// worker の元の問いは消さず、その run の `WorkerProgress` の event に残る。
///
/// 既存の試験で検出できない理由: 親の試験（`strategy_doc_type_valid_v2_still_makes_approval_decision` ほか）と
/// `v2_question_` の試験は、worker の問いを最初から `approval_question` で書く。`approval_subject` を通るが
/// `approval_question` の形でない問いを worker が出す経路を通す試験は無く、driver の正規表現と照らす試験も無い
/// （7 回目の実 LLM の試行で初めて出た）。
#[tokio::test]
async fn worker_approval_question_trial7_form_opens_as_approval_question() {
    let (setup, run_id, bytes) = run_edited(as_trial7).await;
    let sha = doc_sha256(&bytes);
    let original = trial7_question(&sha);

    // 前提: 文書は型が合い（gate の照合の違反 0）、7 回目の問いは approval_subject を通り、APPROVAL_SUBJECT には当たらない。
    let violations = gate_violations(&setup, &run_id, &bytes);
    assert!(violations.is_empty(), "{violations:?}");
    assert_eq!(
        strategy::approval_subject(&original),
        Some(strategy::ApprovalSubject {
            strategy_id: SID.into(),
            version: 2,
            sha256: sha.clone(),
        })
    );
    assert_eq!(driver_approval_subject(&original), None, "{original}");

    let key = strategy::approval_decision_key(2);
    let rows = rows_with_key(&setup, &key);
    assert_eq!(rows.len(), 1, "{rows:?}");
    let row = &rows[0];
    assert_eq!(row.status, task_core::DecisionStatus::Open);
    assert_eq!(row.request.raised_by.origin, DecisionOrigin::Worker);
    assert_eq!(
        row.request.raised_by.run_id.as_deref(),
        Some(run_id.as_str())
    );
    let expected = strategy::approval_question(SID, 2, &sha);
    assert_eq!(
        row.request.question, expected,
        "the approval decision must open with approval_question built from the verified document"
    );
    assert_eq!(
        driver_approval_subject(&row.request.question),
        Some((strategy::artifact_name(SID, 2), "2".into(), sha.clone())),
        "the stand-in's APPROVAL_SUBJECT must match the opened question"
    );
    let kept = setup
        .store
        .events_for(setup.v2_task.id)
        .unwrap()
        .into_iter()
        .any(|(_, e)| {
            matches!(&e, Event::WorkerProgress { run_id: r, msg, .. }
                if *r == run_id && msg.contains(&original))
        });
    assert!(
        kept,
        "the worker's original question stays in the run's WorkerProgress event"
    );
}

/// 不変条件: 開いた `strategy-approve-v<n>` の決定の options は [`strategy::APPROVE_OPTION`] と
/// [`strategy::REJECT_OPTION`] を持つ（人の承認の照合は最後の回答が approve であることを求め、driver の代役も approve で
/// 答える）。持たない要求は承認の決定として開かない（付記 pivot-fix7 D1: 書き手に返す）。
///
/// 既存の試験で検出できない理由: worker の要求の形の検査（`validate_shape`）は options の数・key の形・recommended が
/// options にあることだけを見る。文書の検査（`strategy_approval_check`）は問いと文書を照らし、options を見ない。
/// 承認の key の要求に approve・reject の無い options を書く試験は無い。
#[tokio::test]
async fn worker_approval_question_options_without_approve_reject_do_not_open() {
    let (setup, run_id, _) = run_edited(without_approve_reject).await;
    let key = strategy::approval_decision_key(2);
    for row in rows_with_key(&setup, &key) {
        let keys: Vec<&str> = row.request.options.iter().map(|o| o.key.as_str()).collect();
        assert!(
            keys.contains(&strategy::APPROVE_OPTION) && keys.contains(&strategy::REJECT_OPTION),
            "run {run_id} opened {key} with options {keys:?}"
        );
    }
}
