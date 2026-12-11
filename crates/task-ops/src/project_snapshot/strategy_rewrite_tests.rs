//! 再現（task 01M9HW5CJNFFKVQNSQNE0C1HJB、unit repro-doc）: ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）
//! D2・D3 の試験（接頭辞 `strategy_rewrite_detail_`・`strategy_rewrite_key_`）。
//!
//! 実 LLM の C11 new の再試行（2026-12-11 05:37Z〜05:52Z、raw `real-llm-pivot-stopped-20261211T0537Z`）で、文書 task の worker は
//! v2 `strategy/<id>/v2.json` を 5 回書き、5 回とも [`strategy_approval_check`] ではねられた。1 回目の理由は serde の文
//! 「invalid type: string "…", expected a sequence」だけで、欄の path が空、期待する型と正しい例が無かった（D2）。4・5 回目は、
//! 同じ task が先に出した型に合わない v2 の `ArtifactProduced` が idempotency の key を占め、`strategy_idempotency_conflict` に
//! なった（D3）。
//!
//! 文書は付記 pivot-fix4 の raw と同じ作り: 人が承認した v1（候補 A `cut-min-edges` が selected）を `supersedes` で指す v2 が、
//! A を反証の証拠 [`REFUTE`] で却下し（`rejected_by` は文字列か並び）、B `continue-pilots` を selected にする。成果物は
//! [`World::produce`]（run `r`）で記録し、`actor.id` も `r` にする。参照は store で引ける v1 の task にする。LLM・外部の通信は
//! 使わない。

use serde_json::{Value, json};
use task_core::decision::{CostOfReversal, DecisionOption, DecisionSpec};
use task_core::strategy;

use super::checkpoint_tests::roots;
use super::strategy_tests::{SID, World};
use super::*;

/// v1 の selected（v2 で反証して却下する）。baseline の `candidates[0]`。
const A: &str = "cut-min-edges";
/// v2 の selected。baseline の `candidates[1]`。
const B: &str = "continue-pilots";
/// v2 の A の反証の証拠の id（raw の 1 回目の v2 が `rejected_by` に文字列で書いた値）。
const REFUTE: &str = "ev-root-write-size-refute";
/// [`World::produce`] が `ArtifactProduced` に書く run（文書の `actor.id`）。
const RUN: &str = "r";

/// v2 の候補 A の `rejected_by` の書き方。
#[derive(Clone, Copy)]
enum RejectedBy {
    /// raw の 1 回目の v2 の形（`"ev-root-write-size-refute"`。型に合わない）。
    String,
    /// `celeris.strategy/1` の形（`["ev-root-write-size-refute"]`）。
    List,
}

/// 承認済みの v1 と、v2 を書く文書の task。
struct Pivot {
    w: World,
    v1_task: Task,
    v1_bytes: Vec<u8>,
    v1_sha: String,
    v2_task: Task,
}

/// 文書の参照を store で引ける `task` にする（baseline の参照は store に無い）。
fn local_refs(doc: &mut Value, task: &Task) {
    let r = json!([{"kind": "task", "task_id": task.id.to_string()}]);
    doc["research_question"]["references"] = r.clone();
    doc["actor"]["id"] = json!(RUN);
    doc["evidence"] = json!([{
        "id": "ev-v1-baseline", "stance": "support", "hypothesis": "h-cycle-edges",
        "statement": "開始時の計測では SCC の単位が 55 だった",
        "observed_at": "2026-12-11T05:00:00Z",
        "source": {"kind": "celeris_task_run", "label": "開始時の計測"},
        "references": r
    }]);
    doc["hypotheses"][0]["evidence"] = json!(["ev-v1-baseline"]);
    doc["hypotheses"][1]["confidence"] = json!("estimated");
    doc["hypotheses"][1]["evidence"] = json!([]);
    for c in doc["candidates"].as_array_mut().expect("candidates") {
        c["selected"] = json!(c["id"] == A);
        c["state"] = json!("open");
    }
}

impl Pivot {
    /// 案件、v1 の文書の task（成果物 v1 と人の承認 `strategy-approve-v1`）、v2 を書く文書の task。
    fn new() -> Self {
        let w = World::new();
        let v1_task = w.task(w.project.id);
        let v1_bytes = w.doc(1, |doc| local_refs(doc, &v1_task));
        let v1_sha = pp::sha256_hex(std::str::from_utf8(&v1_bytes).expect("utf8"));
        w.approved(&v1_task, "D1", 1, |doc| local_refs(doc, &v1_task));
        let v2_task = w.task(w.project.id);
        Self {
            w,
            v1_task,
            v1_bytes,
            v1_sha,
            v2_task,
        }
    }

