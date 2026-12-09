---
title: reviewer-zero-usage — 起動しなかった reviewer run を費用 0 の既知の usage で閉じ、予算の guard が usd_unknown で止めないようにする
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-09
completed: 2026-12-09
---
# reviewer-zero-usage（WU）

完了日: 2026-12-09

基準は `$CELERIS_WU_BASE`（task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` の先端。段 rerun-prep の統合の後）。
実 LLM は流していない。本番に触れていない。`scripts/dev/long-horizon-pilot/`・controller の規則・control-ts・C11 の fixtures・
`approval-item5.json`・評価器の prompt は変えていない。

## 結論
- WU standin-e2e の計画の問題（記録 `standin-e2e.md` の『結論』。WU standin-e2e の branch にある）を直した。決定的な check が落ちた
  review で `spawn_review` が用意した reviewer run は、`on_review_finished` が費用 0 の既知の usage（input・output token 0、`cost_usd` 0）で
  閉じる。案件の `usage_on_day` はこの run を `usd_unknown_runs` に数えず、controller は `pc/guard/budget`（`budget:usd_unknown:<日>`）で
  止まらない。
- 他の閉じ方（drain の打ち切り・停止・lease を失った run・review 中でなくなった task の review・持ち主の居ない run）は `usage: None` の
  ままで、従来どおり費用不明に数える。
- 設計は [ADR 2026-12-09-unlaunched-reviewer-run-usage](../../adr/2026-12-09-unlaunched-reviewer-run-usage.md)。
- 1 回目の run の提出は celeris の check 2 件で不合格になった（下の『1 回目の提出の不合格と直し』）。2 回目の run で形を変えて直した。

## 実装前 brief
1. 根本原因: `on_review_finished`（`crates/task-dispatch/src/dispatcher/review_verdict.rs`）の「用意したが起動しなかった」枝が、LLM を
   呼んでいない run を `close_aborted_run`（`leases.rs`）の `usage: None` で閉じていた。`runs` の行は adapter・model を持ち `usage_json` が
   NULL なので、`project_run_usage_between` が返し、`usage_on_day` が費用不明に数えた。症状は controller の `pc/guard/budget`。
2. 責務 owner: run の終わりの usage を決める `on_review_finished`（起動しなかったと分かる唯一の所）と、`WorkerFinished` を書く
   `leases.rs` の閉じる本体（base では `close_aborted_run`、直した後は `close_cancelled_run`）。budget の数え方（`project_guard.rs`・`project_budget.rs`・`pricing.rs`）は正しく動いており、owner ではない。
3. 既存の再利用先: `run_end_record`（`WorkerFinished` の組み立て）、store の `close_run_row_for_event_tx`（event の usage を `runs` の行に
   写す）、replay の `rebuild_work_units_and_runs`（同じ event から行を作る）。試験の土台は `ownerless_runs.rs` の経路 A の試験の形
   （reviewing の task を入れて 1 tick で review）、`orphan_takeover::slow_adapter`、`cex_lease_restart.rs` の lease の失効の作り方。
4. 選択肢: (a) 起動しなかった枝だけ費用 0 の usage で閉じる【採用】、(b) `spawn_review` で check の後に reviewer run を用意する、
   (c) `project_run_usage_between` の SQL で outcome の文言で除く、(d) `runs` に「起動したか」の列を足す、(e) 全ての `close_aborted_run` を
   費用 0 にする。(a) は既存の欄だけで事実（LLM を呼んでいない）を表せ、event・行・replay が同じ値になる。(b)〜(e) を退けた理由は ADR の
   『却下した案』。
5. 新しい状態・分岐・fallback・port: 無し。閉じる本体に引数 `usage` を足した（新しい分岐ではなく、`WorkerFinished.usage` にそのまま入れる
   値）。`close_aborted_run` は 4 引数のまま `None` を渡す口として残した（理由は ADR D2 の後半: WU の範囲が `ownerless_runs.rs` を含まない）。
6. 撤去対象: reviewer run の「quota の解放 → 閉じる」の重複 2 か所（`interrupt_runs_on_shutdown`・`abort_stale_runs`）を
   `close_review_run` に寄せて消した。旧い仕組みの置き換えは無い。
7. 不変条件: `budget-unknown-cost-stops`（起動した run の欠測と lease の喪失等は費用不明のまま）、`events-append-only`（event を足すだけ）、
   `lease-single-holder`（lease の判定・回収・閉じる順序は変えない。reviewer run の quota の解放と閉じる順は base と同じ）、
   `replay --check` が食い違わない。試験は下の 4 件と、既存の ownerless・lease・review の中断の試験。

## 変えたもの（commit 済み）
- `crates/task-dispatch/src/dispatcher/leases.rs`:
  - 自由関数 `close_cancelled_run(d, task_id, run_id, role, why, usage)`: base の `close_aborted_run` の本体を移し、`usage` を
    `WorkerFinished.usage` に入れる。
  - `Dispatcher::close_aborted_run(task_id, run_id, role, why)`: 4 引数のまま、`close_cancelled_run(.., None)` を呼ぶだけにした。
    呼び出し（drain の `abort_all_runs`、lease を失った worker run の `abort_stale_runs`、`ownerless_runs.rs` の 2 件）は変えていない。
  - 自由関数 `close_review_run(d, task_id, entry, why, usage)`: reviewer run の quota の枠を解放し、`close_cancelled_run` で閉じる。
    `interrupt_runs_on_shutdown` と `abort_stale_runs` の review の中断は、これまでの同じ処理の重複を消してこれを `None` で呼ぶ。
- `crates/task-dispatch/src/dispatcher/review_verdict.rs`: 起動しなかった枝は、token 0・0 USD の usage を `close_review_run` に渡す。
- `crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer.rs`（新）と `tests/mod.rs` の登録。
- ADR 1 件（新しい ADR 2026-12-09-unlaunched-reviewer-run-usage）。

## 1 回目の提出の不合格と直し
1 回目の run は `close_aborted_run` に 5 つ目の引数 `usage` を足し、全ての呼び出しを変えた。celeris の check 2 件が不合格だった。
- 範囲の check（exit 1）: `ownerless_runs.rs`（呼び出し 2 件に `None` を足した）と ADR 2026-10-03-ownerless-running-runs（付記）が範囲の外。
  直し: 両方を base に戻した。`close_aborted_run` は 4 引数の口として残し、usage を受ける本体を `close_cancelled_run` に分けた。
  ADR 2026-10-03 の付記は書かず、新しい ADR の『関係』に「D1 の usage の正本はこの ADR」と書いた。
- repo health の `size.responsibility-growth`（worsened 2 件）: module `crates/task-dispatch/src/dispatcher` の本体の行 32137 → 32151、
  `Dispatcher::on_review_finished` の行 502 → 506。直しの途中で `Dispatcher` の method の数 373 → 375 も出た。
  直し: reviewer run の quota の解放と閉じ方の重複 3 か所を `close_review_run` 1 つにまとめ、新しい 2 関数は自由関数にした。

## 証拠（提出時の HEAD で実行）
- 範囲の check（計画の cmd をそのまま、`CELERIS_WU_SCOPE_PATHS` あり）→ exit 0。変えた path は ADR・この記録・`leases.rs`・
  `review_verdict.rs`・`tests/mod.rs`・`tests/review_unlaunched_reviewer.rs` の 6 件。
- `python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base "$CELERIS_WU_BASE" --head worktree --policy-version 1` →
  exit 0、`verdict=pass`、new 0・worsened 0。module `dispatcher` の本体の行 32137 → 32121、`on_review_finished` の行 502 → 495、
  `Dispatcher` の method の数 373 → 373。
- `cargo nextest run -p task-dispatch -E 'test(review_unlaunched_reviewer_)'` → exit 0、4 tests run: 4 passed。
  - `review_unlaunched_reviewer_deterministic_failure_is_known_zero_cost`: reviewer の呼び出し 0、`WorkerFinished`・`runs` の行・replay の
    再構成の usage が token 0・0 USD、`diff_execution` の食い違い 0、`project_run_usage_between` の行 1 件（model `m`、usage 0）、
    `usage_on_day` の `usd_unknown_runs` 0・`usd_micros` 0。
  - `review_unlaunched_reviewer_launched_without_usage_stays_unknown`: reviewer の呼び出し 1、usage 無し、`usd_unknown_runs` 1。
  - `review_unlaunched_reviewer_lease_loss_stays_unknown`: lease を失った worker run は `WorkerFinished` 1 件で usage 無し、
    `usd_unknown_runs` 1。
  - `review_unlaunched_reviewer_launched_then_interrupted_stays_unknown`: 起動した reviewer run を人のコメントの割り込みの後に
    `abort_stale_runs` が閉じる（outcome `review aborted (task no longer reviewing)`）。usage 無し、`usd_unknown_runs` 1。
- 直す前の失敗: `review_verdict.rs` の渡す値を一時的に `None` に戻すと、1 件目が `left: None, right: Some(Usage { input_tokens: Some(0), … })`
  で落ちた（4 tests run: 3 passed, 1 failed）。戻した後に 4 件とも通ることを確かめた。
- `cargo nextest run -p task-dispatch -E 'test(review_unlaunched_reviewer_) | test(/ownerless/) | test(/review_abort|interrupt|drain|lease/) | test(/not_launched|not_started/)'`
  → exit 0、87 tests run: 87 passed（ownerless・lease・停止・drain の既存の試験を含む）。
- `bash scripts/dev/test-affected.sh` → exit 0（対象 crate: celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  4117 tests run: 4117 passed、11 skipped）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。

## 未解決
- 単価の引けない model（単価表にも `[budget_rates]` にも無い）の reviewer run は、起動しなかった枝でも費用不明のまま（`run_budget_cost` の
  規則を変えていない）。stub の試行の daemon は model `model-1` の `[budget_rates]` を持つ（`driver.py` の `STUB_MODEL`）ので費用 0 に
  なる見込み。実 LLM の C11 の試行の reviewer の model が単価を引けるかは未確認。
- `test-strategy-pivot-stub.sh` は WU standin-e2e の branch にあり、この branch では流していない。この直しの後に 9b の経路が
  `pc/guard/budget` で止まらないことは、WU standin-e2e-b が流して確かめる。
- この直しの前に `usage_json` が NULL で閉じた過去の行は変えない（その日の費用不明は残る）。試行の daemon は一時 DB なので影響しない。
- `ownerless_runs.rs` の見失った review の閉じ方（`take_lost_reviews` の後の quota の解放と `close_aborted_run`）は `close_review_run` と
  同じ形の重複のまま残る。この WU の範囲の外なので変えていない。次にその file を変える task が `close_review_run(self, .., None)` に
  置き換えられる。
- drain の打ち切り（`abort_all_runs`）は base のまま reviewer run の quota を解放しない。挙動を変えないため `close_review_run` に寄せて
  いない。

## 本番への移行
- release の後は、本番でも決定的な check で不合格になった review で起動しなかった reviewer run が費用 0 の既知の usage で閉じ、案件の
  日次予算の guard と木の上限（`tree_counters` は `runs` の行の usage を読む）が費用不明に数えなくなる。GUI・API はその run を token 0・
  0 USD で表示する。
- 本番の config・DB の書き換えは無い。migration は無い。既に閉じた過去の行は書き換えない。
- 高 risk の path class `lease`（`leases.rs`）に触れたが、変えたのは閉じる本体への `usage` の引数の追加と、reviewer run の quota の解放と
  閉じ方の重複の集約だけで、lease の判定・回収・閉じる順序は変えていない。`ownerless_runs.rs` は変えていない。

## 提案
- WU standin-e2e-b は、この branch の取り込みの後に `test-strategy-pivot-stub.sh` を流し直し、試行 1 の root の review 不合格の後の
  rules に `pc/guard/budget` が無いこと、raw の budget の `usd_unknown_runs` が 0 であることを記録に書く。
