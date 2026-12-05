---
title: goal-loop 子 4 — WU guards（非木の task の既存の制限・拒否の配送・key の重複・クラスタ job の待ち・承認の照合の試験）
tasks: [01M92GVGVFVPG1SH43Y73MEJ1Q]
status: done
updated: 2026-12-05
---
# goal-loop 子 4 — WU guards（非木の task の既存の制限・拒否の配送・key の重複・クラスタ job の待ち・承認の照合の試験）

完了日: 2026-12-05

結論: WU fix の後の code で、非木の atomic な task（`TaskKind::Execute`・対話でない・計画なし、`limits.tree.enabled = true`）に
(a)〜(e) の 8 試験を `crates/task-dispatch/src/dispatcher/tests/nontree_decisions.rs` に足した。8 試験とも通り、
プロダクションの code は変えていない（fix の不足は見つからなかった）。`tree_decisions.rs` は変えていない。
`cluster_job_wait.rs` は道具 7 個の可視性（`fn` → `pub(super) fn`）だけを変え、`assert` を含む行の差分は 0。

## 再試行（attempt 2）: plan の check の不合格の原因と直し方

- 不合格の check: `! git diff -U0 $(git merge-base HEAD main) -- …/tree_decisions.rs …/cluster_job_wait.rs | grep -E '^[-+][^-+].*assert'`
  が exit 1。前回は `cluster_job_wait.rs` の helper `assert_open_worker_decision`・`assert_ticks_dispatch_nothing` の宣言の行を
  `pub(super)` にした。主張は変えていないが、関数名に `assert` を含むので、宣言の行の差分が check に当たった。
- 直し方: この 2 個の可視性の変更を戻した（`cluster_job_wait.rs` の宣言は base と同じ `fn`・`async fn`）。代わりに
  `nontree_decisions.rs` に非木の task 用の helper を 2 個置いた。
  - `assert_open_self_decision(store, id, key)`: 決定の行が task `id`・`key` の 1 件だけで、open・`needed_before: [self]`・
    origin worker・task の最初の run が出したもの、受信箱の未回答もその 1 件だけ。(a)・(c)・(d) が使う。(c) の試験で
    同じ主張を書き並べていた行もこれにまとめた。
  - `assert_held_for_ticks(d, store, id, n)`: `n` 回の tick のどれも run を起こさず、task `id` の run の数も増えない。
    (a)〜(d) が使う。`cluster_job_wait.rs` の `assert_ticks_dispatch_nothing` に task の run の数の主張を足した形。
    `cluster_job_wait.rs` の helper を共有にすると、check が禁じる宣言の行の差分が出るので、別に置いた。
- 他の道具（`WaitDecisionAdapter`・`cluster`・`notice`・`tick_until`・`answer_vault`）は前回どおり `cluster_job_wait.rs` のものを
  `pub(super)` にして使う（宣言の行に `assert` を含まない）。

## 実装前 brief

1. 根本原因: WU fix が直した不具合（非木の task の `decisions` を `worker_decisions` が読まない）の周りで、既存の制限と経路
   （key の重複・上限の束ね・拒否の配送・クラスタ job の待ち・承認の照合）が非木の task で効くことを確かめる試験が無かった。
   既存の試験は木の節点（木の子・v3 の計画を持つ root）の run だけを使う。
2. 責務 owner: 決定の受け付け・検証・記録は `Dispatcher::worker_decisions`（`tree_units.rs`）と
   `task_core::decision::prepare_worker_decisions`、止めは `decision_self_hold`、照合は `task_core::strategy::envelope::human_approved`。
   この WU は試験だけを足す。
3. 既存の再利用先: `nontree_decisions.rs` の `NontreeDecisionAdapter`・`strategy_approve`・`run_until_quiet`、`tree.rs` の
   `tree_dispatcher`・`tree_limits`・`assert_replay_is_clean`、`cluster_job_wait.rs` の `WaitDecisionAdapter`・`cluster`・`notice`・
   `tick_until`・`answer_vault`（`assert_open_worker_decision`・`assert_ticks_dispatch_nothing` は再試行で再利用をやめた。上の節）。
4. 選択肢: (i) cluster job の道具を `nontree_decisions.rs` に写す → 同じ道具の二重実装になるので採らない。
   (ii) `cluster_job_wait.rs` の道具を `pub(super)` にして使う → 採用（objective の「cluster_job_wait.rs の道具を再利用」）。
