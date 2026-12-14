---
title: tick-git-stall offtick — 配送 pass と handoff の排他、repo probe（集約）
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN, 01M9RN5S1F6MTQVJC0ST06BZV8]
status: done
updated: 2026-12-14
---
# offtick: 配送 pass と handoff の排他、repo probe（集約）

完了日: 2026-12-14（child task 01M9RN5S1F6MTQVJC0ST06BZV8 の closeout で集約）。基準は `git merge-base HEAD main`（各 WU の中では `$CELERIS_WU_BASE`）。

結論: 旧leaf offtick の実装（ADR D2〜D5）を child task が引き継ぎ、旧leaf の一括試験で落ちていた task-dispatch 244 件・campaign 1 件と途中で増えた 11 件（計 256 件）を owner ごとに直した。closeout の `test-affected.sh` は exit 0、6591 passed・0 failed・32 skipped。旧 256 件は全て今の試験一覧にあり ignored でない。

## 1. 守る不変条件と、既存の試験で検出できなかった理由

- tick の thread は配送と worktree の base の解決で登録 repo に git を起こさない。git が返らない間も heartbeat・handoff・別 repo の dispatch が進む。
  既存の試験は速い local の git だけを使い、git を止めなかった（repro の 3 件で検出）。
- 配送の判定は 0 成立／1 不成立／不明 の 3 値で、不明は行を書かない。exit 1 は従来の `[merge-base]` の Blocked と局所修復のまま。0/1 の配送・release の判定（`on_main`・差し戻し・blocked）は変えない。
- 書き込みの段を持つ間は draining を書かず heartbeat だけ打つ。門を閉じた後の旧 process は行・events・git を変えない（`lease-single-holder`）。
- probe の答えが無い・不明な task は dispatch・回収を見送る。誤った base（HEAD）や共有の workspace に倒さない。既存の worktree は marker が正本。
- 状態の正本は SQLite（門・probe の答えは process 内の導出値）。events は追記専用。DB・config は変えない。
- 既存の fixture は「1 回の tick で同期の git が終わり、すぐ worker が起動する」を暗黙に前提にしていた。非同期 probe ではこの前提が崩れ、値の assert に届く前に落ちた。

## 2. 失敗の分類と owner の修正

| 対象 | 件数 | 分類 | owner と修正 | 記録 |
|---|---|---|---|---|
| continuation の checkpoint（`wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint` ほか） | 8 | fixture | `wu_continuation_checkpoint.rs::Fixture::dispatch_continuation` が probe の完了の出来事を待ってから dispatch する。現在窓・回収後の窓・credential・replan の checkpoint と run 1 件の assert は保持 | [dispatch-fixtures](dispatch-fixtures.md) |
| tick 直後の routing・gate・run の検査、worktree の取得、同期の conversation | 242 | fixture | 共通の `hooks::tick_after_repo_facts`・`tests::local_worktree_for`・`run_extras_reading_lineage` が同じ出来事待ちで準備してから 1 回だけ tick する。tick の反復・retry・sleep・timeout の延長は無し | [dispatch-fixtures](dispatch-fixtures.md) |
| 回収で pending を結果の欠落と誤る（2）、祖先の Rust checkout の pending（3） | 5 | 製品 | `Dispatcher::cargo_target_fallback` の戻り値を `CargoTargetInput` にして判定の正本を 1 つにした。`reclaim_expired_leases`・`reconcile_parallel_tasks`・`take_over_handed_off_checks`・`dispatch_one` は pending なら見送る | ADR §12、[dispatch-fixtures](dispatch-fixtures.md) |
| campaign `recovery_notice_after_wait_stall_repro` | 1 | 試験の停止点が消えた（D5 で撤去した `rev-parse --git-dir` を shim が捕まえていた） | `dagbench_process.rs` の control 1 の process に SQLite の update hook を置き、wait 行の保存（tx 1）の後・run の終了（tx 2）の前で止める。同期の git は戻していない。直す前の規則に戻す変異で元の不具合を同じ assert で検出 | ADR §14、[campaign-boundary](campaign-boundary.md) |
| fixture の sleep poll（`wait_for_repo_facts`） | — | 試験の待ち方 | `repo_facts::Flight::drop` が枠を解放した後に完了の連番を進めて通知し、待つ側は Condvar で待つ | ADR §11、[probe-events](probe-events.md) |
| base の probe が読めない ref を「不在」と誤る | — | 製品（base-contract で発見） | `local_worktree::probe_ref` が `show-ref --exists` の exit 2 のときだけ不在とする | ADR §13、[base-contract](base-contract.md) |
| `spawn_pass` の単一 pass を実経路で見る試験が無い、handoff 試験の sleep poll | — | 試験の不足 | `spawn_pass` が `JoinHandle` を返し、新しい試験が 2 本目の pass を拒むことを確かめる。fake git は FIFO の出来事で待つ | [delivery-contract](delivery-contract.md) |

件数は旧 244 件＋途中で増えた 11 件（計 255 件、fixture 250・製品 5）と campaign 1 件。一覧と各試験の症状は dispatch-fixtures の run の成果物 `failure-classification.json` にある。症状（unwrap 97 件、worker 待ち 14 件など）だけで同じ原因と決めず、owner ごとに確かめた。

## 3. 撤去した経路

