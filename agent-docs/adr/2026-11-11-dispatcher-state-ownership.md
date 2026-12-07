---
tasks: [01M6TYVJT4S29ZMP6P0D4831JG]
status: accepted
---
# ADR 2026-11-11: Dispatcher の状態の owner と、判断と副作用の分け方

- 状態: 採用・実装済み（2026-11-14。R4 の unit record が実測と表の照合で確かめた。記録は
  [2026-11-11-health-v2-r4.md](../progress/2026-11-11-health-v2-r4.md)）。実装は task 01M6TYVJT4S29ZMP6P0D4831JG（健全性 v2 R4）。
  field の置き場と移す unit の正本は D1 の表、共有する判定の正本は D4 の表（record では変えていない。2026-11-14 に record-fix が D1 の表の
  `ProbePorts` の 3 行の名と「移し済み」列を実装に合わせた）。決定と unit の対応:

  | 決定 | 実装した unit |
  |---|---|
  | D0 write-set・D8 policy の path | adr（patch を書いた）、operator（policy だけの branch で main に入れた）、sync-policy（取り込み） |
  | D1 field の owner | own-cluster・own-maint・own-routing・own-hooks・own-quota・own-supervisor・own-coord-a・own-coord-b・own-orchestration（表と照合する unit 列は adr-align が足した）。cred-cache が `credential_held` を消した |
  | D3 判断と副作用・D4 共有の判定 | settle（`replan_or_ask`・`run_end_record`・`stored_session_fresh_reason`）・own-supervisor（`infra_retry_after`）・admit（`dispatch_admission::admit`）・review-decide（`failed_checks`） |
  | D6 ablation と試験用フック | own-hooks |
  | D7 反例試験 | cex-lease・cex-review（分割の前に固定）、cex-late（残りの反例 2 つ）、cex-race・cex-tick・cex-late2（表の試験の無かった順序）、fix-cred・fix-integ・fix-promote・fix-verdict・fix-store・fix-reclaim・late-review（今の実装で成り立たなかった反例 6 件を owner で直した）。行ごとの試験名は付記 2026-11-14（2026-11-15 に record-d7 が締めた） |
- 根拠の実測: [change-map.md](../progress/2026-11-11-health-v2-r4/change-map.md) と
  [change-map.json](../progress/2026-11-11-health-v2-r4/change-map.json)（field 116 件・co_change・equivalence 6 件）、
  owner 候補の規則は [owners.json](../progress/2026-11-11-health-v2-r4/owners.json)。
- 関係: [ADR-0082](0082-dispatcher-module-split.md)（dispatcher の module 分割。この ADR は状態の owner を足す）、
  [ADR 2026-10-03 lease を持たない run](2026-10-03-ownerless-running-runs.md)、
  [ADR 2026-11-06 予算の USD 上限](2026-11-06-budget-usd-caps.md)、
  [ADR 2026-10-11 破壊的変更](2026-10-11-breaking-changes-by-default.md)、
  [ADR-0125](0125-deterministic-time-tests.md)（時間依存の試験の決定化）。

## 背景

`crates/task-dispatch/src/dispatcher.rs` の `pub struct Dispatcher` は field を 116 件持ち（うち `#[cfg(test)]` 10 件）、
`crates/task-dispatch/src/dispatcher/` の 200 余りの module が `&mut Dispatcher` を受けてどの field でも書ける。
書き手の module の owner 候補が 2 種類以上ある field は 12 件（owner_conflict）。大きい 7 関数
（finish_worker_result_with 1294 行・dispatch_one 1111 行・spawn_review 748 行・on_review_finished 594 行・
reclaim_expired_leases 220 行・route_state 222 行・resolve_quota_estimate 214 行）は判断の途中に書き込みを挟む。
field を下位の struct に包んで Dispatcher から互いに参照させるだけでは、どの module でも書ける状態は変わらない。

## D0 write-set の回答

人の決定 write-set は a（推奨どおり）。R4 の範囲に次を加える。

- ADR で決めた owner の module（`crates/task-dispatch/src/` 直下。下の D1・D8 の file）
- `docs/architecture-map.md` の owner の行の追加と、移した行の path の直し（G4 も地図を変えるので、それ以外の行は変えない）
- [ADR-0082](0082-dispatcher-module-split.md) の付記

加えないもの: `scripts/dev/repo-health/` と `agent-docs/progress/2026-11-07-health-v2-b0/capability-map.json`
（profile の `policy_paths`）。この 2 つに要る変更は D8 の patch に書き、operator が policy だけの branch で main に入れる。
`crates/task-dispatch/src/review.rs` を変えるときは該当する関数の周りだけにする。`slices.json` は書き換えず、広げた範囲は進捗に書く。

## D1 境界と field の owner

owner は 9 つ（`TestHooks` と `ProbePorts` は置き場が違うので行を分ける）。`Dispatcher` は組み立て（config と port の注入）と
tick の順序だけを持つ。field 数は下の field → owner の表の owner 列で数えた。「移し済み」は owner の struct に既にある数
（2026-11-14 に unit record-fix が表の行ごとに owner の module の struct を読んで数え直した。stay 以外のすべての行が移し済み）。
2026-11-15 に unit record-d7 が、cred-cache の消した `credential_held` を `ExecutionCoordination` の移し済みの数から除いた（30 → 29。field 数は表の行の数なので 30 のまま）。

| owner | module（`crates/task-dispatch/src/`） | 持つ状態 | field 数 | 移し済み |
|---|---|---|---:|---:|
| `ExecutionCoordination` | `execution_coordination.rs` | task・WU の待ち、check・統合の process、review の同期、write set の予約、credential・browser・cluster の待ち、channel と tick | 30 | 29 |
| `RunSupervisor` | `run_supervisor.rs` | 実行中の run の表（run の集合の正本）、review run、infra backoff、lease の照合 | 7 | 7 |
| `RoutingRuntime` | `routing_runtime.rs`（`routing_runtime/route_state.rs`・`routing_runtime/classification_board.rs`・`routing_runtime/quota.rs`・`routing_runtime/quota_estimate.rs`） | 経路の宣言と登録簿・routing mode・harness adapter、account の上限と帳簿・source の cooldown、分類待ち、経路なし、quota の窓と較正、eval run、knowledge の到達性の cache | 19 | 19 |
| `ClusterRuntime` | `cluster_runtime.rs` | クラスタの接続・tunnel・job の poll と、それを行う port | 25 | 25 |
| `HostMaintenance` | `host_maintenance.rs` | disk・scratch・build cache・repo target の掃除と sweep の port、中止された task の作業場所、cron の棚卸しの印、TS の比較の状態 | 12 | 12 |
| `ProjectOrchestration` | `project_orchestration.rs` | 案件の停滞の見張り、CoS chat の起動の待ち | 2 | 2 |
| `ProbePorts` | `probe_ports.rs` | 本番の既定を持つ注入 port（壁時計・knowledge の到達性・eval の harness の版） | 3 | 3 |
| `Dispatcher`（組み立て） | `dispatcher.rs` | config・store・snapshot の publisher・credential の gate と再開・孤児の回収・variant の観測・面倒を見る task の述語 | 8 | — |
| `TestHooks` | `dispatcher/tests/hooks.rs`（ablation は `dispatcher/tests/phase_effect_ab.rs` の `EffectAblation`） | 試験の時計・遅延・停止点・ablation（`#[cfg(test)]`） | 10 | 10 |

### 境界の根拠（change-map.json の co_change）

数は `change-map.json` の `co_change`（2026-09-15 以降の merge でない commit 724 件、3 回以上の組 495 組）から取った。
owner ごとの合計は、組の両側を `owners.json` の `modules` で owner に写し、`dispatcher.rs` と `tests/` を含む組を除いて足した。

