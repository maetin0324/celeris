---
title: モデル一覧の変化（追加・消失・復活）を人に知らせ、web で catalog を読めるようにする
tasks: [01MAFBM9QQHH0FG7F9JSXBBTXC]
status: done
updated: 2026-12-22
---
# モデル一覧の変化を人に知らせ、web で catalog を読めるようにする

完了日: 2026-12-22

## 設計 brief（実装の前に書いた）

1. **根本原因**: 発見（`celeris::model_discovery`）は変化を event `model_catalog_changed` に記録しているが、
   通知を作る同期 `task_ops::notify_feed::sync_events` は `Transitioned → done` しか読まない。CoS の triage は
   通知（`feed_notices`）を読むので、通知が無ければ CoS にも届かない。web で catalog を読む画面は 2026-10-13 に消えた。
   発見の失敗は `model_catalog_discovery` の最後の 1 行に上書きされるだけで、続けて失敗しても誰にも届かない。
2. **責務 owner**: どの出来事を通知にするかは `task_ops::notify_feed`（ADR-0133 D3.3）。通知の種類は
   `task_core::feed::NoticeKind`。画面は `web/features/ops/sources-screen.tsx`（LLM source 画面）。
3. **既存の再利用先**: 冪等と束ねは `SqliteStore::notice_record_batch`・`notice_sources_known`（`feed_sources` の主キー）。
   catalog の読み取りは `model_catalog_list`・`model_catalog_discovery_records`（読み取り接続）。API は既存の
   `GET /api/v1/llm/models`。web の realtime は既存の `model_catalog_changed → llmModels`（`modelKeys.all`）。
   CoS への経路は既存の notice triage。
4. **選択肢**:
   - 通知の種類: (a) 新しい `model_catalog` を足す（採用。通知画面で種類として絞れ、ADR-0133 D3.1 の「追加は ADR で」に
     付記で従う）。(b) `report`・`bad_news` を使う（変化は悪い知らせではなく、報告の束 `report:project:*` と意味が違う）。
   - 束ね: (a) source ごとに `model_catalog:<source>`（採用。発見は 1 時間ごとで、出入りを繰り返す source が通知を
     増やし続けない）。(b) event ごとに 1 束（変化のたびに 1 件増える）。
   - 画面の置き場所: (a) LLM source 画面 `/sources` の節（採用。ADR llm-source-harness-selection「API と画面」で catalog は
     source の持ち物）。(b) 独立した `/models`（ADR の分け方と合わない）。(c) routing 画面の節（routing は選択の画面）。
   - 発見の連続失敗: (a) 状態から導く（最後の失敗 − 最後の成功 ≥ 24 時間、最後の成功は catalog の `last_seen` の最大）
     （採用。migration も新しい event も要らない）。(b) 連続失敗の回数の列を足す（store の高 risk の path に migration）。
     (c) 通知しない（qwen が 40 時間失敗していても届かない）。
   - routing で使われているモデルの消失: 通知の文面・強さで区別しない（理由は ADR-0133 の 2026-12-22 付記 M3。
     routing の宣言は celeris の config にあり、突き合わせの規則を task-ops・web に写すと二重実装になる。候補が尽きた
     場合は既存の `unroutable`・`failed` が受信箱に出る）。
5. **新しい状態・分岐・fallback・port**: `NoticeKind::ModelCatalog` の 1 種（DB の列は文字列で migration なし）。
   `notify_feed` に event `ModelCatalogChanged` の分岐と、発見の記録から作る連続失敗の通知の 1 関数。state・fallback・port は無し。
6. **撤去対象**: 無し（旧 `/models` 画面は既に消えている。上書きの編集・役割の割り当て・発見のボタンは戻さない）。
7. **不変条件と試験**:
   - 1 行の `model_catalog_changed` から source ごとに 1 件の通知、本文に追加・消失・復活のモデル名、同じ event を 2 回同期しても
     増えない → `notify_feed_model_catalog_change_one_notice_per_source_with_names`。
   - 連続失敗は 24 時間以上で 1 件、同じ続きは増えない、一度も成功していない source は出ない →
     `notify_feed_discovery_failing_for_a_day_is_bad_news_once_per_streak`。
   - 新しい出来事が無い同期は書き込み接続を取らない → 既存の `notify_feed_sync_reads_only_new_sources_and_writes_nothing_when_idle`。
   - 画面は source ごとのモデル・available・first_seen・last_seen・最後の発見の結果を出し、`model_catalog_changed` の
     realtime で取り直す → `web/features/ops/model-catalog-section.test.tsx`。
   - 新しいモデルを routing の候補に入れない → `celeris::config::apply_model_catalog` は変えない（候補を外すだけ）。

