//! ADR-0051: 上司の判定とリリース準備の永続状態。LLM・git・プロセス起動は含まない。
use crate::{MessageId, ProjectId, RepoId, SqliteStore, StoreError, TaskId};
use rusqlite::OptionalExtension;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    Reviewing,
    MergeQueued,
    Merging,
    Preparing,
    Ready,
    Blocked,
}

/// ADR-0121 D2: 対象案件の root で delivery を作れなかった理由（`Event::DeliverySkipped.reason`）。
/// 並びは判定の順（同時に複数あれば先のものを記録する）。
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DeliverySkipReason {
    NoProject,
    /// ADR 2026-11-14-repo-auto-integrate D4: task の repo に自動取り込みが有効でないものがある。旧い
    /// event の `project_not_enabled`（案件が無効）は、ここへ読み替える（events は追記専用で書き換えない）。
    #[serde(alias = "project_not_enabled")]
    RepoNotEnabled,
    SupportTask,
    TreeChild,
    MultipleRepos,
    NoMarker,
    MarkerRepoMismatch,
    RepoRowMissing,
    RepoNotLocal,
    RepoPathMismatch,
    NotGit,
    NoBranch,
    BranchNameMismatch,
    RefsUnresolvable,
    /// 作業ブランチの head が既定ブランチの祖先（同一を含む）で、取り込む commit が無い。正常な no-op で
    /// 受信箱には出さない（2026-10-11 付記）。
    NoCommits,
    DepartmentUnresolved,
}

