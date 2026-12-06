//! デーモン状態の snapshot の組み立てと公開（ADR-0013 D4）。ADR-0082 の L1。

use super::*;

/// デーモン状態をメモリから公開するための送り口（ADR-0013 D4）。celeris が `[api]` 有効時に `set_snapshot_publisher` で渡す。
pub struct SnapshotPublisher {
    pub tx: tokio::sync::watch::Sender<Option<DaemonSnapshot>>,
    /// 起動ごとの ULID（API の `/health` と同じ値）。
    pub instance_id: String,
    pub hostname: String,
    /// RFC 3339。
    pub started_at: String,
    pub tick_ms: u64,
}

impl Dispatcher {
    /// ADR-0013 D4: メモリ上の状態からスナップショットを作り `watch` に送る（DB には書かない。受け手がいなくても無害）。
    pub(super) fn publish_snapshot(&mut self) {
        if self.publisher.is_none() {
            return;
        }
        // `&mut self` が要る（アカウントのスキャンキャッシュを埋める）ので、`self.publisher` を借りる前に計算する。
        let (accounts_root, accounts_roots, max_runs_per_account, accounts) =
            self.accounts_snapshot();
        let implicit_accounts = self.implicit_accounts_snapshot();
        let Some(publisher) = &self.publisher else {
            return;
        };
        let now_instant = Instant::now();
        let now = OffsetDateTime::now_utc();
        let mut in_flight: Vec<InFlight> = self
            .supervisor
            .runs()
            .iter()
            .map(|(key, e)| InFlight {
                task_id: key.task,
                run_id: e.run_id.clone(),
                provider: e.provider.clone(),
                kind: InFlightKind::Worker,
                since: rfc3339(e.since),
            })
            .collect();
        in_flight.extend(self.supervisor.reviews().iter().filter_map(|(task_id, e)| {
            e.route.as_ref().map(|(source, _)| InFlight {
                task_id: *task_id,
                run_id: e.review_run_id.clone().unwrap_or_else(|| e.run_id.clone()),
                provider: source.to_string(),
                kind: InFlightKind::Reviewer,
                since: rfc3339(e.since),
            })
        }));
        in_flight.sort_by(|a, b| a.since.cmp(&b.since).then(a.task_id.cmp(&b.task_id)));
        // ADR 2026-10-08 §(e): cooldowns of the implicit accounts (id = source id).
        let now_unix = self.probes.now_unix();
        let mut cooldowns: Vec<CooldownView> = self
            .routing
            .source_cooldowns()
            .filter(|(_, c)| c.until > now_unix)
            .map(|(source, c)| CooldownView {
                source: source.to_string(),
                account_id: source.to_string(),
                until: rfc3339(OffsetDateTime::from_unix_timestamp(c.until).unwrap_or(now)),
                reason: account_cooldown_reason_name(c.reason).to_string(),
            })
            .collect();
        cooldowns.sort_by(|a, b| a.source.cmp(&b.source));
        let task_waits = self.snapshot_task_waits();
        // ADR-0018: クラスタの稼働状況（id 昇順）。`env` の値や `setup` は含めない。
        let mut clusters: Vec<ClusterLive> = self
            .config
            .clusters
            .values()
            .map(|spec| ClusterLive {
                id: spec.id.clone(),
                host: spec.host.clone(),
                concurrency: spec.concurrency,
                in_use: self.cluster_in_use(&spec.id) as u32,
                connected: self.cluster.connected(&spec.id).unwrap_or(false),
                cooldown_until: self
                    .cluster
                    .cooldown_until(&spec.id)
                    .filter(|until| *until > now_instant)
                    .map(|until| rfc3339(now + until.saturating_duration_since(now_instant))),
                auth: spec.auth.clone(),
                connect_pending: self.cluster.connect_pending(&spec.id),
                // ADR-0053 D3（Phase 66）: トンネル（forward）の生存。`forwards` が無いクラスタは空。
                tunnel_login_needed: self.cluster.login_needed(&spec.id),
                connection_stats: self
                    .cluster
                    .conn_state(&spec.id)
                    .map(|c| c.stats.clone())
                    .unwrap_or_default(),
                tunnel_forwards: spec
                    .forwards
                    .iter()
                    .map(|f| TunnelForwardLive {
                        listen: f.listen.clone(),
                        target: f.target.clone(),
                        up: self.cluster.tunnel_reachable(&spec.id, &f.listen),
                        listener: self.cluster.tunnel_listener_present(&spec.id, &f.listen),
                        target_healthy: self.cluster.tunnel_target_healthy(&spec.id, &f.listen),
                        last_error: self.cluster.tunnel_last_error(&spec.id, &f.listen),
                    })
                    .collect(),
            })
            .collect();
        clusters.sort_by(|a, b| a.id.cmp(&b.id));
        let snapshot = DaemonSnapshot {
            instance_id: publisher.instance_id.clone(),
            pid: std::process::id(),
            hostname: publisher.hostname.clone(),
            started_at: publisher.started_at.clone(),
            last_tick_at: rfc3339(now),
            ticks: self.coord.ticks(),
            tick_ms: publisher.tick_ms,
            in_flight,
            cooldowns,
            task_waits,
            stalled_tasks: self
                .coord
                .liveness()
                .stalled_tasks()
                .values()
                .cloned()
                .collect(),
            stagnation: self.orchestration.stagnation_findings().to_vec(),
            stagnation_policy: Some(self.orchestration.stagnation_policy()),
            review_resync_halted: self
                .coord
                .review_resync_halted()
                .values()
                .cloned()
                .collect(),
            reports: None,
            // ADR-0033 D5（Phase 26）: 未読の件数は API が応答を組むときに埋める（`reports` と同じ理由）。
            approvals_pending: 0,
            decisions_open: 0,
            clusters,
            accounts_root,
            max_runs_per_account,
            accounts_roots,
            accounts,
            implicit_accounts,
            // ADR-0075 D6（Phase G1）: scratch pool の観測値（`scratch_gc` が tick ごとに組む）。
            scratch: self.maint.admission().with_held(self.maint.scratch_view()),
            // 付記 S5-8（P1-C）: TS の同期の待ちの集計（`script_tick_wait` の log 行と同じ値）。
            script_tick_wait: self.script_tick_wait_live(),
            // ADR-0043 D3（Phase 56）: コンテナ実行の設定と起動時の検出。
            containers: Some(task_ops::daemon::ContainersLive {
                preference: self.config.containers.preference.as_str().to_string(),
                runtime: self.cluster.container_probe().program().map(str::to_string),
                probes: self
                    .cluster
                    .container_probe()
                    .tried
                    .iter()
                    .map(|(runtime, detail)| task_ops::daemon::ContainerProbeView {
                        runtime: runtime.clone(),
                        detail: detail.clone(),
                    })
                    .collect(),
                image_default: self.config.containers.image_default.clone(),
                build_dir: self.config.containers.build_dir.display().to_string(),
            }),
        };
        // 受け手（API）がいなければ送信は失敗するが、デーモンの動作には関係ない。
        let _ = publisher.tx.send(Some(snapshot));
    }