| owner の組 | 共変更の commit 数（組の合計） |
|---|---:|
| execution-coordination ↔ execution-coordination | 115 |
| execution-coordination ↔ run-supervisor | 55 |
| execution-coordination ↔ routing | 26 |
| run-supervisor ↔ run-supervisor | 22 |
| project-orchestration ↔ run-supervisor | 15 |
| execution-coordination ↔ host-maintenance | 15 |
| routing ↔ run-supervisor | 13 |
| host-maintenance ↔ project-orchestration | 12 |
| project-orchestration ↔ project-orchestration | 8 |
| execution-coordination ↔ project-orchestration | 6 |
| host-maintenance ↔ routing | 3 |
| host-maintenance ↔ host-maintenance | 3 |

- 最も多い跨ぎは execution-coordination ↔ run-supervisor の 55 回。owner_conflict 12 件のうち 7 件（`running`・`reviewing`・
  `infra_backoff`・`awaiting_human`・`checking`・`integrating`・`pending_subjects`）は `dispatcher/leases`（run-supervisor）が書き手に入る。
  そこで run の集合は `RunSupervisor` だけが持ち、`ExecutionCoordination` は run の集合を持たない（下の規則）。
- lease の側の組: `dispatcher.rs` + `leases.rs` 12 回、`leases.rs` + `ownerless_runs.rs` 6 回、`leases.rs` + `planner_flow.rs` 4 回、
  `leases.rs` + `worker_finish.rs` 3 回。lease の回収と照合（`ownerless_runs.rs`）を同じ owner に置く。
- routing の側の組: `dispatcher.rs` + `route_select.rs` 10 回、`dispatch_run.rs` + `route_select.rs` 7 回。routing は dispatch から
  入力を受けて提案を返す側に置く。
- cluster の file は `dispatcher.rs` との組（`cluster.rs` 3 回・`cluster_job_wait.rs` 3 回）にしか出ない。他の owner と共変更しないので、
  最初に分ける。
- 共変更は file 単位の相関で、所有の証明ではない（change-map の `method.limits`）。field の owner は書き手と読み手の module
  （`fields[].writers`・`readers`）で決め、共変更は境界の切り方の確かめに使う。

### run の集合と lease の照合

- `running`（`HashMap<RunKey, RunEntry>`）は run の集合の正本で、`RunSupervisor` に置く。dispatch_run の登録・leases の削除・
  worker_finish の削除はどれも `RunSupervisor` の method を通す。
- lease の照合の状態 `ownerless_reconciled_at`・`lost_review_watch`・`terminal_records_reconciled_at` も `RunSupervisor` に置く。
- `ExecutionCoordination` は run の集合を持たない。`checking`（WU の check の process）・`integrating`（統合の process）・
  `awaiting_human`・`pending_subjects` は task・WU を鍵にした待ちで、run の表ではない。lease の回収でこれらを消すときは、
  `RunSupervisor` の回収の提案が返す鍵（`RunKey`・`TaskId`）を `ExecutionCoordination` の method に入力として渡す。

### field → owner の表

change-map.json の `fields` 116 件すべて。「change-map の候補」は `fields[].owner`。この表が field の置き場と、移す unit の正本で、
後の unit の check は unit 列から field を引く。表を変えるのはこの ADR の改訂で、owner を移す unit は表を変えない。

- field 列は `Dispatcher` に居たときの field の名（change-map の名）。ただし `ProbePorts` の 3 行は実装の名（`probe_ports.rs` の `now_unix`・`knowledge`・
  `eval_version`）で書く（change-map の名との対応は付記 2026-11-14 の record-fix）。
- unit 列は、その field を移した unit。stay は `Dispatcher` に残る組み立て。
- unit はすべて終わった（2026-11-14）。owner 列は実際の置き場で、stay 以外の field は `Dispatcher` に無い。`credential_held` は
  cred-cache が消したので、どの struct にも無い（2026-11-15）。
  候補と違う置き場は 17 件: 候補 composition-root の port 14 件（`ClusterRuntime` へ 7 件、`HostMaintenance` へ 2 件、`RoutingRuntime` へ 5 件）、
  候補 test-hooks の probe 2 件（`ClusterRuntime` へ）、候補 execution-coordination の `task_workspaces`（`HostMaintenance` へ）。
  理由は各付記に書いた（移した port を読むのはその owner の method だけ、など）。
- 候補 test-hooks の 15 件は、`#[cfg(test)]` の 10 件を `TestHooks` に置いた（うち phase_effect_ab の 4 件はその中の評価用 fixture
  `EffectAblation`。D6 の `PhaseAblation` はこの名で置いた）。本番の既定（実時計・実 ssh・実 knowledge の probe）を持つ 5 件のうち、
  クラスタの 2 件は `ClusterRuntime` に置き、残る 3 件を `ProbePorts`（`probe_ports.rs`）の `now_unix`・`knowledge`・`eval_version` に置いた。
  `ProbePorts` は owner が持たず、`Dispatcher` の入口が読んだ値を owner の method に引数で渡す。
- main の取り込み（unit sync-policy）で `Dispatcher` に増えた field は無い（own-hooks の統合の後と取り込みの後で `pub struct Dispatcher`
  の field の一覧が同じ）。sync-policy の時点の `Dispatcher` の field は 60 件だった。今（2026-11-14）は 16 件で、この表の stay の 8 件、
  owner の struct 7 件（`maint`・`supervisor`・`coord`・`orchestration`・`cluster`・`routing`・`probes`）、`#[cfg(test)]` の `test_hooks` 1 件。

