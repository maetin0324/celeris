//! `Dispatcher` の組み立て（`new`）と、daemon が起動時・設定の再読み込みで差し込む設定（`set_*`・
//! `apply_dispatch_config`）。`dispatcher.rs` から移しただけで、中身は変えていない。

use super::*;

impl Dispatcher {
    pub fn new(store: Arc<SqliteStore>, config: DispatchConfig) -> Self {
        let routing = RoutingRuntime::new(
            store.as_ref(),
            config.accounts.as_ref().map(|accounts| &accounts.roots),
        );
        // ADR-0075 D1: scratch を NFS 上で無効化したときは起動ログに理由を出す（従来の build_cache_dir に戻る）。
        // ADR-0129 (3): `[scratch] mount` が mount されていなければ従来の場所へ戻したことを出す。
        if let Some(reason) = &config.scratch.dir_fallback_reason {
            tracing::warn!(%reason, "scratch dir fell back to the previous location");
        }
        if let Some(reason) = &config.scratch.disabled_reason {
            tracing::warn!(%reason, "scratch pool disabled");
        } else if config.scratch.enabled && config.shared_build_cache {
            tracing::info!(dir = %config.scratch.dir.display(), "scratch pool enabled (ADR-0075)");
        }
        let max_concurrency = match store.local_settings_get() {
            Ok(settings) => {
                task_core::local_machine::resolve_max_concurrency(
                    config.config_max_concurrency,
                    settings.as_ref(),
                )
                .value
            }
            Err(error) => {
                tracing::warn!(%error, "cannot read local settings; using max_concurrency from the config file");
                config.config_max_concurrency
            }
        };
        Self {
            store,
            config,
            maint: Default::default(),
            #[cfg(any(test, feature = "test-clock"))]
            test_hooks: Default::default(),
            supervisor: RunSupervisor::new(),
            coord: ExecutionCoordination::new(max_concurrency),
            orchestration: Default::default(),
            credential_gates: credential_gate::CredentialGates::default(),
            cluster: ClusterRuntime::new(),
            orphan_takeover: None,
            variant_observation: None,
            publisher: None,
            routing,
            credential_resumer: None,
            probes: ProbePorts::default(),
            eligible: None,
        }
    }

    /// ADR-0052 D1: 到達性の検査を差し替える（テストは偽のローカルサーバも起こさずに済ませる）。
    pub fn set_knowledge_probe(&mut self, probe: KnowledgeProbe) {
        self.probes.set_knowledge(probe);
        self.routing.clear_knowledge_probe_cache();
    }

    /// 多目的 routing Phase 3: run 開始時に RoutingContext を登録する registry を差し込む（daemon が配線する）。
    /// 未設定の dispatcher は登録せず、worker に `context_ref` を渡さない。
    pub fn set_routing_context_registry(
        &mut self,
        registry: Arc<dyn task_core::model_router::context_registry::RoutingContextRegistry>,
    ) {
        self.routing.set_context_registry(registry);
    }

    /// ADR-0043 D3（Phase 56）: 起動時にコンテナ runtime を調べる（`podman info` → `docker info`）。
    /// 結果はログと `GET /daemon` に出る。**呼ばなければコンテナが要るタスクは `blocked`** になる
    /// （テストは `set_container_probe` で差し替える。`cargo test` は runtime を起こさない）。
    pub fn detect_container_runtime(&mut self) {
        let probe = task_worker::container::detect(
            self.config.containers.preference,
            CONTAINER_PROBE_TIMEOUT,
        );
        match probe.runtime {
            Some(rt) => tracing::info!(
                runtime = rt.as_str(),
                preference = %probe.preference,
                image_default = %self.config.containers.image_default,
                "container runtime detected"
            ),
            None => tracing::warn!(
                preference = %probe.preference,
                detail = %probe.summary(),
                "no container runtime; tasks that need one will be blocked"
            ),
        }
        self.cluster.set_container_probe(probe);
    }

    /// ADR-0040 D4（Phase 47）: 新しい仕事を始めるのをやめる／再開する。`false` にすると
    /// `dispatch_ready`（ready なタスクの起動）と `recover_reviews`（他のインスタンスが抱えている
    /// かもしれない reviewing の拾い上げ）を止める。**手元の run とレビューはそのまま面倒を見る**。
    pub fn set_accepting_new_work(&mut self, accepting: bool) {
        self.coord.set_accepting_new_work(accepting);
    }

    /// Phase F5-fix6: 孤児の回収を有効にする（celeris が `daemon_instances` の自分の行を持つときに
    /// 渡す。判定の定義は `crate::orphan`）。
    /// 専用 daemon の `identity`（instance id・config sha256）。variant 付き run の pin に記録される。
    pub fn set_variant_observation(&mut self, instance_id: String, config_sha256: String) {
        self.variant_observation = Some(variant_pin::VariantObservation {
            instance_id,
            config_sha256,
        });
    }

    pub fn set_orphan_takeover(&mut self, takeover: crate::orphan::OrphanTakeover) {
        self.orphan_takeover = Some(takeover);
    }

    /// ADR-0041 D5: 面倒を見てよいタスクを絞る（`--mode verify` の煙試験）。呼ばなければ従来どおり全部。
    /// 絞られたタスクは **ready のまま放置**され、リースの回収もレビューの拾い上げも起きない。
    pub fn set_eligible_tasks(&mut self, eligible: TaskFilter) {
        self.eligible = Some(eligible);
    }

    /// ADR 2026-10-22-dynamic-config D2: 設定ファイルから組み直した `DispatchConfig` のうち、動的な欄を稼働中の
    /// dispatcher に入れる。各判断点が `self.config` を読むので、反映の単位は欄ごとの次の tick・次の run から。
    /// 起動時にしか決められない欄（`clusters`・`accounts`・`workspace_roots`・`memory_dir`・`releases_dir`・
    /// `containers`・`knowledge`・build cache・scratch・worktree の接頭辞・検査の枠 `check_slots`）は触らない。
    pub fn apply_dispatch_config(&mut self, new: DispatchConfig) {
        let c = &mut self.config;
        c.delivery = new.delivery;
        c.source_error_cooldown = new.source_error_cooldown;
        c.config_max_concurrency = new.config_max_concurrency;
        c.lease_grace = new.lease_grace;
        c.idle_timeout = new.idle_timeout;
        c.kill_grace = new.kill_grace;
        c.review_timeout = new.review_timeout;
        c.review_resync_quiet = new.review_resync_quiet;
        c.plan_auto_accept = new.plan_auto_accept;
        c.retry_backoff_base = new.retry_backoff_base;
        c.retry_backoff_max = new.retry_backoff_max;
        c.reviewer_hint = new.reviewer_hint;
        c.reviewer_tier_override = new.reviewer_tier_override;
        c.cluster_cooldown = new.cluster_cooldown;
        c.max_requeues = new.max_requeues;
        c.max_reviewer_retries = new.max_reviewer_retries;
        c.max_infra_retries = new.max_infra_retries;
        c.min_free_disk_pct = new.min_free_disk_pct;
        c.roles = new.roles;
        c.genres = new.genres;
        c.delegation = new.delegation;
        c.session_rollover_tokens = new.session_rollover_tokens;
        c.execution = new.execution;
        c.eval = new.eval;
    }
}