5. 新しい状態・分岐・fallback・port: 無し（試験だけ）。
6. 撤去対象: 無し。`NontreeDecisionAdapter` の「最初の run だけ」の欄（`first: Option`）を run ごとの台本（`per_run: VecDeque`）に
   替えた（`new` は台本 1 件で、WU fix の 2 試験の挙動は同じ）。
7. 不変条件: 下の各試験の「守る不変条件」。

## 試験と結果

すべて `cargo nextest run -p task-dispatch nontree_decisions tree_decisions cluster_job_wait`（提出時の HEAD）で PASS。

| 項 | 試験 | 守る不変条件 | 結果 |
|---|---|---|---|
| (a) | `nontree_resubmitted_same_key_and_question_adds_no_row` | 答えた `strategy-approve-v1` と同じ key・同じ問いを次の run が書いても、行は 1 件（answered）のまま、`rejected` も未回答の決定も出ず、task は done。理由は 2 本目の run の進行の 1 行（`the key is already used on this node`）に残る（`taken` の既存の挙動） | PASS |
| (b) | `nontree_decisions_over_the_open_limit_are_bundled` | 既定の `max_open_decisions_per_plan`（8）を 2 件超える 10 件の `self` の決定 → 個別 7 件＋束ね（`bundle`、cost_note `束ねた決定: pick-8, pick-9, pick-10`）の 8 行、受信箱 8 件。束ね以外に答えても走らず、束ねに答えると 2 本目の run の `answers` に 8 件が入り done | PASS |
| (c-1) | `nontree_non_array_decisions_hold_the_task` | 配列でない `decisions`（決定 1 件の object）→ `rejected` 1 件（`self`・origin worker・run id・問いに `(got object)`）、受信箱 1 件、task は ready のまま run 1 本。答えると次の run の `answers` に入り done | PASS |
| (c-2) | `nontree_unit_needed_before_holds_the_task` | atomic の run の `needed_before: ["fix"]` → `rejected` 1 件（問いに `needed_before names an unknown unit "fix"`）、同じ止めと答えの流れ | PASS |
| (c-3) | `nontree_stage_needed_before_holds_the_task` | atomic の run の `needed_before: ["stage:close"]` → `rejected` 1 件（問いに `needed_before names an unknown stage "close"`）、同じ止めと答えの流れ | PASS |
| (d-1) | `nontree_cluster_wait_decisions_job_end_first` | wait（job 42634）を開く非木の run の `self` の決定が記録され（行・受信箱）、task は blocked。job の終了で ready に戻るが、`decision_self_hold` が 30 tick の間 run を起こさない。答えると 2 本目の run が wait の続き（`satisfied`）で `answers` に答えが入り done | PASS |
| (d-2) | `nontree_cluster_wait_decisions_answer_first` | 答えが先なら job の終了まで blocked のまま run は起きず、終了の後の 2 本目の run が wait の続きで `answers` に答えが入り done | PASS |
| (e) | `nontree_recorded_strategy_approval_matches_only_a_human_answer` | `approval_question("goal-loop", 1, sha)` の形の `strategy-approve-v1` を非木の run が書き、記録された行を `decisions_list(None)` から task と key で選び、`DecisionRecord::from_row` を `envelope::human_approved(…, "sha256:<sha>")` に渡す。未回答は false、`human:test` の `approve` は true、`cos:chief`・`operator:test` の `approve` は false。`approval_subject` が名前 `goal-loop`・版 1・sha を読む | PASS |

各試験（とその helper）の doc comment に、守る不変条件と、既存の試験で検出できない理由（既存の試験は木の節点だけを使う。
束ね・照合は単体試験でしか確かめていない）を書いた。

子 2 の照合の変更: この WU の起点の main（task の起票時の head、件名「progress: 差し戻しの対応の後の検査の結果を書く」）で
`crates/task-core/src/strategy/envelope.rs` を変えた commit は無い（`git log main -- crates/task-core/src/strategy/envelope.rs` の最新は
件名「strategy-v1 7 dedup-api: …」）。子 2 の照合は main に入っていないので、今の `human_approved` で確かめた。

### 修正を外したときに落ちること（突然変異の確認。attempt 1 で実行。再試行では helper の置き場所だけを変え、主張は減らしていない）