| field | change-map の候補 | owner | cfg(test) | 書き手の扱い | unit |
|---|---|---|:-:|---|---|
| `accepting_new_work` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `awaiting_children` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `awaiting_human` | execution-coordination | `ExecutionCoordination` |  | leases の削除は `RunSupervisor` が返す鍵を入力に受けて行う | own-coord-b |
| `browser_ledger` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `browser_prereq_rescan` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `checking` | execution-coordination | `ExecutionCoordination` |  | 同上（WU の check の process。run の集合ではない） | own-coord-b |
| `cluster_waiting` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `credential_busy` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `credential_held` | execution-coordination | `ExecutionCoordination`（cred-cache が消した） |  | store の `credential_waits` の写しだった。cred-cache が field と印を立てる・消す 2 つの method を消し、gate は store の開いた wait だけで決める（[ADR 2026-11-14 atomic-task-credential-verified](2026-11-14-atomic-task-credential-verified.md) の付記 cred-cache） | own-coord-a（移した）・cred-cache（消した） |
| `dispatch_waits` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `integrated_deps` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `integrating` | execution-coordination | `ExecutionCoordination` |  | 同上（統合の process。run の集合ではない） | own-coord-b |
| `last_tick_gap_ms` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `last_tick_started` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `liveness_checked_at` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `max_concurrency` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `pending_subjects` | execution-coordination | `ExecutionCoordination` |  | 同上。worker_finish の書き込みも `ExecutionCoordination` の method を通す | own-coord-b |
| `review_resync_halted` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `review_sync_queue` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `review_sync_seq` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `run_write_bases` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `rx` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `stall_watch` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `stalled_tasks` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `task_workspaces` | execution-coordination | `HostMaintenance` |  | 書くのは run の起動（`remember_task_workspaces`）と中止の片付けだけで、どちらも `HostMaintenance` の method を通す | own-maint |
| `ticks` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `tx` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-b |
| `write_reservations` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `write_set_hold_seq` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `write_set_waits` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `wu_prepare_failures` | execution-coordination | `ExecutionCoordination` |  |  | own-coord-a |
| `infra_backoff` | run-supervisor | `RunSupervisor` |  | dispatch_run の読み取り・削除と worker_finish の書き込みは `RunSupervisor` の method を通す | own-supervisor |
| `just_aborted` | run-supervisor | `RunSupervisor` |  |  | own-supervisor |
| `lost_review_watch` | run-supervisor | `RunSupervisor` |  | lease の照合の状態 | own-supervisor |
| `ownerless_reconciled_at` | run-supervisor | `RunSupervisor` |  | lease の照合の状態 | own-supervisor |
| `reviewing` | run-supervisor | `RunSupervisor` |  | review run の表。review_spawn・review_verdict の書き込みは `RunSupervisor` の method を通す | own-supervisor |
| `running` | run-supervisor | `RunSupervisor` |  | run の集合の正本。dispatch_run の登録は `RunSupervisor` の method を通す | own-supervisor |
| `terminal_records_reconciled_at` | run-supervisor | `RunSupervisor` |  | lease の照合の状態 | own-supervisor |
| `account_books` | routing | `RoutingRuntime` |  |  | own-routing |
| `account_limits` | routing | `RoutingRuntime` |  |  | own-routing |
| `accounts_scan_cache` | routing | `RoutingRuntime` |  | snapshot の書き込みは `RoutingRuntime` の method を通す | own-routing |
| `classification_board` | routing | `RoutingRuntime` |  |  | own-routing |
| `classification_deferred_since` | routing | `RoutingRuntime` |  |  | own-routing |
| `classification_wait` | routing | `RoutingRuntime` |  |  | own-routing |
| `eval_runs` | routing | `RoutingRuntime` |  |  | own-quota |
| `knowledge_probe_cache` | routing | `RoutingRuntime` |  |  | own-quota |
| `login_pending_accounts` | routing | `RoutingRuntime` |  |  | own-routing |
| `quota_activity` | routing | `RoutingRuntime` |  | quota の窓と較正。下位 owner `routing_runtime/quota.rs` に置く（D3・D8） | own-quota |
| `quota_calibration` | routing | `RoutingRuntime` |  | quota の窓と較正。下位 owner `routing_runtime/quota.rs` に置く（D3・D8） | own-quota |
| `source_cooldowns` | routing | `RoutingRuntime` |  |  | own-routing |
| `unroutable` | routing | `RoutingRuntime` |  |  | own-routing |
| `warned_unroutable` | routing | `RoutingRuntime` |  |  | own-routing |
| `cluster_conn` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `cluster_connected` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `cluster_cooldown` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `cluster_disconnect_info` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `cluster_job_polls` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `cluster_login_needed` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `connect_pending_clusters` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `container_probe` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `last_cluster_command_probe` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `last_cluster_liveness` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `last_cluster_tunnel_refresh` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `tunnel_events` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `tunnel_probe_state` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `tunnel_prober_stop` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `tunnel_state` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `warned_cluster_tool` | cluster-runtime | `ClusterRuntime` |  |  | own-cluster |
| `disk_low` | host-maintenance | `HostMaintenance` |  |  | own-maint |
| `disk_ready` | host-maintenance | `HostMaintenance` |  |  | own-maint |
| `disk_watch` | host-maintenance | `HostMaintenance` |  |  | own-maint |
| `health_inventory` | host-maintenance | `HostMaintenance` |  |  | own-orchestration |
| `removing_build_caches` | host-maintenance | `HostMaintenance` |  |  | own-maint |
| `removing_repo_targets` | host-maintenance | `HostMaintenance` |  |  | own-maint |
| `repo_target_gc_at` | host-maintenance | `HostMaintenance` |  |  | own-maint |
| `scratch` | host-maintenance | `HostMaintenance` |  | dispatcher.rs の書き込みは `HostMaintenance` の method を通す | own-maint |
| `script_compare` | host-maintenance | `HostMaintenance` |  |  | own-orchestration |
| `cos_chat_launch` | project-orchestration | `ProjectOrchestration` |  | cos_chat/launch の書き込みは `ProjectOrchestration` の method を通す | own-orchestration |
| `stagnation` | project-orchestration | `ProjectOrchestration` |  | tree_units の書き込みは `ProjectOrchestration` の method を通す | own-orchestration |
| `cluster_command_probe` | composition-root | `ClusterRuntime` |  | `Dispatcher` の setter が `ClusterRuntime` の setter に渡す（celeris の配線は変えない）。読むのは `ClusterRuntime` の method だけ | own-cluster |
| `cluster_connector` | composition-root | `ClusterRuntime` |  | `Dispatcher` の setter が `ClusterRuntime` の setter に渡す（celeris の配線は変えない）。読むのは `ClusterRuntime` の method だけ | own-cluster |
| `cluster_job_poller` | composition-root | `ClusterRuntime` |  | `Dispatcher` の setter が `ClusterRuntime` の setter に渡す（celeris の配線は変えない）。読むのは `ClusterRuntime` の method だけ | own-cluster |
| `cluster_master_watcher` | composition-root | `ClusterRuntime` |  | `Dispatcher` の setter が `ClusterRuntime` の setter に渡す（celeris の配線は変えない）。読むのは `ClusterRuntime` の method だけ | own-cluster |
| `config` | composition-root | `Dispatcher`（組み立て） |  |  | stay |
| `credential_gates` | composition-root | `Dispatcher`（組み立て） |  |  | stay |
| `credential_resumer` | composition-root | `Dispatcher`（組み立て） |  |  | stay |
| `dispatch_routing` | composition-root | `RoutingRuntime` |  | 組み立てで注入し `RoutingRuntime` が持つ。`Dispatcher` は `RoutingRuntime` の method だけを呼ぶ | own-routing |
| `eligible` | composition-root | `Dispatcher`（組み立て） |  |  | stay |
| `harness_adapters` | composition-root | `RoutingRuntime` |  | 組み立てで注入し `RoutingRuntime` が持つ。`Dispatcher` は `RoutingRuntime` の method だけを呼ぶ | own-routing |
| `llm_route_registry` | composition-root | `RoutingRuntime` |  | 組み立てで注入し `RoutingRuntime` が持つ。`Dispatcher` は `RoutingRuntime` の method だけを呼ぶ | own-routing |
| `orphan_takeover` | composition-root | `Dispatcher`（組み立て） |  |  | stay |
| `publisher` | composition-root | `Dispatcher`（組み立て） |  |  | stay |
| `routing_context_registry` | composition-root | `RoutingRuntime` |  | 組み立てで注入し `RoutingRuntime` が持つ。`Dispatcher` は `RoutingRuntime` の method だけを呼ぶ | own-routing |
| `routing_mode` | composition-root | `RoutingRuntime` |  | 組み立てで注入し `RoutingRuntime` が持つ。`Dispatcher` は `RoutingRuntime` の method だけを呼ぶ | own-routing |
| `store` | composition-root | `Dispatcher`（組み立て） |  |  | stay |
| `target_sweep` | composition-root | `HostMaintenance` |  | `Dispatcher` の setter が `HostMaintenance` の setter に渡す。読むのは保守 executor と repo target の掃除だけ | own-maint |
| `target_sweep_scope` | composition-root | `HostMaintenance` |  | `Dispatcher` の setter が `HostMaintenance` の setter に渡す。読むのは保守 executor と repo target の掃除だけ | own-maint |
| `tunnel_forward_ensurer` | composition-root | `ClusterRuntime` |  | `Dispatcher` の setter が `ClusterRuntime` の setter に渡す（celeris の配線は変えない）。読むのは `ClusterRuntime` の method だけ | own-cluster |
| `tunnel_listener_probe` | composition-root | `ClusterRuntime` |  | `Dispatcher` の setter が `ClusterRuntime` の setter に渡す（celeris の配線は変えない）。読むのは `ClusterRuntime` の method だけ | own-cluster |
| `tunnel_probe` | composition-root | `ClusterRuntime` |  | `Dispatcher` の setter が `ClusterRuntime` の setter に渡す（celeris の配線は変えない）。読むのは `ClusterRuntime` の method だけ | own-cluster |
| `variant_observation` | composition-root | `Dispatcher`（組み立て） |  |  | stay |
| `before_integration_start` | test-hooks | `TestHooks` の `before_integration_start` | † | 時計・遅延・停止点 | own-hooks |
| `cluster_liveness_probe` | test-hooks | `ClusterRuntime` |  | 本番の既定を持つ注入 port（`#[cfg(test)]` ではない）。`Dispatcher` の setter が `ClusterRuntime` の setter に渡す | own-cluster |
| `cluster_ssh_command_override` | test-hooks | `ClusterRuntime` |  | 本番の既定を持つ注入 port（`#[cfg(test)]` ではない）。`Dispatcher` の setter が `ClusterRuntime` の setter に渡す | own-cluster |
| `eval_version` | test-hooks | `ProbePorts`（`probe_ports.rs`） |  | 本番の既定を持つ注入 port（`#[cfg(test)]` ではない） | own-orchestration |
| `knowledge` | test-hooks | `ProbePorts`（`probe_ports.rs`） |  | 本番の既定を持つ注入 port（`#[cfg(test)]` ではない） | own-orchestration |
| `now_unix` | test-hooks | `ProbePorts`（`probe_ports.rs`） |  | 本番の既定を持つ注入 port（`#[cfg(test)]` ではない） | own-orchestration |
| `test_cos_reserved_sources` | test-hooks | `TestHooks` の `cos_reserved_sources` | † | 時計・遅延・停止点 | own-hooks |
| `test_disable_stale_priority` | test-hooks | `TestHooks` の `ablation`（`EffectAblation` の `disable_stale_priority`） | † | phase_effect_ab::stale_priority。`Dispatcher` の薄い入口が `test_hooks` から読み、owner の関数へ引数で渡す（own-coord-b、D6） | own-hooks |
| `test_disable_write_set_gate` | test-hooks | `TestHooks` の `ablation`（`EffectAblation` の `disable_write_set_gate`） | † | phase_effect_ab::write_set。`Dispatcher` の薄い入口が `test_hooks` から読み、owner の関数へ引数で渡す（own-coord-a、D6） | own-hooks |
| `test_halt_after_wu_transition` | test-hooks | `TestHooks` の `halt_after_wu_transition` | † | 時計・遅延・停止点 | own-hooks |
| `test_now` | test-hooks | `TestHooks` の `now` | † | 時計・遅延・停止点 | own-hooks |
| `test_policy_clock` | test-hooks | `TestHooks` の `policy_clock` | † | 時計・遅延・停止点 | own-hooks |
| `test_skip_pre_review_sync` | test-hooks | `TestHooks` の `ablation`（`EffectAblation` の `skip_pre_review_sync`） | † | phase_effect_ab::review_sync。`Dispatcher` の薄い入口が `test_hooks` から読み、owner の関数へ引数で渡す（D6） | own-hooks |
| `test_sync_conflict_as_review_fail` | test-hooks | `TestHooks` の `ablation`（`EffectAblation` の `sync_conflict_as_review_fail`） | † | phase_effect_ab::review_sync。`Dispatcher` の薄い入口が `test_hooks` から読み、owner の関数へ引数で渡す（D6） | own-hooks |
| `test_worker_start_delay` | test-hooks | `TestHooks` の `worker_start_delay` | † | 時計・遅延・停止点 | own-hooks |

