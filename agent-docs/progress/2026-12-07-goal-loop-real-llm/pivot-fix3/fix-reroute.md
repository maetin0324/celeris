---
title: fix-reroute — unroutable の blocked を編集の後に matching で引き直して振り分け直す
tasks: [01M9GYPX19NPZQDVTP1KNT8RF6]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-reroute（WU、pivot-fix3）

結論: ADR [2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 pivot-fix3 D3 を実装した。
`task_ops::edit::finish_edit` は、元が `blocked` で最後の block が unroutable の task なら、編集した欄によらず編集後の task で
`task_ops::matching::assign` を引き直し、`Unroutable` でなければ既存の `Trigger::Answer` + `Event::Answered` + `gate::settle_pending_approvals`
の経路で `ready` に戻す。まだ `Unroutable` なら `blocked` のままで何も答えない。欄の条件（`workspace`・`assignee`）は消した。
repro-api の `strategy_next_reroute_` 3 件と task-ops の新しい試験 3 件が通る。新しい状態・event・config 欄は無い。LLM 0、本番に触れていない。

## 実装前 brief

1. 根本原因: `finish_edit` は「経路が通ったか」を matching に聞かず、編集した欄の一覧（`workspace`・`assignee`）で決めていた。このため
   (a) 振り分け先が無いままの `workspace` の編集でも `ready` に戻し、dispatcher が同じ質問でまた止める。(b) 組織に受け手ができた後の
   `project_id`・`repos`・`labels` などの編集では振り分け直さない（試行 2 の CoS の編集が task を動かさなかった）。
2. 責務 owner: `crates/task-ops/src/edit.rs` の `finish_edit`（編集の後始末）。振り分けの判断の正本は `crates/task-ops/src/matching.rs` の
   `assign`／`decide`（dispatcher の `assign_if_needed` も同じ `decide` を使う）。
3. 既存の再利用先: `matching::assign`、`derive::latest_block_is_unroutable`・`derive::latest_question`、`Trigger::Answer` と
   `gate::settle_pending_approvals`（`gate::answer` と同じ答えの経路）。試験は既存の `edit/tests.rs` の `task_with` と、repro-api の
   `crates/task-api/tests/strategy_next.rs`。
4. 選択肢: (A) 欄の一覧に `project_id`・`repos`・`harness` を足す — 一覧が matching の条件の写しになり、matching が読まない欄でも
   `ready` に戻す（D3 の「振り分け先が無いまま ready」が直らない）。(B) 編集の後に matching を引き直す — 判断の正本が 1 つになる。
   ADR の決定どおり (B) を採った。
5. 新しい状態・分岐・fallback・port: 無し（`if` の条件を「欄の一覧」から「matching の結果」に置き換えただけ）。
6. 撤去対象: `finish_edit` の `fields.iter().any(|f| f == "workspace" || f == "assignee")` の条件、固定の答えの文
   「解決済み（作業場所/担当の変更）」、それを書いた module の doc（`//!`）と `derive::latest_block_is_unroutable` の説明の
   「`workspace`/`assignee` の変更で」の文。
7. 不変条件: (i) 振り分け先ができた編集で `ready` に戻り、答えと approval の settle が残る。(ii) 振り分け先が無い編集では `blocked` のまま
   答えを書かない。(iii) worker の質問の `blocked` は編集で戻らない。試験は下の表。

## 変えたもの

- `crates/task-ops/src/edit.rs`: `finish_edit` の条件を `original_status == Blocked` かつ `latest_block_is_unroutable` かつ
  `matching::assign(store, &task)` が `Unroutable` でない、に変えた。答えの文は `解決済み（編集した欄: <fields を「・」で並べた文>）`。
  担当は書かない（`ready` に戻った後に dispatcher が書く）。module の doc を D3 の説明に直した。
- `crates/task-ops/src/derive.rs`: `latest_block_is_unroutable` の説明を「編集の後に matching を引き直して ready に戻してよいかの判定」に直した。
- `crates/task-ops/src/edit/tests.rs`: 試験 3 件と helper（`reroute_org_node`・`unroutable_doc_task`・`answered_count`・`edit_labels`）を足した。
  既存の `a_blocked_unroutable_task_returns_to_ready_when_the_workspace_resolves_it` は変えずに通る（担当があるので編集後の matching は
  `NotApplicable` で、`Local` なので B1 も解けている。振り分け先が無いままの `ready` を期待する試験ではない）。その doc に理由を 1 文足した。
- module の依存: `edit → matching` は base の時点で既にある（`matching::assignee_accepts`・`assignee_has_cluster_tool` を呼ぶ）。
  `matching` は `crate::error` だけを使い `edit` に依存しないので、新しい依存の組は無く、循環に入らない。

## 足した試験（task-ops、`crates/task-ops/src/edit/tests.rs`）

| 試験 | 守る不変条件 | 既存の試験で検出できない理由 | 旧い code |
|---|---|---|---|
| `an_edit_after_the_org_gains_a_receiver_reroutes_an_unroutable_block` | genre `doc` の task が matching の unroutable で blocked（dispatcher と同じ approval + `Trigger::Unroutable` + `QuestionRaised{matching-<id>}`）の後、組織に `doc` の受け手を足し、matching の読まない欄（labels）を編集すると `ready` に戻る。答えは `解決済み（編集した欄: labels）`、by は human、approval は閉じ、担当は書かず、matching は `doc-writer` を選ぶ | 既存の試験は担当のある task の workspace の編集だけを見る（欄の一覧で決める旧い code でも通る） | 落ちる（`left: Blocked`、`right: Ready`） |
| `an_edit_that_leaves_no_receiver_keeps_the_unroutable_block` | 受け手が無いままの workspace・labels の編集では `blocked` のまま、`Answered` 0 件、approval は未決のまま、最後の block は unroutable のまま | 既存の試験は振り分け先が無いままの workspace の編集を見ない | 落ちる（workspace の編集で `left: Ready`、`right: Blocked`） |
| `an_edit_never_reopens_a_worker_question_block` | worker の質問（`Trigger::WorkerQuestion`）の blocked は、受け手があり matching が通る task でも、labels・workspace の編集で戻らない（`Answered` 0 件） | 既存の task-ops の試験は worker の質問の blocked を編集しない。直した後に範囲が広がらないことを守る | 通る（守りの試験） |

## 実行した command（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

1. 旧い `edit.rs`（base の版）に戻して新しい試験を流した（直す前の失敗の確認。確認の後に直した版へ戻した）:
   `cargo nextest run -p task-ops --no-fail-fast -E 'test(/edit::tests::an_edit_/)'` → `5 tests run: 3 passed, 2 failed`。
   落ちたのは `an_edit_after_the_org_gains_a_receiver_reroutes_an_unroutable_block`（`left: Blocked`、`right: Ready`）と
   `an_edit_that_leaves_no_receiver_keeps_the_unroutable_block`（`left: Ready`、`right: Blocked`）。
2. `cargo nextest run -p task-ops`: exit 0、`690 tests run: 690 passed, 1 skipped`。
3. `cargo nextest run -p task-api -E 'not test(/strategy_next_(create|skill)_/)'`（WU の check と同じ）: exit 0、`1051 tests run: 1051 passed, 12 skipped`。
4. `cargo nextest run -p task-api --test strategy_next --no-fail-fast -E 'test(/^strategy_next_reroute_/)'`: exit 0、`3 tests run: 3 passed`
   （repro-api の記録では 2 件が落ちていた）。
5. `cargo nextest run -p task-dispatch -p celerisctl`（`task_ops::edit` を使う逆依存）: exit 0、`2287 tests run: 2287 passed`。
6. `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
7. `bash scripts/dev/test-affected.sh --list`: 対象は celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・
   task-ops・task-worker と web の typecheck+unit。全体は流していない: task-api の `strategy_next_create_`・`strategy_next_skill_` の再現の試験 4 件は
   兄弟の leaf fix-create・fix-skill が直すもので、この branch では設計どおり落ちる。全体は同じ段の統合 integrate-fix で流れる。
   TaskEdit の API の説明（schema に出る doc comment）は変えていないので、web の型の元は変わらない（3. の `committed_schema_matches_generated` も通った）。
8. 範囲の確認 `sh "$CELERIS_WU_SCOPE_PATHS"`: 変えた path は `crates/task-ops/src/edit.rs`・`crates/task-ops/src/derive.rs`・
   `crates/task-ops/src/edit/tests.rs` とこの記録だけ（WU の範囲 check の正規表現の中）。
9. `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）。`bash scripts/dev/check-doc-links.sh`: exit 0（`check-doc-links: ok`）。
   `python3 scripts/dev/check-human-text.py`: exit 0（0 findings）。

commit: 「pivot-fix3 fix-reroute: unroutable の blocked を編集の後に matching で引き直して振り分け直す（欄の条件を撤去）」。

## 未解決事項

- matching が `NotApplicable` を返す unroutable の block（担当のある task。B1〈担当が `cluster:<id>` を持たない〉、variant pin の照合の失敗、
  WU の作業場所の用意の失敗〈`prepare_failed`〉）は、D3 の規則（`Unroutable` でなければ戻す）どおり、どの欄の編集でも `ready` に戻る。
  旧い code では `workspace`・`assignee` の編集だけが戻していた。戻った後は dispatcher が B1・variant pin を次の tick で同じ質問で止め直す。
  `prepare_failed` では task は `ready` に戻るが、blocked の WU は再開しない（`finish_edit` は `gate::answer` の WU の再開を通らない。旧い code の workspace の編集と同じ）。
  担当のある task の経路の判定（dispatcher の `task_may_use_cluster` など）は matching の外にあり、この WU の範囲（matching に寄せる）を超える。
- `TaskEdit.workspace` の doc comment（API の schema に出る）は「この編集または `assignee` の変更で経路が通れば ready に戻す」のまま。
  今の挙動でも正しい（workspace の編集で経路が通れば戻る）が、他の欄の編集でも戻ることは書いていない。変えると `docs/api/v1/api-v1.schema.json` と
  `web/api/generated/` の再生成が要り、この WU の範囲 check（`crates/task-ops/src/`・`crates/task-ops/tests/`・`crates/task-api/tests/`・この記録の dir）の外になる。

## 提案

- 担当のある task の unroutable（B1・variant pin・`prepare_failed`）を編集で戻すかどうかを、dispatcher と同じ判定（task-ops に寄せた経路の判定）で決める
  後続を検討する。今は dispatcher が止め直すので task は失われないが、「解決済み」の答えと新しい質問が 1 組ずつ増える。
- closeout か後続で、`TaskEdit.workspace` の説明を D3 の規則（編集した欄によらず matching で引き直す）に合わせ、schema を再生成する。
