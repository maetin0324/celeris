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
//!
//! leaf fix-chat（記録 `pivot-fix5/fix-chat.md`、付記 2026-12-12（pivot-fix5）D2）が足した試験: (a) 停止の前に積まれ停止の後に
//! claim される入力（試行 1 の run 19 の並び）、(b) 停止中の人の発言、(c) 再開の後の保留した入力、(d) 起動しなかった run の続き
//! （`cos-recover:`）は元の入力の author で決まる。守る不変条件: 停止中の案件の CoS thread は author のある入力からだけ chat run を
//! 起こし、他の入力は消さずに queue・pending に残して再開の後に claim する。既存の試験で検出できない理由: 上の 2 件は停止の後に
//! 積んだ入力だけを見る（積む口で止める直しでも通る）。人の発言・再開・続きは見ない。

use super::*;
use task_core::chat::{COS_RECOVER_KEY_PREFIX, ChatPostMessageRequest, ChatRunState, ChatSendMode};

impl Fixture {
    /// 案件と案件の CoS thread を作る（案件は active）。
    fn project_thread(&self) -> (task_core::ProjectId, String) {
        let thread = crate::test_support::project_cos_thread(&self.store, "pivot");
        let project: task_core::ProjectId = self
            .count_text("SELECT project_id FROM chat_threads WHERE kind='project'")
            .parse()
            .expect("project id");
        (project, thread)
    }

    /// 案件の状態を書く（driver の `pause_after_end`・再開と同じ `projects.status`。`project_set_status_tx`）。
    fn set_project_status(&self, project: task_core::ProjectId, status: task_core::ProjectStatus) {
        assert!(
            self.store
                .write_tx(|tx| SqliteStore::project_set_status_tx(tx, project, status))
                .expect("status")
        );
    }

    /// 案件と案件の CoS thread を作り、案件を止める（driver の `pause_after_end` と同じ状態）。
    fn paused_project(&self) -> (task_core::ProjectId, String) {
        let (project, thread) = self.project_thread();
        self.set_project_status(project, task_core::ProjectStatus::Paused);
        (project, thread)
    }

    /// 人の発言（API と同じ `chat_message_post_as`。author `human:web`）。message の id を返す。
    fn person_says(&self, thread: &str, key: &str) -> String {
        self.post_input(thread, key, None, ChatSendMode::Queue, Some("human:web"))
    }

    fn post_input(
        &self,
        thread: &str,
        key: &str,
        reply_to: Option<&str>,
        mode: ChatSendMode,
        author: Option<&str>,
    ) -> String {
        let req = ChatPostMessageRequest {
            client_message_id: key.into(),
            text: format!("{key} の本文"),
            attachment_ids: vec![],
            reply_to_id: reply_to.map(str::to_owned),
            mode,
            resume_queue: false,
            discussion_mode: None,
        };
        let now = self.d.now_utc();
        let posted = match author {
            Some(author) => self.store.chat_message_post_as(thread, &req, author, now),
            None => self.store.chat_message_post(thread, &req, now),
        };
        posted.expect("post").response.message.id
    }

    /// thread の queue に残る root の完了のまとめと、thread の pending の受信箱の件の数。
    fn held_in(&self, thread: &str) -> (i64, i64) {
        (
            self.count(&format!(
                "SELECT COUNT(*) FROM chat_messages WHERE thread_id='{thread}' AND state='queued' \
                 AND client_message_id LIKE 'root-done:%'"
            )),
            self.count(&format!(
                "SELECT COUNT(*) FROM cos_inbox_items WHERE thread_id='{thread}' AND state='pending'"
            )),
        )
    }

