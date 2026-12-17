---
title: objective-decision-loop question-digest packet — to = human の escalation packet の必須欄・immediate の条件・決着した目的への質問の拒否
tasks: [01MA25NM00C177S2SR8VG1MKR4]
status: done
updated: 2026-12-17
---
# question-digest / packet: EscalationPacket の必須欄と urgency の検査、決着した目的への質問を API で断る

完了日: 2026-12-17。基準は `$CELERIS_WU_BASE`（段 design の統合後）。ADR `2026-12-16-objective-decision-loop` 付記 A12-4 を実装した。

## 結論

- `task_api::cos::inbox::EscalationPacket` に `objective_key`・`decide_now_reason`・`deadline_at`・`on_no_answer`（`hold`|`recommended`|`close`）・
  `urgency`（`daily`|`immediate`）を、`EscalationOption` に `consequence` を足した。別の packet の型は作っていない。
- `to = human` のとき、既存の `background`・`on_answer` と足した欄・各 `options[].consequence` が欠け・空白なら 422 `cos_escalation_invalid`
  （detail に `escalation.<欄>`）。`objective_key` の形・`deadline_at`（RFC 3339、今より後）・`on_no_answer = recommended` の推奨なしも同じ code。
  `on_no_answer`・`urgency` は enum なので未知の値・空白は body の読み込みで 422 `validation`。
- `urgency = immediate` は A12-3 の条件（`deadline_at` が 24 時間以内、または件の種類が重大障害の一覧）の外なら 422 `cos_escalation_urgency_not_allowed`。
- 件の案件の objective-ledger で `objective_key` の今の判断が `close`・`reject`、または再評価の来ていない `hold` なら 422 `cos_escalation_objective_settled`。
  判定は `task_ops::objective_ledger::settled_objective`（純関数）と `question_settled`（store を読む）に置いた。
- `to = operator` は今までどおり経路の行だけで、新しい欄を求めない（`human_packet::check` は `to == Human` のときだけ呼ぶ）。
- outbox の本文 JSON（`outbox_body`）に足した欄を全部写す（`options` は `consequence` ごと）。
- API の schema（`docs/api/v1/api-v1.schema.json`、`UPDATE_SCHEMA=1`）と `docs/api/v1/api.md` の resolve の節を更新した。

## 実装前 brief

1. 根本原因: escalation packet は `background`・`on_answer` が任意で、目的・今決める理由・選択の結果・期限と無回答時を持たず、急ぎかどうかも
   決定的に決まっていなかった。決着した目的への質問も API が通していた。
2. 責務 owner: packet の形と検査は `task_api::cos::inbox`（`validate_packet`）。目的の判断の読みは `task_ops::objective_ledger`。
3. 既存の再利用先: `validate_packet` の順と code（`cos_escalation_invalid`）、`objective_ledger::latest_by_key`・`due_reevaluations`・
   `item_fingerprints`、`task_core::objective_decisions::list_for_project`。
4. 選択肢: (a) 別の必須欄の型を作る → D5 が禁じる。(b) `EscalationPacket` を延ばし、`to = human` の検査を子 module に置く → 採用。
5. 新しい状態・分岐・fallback・port: 状態は無し。分岐は `to == Human` のときだけ新しい検査を当てる 1 つ（D5 の operator の規則）。
6. 撤去対象: 無し（欄を足して必須にしただけ。旧い経路は無い）。
7. 不変条件: `to = human` の質問は必須欄を持つ・immediate は A12-3 の条件の内だけ・決着した目的に質問しない・operator は影響なし。
   試験は下の `decision_loop_question_` の 7 件。

## 一時の写し（未解決事項にも書く）

`crates/task-core/` はこの WU の範囲の外（範囲の check の正規表現）なので、A12 が `task_core` に置くと決めた次の 3 つを
`crates/task-api/src/cos/inbox/human_packet.rs` に一時の写しとして置いた。撤去の条件と責任者: inbox-route の WU（packet と digest-core に
依存し、`crates/task-api` を範囲に持つ）が `task_core` の物に置き換えて、この写しを消す。

- `Urgency`（A12-1: `task_core::notify::Urgency`。digest-core の WU が作る）
- `immediate_allowed`・`IMMEDIATE_SOURCE_KINDS`（A12-3: `task_core::notify`。digest-core の WU が作る）
- `is_objective_key`（A12-4: `task_core::objective_decisions::is_objective_key` を `pub` にして使う予定だった。今は private）

