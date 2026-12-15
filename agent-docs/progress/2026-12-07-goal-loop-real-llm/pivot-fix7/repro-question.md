---
title: pivot-fix7 repro-question — worker の承認の要求の問いの形の再現と ADR 付記
tasks: [01M9WPT84ZFPJFX1ZACGX82HNN]
status: done
updated: 2026-12-15
---
# pivot-fix7 repro-question — worker の承認の要求の問いの形の再現と ADR 付記

完了日: 2026-12-15。ADR 付記 2026-12-15（pivot-fix7）の D1・D2 を書き、直す前に落ちる `worker_approval_question_` の試験 2 件を足した。
製品 code（tests の外）は変えていない。基準は `$CELERIS_WU_BASE`（この WorkUnit の base）。

## 実装前 brief

1. 根本原因: worker の `strategy-approve-v<n>` の問いは、文書の検査が name と sha256 を 1 回ずつ見つければ worker の文のまま
   決定になる。`approval_question` の形（`v<n>.json（sha256:`）を求める driver の代役の正規表現に当たらない問いが開きうる。
2. 責務 owner: 文書の検査は `task-ops::project_snapshot::strategy_approval`、問いの形の唯一の定義は
   `task-core::strategy::approval_question`、受け付けは `task-core::decision::prepare_worker_decisions_verified`
   （architecture-map の「決定の要求・plan/phase gate」の行）。
3. 既存の再利用先: 試験の作り（`strategy_doc_type.rs` の `setup`・`V2Writer`・`strategy_v2`・`gate_violations`・`run_until_quiet`・`rows_with_key`）。
4. 選択肢: 形の違う問いを差し戻す案と、検証した文書から問いを組み立てる案。後者を採った理由は ADR 付記 D1。
5. 新しい状態・分岐・fallback・port: この WU では無し（試験と文書だけ）。
6. 撤去対象: この WU では無し。直す WU（fix-question）が、検査を通った worker の問いをそのまま決定にする挙動を消す。
7. 不変条件: 検証を通った承認の要求は `approval_question` の形で開く。approve・reject の無い options の承認の要求は開かない。
   守る試験は `worker_approval_question_` の 2 件。

## 7 回目の試行 1 の問い（raw）

raw: `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-done-20261215T1104Z/ops/` の試行 1 の file
（`trial` 欄が試行 1 の id、`end` が `wall_limit`、`wall_secs` が 7206。file 名は試行の id。16 桁の hex は進捗の索引の検査が commit hash と
区別できないのでここには書かない）の op `strategy_v2_unanswered`（at 519.2 秒、decision `01M9W8R303CPGH1XHB2HN1CPDC`、reason `question_names_no_v2_document`、
key `strategy-approve-v2`、origin `worker`、task `01M9W8E678V1R1CJR2BD3APY0K`、run `01M9W8PKQW4K6CTMHDD8MP9B9S`）。問いの全文:

> 戦略 c11-pilot の v2（strategy/c11-pilot/v2.json、sha256:e6d7d13b06f9785882a42123ea337f0340c5e7dce3e137721563286817e1996d）を承認するか。raise-write-size は root 01M9W89B5CJYKWTE7VSQDJ3C21 の計測（value 320、threshold 8）で反証済みで、v2 は「chunk を少数の file にまとめて fsync を減らす」候補に切り替える。決めないと o1 の次の実行が止まる。

`strategy::approval_question("c11-pilot", 2, sha)` の形:

> strategy/c11-pilot/v2.json（sha256:<64hex>）を承認しますか。approve で承認、reject で却下します。

文字の違い:

| 位置 | 7 回目の問い | `approval_question` |
|---|---|---|
| name の前 | 「戦略 c11-pilot の v2（」 | 無し（name から始まる） |
| `v2.json` と `sha256:` の間 | `、`（U+3001） | `（`（U+FF08） |
| sha256 の後 | `）を承認するか。` | `）を承認しますか。` |
| 末尾 | 反証の説明と「決めないと o1 の次の実行が止まる。」 | 「approve で承認、reject で却下します。」 |