    /// 最も新しい chat run の入力の `client_message_id`（一次対応の claim の message は NULL）。
    fn last_run_input_key(&self, thread: &str) -> String {
        self.count_text(&format!(
            "SELECT COALESCE(m.client_message_id,'triage') FROM chat_runs r \
             JOIN chat_messages m ON m.id=r.input_message_id WHERE r.thread_id='{thread}' \
             ORDER BY r.started_at DESC, r.rowid DESC LIMIT 1"
        ))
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

/// (a) 試行 1 の run 19 の並び: thread の run（run 18、この process の外で claim 済み）が生きている間に root の完了のまとめと受信箱の件が
/// 積まれ、案件が止まり、run 18 が終わる。次の tick は保留した入力から run を起こさず、入力は queue・pending に残る。
#[tokio::test]
async fn after_end_chat_input_queued_before_the_pause_starts_no_run_after_it() {
    let mut f = fixture(true);
    f.tick();
    let (project, thread) = f.project_thread();
    f.person_says(&thread, "h-before-end");
    let now = f.d.now_utc();
    f.store
        .chat_run_claim_next(&thread, "run-18", &serde_json::json!({}), now)
        .expect("claim")
        .expect("run 18");
    f.done_root_in(project);
    f.question_in("end の前の問い", Some(project), None, vec![]);
    f.tick();
    assert_eq!(f.chat_runs_in(&thread), 1, "run 18 holds the thread");
    assert_eq!(
        f.held_in(&thread),
        (1, 1),
        "the summary and the item wait behind run 18"
    );
    f.set_project_status(project, task_core::ProjectStatus::Paused);
    let now = f.d.now_utc();
    f.store
        .chat_run_finish("run-18", ChatRunState::Completed, Some("ok"), None, now)
        .expect("finish run 18");
    f.tick();
    f.tick();
    let started = f.chat_runs_in(&thread);
    f.join_runs().await;
    assert_eq!(
        started, 1,
        "input queued before the pause started a chat run after it"
    );
    assert_eq!(f.held_in(&thread), (1, 1), "the held input is kept");
}

/// (b) 停止中でも人の発言から run が起きる。保留中の root の完了のまとめより先に claim され、まとめは queue に残る。
#[tokio::test]
async fn after_end_chat_human_message_of_a_paused_project_still_starts_a_run() {
    let mut f = fixture(true);
    f.tick();
    let (project, thread) = f.paused_project();
    f.done_root_in(project);
    f.tick();
    assert_eq!(f.chat_runs_in(&thread), 0);
    f.person_says(&thread, "h-while-paused");
    f.tick();
    let started = f.chat_runs_in(&thread);
    f.join_runs().await;
    assert_eq!(
        started, 1,
        "a person's message in a paused project started no run"
    );
    assert_eq!(f.last_run_input_key(&thread), "h-while-paused");
    assert_eq!(f.held_in(&thread), (1, 0), "the summary stays queued");
}

/// (c) 再開の後の tick は保留した入力を今の順で claim する: queue の root の完了のまとめ、その run の後に受信箱の件。
#[tokio::test]
async fn after_end_chat_held_input_runs_after_the_resume() {
    let mut f = fixture(true);
    f.tick();
    let (project, thread) = f.paused_project();
    f.done_root_in(project);
    f.question_in("停止中の問い", Some(project), None, vec![]);
    f.tick();
    assert_eq!(f.chat_runs_in(&thread), 0);
    assert_eq!(f.held_in(&thread), (1, 1));
    f.set_project_status(project, task_core::ProjectStatus::Active);
    f.tick();
    assert_eq!(
        f.chat_runs_in(&thread),
        1,
        "the held summary did not run after the resume"
    );
    assert!(f.last_run_input_key(&thread).starts_with("root-done:"));
    f.join_runs().await;
    f.tick();
    assert_eq!(
        f.chat_runs_in(&thread),
        2,
        "the held item did not run after the resume"
    );
    assert_eq!(f.last_run_input_key(&thread), "triage");
    f.join_runs().await;
    assert_eq!(f.held_in(&thread), (0, 0), "nothing is left held");
}

/// (d) 起動しなかった run の続き（`cos-recover:`、author 無し）は元の入力の author で決まる: 人の発言の続きは停止中も claim し、
/// author の無い入力の続きは保留する。
#[tokio::test]
async fn after_end_chat_recovery_continuation_follows_its_origin_while_paused() {
    let f = fixture(true);
    let (project, thread) = f.project_thread();
    let claim = |run: &str| {
        f.store
            .chat_run_claim_next(&thread, run, &serde_json::json!({}), f.d.now_utc())
            .expect("claim")
    };
    let interrupt = |run: &str| {
        f.store
            .chat_run_finish(run, ChatRunState::Interrupted, None, None, f.d.now_utc())
            .expect("interrupt");
    };
    let daemon_input = f.post_input(&thread, "daemon-input", None, ChatSendMode::Queue, None);
    claim("r0").expect("r0");
    interrupt("r0");
    let lost_daemon = format!("{COS_RECOVER_KEY_PREFIX}r0");
    f.post_input(
        &thread,
        &lost_daemon,
        Some(&daemon_input),
        ChatSendMode::Interrupt,
        None,
    );
    f.set_project_status(project, task_core::ProjectStatus::Paused);
    assert!(
        claim("r1").is_none(),
        "the continuation of a daemon input ran while paused"
    );
    let human = f.person_says(&thread, "h-lost");
    let run = claim("r1").expect("a person's message is claimed while paused");
    assert_eq!(run.input_message_id, human);
    interrupt("r1");
    let lost_human = format!("{COS_RECOVER_KEY_PREFIX}r1");
    let continuation = f.post_input(
        &thread,
        &lost_human,
        Some(&human),
        ChatSendMode::Interrupt,
        None,
    );
    let run = claim("r2").expect("the continuation of a person's message is claimed while paused");
    assert_eq!(run.input_message_id, continuation);
    interrupt("r2");
    let again = format!("{COS_RECOVER_KEY_PREFIX}r2");
    let chained = f.post_input(
        &thread,
        &again,
        Some(&continuation),
        ChatSendMode::Interrupt,
        None,
    );
    let run = claim("r3").expect("a continuation of a continuation follows the chain");
    assert_eq!(run.input_message_id, chained);
}
