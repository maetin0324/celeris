---
title: goal-loop repair-runtime WU review-wait — 子待ちの親の判定を events から導き、再起動で reviewer run を増やさない
tasks: [01M96297AKJ4B744X1PW46R2Y0]
status: done
updated: 2026-12-06
---
# goal-loop repair-runtime WU review-wait

完了日: 2026-12-06

## 根本原因
- review が全 pass で委譲した子が未終端のとき、`review_verdict.rs` は判定（`ReviewVerdict`）と「waiting for N delegated child task(s)」を
  events に書き、子待ちを `ExecutionCoordination::await_children`（メモリの `HashMap`）にだけ入れていた。
- daemon の再起動で map が空になり、`leases.rs` の `recover_reviews` が `!is_awaiting_children` の除外を外して、子待ちの親に
  reviewer run を起こし直していた（識別実験 B の「親の reviewer run が再起動ごとに 1 件増える」）。Plan kind の検証済みの計画も
  メモリにだけあった。

## 変更（設計は ADR 2026-12-06-review-children-wait-from-events）
- `task_ops::derive::review_passed_pending_completion`: events を後ろから見て、遷移か `WorkerStarted` までの判定が全 pass なら
  review した run の id を返す（子待ちの正本）。
- `task_ops::delegate`: `review_children_wait`（reviewing の task に上を当てる）と `awaits_children_after_review`（それ + `pending_children > 0`）。
  dispatcher の `settle_awaiting_children`・`recover_reviews`・`is_idle`・snapshot の `task_waits`（M7）がこれを読む。
- `ExecutionCoordination` の `awaiting_children`・`AwaitingChildren`・`await_children` ほか 3 method を消した。`holds_task` と
  `crate::orphan` の定義 1. から子待ちを外した（子待ちの親は reviewing で lease も run も持たず、`holds_task_in_hand` の呼び元は
  reviewing の task を見ないので、回収の判定は変わらない）。
- Plan kind: 子待ちを抜けるときに `<artifacts_dir>/plan.json` を review と同じ検証で読み直す（`review::reread_plan` → `read_plan`、
  `review::plan_check` を `spawn_review` と共有。`plan_depth` は `Dispatcher` の method から `review.rs` の関数に移した）。
- repo health の `size.responsibility-growth`（単位 `Dispatcher` の method の数と dispatcher module の本体の行）を base より増やさない:
  新しい読み口を `Dispatcher` の外に置き、dispatcher module の本体の行は base より 20 行少ない（注釈・空行を除く差分の数え）。読めなければ review 直後の `(true, Plan, None)` と同じ `ReviewFail`。
- 新しい event kind・列・設定は足していない。ADR-0016 M5・2026-10-11-task-wait-reasons・2026-11-09-unscheduled-restart-hold・
  2026-11-11-dispatcher-state-ownership に、この ADR を指す付記を足した（消した行 0）。

## 守る不変条件と試験
- 不変条件: daemon を作り直しても子待ちの親に reviewer run を起こし直さない。子が終端になったら reviewer run を足さずに親を進める
  （`done`、Plan kind なら計画の子を作る）。子待ちの正本は SQLite の events（`task-state-in-sqlite`）。lease の回収の判定は変えない
  （`lease-single-holder`）。
- 試験 `crates/task-dispatch/src/dispatcher/tests/parent_review_wait.rs`:
  - `parent_review_wait_survives_two_restarts_without_another_reviewer_run`: 親 P（`Check::Reviewer`）と未終端の子 C（blocked）、
    stub の reviewer が全 pass。同じ DB の file で dispatcher を 2 回作り直し、P の reviewer の `WorkerStarted` が 1 件のまま・idle・
    snapshot の M7 に C が出ることを確かめる。C に答えて done にすると、P は reviewer run を足さずに `done`
    （遷移は dispatch・worker_done・review_pass）。
  - `parent_review_wait_plan_reads_the_plan_again_after_a_restart`: Plan kind の P で再起動を挟み、C の done の後に計画の子 a・b・c が
    作られ、reviewer run は 1 件、`review_fail` が無い。
  - `task-ops` の `review_passed_pending_completion_is_the_last_all_pass_verdicts_without_a_later_run`: 導出の単体試験。
- 既存の試験で検出できなかった理由: 子待ちの試験（`review.rs` の `non_aggregate_parent_stays_reviewing_until_children_finish_then_completes`
  など）は dispatcher を作り直さず、メモリの map が残ったまま判定していた。
- 検出の確認: `recover_reviews` の子待ちの除外を一時的に外すと、新しい 2 件の試験が落ちた（`parent_review_wait.rs` の
  reviewer run の数の assert）。確認の後に元に戻した。
- 待ちは出来事待ち（tick ごとに store を見る。上限の tick 数で打ち切る）で、CPU 負荷をかけない。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo nextest run -p task-dispatch -E 'test(/parent_review_wait/)'` → 2 passed
- `bash scripts/dev/test-affected.sh` → exit 1。repo health は `verdict=pass`（worsened=0・new=0）、repo_health_gate の試験は pass、
  web の `tsc -b` は pass。web の unit 試験は 108 file のうち 5 file が落ちた（752 passed）。5 件とも
  `browserType.launch: Executable doesn't exist at ~/.cache/ms-playwright/chromium_headless_shell-1243/…`（この host の
  Playwright の browser は `chromium_headless_shell-1248` だけ）で、host の環境が原因。この WU は `web/` と API の型を変えていない。
  script はこの段で止まり、nextest の段に進まないため、同じ crate の組で次の 2 つを手で走らせた。
- `cargo nextest run --workspace -E 'package(=celeris) | package(=celeris-campaign) | package(=celeris-mcp) | package(=celerisctl) | package(=llm-proxy) | package(=task-api) | package(=task-dispatch) | package(=task-ops) | package(=task-worker)'`
  （`test-affected.sh --list` の crate と同じ）→ exit 0、7242 passed、33 skipped
- `cargo test --doc --workspace` → exit 0
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0

## 未解決
- この host の Playwright の browser の版（1248）が web の要求（1243）と合わず、web の unit 試験の 5 file が落ちる。
  repo の不具合ではない。host で `pnpm exec playwright install chromium`（web/ で）を人が実行すれば解消する見込み（未確認）。

## 提案
- 無し。