（116 件。† は `#[cfg(test)]`。unit 別: own-cluster 25・own-maint 10・own-routing 15・own-hooks 10・own-quota 4・own-supervisor 7・own-coord-a 14・own-coord-b 16・own-orchestration 7・stay 8。）

## D2 owner の規則

1. owner の struct の field は private にする。他の module は owner の method を通して読み書きする。
2. owner の method は `Dispatcher` を受け取らない（`&Dispatcher`・`&mut Dispatcher` を引数にしない）。要る値は引数で受ける。
3. owner の module は `crates/task-dispatch/src/` 直下に置き、`dispatcher` module を `use` しない。
4. 移した処理の旧い本体は同じ変更で消す。`Dispatcher` の側には、owner の method を呼ぶ薄い入口だけを残す。
5. 200 行を超える関数を丸ごと owner に移さない。先に D3 の判断と副作用に分け、判断を純粋関数、副作用を owner の method にする。
6. 試験を弱めない。移した処理の試験は同じ assertion のまま owner を通して走らせる。試験を消すなら、代わりの試験が同じ不具合を検出できることを進捗に書く。
7. owner の struct を足した unit は、`structure_guard_<owner>` の名の試験を足す。試験は source を読み、field が private であること、
   method が `Dispatcher` を受けないこと、struct に `#[cfg(test)]` の field が無いことを確かめる。
8. owner を足した unit は、`dispatcher.rs` の module map（ADR-0082）から移した module の旧い行を消し、ADR-0082 に付記を足し、
   `docs/architecture-map.md` に owner の行を足して移した行の path を直す。record まで持ち越さない。

不採用: field を owner 別の struct に包み、`Dispatcher` から `self.cluster.conn` のように互いに参照させるだけの案（梱包だけ）。
どの module でも `&mut Dispatcher` から全 owner の状態を書ける形が残り、owner_conflict 12 件が消えない。

## D3 判断と副作用の分け方

対象は change-map の大きい 7 関数。判断は「入力の struct → 提案の struct」の純粋関数にし、副作用は提案を受けた owner の method が行う。
transaction の範囲は今と同じにする。今 1 つの transaction で書くものを分けず、今別々に commit するものを 1 つにまとめない。

| 関数（今の位置） | 判断（純粋関数） | 副作用の owner |
|---|---|---|
| finish_worker_result_with（`dispatcher/worker_finish.rs`） | `run_settlement::settle(RunFinishInput) -> RunFinishProposal`（今の 349-1281 と 1425-1489）。段の進み方は WU の書き込みの後にもう 1 回の純粋関数（`settle_phase` の入力を作る）で決める | run の終わりと backoff は `RunSupervisor`、WU の遷移と commit は `ExecutionCoordination`、quota と cooldown は `RoutingRuntime` |
| dispatch_one（`dispatcher/dispatch_run.rs`） | `dispatch_admission::admit(AdmissionInput) -> AdmissionProposal`。write set・credential・予算・quota・クラスタ待ち・auto_leaf の既存の判定の結果を組み合わせるだけで、判定を作り直さない | lease の取得と worker の spawn は `RunSupervisor`、担当と gate の書き込みは `ExecutionCoordination` |
| spawn_review（`dispatcher/review_spawn.rs`） | `review_decision::plan_review`。`crates/task-dispatch/src/review.rs` の既存の関数を使い、同じ判定を写さない | review run の登録は `RunSupervisor`、同期と遷移は `ExecutionCoordination` |
| on_review_finished（`dispatcher/review_verdict.rs`） | `review_decision::judge_review`（決定的 check が不合格なら成功にしない） | delivery の保存と task の遷移は `ExecutionCoordination` |
| reclaim_expired_leases（`dispatcher/leases.rs`） | `run_supervisor` の回収の判定（期限切れの lease・手元の run の鍵・時刻 → 回収する鍵と trigger） | lease の解放と run の終了記録は `RunSupervisor`、待ちの削除は `ExecutionCoordination`（鍵を入力に受ける） |
| route_state（`dispatcher/route_select.rs`） | `routing_runtime` の route の状態の判定 | cooldown・limits の更新は `RoutingRuntime` |
| resolve_quota_estimate（`dispatcher/quota_book.rs`） | `routing_runtime::quota_estimate` の見積り | quota の窓と group の閉じ方は `routing_runtime::quota`（group の他 member の event の追記は今と同じく別の書き込み） |

## D4 等価性から共有するものと、しないもの

change-map の equivalence 6 件は verdict がすべて different で、経路全体は共有しない。共有するのは次の純粋な判定だけ。
この表が共有する判定の正本で、後の unit の check は「共有の関数」と「担当 unit」の列を引く。

- 共有の関数は `crates/task-dispatch/src/` からの `module::fn`。担当 unit はその関数を表の module に 1 つだけ定義し、
  2 か所以上の経路から呼び、写しを消す。関数の名は crate の中で 1 つだけにする（同名の関数を他の module に置かない）。
