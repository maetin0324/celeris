//! tick ループ本体。SIGINT/SIGTERM・役割の変化・管理の委譲をここで受ける。

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use task_core::InstanceRole;
use task_dispatch::{Dispatcher, TickReport};
use time::OffsetDateTime;

use super::admin::handle_admin_request;
use super::clusters::ClusterMasters;
use super::run::RoleState;
use crate::{
    Config, DaemonError, Exit, RunOptions, accounts_admin, cluster_admin, delivery, doc_gardener,
    instance, knowledge_curation, knowledge_gc, knowledge_maint, notify, reports,
};

/// tick ループ。SIGINT/SIGTERM で停止する。`admin_rx` があれば `POST /api/v1/reload` /
/// daemon 管理操作も同じループで受ける。
pub(crate) async fn tick_loop(
    dispatcher: &mut Dispatcher,
    config: &mut Config,
    opts: RunOptions,
    mut admin_rx: Option<tokio::sync::mpsc::Receiver<task_api::AdminRequest>>,
    // ADR-0032 D2: celeris が張った ssh master の置き場所。ここが持っている間だけ接続が生きる。
    cluster_masters: ClusterMasters,
    // ADR-0040 D4: インスタンスの役割（`active` / `standby` / `draining` / `verify`）。
    roles: &mut RoleState,
) -> Result<Exit, DaemonError> {
    // ADR-0022 D2: `check` は spawn した先で終わるので、結果をここへ戻してスナップショットに載せる。
    // ADR-0024 D5〜D7: アカウントの確認・ログイン中継も同様に、spawn した先の結果をここへ戻す。
    let (account_tx, mut account_rx) =
        tokio::sync::mpsc::channel::<accounts_admin::AccountAdminEvent>(16);
    let mut codex_usage_checks = accounts_admin::UsageChecks::default();
    let mut model_discovery_ticker = crate::model_discovery::DiscoveryTicker::default();
    let login_sessions = accounts_admin::new_sessions();
    // ADR-0025 D5: codex のログイン中継（別の流儀なので別のマップ）。
    let codex_login_sessions = accounts_admin::new_codex_sessions();
    // ADR-0032 D4: クラスタ接続の中継（進行中のセッションと、celeris が保持している ssh master）。
    let (cluster_tx, mut cluster_rx) =
        tokio::sync::mpsc::channel::<cluster_admin::ClusterConnectPending>(16);
    let cluster_sessions: cluster_admin::ClusterConnectSessions = Default::default();
    // ADR-0037 D3 / B1: 通知。判定はこのループの中で同期に、送信は `tokio::spawn` で（tick を止めない）。
    // 送信の結果は `notify_rx` に戻り、**次の tick の先頭**で `notifications` に書かれる。
    let (notify_tx, mut notify_rx) = tokio::sync::mpsc::channel::<notify::SendResult>(64);
    let notify_client = notify::client();
    let notify_secrets_dir = config.secrets.as_ref().map(|s| s.dir.clone());
    let notify_interval = Duration::from_secs(config.notify.interval_secs);
    let mut notify_in_flight: HashSet<task_core::NotificationId> = HashSet::new();
    let mut notify_pending: Vec<task_core::Notification> = Vec::new();
    // ADR 2026-10-29-stagnation-triage-notify-wiring D2: CoS rows held because the stagnation check
    // was unknown. Skipped so they do not block the rows behind them; retried once it is known.
    let mut notify_held: HashSet<task_core::NotificationId> = HashSet::new();
    let mut notify_last: Option<std::time::Instant> = None;
    // ADR-0037 D5: 429 が返っている間は次の送信を控える（`Retry-After` 秒）。
    let mut notify_blocked_until: Option<std::time::Instant> = None;
    // ADR 2026-10-14-local-machine-settings D5: 足回りの resolver は dispatcher と同じものを使う。
    let workspace_roots = dispatcher.config().workspace_roots.clone();
    let triage_store = task_core::SqliteStore::open_client(&config.db.path).map(|(store, _)| store);
    let triage_ready = if roles.role.get() == InstanceRole::Verify {
        false
    } else if let Ok(store) = &triage_store {
        let view = task_ops::view::ViewContext {
            workspace_roots: workspace_roots.clone(),
            retry_backoff_base: Duration::from_secs(config.retry_backoff_base_secs),
            retry_backoff_max: Duration::from_secs(config.retry_backoff_max_secs),
            max_requeues: config.max_requeues,
            clusters: config.cluster_view_infos(),
        };
        match notify::triage::cutover(store, &view, OffsetDateTime::now_utc()) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%error, "notify: CoS route cutover failed");
                false
            }
        }
    } else if let Err(error) = &triage_store {
        tracing::warn!(%error, "notify: CoS outbox store unavailable");
        false
    } else {
        false
    };
    let tick = config.tick();
    let _stranded_sweep =
        crate::daemon::stranded_sweep::spawn(dispatcher.store(), roles.role.clone());
    // ADR 2026-10-27-unblocks-reopen-on-promotion D2: 修正を含む release の昇格で待っている task を再開する。
    let _unblocks_sweep = crate::daemon::unblocks_sweep::spawn(
        dispatcher.store(),
        roles.role.clone(),
        config.selfdeploy.releases_dir.clone(),
    );
    // 境界 ADR 2026-11-02 付記 S5-7: script の自動の戻し・無効化・停止の記録を受信箱 `script_control` に出す。
    // 停止基準の見回り（検証の外の副作用で全体を止める・進む条件の判定）は SQLite の store を直接読む。
    let script_guard_store = match task_core::SqliteStore::open_client(&config.db.path) {
        Ok((store, _)) => Some(Arc::new(store)),
        Err(error) => {
            tracing::warn!(%error, "script guard: store unavailable; the guard sweep is skipped");
            None
        }
    };
    let _script_inbox = crate::daemon::script_guard::spawn(
        dispatcher.store(),
        script_guard_store,
        roles.role.clone(),
    );
    // ADR 2026-10-11 D3: enforce の guardrail 判定（間隔は `INTERVAL`。判定は決定的で LLM を呼ばない）。
    let mut guardrail_ticker = crate::daemon::routing_guardrail::Ticker::default();
    let mut balance_guard_ticker = crate::daemon::routing_guardrail::Ticker::default();
    let mut completion_evidence_ticker = crate::daemon::routing_guardrail::Ticker::default();
    // ADR 2026-10-15-jev-wire D3: `[jev] enabled` のときだけ作る分類段（reload で設定が変われば作り直す）。
    let mut classify_tick: Option<crate::daemon::classify_tick::ClassifyTick> = None;
    let mut classify_built_for: Option<crate::config::JevSectionConfig> = None;
    let mut ticks: u64 = 0;
    // ADR-0040 D4: 手元の run とレビューの数（drain の判定に使う。最後の tick の値）。
    let mut in_flight: usize = 0;
    let delivery_writes = Arc::new(crate::delivery_writes::DeliveryWrites::default());
    let delivery_flight = Arc::new(crate::single_flight::SingleFlight::default());
    let gardener_flight = Arc::new(crate::single_flight::SingleFlight::default());
    tracing::info!(db = %config.db.path.display(), workspace_root = %workspace_roots.unpinned_root().display(), max_concurrency = dispatcher.max_concurrency(), tick_ms = config.tick_ms, role = %roles.role.get(), "celeris started");

    let mut sigterm =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    // ADR-0015 D2: tick の所要時間を測り、遅い tick を警告する（止まっているのがディスパッチャか API かの切り分け用）。
    let slow_tick = std::cmp::max(Duration::from_secs(1), tick * 2);
    // 付記 S5-8（P1-C）: TS 制御層の同期の待ちの集計を `SCRIPT_TICK_WAIT_LOG_INTERVAL` ごとに 1 行出す。
    let mut script_tick_wait_logged = std::time::Instant::now();
    loop {
        // ADR-0040 D4: 役割の判断は毎 tick の**いちばん最初**に行う（`active` が引き継ぎを求められたら
        // **同じ tick で** listener を閉じ、dispatch と裏方を止めるため）。DB が一時的に読めなくても
        // デーモンは止めない（次の tick でやり直す）。
        if let Some(exit) =
            supervise_role(dispatcher, roles, in_flight, &delivery_writes, ticks).await?
        {
            return Ok(exit);
        }
        let role = roles.role.get();
        // ADR-0040 D3 / D4: tick の裏方（報告の圧縮・途中目標レビュー・通知）を動かすのは `active` だけ。
        // `standby` はまだ自分の番ではなく、`draining` は手元の run の面倒だけ見る。`verify` は何もしない。
        if role == InstanceRole::Active {
            codex_usage_checks.poll(config, dispatcher, account_tx.clone());
            // ADR 2026-10-06 D4: 利用可能モデルの発見（throttle 付き。取得は spawn した先で、tick を止めない）。
            {
                let now = OffsetDateTime::now_utc().unix_timestamp();
                if model_discovery_ticker.due(config.model_catalog.refresh_interval_seconds, now) {
                    model_discovery_ticker.tick(dispatcher.store(), config, now, |_| {});
                }
            }
            // ADR-0024 D7 / B1: 10 分を超えたログイン中継を打ち切る（tick をブロックしない軽い処理）。
            // `expire_stale_logins` はチャネルを使わない（このループ自身が drain するチャネルへ `await` で
            // 送るとデッドロックしうるため）。打ち切った id は戻り値で受け取り、ここで直接反映する。
            for id in
                accounts_admin::expire_stale_logins(&login_sessions, accounts_admin::LOGIN_EXPIRY)
                    .await
            {
                dispatcher.set_account_login_pending(
                    task_core::AccountAdapter::ClaudeCode,
                    &id,
                    false,
                );
            }
            // ADR-0025 D5: codex も同様に 15 分で打ち切り、完了したものはポーリングで検知する（どちらもチャネルを
            // 使わない。B1 と同じ理由）。
            for id in accounts_admin::expire_stale_codex_logins(
                &codex_login_sessions,
                accounts_admin::LOGIN_EXPIRY_CODEX,
            )
            .await
            {
                dispatcher.set_account_login_pending(task_core::AccountAdapter::Codex, &id, false);
            }
            for (id, ok) in accounts_admin::poll_codex_logins(&codex_login_sessions).await {
                if ok {
                    dispatcher.record_account_login(task_core::AccountAdapter::Codex, &id);
                }
                dispatcher.set_account_login_pending(task_core::AccountAdapter::Codex, &id, false);
            }
            // ADR-0032 D4 / B1: 放置されたクラスタ接続のセッションも同じ規約で畳む（チャネルを使わない）。
            for id in cluster_admin::expire_stale_cluster_sessions(
                &cluster_sessions,
                cluster_admin::SESSION_EXPIRY,
            )
            .await
            {
                dispatcher.cluster().set_cluster_connect_pending(&id, false);
            }
            // ADR-0033 D3 / B1: 報告の圧縮（まとめの run を起こすかの決定的な判断）。チャネルには送らず、
            // tick の直前にストアを見るだけ（LLM もワーカーも起動しない。起動するのは次の tick の dispatch）。
            {
                let store = dispatcher.store();
                match reports::schedule_report_compaction(
                    store.as_ref(),
                    &config.reports,
                    &config.role_specs(),
                    &config.genre_specs(),
                    OffsetDateTime::now_utc(),
                ) {
                    Ok(created) if !created.is_empty() => {
                        tracing::info!(count = created.len(), "reports: compaction runs scheduled");
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::warn!(error = %e, "reports: could not schedule the compaction runs")
                    }
                }
            }
            {
                let store = dispatcher.store();
                delivery::spawn_pass(
                    store,
                    config.clone(),
                    &delivery_flight,
                    Arc::clone(&delivery_writes),
                    dispatcher.repo_facts(),
                );
            }
            {
                // ADR 2026-10-11-llm-source-model-routing-evaluation D3: enforce の genre×harness の
                // guardrail を判定し、止める条件に当たったら shadow へ戻す（event と受信箱の通知）。
                let now = OffsetDateTime::now_utc();
                if guardrail_ticker.due(crate::daemon::routing_guardrail::INTERVAL, now) {
                    match crate::daemon::routing_guardrail::tick(dispatcher, config, now) {
                        Ok(report) if report.reverted > 0 || report.notices > 0 => {
                            tracing::info!(
                                evaluated = report.evaluated,
                                reverted = report.reverted,
                                notices = report.notices,
                                skipped_no_evidence = report.skipped_no_evidence,
                                "routing guardrail: stage changes recorded"
                            );
                        }
                        Ok(_) => {}
                        Err(e) => {
                            tracing::warn!(error = %e, "routing guardrail: tick failed");
                        }
                    }
                }
            }
            {
                // ADR 2026-10-22 D2/D7: harness 残量切替の guardrail と、完了単位の根拠表の更新。
                let now = OffsetDateTime::now_utc();
                if balance_guard_ticker
                    .due(crate::daemon::completion_evidence_tick::GUARD_INTERVAL, now)
                {
                    match crate::daemon::completion_evidence_tick::guard(dispatcher, config, now) {
                        Ok(report) if !report.tripped.is_empty() => {
                            tracing::info!(classes = ?report.tripped, "harness balance guardrail: stopped");
                        }
                        Ok(_) => {}
                        Err(e) => {
                            tracing::warn!(error = %e, "harness balance guardrail: tick failed")
                        }
                    }
                }
                if completion_evidence_ticker.due(
                    crate::daemon::completion_evidence_tick::EVIDENCE_INTERVAL,
                    now,
                ) {
                    match crate::daemon::completion_evidence_tick::evidence_tick(
                        dispatcher.store().as_ref(),
                        now,
                    ) {
                        Ok(rows) if rows > 0 => {
                            tracing::info!(rows, "routing evidence refreshed from completions");
                        }
                        Ok(_) => {}
                        Err(e) => tracing::warn!(error = %e, "routing evidence refresh failed"),
                    }
                }
            }
            // ADR-0038 D1 の途中目標の判定 run（`milestone_review::schedule`）は ADR-0079 D13（Phase R5a）で廃止。
            // ADR-0047 D4 / B1（Phase 62）: 知識の自動メンテナンス。判断は決定的（ストアと KB のファイルを
            // 見るだけ）で、LLM が動くのは `langmem` アダプタが起こす python プロセスの中だけ。
            // ADR-0131 付記 D10（Phase job-curation）: 終端タスクから知識整理 task は作らない（日次 job に
            // 寄せた）。ここに残るのは移行中の run の後始末だけ:
            // 1. 失敗した知識整理 run を一度だけ作り直す（`retry_failed`）。
            // 2. `knowledge_runs` が `scheduled` のまま終端になった run を見つけて KB へ適用する。
            {
                let store = dispatcher.store();
                let now = OffsetDateTime::now_utc();
                let memory_dir = config
                    .memory
                    .as_ref()
                    .map(|m| task_worker::MemoryDir::new(&m.dir));
                let _gardener = doc_gardener::spawn_pass(
                    Arc::clone(&store),
                    &config.docs_maintenance,
                    &workspace_roots,
                    config.role_specs(),
                    config.genre_specs(),
                    now,
                    &gardener_flight,
                );
                let gc_state = config.db.path.with_extension("knowledge-gc.json");
                if let Err(e) = knowledge_gc::tick(
                    store.as_ref(),
                    &config.knowledge.root,
                    &gc_state,
                    &workspace_roots,
                    &config.knowledge.gc,
                    &config.role_specs(),
                    &config.genre_specs(),
                    now,
                ) {
                    tracing::warn!(error = %e, "knowledge GC: tick failed; continuing dispatch");
                }
                // ADR-0052 D3（Phase 64）: 失敗した知識整理 run を**一度だけ**作り直す（`retried_at`）。
                // 2 回目が `langmem`（`[knowledge.langmem]` の接続先）で走るか cheap の汎用ハーネスで走るかは
                // dispatch 時の接続先（proxy）の到達性の検査が決める（ADR-0132 D4）。
                match knowledge_maint::retry_failed(
                    store.as_ref(),
                    &config.knowledge.root,
                    config.knowledge.langmem.enabled,
                    config.knowledge.langmem.max_related_pages,
                    memory_dir.as_ref(),
                    &config.role_specs(),
                    &config.genre_specs(),
                    now,
                ) {
                    Ok(retried) if !retried.is_empty() => {
                        tracing::info!(
                            count = retried.len(),
                            "knowledge: failed maintenance runs retried (once)"
                        );
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::warn!(error = %e, "knowledge: could not retry the failed maintenance runs")
                    }
                }
                // ADR-0131 付記 D10 (2)(5)(6): 日次整理 job の task の入力準備・終端の検証・承認後の反映・
                // 1 日 1 件の報告（決定的。LLM は呼ばない）。
                let curation_view = task_ops::view::ViewContext {
                    workspace_roots: workspace_roots.clone(),
                    retry_backoff_base: Duration::from_secs(config.retry_backoff_base_secs),
                    retry_backoff_max: Duration::from_secs(config.retry_backoff_max_secs),
                    max_requeues: config.max_requeues,
                    clusters: config.cluster_view_infos(),
                };
                match knowledge_curation::tick(
                    store.as_ref(),
                    &config.knowledge.root,
                    &knowledge_curation::state_path(&config.db.path),
                    &curation_view,
                    now,
                ) {
                    Ok(o)
                        if !(o.prepared.is_empty()
                            && o.reported.is_empty()
                            && o.applied.is_empty()) =>
                    {
                        tracing::info!(
                            prepared = o.prepared.len(),
                            reported = o.reported.len(),
                            applied = o.applied.len(),
                            "knowledge curation: daily job progressed"
                        );
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::warn!(error = %e, "knowledge curation: tick failed; continuing dispatch")
                    }
                }
                if config.knowledge.langmem.enabled {
                    match knowledge_maint::apply_finished(
                        store.as_ref(),
                        &config.knowledge.root,
                        &workspace_roots,
                        now,
                    ) {
                        Ok(applied) if applied > 0 => {
                            tracing::info!(count = applied, "knowledge: maintenance runs applied");
                        }
                        Ok(_) => {}
                        Err(e) => {
                            tracing::warn!(error = %e, "knowledge: could not apply finished maintenance runs")
                        }
                    }
                }
            }
            // ADR-0037 D1/D3 / B1: 通知。ここもチャネルには送らず、その場で store を見るだけ（LLM もワーカーも
            // 起動しない）。実際の POST だけが `tokio::spawn` の先で走る。
            {
                let store = dispatcher.store();
                let now = OffsetDateTime::now_utc();
                // 1. 前の tick で spawn した送信の結果を書く。429 は attempts に数えず、
                //    `Retry-After` の間だけ次の送信を控える（ADR-0037 D5）。
                while let Ok(result) = notify_rx.try_recv() {
                    for id in &result.ids {
                        notify_in_flight.remove(id);
                    }
                    if let notify::SendOutcome::RateLimited(wait) = &result.outcome {
                        notify_blocked_until = Some(std::time::Instant::now() + *wait);
                    }
                    if let Err(e) = notify::record(store.as_ref(), &notify_pending, &result, now) {
                        tracing::warn!(error = %e, "notify: could not record the send result");
                    }
                }
                // 2. `interval_secs` ごとに判定し、1 tick に最大 1 通だけ送る（ADR-0037 D5）。
                let due = notify_last
                    .map(|t| t.elapsed() >= notify_interval)
                    .unwrap_or(true)
                    && notify_blocked_until
                        .map(|t| std::time::Instant::now() >= t)
                        .unwrap_or(true);
                if due {
                    notify_last = Some(std::time::Instant::now());
                    let view = task_ops::view::ViewContext {
                        workspace_roots: workspace_roots.clone(),
                        retry_backoff_base: Duration::from_secs(config.retry_backoff_base_secs),
                        retry_backoff_max: Duration::from_secs(config.retry_backoff_max_secs),
                        max_requeues: config.max_requeues,
                        clusters: config.cluster_view_infos(),
                    };
                    match store.notification_pending() {
                        Ok(pending) => {
                            // Legacy rows are retired by the cos_v1 cutover transaction.
                            let legacy: Vec<_> = pending
                                .iter()
                                .filter(|n| {
                                    !matches!(
                                        n.kind,
                                        task_core::NotificationKind::CosEscalation
                                            | task_core::NotificationKind::CosFallback
                                            | task_core::NotificationKind::RootDoneSummary
                                    )
                                })
                                .cloned()
                                .collect();
                            if triage_ready
                                && let Err(e) =
                                    notify::discard_pending(store.as_ref(), &legacy, now)
                            {
                                tracing::warn!(error = %e, "notify: could not retire legacy rows");
                            }
                            let stagnation = dispatcher.stagnation_snapshot();
                            if stagnation.is_some() {
                                notify_held.clear();
                            }
                            let available: Vec<_> = pending
                                .iter()
                                .filter(|n| {
                                    !notify_in_flight.contains(&n.id)
                                        && !notify_held.contains(&n.id)
                                })
                                .cloned()
                                .collect();
                            if triage_ready
                                && let Some(mut batch) = notify::select_routes_batch(&available)
                                && let Some(row) =
                                    available.iter().find(|n| batch.ids.contains(&n.id))
                            {
                                match &triage_store {
                                    Ok(outbox) => {
                                        // The root-done summary has no source wait to re-check: its body
                                        // was fixed when the row was created (ADR 2026-10-15 D5).
                                        let sendable = if row.kind
                                            == task_core::NotificationKind::RootDoneSummary
                                        {
                                            Ok(notify::triage::Sendable::Send)
                                        } else {
                                            notify::triage::withdraw_if_resolved(
                                                outbox,
                                                &config.db.path,
                                                &view,
                                                stagnation.as_ref(),
                                                row,
                                                now,
                                            )
                                        };
                                        match sendable {
                                            Ok(notify::triage::Sendable::Send) => {
                                                match notify::triage::render(row, &config.notify) {
                                                    Ok(content) => {
                                                        batch.content = content;
                                                        match (
                                                            notify::webhook_url(
                                                                notify_secrets_dir.as_deref(),
                                                                &config
                                                                    .notify
                                                                    .discord_webhook_secret,
                                                            ),
                                                            notify_client.as_ref(),
                                                        ) {
                                                            (Some(url), Some(client)) => {
                                                                notify_in_flight.insert(row.id);
                                                                notify::spawn_send(
                                                                    client.clone(),
                                                                    url,
                                                                    &batch,
                                                                    notify_tx.clone(),
                                                                );
                                                            }
                                                            _ => {
                                                                let failure = notify::SendResult {
                                                                    ids: batch.ids,
                                                                    outcome:
                                                                        notify::SendOutcome::Failed(
                                                                            notify::NOT_CONFIGURED
                                                                                .into(),
                                                                        ),
                                                                };
                                                                if let Err(error) = notify::record(
                                                                    store.as_ref(),
                                                                    &pending,
                                                                    &failure,
                                                                    now,
                                                                ) {
                                                                    tracing::warn!(%error, "notify: could not record missing webhook");
                                                                }
                                                            }
                                                        }
                                                    }
                                                    Err(error) => {
                                                        let failure = notify::SendResult {
                                                            ids: batch.ids,
                                                            outcome: notify::SendOutcome::Failed(
                                                                error.into(),
                                                            ),
                                                        };
                                                        if let Err(error) = notify::record(
                                                            store.as_ref(),
                                                            &pending,
                                                            &failure,
                                                            now,
                                                        ) {
                                                            tracing::warn!(%error, "notify: could not record invalid CoS outbound configuration");
                                                        }
                                                    }
                                                }
                                            }
                                            Ok(notify::triage::Sendable::Withdrawn) => {}
                                            Ok(notify::triage::Sendable::Held) => {
                                                tracing::warn!(notification = %row.id, "notify: CoS wait held, stagnation check unknown");
                                                notify_held.insert(row.id);
                                            }
                                            Err(error) => {
                                                tracing::warn!(%error, "notify: could not recheck CoS wait")
                                            }
                                        }
                                    }
                                    Err(error) => {
                                        tracing::warn!(%error, "notify: CoS outbox store unavailable")
                                    }
                                }
                            }
                            notify_pending = pending;
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "notify: could not read the pending rows")
                        }
                    }
                }
            }
        }
        // ADR-0040 D3 / D4: `active` と `draining` が `Dispatcher::tick` を回す（`draining` は
        // `set_accepting_new_work(false)` により新しい run を起こさず、手元の run の完了・リース更新・
        // 後処理だけを行う）。`standby` はディスパッチャを一切回さない（＝ ready なタスクを拾わない、
        // ワーカーを起こさない、リースを奪わない）。ADR-0041 D5: `verify` は回すが、面倒を見るのは
        // `genre = "smoke"` かつアダプタが `fake` のタスクだけ（`set_eligible_tasks`）。
        if role == InstanceRole::Active {
            let secrets_dir = config.secrets.as_ref().map(|s| s.dir.clone());
            if classify_built_for.as_ref() != Some(&config.jev) {
                classify_built_for = Some(config.jev.clone());
                classify_tick = match crate::daemon::classify_tick::ClassifyTick::build(
                    &config.jev,
                    secrets_dir,
                    dispatcher.classification_board(),
                ) {
                    Ok(c) => {
                        if c.is_some() {
                            tracing::info!(
                                endpoint = %config.jev.endpoint,
                                model_id = %config.jev.model_id,
                                "jev: classification stage (re)built"
                            );
                        } else {
                            tracing::info!("jev: classification stage disabled");
                        }
                        c
                    }
                    Err(error) => {
                        tracing::warn!(%error, "jev: could not build the classifier; classification is off");
                        None
                    }
                };
            }
            // 分類段が動いている間だけ、dispatcher は未分類の subject の起動を上限付きで見送る。
            dispatcher.set_classification_wait(
                classify_tick
                    .as_ref()
                    .map(|_| crate::daemon::classify_tick::DISPATCH_WAIT_MAX),
            );
            if let Some(c) = &classify_tick {
                let store = dispatcher.store();
                c.run(store.as_ref(), dispatcher.routing_mode()).await;
            }
        }
        let tick_started = std::time::Instant::now();
        let report: TickReport = match role {
            // ADR-0041 D5: `verify` も tick を回すが、`set_eligible_tasks` で `smoke` の煙試験だけに
            // 絞られている（他の ready なタスクは拾わない・リースも奪わない・レビューもしない）。
            InstanceRole::Active | InstanceRole::Draining | InstanceRole::Verify => {
                dispatcher.tick()?
            }
            InstanceRole::Standby => TickReport::default(),
        };
        // ADR 2026-11-05-drain-waits-for-release-prepare: 自分が起動した release 準備も手元の仕事に数える
        // （drain 中に終了すると unit の停止で準備が殺される）。
        in_flight = report.in_flight + delivery::prepares_in_flight();
        let tick_elapsed = tick_started.elapsed();
        ticks += 1;
        if tick_elapsed >= slow_tick {
            tracing::warn!(
                ticks,
                duration_ms = tick_elapsed.as_millis() as u64,
                ?report,
                "slow tick"
            );
        }
        if script_tick_wait_log_due(script_tick_wait_logged, std::time::Instant::now()) {
            script_tick_wait_logged = std::time::Instant::now();
            log_script_tick_wait(ticks, dispatcher.script_tick_wait_live());
        }
        if report.reclaimed + report.dispatched + report.finished + report.reviewed > 0 {
            tracing::info!(ticks, ?report, "tick");
        } else {
            tracing::debug!(ticks, %role, ?report, "tick");
        }
        // `standby` は `report.idle` を計算していないので `until_idle` では止まらない。
        if opts.until_idle
            && report.idle
            && matches!(
                role,
                InstanceRole::Active | InstanceRole::Draining | InstanceRole::Verify
            )
        {
            tracing::info!(ticks, "idle; exiting");
            return Ok(Exit::Idle);
        }
        if opts.max_ticks > 0 && ticks >= opts.max_ticks {
            tracing::info!(ticks, "max ticks reached; exiting");
            return Ok(Exit::MaxTicks);
        }
        let term = async {
            match sigterm.as_mut() {
                Some(s) => {
                    s.recv().await;
                }
                None => std::future::pending::<()>().await,
            }
        };
        let admin = async {
            match admin_rx.as_mut() {
                Some(rx) => rx.recv().await,
                None => std::future::pending::<Option<task_api::AdminRequest>>().await,
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(tick) => {}
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("SIGINT; exiting");
                return Ok(Exit::Signal);
            }
            _ = term => {
                tracing::info!("SIGTERM; exiting");
                return Ok(Exit::Signal);
            }
            req = admin => {
                // ADR-0017 M2: 処理後は select に戻らず即座にループの先頭（次の `dispatcher.tick()`）へ進む
                // ので、reload の効果は「次の tick から」になる。`tick_ms` の残りを待たない。
                if let Some(req) = req {
                    handle_admin_request(dispatcher, config, req, login_sessions.clone(), codex_login_sessions.clone(), account_tx.clone(), cluster_sessions.clone(), Arc::clone(&cluster_masters), cluster_tx.clone()).await;
                }
            }
            // ADR-0022 D2: 終わった `check` の結果を受け取り、次の tick のスナップショットに載せる。
            // ADR-0024 D4〜D7 / ADR-0025 D4/D5: アカウントの確認・ログイン中継の結果を `AccountBook` /
            // `login_pending` に反映する。
            Some(event) = account_rx.recv() => {
                match event {
                    accounts_admin::AccountAdminEvent::Checked { adapter, id, result, detail, observation } => {
                        tracing::info!(who = "admin", op = "account_check", account_id = %id, %adapter, result = %result, "account check recorded");
                        dispatcher.record_account_check(adapter, &id, &result, detail, observation);
                    }
                    accounts_admin::AccountAdminEvent::LoggedIn { adapter, id } => {
                        dispatcher.record_account_login(adapter, &id);
                    }
                    accounts_admin::AccountAdminEvent::LoginPending { adapter, id, pending } => {
                        dispatcher.set_account_login_pending(adapter, &id, pending);
                    }
                }
            }
            // ADR-0032 D5: クラスタ接続の進行状況を `ClusterLive.connect_pending` に反映する。
            Some(cluster_admin::ClusterConnectPending { id, pending }) = cluster_rx.recv() => {
                dispatcher.cluster().set_cluster_connect_pending(&id, pending);
            }
        }
    }
}

