//! `eval_trials` の読み書き（ADR 2026-10-11-llm-source-model-routing-evaluation 付記 2026-10-12）。
//!
//! 状態遷移は条件付き UPDATE で守る（変わった行が 0 なら `StoreError::Invalid`）。二重 claim しない。
use rusqlite::{OptionalExtension, Row, params};
use time::OffsetDateTime;

use super::{SqliteStore, StoreError, format_rfc3339};
use crate::routing_eval_trial::{EvalTrial, EvalTrialSpec, EvalTrialStatus, EvalUnstartedUpdate};

const COLUMNS: &str = "trial_id,batch_id,manifest_sha,problem_id,trial_no,source_id,model_id,\
harness_id,harness_version,repo,base_commit,objective,check_cmd,check_timeout_secs,status,run_id,\
decision_id,worktree_path,check_exit,timed_out,error,created_at,started_at,finished_at,instance_id";

fn read_row(row: &Row<'_>) -> rusqlite::Result<EvalTrial> {
    let status: String = row.get(14)?;
    let unknown = || format!("unknown eval trial status {status}").into();
    let status = EvalTrialStatus::parse(&status).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(14, rusqlite::types::Type::Text, unknown())
    })?;
    Ok(EvalTrial {
        trial_id: row.get(0)?,
        batch_id: row.get(1)?,
        manifest_sha: row.get(2)?,
        problem_id: row.get(3)?,
        trial_no: row.get(4)?,
        source_id: row.get(5)?,
        model_id: row.get(6)?,
        harness_id: row.get(7)?,
        harness_version: row.get(8)?,
        repo: row.get(9)?,
        base_commit: row.get(10)?,
        objective: row.get(11)?,
        check_cmd: row.get(12)?,
        check_timeout_secs: row.get(13)?,
        status,
        run_id: row.get(15)?,
        decision_id: row.get(16)?,
        worktree_path: row.get(17)?,
        check_exit: row.get(18)?,
        timed_out: row.get(19)?,
        error: row.get(20)?,
        created_at: row.get(21)?,
        started_at: row.get(22)?,
        finished_at: row.get(23)?,
        instance_id: row.get(24)?,
    })
}

fn get_on(conn: &rusqlite::Connection, trial_id: &str) -> Result<Option<EvalTrial>, StoreError> {
    let sql = format!("SELECT {COLUMNS} FROM eval_trials WHERE trial_id = ?1");
    Ok(conn.query_row(&sql, [trial_id], read_row).optional()?)
}

/// 条件つきの 1 行の UPDATE。1 行も変えなければ誤り（行が無いか、状態が合わない）。
fn update_or_transition_error(
    conn: &rusqlite::Connection,
    sql: &str,
    params: impl rusqlite::Params,
    trial_id: &str,
    action: &str,
) -> Result<(), StoreError> {
    if conn.execute(sql, params)? > 0 {
        return Ok(());
    }
    let status = get_on(conn, trial_id)?.map(|t| t.status.as_str());
    Err(StoreError::Invalid(match status {
        None => format!("eval trial {trial_id} not found"),
        Some(s) => format!("eval trial {trial_id}: cannot {action} from status {s}"),
    }))
}

impl SqliteStore {
    /// 試行を投入する。同じ試行（manifest_sha・problem_id・trial_no・source・model・harness）が
    /// 既にあれば既存行を返す（冪等。batch_id も既存のまま）。返す順は `specs` の順。
    pub fn insert_eval_trials(
        &self,
        batch_id: &str,
        specs: &[EvalTrialSpec],
    ) -> Result<Vec<EvalTrial>, StoreError> {
        let created_at = format_rfc3339(OffsetDateTime::now_utc())?;
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let mut out = Vec::with_capacity(specs.len());
        for spec in specs {
            if spec.check_timeout_secs == 0 {
                return Err(StoreError::Invalid(
                    "eval trial check_timeout_secs must be positive".into(),
                ));
            }
            tx.execute(
                "INSERT INTO eval_trials(trial_id,batch_id,manifest_sha,problem_id,trial_no,source_id,\
                 model_id,harness_id,repo,base_commit,objective,check_cmd,check_timeout_secs,status,\
                 created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,'queued',?14) \
                 ON CONFLICT(manifest_sha,problem_id,trial_no,source_id,model_id,harness_id) DO NOTHING",
                params![
                    ulid::Ulid::new().to_string(),
                    batch_id,
                    spec.manifest_sha,
                    spec.problem_id,
                    spec.trial_no,
                    spec.source_id,
                    spec.model_id,
                    spec.harness_id,
                    spec.repo,
                    spec.base_commit,
                    spec.objective,
                    spec.check_cmd,
                    spec.check_timeout_secs,
                    created_at,
                ],
            )?;
            let sql = format!(
                "SELECT {COLUMNS} FROM eval_trials WHERE manifest_sha=?1 AND problem_id=?2 \
                 AND trial_no=?3 AND source_id=?4 AND model_id=?5 AND harness_id=?6"
            );
            out.push(tx.query_row(
                &sql,
                params![
                    spec.manifest_sha,
                    spec.problem_id,
                    spec.trial_no,
                    spec.source_id,
                    spec.model_id,
                    spec.harness_id
                ],
                read_row,
            )?);
        }
        tx.commit()?;
        Ok(out)
    }