- lease-renew は共有する関数も担当 unit も無い（none）。

| id | 共有する | 共有しない | 共有の関数 | 担当 unit |
|---|---|---|---|---|
| continuation-resume | 保存 session の互換性・拒否・context 上限から Resume か Fresh を返す判定 | session の解決（既に共通） | `sessions::stored_session_fresh_reason` | settle |
| retry-backoff | infra 障害の連続回数と上限から再試行するかの判定と `infra_backoff_delay(n)`（worker 完了と lease 回収で 1 つ） | 回収側の lease の検証 | `run_supervisor::infra_retry_after` | own-supervisor |
| review-result | 決定的 check が不合格なら成功にしない判定と、check 結果から失敗一覧を作る処理 | check の実行（既に共通） | `review_decision::failed_checks` | review-decide |
| run-close | run id・usage・metrics・終端から終了記録を組み立てる処理 | lease の検証・状態遷移・transaction の境界（一律の close(run) は作らない） | `run_settlement::run_end_record` | settle |
| wu-failure | 失敗の署名・同じ失敗の回数・replan の残り・禁止の理由から Replan か Ask を返す上限判定（似た判定 3 か所を 1 つに） | replan の実行 | `run_settlement::replan_or_ask` | settle |
| lease-renew | 無し。`renew_lease` の store 操作は既に共通 | Ok(false) と Err を同じに扱う wrapper（回収の安全条件を壊す） | none | none |

各関数の契約（入力と返す値。今の実装で既に共有されているものの扱いを含む）:

- `sessions::stored_session_fresh_reason`: 今、task と WU の Resume か Fresh の判定は `sessions::decide_continuation` の 1 つで、
  `resolve_continuation_session`（task と WU で共通）だけが呼ぶ。CoS chat は `sessions::cos_chat::decide_cos_chat_session` が別に
  同じ種類の判定（照合 key の変化・前回の拒否・不正な id・context の枯渇・token の上限）をする。共有するのはこの保存 session の照合で、
  入力は照合 key の一致・前回の拒否・id の妥当性・context の枯渇・測った token と上限、返す値は Fresh にする理由（無ければ Resume）。
  `decide_continuation` と `decide_cos_chat_session` の両方がこれを呼ぶ。役割・continuation かどうか・設定の fresh 指定・container・
  cache の有無・token の測り方（`approx_tokens` と `rollover_measure`）・理由の enum への写し方は各関数に残し、理由ごとの
  session の作成と引退（`starts_session`・`retire`）を変えない。
- `run_supervisor::infra_retry_after`: 入力は infra 障害の連続回数 n と `max_infra_retries`、返す値は再試行までの時間
  （n が上限以内なら `task_ops::derive::infra_backoff_delay(n)`、超えたら None）。worker 完了（`worker_finish.rs`）と lease の回収
  （`leases.rs`）の両方が使い、`max_infra_retries` と直接比べる式を残さない。`infra_backoff_delay` は task-ops のまま使う。
- `review_decision::failed_checks`: 今の `review::failed_checks`（verdict の列から `FailedCheck` の列を作る。呼ぶのは
  `review_verdict.rs` の 1 か所）を `review_decision` へ移し、WU の check（`work_units.rs`）と統合の check（`phase_integration.rs`）も
  使う。列が空でなければ成功にしない。`review.rs` に定義を残さない。lease・snapshot の鮮度の条件・event の型・retry と repair の上限は経路ごとに残す。
- `run_settlement::run_end_record`: 入力は run id・usage・metrics・明示の終端、返す値は終了記録（`WorkerFinished` などの組み立て）だけ。
  run を閉じる関数にしない。lease の検証・状態遷移・transaction の境界は経路ごとに残し、`close_aborted_run`・
  `close_run_after_finalisation_failure`・`reconcile_ownerless_runs` を 1 つの閉じる経路にまとめない。
- `run_settlement::replan_or_ask`: 入力は失敗の署名・同じ失敗の回数（既存の `failure_signature`・`task_ops::plan_gate::stalled_replans` の結果）・replan の回数と
  上限（`effective_max_replans`）・replan を禁止する理由（health の停止など）、返す値は Replan か Ask とその理由。`worker_finish.rs`・
  `work_units.rs`・`phase_integration.rs` の上限の比較をこれに置き換える。replan の実行・WU の書き込み・決定要求は各経路に残す。

分けたままにするもの: security 境界の独立の検証（credential gate・db guard・browser の policy broker は、それぞれが自分で検証する）、
eval の試行（`eval_trials`）と CoS chat（`cos_chat`）の run の起動と終わり（試行の隔離と thread の session という別の契約を持つ）。

## D5 接続の契約

owner の間は既存の `Trigger`・`Event` と `execution_scheduler::decide` だけでつなぐ。全 domain に共通の event 基盤・command bus は作らない。
判断の関数は提案（次の `Trigger`、追記する `Event` の列、owner への指示）を返し、`Dispatcher` の薄い入口が提案を owner の method に順に渡す。
`dispatch_admission` は既存の判定の結果を組み合わせるだけで、新しい判定の型を作らない。

## D6 ablation と試験用フックの隔離

- phase_effect_ab の 4 flag（`test_skip_pre_review_sync`・`test_sync_conflict_as_review_fail`・`test_disable_write_set_gate`・
  `test_disable_stale_priority`）は評価用 fixture `PhaseAblation` に移し、`TestHooks` の中に置く。
- 時計・遅延（`test_now`・`test_policy_clock`・`test_worker_start_delay`）、停止点（`before_integration_start`・`test_halt_after_wu_transition`）、
  `test_cos_reserved_sources` は `TestHooks` に置く。
- `Dispatcher` の `#[cfg(test)]` の field は `TestHooks` の 1 個だけにする（今は 10 個）。
- `write_set_gate.rs` の `test_disable_write_set_gate` と `stale_priority.rs` の `test_disable_stale_priority` は、`Dispatcher` の薄い入口が
  `TestHooks` から読んで引数で owner の関数に渡す。owner の struct に `#[cfg(test)]` の flag を足さない。本番の build では入口が
  「ablation なし」の値を渡す。
- 新しい試験用の flag を `Dispatcher` に足さない。足すなら `TestHooks` か `PhaseAblation` に足す。

## D7 反例試験・移行順・戻し方

### 反例試験（分割の前に今の実装に対して固定する）

change-map の「反例試験の不足」の 5 節に対応する。各試験の doc comment に、守る不変条件と既存の試験で検出できない理由を書く。

| 範囲 | 反例 | unit |
|---|---|---|
| lease | 回収側が期限切れ snapshot を取った直後に別の接続が renew する。run A を終えて run B が取った後に古い回収側が再開する。現在の保持者を回収しない | cex-lease |
| restart | 新 active が reviewer A を ownerless として閉じ reviewer B を始めた後、旧 draining instance から A の合格が届く。A の run 行は Running に戻らない | cex-lease |
| 同時完了 | run A の Done の処理待ちと lease の期限が同じ tick に来て、人のコメントか cancel が先に確定する。WU 遷移の直後と task 遷移の直前に人の操作を挟む | cex-lease |
| review/integration | review A の合格の後、verdict の保存の前に main が進む。段の repair か人の replan が先に確定した後に、旧 review と旧統合の完了が遅れて届く | cex-review |
| 権限/予算 | credential の resume の claim の後、同じ木の別 run の終わりで USD 上限か費用不明になる。credential の解消だけで予算を迂回しない。quota group の 2 つの終わりが続けて届く | cex-review |

再現は注入時計・出来事待ち・試験専用の gate で決定的に行う（ADR-0125）。CPU に負荷をかけない。反例が今の実装で落ちたら、その unit では本体を直さず、
進捗に書いて repair か replan に回す。

### 移行順