/// 付記 S5-8（P1-C）: `script_tick_wait` の log 行の間隔。
pub(crate) const SCRIPT_TICK_WAIT_LOG_INTERVAL: Duration = Duration::from_secs(600);

/// 前の `script_tick_wait` の行から [`SCRIPT_TICK_WAIT_LOG_INTERVAL`] が過ぎたか（時計は呼び出し側が渡す）。
pub(crate) fn script_tick_wait_log_due(last: std::time::Instant, now: std::time::Instant) -> bool {
    now.saturating_duration_since(last) >= SCRIPT_TICK_WAIT_LOG_INTERVAL
}

/// `script_tick_wait` の log 行（`GET /daemon` の snapshot の `script_tick_wait` と同じ値）。tick をまだ数えていなければ
/// 出さない。予算切れが窓にあれば warn にする。
pub(crate) fn log_script_tick_wait(ticks: u64, live: Option<task_ops::daemon::ScriptTickWaitLive>) {
    let Some(w) = live else {
        return;
    };
    if w.tick_budget > 0 {
        tracing::warn!(
            ticks,
            window = w.ticks,
            p50_us = w.p50_us,
            p95_us = w.p95_us,
            max_us = w.max_us,
            tick_budget = w.tick_budget,
            budget_us = w.budget_us,
            "script_tick_wait"
        );
    } else {
        tracing::info!(
            ticks,
            window = w.ticks,
            p50_us = w.p50_us,
            p95_us = w.p95_us,
            max_us = w.max_us,
            tick_budget = w.tick_budget,
            budget_us = w.budget_us,
            "script_tick_wait"
        );
    }
}

