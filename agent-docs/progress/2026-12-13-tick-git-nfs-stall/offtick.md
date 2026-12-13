---
title: tick-git-stall offtick — 配送 pass と handoff の排他、repo probe
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN]
status: running
updated: 2026-12-13
---
# offtick: 配送 pass と handoff の排他、repo probe

本体の実装と対象の再現試験は完了。影響範囲の試験に不合格があり、WU は未完了。基準は `$CELERIS_WU_BASE`。以下の checkpoint の記録は前回提出時点の履歴。

## 実装前 brief
1. 根本原因: tick が登録 repo の git を同期に待ち、heartbeat・handoff・dispatch が止まる。
2. owner: `daemon::tick_loop`、`delivery`、`instance::Supervisor`、`dispatcher::workspaces`。
3. 再利用: `SingleFlight`、`spawn_blocking`、配送 CAS、workspace marker。
4. 採用: ADR D2〜D5 の worker・書き込み gate・repo probe。D6 の `delivery::begin` は変更しない。
5. 追加状態: process 内の gate と、git から導く probe の答え。fallback・port は追加しない。
6. 撤去: 同期の配送 pass と、既存 worktree の base の git 再解決。
7. 不変条件: 単一の active、配送・release の判定、DB を正本とすること、events の追記専用。既存 assert は保持する。

## 配送 pass の変更
- `daemon/tick_loop.rs`: `delivery::tick` の同期呼び出しを削除し、`spawn_pass` を呼ぶ。
- `delivery.rs`: SingleFlight の guard を持つ blocking pass。MergeQueued の claim の後に gate を取得し、Merging CAS〜merge/push/保存/準備起動を同じ guard で守る。push 再試行、他の状態の保存にも gate を配置。
- `delivery_writes.rs`: std の mutex 1 つで closed と writing の印を保持。書き込み段の長さも記録する。
- `instance.rs`: `step` の入力で gate を受け、書き込み中は heartbeat の後 Stay。閉じてから draining を保存し、要求元の再検査で保存しなかったら再び開く。
- `single_flight.rs`: stranded_sweep の SingleFlight をそのまま移動。delivery → daemon の新しい循環を避け、既存の sweep と同じ実装を使う。
- 新しい `tick_git_stall_handoff_*` 単体試験: gate の開閉、書き込み段を保持したまま Supervisor の heartbeat が進むこと、閉じた後の配送行・event・git の不変。

## 前回 checkpoint の途中検査
- `cargo check -p celeris --tests`: exit 0（最初の gate 配線時点。以後の追加試験・SingleFlight 移動の後は未確認）。
- `cargo fmt --all`: 実行。最終 `--check` は未実施。
- `cargo nextest run -p celeris --lib -E 'test(tick_git_stall_handoff_)'`: exit 0、3 passed。後続の guard 範囲整理前。

## 前回 checkpoint の残件（今回実装済み）
- D5 の repo probe と marker 正本の経路は未実装。既存 repro の worktree_base 2 件は未解消。
- 配送の gate 範囲を再点検する。Preparing の JSON 読みと Ready/Blocked の再配送 ref 読みは guard の前へ移動済み。auto_resolve は git の変更を含むため段全体を守るが、limit_request のような読みだけの枝はなお整理・確認が必要。
- gate を開いたまま開始し読みの途中で handoff が成立する実経路の回帰試験、および fake merge を止めた書き込み段の試験を補う。
- 全 `tick_git_stall_*`、配送既存試験、test-affected・clippy・fmt、scope を最終 HEAD で実行する。
- D5 に伴う配送 merge 後の probe cache の破棄を接続する。

## 提案
なし。範囲・方式は既存 ADR と人の決定に従う。

## checkpoint の検査と commit
以下は checkpoint 提出時の HEAD と同じコードで実行（最後の同期以降。基準 `$CELERIS_WU_BASE`）。
- `cargo nextest run -p celeris --lib -E 'test(delivery::) | test(instance::) | test(tick_git_stall_handoff_) | test(stranded_sweep_)'`: exit 0、94 passed、456 skipped。
- `cargo fmt --all -- --check`: exit 0。
- `git diff --check`: exit 0。
- `sh scripts/dev/progress-index.sh --check`: exit 0、ok。
- `sh "$CELERIS_WU_SCOPE_PATHS"`: exit 0。変更は celeris の配送・instance・SingleFlight と task 進捗。task-api・stranded.rs は未変更。
- `test-affected.sh` と workspace clippy は未実施。D5 が未実装なので、この checkpoint では受け入れ完了を申告しない。
- commit 件名: `tick-git-stall offtick: checkpoint delivery worker and handoff write gate`。