    /// ADR-0024 D5 / ADR-0025 D6: スナップショットに載せる `accounts_root`（claude-code の別名）/ `accounts_roots`
    /// （アダプタ → 根ディレクトリ）/ `max_runs_per_account` / `accounts[]`（`adapter` → `id` の順）。
    /// `[accounts]` が無ければ全て空。
    /// ADR 2026-10-08 account-concurrency-limits §(e): account pool を持たない LLM source ごとの暗黙アカウント
    /// （source id 順）。
    /// 上限の保存値は DB が正本なので、API が `account_limits` を読んで実効上限を組む。
    /// ADR 2026-10-11-task-wait-reasons D4: メモリの見送り理由（task_id 順・1 task に 1 件）。この tick の
    /// `dispatch_waits`（M1〜M6・M9）に、reviewing のまま委譲した子を待つ親（M7）と人の承認を待つ親（M8）を足す。
    pub(super) fn snapshot_task_waits(&self) -> Vec<task_ops::daemon::SnapshotTaskWait> {
        let mut waits: std::collections::BTreeMap<TaskId, task_core::TaskWait> = self
            .coord
            .dispatch_waits()
            .iter()
            .map(|(id, w)| (*id, w.clone()))
            .collect();
        // 子待ちの親は events から導く（ADR 2026-12-06-review-children-wait-from-events D2。読めなければ載せない。
        // snapshot は観測値で、tick を止めない）。
        let reviewing = self.store.list(Some(Status::Reviewing)).unwrap_or_default();
        for parent in reviewing {
            if !crate::children_wait::awaits_children_after_review(self.store.as_ref(), &parent)
                .unwrap_or(false)
            {
                continue;
            }
            // 未完の子（読めなければ空）。
            let mut task_ids: Vec<TaskId> = self
                .store
                .children(parent.id)
                .map(|cs| {
                    cs.into_iter()
                        .filter(|c| !c.status.is_terminal())
                        .map(|c| c.id)
                        .collect()
                })
                .unwrap_or_default();
            task_ids.sort();
            waits
                .entry(parent.id)
                .or_insert(task_core::TaskWait::DelegatedChildren { task_ids });
        }
        for id in self.coord.awaiting_human() {
            waits
                .entry(id)
                .or_insert(task_core::TaskWait::ReviewAwaitingHuman);
        }
        waits
            .into_iter()
            .map(|(task_id, wait)| task_ops::daemon::SnapshotTaskWait { task_id, wait })
            .collect()
    }

