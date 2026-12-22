---
title: モデル一覧の変化（追加・消失・復活）を人に知らせ、web で catalog を読めるようにする
tasks: [01MAFBM9QQHH0FG7F9JSXBBTXC]
status: running
updated: 2026-12-22
---
# モデル一覧の変化を人に知らせ、web で catalog を読めるようにする

完了日: （未完了）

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
（実装の後に書く）

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）
（実装の後に書く）

## 本番への移行
（実装の後に書く）

## 未解決事項
（実装の後に書く）

## 提案
（実装の後に書く）
