//! ADR 2026-12-06-goal-loop-controller-holder D2: strategy root（と controller の root）の final review の決定的な
//! 暗黙の条件 `goal_grader`。
//!
//! root が名指す（または acceptance を全部含む）Outcome ごとに、root の成果物 dir の `goal-grader/<outcome id>/` の
//! 束（`bundle.json`）と判定（`verdict.json`）を、dispatch の設定 `[review] goal_grader_script`（`ExecutionConfig.goal_grader_script`）の
//! `grader_input.py check-verdict`（子 3 の版を変えずに呼ぶ）と goal の一致（`negative.py` の `goal_mismatch` と同じ条件を
//! 受け入れ条件の文の集合で比べる）に通す。結果は `ReviewCommandChecked` と、dispatcher が書く
//! `goal-grader/<outcome id>/result.json`（[`GoalGraderResult`]、`celeris.goal-grader-result/1`）の `ArtifactProduced` に残す。
//!
//! review の合否に入れない: `ReviewVerdict` を書かず、未達・検証の失敗で root を不合格・repair・`ReviewBlocked` にしない
//! （task の done と Outcome の到達を分ける。未達の次の行動は controller が決める）。LLM は呼ばない。
//! 実験 B の試作（`goal-loop-exp-tree-holder.patch`）の形を土台にしたが、試作の env の入口と `stop_on_grader` は取り込まない。

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use task_core::project_proposal::{Outcome, SnapshotController, SnapshotLimits};
use task_core::{ArtifactRef, Event, StoreError, Task};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::CommandCheckRecord;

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
pub fn grader_artifact_name(outcome_id: &str, file: &str) -> String {
    format!("{DIR}/{outcome_id}/{file}")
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

/// check-verdict 1 回の上限（D2）。
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(60);

/// 1 つの root の goal_grader の条件（`ReviewExtras.goal_grader`）。
#[derive(Debug, Clone)]
pub struct GoalGrader {
    /// `grader_input.py` の絶対 path（`[review] goal_grader_script`）。
    pub script: PathBuf,
    /// `check-verdict --root` に渡す dir（final review が読む作業ツリー）。`None` は review の作業場所（`review_task` の
    /// `workspace_dir`）。`repo_less` なら使わない。
    pub work_dir: Option<PathBuf>,
    /// repo の無い task。`check-verdict --root` は root の成果物 dir にする。
    pub repo_less: bool,
    /// grader の行を作る候補の Outcome（[`GoalGrader::for_task`]）。
    pub outcomes: Vec<Outcome>,
    /// 1 回の check-verdict の上限（既定 [`CHECK_TIMEOUT`]）。
    pub timeout: Duration,
}

/// Outcome 1 件の結果と、dispatcher が書く file の場所（`CommandCheckRecord.goal_grader`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalGraderRecord {
    pub result: GoalGraderResult,
    /// `result.json` の絶対 path。
    pub path: PathBuf,
    /// `ArtifactRef.path`（review の作業場所からの相対。worker の成果物と同じ基準）。
    pub rel_path: String,
}

impl GoalGrader {
    /// 付ける root なら `Some`。`script`（`ExecutionConfig.goal_grader_script`）が無ければ（本番）付けない（D5 の fail-closed）。
    /// 付けるのは案件の root（親の無い task）で、strategy root（`strategy_task_creates` に戦略の参照がある）か controller の
    /// root（起票時の `RootSpec.key` が `outcome:` で始まる）。候補の Outcome は今の Outcome のうち、root が名指す（起票時の
    /// `outcome_ids`）か acceptance の文を全部含むもの。Outcome と root の記録は controller と同じ snapshot（
    /// `task_ops::project_snapshot::build`、承認済みの Roadmap があればそれ）から読み、2 つ目の読み方を作らない。
    /// `work_dir` は final review の作業ツリー（repo の無い task は使わず、root の成果物 dir を `--root` にする）。
    pub fn for_task(
        store: &task_core::SqliteStore,
        task: &Task,
        script: Option<&Path>,
        work_dir: Option<&Path>,
    ) -> Result<Option<Self>, StoreError> {
        let Some((script, project_id)) =
            script.zip(task.project_id.filter(|_| task_core::is_root_task(task)))
        else {
            return Ok(None);
        };
        let controller = SnapshotController {
            mode: "off".into(),
            phase: "active".into(),
            revision: 0,
            human_epoch: 0,
            retry_count: 0,
            progress_epoch: 0,
        };
        let ctx = task_ops::project_snapshot::SnapshotContext {
            controller,
            decisions: Vec::new(),
            wakes: Vec::new(),
            limits: SnapshotLimits::default(),
            now: OffsetDateTime::now_utc(),
        };
        let snapshot =
            task_ops::project_snapshot::build(store, project_id, ctx).map_err(|e| match e {
                task_ops::OpsError::Store(s) => s,
                other => StoreError::Invalid(other.to_string()),
            })?;
        let id = task.id.to_string();
        let row = snapshot.roots.iter().find(|r| r.id == id);
        let controller_root = row
            .and_then(|r| r.controller_key.as_deref())
            .is_some_and(|k| k.starts_with("outcome:"));
        if !controller_root
            && task_core::strategy_reads::strategy_task_creates(store, Some(task.id))?.is_empty()
        {
            return Ok(None);
        }
        let named = row.map(|r| r.outcome_ids.as_slice()).unwrap_or_default();
        let texts: std::collections::BTreeSet<&str> =
            task.acceptance.iter().map(|c| c.text.as_str()).collect();
        let outcomes = snapshot
            .outcomes
            .into_iter()
            .filter(|o| {
                named.contains(&o.id) || o.acceptance.iter().all(|a| texts.contains(a.as_str()))
            })
            .collect();
        Ok(Some(Self {
            script: script.to_path_buf(),
            work_dir: work_dir.map(Path::to_path_buf),
            repo_less: task.repos.is_empty(),
            outcomes,
            timeout: CHECK_TIMEOUT,
        }))
    }