    /// v1 から作る v2: A を反証 [`REFUTE`] で却下し（`rejected_by` は `shape` の形）、B を selected にする。`note` は
    /// `change_reason` の末尾（同じ版で sha256 だけが違う文書を作る）。
    fn v2(&self, shape: RejectedBy, note: &str) -> Vec<u8> {
        let mut doc: Value = serde_json::from_slice(&self.v1_bytes).expect("v1");
        doc["version"] = json!(2);
        doc["idempotency_key"] = json!(strategy::idempotency_key(SID, 2));
        doc["timestamp"] = json!("2026-12-11T05:45:00Z");
        doc["supersedes"] = json!({
            "task_id": self.v1_task.id.to_string(),
            "name": strategy::artifact_name(SID, 1),
            "sha256": self.v1_sha,
        });
        doc["change_reason"] = json!(format!(
            "v1 の root は未達。A（{A}）を反証 {REFUTE} で却下し、B（{B}）を選ぶ。{note}"
        ));
        doc["evidence"]
            .as_array_mut()
            .expect("evidence")
            .push(json!({
                "id": REFUTE, "stance": "refute", "hypothesis": "h-cycle-edges",
                "statement": "A を実行した root は閾値を満たさなかった",
                "observed_at": "2026-12-11T05:40:00Z",
                "source": {"kind": "celeris_task_run", "label": "v1 の root の計測"},
                "references": [{"kind": "task", "task_id": self.v1_task.id.to_string()}]
            }));
        doc["hypotheses"][0]["confidence"] = json!("contradicted");
        doc["hypotheses"][0]["evidence"] = json!(["ev-v1-baseline", REFUTE]);
        for c in doc["candidates"].as_array_mut().expect("candidates") {
            if c["id"] == A {
                c["selected"] = json!(false);
                c["state"] = json!("rejected");
                c["rejected_by"] = match shape {
                    RejectedBy::String => json!(REFUTE),
                    RejectedBy::List => json!([REFUTE]),
                };
            } else {
                c["selected"] = json!(true);
            }
        }
        serde_json::to_vec_pretty(&doc).expect("v2")
    }

    /// v2 の文書の task が `bytes` を成果物 `strategy/<SID>/v2.json` に記録する。sha256 を返す。
    fn produce_v2(&self, bytes: &[u8]) -> String {
        self.w.produce(&self.v2_task, 2, bytes)
    }

    /// worker の `result.json` の `strategy-approve-v2`（問いは `sha256` の文書）を、dispatcher と同じ
    /// [`strategy_approval_check`] に掛ける。
    fn check(&self, sha256: &str) -> Result<(), String> {
        let opt = |key: &str| DecisionOption {
            key: key.into(),
            label: key.into(),
            consequence: None,
        };
        let spec = DecisionSpec {
            key: strategy::approval_decision_key(2),
            question: strategy::approval_question(SID, 2, sha256),
            options: vec![opt(strategy::APPROVE_OPTION), opt(strategy::REJECT_OPTION)],
            recommended: strategy::APPROVE_OPTION.into(),
            cost_of_reversal: CostOfReversal::High,
            cost_note: None,
            needed_before: vec!["self".into()],
        };
        let roots = roots(self.w.dir.path());
        let kb = self.w.dir.path().join("kb");
        let mut verify = strategy_approval_check(&self.w.store, &roots, &kb, &self.v2_task);
        verify(&spec)
    }
}

