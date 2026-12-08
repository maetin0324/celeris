---
title: goal-loop human-ops-e2e ops-strategy（試験 2: 戦略の承認・却下が overview と実行の入口に反映される）
tasks: [01M985PAAG1T5AJKKCJXK0KR4Y]
status: done
updated: 2026-12-08
---
# goal-loop human-ops-e2e ops-strategy（WorkUnit ops-strategy）

完了日: 2026-12-08

## 結論
- WorkUnit の受け入れ条件 0・1 を満たす。`goal_loop_human_ops_e2e_strategy_approve_and_reject` は却下・承認・stale の 3 つを
  人の token（`human:web`）の HTTP から確かめ、`CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で SKIP なしで通る。試験 1 と
  `project_controller_e2e` の 13 件も通る（計 15 件 pass・0 skipped）。
- 製品の不具合で試験が止まる所は無かった。overview と実行の入口の食い違いを 1 件見つけた（未解決事項 1。範囲外の
  task-ops なので直していない。試験はその挙動を正しいとも誤りとも主張していない）。

## 使った実行の入口と、その理由
- 入口は CoS の `POST /api/v1/cos/operations` の `task.create` に欄 `strategy`（`{task_id, name, sha256, candidate}`）を付けた
  起票。`crates/task-api/src/cos/strategy_gate.rs` が文書を読み、`task_core::strategy::validate_document`（実行の意図）で
  `strategy_unapproved`・`strategy_stale` を判定し、`check_execution` で Critic と実験の段階を見る。承認は
  `decisions` の行の最後の `DecisionAnswered{option, by}`（人は `human:<名前>` だけ。`task_core::strategy::human_approval`）から
  導く。決定の回答の検査（`plan_answer` の live な節点）は `crates/task-ops/src/decision.rs` が持つ。
- 「計画の採用」は戦略の承認を読まない（strategy の参照を持つ入口は `task.create` だけ。`STRATEGY_NOT_APPLICABLE`）ので使わない。
- controller が `enabled` の案件の root の起票は `project_controller_owns_launch`（`crates/task-api/src/cos/goal_guard.rs`）で
  戦略の検査の前に止まる。試験は CoS の run の入力の人の発言を `instructed_by` に引く（人の指示を CoS が中継する本番の経路）。

## 試験の手順（`crates/celeris/tests/goal_loop_human_ops_e2e.rs`）
- 世界: `HumanOpsWorld`（新しい harness は作らない）。依頼文に Outcome の block を置かない案件、証拠の task（done）と成果物、
  案件の thread の証拠の発言。戦略の文書は task-core の fixture `strategy/fixtures/baseline-v1.json` を、この世界の案件・
  依頼の sha256・参照に差し替えて使う（strategy gate の試験の `baseline` と同じ差し替え）。
- 戦略 review の task（版ごとに 1 件）が文書を成果物に置き、決定 `strategy-approve-v<n>` を出す（worker の run が書く event と
  同じ。人の答えではない）。人は `POST /api/v1/decisions/{id}/answer` で答える。review の task は回答の後に、worker の stub の
  run と final review の通過の遷移（Dispatch → WorkerDone → ReviewPass）で done にする（`project_controller_e2e` の
  `complete` と同じ遷移。Critic を通った文書だけが実行できる規則のため）。
- 却下: 回答の前の overview は `needs_decision`・`pending_versions = [1]`。回答の前の tick は判断を記録しない。却下の後の
  tick は回答の human_epoch と wake で判断し、overview は `approved = null`・`needs_decision`、起票は `strategy_unapproved`
  で止まり、task は増えない。
- 承認（別の世界）: 回答の前の起票は `strategy_unapproved`。承認の後の overview は `confirmed`・`approved.version = 1`・
  `approved_by = human:web`・`stale = []`、同じ起票が通り、実験の task が案件の root として 1 件増える。次の tick の後、
  controller の checkpoint と同じ照会（`strategy_task_creates`）がその root を v1 の文書を参照する strategy root と読む。
- stale: 別の review の task が v2（`supersedes` が v1）を出す。回答の前の v2 の起票は `strategy_unapproved`。人が v2 を
  承認した後、overview の v2 の系列は `confirmed`・`approved.version = 2`、v1 を参照する起票は `strategy_stale` で止まり、
  v2 の起票は通る。再起動（`SqliteStore::open` と dispatcher の作り直し）の後の tick で実験の task は 2 件のまま。

## controller の tick で確かめたこと
- 回答の前の tick は判断を記録しない（人の回答の wake が無い）。回答の後の tick は判断を 1 件記録し、その判断の
  `human_epoch` は回答の後の値、記録の `input.wakes` に `decision_answered` と `human_changed` を含む（判断の rule は
  Outcome の無い案件なので `pc/no-outcomes` と `pc/no-outcomes/waiting`。一時の診断の出力で確かめた）。
- controller は戦略の承認を自分では読まない（承認を読むのは strategy gate と overview）。承認の前後で変わる controller の
  判定は、回答の wake による判断の有無と、承認の後に起票された strategy root を checkpoint の対象として読むこと。

## 守る不変条件と、既存の試験で検出できない理由
- 不変条件: 人の token の決定の回答（承認・却下）が、同じ案件の overview の承認戦略と、その戦略を参照する CoS の起票の
  判定（未承認・stale）に反映され、controller の tick がその回答で起きる。承認の前・却下の後・新しい版の承認の後の起票は
  task を作らない。
- 既存の試験で検出できない理由: `strategy_gate_*`（task-api の単体試験）は決定の回答を store の event に直接積み、
  人の token の回答の経路（`plan_answer` の live な節点の検査、回答と同じ tx の human_epoch の前進）、controller の tick、
  overview を通さない。`project_overview_*`（`crates/task-api/tests/project_overview.rs`）は人の回答の HTTP を通すが、
  実行の入口（`/cos/operations`）と controller の tick を通さない。

## 変えたもの
- `crates/celeris/tests/support/human_ops.rs`: `HumanOpsWorld::cos` は 1 つの世界で CoS の run を 1 回だけ立てて使い回す
  （同じ thread に 2 つ目の run は claim できない。`chat_run_claim_next` は active な run があると `None`）。`cos_op`
  （envelope に `strategy`・`instructed_by` などの欄を足す）と `cos_instruction`（run の入力の発言の id）を足した。
  `cos` は `cos_op` の欄なし。試験 1 と `project_controller_e2e` の振る舞いは変わらない（両方とも通る）。
- `crates/celeris/tests/goal_loop_human_ops_e2e.rs`: 試験 2 と module の doc の不変条件。

## 証拠（提出時の HEAD で実行）
- `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e --no-fail-fast`
  → exit 0、`15 tests run: 15 passed, 0 skipped`。
- `cargo clippy -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e -- -D warnings` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- 範囲の検査（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ 変更 path は上の 2 file とこの進捗 file だけ。
- `bash scripts/dev/test-affected.sh` は流していない（計画 v3 の check に無く、closeout で流す）。
- 前提: `control-ts/node_modules` が無かったので `pnpm install --offline --frozen-lockfile`（control-ts）を先に流した（exit 0）。

## 未解決事項
1. overview と実行の入口の食い違い（範囲外の `crates/task-ops/src/project_overview.rs`）: overview の承認戦略は系列
   （文書を作った task × `strategy_id`）ごとに最新の承認の版を数える（`strategy_series` の `latest_approved_version` は
   系列の中だけ）。v2 を別の review の task で出して人が承認すると、v1 の系列の entry は `confirmed`・`stale = []` のまま
   残る（一時の診断の出力で確かめた）。一方 strategy gate は同じ案件・同じ `strategy_id` の人の承認の全件
   （`Reader::human_approvals`）の最大の版を使うので、v1 の起票は `strategy_stale` で止まる。人は overview で v1 と v2 の
   両方を「承認済み」と読む。試験はこの挙動を主張していない（v2 の系列と入口だけを確かめる）。
2. 計画 v3 のとおり、`crates/celeris/src/model_discovery/tests.rs`・`tests/cap_probe_real_daemon.rs`・`tests/ops_r1_measure.rs`
   の既存の lint は範囲外で直していない。

## 提案
- 未解決事項 1: overview の `strategy_series` の stale の判定に、strategy gate と同じ「同じ案件・同じ `strategy_id` の人の
  承認の最大の版」を渡す（同じ規則を 2 か所で別に数えない）。直したら、この試験の stale の段で v1 の系列が
  `contradicted`（`stale` に `version` などの path）になることを足して確かめる。closeout か別の task で扱うことを提案する。
