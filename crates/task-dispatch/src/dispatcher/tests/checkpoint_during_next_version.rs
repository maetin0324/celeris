//! ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-16（pivot-fix8）D3 の再現（unit checkpoint-hold、接頭辞
//! `checkpoint_during_next_version_`）。
//!
//! 実 LLM の C11 new の 8 回目の s2 は、規則 9b（`pc/review-failed/strategy-replan`）が次の版の文書 task を失敗した root の
//! 子に頼んだ後、その v2.json が旧 root の subtree の文書として読めた時点で旧 root の途中評価の trigger（`refute` と推定。調査は
//! 進捗 `pivot-fix8/adr.md` の (d)）が due になり、規則 6b が 9b の待ちより先に `pc/checkpoint/evaluate` を出し、評価の写し
//! （規則 1d の `pc/checkpoint/act`）が escalate になって phase が blocked になった。D3 は、review 不合格で終わり 9b が
//! `strategy_next:<root>` の replan を出した root を、trigger の種類によらず規則 6b の評価に出さないと決めた。
//!
//! この試験は [`Pilot`]（一時 DB・本物の dispatcher の controller の tick・control-ts の本物の TS bundle・仮想時刻）と
//! `strategy_pivot` の helper で s2 と同じ trigger を作る: v1 の root を決定的 check の不合格で failed にし、9b の replan の後に
//! 台本の CoS が v2 の文書 task を root の子に起票し、その run が A を反証する v2.json（serde で読める文書）を書く。LLM は 0。
//! 本番の DB・config・daemon に触れない。
//!
//! 守る不変条件（付記 pivot-fix8 D3）:
//! 1. v2 の文書 task が終端でない間、v2 の反証の証拠で旧 root に `refute:<strategy>:v2:<証拠>` が立っても controller は評価も
//!    escalate も出さず、phase は blocked にならない（判断は 9b の待ちだけ）。直す前の bundle ではこの手順で規則 6b が
//!    その trigger の `pc/checkpoint/evaluate` を出す（落ちたときの出力に評価の行動を残す）。
//! 2. 文書 task の run が開く `strategy-approve-v2` は driver の代役の照合 `APPROVAL_SUBJECT`（driver.py の行をそのまま
//!    import する。写しを置かない）に当たる形で、開いている間・答えた後・Critic の合格の後も旧 root は評価に出ず、phase は
//!    blocked にならない。承認済みの v2 で試行 2 の root を起票する。
//! 3. 次の版が無いとき（replan を出していない root）の途中評価の評価・replan・escalate は変わらない: control-ts の
//!    `checkpoint_during_next_version_absent_keeps_evaluate_replan_and_escalate` と、9b の前の評価を見る既存の
//!    `parent_checkpoint`・`project_controller` の試験が確かめる。
//!
//! 既存の試験で検出できない理由: `goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate` は
//! v2 の文書 task を承認と Critic まで一度に進めてから tick するので、文書 task の間に旧 root に due が立つ組み合わせを持たず、
//! その後の旧 root の評価を期待値にしていた（D3 で契約が変わったので同じ変更で直した）。control-ts の 9b の試験は checkpoint の
//! due を空にしている。

use super::*;