1. cex-lease・cex-review: 反例試験を今の実装に対して固定する。
2. own-cluster・own-maint・own-routing・own-hooks: 他の owner と共変更の少ない状態から分ける（cluster は `dispatcher.rs` との組だけ）。
3. sync-policy: operator が D8 の patch を main に入れた後、その main を取り込む。
4. adr-align: D1 の表に unit 列を足して終わった unit の置き場を畳み、D4 の表に共有の関数と担当 unit の列を足す。後の unit の check は
   この 2 つの表を引き、unit は ADR を変えない。
5. own-quota → own-supervisor → own-coord-a → own-coord-b → own-orchestration（この順に直列）: lease と予算の状態、調整の状態、
   残りの周辺の状態を移す（D8 の高 risk の class が新しい file に当たってから）。own-coord-a は `ExecutionCoordination` を作って
   write set・review の同期・統合の依存・WU 準備の失敗・credential・browser・cluster の待ちを移し、own-coord-b は task・WU の待ち・
   check と統合の process・channel・tick・停滞の見張りを移す。
   - own-supervisor から own-coord-b までの間、lease の回収で消す待ち（`awaiting_human`・`checking`・`integrating`・`pending_subjects`）は
     まだ `Dispatcher` にある。この間は `Dispatcher` の薄い入口が、`RunSupervisor` の回収の提案が返す鍵（`RunKey`・`TaskId`）でこれらを消す。
     own-coord-b がこれらを `ExecutionCoordination` に移し、鍵を受ける `ExecutionCoordination` の method で消すようにして、薄い入口の削除を消す
     （D1「run の集合と lease の照合」、D3 の reclaim_expired_leases の行）。
6. settle → admit → review-decide: D3 の判断を純粋関数に分け、D4 の共有の関数を定義する。
7. record: 実測を取り直して進捗と ADR の状態を締める。

### 戻し方

unit ごとの commit を `git revert` で戻す。新旧を切り替える flag・互換の分岐は置かない（ADR 2026-10-11 破壊的変更）。
policy の patch を戻すときは、operator が policy だけの branch で revert する。

## D8 lease・budget の判断の移動先と policy の path

移動先（後の unit の check がこの名を固定する）:

- lease: `crates/task-dispatch/src/run_supervisor.rs`・`crates/task-dispatch/src/run_settlement.rs`
- budget: `crates/task-dispatch/src/routing_runtime/quota.rs`・`crates/task-dispatch/src/routing_runtime/quota_estimate.rs`・
  `crates/task-dispatch/src/run_settlement.rs`・`crates/task-dispatch/src/dispatch_admission.rs`

profile の高 risk の class と capability-map.json の owner path に、この file を足す必要がある。2 つとも profile の `policy_paths` で、
候補 branch で変えると rule policy.changed が落ちる。足す内容は git apply で当たる patch
[policy-paths.diff](../progress/2026-11-11-health-v2-r4/policy-paths.diff) と説明
[policy-paths.md](../progress/2026-11-11-health-v2-r4/policy-paths.md) に書いた。足すだけで、今の path は消さない。

旧い file を消すときの rule arch-map（`scripts/dev/repo-health/rules/arch_map.py`）の当たり方は policy-paths.md に試算を書いた。要点:

- 地図の行が path を名指しする file（`dispatch_run.rs`・`worker_finish.rs`・`review_spawn.rs`・`review_verdict.rs`・`token_budget.rs`・
  `housekeeping.rs`・`ownerless_runs.rs`）は、地図を直さずに消すと arch-map.wrong_path に当たる。消す unit が同じ変更で地図の行を直す。
- capability-map.json の owner path（`dispatcher/leases.rs`・`dispatcher/ownerless_runs.rs`・`dispatcher/quota_book.rs`・
  `dispatcher/token_budget.rs`・`dispatcher/dispatch_run.rs`・`dispatcher/route_select.rs` ほか）は、地図の 59 行目の
  `crates/task-dispatch/src/dispatcher/` が残る間は消しても当たらない。この dir を地図から外すと arch-map.wrong_owner と missing_invariant に当たる。
- そこで capability-map.json の owner path と profile の高 risk の正規表現が名指しする file は、policy から旧い path を撤去するまで
  `Dispatcher` の薄い入口（owner の method を呼ぶだけ）として残す。旧い本体は D2 の 4 のとおり消す。

## 付記 2026-11-12: own-cluster の実装（ClusterRuntime）

- `ClusterRuntime`（`crates/task-dispatch/src/cluster_runtime.rs`）が持つ field の置き場は D1 の表（unit 列が own-cluster の行）。
  候補が cluster-runtime でない port 9 件（候補 composition-root の 7 件と候補 test-hooks の probe 2 件）も移した理由: unit own-cluster の
  受け入れ条件が「cluster の field が `Dispatcher` から消え `ClusterRuntime` 1 個になる」で、この port を読むのは `ClusterRuntime` の
  method だけだから。port は `Dispatcher` の setter（celeris の配線は変えない）が `ClusterRuntime` の setter に渡す。
- クラスタの待ちの置き場も D1 の表（unit 列 own-coord-a）。own-cluster は移していない。
- クラスタ job の durable wait のうち、wait の行・task と WU の遷移（`finish_cluster_job_wait`・`time_out_cluster_job_wait`・再開）は
  task・WU の待ちなので `dispatcher/cluster_job_wait.rs` に残した。`ClusterRuntime` は poll のスレッドと結果の受け口
  （`take_job_poll`・`start_job_poll`）と poll の要求の組み立て（`job_poll_request`）を持つ。
- owner の外の値（store・`[[clusters]]`・cooldown・`--mode verify`・単調時計・tick の間隔）は `ClusterInputs` で受ける。単調時計は
  `Dispatcher::monotonic_clock` が返す closure で、`monotonic_now` と同じ時計（試験の差し替えを含む）を使う。
- 試験 `structure_guard_cluster_runtime` が D2 の 1〜3・7 を source から確かめる。

## 付記 2026-11-12: own-maint の実装（HostMaintenance）

- `HostMaintenance`（`crates/task-dispatch/src/host_maintenance.rs`）が持つ field の置き場は D1 の表（unit 列が own-maint の行）。
  候補が host-maintenance でない 3 件（候補 composition-root の sweep の port 2 件と候補 execution-coordination の中止された task の
  作業場所）も移した理由: unit own-maint の objective がこの 3 件を移す field に挙げ、受け入れ条件が「挙げた field が `Dispatcher` から
  消え `HostMaintenance` 1 個になる」だから。sweep の port は `Dispatcher` の setter（celeris の配線は変えない）が `HostMaintenance` の
  setter に渡す。中止された task の作業場所は `HostMaintenance` に置いたままにする（own-coord-a・own-coord-b は移さない。D1 の表）。
- facade の `tick` は `refresh_disk_ready` を drain より前に呼び、他の module は `disk_ready()` で読む。
- 候補 host-maintenance のうち own-maint が移さなかった 2 件の置き場も D1 の表（unit 列 own-orchestration。owner は `HostMaintenance`）。
- 実行中の run と判定中の review の作業場所を消さない条件は、`Dispatcher::tasks_in_flight`（`running` の鍵の task と `reviewing` の鍵）を
  入口が組んで `HostMaintenance::cleanup_cancelled_worktrees` に渡す。片付けの判断は純粋関数 `plan_workspace_cleanup`
  （走っている → 触らない、中止 → 消す、終端 → 残して未コミットを 1 行記録、task が無い → 記録だけ落とす）。
- owner の外の値（store・`[scratch]`・`shared_build_cache`・build cache と releases の dir・`min_free_disk_mb`・workspace の root・
  prune の秒数・`--mode verify`・注入時計の値）は `MaintenanceInputs` で受ける。保守 executor の失敗は `MaintenanceError`
  （store と scratch pool の lock）で返し、入口が今と同じ `DispatchError` の variant に写す。
- 試験 `structure_guard_host_maintenance` が D2 の 1〜3・7 を source から確かめる。

