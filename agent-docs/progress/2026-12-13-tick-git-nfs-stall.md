---
title: tick の中の同期の git が NFS で止まると heartbeat・handoff・dispatch が止まるのを直す
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN, 01M9RN5S1F6MTQVJC0ST06BZV8]
status: done
updated: 2026-12-14
---
# tick の中の同期の git が NFS で止まると heartbeat・handoff・dispatch が止まるのを直す

完了日: 2026-12-14。配送の pass・書き込みの門・repo の probe（ADR D2〜D5）を child task 01M9RN5S1F6MTQVJC0ST06BZV8 が実装・修復し、提出時の HEAD の
`test-affected.sh`（基準 `git merge-base HEAD main`）は exit 0、6591 passed・0 failed。失敗の分類・owner の修正・撤去・検査は [offtick.md](2026-12-13-tick-git-nfs-stall/offtick.md)。

## 止まった git 呼び出しの呼び出し元
詳細と根拠は [trace.md](2026-12-13-tick-git-nfs-stall/trace.md)。

- 本番の log では、heartbeat が止まった間の tick は 201.8 s と 131.7 s。そのうち 176.0 s と 126.0 s が `dispatch_ready.workspaces.worktree_base`（`delivery::tick` はこの計時に含まれない）。
- 経路は `Dispatcher::tick` → `dispatch_ready` → `dispatch_one` → `task_workspaces_for` → `worktree_base`（`crates/task-dispatch/src/dispatcher/workspaces.rs:518-524`）→ `resolve_base`（`crates/task-worker/src/local_worktree.rs:388-415`）。tick の thread で同期に走り、git に時間の上限が無い。
- 観測した `merge-base --is-ancestor` は `local_worktree.rs:400-403` の形と一致する。第 1 が main の HEAD、第 2 が current release の sha。`delivery.rs` の候補は合わない。
- `stranded.rs:135` の `release_contains` も同じ command line になるが、spawn_blocking の上なので tick を塞がない。観測した process がどちらのものかは未確認。
- tick の中のほかの同期の git（dispatcher と配送）の一覧は trace.md の (d)。

## 方式（ADR）
[ADR 2026-12-13-tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md)（unit `adr`。コードは変えていない）。

- 原則: tick の thread は登録 repo に git を起こさない（D1）。この task で当てるのは配送の pass（D2〜D4）と worktree の base の解決（D5）。
- 配送の pass は tick の外の SingleFlight の blocking worker（D2）。読む git は Merging の取得より前に集め、0 成立／1 不成立／不明に分ける。不明は行を書かず
  MergeQueued のまま次の pass へ（D3）。Merging の後の merge の打ち切りは `[merge-timeout]` の Blocked で局所修復に回さない。
- 書き込みの門: 書き込みの段を持つ間は draining を書かず heartbeat だけ打つ。持たなければ門を閉じてから draining を書き、その後の pass は行を書かず
  merge・push もしない（D4）。handoff の遅れの上限は MERGE_TIMEOUT 600 s + 照合 20 s + PUSH_TIMEOUT 120 s。
- 本番で止まった `resolve_base` は、既存の worktree では marker を正本にし、初回の dispatch は repo ごとの probe（blocking worker）の答えを使う。答えが無い task は
  見送る（D5）。`task_ops::delivery::begin`・task-api・stranded.rs は変えない（D6）。
- 比べた案（持ち主の列・draining の instance を見る・上限の短縮・非同期 git）と退けた理由は ADR §3。試験の方針は §4 D7（接頭辞 `tick_git_stall_`・`delivery_git_unknown_`）。

## 変更
- `tick-git-stall trace: 止まった git 呼び出しの呼び出し元と tick の中の同期の git を記録する` — trace.md と進捗の「呼び出し元」節
- `tick-git-stall adr: git が返らなくても heartbeat・handoff・dispatch を止めない方式を ADR で決める` — ADR の新規作成と進捗の「方式」節
- `tick-git-stall claim: 配送の照合を Merging の取得の前へ移し、merge-base の打ち切り・起動失敗・128 を不明として行を書かない` — `delivery.rs` の ADR D3（`claim`・`ancestry`・`ff_merge` の `[merge-timeout]`）と試験 `delivery_git_unknown_*` 7 件。記録は [claim.md](2026-12-13-tick-git-nfs-stall/claim.md)
- `tick-git-stall claim: advance の MergeQueued の段を advance_merge_queued に分け、関数の行の増加を戻す` — repo-health の `size.responsibility-growth` への対応（挙動は同じ）

- `tick-git-stall claim: 元の候補検証 assert を保持して入れ子の結果を平坦化する` — 再提出の assert 削除 check を修正。test-affected は 995 passed、clippy・fmt とも exit 0（詳細は claim.md）。

## 未解決
- 同時刻に D だった別の `git merge-base` の呼び出し元、NFS で D の git が SIGKILL で終了するかは未確認（ADR §7）。
- `task_ops::changes::run` の SIGKILL の後の待ちに上限が無いので、書き込みの段の中で merge の git が D state のときは D4 の上限を超えうる（ADR D4・§7）。

- D3 の 1 時間後の notice と `is_dirty` の `None` の不明化は未実装（DB の変更が要る。ADR D3 の実装の注・§7）。D5 の残り（`resolve_base` の撤去ほか）は ADR §7 と offtick.md の 7 節。

## 提案
- trace (d) の残り（`ensure_blocking`・`integration.rs`・`worker_finish::repair_git`・`review_spawn::sync_onto_target` ほか）を、ADR D1 の原則で結果を使う単位ごとに
  blocking worker へ移す後続 task。