`immediate_allowed` に渡す件の種類は、受信箱の件なら導出した `InboxItem.kind.as_str()`（`cos_inbox_items.source_kind` は `inbox` なので）、
notice なら `source_kind` にした。

## 試験（repro → fix）

新しい試験: `crates/task-api/tests/cos_delivery_suite_b/decision_loop_question.rs`（API の結合試験 5 件）と
`crates/task-api/src/cos/inbox/human_packet.rs` の unit 試験 2 件。

| 試験 | 守る不変条件 | 既存の試験で検出できない理由 |
| --- | --- | --- |
| `decision_loop_question_packet_requires_every_human_field` | 7 欄と `options[].consequence` の欠け・空白が 422、揃えば outbox の本文に全部入る | 既存の packet に欄が無かった |
| `decision_loop_question_packet_rejects_malformed_fields` | `objective_key` の形、`deadline_at` の形と過去、`on_no_answer` の値、推奨なしの `recommended` が 422 | 同上 |
| `decision_loop_question_urgency_not_allowed` | 期限 3 日の決定の件の immediate は 422 `cos_escalation_urgency_not_allowed`、期限 2 時間なら 200 で本文に `urgency = immediate` | urgency が無かった |
| `decision_loop_question_objective_settled` | `close`・`reject`・再評価前の `hold` の鍵は 422 `cos_escalation_objective_settled`、期限の来た `hold`・`adopt`・判断の無い鍵は 200 | 台帳を API が見ていなかった |
| `decision_loop_question_operator_skips_fields` | operator 宛ては新しい欄なしで 200、outbox の行 0、route = `operator` | 退行の見張り（直す前も通る） |
| `decision_loop_question_immediate_allowed_by_kind_or_deadline`（unit） | 一覧の種類は期限なしで真、他の種類は 24 時間以内だけ真 | 関数が無かった |
| `decision_loop_question_objective_key_shape`（unit） | D2 の鍵の形 | 同上 |

repro の commit（件名「question-digest packet repro: decision_loop_question_ の試験（…）を足す（直す前の code で落ちる）」）の上で実行:

- `cargo nextest run -p task-api --test cos_delivery_suite_b --no-fail-fast -E 'test(/decision_loop_question_/)'` → exit 100、
  `5 tests run: 1 passed, 4 failed`。落ちた 4 件は欄が無いので 400 `unknown field deadline_at` などになった。通った 1 件は operator の見張り。

fix の commit（件名「question-digest packet fix: to = human の escalation packet に …を 422 にする（…）」）の上で実行:

- `cargo nextest run -p task-api --no-fail-fast -E 'test(/decision_loop_question_/)'` → exit 0、`7 tests run: 7 passed`。

fix の commit で repro の試験を 2 か所直した（理由: 実装で `on_no_answer`・`urgency` を enum にしたので、空白と未知の値は `validate_packet` の前の
body の読み込みで 422 `validation` になる。また outbox の比較が `human_packet()` を 2 回呼び `deadline_at` がずれていたのを 1 回にした）。
どちらも 422 であることは変えていない。

## 既存の試験と fixture

- task-api の `to = human` の escalate を組む試験 12 件（`cos_triage.rs`・`cos_delivery_suite_a/{cos_chat_triage_scenarios,cos_answer_first_defer}.rs`・
  `cos_delivery_suite_b/{cos_routine_answers,cos_review_rework}.rs`・`cos_delivery_suite_c/single_human_window.rs`・`cos_integrate_task.rs`・
  `routing_budget_suite/project_wake_human_chat.rs`）と schema の試験が落ちた。`tests/common/cos_ops.rs` に `for_human`（欠けた A12-4 の欄と
  `consequence` を埋める。operator はそのまま）を足し、各試験の packet をそれで包んだ。outbox の `options` を比べる 1 か所は埋めた後の値と比べる。
- celeris・celeris-mcp・celerisctl・celeris-script（`crates/script-runtime`）の試験、task-dispatch の記録済みの packet、control-ts の fixture は
  resolve の API を通らない（保存済みの本文を読むだけ）ので変更していない。celeris（`actor_trace|cos_`）・celeris-mcp・celerisctl・
  celeris-script は下の実行で通った。task-dispatch の試験と control-ts の試験はこの WU では流していない。
- `web/api/generated` は作り直していない: この WU の範囲の check は `web/src/`（存在しない）を許し、`web/api/generated/` を許さない。
  `node web/scripts/gen-types.mjs` を流すと `EscalationOption.consequence`・`EscalationPacket` の 5 欄・`OnNoAnswer`・`Urgency` が増える差分が出たが戻した。
  inbox-route の WU が同じ schema から作り直す（その WU の目的に「web の生成される型を直す」がある）。