    /// 候補の Outcome ごとに判定する。束も判定も無い Outcome は行を作らない。`idx` は暗黙の条件の番号。
    pub(crate) async fn judge(
        &self,
        idx: usize,
        workspace_dir: &Path,
        artifacts_dir: &Path,
    ) -> Vec<CommandCheckRecord> {
        let script_sha = std::fs::read(&self.script)
            .map(|b| sha256_hex(&b))
            .unwrap_or_default();
        let base = match &self.work_dir {
            _ if self.repo_less => artifacts_dir,
            Some(work_dir) => work_dir.as_path(),
            None => workspace_dir,
        };
        let mut out = Vec::new();
        for outcome in &self.outcomes {
            let dir = artifacts_dir.join(DIR).join(&outcome.id);
            let (bundle, verdict) = (dir.join(BUNDLE_FILE), dir.join(VERDICT_FILE));
            let (bundle_bytes, verdict_bytes) =
                (std::fs::read(&bundle).ok(), std::fs::read(&verdict).ok());
            if bundle_bytes.is_none() && verdict_bytes.is_none() {
                continue;
            }
            let cmd = self.command_line(base, &bundle, &verdict);
            let mut result = GoalGraderResult {
                schema: RESULT_SCHEMA.to_string(),
                outcome_id: outcome.id.clone(),
                result: GraderResult::Rejected,
                reason_code: None,
                verdict_sha256: verdict_bytes.as_deref().map(sha256_hex).unwrap_or_default(),
                bundle_sha256: bundle_bytes.as_deref().map(sha256_hex).unwrap_or_default(),
                grader_script_sha256: script_sha.clone(),
                check_exit: None,
                achieved: None,
                goal_match: None,
                not_reached: Vec::new(),
                checked_at: OffsetDateTime::now_utc()
                    .format(&Rfc3339)
                    .unwrap_or_default(),
            };
            let mut timed_out = false;
            match (&bundle_bytes, &verdict_bytes) {
                (None, _) => result.reason_code = Some(reason::BUNDLE_MISSING.into()),
                (_, None) => result.reason_code = Some(reason::VERDICT_MISSING.into()),
                (Some(bundle_bytes), Some(verdict_bytes)) => {
                    timed_out = self
                        .check(
                            base,
                            outcome,
                            &bundle,
                            &verdict,
                            bundle_bytes,
                            verdict_bytes,
                            &mut result,
                        )
                        .await;
                }
            }
            let path = dir.join(RESULT_FILE);
            let rel_path = path
                .strip_prefix(workspace_dir)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| {
                    format!(
                        "{}/{}",
                        task_core::artifacts::rel_from(workspace_dir, artifacts_dir),
                        grader_artifact_name(&outcome.id, RESULT_FILE)
                    )
                });
            out.push(CommandCheckRecord {
                criterion_idx: idx,
                cmd,
                expect_exit: 0,
                exit: result.check_exit,
                timed_out,
                pass: result.result == GraderResult::Reached,
                goal_grader: Some(Box::new(GoalGraderRecord {
                    result,
                    path,
                    rel_path,
                })),
            });
        }
        out
    }

    /// `ReviewCommandChecked.cmd` の 1 行（実行する command。path に Outcome の id が入る）。
    fn command_line(&self, base: &Path, bundle: &Path, verdict: &Path) -> String {
        format!(
            "python3 -I {} check-verdict --root {} --bundle {} {}",
            self.script.display(),
            base.display(),
            bundle.display(),
            verdict.display()
        )
    }

    /// D2 の 2〜4: check-verdict・goal の一致・achieved。timeout したら `true`。
    async fn check(
        &self,
        base: &Path,
        outcome: &Outcome,
        bundle: &Path,
        verdict: &Path,
        bundle_bytes: &[u8],
        verdict_bytes: &[u8],
        result: &mut GoalGraderResult,
    ) -> bool {
        let child = tokio::process::Command::new("python3")
            .arg("-I")
            .arg(&self.script)
            .arg("check-verdict")
            .arg("--root")
            .arg(base)
            .arg("--bundle")
            .arg(bundle)
            .arg(verdict)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output();
        let out = match tokio::time::timeout(self.timeout, child).await {
            Err(_) => {
                result.reason_code = Some(reason::TIMEOUT.into());
                return true;
            }
            Ok(Err(e)) => {
                tracing::warn!(script = %self.script.display(), error = %e, "goal_grader: check-verdict could not start");
                result.reason_code = Some(reason::SPAWN_FAILED.into());
                return false;
            }
            Ok(Ok(out)) => out,
        };
        result.check_exit = out.status.code();
        let summary = serde_json::from_slice::<serde_json::Value>(&out.stdout).ok();
        let Some(achieved) = summary
            .as_ref()
            .filter(|_| out.status.success())
            .and_then(|s| s.get("achieved"))
            .and_then(serde_json::Value::as_bool)
        else {
            result.reason_code = Some(reason::VERDICT_REJECTED.into());
            return false;
        };
        let goal_match = goal_matches(bundle_bytes, outcome);
        result.goal_match = Some(goal_match);
        result.achieved = Some(achieved);
        result.not_reached = not_reached_items(verdict_bytes);
        (result.result, result.reason_code) = match (goal_match, achieved) {
            (false, _) => (GraderResult::Rejected, Some(reason::GOAL_MISMATCH.into())),
            (true, true) => (GraderResult::Reached, None),
            (true, false) => (
                GraderResult::NotReached,
                Some(reason::VERDICT_NOT_ACHIEVED.into()),
            ),
        };
        false
    }
}