- `task_ops::delivery::begin` の打ち切りを `RefsUnresolvable`・`NoCommits` の skip にしない後続 task（ADR D6・§7）。
- `changes::run` の SIGKILL の後の待ちに上限を足し、返らない子を切り離す後続 task（ADR §7）。
- repo の置き場（NFS）と host の設定はこの task の範囲外。登録 repo の `.git` を local disk に置く案は別 task で検討する。

## 直す前の失敗
- unit repro は、人の replan-both の決定に従い配送 pass と D5（resolve_base）の両方を対象とした。
- commit 件名: `tick-git-stall repro: FIFO の git 停止中の heartbeat・handoff・dispatch を再現する`。
- `cargo nextest run -p celeris -E 'test(tick_git_stall_)'` → exit 100、3 failed。
  `heartbeat && handed_off && dispatched` が 3 件とも落ち、各観測は false。handoff の要求は DB に残り、gate 開放後の git 終了は確認できた。
- fake git は対象 repo の merge-base（resolve_base と配送）・rev-parse（resolve_base）を FIFO の read で止める。
  観測は各 3 秒・合計最大 9 秒（git の 20 秒の上限より短い）の出来事待ち。別 repo の WorkerStarted を dispatch の証拠にする。
- 不変条件は「git が返らない間も heartbeat・handoff・別 repo の dispatch が進む」。既存の試験は git 停止を作らず検出できない。
  本体の変更や seam は無い。詳細・対照確認・片付けは [repro.md](2026-12-13-tick-git-nfs-stall/repro.md)。

### repro の検査（提出時の HEAD。基準は $CELERIS_WU_BASE）
- `bash scripts/dev/test-affected.sh` → exit 100、998 tests run、995 passed、3 failed（追加の再現だけ）、2 skipped。repo health は exit 0、new=0・worsened=0。
- `cargo clippy --workspace --all-targets -- -D warnings`・`cargo fmt --all -- --check` → ともに exit 0。
- `sh scripts/dev/progress-index.sh --check`・`sh "$CELERIS_WU_SCOPE_PATHS"` → ともに exit 0。変更は進捗と試験の 4 file のみ。本体の差分はゼロ。
- gate の待ちを外す対照確認 → exit 0、3 passed。最終的な試験は gate を戻して exit 100。
- 記録 commit: `tick-git-stall repro: 再現の失敗と必須検査の結果を記録する`。
- repro unit の完了日: 2026-12-13。git を tick の外へ移す修正は後続 offtick unit が行う。

## offtick と修復の結果（2026-12-14）
- 旧leaf offtick の一括試験（2026-12-13）は exit 100、6339 passed・245 failed（task-dispatch 244・campaign 1）だった。これは途中の結果で合格ではない。
- child task が owner 別の unit（inherit・probe-events・dispatch-fixtures・base-contract・campaign-boundary・delivery-contract）で直した。分類は fixture 250 件・製品 5 件・
  campaign の停止点 1 件。ADR §11〜§14 に各 unit の設計がある。
- closeout の検査（提出時の HEAD と同じコード。その後の commit は agent-docs だけ）:
  - `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → exit 0。対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker。
    repo-health pass（new 0・worsened 0）、nextest 6591 passed・0 failed・32 skipped、doc test 失敗 0。旧 256 件は全て今の一覧にあり ignored 0。
  - web（`--list` の対象外だが明示で実行）: `tsc -b` → exit 0、`vitest run && node --test server/*.test.mjs` → exit 0（777 passed、110 passed）。
  - `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- repro の red（上の「直す前の失敗」の commit と exit 100）は変えていない。今回の green とは別の記録である。

## 本番への移行
DB・config の変更は無い（migration・config の欄の追加や削除は無い）。昇格は人が GUI の「リリース」画面から行う。昇格の後に運用者が確かめること:

1. slow tick: `journalctl --user -u 'celeris@*' --since '<昇格時刻>' | grep 'slow tick'` で、tick の内訳に `dispatch_ready.workspaces.worktree_base` が出ないこと
   （この段は消した）。NFS が遅いときも tick が数十秒〜分の単位にならないこと。
2. heartbeat の遅れ: `sqlite3 <本番 DB> "select id, role, heartbeat_at, handoff_requested_at from daemon_instances order by heartbeat_at desc limit 3"` を
   数回読み、active の `heartbeat_at` が tick の間隔で進むこと。load が高い・git が D state のときも止まらないこと。
3. handoff: 次の promote で `promote.sh` が 60 秒以内に handoff すること。配送の merge の書き込みの段の間は handoff が最長およそ 740 秒（MERGE_TIMEOUT 600 s +
   照合 20 s + PUSH_TIMEOUT 120 s）遅れ、log に `handoff deferred: delivery write stage held`（warn）が出る。このときは heartbeat が進み `role=active` のままなので、
   merge が終わるのを待ってから promote をやり直す（heartbeat が止まった障害とは区別できる）。
4. repo_facts_pending: probe の答えが出るまで dispatch は見送られ、`repo_facts_pending; not dispatching yet` が debug で出る。debug の log を有効にしたときだけ見える。
   同じ task の見送りが数分を超えて続くなら、その repo の git（`ps -eo pid,stat,etime,wchan:24,args | grep '[g]it '`）が D state でないかを見る。
5. pass の警告: 配送の pass が MERGE_TIMEOUT（600 s）を超えて走ると `delivery pass still running`（warn、`running_secs`）が出る。出たら同じ ps で
   `merge --ff-only`・`merge-base` などの git が D state でないかを見る。git が答えを返さない（打ち切り・起動失敗・128）配送の行は MergeQueued のまま残り、
   warn の log だけが出る（1 時間後の受信箱の notice は未実装。未解決を参照）。
