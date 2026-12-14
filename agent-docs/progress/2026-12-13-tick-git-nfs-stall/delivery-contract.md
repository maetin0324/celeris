---
title: tick-git-stall delivery-contract — SingleFlight・書き込みの門・配送判定の確認
tasks: [01M9RN5S1F6MTQVJC0ST06BZV8]
status: done
updated: 2026-12-14
---
# delivery-contract: SingleFlight・書き込みの門・配送判定の確認

完了日: 2026-12-14。基準は `$CELERIS_WU_BASE`（統合後は `git merge-base HEAD main`）。

## 実装前 brief
1. 根本原因: なし（本体の不具合は見つからなかった）。確かめる対象は、旧 offtick が入れた D2・D4 の配線。tick loop の入口 `spawn_pass` を通る試験が無く、2 本目の pass を拒むことと、pass の後に枠を返すことを確かめていなかった。handoff の試験は fake git を 2 ms の sleep の poll で待っていた。
2. 責務 owner: `crates/celeris/src/delivery.rs`（`spawn_pass`）、`single_flight.rs`、`delivery_writes.rs`、`instance.rs`（`Supervisor::step`）。
3. 再利用: 既存の `SingleFlight`、`FakeGit`（`delivery/git_unknown_tests.rs`）、`queued` fixture、`handoff_pass_tests.rs`。
4. 選択肢: (a) 枠を `try_begin` の poll で待つ。(b) `spawn_pass` が `spawn_blocking` の handle を返し、試験はそれを await する。(b) を採った。sleep の poll が要らず、tick loop の呼び出しは handle を捨てるだけで挙動が変わらない。
5. 新しい状態・分岐・fallback・port: なし。`spawn_pass` の戻り値を `()` から `Option<JoinHandle<()>>`（枠が埋まっていれば `None`）に変えただけ。
6. 撤去対象: `handoff_pass_tests.rs` の `while !fake.was_hit() { sleep(2ms) }` の poll。`FakeGit::wait_hit` の FIFO の出来事待ちに置き換えた。
7. 不変条件: 配送の pass は同時に 1 本だけ走り、pass が返れば枠を返す（D2）。読みの段は行を書かない。書き込みの段の間は draining を書かず heartbeat だけ進む。読みの途中で draining になった後は行・events・git を変えない（D4、`lease-single-holder`）。0/1 の判定（ff・再 review・`[merge-base]`）と、不明と exit 1 の区別は変えない（D3）。

## 項目ごとの確認
| 項目 | 確かめた試験・根拠 | 結果 |
|---|---|---|
| SingleFlight の再利用と `spawn_pass` | 新規 `tick_git_stall_spawn_pass_admits_one_pass_per_flight_while_git_blocks`。tokio の runtime の上で実際の `spawn_pass` を呼び、fake git で `merge-base` を止めた間の 2 回目が `None` を返すこと、読みの段で行が変わらないこと、gate を開けた後の判定が従来どおり（候補の無い production の行は再 review、main は動かない）であること、pass の後の 3 回目が枠を取れることを確かめる | pass |
| 変異で検出力を確認 | `SingleFlight::try_begin` の既存枠の判定を外す変異を当てると、新規の試験だけが `a second pass must not start while the first holds the flight` で落ちた（65 件中 64 pass・1 fail）。既存の delivery の試験は `advance_guarded`・`tick_with` を直接呼び、`spawn_pass` を通らないので検出できない。変異は戻した | 検出できた |
| 門の guard の範囲 | `delivery.rs` を読んで確かめた。行・events・統合・コメント・notice・`start_prepare` を書く箇所は全て `try_enter` の guard の中にある（MergeQueued の dirty の Blocked、Reviewing・Merging・Preparing の保存、`advance_merge_queued` の Merging CAS〜最後の保存・push・`start_prepare`、`maybe_retry_push`、`advance_terminal` の再配送・局所修復・auto_resolve・通知、`close_promoted_prepare_failure`）。D3 の読み（`claim`）は guard の外 | 不足なし |
| 読みの途中で handoff が成立した後に書かない | 既存 `tick_git_stall_handoff_reading_pass_cannot_write_after_draining`（実際の pass と Supervisor）、`tick_git_stall_handoff_closed_pass_preserves_delivery_and_git` | pass |
| 書き込み中の heartbeat と drain の保留 | 既存 `tick_git_stall_handoff_waits_for_the_write_stage_then_drains`（`merge --ff-only` を止める） | pass |
| merge 後の repo probe の世代破棄の配線 | コードで確かめた: tick loop が `dispatcher.repo_facts()`（dispatcher と同じ `Arc`）を `spawn_pass` に渡し、`advance_merge_queued` が ff の成否によらず `invalidate(repo)` を呼ぶ。世代を進めた後に実行中の probe の答えを捨てることは task-dispatch の `tick_git_stall_repo_invalidation_rejects_an_inflight_answer` が確かめる | 配線をコードで確認。実経路の試験は無い（未解決 1） |
| 不明と exit 1 の分離、claim | 既存 `delivery_git_unknown_*` 7 件（不明は行を書かない、exit 1 は `[merge-base]` の Blocked と局所修復） | pass。assert は変えていない |
| 実経路の daemon | repro の `tick_git_stall_delivery_read_allows_heartbeat_handoff_and_dispatch`（本物の daemon の tick loop の `spawn_pass`） | pass（test-affected に含まれる）。repro の元の file は変えていない |

