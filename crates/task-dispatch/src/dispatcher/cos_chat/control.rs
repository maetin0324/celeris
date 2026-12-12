//! Durable CoS chat stop and ownerless-run reconciliation.
//!
//! The API only records an intent. The dispatcher signals the named worker's
//! process group; the worker task writes the terminal state after it exits.
//! Recovery uses the same daemon-instance evidence as task run takeover.

use std::time::Duration;

use task_core::SqliteStore;
use task_core::chat::{
    COS_RECOVER_KEY_PREFIX, ChatActor, ChatCard, ChatCardKind, ChatError, ChatPostMessageRequest,
    ChatPrelaunchReason, ChatRecoveryCause, ChatRun, ChatRunState, ChatSendMode,
    chat_run_state_is_terminal,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::launch::CosChatLaunch;
use super::sink::ChatStopIntent;
use crate::dispatcher::Dispatcher;

/// The reason recorded on a run that the dispatcher took over as an orphan.
pub(crate) const ORPHAN_TAKEOVER_REASON: &str = "orphan takeover; continuing in a new run";

/// Close a run that a human stop or interrupt ended. A run whose process never launched closes with
/// `stopped_before_launch` (ADR 2026-11-06-cos-run-launch-accounting-and-drain D4); a launched run
/// and a row from before launch tracking close plainly (their usage stays an unknown cost).
pub(super) fn close_stopped(
    store: &SqliteStore,
    run: &ChatRun,
    now: OffsetDateTime,
) -> Result<(), String> {
    let intent = stop_intent(run);
    if run.launched_at.is_none() {
        let text = match intent {
            ChatStopIntent::Stop => run.reason.as_deref().unwrap_or("stopped by human"),
            _ => "interrupted",
        };
        let closed = match intent {
            ChatStopIntent::Stop => store
                .chat_run_recover(&run.id, ChatRecoveryCause::HumanStop, text, now)
                .map(|_| ()),
            _ => store
                .chat_run_finish_prelaunch(
                    &run.id,
                    ChatRunState::Interrupted,
                    ChatPrelaunchReason::StoppedBeforeLaunch,
                    Some(text),
                    now,
                )
                .map(|_| ()),
        };
        match closed {
            Ok(()) => return Ok(()),
            // A legacy row (no launch tracking) closes plainly below.
            Err(ChatError::Conflict(_)) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    let state = if intent == ChatStopIntent::Stop {
        ChatRunState::Stopped
    } else {
        ChatRunState::Interrupted
    };
    store
        .chat_run_finish(&run.id, state, None, run.reason.as_deref(), now)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

impl CosChatLaunch {
    /// 枠待ち（`slot_wait.rs`）の run を起動しないまま閉じる。列挙の理由が書けない旧い行（追跡なし）は印なしの終了にする。
    /// `close_stopped`・`routes.rs` の `fail_routes` とは仕様が違う（cos-region.md の slot 節の比較）。
    pub(super) fn close_unlaunched(
        &mut self,
        run: &ChatRun,
        state: ChatRunState,
        prelaunch: ChatPrelaunchReason,
        text: &str,
        now: OffsetDateTime,
    ) {
        self.slot_waits.remove(&run.id);
        let result = self
            .store
            .chat_run_finish_prelaunch(&run.id, state, prelaunch, Some(text), now)
            .map(|_| ())
            .or_else(|_| {
                self.store
                    .chat_run_finish(&run.id, state, None, Some(text), now)
                    .map(|_| ())
            });
        if let Err(error) = result {
            tracing::warn!(%error, run_id = %run.id, "CoS slot wait close failed");
        }
        if state == ChatRunState::Failed
            && let Err(error) = self.store.chat_system_message_add_once(
                &run.thread_id,
                &format!("cos-route:{}:slot-wait-expired", run.id),
                &format!("CoS が返事できませんでした。理由: {text}"),
                &[],
                now,
            )
        {
            tracing::warn!(%error, run_id = %run.id, "CoS slot wait notice failed");
        }
        let _ = self.store.cos_run_credential_revoke(&run.id, now);
        self.triage.digest_due = true;
    }
}

pub(super) fn stop_intent(run: &ChatRun) -> ChatStopIntent {
    if run.reason.as_deref() == Some("stopped by human") {
        ChatStopIntent::Stop
    } else {
        ChatStopIntent::Interrupt
    }
}

/// Pause the queue and publish one durable human-review card for a run whose
/// pending operation may have reached an external system.
pub(super) fn pending_review(
    store: &SqliteStore,
    run: &ChatRun,
    now: OffsetDateTime,
) -> Result<(), String> {
    store
        .chat_run_stop(&run.thread_id, &run.id, now)
        .map_err(|e| e.to_string())?;
    let operations = store
        .cos_operation_pending_details_for_run(&run.id)
        .map_err(|e| e.to_string())?;
    let cards = operations
        .into_iter()
        .map(|operation| ChatCard {
            kind: ChatCardKind::Operation,
            id: operation.id.clone(),
            title: format!(
                "Review {} on {}:{}",
                operation.action, operation.target_kind, operation.target_id
            ),
            state: "pending".into(),
            href: format!("/cos/operations/{}", operation.id),
            actor: ChatActor::System,
            reason: Some("external side effect outcome unknown".into()),
            operation_id: Some(operation.id),
        })
        .collect::<Vec<_>>();
    store.chat_system_message_add_once(&run.thread_id,
        &format!("cos-review:{}", run.id),
        "An operation from the interrupted run may have taken effect. Confirm its outcome before resuming the queue.",
        &cards, now).map_err(|e| e.to_string())?;
    Ok(())
}

impl CosChatLaunch {
    /// Inspect the durable state on every tick, including after daemon restart.
    /// A missing local handle alone is never proof that the former owner died.
    pub(super) fn control_hook(&mut self, dispatcher: &Dispatcher) {
        let mut holders_gone = None;
        let ids = match self.store.chat_thread_ids_with_queued_or_open_run() {
            Ok(ids) => ids,
            Err(error) => {
                tracing::warn!(%error, "CoS control could not list threads");
                return;
            }
        };
        let threads: Vec<_> = ids
            .iter()
            .filter_map(|id| self.store.chat_thread_get(id).ok().flatten())
            .collect();
        {
            for thread in &threads {
                let Some(run_id) = thread.active_run_id.as_deref() else {
                    continue;
                };
                let run = match self.store.chat_run_get(&thread.id, run_id) {
                    Ok(run) => run,
                    Err(error) => {
                        tracing::warn!(%error, %run_id, "CoS control could not read run");
                        continue;
                    }
                };
                if let Some(handle) = self.running.get(&thread.id) {
                    if run.state == ChatRunState::Stopping && !handle.is_finished() {
                        // kill_tree is keyed by the exact run id. A late stop for an
                        // older run cannot signal a newer process in this thread.
                        task_worker::kill_tree(run_id, dispatcher.config.kill_grace);
                    }
                    continue;
                }
                if self
                    .retries
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .any(|retry| retry.run_id == run.id)
                {
                    continue;
                }
                // 枠待ちの run は worker が無くても所有者がいる（この daemon が tick ごとに選び直す）。
                if self.slot_waits.contains_key(&run.id) {
                    continue;
                }
                if !dispatcher.coord.accepting_new_work() || dispatcher.orphan_takeover.is_none() {
                    continue;
                }
                let gone = dispatcher.lease_holders_gone(&mut holders_gone, dispatcher.now_utc());
                let started = run
                    .started_at
                    .as_deref()
                    .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
                    .unwrap_or_else(|| dispatcher.now_utc());
                let ttl = Duration::from_secs(self.config.max_wall_secs)
                    .saturating_add(dispatcher.config.lease_grace);
                if !matches!(
                    crate::orphan::ownerless_run_decision(gone, started, ttl, dispatcher.now_utc()),
                    crate::orphan::OwnerlessRun::Close { .. }
                ) {
                    continue;
                }
                if let Err(error) = self.recover_orphan(&run, dispatcher.now_utc()) {
                    tracing::warn!(%error, %run_id, "CoS orphan recovery failed");
                }
                // Recovery can end a triage run after startup reconciliation,
                // without a local worker handle whose completion we can observe.
                self.triage.digest_due = true;
            }
        }
    }

    fn recover_orphan(&self, run: &ChatRun, now: OffsetDateTime) -> Result<(), String> {
        // ADR 2026-10-07-cos-live-fixes D4: a run whose terminal state was
        // recorded after the thread list was read is not an orphan. The final
        // guard is the transaction of `chat_run_takeover`; this read only keeps
        // the review card and the receipts message off finished runs.
        let current = self
            .store
            .chat_run_get(&run.thread_id, &run.id)
            .map_err(|e| e.to_string())?;
        if chat_run_state_is_terminal(current.state) {
            return Ok(());
        }
        let run = &current;
        let pending = self
            .store
            .cos_operation_pending_for_run(&run.id)
            .map_err(|e| e.to_string())?;
        if pending {
            // The operation may have escaped the process before its result was
            // recorded. Keep the queue paused and ask a human to reconcile it.
            pending_review(&self.store, run, now)?;
            self.store
                .chat_run_recover(
                    &run.id,
                    ChatRecoveryCause::DaemonRestart,
                    "operation outcome unknown; human review required",
                    now,
                )
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        // A human stop and an interrupt already have their intended queue state.
        // The latter's new message was committed in the same transaction as the
        // stop request and remains ahead of ordinary queued messages.
        if run.reason.as_deref() == Some("stopped by human") {
            self.store
                .chat_run_recover(
                    &run.id,
                    ChatRecoveryCause::HumanStop,
                    "stopped by human",
                    now,
                )
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if run.reason.as_deref() == Some("interrupt") {
            self.store
                .chat_run_recover(&run.id, ChatRecoveryCause::DaemonRestart, "interrupt", now)
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        let input = self.find_input(&run.thread_id, &run.input_message_id)?;
        let applied = self
            .store
            .cos_operation_applied_for_run(&run.id)
            .map_err(|e| e.to_string())?;
        let receipts = applied
            .iter()
            .take(50)
            .map(|operation| {
                format!(
                    "{} {} {}:{} (idempotency_key={})",
                    operation.id,
                    operation.action,
                    operation.target_kind,
                    operation.target_id,
                    operation.idempotency_key,
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        let more = if applied.len() > 50 {
            format!(
                "; {} more operation receipts remain in the thread audit",
                applied.len() - 50
            )
        } else {
            String::new()
        };
        if !applied.is_empty() {
            let receipts = format!(
                "Applied operations from interrupted run (do not reapply): {receipts}{more}"
            )
            .chars()
            .take(8_000)
            .collect::<String>();
            self.store
                .chat_system_message_add_once(
                    &run.thread_id,
                    &format!("cos-receipts:{}", run.id),
                    &receipts,
                    &[],
                    now,
                )
                .map_err(|e| e.to_string())?;
        }
        // The deterministic client id makes a retry after a crash idempotent.
        // `interrupt` gives this continuation priority over later queue input;
        // the full original input and attachments are delivered unchanged.
        // Partial output and operation receipts remain in DB history.
        // ADR 2026-10-07-cos-live-fixes D4: the terminal check, the continuation
        // and the interrupted state are one store transaction. A run that became
        // terminal meanwhile is left alone and no continuation run is queued.
        let continuation = ChatPostMessageRequest {
            client_message_id: format!("{COS_RECOVER_KEY_PREFIX}{}", run.id),
            text: input.text,
            attachment_ids: input.attachment_ids,
            reply_to_id: Some(run.input_message_id.clone()),
            mode: ChatSendMode::Interrupt,
            resume_queue: false,
            discussion_mode: None,
        };
        if run.launched_at.is_none() {
            // ADR 2026-11-06-cos-run-launch-accounting-and-drain D4-4: `launched_at` is written before the
            // spawn, so NULL means nothing spawned. The continuation is idempotent (its client id is the
            // run's), so it goes first: a crash between the two steps repeats both safely and never loses
            // the input. A legacy row (no launch tracking) closes plainly inside `chat_run_recover`.
            self.store
                .chat_message_post(&run.thread_id, &continuation, now)
                .map_err(|e| e.to_string())?;
            self.store
                .chat_run_recover(
                    &run.id,
                    ChatRecoveryCause::DaemonRestart,
                    ORPHAN_TAKEOVER_REASON,
                    now,
                )
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        let taken = self
            .store
            .chat_run_takeover(&run.id, &continuation, ORPHAN_TAKEOVER_REASON, now)
            .map_err(|e| e.to_string())?;
        if taken.is_none() {
            tracing::debug!(run_id = %run.id, "CoS run finished before takeover; nothing to recover");
        }
        Ok(())
    }
}