## 検査の結果（提出時の HEAD で実行）

| command | 結果 |
| --- | --- |
| `cargo nextest run -p task-api --no-fail-fast -E 'test(/decision_loop_question_/)'` | exit 0、`7 tests run: 7 passed` |
| `cargo nextest run -p task-api -p celeris-script -p celeris-mcp --no-fail-fast`（WU の check 2 の前半の package 名を直した形） | exit 0、`1265 tests run: 1265 passed, 6 skipped` |
| `cargo nextest run -p celeris --no-fail-fast -E 'test(/actor_trace\|cos_/)'` | exit 0、`50 tests run: 50 passed` |
| `python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base $CELERIS_WU_BASE --head HEAD --policy-version 1 --out <file>` | exit 0、`verdict=pass`、fail_grade 0、worsened 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| 範囲の check（`sh "$CELERIS_WU_SCOPE_PATHS"` と WU の正規表現） | 変更 17 path（この記録を含む）、範囲外 0 |
| `sh scripts/dev/progress-index.sh --check`・`sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv`・`python3 -I scripts/dev/check-architecture-map.py` | すべて exit 0 |

WU の check 2 の `cargo nextest run -p task-api -p script-runtime -p celeris-mcp …` は package 名の誤りで、code によらず exit 101
（`package ID specification script-runtime did not match any packages`）になる。crate `crates/script-runtime` の package 名は `celeris-script`。
成果では直せないので、計画の問題として申告した（直し方: `-p script-runtime` を `-p celeris-script` にする）。上の表は正しい名前で流した結果。
提出前の最後の変更より前に流して通り、その後は流していないもの: `cargo nextest run -p celerisctl`、
`cargo nextest run -p task-ops --no-fail-fast -E 'test(/objective_ledger|decision_loop/)'`（`40 tests run: 40 passed`）。最後の変更はこの 2 つの crate に触れていない。
`bash scripts/dev/test-affected.sh` はこの WU では流していない（段の統合と record の WU が流す）。

## 前回の run の check の不合格と直し

- `celeris:repo-health/1` の `size.responsibility-growth`（`crates/task-api/src/cos/inbox.rs` の `fn resolve`）: `validate_packet` に今の時刻の引数を
  足したので呼び出しが 2 行に折り返し、`resolve` が base の 242 行から 243 行になっていた（閾値 200 を超えた関数は 1 行増えても落ちる）。
  時刻を使うのは `to = human` の検査だけなので、`validate_packet` の中で `human_packet::check` に渡し、`resolve` を base と同じ行に戻した。挙動は同じ。
- check 2（`-p script-runtime`）: package 名の誤り。上の「検査の結果」のとおり計画の側の直しが要る。

## 未解決事項

- 一時の写し（`Urgency`・`immediate_allowed`・`IMMEDIATE_SOURCE_KINDS`・`is_objective_key`）が `crates/task-api/src/cos/inbox/human_packet.rs` にある。
  inbox-route の WU が `task_core::notify` と `task_core::objective_decisions` の物に置き換えて消す（統合後に同じ型が 2 つある間は、
  outbox の本文の `urgency` の文字列 `daily`|`immediate` が両者で同じなので、送信側の読み `urgency_of` は影響を受けない）。
- `web/api/generated` は未更新（上の理由）。`node web/scripts/gen-types.mjs --check` は今 exit 1（`types.ts`・`schema.json` が古い。base では一致していた）。
  inbox-route の WU が作り直す予定だが、その範囲の check も `web/src/`（存在しない）だけを許し `web/api/generated/` を許さない。計画の直しが要る。
- 一時の写しのうち `is_objective_key` を消すには `crates/task-core/src/objective_decisions.rs` の同名の関数を `pub` にする必要があるが、
  inbox-route の範囲の check は `crates/task-core/src/notify` だけを許す。範囲に `crates/task-core/src/objective_decisions` を足す計画の直しが要る。
- WU の check 2 の package 名 `script-runtime` は誤り（正しくは `celeris-script`）。

## 本番への移行

この WU は config の欄を足していない。昇格の後、CoS の skill（cos-inbox-triage）の escalate の説明に必須欄が無い間は、CoS の `to = human` の
escalate が 422 になる。skill の更新は unit skills-v15 が持つ（A12-4 の末尾、D6 の規則）。昇格の順は record の WU がまとめる。

## 提案

なし