    pub(super) fn implicit_accounts_snapshot(&self) -> Vec<task_ops::daemon::ImplicitAccountLive> {
        self.implicit_account_ids()
            .into_iter()
            .map(|source| {
                let registry = self.routing.registry();
                let mut models: Vec<String> = registry
                    .route_defaults
                    .values()
                    .flatten()
                    .chain(registry.llm_routes.iter().map(|route| &route.key))
                    .chain(registry.cos_route_candidates.iter())
                    .filter(|candidate| candidate.source.0 == source)
                    .map(|candidate| candidate.model.to_string())
                    .collect();
                models.sort();
                models.dedup();
                task_ops::daemon::ImplicitAccountLive {
                    models,
                    in_use: self.implicit_account_in_use(&source) as u32,
                    source,
                }
            })
            .collect()
    }

    #[allow(clippy::type_complexity)]
    pub(super) fn accounts_snapshot(
        &mut self,
    ) -> (
        Option<String>,
        HashMap<String, String>,
        Option<usize>,
        Vec<AccountLive>,
    ) {
        let Some(cfg) = self.config.accounts.clone() else {
            return (None, HashMap::new(), None, Vec::new());
        };
        let now = self.probes.now_unix();
        let mut items = Vec::new();
        let mut roots = HashMap::new();
        for adapter in AccountAdapter::ALL {
            let Some(root) = cfg.root_for(adapter) else {
                continue;
            };
            roots.insert(adapter.as_str().to_string(), root.display().to_string());
            let dirs = self.routing.scanned_accounts(adapter, root);
            let Some(book) = self.account_book(adapter) else {
                continue;
            };
            let book = book.lock().unwrap_or_else(|e| e.into_inner());
            for d in &dirs {
                let in_use = self.account_in_use(adapter, &d.id);
                let state = book.state(&d.id);
                let eval = evaluate(
                    &AccountCandidate {
                        id: &d.id,
                        logged_in: d.logged_in,
                        in_use: self.account_admission_in_use(adapter, &d.id, false),
                    },
                    state,
                    self.account_run_limit(adapter, &d.id, false),
                    now,
                );
                items.push(AccountLive {
                    adapter: adapter.as_str().to_string(),
                    id: d.id.clone(),
                    logged_in: d.logged_in && !book.auth_failed_held(&d.id, now),
                    in_use: in_use as u32,
                    usage: state
                        .and_then(|s| s.usage.as_ref())
                        .map(|u| AccountUsageLive {
                            five_hour: u.five_hour,
                            seven_day: u.seven_day,
                            one_month: u.one_month,
                            status: u.status.clone(),
                            observed_at: u.observed_at,
                            source: match state.and_then(|s| s.source) {
                                Some(ObservationSource::Check) => "check",
                                _ => "run",
                            }
                            .to_string(),
                        }),
                    score: eval.score,
                    excluded_reason: eval.excluded.map(excluded_reason_name).map(str::to_string),
                    cooldown: state.and_then(|s| s.cooldown.as_ref()).map(|c| {
                        AccountCooldownLive {
                            until: c.until,
                            reason: account_cooldown_reason_name(c.reason).to_string(),
                        }
                    }),
                    last_check: state.and_then(|s| s.last_check.as_ref()).map(|c| {
                        AccountCheckView {
                            at: rfc3339(
                                OffsetDateTime::from_unix_timestamp(c.at)
                                    .unwrap_or(OffsetDateTime::UNIX_EPOCH),
                            ),
                            result: c.result.clone(),
                            detail: c.detail.clone(),
                        }
                    }),
                    login_pending: self.routing.login_pending(adapter, &d.id),
                });
            }
        }
        let accounts_root = roots.get(AccountAdapter::ClaudeCode.as_str()).cloned();
        (accounts_root, roots, Some(cfg.max_runs_per_account), items)
    }
}