/// driver の代役の照合 `APPROVAL_SUBJECT`（`scripts/dev/long-horizon-pilot/driver.py` の行をそのまま import する）で
/// `question` を照らし、当たれば groups（文書の name・版・sha256）を返す。
fn driver_approval_subject(question: &str) -> Option<Vec<String>> {
    use std::io::Write as _;
    let dir = repo_root().join("scripts/dev/long-horizon-pilot");
    let mut child = std::process::Command::new("python3")
        .args([
            "-I",
            "-c",
            "import json, sys\n\
             sys.path.insert(0, sys.argv[1])\n\
             from driver import APPROVAL_SUBJECT\n\
             m = APPROVAL_SUBJECT.search(sys.stdin.read())\n\
             print(json.dumps(list(m.groups()) if m else None))",
        ])
        .arg(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run python3 to import driver.APPROVAL_SUBJECT");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(question.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "import driver.APPROVAL_SUBJECT failed ({}): {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// 判断の規則の列に旧 root の評価・評価の写し・escalate が無いことを確かめる。
fn assert_no_checkpoint_or_escalate(what: &str, rows: &[(String, String, Value)]) {
    let bad: Vec<&String> = rows
        .iter()
        .filter(|(_, r, v)| r.starts_with("pc/checkpoint/") || action_of(v, "escalate").is_some())
        .map(|(_, r, _)| r)
        .collect();
    let rules: Vec<&String> = rows.iter().map(|(_, r, _)| r).collect();
    // 落ちたとき、評価の行動（root と trigger。s2 と同じ `refute:<strategy>:v2:<証拠>` か）を出力に残す。
    let evaluated: Vec<&Value> = rows
        .iter()
        .filter(|(_, r, _)| r == "pc/checkpoint/evaluate")
        .map(|(_, _, v)| &v["proposal"]["action"])
        .collect();
    assert!(
        bad.is_empty(),
        "{what}: the failed root is not evaluated and nothing escalates: {rules:?} evaluate: {evaluated:?}"
    );
}

#[tokio::test]
async fn checkpoint_during_next_version_failed_root_is_not_evaluated_and_approval_reaches_the_stand_in()
 {
    let test = "checkpoint_during_next_version_failed_root_is_not_evaluated_and_approval_reaches_the_stand_in";
    let _bundle = super::strategy_next::bundle_dir_for_this_process();
    let input = exp_b_group("unmet-a9-c08");
    let outcome = input.outcomes[0].0.clone();
    let mut p = Pilot::e2e_checked(test, &input).expect("the TS bundle dir is set");

    // 1. 承認済みの v1（selected A）と試行 1 の root。本物の review で決定的 check が落ちて failed。9b が次の版を頼む。
    let s1 = p.approved_v1().await;
    p.run_until(p.secs() + HOUR);
    let roots = p.controller_roots(s1.doc.id);
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    let root = roots[0].clone();
    p.fail_by_review(&root).await;
    p.external(&format!("failed-{}", root.id));
    let before = p.decisions().len();
    p.run_until(p.secs() + HOUR);
    let asked: Vec<String> = p
        .decisions_after(before)
        .into_iter()
        .map(|(_, r, _)| r)
        .collect();
    assert!(
        asked
            .iter()
            .any(|r| r == "pc/review-failed/strategy-replan"),
        "{asked:?}"
    );

    // 2. 台本の CoS が v2 の文書 task を root の子に起票し、その run が A を反証する v2.json を書く（文書 task は終端でない）。
    //    s2 と同じ trigger: 旧 root の checkpoint に v2 の反証の証拠の `refute` が立つ（Pilot の snapshot は checkpoints を
    //    組まないので、直す前の bundle で出る評価の行動の trigger で確かめる）。
    let doc = p.strategy_doc_task("戦略 v2 の文書", Some(root.id));
    p.cos_create_child(&root, &doc, "pc/review-failed/strategy-replan");
    let doc = p.store.get(doc.id).unwrap().unwrap();
    assert_eq!(doc.parent_id, Some(root.id));
    let ended = format!("の決定的 check（{REVIEW_CHECK}）が落ちて review で不合格になった");
    let refute_in = Refute {
        ended: &ended,
        label: "v1 の root の final review の決定的 check",
        references: json!([{"kind": "task", "task_id": root.id.to_string()}]),
    };
    let run = "doc-v2-run";
    let v2_json = p.strategy_v2(&s1.v1, run, &root, &refute_in);
    let v2 = p.produce_strategy(&doc, 2, &v2_json, run, Some(&s1.v1));
    assert!(!p.store.get(doc.id).unwrap().unwrap().status.is_terminal());
    let mark = p.decisions().len();
    p.run_until(p.secs() + 6 * HOUR);
    let during_doc = p.decisions_after(mark);
    assert_no_checkpoint_or_escalate("while the document task runs", &during_doc);
    for (_, r, _) in &during_doc {
        assert_eq!(
            r, "pc/review-failed/strategy-replan/waiting",
            "{during_doc:?}"
        );
    }
    assert_ne!(p.phase(), ControllerPhase::Blocked, "{:?}", p.rules());

    // 3. 文書 task の run が `strategy-approve-v2` を開く。問いは driver の代役が答えられる形（APPROVAL_SUBJECT に当たる）。
    let approval = p.open_approval(&v2, 2, run);
    let question = p
        .store
        .events_for(doc.id)
        .unwrap()
        .into_iter()
        .find_map(|(_, e)| match e {
            Event::DecisionRequested { decision } if decision.id == approval => {
                Some(decision.question)
            }
            _ => None,
        })
        .expect("the approval decision is recorded");
    assert_eq!(
        driver_approval_subject(&question),
        Some(vec![v2.name.clone(), "2".into(), v2.sha256.clone()]),
        "the stand-in's pattern matches the approval question: {question}"
    );
    let mark = p.decisions().len();
    p.run_until(p.secs() + 6 * HOUR);
    let while_open = p.decisions_after(mark);
    assert_no_checkpoint_or_escalate("while strategy-approve-v2 is open", &while_open);
    assert_ne!(p.phase(), ControllerPhase::Blocked, "{:?}", p.rules());

    // 4. 人（代役）が approve で答え、Critic が合格して文書 task が done。旧 root は評価に出ず、承認済みの v2（B）で試行 2 の
    //    root を起票する。その後も旧 root の due は残るが評価に出ない。
    p.answer_approval(&approval, 2);
    let answered = p.decisions().len();
    p.run_until(p.secs() + HOUR);
    assert_no_checkpoint_or_escalate("after the answer", &p.decisions_after(answered));
    assert_ne!(p.phase(), ControllerPhase::Blocked, "{:?}", p.rules());
    p.critic_review(&v2, "doc-v2-review").await;
    assert_eq!(p.snapshot_strategy()["version"], 2);
    p.run_until(p.secs() + 12 * HOUR);
    let after_v2 = p.decisions_after(answered);
    assert_no_checkpoint_or_escalate("after the v2 approval", &after_v2);
    let launch = after_v2
        .iter()
        .find(|(_, r, _)| r == "pc/review-failed/strategy-next")
        .and_then(|(_, _, v)| action_of(v, "launch_root").cloned())
        .unwrap_or_else(|| panic!("the controller launches attempt 2 with v2: {after_v2:?}"));
    assert_eq!(launch["root"]["key"], json!(format!("outcome:{outcome}:2")));
    assert_eq!(launch["root"]["refs"], json!([v2.strategy_ref()]));
    assert_eq!(p.controller_roots(s1.doc.id).len(), 2, "{:?}", p.rules());
    assert_ne!(p.phase(), ControllerPhase::Blocked, "{:?}", p.rules());
    // 試行 2 を見守る判断が判断の履歴の窓（64 件）を越えて replan の行が窓の外に出ても、旧 root は評価に出ない。
    p.run_until(p.secs() + 96 * HOUR);
    assert_ne!(p.phase(), ControllerPhase::Blocked, "{:?}", p.rules());
    let all = p.rules();
    assert!(
        !all.iter().any(|r| r.starts_with("pc/checkpoint/")),
        "{all:?}"
    );
}