/// `negative.py` の `goal_mismatch` と同じ条件: 束の `goal.outcome_id` が Outcome の id と同じで、束の受け入れ条件の集合が
/// Outcome の受け入れ条件の集合と同じ。Celeris の Outcome の受け入れ条件は id を持たず文が同一性なので（I8）、文で比べる。
fn goal_matches(bundle_bytes: &[u8], outcome: &Outcome) -> bool {
    let Ok(bundle) = serde_json::from_slice::<serde_json::Value>(bundle_bytes) else {
        return false;
    };
    let goal = &bundle["goal"];
    let Some(items) = goal["acceptance"].as_array() else {
        return false;
    };
    let texts: Option<std::collections::BTreeSet<&str>> =
        items.iter().map(|a| a["text"].as_str()).collect();
    let want: std::collections::BTreeSet<&str> =
        outcome.acceptance.iter().map(String::as_str).collect();
    goal["outcome_id"].as_str() == Some(outcome.id.as_str()) && texts == Some(want)
}

/// 判定の項目のうち reached でない受け入れ条件の id（check-verdict を通った判定だけに使う）。
fn not_reached_items(verdict_bytes: &[u8]) -> Vec<String> {
    let verdict = serde_json::from_slice::<serde_json::Value>(verdict_bytes).unwrap_or_default();
    verdict["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|i| i["verdict"].as_str() != Some("reached"))
                .filter_map(|i| i["acceptance_id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// review の判定を適用するとき（`on_review_finished`）に、goal_grader の結果を root の成果物 dir に書き、
/// `ArtifactProduced`（`run_id` は `ReviewCommandChecked` と同じ review の run id、`declared: false`）を返す。
/// 書けなかった結果は warn にして event を作らない（snapshot は `ReviewCommandChecked` だけの行を数えない）。
pub(crate) fn persist(checks: &[CommandCheckRecord], run_id: &str) -> Vec<Event> {
    checks
        .iter()
        .filter_map(|c| c.goal_grader.as_deref())
        .filter_map(|record| {
            let text = match serde_json::to_string_pretty(&record.result) {
                Ok(t) => t,
                Err(e) => {
                    tracing::warn!(error = %e, "goal_grader: result could not be serialized");
                    return None;
                }
            };
            let written = record
                .path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&record.path, &text));
            if let Err(e) = written {
                tracing::warn!(path = %record.path.display(), error = %e, "goal_grader: result could not be written");
                return None;
            }
            Some(Event::ArtifactProduced {
                run_id: run_id.to_string(),
                artifact: ArtifactRef {
                    name: grader_artifact_name(&record.result.outcome_id, RESULT_FILE),
                    path: record.rel_path.clone(),
                    sha256: sha256_hex(text.as_bytes()),
                    kind: "json".to_string(),
                    declared: false,
                },
            })
        })
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

#[cfg(test)]
#[path = "goal_grader_tests.rs"]
mod tests;