## 前回の check の不合格への対応（2026-12-13、継続 run）
- 最初に同じ `cargo nextest run -p celeris -E 'test(tick_git_stall_) or test(delivery_git_unknown_)'` を実行。exit 100、13 件中 11 passed・2 failed。
  失敗は worktree base の停止 2 件。D5 が未実装で、配送だけ tick の外へ出していたことが原因。
- D5 の probe・marker 正本・merge 後の cache 破棄を追加後、同じコマンドは exit 0、13 passed。追加の handoff 試験前の途中検査。
- 前回の size.responsibility-growth は `advance_guarded` と `tick_loop` の責務増大。終端配送の修復・通知を `advance_terminal`、
  heartbeat と listener の切り替えを `supervise_role` に分離した。dispatcher の base 解決の責務は `repo_facts` に集約した。

## D5 の変更と試験の契約
- `repo_facts::{RepoFacts,Flight}`: repo の path ごとに 1 probe。未知の結果は共有 workspace にしない。merge 後に世代を進め、実行中だった旧 probe の答えも捨てる。
- `dispatcher::workspaces`: 既存の source・dir に一致する marker の branch/base を復元。初回は probe の結果を読む。
- `dispatch_one`: probe が未完了なら `repo_facts_pending` と記録して見送る。統合の開始より前に確認し、「未知」を「repo なし」にしない。
- `local_worktree::{probe_base,git_within}`: base の選択規則を 1 本に保ち、読みの timeout・起動失敗を未知にする。上限なしの `Command::output` は撤去。
- 既存試験の初回 dispatch の前に、probe 完了の出来事待ちを入れる。元の dispatch 数・branch・base の assertion は保持。
  docs reconciliation の plan file を消すと branch を再計算する assertion だけは、D5 の marker 正本への契約変更に合わせて、同じ branch を保つ assertion に変更。
- `handoff_pass_tests`: fake git を FIFO で止め、実際の配送 pass と Supervisor を並行させる。書き込み段の間の heartbeat と drain 保留、
  読みの間に draining となった後の配送行・events・git の不変を検査。既存の gate 単体試験では実 pass の guard 配置を検出できないため追加。
- `tick_git_stall_repo_invalidation_rejects_an_inflight_answer`: 旧世代の probe の結果を破棄し、完了前には枠を再利用しないことを確認。
- `tick_git_stall_base_probe_unknown_main_never_falls_back_to_head`: main の IO error で HEAD を選ばないことを確認。既存 base 試験は既知の成否だけを扱うため追加。

- `resolve_dispatch_workspace`: task root を SQLite に固定した後、marker と probe を再確認する。preflight 時点の root の計画をそのまま使わない。
- `tick_git_stall_probe_plan_uses_the_root_selected_when_dispatch_pins`: preflight 後に root を変更し、固定後の root にだけ worktree ができることを検査。既存試験は preflight と固定の間の変更を扱わないため追加。
- `Supervisor::step`: draining 保存の失敗時も gate を再び開く。保存の失敗だけで active process の配送を恒久停止しない。

## 今回の検査（提出時の HEAD と同じコード、最後の同期以降）
- 指定 check `cargo nextest run -p celeris -E 'test(tick_git_stall_) or test(delivery_git_unknown_)'`: exit 0、15 passed。ログ `required-repro-final.log`。
- focused の `tick_git_stall_*`・`delivery_git_unknown_*`・委譲された子 worktree の試験: exit 0、19 passed。ログ `final-focused.log`。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。ログ `clippy-final.log`。
- `cargo fmt --all -- --check`: exit 0。ログ `fmt-final.log`。
- `git diff --exit-code "$CELERIS_WU_BASE" -- crates/celeris/tests/support/tick_git_stall.rs`: exit 0（repro の元ファイルの差分ゼロ）。
- `git diff --check`・`sh scripts/dev/progress-index.sh --check`・`sh "$CELERIS_WU_SCOPE_PATHS"`: exit 0。task-api と task-ops/stranded.rs は未変更。
- repo-health: exit 0、new=0・worsened=0、size.responsibility-growth と deps を含め required rule が pass。
- `bash scripts/dev/test-affected.sh`: exit 100。6,584 件中 6,339 passed・245 failed・32 skipped、593.041 秒（nextest 部分）。内訳は task-dispatch 244 件、campaign 1 件。ログ `test-affected-authorized.log`、重複を除いた一覧 `affected-failures.txt`。sandbox 内では host 共通の検査枠への書き込みで exit 2 となったため、同じコマンドを権限付きで再実行した。
- control-ts と web の依存が不足していた。offline install の不足を確認後、frozen-lockfile install で取得。lockfile の差分はなく、試験では外部ネットワークを使わない。

