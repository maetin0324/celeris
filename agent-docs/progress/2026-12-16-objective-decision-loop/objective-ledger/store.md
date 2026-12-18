---
title: objective-decision-loop objective-ledger store — 追記専用の表 objective_decisions、adopt と root の結び付き、adopt 由来の集合の数え上げ
tasks: [01MA0AD5A8CJNY7HST91Y91X4N]
status: done
updated: 2026-12-16
---
# objective-ledger / store

完了日: 2026-12-16。[ADR 2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) の D2 と付記 A1・A2・A6（値の検査）・A8 の store を足した。

## 実装前 brief
1. 根本原因: 目的ごとの採否・終了を残す場所と、`adopt` から作った root をたどる記録が無い。このため root を替える（retry する）と、自己改善の累計を数えられない。
2. 責務 owner: `task_core::objective_decisions`（付記 A8）。結び付きの行は既存の `task_idempotency_keys`。
3. 既存の再利用先: `SqliteStore::idempotency_lookup_tx`・`idempotency_record_tx`、`is_root_task`、`tasks.root_id` の索引、`Event::Retried`、`project_run_usage_between` の条件と行の写し方。
4. 選択肢: (a) controller の判断の表（0112）に書く、(b) retry のときに結び付きの行を足す、(c) 新しい追記専用の表と、読むときに導く集合。ADR D2・A2 のとおり (c)。(a) は controller の計数を変え、(b) は retry の経路を変えて正本が 2 つになる。
5. 新しい状態・分岐・fallback・port: 表 `objective_decisions` と、events の部分 index `idx_events_retried_from`（retry の後継を全件走査せずに引くため。状態ではない）。fallback・切替・port は無し。
6. 撤去対象: 無し。`project_run_usage_between` の中の写し方と条件は `ProjectRunUsage::from_row`・`COUNTED_TASK_RUN_SQL` に移し、元の記述は消した。
7. 不変条件: 判断は追記だけ、0112 の行と `human_epoch` は変わらない、1 つの `adopt` に root は 1 つ、retry で替えても費用・試行数・枠は減らない。試験は下の表。

## 変更
- `objective-ledger store repro: …（16 件が落ちる）` — 試験と、compile して落ちる最小の stub。
- `objective-ledger store fix: …` — migration 0129 と本体。版 129 に合わせた既存の試験の版数と、`campaign` の `SUPPORTED_SCHEMA_VERSIONS`。

| 受け入れ条件 | 実装 | 試験（接頭辞 `decision_loop_objective_store_`） |
|---|---|---|
| 0 表と trigger | `0129_objective_decisions.sql`（UPDATE・DELETE を無条件に拒む） | `is_append_only_for_raw_sql`、`migration_only_adds`、`records_the_five_kinds`、`requires_the_fields_of_each_kind`、`checks_the_objective_key_shape`、`checks_the_reevaluation_condition`、`leaves_the_controller_rows_untouched` |
| 1 結び付き | `bind_adopted_root_tx`（鍵は `adopted_root_key` の 1 関数） | `binds_one_root_per_adopt`、`refuses_to_bind_other_decisions` |
| 2 集合と数え上げ | `adopted_lineage` → `root_count`・`open_root_count`・`run_usage`（まとめて読む口は `adopted_totals`） | `lineage_ignores_rows_of_other_operations`、`lineage_is_empty_without_a_binding`、`lineage_usage_matches_the_project_budget_rows`、`lineage_uses_the_indexes` |
| 3 retry の後継 | 同上 | `lineage_counts_the_retry_of_a_root`、`lineage_follows_a_chain_of_retries`、`lineage_follows_the_retry_of_a_task_in_the_tree` |

- project_retention との関係: GC の対象は `RETENTION_TABLES` の 3 表だけで、この表は入っていない。GC を流しても行は残り、許可の行（`project_retention_permit`）を手で入れても DELETE は拒まれる。
- `cos_operations` は読まない。retry の store の経路は変えていない。

## repro と fix の出力
- repro の commit: `cargo nextest run --no-fail-fast -p task-core decision_loop_objective_store_` → exit 100、`16 tests run: 0 passed, 16 failed`。落ち方は stub の `Store(Invalid("objective_decisions: not implemented"))` など。
- fix の commit: 同じ command → exit 0、`16 tests run: 16 passed`。
- repro は stub で一様に落ちるので、fix の code から仕組みを 1 つずつ外して、対応する試験だけが落ちることも確かめた（確かめた後に戻した）。

| 外したもの | 落ちた試験 |
|---|---|
| `Event::Retried` をたどる項 | `lineage_counts_the_retry_of_a_root`・`lineage_follows_a_chain_of_retries`・`lineage_follows_the_retry_of_a_task_in_the_tree`・`lineage_uses_the_indexes` |
| `root_id` をたどる項 | `lineage_follows_a_chain_of_retries`・`lineage_follows_the_retry_of_a_task_in_the_tree`・`lineage_uses_the_indexes` |
| operation の条件 | `lineage_ignores_rows_of_other_operations` |
| DELETE の trigger | `is_append_only_for_raw_sql` |
| `adopt` の検査 | `refuses_to_bind_other_decisions` |

## 証拠（fix の commit で実行。その後に変えたのはこの記録だけ）
- `bash scripts/dev/test-affected.sh` → exit 0（`9297 tests run: 9297 passed (23 slow), 35 skipped`）。repo health の `size.responsibility-growth`・`deps.cycle` は pass。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0

## 本番への移行
- 昇格のときに daemon が migration 0129 を当てる。表・索引・trigger の追加だけで、既存の行は変えない。events の部分 index を作るので events を 1 回走査する（本番の DB での所要時間は未計測）。版 128 の release は版 129 の DB を開けない。

## 未解決事項
- 委譲（`delegate.json`）の子は集合に入らない。`materialize_delegated` は `parent_id` だけを付け、`tree` を付けない（`tasks.root_id` は NULL）ので、付記 A2 の 2 つの規則ではたどれない。`adopt` の root が計画を持たずに委譲すると、子の費用が累計から漏れる。付記 A2 に「`parent_id` が集合の task」を足すかどうかの判断が要る。
- 付記 A6 の「root の A2 と同じ閉包」を任意の root から引く口は無い。`adopted_lineage` は結び付きからだけ始める。ledger-read で要るときは、`LINEAGE_SQL` の始点を差し替える関数をこの module に足す。
- API の冪等キーで `objective:` を断る検査（付記 A1）はこの WU に入っていない。接頭辞は `ADOPTED_ROOT_KEY_PREFIX` を使う。手で名乗った行は operation が違うので集合には入らないが、同じ鍵の `adopt` を結べなくする。
- `docs/architecture-map.md` に `task_core::objective_decisions` の行を足していない（この WU の目的に無い path のため）。

## 提案
なし