impl DeliverySkipReason {
    /// 機械可読コード（serde の値と同じ）。
    pub fn code(self) -> &'static str {
        match self {
            Self::NoProject => "no_project",
            Self::RepoNotEnabled => "repo_not_enabled",
            Self::SupportTask => "support_task",
            Self::TreeChild => "tree_child",
            Self::MultipleRepos => "multiple_repos",
            Self::NoMarker => "no_marker",
            Self::MarkerRepoMismatch => "marker_repo_mismatch",
            Self::RepoRowMissing => "repo_row_missing",
            Self::RepoNotLocal => "repo_not_local",
            Self::RepoPathMismatch => "repo_path_mismatch",
            Self::NotGit => "not_git",
            Self::NoBranch => "no_branch",
            Self::BranchNameMismatch => "branch_name_mismatch",
            Self::RefsUnresolvable => "refs_unresolvable",
            Self::NoCommits => "no_commits",
            Self::DepartmentUnresolved => "department_unresolved",
        }
    }

    /// 人が読む 1 行（受信箱の文面）。
    pub fn label(self) -> &'static str {
        match self {
            Self::NoProject => "案件が設定されていません",
            Self::RepoNotEnabled => {
                "リポジトリの自動取り込み（auto_integrate）が有効ではありません"
            }
            Self::SupportTask => "support task は delivery 対象外です",
            Self::TreeChild => "木の子 task は親の統合工程で扱います",
            Self::MultipleRepos => "リポジトリがちょうど 1 つではありません",
            Self::NoMarker => "作業ツリーの目印（worktree.json）が読めません",
            Self::MarkerRepoMismatch => "作業ツリーのリポジトリが task のリポジトリと一致しません",
            Self::RepoRowMissing => "案件にリポジトリの登録がありません",
            Self::RepoNotLocal => "登録リポジトリがローカルではありません",
            Self::RepoPathMismatch => "登録リポジトリの場所が取り込み先と一致しません",
            Self::NotGit => "Git のリポジトリではありません",
            Self::NoBranch => "作業ブランチがありません",
            Self::BranchNameMismatch => "ブランチ名が task ID で終わりません",
            Self::RefsUnresolvable => "既定ブランチか作業ブランチを解決できません",
            Self::NoCommits => "取り込む commit がありません",
            Self::DepartmentUnresolved => "取り込みを判定する部署が決まりません",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrepareFailureCloseReason {
    Promoted,
    WaitRelease,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PrepareFailureClosed {
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub at: OffsetDateTime,
    pub reason: PrepareFailureCloseReason,
    pub by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PrepareFailure {
    pub head: String,
    pub release: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub at: OffsetDateTime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<PrepareFailureClosed>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Delivery {
    pub task_id: TaskId,
    pub project_id: ProjectId,
    pub repo_id: RepoId,
    pub repo: String,
    pub branch: String,
    pub base: String,
    pub head: String,
    /// Target ref read for this review attempt. NULL means no candidate was checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_sha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_sha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_candidate_sha: Option<String>,
    pub default_branch: String,
    pub department: String,
    pub review_run: String,
    pub worker_run: String,
    pub criterion_idx: usize,
    pub decision: Option<bool>,
    pub state: DeliveryState,
    pub detail: String,
    pub release: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepare_failure: Option<PrepareFailure>,
    pub prepare_pid: Option<u32>,
    pub notification: Option<MessageId>,
    /// ADR-0051 Phase 106追記: merge直後にoriginへpushした時刻（成功または「既に同じかそれより先」で
    /// 省略したとき）。push機能を使わない（`[selfdeploy] push = false`）ときは常に`None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(with = "crate::node_session::opt_rfc3339")]
    #[schemars(with = "Option<String>")]
    pub pushed_at: Option<OffsetDateTime>,
    /// push失敗の理由（stderr末尾500バイト）。1度だけ再試行し、再試行後もなお失敗したものには
    /// `[retried] ` を前置して以後は触らない目印にする（通知文には前置詞を外して出す）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_error: Option<String>,
}

impl Delivery {
    /// task が done かどうかは呼び出し側で確認する。
    pub fn open_prepare_failure(&self) -> Option<&PrepareFailure> {
        self.prepare_failure.as_ref().filter(|failure| {
            self.state == DeliveryState::Blocked
                && failure.head == self.head
                && failure.closed.is_none()
        })
    }
}

impl SqliteStore {
    pub fn delivery_get(&self, task_id: TaskId) -> Result<Option<Delivery>, StoreError> {
        let json: Option<String> = self.with_read_conn(|conn| {
            Ok(conn
                .query_row(
                    "SELECT json FROM deliveries WHERE task_id=?1",
                    [task_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?)
        })?;
        json.map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Invalid(e.to_string())))
            .transpose()
    }
    pub fn delivery_list(&self) -> Result<Vec<Delivery>, StoreError> {
        // ADR-0133 付記: 読むだけなので読み取り接続（tick ごとの通知同期が書き込み接続を取らない）。
        self.with_read_conn(|conn| {
            let mut stmt = conn.prepare("SELECT json FROM deliveries ORDER BY task_id")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.map(|r| serde_json::from_str(&r?).map_err(|e| StoreError::Invalid(e.to_string())))
                .collect()
        })
    }
    /// Compare-and-swap。ワーカー判定と tick が古い状態を上書きしない。
    pub fn delivery_save(
        &self,
        previous: Option<&Delivery>,
        next: &Delivery,
    ) -> Result<bool, StoreError> {
        let conn = self.lock()?;
        Self::delivery_save_tx(&conn, previous, next)
    }

    /// 配送の CAS が成功したときだけ同じ transaction に監査イベントを追記する。
    pub fn delivery_save_with_events(
        &self,
        previous: Option<&Delivery>,
        next: &Delivery,
        events: &[crate::Event],
    ) -> Result<bool, StoreError> {
        self.write_tx(|conn| {
            if !Self::delivery_save_tx(conn, previous, next)? {
                return Ok(false);
            }
            for event in events {
                Self::append_event_tx(conn, next.task_id, event)?;
            }
            Ok(true)
        })
    }

    /// 呼び出し側の transaction 内で使う JSON の compare-and-swap。
    pub fn delivery_save_tx(
        conn: &rusqlite::Connection,
        previous: Option<&Delivery>,
        next: &Delivery,
    ) -> Result<bool, StoreError> {
        let json = serde_json::to_string(next).map_err(|e| StoreError::Invalid(e.to_string()))?;
        let changed = match previous {
            Some(old) => {
                let old_json =
                    serde_json::to_string(old).map_err(|e| StoreError::Invalid(e.to_string()))?;
                conn.execute(
                    "UPDATE deliveries SET json=?1, target_sha=?4, reviewed_sha=?5, merge_candidate_sha=?6 WHERE task_id=?2 AND json=?3",
                    rusqlite::params![json, next.task_id.to_string(), old_json, next.target_sha, next.reviewed_sha, next.merge_candidate_sha],
                )?
            }
            None => conn.execute(
                "INSERT OR IGNORE INTO deliveries (task_id,json,target_sha,reviewed_sha,merge_candidate_sha) VALUES (?1,?2,?3,?4,?5)",
                rusqlite::params![next.task_id.to_string(), json, next.target_sha, next.reviewed_sha, next.merge_candidate_sha],
            )?,
        };
        Ok(changed == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::{Connection, params};

    fn columns(conn: &Connection) -> (Option<String>, Option<String>, Option<String>) {
        conn.query_row(
            "SELECT target_sha, reviewed_sha, merge_candidate_sha FROM deliveries",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
    }

    #[test]
    fn migration_0042_reads_existing_0036_delivery_and_saves_candidate_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("delivery.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL)",
        )
        .unwrap();
        for version in 1..=36 {
            SqliteStore::apply_migration_version(&mut conn, version).unwrap();
        }
        let task_id = TaskId::new();
        conn.execute(
            "INSERT INTO tasks (id,status,kind,priority,created_at,json) VALUES (?1,'ready','execute',0,'2026-10-02T00:00:00Z','{}')",
            [task_id.to_string()],
        )
        .unwrap();
        let legacy = serde_json::json!({
            "task_id": task_id,
            "project_id": ProjectId::new(),
            "repo_id": RepoId::new(),
            "repo": "example", "branch": "feature", "base": "base", "head": "head",
            "default_branch": "main", "department": "engineering",
            "review_run": "review-1", "worker_run": "worker-1", "criterion_idx": 0,
            "decision": null, "state": "reviewing", "detail": "",
            "release": null, "prepare_pid": null, "notification": null
        });
        conn.execute(
            "INSERT INTO deliveries (task_id,json) VALUES (?1,?2)",
            params![
                task_id.to_string(),
                serde_json::to_string(&serde_json::from_value::<Delivery>(legacy).unwrap())
                    .unwrap()
            ],
        )
        .unwrap();
        drop(conn);

        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), crate::SCHEMA_VERSION);
        let old = store.delivery_get(task_id).unwrap().unwrap();
        assert_eq!(old.target_sha, None);
        assert_eq!(old.reviewed_sha, None);
        assert_eq!(old.merge_candidate_sha, None);
        assert_eq!(store.delivery_list().unwrap(), vec![old.clone()]);
        let conn = Connection::open(&path).unwrap();
        assert_eq!(columns(&conn), (None, None, None));
        drop(conn);

        let mut next = old.clone();
        next.target_sha = Some("target".into());
        next.reviewed_sha = Some("reviewed".into());
        next.merge_candidate_sha = Some("reviewed".into());
        assert!(store.delivery_save(Some(&old), &next).unwrap());
        assert_eq!(store.delivery_get(task_id).unwrap(), Some(next.clone()));
        let conn = Connection::open(&path).unwrap();
        assert_eq!(
            columns(&conn),
            (
                Some("target".into()),
                Some("reviewed".into()),
                Some("reviewed".into())
            )
        );
        assert!(!store.delivery_save(Some(&old), &next).unwrap());
    }

    /// review sync: main の schema 41 の DB（1〜37 と 41 が当たり、38〜40 は予約で飛び、0042 は未知）を開くと
    /// 38〜40 は飛んだままで、振り直した 0042〜0045 が当たり、deliveries に検査対象の列ができる。
    #[test]
    fn migration_0042_fills_gaps_in_main_schema_41_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("main41.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL)",
        )
        .unwrap();
        for version in (1..=37).chain([41]) {
            SqliteStore::apply_migration_version(&mut conn, version).unwrap();
        }
        drop(conn);

        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), crate::SCHEMA_VERSION);
        assert_eq!(crate::SCHEMA_VERSION, 130);
        let conn = Connection::open(&path).unwrap();
        let mut stmt = conn
            .prepare("SELECT version FROM schema_migrations ORDER BY version")
            .unwrap();
        let versions: Vec<u32> = stmt
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            versions,
            (1..=37)
                .chain([
                    41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60,
                    61, 62, 63, 64, 65, 66, 67, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82,
                    83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101,
                    102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 117, 118,
                    119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130
                ])
                .collect::<Vec<u32>>()
        );
        let mut stmt = conn.prepare("PRAGMA table_info(deliveries)").unwrap();
        let names: Vec<String> = stmt
            .query_map([], |row| row.get(1))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for name in ["target_sha", "reviewed_sha", "merge_candidate_sha"] {
            assert!(names.iter().any(|column| column == name), "{name}");
        }
    }

    #[test]
    fn migration_0042_creates_columns_in_new_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.sqlite3");
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), crate::SCHEMA_VERSION);
        let conn = Connection::open(&path).unwrap();
        let mut stmt = conn.prepare("PRAGMA table_info(deliveries)").unwrap();
        let names: Vec<String> = stmt
            .query_map([], |row| row.get(1))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for name in ["target_sha", "reviewed_sha", "merge_candidate_sha"] {
            assert!(names.iter().any(|column| column == name));
        }
    }
}

#[cfg(test)]
mod prepare_failure_tests;