## 今回の未解決
- 影響範囲の一括試験で、task-dispatch の初回 tick の即時 dispatch を前提とする試験が多数不合格。例: `cos_capacity::cos_run_bypasses_max_concurrency_but_leaves_do_not` は期待 1 に対し 0。
  全 244 件の原因分類は未完了。代表例では初回 probe が未完了だった。`wait_for_repo_facts` を使った fixture の準備を、今回直した workspace 関連以外にも適用する必要がある。assert を削除・弱化せず、対象の条件を検査する前に probe 完了を待つ。
- campaign の `recovery_notice_after_wait_stall_repro` が不合格。`crates/campaign/tests/dagbench_process.rs` の shim は `worker_finish` の
  `work_unit_checkpoint_site` / `record_run_write_sets` → `task_workspaces_for` が毎回呼んでいた `rev-parse --git-dir` を停止点に使っている。
  marker 正本への変更でこの同期 git が消え、control 1 が正常終了するため shim が発火しない。同期 git を戻さず、同じ「wait 行の保存後・run 行の終了前」の停止条件を保つ試験へ直す必要がある。
  この run では campaign の試験を変更していない。`halt_after_wu_transition` は既存の task-dispatch 単体試験用 hook であり、integration binary からは現状利用できない。
- 一括検査が合格していないため完了を申告しない。web 型検査・unit は script の Rust 試験より後にあり、今回の最終実行では未到達。
- NFS の D state の子を SIGKILL しても回収できない場合、probe の枠は占有したままにし、新しい子を増やさない。tick は待たない。
  配送の書き込み中に D state となった場合の handoff 遅延は既存 ADR §7 の制約であり、この WU では host の設定を変えない。

## 今回の checkpoint
- 完了日は未記入（WU は未完了）。受け入れ条件 0〜3 の対象検査は合格、条件 4 は不合格。
- commit 件名: `tick-git-stall offtick: implement repo probes and record remaining fixture failures`。
- 次の作業: 失敗一覧を分類し、同期 git を戻さず fixture と campaign の停止点を修正する。その後、指定 check・test-affected・clippy・fmt を再実行する。

## 再実行の診断（run 01M9RM1XJXRF2PBAVSAGYWCZV8）

完了は申告せず、範囲 check と承認済み D5 の不整合を `yield.plan_issue` として返す。本 run は本体・試験を変更していない。

- 提出時の HEAD で、依頼にある範囲 check を同じ cwd から実行し exit 1。基準は `$CELERIS_WU_BASE`（設定されている `CELERIS_WU_SCOPE_PATHS` を優先）。
- 拒否された path は `crates/task-dispatch/src/dispatcher.rs`、`crates/task-dispatch/src/lib.rs`、`crates/task-dispatch/src/phase_timing.rs`、`crates/task-dispatch/src/repo_facts.rs`、`crates/task-worker/src/local_worktree.rs`、`crates/task-worker/src/local_worktree/tests.rs`。
- ADR D5・§8 は local_worktree の base 解決と上限なし git の撤去を要求している。owner 地図の「tick 外の repo base 解決」も repo_facts と local_worktree を owner としている。
  dispatcher.rs/lib.rs は probe の保持・公開の配線、phase_timing.rs は撤去した同期段の計時の削除、local_worktree/tests.rs は未知の結果で誤った base を選ばない試験。
  現在の check は `crates/task-dispatch/src/dispatcher/` だけを許し、上記 owner の変更を拒む。コードを許可された別 owner に移す対応はしない。
- 提案: 計画の範囲 check に上記 6 path を明示して追加し、D5 の実装・検証を許可する。check 自体はこの run では変更していない。
- 前回の test-affected の提示ログは exit 100、`wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint` の `worker started: Elapsed(())`。
  `dispatch_continuation` は 1 回の tick 後に worker の通知だけを待つ構造であり、非同期 probe の完了待ちと次の tick が不足する可能性がある。原因の確定・修復・再試験は未実施。
- 計画の問題を申告して停止する指示に従い、test-affected・clippy・fmt は本 run では再実行していない。以前の合格を今回の検査結果とはしない。
- 記録 commit 件名: `tick-git-stall offtick: report D5 scope check mismatch`。
