---
title: goal-loop 子 4 — WU fix（非木の atomic な task の決定の記録の再現と修復）
tasks: [01M92GVGVFVPG1SH43Y73MEJ1Q]
status: done
updated: 2026-12-05
---
# goal-loop 子 4 — WU fix（非木の atomic な task の決定の記録の再現と修復）

完了日: 2026-12-05

結論: 木の節点でない atomic な task（親あり・なし）の worker が `result.json` に書いた `decisions` を記録するようにした。
修正の前は 2 試験とも落ち（決定の表 0 行、task は done）、修正の後は 2 試験とも通る。本番の DB・config・release には触れていない。

## 実装前 brief

1. 根本原因: `Dispatcher::worker_decisions`（`crates/task-dispatch/src/dispatcher/tree_units.rs`）が、木が無効か木の節点でない task
   では `None` を返していた。前置きの節（`extras.decision_requests`、`dispatch_run.rs`）も同じ条件を別に持っていた。症状は
   worker_finish（atomic の run の決定の記録）で出る: 決定が表にも受信箱にも出ず、task は review・done に進む。
2. 責務 owner: 決定を受け付ける run の判定。`tree_units.rs` の `Dispatcher::accepts_worker_decisions` に 1 か所で置く。
3. 既存の再利用先: 検証・束ね・拒否のまとめ（`task_core::decision::prepare_worker_decisions`）、止め（`hold_task_for_worker_decisions`・
   `decision_self_hold`）、答えの注入（`task_ops::decision::answer` の `Event::Answered`）は atomic の run の経路をそのまま使う。
   非木の task は `root_id_of` が自分の id を返し、`decision_path` も自分 1 段になるので、変更は要らない。
4. 選択肢: (a) `worker_decisions` の条件だけ広げる → 前置きの節と判定がずれる（書き方を教えずに読む run ができる）ので採らない。
   (b) 判定を 1 つの関数にして両方から呼ぶ → 採用（ADR-0079 付記（2026-12-05）1.）。
5. 新しい状態・分岐・fallback・port: 無し。型・event・設定の欄・DB の列は足していない。
6. 撤去対象: `worker_decisions` と `dispatch_run.rs` の 2 つの判定の写し（`limits.enabled && is_tree_node`）を消した。
   `Dispatcher::is_tree_node`（method）は同じ file の private な関数 `is_tree_node(store, task)` にした（下の「repo-health」）。
   旧い範囲（木の節点の run だけ）を書いた doc・コメントのうち、この WU の範囲（`crates/task-dispatch/`・`preamble.rs`）の 5 か所を
   直した。範囲の外の 3 か所は「未解決」に書いた。
7. 不変条件: 木の節点の決定の挙動は変わらない（`tree_decisions.rs` 22 試験）。木が無効なら非木の task の決定も記録しない
   （`tree_disabled_ignores_worker_decisions`）。非木の atomic な task の `self` の決定は記録され、答えまで止まる（新しい 2 試験）。

## 変更

- `crates/task-dispatch/src/dispatcher/tree_units.rs`: `pub(super) fn Dispatcher::accepts_worker_decisions(&self, task) -> Result<bool, DispatchError>`
  を足した。真になるのは `limits.tree.enabled` かつ（`is_tree_node(task)` か、`execution_plan_active(task.id)` が無く `task.kind ==
  TaskKind::Execute` で `task_core::is_conversation(task)` が偽）のときだけ。`worker_decisions` の先頭の条件をこの関数に替えた。
  - objective は private fn と書いていたが、`dispatch_run.rs` は別の子 module なので `pub(super)`（dispatcher module の中だけ）にした。
- `crates/task-dispatch/src/dispatcher/dispatch_run.rs`: `extras.decision_requests = !is_planner_dispatch && self.accepts_worker_decisions(&task).unwrap_or(false)`。
  読み取りの誤りを偽にする扱い（`unwrap_or(false)`）は従来のまま。
- `crates/task-dispatch/src/dispatcher/tree_units.rs`: `Dispatcher::is_tree_node`（method）を、同じ file の private な関数
  `fn is_tree_node(store: &SqliteStore, task: &Task) -> Result<bool, DispatchError>` にした（中身は同じ: `task.tree` があるか、
  有効な計画が `celeris.execution-plan/3`）。呼び出しは `tree_units.rs` の 5 か所だけ。
- doc・コメント: `worker_decisions` の doc、`dispatch_run.rs` の決定の節のコメント、`task_worker::preamble::decision_requests_section` の doc、
  `RunExtras.decision_requests`（`dispatcher.rs`）・`run_context.rs` のコメント、`tree_disabled_ignores_worker_decisions` の doc を
  新しい範囲（ADR-0079 付記（2026-12-05））に直した。