- tick loop から `delivery::tick` を同期で呼ぶ経路（`spawn_pass` に置き換え）。`SingleFlight` は `stranded_sweep` から `single_flight` へ移し、同じ実装を使う。
- 既存の worktree に対して `task_workspaces_for` が毎回 `is_git_repo`・`resolve_base` を呼ぶ経路（marker が正本）。
- `local_worktree` の上限なしの `Command::output()`（`git_within` に置き換え。probe 30 s、`git()` 300 s）。
- `rereview_before_merge` の「ref を読めない失敗は merge_reviewed に任せる」分岐（claim）。
- fixture の 2 ms の sleep poll（`wait_for_repo_facts`、`handoff_pass_tests`）、continuation の 1 tick 即時起動の仮定、試験専用の `local_worktree_for` の本体側の口。
- campaign の `write_git_shim`・role `git_probe`・env `DAGBENCH_GIT_PROBE_DB`。
- 撤去していないもの（ADR §7・§8）: `is_dirty` の `None` を Blocked にする分岐、`resolve_base`（本番の呼び出し元は無い）。

## 4. D5 の範囲

child task の計画は、D5 の実装に要る次の 6 path を expected_write_paths に明記して承認し、子の計画の scope check にも含めた。旧leaf の scope check が拒んだのはこの 6 path である（ADR §9）。

- `crates/task-dispatch/src/dispatcher.rs`
- `crates/task-dispatch/src/lib.rs`
- `crates/task-dispatch/src/phase_timing.rs`
- `crates/task-dispatch/src/repo_facts.rs`
- `crates/task-worker/src/local_worktree.rs`
- `crates/task-worker/src/local_worktree/tests.rs`

D6 の `task_ops::delivery::begin`、task-api、`task-ops/src/stranded.rs`、DB・config は変えていない（`git diff --stat $(git merge-base HEAD main) HEAD -- crates/task-api crates/task-ops/src/stranded.rs crates/task-ops/src/delivery.rs crates/task-core/migrations` が空）。

## 5. 直す前の失敗（red）と今回の結果（green）の区別

- red（repro、変更しない）: commit `tick-git-stall repro: FIFO の git 停止中の heartbeat・handoff・dispatch を再現する` で `cargo nextest run -p celeris -E 'test(tick_git_stall_)'` → exit 100、3 failed。詳細は [repro.md](repro.md)。
- 途中の結果（合格ではない）: 旧leaf の `test-affected.sh` → exit 100、6584 件中 6339 passed・245 failed（task-dispatch 244・campaign 1）。dispatch-fixtures の途中の task-dispatch 全件は 238 → 27 → 9 failed。dispatch-fixtures と base-contract の `test-affected.sh` は campaign の 1 件で exit 100。
- green（closeout、下の 6 節）: 同じ repro の 3 件を含む 6591 件が全て成功。

## 6. closeout の検査（提出時の HEAD と同じコード）

コードの最後の commit は `integrate wu/delivery-contract (phase repair)`。その HEAD で下を実行し、その後の commit は agent-docs の 3 file（ADR・この記録・親の進捗）だけ。main の取り込み・rebase は無い。

- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（基準 `git merge-base HEAD main`。WU の基準 `$CELERIS_WU_BASE` では差分が無く対象 crate が 0 になるため外した）→ exit 0、858 秒。
  - 対象 crate（`--list`）: celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker。web は `--list` に無い。
  - repo-health: verdict pass、new 0・worsened 0。repo_health_gate: all checks passed。
  - nextest: 6591 tests run、6591 passed、0 failed、32 skipped（522.9 秒）。
  - doc test: 全 crate で失敗 0（task_core 3 passed、他は 0 件か ignored 1 件）。
  - 末尾の `rm: cannot remove …/own-eval: Permission denied` は scratch の片付けの警告で exit に影響しない。
- 旧 256 件の照合: `cargo nextest list -p task-dispatch -p celeris-campaign --message-format json` → exit 0。`failure-classification.json` の 255 件と campaign の 1 件が全て一覧にあり、ignored 0。上の実行で失敗 0 なので全て成功した。
- web（`--list` の対象外だが受け入れ条件により明示で実行。依存は `corepack pnpm@12.6.0 install --offline --frozen-lockfile` → exit 0）:
  - `tsc -b` → exit 0。
  - `vitest run && node --test server/*.test.mjs` → exit 0。vitest 108 files・777 passed、node --test 110 passed・0 failed・0 skipped。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（90 秒）。
- `cargo fmt --all -- --check` → exit 0。
- 全体の nextest・一括の doc test の直接実行・browser/userns・release/verify/promote・本番の操作はしていない。

## 7. 未解決（後続へ渡す）

- D3 の 1 時間後の notice（`Delivery` に `updated_at` が要り DB の変更）と `is_dirty` の `None` の不明化（[claim.md](claim.md)）。
- `resolve_base` の撤去、`RepoFacts::base_for` の stat 失敗、読めない `.git` の扱い、上限つき起動の統合（[base-contract](base-contract.md) の提案 1〜4）。
- merge の後の世代破棄を配送から dispatcher まで通して見る integration 試験（[delivery-contract](delivery-contract.md) の未解決 1）。
- `changes::run` の SIGKILL の後の待ちに上限が無い点、trace (d) の残りの同期 git（ADR §7）。