## 付記 2026-11-12: own-routing の実装（RoutingRuntime）

- `RoutingRuntime`（`crates/task-dispatch/src/routing_runtime.rs`）が持つ field の置き場は D1 の表（unit 列が own-routing の行）。
  候補 composition-root の 5 件も移した理由: unit own-routing の objective がこの 5 件を移す field に挙げ、受け入れ条件が「挙げた field が
  `Dispatcher` から消え `RoutingRuntime` 1 個になる」だから（この付記の初版は 5 件のうち 2 件を「表に無い」と書いたが、2 件とも
  表に候補 composition-root の行があった）。候補 routing のうち own-routing が移さなかった 4 件の置き場も D1 の表（unit 列 own-quota）。
- `route_state`（約 220 行）は D3 に従い、判断を `routing_runtime/route_state.rs` の純粋関数 `build_route_state(RouteStateInputs) -> RouteState`
  に分けた。走っている run・review の `(source, account)` は `Dispatcher::route_state` が集めて渡す（run の表の owner は別 unit が作る）。
  `RoutingRuntime::route_state` が走査 cache を満たし、帳簿の lock を借りて関数を呼ぶ。`RouteState`・`account_adapter_for_source_kind`・
  `source_account_pool`・`DispatchRoutingSettings`・`ClassificationBoard` は `dispatcher` の外の `routing_runtime` に移した（owner が
  `dispatcher` module を使わないため）。公開 API の path は `task_dispatch::` 直下のままで変わらない。
- `ClassificationBoard` の `BoardItem` が持つ `CredentialGate` は `credential_gate.rs`（高 risk の credential の path）の型で、この unit は
  その file を変えないので、crate 直下の re-export（`crate::CredentialGate`）で参照する。型を移すかは credential の owner を決める unit に任せる。
- 試験の test-only の `test_cos_reserved_sources` は `Dispatcher::route_state` の `#[cfg(test)]` の後処理に残した（own-hooks が移す）。
  試験の field 直参照（`source_cooldowns`・`account_limits`）は `#[cfg(test)]` の method（`insert_source_cooldown_for_test`・
  `set_stored_limit_for_test`）に置き換えた。
- 試験 `structure_guard_routing_runtime` が D2 の 1〜3・7 と、純粋 module が `Dispatcher`・store・時計・lock の語を持たないことを source から確かめる。

## 付記 2026-11-12: own-hooks の実装（TestHooks・EffectAblation）

- `Dispatcher` の `#[cfg(test)]` の field は `test_hooks: tests::hooks::TestHooks` の 1 個（`crates/task-dispatch/src/dispatcher/tests/hooks.rs`）。
  `TestHooks` が持つ field の置き場は D1 の表（unit 列が own-hooks の行。owner 列に `TestHooks` の中の名を書いた）。D6 の `PhaseAblation` は
  `EffectAblation`（`dispatcher/tests/phase_effect_ab.rs`）の名で置いた。
- 本体が ablation を読むのは `test_hooks.ablation` の 1 か所で、読む行は今と同じ `#[cfg(test)]` の行（本番の build に型も分岐も無い）。
  write-set gate と stale 優先の判断はまだ `impl Dispatcher` の method。引数で渡すのは、write-set gate は own-coord-a、stale 優先は
  own-coord-b が行う（D1 の表の書き手の扱い。この付記の初版は admit・review-decide と書いた）。
- 試験 `dispatcher/tests/structure_guard.rs` が、`Dispatcher` の struct の本体で条件に `test` を含む `#[cfg(...)]` 属性が 1 個より多いこと、
  一覧 `OWNER_STRUCTS`（今は `ClusterRuntime`・`HostMaintenance`・`RoutingRuntime`）の struct に 1 個でもあることを落とす。field の名前は見ない。
  owner を作る unit は自分の struct をこの一覧に足す。owner ごとの guard にあった同じ assert は消した。

## 付記 2026-11-14: D7 の反例ごとの試験と、成り立たなかった反例の修正（record-fix）

D7 の表の行ごとに、反例を固定した試験の名を書く。試験はすべて `crates/task-dispatch/src/dispatcher/tests/` の下
（`cex_lease_restart.rs`・`cex_review_authority.rs`・`cex_late_completion.rs`・`cex_same_tick.rs`）。対応は各試験の doc comment の不変条件を読んで付けた。
初版（record-fix）は右の列に、反例の名を持つ試験が無い順序を書いた。2026-11-15 に unit record-d7 が、計画 v10 の段 dep-fix（fix-promote）と
段 pin-rest（cex-race・cex-tick・cex-late2）の試験を足し、右の列を全行「無し」にした。進捗は
[2026-11-11-health-v2-r4.md](../progress/2026-11-11-health-v2-r4.md) の「D7 の反例と試験」。

| 範囲 | 試験 | 試験の無い部分 |
|---|---|---|
| lease | `cex_stale_holder_late_finish_does_not_overwrite_the_reassigned_run`（run B が取った後に旧持ち主 A の完了が遅れて届く）、`cex_orphan_takeover_leaves_the_run_held_in_this_instance`・`cex_orphan_takeover_leaves_a_run_whose_active_holder_lives`（現在の保持者を回収しない）、`cex_lease_renew_after_expired_snapshot_keeps_the_holder`（回収側が期限切れの snapshot を取った直後に保持者が renew する。cex-race。fix-store・fix-reclaim が直した） | 無し |
| restart | `cex_draining_instance_reclaims_its_expired_lease_without_redispatching`、`cex_restart_after_crash_between_wu_and_task_transitions_is_idempotent`、`cex_restart_after_wu_done_promotes_dependents_once`（WU の done の後に落ちても依存 WU が 1 回だけ ready に上がる。fix-promote）、`cex_reclosing_a_run_after_worker_finished_does_not_write_twice`、`cex_holder_reclosing_an_already_finished_run_does_not_write_twice`、`cex_integration_restart_mid_phase_integration_does_not_merge_twice`、`cex_integration_restart_after_the_integration_unit_is_done_does_not_integrate_again`、`cex_integration_restart_keeps_the_stage_pause`、`cex_restart_old_reviewer_pass_after_ownerless_close_is_ignored`（新 active が reviewer A を ownerless として閉じた後に、旧 instance から A の合格が届く。cex-race。fix-verdict が直した。旧 instance は判定の保存まで task ごとの review lock を持つので、B は A の合格の後に起きる。試験はこの lock が B を止めることも assert する） | 無し |
| 同時完了 | `cex_two_parallel_work_unit_runs_finishing_in_one_tick_lose_no_update`、`cex_run_finish_and_work_unit_check_finish_in_one_tick`、`cex_human_cancel_precedes_successful_worker_completion`、`cex_human_pause_survives_completion_and_holds_continuation`、`cex_human_unanswered_question_stays_blocked_across_housekeeping`、`cex_done_and_lease_expiry_in_one_tick_close_the_run_once`（人の cancel の確定の後、run の Done の処理と lease の期限が同じ tick に来る。cex-tick）、`cex_human_cancel_between_wu_and_task_transitions_is_kept`・`cex_human_comment_between_wu_and_task_transitions_is_kept`（WU の done の直後、Task の遷移の前に人の cancel・comment が確定し、再起動する。v1 の計画で固定した。cex-tick） | 無し |
| review/integration | `cex_review_late_pass_on_the_old_candidate_does_not_pass_the_rebased_candidate`（合格の後、verdict の保存の前に target が進む）、`cex_review_worker_claim_does_not_override_a_failing_check`、`cex_review_worker_claim_is_not_done_before_or_against_the_reviewer`、`cex_review_resync_cap_halts_and_starts_no_more_reviewer_runs`、`cex_integration_sync_conflict_schedules_one_repair_and_never_passes_the_conflict`、`cex_late_review_and_integration_after_replan_are_dropped`（人の replan が先に確定した後に旧い統合の完了が届く。cex-late）、`cex_late_integration_after_stage_repair_is_dropped`（段の repair が先に確定した後に旧い統合の完了が届く。cex-late2）、`cex_late_review_pass_after_replan_is_dropped`・`cex_late_review_pass_after_repair_is_dropped`（replan・段の repair の後に旧 review の合格が届く。cex-late2。late-review が直した） | 無し |
| 権限/予算 | `cex_credential_wait_holds_task_and_unit_across_retry_deadline`、`cex_credential_atomic_task_waits_for_verified_resume`（fix-cred）、`cex_credential_cancel_after_resume_claim_never_dispatches`、`cex_budget_tokens_after_credential_resume_stops_continuation_and_review`、`cex_budget_tree_usd_limit_holds_continuation`、`cex_budget_unknown_cost_holds_continuation`、`cex_budget_credential_resume_does_not_bypass_tree_stop`、`cex_quota_group_two_consecutive_ends_are_both_counted`・`cex_quota_group_two_consecutive_ends_unknown_cost_stops`（quota group の 2 つの終わりが続けて届く。cex-late） | 無し |

