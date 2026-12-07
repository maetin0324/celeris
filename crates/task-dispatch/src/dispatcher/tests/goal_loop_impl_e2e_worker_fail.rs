//! ADR 2026-12-06-goal-loop-controller-holder の付記「決定器の契約の修復」R1 の E2E（unit effects-e2e、接頭辞
//! `goal_loop_impl_e2e_b_`）。[`Pilot`]（一時 DB・本物の dispatcher の controller の tick・本物の TS bundle・仮想時刻・再起動）を使う。
//!
//! 守る不変条件（既存の試験では検出できない理由）:
//! - root が worker の run の失敗で retry（`max_retries`）を使い切って failed になる（snapshot の `failure_class` は `infra`）と、
//!   controller は来ない retry を待たず（`pc/infra-wait` が出ない）、`root_failed:<root>` で 1 回だけ聞く。受信箱の行は 1 件で、
//!   root・終わり方・分類・再開条件が載る。24 時間の仮想時刻の tick と再起動 2 回の後も重複 0、Outcome は open のまま。
//!   人が答えると試行の枠の内で次の試行の root を 1 本だけ起票する。
//!   既存の `goal_loop_impl_e2e_b_root_failed_keeps_outcome_open` は review の不合格（`failure_class` `review_failed`）で、
//!   `goal_loop_impl_e2e_a_root_failed_…` は取消（`cancelled`）で、worker の run の失敗の経路（`on_worker_finished`）を通らない。

use super::*;

impl Pilot {
    /// 決定器に渡るのと同じ組み立て（`task_ops::project_snapshot::build`）の snapshot の root の行。
    fn snapshot_root(&self, root: &Task) -> task_core::project_proposal::SnapshotRoot {
        use task_core::project_proposal::{SnapshotController, SnapshotLimits};
        let s = task_ops::project_snapshot::build(
            &self.store,
            self.p.id,
            task_ops::project_snapshot::SnapshotContext {
                controller: SnapshotController {
                    mode: "enabled".into(),
                    phase: "active".into(),
                    revision: 0,
                    human_epoch: 0,
                    retry_count: 0,
                    progress_epoch: 0,
                },
                decisions: Vec::new(),
                wakes: Vec::new(),
                limits: SnapshotLimits::default(),
                now: self.env.now(),
            },
        )
        .unwrap();
        s.roots
            .into_iter()
            .find(|r| r.id == root.id.to_string())
            .unwrap()
    }

    /// 本物の worker の run の失敗で root を failed にする: lease を取り（`acquire_lease` の `Trigger::Dispatch`）、run の結果
    /// （worker の `error`・retryable）を `on_worker_finished` に渡す。`max_retries` を使い切るまで繰り返し、run の間は 1 時間の
    /// 仮想時刻を流す（retry の間の root は進行中で、controller は聞かない）。run の数を返す。
    fn fail_by_worker_runs(&mut self, root: &Task) -> usize {
        for i in 1..=10 {
            assert_eq!(
                self.store.get(root.id).unwrap().unwrap().status,
                Status::Ready,
                "retry puts the root back to ready"
            );
            let run = ulid::Ulid::new().to_string();
            assert!(
                self.store
                    .acquire_lease(root.id, &run, Duration::from_secs(600))
                    .unwrap()
            );
            let result = Ok(RunOutcome {
                terminal: Terminal::Error {
                    message: format!("e2e: worker の run {i} が失敗した（exit 1）"),
                    retryable: true,
                    usage: None,
                },
                exit_code: Some(1),
            });
            self.d
                .as_mut()
                .unwrap()
                .on_worker_finished(root.id, run, ProviderId::from("fake"), result)
                .unwrap();
            if self.store.get(root.id).unwrap().unwrap().status == Status::Failed {
                return i;
            }
            self.run_until(self.secs() + HOUR);
            assert!(
                self.escalate_keys().is_empty(),
                "no question while the root retries: {:?}",
                self.rules()
            );
        }
        panic!("the root did not fail after 10 worker runs");
    }
}

