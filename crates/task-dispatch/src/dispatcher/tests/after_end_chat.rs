//! pivot-fix5 repro-chat（記録 `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix5/repro-chat.md`）: 試行の end の後に
//! driver が案件を pause しても、人の発言でない入力が案件の CoS thread の chat run を起こす（C11 new s1 の chat run
//! `01M9N0PAVXQJ`、end の 81 秒後）。CoS の chat run の claim（`cos_chat/launch.rs` の `claim_queued`・`triage_launch`、
//! task-core `chat_run_claim_next`・`cos_triage_claim`）と root の完了のまとめ（`cos_chat/root_done.rs`）は案件の状態を見ない。
//!
//! 守る不変条件: 停止中（`ProjectStatus::Paused`）の案件の CoS thread では、人の発言でない入力（root の完了のまとめ、
//! 受信箱の件の一次対応）から chat run が起きない（付記 2026-12-11（pivot-fix4）D5 の「end の後の新しい run 0」、runbook の
//! `runs_after_end.chat_runs == []`）。
//! 既存の試験で検出できない理由: 停止の試験（`strategy_rewrite_end.rs`・`task_waits.rs`・`project_recovery.rs`）は task の
//! dispatch・review・controller の評価だけを見て CoS の chat の tick を通さない。CoS の chat の試験（`cos_chat_root_done.rs`・
//! `cos_chat_triage.rs`）は案件を止めない。偽のアダプタ（`sh -c`）・一時ディレクトリ・注入した時計だけで、LLM と外部ネットワークに出ない。
//! この 2 件は直す前に落ちる（leaf fix-chat が通す）。

use super::*;

impl Fixture {
    /// 案件と案件の CoS thread を作り、案件を止める（driver の `pause_after_end` と同じ状態。`project_set_status_tx`）。
    fn paused_project(&self) -> (task_core::ProjectId, String) {
        let thread = crate::test_support::project_cos_thread(&self.store, "pivot");
        let project: task_core::ProjectId = self
            .count_text("SELECT project_id FROM chat_threads WHERE kind='project'")
            .parse()
            .expect("project id");
        assert!(
            self.store
                .write_tx(|tx| SqliteStore::project_set_status_tx(
                    tx,
                    project,
                    task_core::ProjectStatus::Paused
                ))
                .expect("pause")
        );
        (project, thread)
    }

    /// 案件の root を reviewing から done にする（`cos_chat_root_done.rs` の `done_task_in` と同じ遷移。あちらは兄弟の module の
    /// 非公開の関数なので使えない）。
    fn done_root_in(&self, project: task_core::ProjectId) -> TaskId {
        let mut task = new_task(self.dir.path(), Check::Human, 0);
        task.title = "C11 の root".into();
        task.project_id = Some(project);
        task.status = Status::Reviewing;
        self.store.create_task(&task, vec![]).expect("task");
        self.store
            .apply_transition(task.id, Trigger::ReviewPass, None)
            .expect("done");
        task.id
    }

    /// tick が起こした CoS の chat run を全部待つ（sleep しない）。
    async fn join_runs(&mut self) {
        let handles: Vec<_> = self
            .d
            .orchestration
            .launch_mut()
            .expect("launch")
            .running
            .drain()
            .map(|(_, h)| h)
            .collect();
        for handle in handles {
            tokio::time::timeout(std::time::Duration::from_secs(30), handle)
                .await
                .expect("run deadline")
                .expect("worker did not panic");
        }
    }

    fn chat_runs_in(&self, thread: &str) -> i64 {
        self.count(&format!(
            "SELECT COUNT(*) FROM chat_runs WHERE thread_id='{thread}'"
        ))
    }
}

/// 候補 1（root の完了のまとめ）: 停止中の案件の root が done になる（end の時点で走っていた review が drain の間に決着する）と、
/// `root_done_tick` が案件の CoS thread に事実の入力を置き、同じ tick の `claim_queued` が chat run を起こす。
#[tokio::test]
async fn after_end_chat_root_done_summary_of_a_paused_project_starts_no_cos_run() {
    let mut f = fixture(true);
    f.tick(); // 導入: root の完了の cursor と受信箱の cursor を今の末尾に置く。
    let (project, thread) = f.paused_project();
    f.done_root_in(project);
    f.tick();
    let started = f.chat_runs_in(&thread);
    f.join_runs().await;
    assert_eq!(
        started, 0,
        "a paused project's CoS thread started a chat run from the root-done summary"
    );
}

/// 候補 2（受信箱の件の一次対応）: 停止中の案件の task に人の待ちが出る（end の後の root の決着・controller の決定など）と、
/// `triage_ingest` が案件の CoS thread に件を入れ、同じ tick の `triage_launch` が一次対応の chat run を起こす。
#[tokio::test]
async fn after_end_chat_inbox_item_of_a_paused_project_starts_no_triage_run() {
    let mut f = fixture(true);
    f.tick();
    let (project, thread) = f.paused_project();
    f.question_in("end の後の問い", Some(project), None, vec![]);
    f.tick();
    let started = f.chat_runs_in(&thread);
    f.join_runs().await;
    assert_eq!(
        started, 0,
        "a paused project's CoS thread started a triage chat run from an inbox item"
    );
}
