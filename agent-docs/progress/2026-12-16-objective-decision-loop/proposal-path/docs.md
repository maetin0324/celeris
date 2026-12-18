---
title: objective-decision-loop proposal-path docs — CLAUDE.md と書式 guide の提案欄を新しい文にし、見出しを揃える
tasks: [01M9ZQHKGB3RZC2ZCRK17XGM0V]
status: done
updated: 2026-12-16
---
# proposal-path / docs: 提案欄の文の置き換えと見出しの統一

完了日: 2026-12-16。[ADR 2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) D1 の文書の部分。
変えたのは `CLAUDE.md`・`agent-docs/guides/progress-files.md`・ADR-0128・ADR-0009 とこの文書だけで、`crates/`・`config/` は変えていない。
Rust の試験は無い（文書だけの変更なので `decision_loop_root_done_` の試験はこの unit に置かない。facts・followups・milestone-remnant の
unit が置く）。

## 変更
- `proposal-path docs: CLAUDE.md と書式 guide の提案欄を「提案は無くてよい・人の TODO ではない」に置き換え、見出しを ## 未解決事項 に揃え、ADR-0128 D3 と ADR-0009 に付記する`
  — 下の 4 file を 1 commit で変えた（ADR の付記は規則の文と同じ commit。ADR D1 と advisory 5）。

### 置き換え前と後の文

| 場所 | 前 | 後 |
|---|---|---|
| `CLAUDE.md`「各Phase完了時」の進捗の項目 | 「（front matter と完了日、証拠コマンドと結果、未解決事項、提案。並列 WorkUnit は …）」 | 「（front matter と完了日、証拠コマンドと結果、`## 未解決事項`、`## 提案`。提案は無くてよい（無ければ `なし`）。CoS が目的ごとに判断する材料で人の TODO ではない。並列 WorkUnit は …）」 |
| `CLAUDE.md`「作業の進め方」の提案の行 | 「仕様・設計の変更の提案は task の進捗ファイルの「提案」節に書く（ADR-0128 D3）」 | 「進捗ファイルの `## 提案`（仕様・設計の変更の提案を含む）は、CoS が目的ごとに採否・継続・終了を判断する材料で、人の TODO ではない（後続 root・人への「起票するか」の問いにしない）。提案は無くてよい（無ければ `なし` と書く）。書くときは 1 件ごとに 1 行目に対象の目的（`objective_key`。無ければ元の障害か受け入れ条件の番号）を書く（ADR-0128 D3 の付記、ADR 2026-12-16-objective-decision-loop D1）」 |
| `agent-docs/guides/progress-files.md`「規則」 | 提案と未解決事項の規則は無し | 2 項目を足した: 見出しは `## 未解決事項` と `## 提案`（`task_ops::root_done` が探す見出し）。「提案は無くてよい（無ければ `なし`）。CoS が目的ごとに採否・継続・終了を判断する材料で、人の TODO ではない（後続 root にも『起票するか』の問いにもならない）。書くときは 1 行目に対象の目的」 |
| `agent-docs/guides/progress-files.md`「テンプレート」 | `## 未解決`（空）・`## 提案`（空） | `## 未解決事項` に `なし`、`## 提案` に `なし` |
| `agent-docs/adr/0128-docs-layout.md` D3 | 付記は 2026-10-23 の 1 件 | 付記（2026-12-16）: 見出し・提案ゼロ・人の TODO ではない・1 行目に目的。本文の「未解決」は `## 未解決事項` と読む |
| `agent-docs/adr/0009-proposal-adoption-and-phase-closure.md` | 付記なし | 末尾に付記（2026-12-16）: 提案を人の採否待ちに積む形を続けない。採否は案件 CoS が目的ごとに記録（D2）。人が決めるのは人限定の操作・拡張・本番・外部公開・重要な方針変更だけ（D5）。P-34 は変えない |

旧い文の残り: `grep -c '提案」節に書く' CLAUDE.md agent-docs/guides/progress-files.md` は両方 0。`grep -n '^## 未解決$' agent-docs/guides/progress-files.md`
は出力なし。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `grep -c '提案は無くてよい' CLAUDE.md agent-docs/guides/progress-files.md` → CLAUDE.md:2、guide:1
- `grep -c '人の TODO ではない' CLAUDE.md agent-docs/guides/progress-files.md` → CLAUDE.md:2、guide:1
- `grep -c '提案」節に書く' CLAUDE.md agent-docs/guides/progress-files.md` → 両方 0
- `grep -n '^## 未解決' agent-docs/guides/progress-files.md` → `## 未解決事項` の 1 行だけ
- `grep -n '付記（2026-12-16' agent-docs/adr/0128-docs-layout.md agent-docs/adr/0009-proposal-adoption-and-phase-closure.md` → 各 1 件
- `sh scripts/dev/check-doc-links.sh` → exit 0
- `sh scripts/dev/check-adr-numbers.sh` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 上の 4 file とこの文書だけ
- test-affected・clippy・fmt はこの unit では走らせていない（`crates/` を変えていない。unit close が task の HEAD で走らせる）

## 未解決事項
- `agent-docs/GOAL_TEMPLATE.md:15` に「変更提案は PROGRESS.md の「提案」節に書く」が残る（凍結した旧 `docs/PROGRESS.md` を前提にした
  goal の雛形。code からは読まれない）。この unit の対象 file（`CLAUDE.md`・書式 guide・ADR 2 本）の外なので変えていない。
  close の unit か統合で同じ文に直すかを決める。
- ADR 2026-10-15-root-done-cos-summary と ADR-0038 への付記は、ADR D1 の owner の分け方どおり facts・milestone-remnant の unit が書く
  （この unit は ADR-0128 D3 と ADR-0009 だけ）。

## 提案
なし
