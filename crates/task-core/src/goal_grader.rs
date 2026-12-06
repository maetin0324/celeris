//! ADR 2026-12-06-goal-loop-controller-holder D2: strategy root（と controller の root）の final review の決定的な
//! 暗黙の条件 `goal_grader` の、成果物の file の名前と結果の記録（`celeris.goal-grader-result/1`）の形。
//!
//! 書くのは dispatcher（`task_dispatch::review::goal_grader`）だけで、読むのは snapshot（D1 の `graders`）。両方が
//! この module の名前と型を使い、2 つ目の定義を作らない。判定の規則（check-verdict・goal の一致）はここに置かない。

use serde::{Deserialize, Serialize};

/// root の成果物 dir の下の置き場（`goal-grader/<outcome id>/…`）。
pub const DIR: &str = "goal-grader";
/// grader の入力の束（`celeris.goal-loop-grader-input/1`）。worker（または外の grader）が置く。
pub const BUNDLE_FILE: &str = "bundle.json";
/// grader の判定（`celeris.goal-loop-grader-verdict/1`）。worker（または外の grader）が置く。
pub const VERDICT_FILE: &str = "verdict.json";
/// dispatcher が書く結果（[`RESULT_SCHEMA`]）。`ArtifactProduced` の `run_id` は review の run id。
pub const RESULT_FILE: &str = "result.json";
pub const RESULT_SCHEMA: &str = "celeris.goal-grader-result/1";

/// 成果物 dir からの相対の name（`goal-grader/<outcome id>/<file>`）。`ArtifactProduced.artifact.name` にもこれを使う。
pub fn artifact_name(outcome_id: &str, file: &str) -> String {
    format!("{DIR}/{outcome_id}/{file}")
}

/// 判定の参照（D1 の `SnapshotGrader.verdict_ref`）: `artifact:<root task id>/goal-grader/<outcome id>/verdict.json`。
pub fn verdict_ref(root_task_id: &str, outcome_id: &str) -> String {
    format!(
        "artifact:{root_task_id}/{}",
        artifact_name(outcome_id, VERDICT_FILE)
    )
}

/// Outcome ごとの結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraderResult {
    /// check-verdict を通り（exit 0）、goal が一致し、`achieved` が真。
    Reached,
    /// check-verdict を通り goal が一致したが、`achieved` が偽。
    NotReached,
    /// 判定か束の欠け・check-verdict の拒否・timeout・起動の失敗・goal の不一致。
    Rejected,
}

impl GraderResult {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reached => "reached",
            Self::NotReached => "not_reached",
            Self::Rejected => "rejected",
        }
    }
}

/// `reason_code` の値（D2 の判定の順）。
pub mod reason {
    pub const VERDICT_MISSING: &str = "verdict_missing";
    pub const BUNDLE_MISSING: &str = "bundle_missing";
    pub const VERDICT_REJECTED: &str = "verdict_rejected";
    pub const TIMEOUT: &str = "timeout";
    pub const SPAWN_FAILED: &str = "spawn_failed";
    pub const GOAL_MISMATCH: &str = "goal_mismatch";
    /// check-verdict を通ったが全項目が reached でない（`negative.py` の `verdict_not_achieved` と同じ名前）。
    pub const VERDICT_NOT_ACHIEVED: &str = "verdict_not_achieved";
}

/// `goal-grader/<outcome id>/result.json` の中身（`celeris.goal-grader-result/1`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalGraderResult {
    pub schema: String,
    pub outcome_id: String,
    pub result: GraderResult,
    pub reason_code: Option<String>,
    /// 判定の file の byte の sha256（file が無ければ空文字列）。
    pub verdict_sha256: String,
    /// 束の file の byte の sha256（file が無ければ空文字列）。
    pub bundle_sha256: String,
    /// 使った `grader_input.py` の byte の sha256（読めなければ空文字列）。
    pub grader_script_sha256: String,
    /// check-verdict の exit（走らせなかった・timeout・起動できないときは `None`）。
    pub check_exit: Option<i32>,
    /// check-verdict の出力の `achieved`（check-verdict が通らなかったときは `None`）。
    pub achieved: Option<bool>,
    /// 束の goal と Outcome の一致（check-verdict が通らなかったときは `None`）。
    pub goal_match: Option<bool>,
    /// 判定の項目のうち reached でない受け入れ条件の id（check-verdict が通ったときだけ）。
    pub not_reached: Vec<String>,
    /// RFC 3339。
    pub checked_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_grader_names_follow_the_adr_layout() {
        assert_eq!(
            artifact_name("o1", RESULT_FILE),
            "goal-grader/o1/result.json"
        );
        assert_eq!(
            verdict_ref("T1", "o1"),
            "artifact:T1/goal-grader/o1/verdict.json"
        );
        let r = GoalGraderResult {
            schema: RESULT_SCHEMA.into(),
            outcome_id: "o1".into(),
            result: GraderResult::NotReached,
            reason_code: Some(reason::VERDICT_NOT_ACHIEVED.into()),
            verdict_sha256: "v".into(),
            bundle_sha256: "b".into(),
            grader_script_sha256: "s".into(),
            check_exit: Some(0),
            achieved: Some(false),
            goal_match: Some(true),
            not_reached: vec!["a1".into()],
            checked_at: "2026-12-06T00:00:00Z".into(),
        };
        let json = serde_json::to_value(&r).unwrap_or_default();
        assert_eq!(json["result"], "not_reached");
        let back: GoalGraderResult = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(back, r);
    }
}