    /// 試行の一覧（投入順）。`batch_id`・`status` で絞れる。
    pub fn eval_trials_list(
        &self,
        batch_id: Option<&str>,
        status: Option<EvalTrialStatus>,
    ) -> Result<Vec<EvalTrial>, StoreError> {
        let conn = self.lock()?;
        let sql = format!(
            "SELECT {COLUMNS} FROM eval_trials WHERE (?1 IS NULL OR batch_id = ?1) \
             AND (?2 IS NULL OR status = ?2) ORDER BY created_at, rowid"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![batch_id, status.map(|s| s.as_str())], read_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn eval_trial_get(&self, trial_id: &str) -> Result<Option<EvalTrial>, StoreError> {
        get_on(&*self.lock()?, trial_id)
    }

    /// `source_id` が `skip_sources` に無い `queued` の最古を `running` にして返す。条件付き UPDATE
    /// なので、並行して呼んでも同じ行を 2 回返さない。無ければ `None`。同じ更新で持ち主の
    /// `instance_id` を書く（ADR 2026-10-14-eval-verify-isolation D3.1。`unclaim`・終端では消さない）。
    ///
    /// `skip_sources` は tick の中で起こせなかった（account・quota が埋まった）source。同じ tick で
    /// その source の試行を見直さずに、後ろの別 source の試行へ進む（先頭詰まりを避ける）。source の
    /// 中の順（作成順）は保つ。`idx_eval_trials_status` を順に辿り最初の 1 行で止まるので、queued が
    /// 多くても全件は読まない（飛ばすのは埋まった source の行だけ）。
    pub fn eval_trial_claim_next(
        &self,
        instance_id: &str,
        skip_sources: &[String],
    ) -> Result<Option<EvalTrial>, StoreError> {
        let skip = serde_json::to_string(skip_sources)?;
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let Some(trial_id) = tx
            .query_row(
                "SELECT trial_id FROM eval_trials WHERE status = 'queued' \
                 AND source_id NOT IN (SELECT value FROM json_each(?1)) \
                 ORDER BY created_at, rowid LIMIT 1",
                [&skip],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let claimed = tx.execute(
            "UPDATE eval_trials SET status = 'running', instance_id = ?2 \
             WHERE trial_id = ?1 AND status = 'queued'",
            params![trial_id, instance_id],
        )?;
        if claimed == 0 {
            return Ok(None);
        }
        let trial = get_on(&tx, &trial_id)?;
        tx.commit()?;
        Ok(trial)
    }

    /// run を起こす前（`run_id` 未記録）の行の更新（[`EvalUnstartedUpdate`]）。`Requeue` は `running` からだけ。
    pub fn eval_trial_update_unstarted(
        &self,
        trial_id: &str,
        update: EvalUnstartedUpdate<'_>,
    ) -> Result<(), StoreError> {
        let (sql, worktree_path, action) = match update {
            EvalUnstartedUpdate::Requeue { prepared_worktree } => (
                "UPDATE eval_trials SET status = 'queued', worktree_path = COALESCE(?2, worktree_path) \
                 WHERE trial_id = ?1 AND status = 'running' AND run_id IS NULL",
                prepared_worktree,
                "unclaim",
            ),
            EvalUnstartedUpdate::ForgetWorktree => (
                "UPDATE eval_trials SET worktree_path = ?2 WHERE trial_id = ?1 AND run_id IS NULL",
                None,
                "forget worktree",
            ),
        };
        update_or_transition_error(
            &*self.lock()?,
            sql,
            params![trial_id, worktree_path],
            trial_id,
            action,
        )
    }

    /// 起動した run を記録する（`running` かつ run 未記録のときだけ）。
    pub fn eval_trial_mark_started(
        &self,
        trial_id: &str,
        run_id: &str,
        decision_id: &str,
        harness_version: &str,
        worktree_path: &str,
    ) -> Result<(), StoreError> {
        update_or_transition_error(
            &*self.lock()?,
            "UPDATE eval_trials SET run_id = ?2, decision_id = ?3, harness_version = ?4, \
             worktree_path = ?5, started_at = ?6 \
             WHERE trial_id = ?1 AND status = 'running' AND run_id IS NULL",
            params![
                trial_id,
                run_id,
                decision_id,
                harness_version,
                worktree_path,
                format_rfc3339(OffsetDateTime::now_utc())?
            ],
            trial_id,
            "mark started",
        )
    }

    /// worker が終わった試行を採点中にする（`running` かつ run 記録済みのときだけ）。
    pub fn eval_trial_mark_scoring(&self, trial_id: &str) -> Result<(), StoreError> {
        update_or_transition_error(
            &*self.lock()?,
            "UPDATE eval_trials SET status = 'scoring' \
             WHERE trial_id = ?1 AND status = 'running' AND run_id IS NOT NULL",
            [trial_id],
            trial_id,
            "mark scoring",
        )
    }

    /// 試行を終える。`passed`/`failed` は `scoring` からだけ、`error` は `running`/`scoring` から。
    pub fn eval_trial_finish(
        &self,
        trial_id: &str,
        status: EvalTrialStatus,
        check_exit: Option<i32>,
        timed_out: bool,
        error: Option<&str>,
    ) -> Result<(), StoreError> {
        let (from_a, from_b) = match status {
            EvalTrialStatus::Passed | EvalTrialStatus::Failed => ("scoring", "scoring"),
            EvalTrialStatus::Error => ("running", "scoring"),
            other => {
                let got = other.as_str();
                let why = format!(
                    "eval trial {trial_id}: finish requires passed|failed|error, got {got}"
                );
                return Err(StoreError::Invalid(why));
            }
        };
        update_or_transition_error(
            &*self.lock()?,
            "UPDATE eval_trials SET status = ?2, check_exit = ?3, timed_out = ?4, error = ?5, \
             finished_at = ?6 WHERE trial_id = ?1 AND status IN (?7, ?8)",
            params![
                trial_id,
                status.as_str(),
                check_exit,
                timed_out,
                error,
                format_rfc3339(OffsetDateTime::now_utc())?,
                from_a,
                from_b,
            ],
            trial_id,
            "finish",
        )
    }

    /// 試行を取り消す（`queued`/`running` のときだけ）。`running` の run を止めるのは呼び出し側。
    pub fn eval_trial_cancel(&self, trial_id: &str) -> Result<EvalTrial, StoreError> {
        let conn = self.lock()?;
        update_or_transition_error(
            &conn,
            "UPDATE eval_trials SET status = 'cancelled', finished_at = ?2 \
             WHERE trial_id = ?1 AND status IN ('queued', 'running')",
            params![trial_id, format_rfc3339(OffsetDateTime::now_utc())?],
            trial_id,
            "cancel",
        )?;
        get_on(&conn, trial_id)?
            .ok_or_else(|| StoreError::Invalid(format!("eval trial {trial_id} not found")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(problem: &str, trial_no: u32) -> EvalTrialSpec {
        EvalTrialSpec {
            manifest_sha: "sha-1".into(),
            problem_id: problem.into(),
            trial_no,
            source_id: "codex-oauth".into(),
            model_id: "gpt-x".into(),
            harness_id: "codex".into(),
            repo: "/srv/repo".into(),
            base_commit: "abc123".into(),
            objective: "fix the bug".into(),
            check_cmd: "sh notes/check.sh".into(),
            check_timeout_secs: 60,
        }
    }

    fn store() -> SqliteStore {
        SqliteStore::open_in_memory().expect("open store")
    }

    const REQUEUE: EvalUnstartedUpdate<'static> = EvalUnstartedUpdate::Requeue {
        prepared_worktree: None,
    };

    #[test]
    fn insert_is_idempotent_per_trial_key() {
        let s = store();
        let first = s
            .insert_eval_trials("b1", &[spec("p1", 0), spec("p1", 1)])
            .expect("insert");
        assert_eq!(first.len(), 2);
        assert!(first.iter().all(|t| t.status == EvalTrialStatus::Queued));
        assert_ne!(first[0].trial_id, first[1].trial_id);
        let again = s
            .insert_eval_trials("b2", &[spec("p1", 1), spec("p2", 0)])
            .expect("reinsert");
        assert_eq!(again[0], first[1], "same trial returns the existing row");
        assert_eq!(again[1].batch_id, "b2");
        assert_eq!(s.eval_trials_list(None, None).expect("list").len(), 3);
        assert_eq!(s.eval_trials_list(Some("b1"), None).expect("list").len(), 2);
        assert_eq!(
            s.eval_trials_list(None, Some(EvalTrialStatus::Running))
                .expect("list")
                .len(),
            0
        );
        let mut bad = spec("p3", 0);
        bad.check_timeout_secs = 0;
        assert!(s.insert_eval_trials("b3", &[bad]).is_err());
    }

    #[test]
    fn claim_takes_oldest_once_and_unclaim_requeues() {
        let s = store();
        let rows = s
            .insert_eval_trials("b1", &[spec("p1", 0), spec("p1", 1)])
            .expect("insert");
        assert_eq!(rows[0].instance_id, None);
        let a = s
            .eval_trial_claim_next("test-instance", &[])
            .expect("claim")
            .expect("some");
        assert_eq!(a.trial_id, rows[0].trial_id);
        assert_eq!(a.status, EvalTrialStatus::Running);
        // The claim records its owner instance (ADR 2026-10-14-eval-verify-isolation D3.1).
        assert_eq!(a.instance_id.as_deref(), Some("test-instance"));
        let b = s
            .eval_trial_claim_next("test-instance", &[])
            .expect("claim")
            .expect("some");
        assert_eq!(b.trial_id, rows[1].trial_id);
        assert!(
            s.eval_trial_claim_next("test-instance", &[])
                .expect("claim")
                .is_none()
        );
        s.eval_trial_update_unstarted(&a.trial_id, REQUEUE)
            .expect("unclaim");
        assert!(s.eval_trial_update_unstarted(&a.trial_id, REQUEUE).is_err());
        // Unclaiming keeps the record of the last owner.
        assert_eq!(
            s.eval_trial_get(&a.trial_id)
                .expect("get")
                .expect("row")
                .instance_id
                .as_deref(),
            Some("test-instance")
        );
        let again = s
            .eval_trial_claim_next("test-instance", &[])
            .expect("claim")
            .expect("some");
        assert_eq!(again.trial_id, a.trial_id);
    }

    #[test]
    fn claim_skips_the_given_sources_and_keeps_their_order() {
        let s = store();
        let claude = |n| EvalTrialSpec {
            source_id: "claude-oauth".into(),
            ..spec("p1", n)
        };
        let rows = s
            .insert_eval_trials("b1", &[claude(0), claude(1), spec("p1", 0)])
            .expect("insert");
        let skip = vec!["claude-oauth".to_string()];
        let codex = s
            .eval_trial_claim_next("test-instance", &skip)
            .expect("claim")
            .expect("some");
        assert_eq!(
            codex.trial_id, rows[2].trial_id,
            "the trial behind the skipped source"
        );
        assert!(
            s.eval_trial_claim_next("test-instance", &skip)
                .expect("claim")
                .is_none()
        );
        let first = s
            .eval_trial_claim_next("test-instance", &[])
            .expect("claim")
            .expect("some");
        assert_eq!(
            first.trial_id, rows[0].trial_id,
            "the skipped source keeps its order"
        );
    }

    #[test]
    fn concurrent_claims_never_return_the_same_trial() {
        let s = std::sync::Arc::new(store());
        let specs: Vec<_> = (0..8).map(|n| spec("p1", n)).collect();
        s.insert_eval_trials("b1", &specs).expect("insert");
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let s = s.clone();
                std::thread::spawn(move || {
                    let mut got = Vec::new();
                    while let Some(t) = s
                        .eval_trial_claim_next("test-instance", &[])
                        .expect("claim")
                    {
                        got.push(t.trial_id);
                    }
                    got
                })
            })
            .collect();
        let mut all: Vec<String> = handles
            .into_iter()
            .flat_map(|h| h.join().expect("join"))
            .collect();
        all.sort();
        let n = all.len();
        all.dedup();
        assert_eq!(n, 8);
        assert_eq!(all.len(), 8);
    }

    #[test]
    fn lifecycle_records_run_and_score() {
        let s = store();
        let id = s
            .insert_eval_trials("b1", &[spec("p1", 0)])
            .expect("insert")[0]
            .trial_id
            .clone();
        assert!(
            s.eval_trial_mark_scoring(&id).is_err(),
            "queued cannot score"
        );
        s.eval_trial_claim_next("test-instance", &[])
            .expect("claim");
        assert!(s.eval_trial_mark_scoring(&id).is_err(), "no run yet");
        s.eval_trial_mark_started(&id, "run-1", "dec-1", "2", "/data/eval/x/repo")
            .expect("started");
        assert!(
            s.eval_trial_mark_started(&id, "run-2", "dec-2", "2", "/x")
                .is_err(),
            "run is recorded once"
        );
        assert!(s.eval_trial_update_unstarted(&id, REQUEUE).is_err());
        assert!(
            s.eval_trial_finish(&id, EvalTrialStatus::Passed, Some(0), false, None)
                .is_err(),
            "passed needs scoring"
        );
        s.eval_trial_mark_scoring(&id).expect("scoring");
        s.eval_trial_finish(&id, EvalTrialStatus::Failed, Some(1), true, None)
            .expect("finish");
        let t = s.eval_trial_get(&id).expect("get").expect("row");
        assert_eq!(t.status, EvalTrialStatus::Failed);
        assert_eq!(t.run_id.as_deref(), Some("run-1"));
        assert_eq!(t.decision_id.as_deref(), Some("dec-1"));
        assert_eq!(t.harness_version.as_deref(), Some("2"));
        assert_eq!(t.check_exit, Some(1));
        assert!(t.timed_out);
        assert!(t.started_at.is_some() && t.finished_at.is_some());
        assert!(s.eval_trial_cancel(&id).is_err(), "terminal cannot cancel");
        assert!(
            s.eval_trial_finish(&id, EvalTrialStatus::Error, None, false, Some("x"))
                .is_err()
        );
        assert!(s.eval_trial_get("missing").expect("get").is_none());
    }

    #[test]
    fn error_from_running_and_cancel_from_queued_or_running() {
        let s = store();
        let rows = s
            .insert_eval_trials("b1", &[spec("p1", 0), spec("p1", 1), spec("p1", 2)])
            .expect("insert");
        s.eval_trial_claim_next("test-instance", &[])
            .expect("claim");
        s.eval_trial_finish(
            &rows[0].trial_id,
            EvalTrialStatus::Error,
            None,
            false,
            Some("run vanished after restart"),
        )
        .expect("error");
        assert_eq!(
            s.eval_trial_get(&rows[0].trial_id)
                .expect("get")
                .expect("row")
                .error
                .as_deref(),
            Some("run vanished after restart")
        );
        assert!(
            s.eval_trial_finish(
                &rows[1].trial_id,
                EvalTrialStatus::Queued,
                None,
                false,
                None
            )
            .is_err()
        );
        let c = s
            .eval_trial_cancel(&rows[1].trial_id)
            .expect("cancel queued");
        assert_eq!(c.status, EvalTrialStatus::Cancelled);
        s.eval_trial_claim_next("test-instance", &[])
            .expect("claim");
        s.eval_trial_cancel(&rows[2].trial_id)
            .expect("cancel running");
        assert!(
            s.eval_trial_claim_next("test-instance", &[])
                .expect("claim")
                .is_none()
        );
        assert!(s.eval_trial_cancel("missing").is_err());
    }

    /// ADR 2026-12-13-tick-git-nfs-stall §23: 用意中の作業ツリーの場所は `queued` に戻す更新で書け、run を起こさないまま
    /// 片付けたら消せる。run を記録した行の場所は `ForgetWorktree` で消えない。
    #[test]
    fn prepared_worktree_is_recorded_while_queued_and_forgotten_once_removed() {
        use EvalUnstartedUpdate::{ForgetWorktree, Requeue};
        let s = store();
        let rows = s
            .insert_eval_trials("b1", &[spec("p1", 0), spec("p1", 1)])
            .expect("insert");
        let (first, second) = (&rows[0].trial_id, &rows[1].trial_id);
        let prepared = Requeue {
            prepared_worktree: Some("/w/eval/t0/tree"),
        };
        s.eval_trial_claim_next("test-instance", &[])
            .expect("claim");
        s.eval_trial_update_unstarted(first, prepared)
            .expect("requeue");
        let row = s.eval_trial_get(first).expect("get").expect("row");
        assert_eq!(row.worktree_path.as_deref(), Some("/w/eval/t0/tree"));
        s.eval_trial_cancel(first).expect("cancel");
        s.eval_trial_update_unstarted(first, ForgetWorktree)
            .expect("forget");
        let row = s.eval_trial_get(first).expect("get").expect("row");
        assert_eq!(row.worktree_path, None);

        s.eval_trial_claim_next("test-instance", &[])
            .expect("claim");
        s.eval_trial_mark_started(second, "run-1", "dec-1", "1.0", "/w/eval/t1/tree")
            .expect("mark started");
        assert!(
            s.eval_trial_update_unstarted(second, ForgetWorktree)
                .is_err()
        );
        let row = s.eval_trial_get(second).expect("get").expect("row");
        assert_eq!(row.worktree_path.as_deref(), Some("/w/eval/t1/tree"));
    }
}