## 変更
- `phase 1: モデル catalog の変化と発見の連続失敗の通知、catalog を読む節の置き場所を設計 brief と ADR の付記に書く` —
  上の設計 brief、ADR-0133 の 2026-12-22 付記（M1〜M4）、ADR 2026-10-11-llm-source-harness-selection の 2026-12-22 付記（置き場所）、
  ADR 2026-10-06-opencode-go-and-model-catalog の 2026-12-22 付記。実装より先の commit。
- `phase 2: model_catalog_changed をアプリ内通知 model_catalog にし、発見の 24 時間以上の失敗を bad_news で知らせ、LLM source 画面に catalog を読む節を戻す` —
  - `crates/task-core/src/feed.rs`: `NoticeKind::ModelCatalog`（`model_catalog`、11 種目）。
  - `crates/task-ops/src/notify_feed.rs`: `sync_events` が `Event::ModelCatalogChanged` を読み、1 行 = 1 件の通知
    （source_key `event:<id>`、group_key `model_catalog:<source>`、本文に追加・消失・復活の model ID、種類ごとに最大 20 件）。
    記録済みの確かめは `task_done` と同じ 1 回の読み取り。`sync_discovery_failures` が発見の記録と catalog から
    24 時間以上の連続失敗を `bad_news`（source_key `model_discovery_failing:<source>:<最後の成功>`）にする。失敗している
    source が無ければ catalog を読まない。
  - 試験 3 件（`crates/task-ops/src/notify_feed/tests.rs`）: `notify_feed_model_catalog_change_one_notice_per_source_with_names`、
    `notify_feed_model_catalog_names_are_capped_per_kind`、`notify_feed_discovery_failing_for_a_day_is_bad_news_once_per_streak`。
  - 生成物: `docs/api/v1/api-v1.schema.json`（`UPDATE_SCHEMA=1 cargo test -p task-api schema --lib`）、`web/api/generated/`（`node scripts/gen-types.mjs`）。
  - web: `web/features/ops/model-catalog-section.tsx`（`/sources` の節「モデル catalog」。source ごとに最後の発見の結果と
    モデル・available・first_seen・last_seen の表。`GET /api/llm/models` を `modelKeys.list()` で読み、realtime の
    `model_catalog_changed → llmModels` で取り直す。ボタン・入力は無い）、`sources-screen.tsx` から置く、
    `notice-view.ts` に `model_catalog`（「モデル一覧」）。component test `model-catalog-section.test.tsx`（9 件）。
  - e2e（release gate で走る）: fake daemon の `/llm/models` の fixture から API に無い `routing` 欄を消し、qwen の発見を
    失敗にした。`e2e/parity/sources-harnesses.spec.ts` に catalog の節の確認（消失・失敗の理由・ボタン 0）を足した。
- `phase 4: 運用手順の配送後の確認から消えた /models 画面の手順を消し、/sources の節「モデル catalog」と通知の確かめ方に書き換える` —
  attempt 1 の最終 review の指摘（criterion 5）。`docs/ops/opencode-go-and-model-catalog.md` §3 の手順 4 は、消えた `/models`
  画面（表・発見のボタン・上書きの編集）を確かめる手順のままだった。手順 4 を `/accounts` だけにし、手順 5（`/sources` の
  読むだけの節。発見は `celerisctl models discover`、上書きは API）と手順 6（`model_catalog` と `bad_news` の通知）を足した。
  同じ文書の §3a（旧 `/models` 画面の割り当て手順は廃止と書いた節）と、`override:disabled`・`catalog:unavailable` の説明は
  code（`crates/celeris/src/config/model_catalog.rs`）に今もあるので変えていない。docs/・agent-docs/guides の他の file に
  `/models` 画面を指す記述は無い（`grep -rn '`/models`\|発見ボタン\|上書き編集' docs agent-docs/guides` で確認）。