/// Heartbeat と役割変更を観測し、draining では listener と新規受付を閉じる。
async fn supervise_role(
    dispatcher: &mut Dispatcher,
    roles: &mut RoleState,
    in_flight: usize,
    delivery_writes: &crate::delivery_writes::DeliveryWrites,
    ticks: u64,
) -> Result<Option<Exit>, DaemonError> {
    if let Some(supervisor) = roles.supervisor.as_mut() {
        match supervisor.step(OffsetDateTime::now_utc(), in_flight, delivery_writes) {
            Ok(instance::Step::Stay) => {}
            Ok(instance::Step::Promoted) => {
                dispatcher.set_accepting_new_work(true);
                tracing::info!(
                    ticks,
                    "now active: dispatching and the tick background jobs are on"
                );
            }
            Ok(instance::Step::Draining) => {
                // 受け付け済みの要求は完了させてから listener を閉じる（graceful shutdown）。
                dispatcher.set_accepting_new_work(false);
                if let Some(api) = roles.api.take() {
                    api.stop().await;
                }
                if let Some(llm_proxy) = roles.llm_proxy.take() {
                    llm_proxy.stop().await;
                }
                if let Some(mcp) = roles.mcp.take() {
                    mcp.stop().await;
                }
                tracing::info!(
                    ticks,
                    in_flight,
                    "draining: the API listener is closed; supervising the runs in hand"
                );
            }
            Ok(instance::Step::Drained) => return Ok(Some(Exit::Drained)),
            Ok(instance::Step::DrainTimedOut) => {
                let aborted = dispatcher.abort_all_runs();
                tracing::warn!(
                    ticks,
                    aborted,
                    "drain timeout; the remaining runs were aborted"
                );
                return Ok(Some(Exit::Drained));
            }
            Err(e) => {
                tracing::warn!(error = %e, "could not update the instance role this tick")
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod script_tick_wait_log_tests {
    use super::*;

    #[test]
    fn script_tick_wait_log_is_due_every_ten_minutes() {
        let start = std::time::Instant::now();
        assert!(!script_tick_wait_log_due(start, start));
        assert!(!script_tick_wait_log_due(
            start,
            start + SCRIPT_TICK_WAIT_LOG_INTERVAL - Duration::from_millis(1)
        ));
        assert!(script_tick_wait_log_due(
            start,
            start + SCRIPT_TICK_WAIT_LOG_INTERVAL
        ));
        // 時計が戻っても（同じ Instant の比較）出さない。
        assert!(!script_tick_wait_log_due(
            start + Duration::from_secs(1),
            start
        ));
        // tick を数えていない集計は何もしない（panic しない）。
        log_script_tick_wait(0, None);
    }
}