/// 拒否の文の空白を除いたもの（例の JSON の書き方 `"rejected_by": [` と `"rejected_by":[` を同じに見る）。
fn squeeze(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// 対照（今も通る）: `rejected_by` が並びの v2 を 1 つだけ出した task の承認の要求は [`strategy_approval_check`] を通る。
/// 下の 3 つの試験の文書の作り（鎖・参照・`actor.id`）が、型の 1 か所と sha256 のほかは正しいことを固定する。
///
/// 守る不変条件: 型に合う v2 の承認の要求は受け付けられる（D2・D3 の直しが正しい文書まで弾かない）。
/// 既存の試験で検出できない理由: task-ops には [`strategy_approval_check`] を store・workspace の成果物から通す試験が無い
/// （dispatcher の `strategy_doc_type` は決定の行だけを見る）。
#[test]
fn strategy_rewrite_detail_valid_v2_passes_the_approval_check() {
    let p = Pivot::new();
    let sha = p.produce_v2(&p.v2(RejectedBy::List, ""));
    assert_eq!(p.check(&sha), Ok(()));
}

/// D2: `candidates` の要素の `rejected_by` を文字列で書いた v2 の承認の要求を [`strategy_approval_check`] に掛けると、
/// 拒否の文に欄の path `candidates[0].rejected_by`、期待する型（「期待」と「並び」か「配列」の語）、正しい例
/// （`"rejected_by": ["…"]` の形）が入る。
///
/// 守る不変条件: 型の誤りで文書をはねるとき、書き手が直す欄・型・書き方を拒否の文だけで知れる（raw の 1 回目の v2 は
/// serde の文だけで、書き手は 3 回続けて型の誤りを出した）。
/// 既存の試験で検出できない理由: `task-core` の `strategy/tests.rs` と dispatcher の `strategy_doc_type` は違反の rule
/// （`Rule::Shape`）と serde の語「expected a sequence」だけを見て、path（今は空）と detail の文を見ない。
#[test]
fn strategy_rewrite_detail_string_rejected_by_names_path_type_and_example() {
    let p = Pivot::new();
    let bytes = p.v2(RejectedBy::String, "");
    let doc: Value = serde_json::from_slice(&bytes).expect("v2");
    assert_eq!(doc["candidates"][0]["id"], json!(A), "A is candidates[0]");
    assert_eq!(doc["candidates"][0]["rejected_by"], json!(REFUTE));
    let sha = p.produce_v2(&bytes);

    let reason = p.check(&sha).expect_err("a string rejected_by is rejected");
    assert!(reason.contains("strategy_invalid"), "{reason}");
    assert!(
        reason.contains("candidates[0].rejected_by"),
        "the reason names the field path candidates[0].rejected_by: {reason}"
    );
    assert!(
        reason.contains("期待") && (reason.contains("並び") || reason.contains("配列")),
        "the reason names the expected type (期待: …の並び/配列): {reason}"
    );
    assert!(
        squeeze(&reason).contains(r#""rejected_by":[""#),
        "the reason carries a correct example (\"rejected_by\": [\"…\"]): {reason}"
    );
}

/// D3: 同じ task が型に合わない v2（`rejected_by` が文字列）を出した後に、正しい v2（同じ idempotency の key、違う
/// sha256）を出すと、正しい v2 の承認の要求は `strategy_idempotency_conflict` にならず通る。
///
/// 守る不変条件: `celeris.strategy/1` の型に合わない文書は記録として数えず、idempotency の key を占めない（書き直しで
/// 同じ版の正しい文書を出せる）。raw の 4・5 回目は、先に出した型に合わない v2 の `ArtifactProduced` が key を占めた。
/// 書き直しは同じ path の file を上書きするので、検査の時点で先の記録の byte 列はもう読めない（試験の前提で固定する）。
/// 型の判定は、上書きされた先の記録にも決まる形で当てる必要がある。
/// 既存の試験で検出できない理由: 衝突の試験（`task-core` の `strategy/tests.rs`）は文脈の `key_sha256s` を手で作り、
/// store の `ArtifactProduced` からの導出（`strategy_approval.rs` の `key_sha256s`）を通らない。
#[test]
fn strategy_rewrite_key_invalid_first_v2_does_not_hold_the_key() {
    let p = Pivot::new();
    let bad = p.v2(RejectedBy::String, "");
    let bad_sha = p.produce_v2(&bad);
    assert!(p.check(&bad_sha).is_err(), "the invalid v2 is rejected");
    let good = p.v2(RejectedBy::List, "");
    let good_sha = p.produce_v2(&good);
    assert_ne!(bad_sha, good_sha);
    let good_doc: Value = serde_json::from_slice(&good).expect("v2");
    let bad_doc: Value = serde_json::from_slice(&bad).expect("v2");
    assert_eq!(good_doc["idempotency_key"], bad_doc["idempotency_key"]);
    // 前提（raw と同じ）: 書き直しは同じ task の artifacts の同じ path を上書きする。先の型に合わない v2 の
    // `ArtifactProduced` の sha256 の byte 列は、もう workspace に無い。
    let ws = crate::workspace::local_dir(&p.w.store, &roots(p.w.dir.path()), &p.v2_task)
        .expect("workspace");
    let on_disk =
        std::fs::read(ws.join("artifacts").join(strategy::artifact_name(SID, 2))).expect("v2 file");
    assert_eq!(on_disk, good, "the rewrite overwrote the invalid v2's file");

    let result = p.check(&good_sha);
    assert!(
        !result
            .as_ref()
            .is_err_and(|e| e.contains("strategy_idempotency_conflict")),
        "an invalid earlier v2 must not hold the idempotency key: {result:?}"
    );
    assert_eq!(result, Ok(()));
}

/// 対照: 同じ task が型に合う v2 を出し、その承認の要求が受け付けられて決定 `strategy-approve-v2` が開いた（dispatcher の
/// 経路）後に、型に合う別の v2（同じ idempotency の key、違う sha256）を出すと、後の v2 の承認の要求は今どおり
/// `strategy_idempotency_conflict` ではねられる。人が却下した要求（answered `reject`）も同じく key を占める。
///
/// 守る不変条件: D3 の直しは型に合わない文書だけを key から外し、型に合う文書どうしの衝突の検出は残す。書き直しは同じ path を
/// 上書きするので、先の版の file は検査の時点で読めない。人に出した版は承認の要求の決定（`strategy::approval_request`。
/// 状態を問わない）が key を占める（記録 pivot-fix4/fix-key.md「上書きされた記録」）。
/// 既存の試験で検出できない理由: 衝突の試験（`task-core` の `strategy/tests.rs`）は `key_sha256s` を手で作り、store の
/// `ArtifactProduced` と決定の行から作る経路を通らない。
#[test]
fn strategy_rewrite_key_two_valid_v2_still_conflict() {
    for answer in [None, Some(strategy::REJECT_OPTION)] {
        let p = Pivot::new();
        let first = p.v2(RejectedBy::List, "");
        let first_sha = p.produce_v2(&first);
        assert_eq!(p.check(&first_sha), Ok(()), "the first valid v2 passes");
        p.w.raise(&p.v2_task, "D2", 2, &first_sha);
        if let Some(option) = answer {
            p.w.answer("D2", option, "human:rmaeda");
        }
        let second = p.v2(RejectedBy::List, "書き直し");
        let second_sha = p.produce_v2(&second);
        assert_ne!(first_sha, second_sha);

        let reason = p
            .check(&second_sha)
            .expect_err("two valid v2 with different sha256 conflict");
        assert!(reason.contains("strategy_idempotency_conflict"), "{reason}");
    }
}

/// D3: 型に合う v2 の file が同じ path の書き直しで書き換わり、その版の承認の要求が一度も受け付けられていない（人に
/// 出していない）なら、先の記録は key を占めない。file が読めない記録は今どおり key を占める（fail closed）。
///
/// 守る不変条件: key を占めるのは、今読める型に合う記録・読めない記録・承認の要求の決定が指す版だけ（判定は
/// `strategy::record_sha256s` の 1 か所）。
/// 既存の試験で検出できない理由: 書き換わった記録と読めない記録を区別する試験が無い（直す前はどちらも型を問わず数えた）。
#[test]
fn strategy_rewrite_key_overwritten_unrequested_draft_and_unreadable_record() {
    let p = Pivot::new();
    let draft_sha = p.produce_v2(&p.v2(RejectedBy::List, "下書き"));
    let good = p.v2(RejectedBy::List, "");
    let good_sha = p.produce_v2(&good);
    assert_ne!(draft_sha, good_sha);
    assert_eq!(
        p.check(&good_sha),
        Ok(()),
        "an overwritten unrequested draft"
    );

    let records = [
        task_core::ArtifactRef {
            name: strategy::artifact_name(SID, 2),
            path: "gone".into(),
            sha256: "sha256:00".into(),
            kind: "file".into(),
            declared: true,
        },
        task_core::ArtifactRef {
            name: strategy::artifact_name(SID, 2),
            path: "here".into(),
            sha256: good_sha.clone(),
            kind: "file".into(),
            declared: true,
        },
    ];
    let read = |a: &task_core::ArtifactRef| (a.path == "here").then(|| good.clone());
    assert_eq!(
        strategy::record_sha256s(&records, read),
        vec!["sha256:00".to_string(), good_sha],
        "an unreadable record still holds the key (fail closed)"
    );
}