## 変更
- `crates/celeris/src/delivery.rs`: `spawn_pass` が `spawn_blocking` の handle を返す（枠が埋まっていれば `None`）。tick loop の呼び出しは変えていない。
- `crates/celeris/src/delivery/git_unknown_tests.rs`: `FakeGit` に FIFO の `hits` と `wait_hit` を足した。上限は失敗したときにだけ使い、成否を経過時間で決めない。
- `crates/celeris/src/delivery/handoff_pass_tests.rs`: sleep の poll を `wait_hit` に置き換えた。新規の試験を 1 件足した。既存の assert は消していない。
- D6 の `delivery::begin`、task-api、`task-ops/src/stranded.rs`、DB・config、`crates/celeris/tests/support/tick_git_stall.rs` は変えていない。

commit:
- `delivery-contract: confirm spawn_pass single flight on the real path and wait for fake git by FIFO event`
- `delivery-contract: record contract checks`（この記録）

## 検査（提出時の HEAD で実行。最後の同期の後にコードは変えていない）
- `cargo nextest run -p celeris --lib -E 'test(tick_git_stall_) or test(delivery_git_unknown_) or test(/^delivery::/) or test(instance::)'` → exit 0、94 passed・459 skipped。
- `bash scripts/dev/test-affected.sh` → exit 0、426 秒。対象は celeris・celerisctl（`--list`）。repo-health は verdict=pass、new=0・worsened=0。nextest は 1004 件 run・1004 passed・2 skipped。web の型検査・unit はこの差分では対象外。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（84 秒）。
- `cargo fmt --all -- --check` → exit 0。
- 中間の結果: 新規の試験の最初の 2 回は fixture の選択の誤りで落ちた。1 回目は候補の無い行に Ready を期待し、実際は再 review だった。2 回目は候補のある行で、試験 process の同梱検査器が未設定のため `merge-base` に届かなかった。本体の不具合ではない。これらは完了時の合格とは別に扱う。
- campaign の既知の失敗は campaign-boundary unit が直した。この WU の test-affected は celeris・celerisctl だけが対象で、campaign は走らせていない。全体の結果は統合の後の検査で確かめる。

## 未解決
1. merge 後の probe の世代破棄を、配送の pass から dispatcher の答えまで通して見る試験は無い。`RepoFacts` は読みの API が crate の外に無く（`get`・`base_for` は `pub(crate)`）、試験のためだけに公開の口を足すのは規約 3 に反するので足していない。配線はコードで確かめ、意味は task-dispatch の試験が確かめる。key の一致は、配送側が repo 行の `Local.path` をそのまま使い、dispatcher 側が絶対 path ならそのまま（相対なら task root に join）使うことに依る。相対 path の repo 行で key が一致するかは未確認。
2. claim の記録の残り（`is_dirty` の `None` を Blocked にする分岐、1 時間後の notice）は、この WU では変えていない。notice には `Delivery` に `updated_at` が要り、DB を変えることになるので範囲外。

## 本番への移行
DB・config の変更なし。本番の操作はしていない。

## 提案
- 未解決 1 は、daemon を本物の tick loop で動かす integration 試験（merge の前後で同じ repo の新しい task の marker の base を比べる）で確かめる後続 task にする。