- 試験: `crates/task-dispatch/src/dispatcher/tests/nontree_decisions.rs`（新規）を `tests/mod.rs` の `mod tree_decisions` の直後に登録した。
  `tree_decisions.rs` は doc comment だけ変え、試験の主張は変えていない。

### repo-health（size.responsibility-growth）

最初の実装（`accepts_worker_decisions` を足しただけ）で `bash scripts/dev/test-affected.sh` の repo-health が worsened=2 で落ちた
（`Dispatcher` の method の数 374→375、dispatcher module の本体の行 32191→32201）。

attempt 1 の 1 回目の run は `is_tree_node` を `task_ops::tree` に移して直したが、WU の範囲の check（`crates/task-dispatch/`・
`crates/task-worker/src/preamble.rs`・この進捗の dir だけ）が `crates/task-ops/src/tree.rs`・`crates/task-worker/src/protocol.rs`・
`crates/task-worker/src/claude_code/prompt.rs`・`docs/protocol/worker-protocol.schema.json` を範囲の外として落とした（exit 1）。
再試行の run でこの 4 file を WU の base の内容に戻し、`is_tree_node` を `tree_units.rs` の private な関数にした（method の数を増やさない）。
`accepts_worker_decisions` は `execute`（`Execute` で対話でない）を先に束ね、`is_tree_node` は計画の判定を closure にして、
本体の行を増やさないようにした。

`python3 scripts/dev/repo-health/repo_health.py --repo . --base <WU の起点> --head worktree --policy-version 1 --rules
size.responsibility-growth,deps.cycle`（`<WU の起点>` は件名「integrate wu/adr (phase design)」の統合の commit）→ exit 0、verdict=pass、
new=0・worsened=0。`Dispatcher` の method の数 374（base と同じ）、dispatcher module の本体の行は base の 32191 以下。

## 試験の内容（`nontree_decisions.rs`）

`nontree_atomic_decisions_recorded_without_parent` / `_with_parent`（親は `blocked` の別 task。木ではない）。`tree_dispatcher`
（`limits.tree.enabled = true`、gate on）。task は `TaskKind::Execute`・対話でない・`tree` なし・計画なしで、gate は atomic
（planner の run なし、`ExecutionGated` があれば mode atomic）。worker は最初の run で `result.json` に `decisions`
`[{key: "strategy-approve-v1", needed_before: ["self"], …}]` を書いて完了で終わる。主張:

- 決定の表に 1 行（task・key・open・`needed_before = [self]`・origin worker・run id）、受信箱（`task_ops::decision::open_rows`）に 1 件。
- 最初の run の文脈が `decision_requests = true`（前置きに書き方の節）。
- 未回答の間は task が `ready` のまま（review・done に進まない）、10 tick 回しても run は 1 本。
- `task_ops::decision::answer(…, "human:test", …)` で答えると次の run が起き、`Event::Answered`（問いが `ANSWERED_QUESTION_PREFIX`
  で始まり key を含む）があり、2 本目の run の前置きの `answers` に同じ問いが入り、task が done になる。replay も一致する。

守る不変条件と既存の試験で検出できない理由は試験 file の冒頭の doc に書いた（既存の試験は木の節点の run か、木が無効な場合しか通さない）。

## 直す前の失敗

修正の前（試験だけを足した作業ツリー、`$CELERIS_WU_BASE` の code）で実行した。

```
$ cargo nextest run -p task-dispatch nontree_decisions
exit 100
FAIL dispatcher::tests::nontree_decisions::nontree_atomic_decisions_recorded_without_parent
  panicked at crates/task-dispatch/src/dispatcher/tests/nontree_decisions.rs:156:5:
  assertion `left == right` failed: decision rows (task status Done, runs 1)
    left: []
   right: [(TaskId(…), "strategy-approve-v1")]
FAIL dispatcher::tests::nontree_decisions::nontree_atomic_decisions_recorded_with_parent
  panicked at crates/task-dispatch/src/dispatcher/tests/nontree_decisions.rs:156:5:
  assertion `left == right` failed: decision rows (task status Done, runs 1)
    left: []
   right: [(TaskId(…), "strategy-approve-v1")]
Summary: 2 tests run: 0 passed, 2 failed
```

落ちた主張: 決定の表が 0 行のまま、task は待たずに 1 run で done に進んだ（親あり・なしの両方）。
全文は run の成果物 `before-fix.log`。

## 直した後

```
$ cargo nextest run -p task-dispatch nontree_decisions
exit 0
Summary: 2 tests run: 2 passed, 2008 skipped
```