今の実装で成り立たなかった反例は 6 件で、D7 の規則どおり、反例を見つけた run は本体を直さず、repair か replan で owner を直した
（5 件は別の unit が直し、late-review は replan で同じ unit の key のまま修正を受け持った）。1・2 件目は cex-review の未解決 1・2、
3 件目は cex-lease の未解決、4〜6 件目は段 pin-rest で見つけたもの。

- restart と integration（統合 WU を done にした後、Task の遷移の前で落ちると `PhaseIntegrated` が残らない）: fix-integ が
  `finish_phase_integration` の書き込みを 1 つの transaction にした（[ADR 2026-11-14 phase-integration-finish-one-write](2026-11-14-phase-integration-finish-one-write.md)）。
  試験は `cex_integration_restart_after_the_integration_unit_is_done_does_not_integrate_again`（`PhaseIntegrated` 1 件の assert を足した。
  修正の前は left 0・right 1 で落ち、修正の後に通った）と `cex_integration_restart_keeps_the_stage_pause`。
- 権限（atomic task は credential の検証の一時失敗の後も秘密 file だけで run を起こす）: fix-cred が `credential_gate_hold` で開いた
  credential_wait を見るようにした（[ADR 2026-11-14 atomic-task-credential-verified](2026-11-14-atomic-task-credential-verified.md)）。
  試験は `cex_credential_atomic_task_waits_for_verified_resume`（修正の前は `dispatched` が left 1・right 0 で落ち、修正の後に通った）。
- restart と依存 WU（v1 の計画で WU a を done にした書き込みの直後、依存 WU の `dependency_ready` の前で落ちると、再起動の後に b・c が
  pending のまま残り Task が進まない）: fix-promote が `Dispatcher::wu_dispatch_gate`（`dispatcher/work_units.rs`）の `promote_newly_ready` を
  計画の版によらず呼ぶようにした（[ADR 2026-11-14 dependency-promotion-every-plan-version](2026-11-14-dependency-promotion-every-plan-version.md)）。
  試験は `cex_restart_after_wu_done_promotes_dependents_once`（修正の前は exit 100。60.3 秒で `status=Ready b=[] c=[]` の assert で落ちた。
  修正の後は通り、b・c の `dependency_ready` は 1 件ずつ）。`cex_restart_after_crash_between_wu_and_task_transitions_is_idempotent` は
  Task が Done に届くまで回す形に直した（回収の冪等性の assert は残した）。
- lease（回収側が期限切れの snapshot を取った直後に保持者が renew しても、回収側が古い判断のまま lease を消す）: fix-store が
  `TaskStore::apply_transition_if_lease` を足し、fix-reclaim が `RunSupervisor::release_lease` を snapshot の lease との照合付きにした
  （[ADR 2026-11-15 lease-reclaim-compare-and-release](2026-11-15-lease-reclaim-compare-and-release.md)）。試験は
  `cex_lease_renew_after_expired_snapshot_keeps_the_holder`（修正の前は exit 100。`report.reclaimed` が left 1・right 0 で落ちた。修正の後に通った）。
- restart と review（ownerless として閉じた reviewer A の遅れた合格が Task を Done にし、A の `WorkerFinished` が 2 件になる）: fix-verdict が
  `on_review_finished` で reviewer run の `runs` 行が閉じていれば結果を捨てるようにした（[ADR 2026-10-03 ownerless-running-runs](2026-10-03-ownerless-running-runs.md) の付記 2026-11-14）。
  試験は `cex_restart_old_reviewer_pass_after_ownerless_close_is_ignored`（修正の前は exit 100。`cex_lease_restart.rs` の A の合格を使った assert で落ちた。修正の後に通った）。
- review と計画の開き直し（最終 review の間に replan・段の repair が確定しても、旧い合格が Task を Done にする）: late-review が
  `on_review_finished` で、走らせる unit が残る計画なら判定を捨て、`Trigger::ReviewPlanReopened` で Reviewing → Ready に戻すようにした
  （[ADR 2026-11-14 review-verdict-after-plan-reopen](2026-11-14-review-verdict-after-plan-reopen.md)）。試験は
  `cex_late_review_pass_after_replan_is_dropped`・`cex_late_review_pass_after_repair_is_dropped`（修正の前は 2 本とも
  `status=Done transitions=[… (Done, "review_pass")]` の assert で落ちた。修正の後に通った）。

D1 の表の `ProbePorts` の 3 行の field 列は、change-map の名 `now_unix_fn`・`knowledge_probe`・`eval_version_probe` から、実装の名
`now_unix`・`knowledge`・`eval_version` に直した（owner と unit は変えていない）。

## 付記 2026-11-16: 研究 ablation（EffectAblation）の撤去（loc-reduction-v3 E）

- 人の決定（task 01M7J3NKVAH9NG53C5FEFNQJYK の問いへの答え、候補 C12）で、試験用の ablation の分岐を消した。`EffectAblation`
  （`skip_pre_review_sync`・`sync_conflict_as_review_fail`・`disable_write_set_gate`・`disable_stale_priority`）と `TestHooks.ablation`、
  本体の読み口 `write_set_gate_disabled`・`stale_priority_disabled`・`pre_review_sync_enabled`、引数 `gate_disabled`
  （`ExecutionCoordination::admit_write_set`）・`priority_disabled`（`enter_review_sync_queue`・`order_review_sync_queue`）が無い。
- `phase_effect_ab` の review_sync・stale_priority・write_set は on（今の仕組み）だけを走らせ、on の値（run 数・衝突 0・repair 0・
  stale の待ち 0・attempts 0）を確かめる。off（旧経路）を再現する試験は契約（研究の A/B 比較）ごと廃止した。
- D1 の表の `TestHooks` の行と field の表の `test_disable_stale_priority`・`test_disable_write_set_gate`・`test_skip_pre_review_sync`・
  `test_sync_conflict_as_review_fail` の行、上の付記「own-hooks の実装」の `EffectAblation` の記述は当時の記録で、現行の実装ではない。
  D6 の規則（試験用の切替は `TestHooks` の 1 field に置く）は変えない。

## 付記 2026-12-07: `TestHooks` の置き場の移動（feature `test-clock`）

- `TestHooks` を `dispatcher/tests/hooks.rs` から `dispatcher/test_hooks.rs` へ移し、`#[cfg(any(test, feature = "test-clock"))]` で
  compile する（ADR 2026-12-07-goal-loop-human-ops-e2e-harness D1）。`Dispatcher` の試験用の field は `test_hooks` の 1 個のまま（D6）。
- feature `test-clock` で有効になる field は壁時計の `now` だけで、他の field は `#[cfg(test)]` のまま。壁時計の読み手は
  `dispatcher/clock.rs` の `wall_clock()` に 1 本化した（CoS chat の run の時計も同じ関数を使う）。
