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
   `Dispatcher::is_tree_node` は `task_ops::tree::is_tree_node` に移した（下の「repo-health」）。旧い範囲（木の節点の run だけ）を
   書いた doc・コメント 7 か所を直した。
7. 不変条件: 木の節点の決定の挙動は変わらない（`tree_decisions.rs` 22 試験）。木が無効なら非木の task の決定も記録しない
   （`tree_disabled_ignores_worker_decisions`）。非木の atomic な task の `self` の決定は記録され、答えまで止まる（新しい 2 試験）。

## 変更

- `crates/task-dispatch/src/dispatcher/tree_units.rs`: `pub(super) fn Dispatcher::accepts_worker_decisions(&self, task) -> Result<bool, DispatchError>`
  を足した。真になるのは `limits.tree.enabled` かつ（`is_tree_node(task)` か、`execution_plan_active(task.id)` が無く `task.kind ==
  TaskKind::Execute` で `task_core::is_conversation(task)` が偽）のときだけ。`worker_decisions` の先頭の条件をこの関数に替えた。
  - objective は private fn と書いていたが、`dispatch_run.rs` は別の子 module なので `pub(super)`（`is_tree_node` と同じ可視性）にした。
- `crates/task-dispatch/src/dispatcher/dispatch_run.rs`: `extras.decision_requests = !is_planner_dispatch && self.accepts_worker_decisions(&task).unwrap_or(false)`。
  読み取りの誤りを偽にする扱い（`unwrap_or(false)`）は従来のまま。
- `crates/task-ops/src/tree.rs`: `pub fn is_tree_node(store, task) -> Result<bool, StoreError>`（中身は `Dispatcher::is_tree_node` と同じ）。
  `tree_units.rs` の 4 か所の呼び出しをこれに替え、`Dispatcher::is_tree_node` を消した。
- doc・コメント: `worker_decisions` の doc、`dispatch_run.rs` の決定の節のコメント、`task_worker::preamble::decision_requests_section` の doc、
  `RunContext.decision_requests`（`protocol.rs`）・`RunExtras.decision_requests`（`dispatcher.rs`）・`run_context.rs`・`claude_code/prompt.rs`
  のコメント、`tree_disabled_ignores_worker_decisions` の doc を新しい範囲（ADR-0079 付記（2026-12-05））に直した。
  `protocol.rs` の doc は schema の description に入るので `docs/protocol/worker-protocol.schema.json` を `UPDATE_SCHEMA=1` で作り直した。
- 試験: `crates/task-dispatch/src/dispatcher/tests/nontree_decisions.rs`（新規）を `tests/mod.rs` の `mod tree_decisions` の直後に登録した。
  `tree_decisions.rs` は doc comment だけ変え、試験の主張は変えていない。

### repo-health（size.responsibility-growth）

最初の実装（`accepts_worker_decisions` を足しただけ）で `bash scripts/dev/test-affected.sh` の repo-health が worsened=2 で落ちた
（`Dispatcher` の method の数 374→375、dispatcher module の本体の行 32191→32201）。`is_tree_node` を `task_ops::tree` に移し
（store の読み取りだけで dispatcher の状態を使わない）、`use task_ops::tree::is_tree_node;` で呼び出しを 1 行に収めた。
提出時は method の数 374（base と同じ）、本体の行 32188（base より 3 行少ない）、verdict=pass・worsened=0。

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

`is_tree_node` を移した後の作業ツリーでも `cargo nextest run -p task-dispatch -E 'test(nontree_decisions) | test(tree_)'` → 113 passed
（`tree_decisions.rs` の 22 試験と `tree_disabled_ignores_worker_decisions` を含む）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- `cargo nextest run -p task-dispatch nontree_decisions` → exit 0、2 passed。
- `cargo nextest run -p task-dispatch -E 'test(nontree_decisions) | test(tree_)'` → 113 passed。
- `bash scripts/dev/test-affected.sh`（対象: celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・
  task-ops・task-worker と web の typecheck+unit）→ exit 100。repo-health verdict=pass（new=0・worsened=0）、web 777 passed、
  Rust 7183 試験のうち 7181 passed・2 failed・33 skipped。落ちた 2 件:
  - `task-worker protocol::tests::committed_schema_matches_generated`: `protocol.rs` の doc の変更で schema が古くなった。
    `UPDATE_SCHEMA=1` で作り直し、再実行で passed。
  - `celeris-campaign::dagbench_process recovery_notice_continuation_celeris_after_wait`: 360 秒で子 process が終わらず落ちた
    （実行中の host の load average 15〜20）。単独の再実行 `cargo nextest run -p celeris-campaign --test dagbench_process
    recovery_notice_continuation_celeris_after_wait` → 1 passed（6.9 秒）。この fixture は木を有効にするが worker の台本は
    `decisions` を書かないので、この変更で変わるのは前置きの節だけ。
  - 2 件を直した後の test-affected の全体の再実行は、run の壁時計（3600 秒）に収まらないので行っていない。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base auto --head worktree --policy-version 1 --rules size.responsibility-growth`
  → verdict=pass、worsened=0。

## LoC の差分（基準は `$CELERIS_WU_BASE`、`git diff --numstat`）

- production（Rust）: `tree_units.rs` +25/−20、`task-ops/src/tree.rs` +11/−1、`dispatch_run.rs` +4/−4、`dispatcher.rs` +2/−2、
  `run_context.rs` +1/−1、`preamble.rs` +2/−1、`protocol.rs` +4/−3、`prompt.rs` +1/−1。計 +50/−33（多くは doc とコメント）。
  増えた理由: 判定の関数 1 つ（7 行）と、`is_tree_node` の移動先の関数（8 行）と doc。dispatcher module の本体の行は 3 行減った。
- 試験: `nontree_decisions.rs` +240（新規）、`tests/mod.rs` +4、`tree_decisions.rs` +4/−2（doc だけ）。
- 生成物: `docs/protocol/worker-protocol.schema.json` +1/−1。

## 範囲

- 子 2 の範囲（R1 の待ち解除、envelope R10、tick の fail-closed、重複の除去）の code は変えていない。
- 子 1 の認可・決定 `strategy-approve-v1` に答えていない。本番の DB・config・release には書き込んでいない。
- `worker_finish.rs`（高 risk の path class `worker-finish`）は変えていない。679 行のコメント「木の節点の atomic の run の `decisions`
  を記録し」は残る（誤りではないが、非木の task に触れていない）。

## 未解決

- 2 件を直した後の `bash scripts/dev/test-affected.sh` の全体の再実行は未実行（壁時計の不足）。統合（integrate-fix）か closeout で流す。
- ADR-0079 の付記は `Dispatcher::accepts_worker_decisions` を名指ししていて実装と一致する。`is_tree_node` を `task_ops::tree` に移したことは
  ADR に書いていない（判定の範囲は変わらない）。