再試行の run（`is_tree_node` を `tree_units.rs` の private な関数にした後）で実行した:

```
$ cargo nextest run -p task-dispatch nontree_decisions --status-level pass
PASS (1/2) task-dispatch dispatcher::tests::nontree_decisions::nontree_atomic_decisions_recorded_without_parent
PASS (2/2) task-dispatch dispatcher::tests::nontree_decisions::nontree_atomic_decisions_recorded_with_parent
Summary: 2 tests run: 2 passed, 2008 skipped
exit 0
```

`cargo nextest run -p task-dispatch -E 'test(nontree_decisions) | test(tree_decisions) | test(tree_disabled_ignores_worker_decisions)'`
→ 22 passed（`tree_decisions.rs` の既存の試験と `tree_disabled_ignores_worker_decisions` を含む）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

再試行の run の提出時の HEAD（件名「progress: WU fix の再試行（範囲の check の不合格の原因と直し方）を書く」の commit）で実行した。

- `cargo nextest run -p task-dispatch nontree_decisions --status-level pass` → exit 0、2 passed（上の「直した後」）。
- `cargo nextest run -p task-dispatch -E 'test(nontree_decisions) | test(tree_decisions) | test(tree_disabled_ignores_worker_decisions)'`
  → 22 passed。
- `bash scripts/dev/test-affected.sh`（対象: celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker）
  → exit 0（808 秒）。repo-health verdict=pass（new=0・worsened=0）、`repo_health_gate: all checks passed`、
  nextest 6420 passed・32 skipped・0 failed。web の型検査と unit 試験は対象に入らなかった（web/・docs/api/・task-api を変えていない）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- WU の範囲の check（計画の cmd をそのまま実行）→ 範囲の外の path なし、exit 0。変更の path は `crates/task-dispatch/` の 7 file・
  `crates/task-worker/src/preamble.rs`・この `fix.md` だけ。
- attempt 1 の 1 回目の run の test-affected で落ちた `committed_schema_matches_generated` は、`protocol.rs` を戻したので起きない。
  `dagbench_process recovery_notice_continuation_celeris_after_wait` の時間切れは今回の全体の実行では起きなかった。

## LoC の差分（基準は `$CELERIS_WU_BASE`、`git diff --numstat`）

- production（Rust）: `tree_units.rs` +29/−20、`dispatch_run.rs` +4/−4、`dispatcher.rs` +2/−2、`run_context.rs` +1/−1、
  `preamble.rs` +2/−1。計 +38/−28（純増 10 行。多くは doc とコメント）。増えた理由: 判定の関数 `accepts_worker_decisions`
  （本体 5 行）とその doc、`worker_decisions` の doc の範囲の説明。`is_tree_node` は method から private な関数にして 3 行に縮めた。
  repo-health の数え方で dispatcher module の本体の行は base 以下、`Dispatcher` の method の数は base と同じ 374。
- 試験: `nontree_decisions.rs` +240（新規）、`tests/mod.rs` +4、`tree_decisions.rs` +4/−2（doc だけ）。計 +248/−2。
- 文書: この `fix.md` +149。

## 範囲

- 子 2 の範囲（R1 の待ち解除、envelope R10、tick の fail-closed、重複の除去）の code は変えていない。
- 子 1 の認可・決定 `strategy-approve-v1` に答えていない。本番の DB・config・release には書き込んでいない。
- `worker_finish.rs`（高 risk の path class `worker-finish`）は変えていない。679 行のコメント「木の節点の atomic の run の `decisions`
  を記録し」は残る（誤りではないが、非木の task に触れていない）。

## 未解決

- 旧い範囲（木の節点の run だけ）を書いた doc・コメントが、この WU の範囲の外に 3 か所残る:
  `crates/task-worker/src/protocol.rs` の `RunContext.decision_requests` の doc（664 行）、その写しの
  `docs/protocol/worker-protocol.schema.json` の description（4980 行。`UPDATE_SCHEMA=1` で作り直す。試験
  `committed_schema_matches_generated` が両者の一致を見る）、`crates/task-worker/src/claude_code/prompt.rs` のコメント（222 行）。
  attempt 1 の 1 回目の run で直したが、範囲の check で落ちたので戻した。範囲に `crates/task-worker/` と `docs/protocol/` を含む unit
  （closeout か replan で足す unit）で直すことを提案する。直す文面の例は「`[execution.tree] enabled` で、決定を受け付ける worker の run
  （木の節点と、計画の無い Execute の非対話の task。dispatcher の `accepts_worker_decisions`）だけ `true`」。
- ADR-0079 の付記は `Dispatcher::accepts_worker_decisions` を名指ししていて実装と一致する。