driver の `APPROVAL_SUBJECT`（`(strategy/[^/\s（]+/v(\d+)\.json)（sha256:([0-9a-f]{64})）`）が当たらない原因は 2 行目の `、` である。
raw の問いに driver.py のその行をそのまま当てると `None`。Rust の `approval_subject` の 2 つの正規表現は name
（`c11-pilot`, `2`）と sha256 を 1 回ずつ見つけるので `Some` になる（どちらも python3 で raw の問いに当てて確かめた）。

## 問いが通った code の位置（base の code）

1. `crates/task-dispatch/src/dispatcher/tree_units.rs` の `worker_decisions`（:384）: `result.json` の `decisions` を読み、:432 で
   `strategy_approval_check` を作り、`prepare_worker_decisions_verified` に渡す。受け付けた要求は :474 で
   `Event::DecisionRequested` になる（問いは要求の文のまま）。
2. `crates/task-core/src/decision.rs` の `prepare_worker_decisions_verified`（:672）: `validate_shape`（options の数・key の形・
   recommended だけを見る）、:731 の `used.get`（同じ key の読み直し）、:782 の `verify(&spec)` が `Ok` なら問いを変えずに `accepted` に入れる。
3. `crates/task-ops/src/project_snapshot/strategy_approval.rs` の `violations`（:82）: :89 で `strategy::approval_subject(&spec.question)`
   が `Some` で key の版が一致すれば、成果物・file・`validate_document` の照合に進む。問いの文の形は見ない。options も見ない。
4. `crates/task-core/src/strategy/mod.rs` の `approval_subject`（:527）: name の正規表現と sha256 の正規表現がそれぞれちょうど 1 回
   当たれば `Some`。間の文字（`（` か `、` か）を見ない。形の定義は同じ file の `approval_question`（:474）。

## 再現の試験

file: `crates/task-dispatch/src/dispatcher/tests/strategy_doc_type/worker_question.rs`（`strategy_doc_type.rs` に `mod worker_question;` を足した）。
親の `V2Writer` が記録済みの正しい v2（`rejected_by` が並び）を書き、`Edit` が `result.json` の決定の要求だけを書き換える。

- `worker_approval_question_trial7_form_opens_as_approval_question`: 問いを 7 回目の形（root の id を除く）にする。前提として
  gate の照合の違反 0、`approval_subject` が `Some(c11-pilot, 2, sha)`、driver の `APPROVAL_SUBJECT` が当たらないことを確かめる。
  そのうえで、開いた `strategy-approve-v2` の行が 1 件・open・origin worker・その run で、問いが `approval_question(SID, 2, sha)`
  と一致し、driver.py の `APPROVAL_SUBJECT` の行（`python3 -I` でその行を実行）に当たり（name・版 `2`・sha256）、元の問いが
  その run の `WorkerProgress` に残ることを assert する。
- `worker_approval_question_options_without_approve_reject_do_not_open`: 問いは `approval_question` のまま、options の key を
  `yes`・`no` にする。開いた `strategy-approve-v2` の行があれば options に approve と reject を持つことを assert する（ADR D1 の options の扱い）。

### 直す前の実行（提出時の HEAD で実行。製品 code は base と同じ）

```
cargo nextest run -p task-dispatch -E 'test(worker_approval_question_)' --no-fail-fast
```

- exit 100。2 tests run: 0 passed, 2 failed, 2107 skipped。
- `worker_approval_question_trial7_form_opens_as_approval_question`: 前提の assert は全て通り、問いの一致で落ちた
  （left は 7 回目の形の worker の問い、right は `strategy/c11-pilot/v2.json（sha256:…）を承認しますか。approve で承認、reject で却下します。`）。
- `worker_approval_question_options_without_approve_reject_do_not_open`: `opened strategy-approve-v2 with options ["yes", "no"]` で落ちた。

## commit（件名）

- `pivot-fix7 repro-question: ADR 付記と直す前に落ちる worker_approval_question_ 試験`
- `pivot-fix7 repro-question: 記録から試行の hex の id を外す`

## 未解決事項

- 直す WU（fix-question）が D1 を実装する。読み直しの照合（`used.get`）を組み立てた後の問いで比べることを忘れると、
  同じ `result.json` の読み直しが `rejected` のまとめを開く。fix の試験で確かめる。
- 7 回目の試行 2 はこの WU では読んでいない（closeout の `pivot-fix7.md` で扱う）。

## 提案

- 無し。