`accepts_worker_decisions` の非木の枝を一時的に偽にした（`false && execute && …`。木の節点だけ受け付ける修正前の範囲）作業ツリーで
`cargo nextest run -p task-dispatch nontree_decisions --no-fail-fast` → 10 tests run: 0 passed, 10 failed（WU fix の 2 試験と
この WU の 8 試験のすべて）。確認の後に `git checkout HEAD -- crates/task-dispatch/src/dispatcher/tree_units.rs` で戻した
（`git diff` は空）。全文は run の成果物 `mutation-tree-only.log`。

## 変更

- `crates/task-dispatch/src/dispatcher/tests/nontree_decisions.rs`: (a)〜(e) の 8 試験と helper（`nontree_task`・`assert_nontree`・
  `self_decision`・`decision_rows`・`assert_open_self_decision`・`assert_held_for_ticks`・`answer_as`・`has_answer`・
  `nontree_malformed_decisions_hold_the_task`・
  `nontree_waits_for_job_and_answer`・`strategy_approve_for`・`recorded_strategy_approval_is_human_approved`）。
  `NontreeDecisionAdapter` は run ごとの台本（`per_run`）にした。
- `crates/task-dispatch/src/dispatcher/tests/cluster_job_wait.rs`: `cluster`・`tick_until`・`notice`・`WaitDecisionAdapter`（struct・
  `new`・`runs_of`）・`answer_vault` を `pub(super)` にした（`answer_vault` は rustfmt が引数を折り返した）。`assert` を含む行の
  差分は 0。
- `crates/task-dispatch/src/dispatcher/tests/tree_decisions.rs`: 変更なし。
- プロダクションの code: 変更なし。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- `cargo nextest run -p task-dispatch nontree_decisions tree_decisions cluster_job_wait --status-level pass` → exit 0、
  52 tests run: 52 passed（nontree_decisions 10・tree_decisions 20・cluster_job_wait 22）。全文は run の成果物 `nextest-guards.log`。
- plan の check `! git diff -U0 $(git merge-base HEAD main) -- crates/task-dispatch/src/dispatcher/tests/tree_decisions.rs crates/task-dispatch/src/dispatcher/tests/cluster_job_wait.rs | grep -E '^[-+][^-+].*assert'`
  → exit 0（`assert` を含む差分の行 0）。
- `git diff $CELERIS_WU_BASE -- crates/task-dispatch/src/dispatcher/tests/tree_decisions.rs` → 空。
  `cluster_job_wait.rs` の差分は可視性の 7 行と rustfmt の折り返しだけ。
- `bash scripts/dev/test-affected.sh` → 下の「検査の結果」。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。

## 検査の結果

件名「guards: cluster_job_wait.rs の assert の名を持つ helper 2 個の可視性の変更を戻し、nontree_decisions.rs に非木の task の
helper を置く」の commit（提出時の HEAD の code と同じ。後の commit はこの進捗ファイルだけ）で実行した。

- `bash scripts/dev/test-affected.sh`（基準は `git merge-base HEAD main`。対象は celeris・celeris-campaign・celerisctl・llm-proxy・
  task-dispatch）→ exit 0（703 秒）。repo-health verdict=pass（new=0・worsened=0）、`repo_health_gate: all checks passed`、
  nextest 4048 passed（9 slow）・11 skipped・0 failed。全文は run の成果物 `test-affected.log`。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- `sh "$CELERIS_WU_SCOPE_PATHS"`（WU の開始時からの変更 path）→ `guards.md`・`cluster_job_wait.rs`・`nontree_decisions.rs` の 3 つだけ。

## LoC の差分（基準は `$CELERIS_WU_BASE`、`git diff --numstat`）

- production: 0。
- 試験: `nontree_decisions.rs` +535/−5、`cluster_job_wait.rs` +10/−7（可視性と折り返し）。計 +545/−12。増えた理由: 非木の task で
  (a)〜(e) の 5 つの規則を daemon の経路（偽のアダプタ・一時ディレクトリ・偽の job の通知）で確かめる 8 試験と helper。
  再試行で helper 2 個（`assert_open_self_decision`・`assert_held_for_ticks`）を足し、(c) の重複した主張をまとめたので、
  前回（+535/−14）より 10 行増えた。
- 文書: この `guards.md`。

## 未解決事項

- 無し。

## 提案

- 無し。