- 新しいモデルを routing の候補に入れる変更はしていない（`celeris::config::apply_model_catalog` は不変）。既にある events は読むだけ。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）
- `cargo nextest run -p task-ops -E 'test(/notify_feed/)'` → exit 0（9 passed。新しい 3 件と、書き込み接続の回数を固定する既存の
  `notify_feed_sync_reads_only_new_sources_and_writes_nothing_when_idle` を含む）
- `npx vitest run features/ops/model-catalog-section.test.tsx features/ops/sources-screen.test.tsx features/notifications`（web/）→ 3 files / 13 passed
- `tsc -b`（web/）→ exit 0、`node scripts/gen-types.mjs --check && node scripts/check-boundaries.mjs` → exit 0
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `bash scripts/dev/test-affected.sh` → exit 0（cargo nextest 9676 passed・37 skipped、web の check:static・tsc -b・vitest 111 files / 801 tests passed・
  server の node --test pass、test-ts-verify 20 passed、repo_health_gate all checks passed）

## 本番への移行
- migration: なし（`feed_notices.kind` は文字列で、表の形は変わらない）。config: なし（閾値 24 時間は固定）。
- 昇格の直後: 通知の走査位置（`feed_cursor` の `events`、2026-12-22 の読み取りで 1170276）は最後の `model_catalog_changed`
  （1169998）より後なので、12-16〜12-21 の変化からは通知を作らない。発見の最後の記録が 24 時間以上の失敗の source には、
  最初の tick で `bad_news` が 1 件できる（2026-12-22 16:14Z の読み取りでは `openai-compatible:qwen`。最後の成功は
  12-21 00:18Z。`claude-oauth` は 12-22 11:14Z からの失敗で、その時点では 24 時間未満）。
- 運用者が確かめる方法（どれも読み取り）:
  1. web の `/sources` を開き、「モデル catalog」の節に source ごとの表と「最後の発見」（qwen は `失敗: request failed: connection failed`）が出る。
  2. `sqlite3 'file:/local/celeris/data/db/celeris.sqlite3?mode=ro' "select kind, group_key, count, title from feed_notices where group_key like 'model_%' order by last_at desc limit 5"`
     で `bad_news|model_discovery_failing:openai-compatible:qwen|1|…` が 1 行（qwen の失敗が続いている場合）。
  3. 次に発見がモデルの変化を見つけた後（既定で 1 時間ごと）、同じ問い合わせで `model_catalog|model_catalog:<source>|…` の行ができ、
     web の `/notifications` に種類「モデル一覧」で出る。CoS の受信箱（`cos_inbox_items` の `source_kind = 'notice'`）にも入る。
- 戻すとき（この変更を含まない release へ rollback）: 旧い binary は `kind = 'model_catalog'` の行を読めず（`invalid notice kind`）、
  通知の一覧と CoS の通知の取り込みが失敗する。rollback の前に、人が
  `sqlite3 /local/celeris/data/db/celeris.sqlite3 "update feed_notices set kind = 'bad_news' where kind = 'model_catalog'"`
  を実行する（行・`feed_sources` は消さない。`bad_news` の行は旧い binary も読める）。

## 未解決事項
- routing で使われているモデルの消失は、通知でも画面でも区別していない（ADR-0133 の 2026-12-22 付記 M3 の判断）。
- 一度も発見に成功していない source の失敗は通知しない（画面の「最後の発見」にだけ出る。M2）。
- 本番での表示と通知は未確認（昇格は人が行う。上の「確かめる方法」）。
- 「なくなった仕組み」が 2026-10-13 に消えた `/models` 画面のことかは未確認（以前に通知していた記録は見つかっていない）。

## 提案
- （受け入れ条件 3・4）catalog の API（`GET /api/v1/llm/models`）が、`celeris::config::apply_model_catalog` と同じ関数で
  「routing の候補か」を各モデルに返し、画面と M1 の通知の本文で「消えたモデルが routing の候補」を区別する。
  規則を task-ops・web に写さず、config を持つ celeris 側で 1 回だけ判定する形にする。
- （受け入れ条件 4）発見の周期の tick（`tick_loop.rs` の `model_discovery_ticker.tick(.., |_| {})`）は、反映の後に routing の候補を
  catalog で絞り直さない（`apply_model_catalog` の呼び手は起動の `bootstrap.rs` と reload の `admin.rs` だけ。コードの読み取りで確認、本番の挙動は未確認）。消えたモデルは次の reload まで候補に残るので、反映の後に
  `apply_model_catalog` を掛け直すかを決める。