/// (b) worker の run の失敗で failed の root: `pc/infra-wait` で待たず、`root_failed:<root>` を 1 回、受信箱の行 1 件
/// （root・理由・再開条件）、24 時間と再起動 2 回の後も重複 0・Outcome は open。答えると次の試行の root を 1 本起票する。
#[tokio::test]
async fn goal_loop_impl_e2e_b_root_run_failed_keeps_outcome_open() {
    let test = "goal_loop_impl_e2e_b_root_run_failed_keeps_outcome_open";
    let input = exp_b_group("unmet-a9-c08");
    let outcome = input.outcomes[0].0.clone();
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };
    let mut tl = TraceLog::new("root_run_failed", &input);
    p.run_until(HOUR);
    tl.sync(&p);
    let roots = p.roots();
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    let r1 = roots[0].clone();
    let runs = p.fail_by_worker_runs(&r1);
    let failed = p.store.get(r1.id).unwrap().unwrap();
    assert_eq!(failed.status, Status::Failed);
    let reason = p
        .store
        .events_for(r1.id)
        .unwrap()
        .into_iter()
        .rev()
        .find_map(|(_, e)| match e {
            Event::Transitioned {
                to: Status::Failed,
                reason,
                ..
            } => Some(reason),
            _ => None,
        })
        .unwrap();
    assert_eq!(reason, Trigger::WorkerError { retryable: true }.name());
    tl.terminal(
        &p,
        &r1,
        "failed",
        "worker の run の失敗（retry を使い切った）",
    );
    p.external(&format!("failed-{}", r1.id));
    p.run_with_restarts(&mut tl);
    let rules = p.rules();
    assert!(!rules.iter().any(|r| r.contains("infra-wait")), "{rules:?}");
    let k1 = format!("root_failed:{}", r1.id);
    assert_eq!(p.escalate_keys(), vec![k1.clone()], "{rules:?}");
    // 決定器に渡る snapshot（`task_ops::project_snapshot::build`。判断の記録は入力の sha256 だけを持つ）で、root の
    // `failure_class` は `infra`。
    let seen = p.snapshot_root(&r1);
    assert_eq!(seen.failure_class.as_deref(), Some("infra"), "{seen:?}");
    assert_eq!(seen.status, "failed");
    let inbox = p.inbox();
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    let text = format!("{} {}", inbox[0].title, inbox[0].summary);
    for want in [
        r1.id.to_string(),
        "failed".into(),
        "分類 infra".into(),
        format!("Outcome {outcome} は未達のまま"),
        "再開の条件".into(),
        RESUME.into(),
        k1.clone(),
    ] {
        assert!(text.contains(&want), "{want}: {text}");
    }
    assert_outcome_held(&p);
    assert_eq!(p.roots().len(), 1, "no attempt before the answer");
    let before_answer = rules.clone();
    // 人が答える: 試行の枠（既定 2）が残るので次の試行の root を 1 本起票する。
    tl.answered(&p, &k1);
    let after = p.answer_and_watch(&k1);
    tl.sync(&p);
    assert!(
        after.iter().any(|r| r == "pc/root-ended/answered"),
        "{after:?}"
    );
    let roots = p.roots();
    assert_eq!(roots.len(), 2, "one next attempt: {after:?}");
    assert_ne!(roots[1].id, r1.id);
    assert_eq!(p.inbox().len(), 1, "no new inbox row after the answer");
    assert_outcome_held(&p);
    let checked = tl.check(&p, &input);
    p.record_b(
        test,
        json!({"input": "exp-b unmet-a9-c08", "root_end": "failed", "root_end_reason": reason,
               "worker_runs": runs, "root_attempts": failed.attempts, "failure_class": seen.failure_class,
               "rules_before_answer": before_answer, "answered": [k1], "rules_after_answer": after,
               "roots": roots.len(), "trace": checked}),
    );
}
