---
title: 統合の repair の WU の run の完了処理（worker_finish::repair_git）の git を tick の外の worker へ移す（ADR tick-git-nfs-stall §22）
tasks: [01M9TKRZ53Q50CC1CQ03FV1N1Q]
status: done
updated: 2026-12-15
---
# 統合の repair の WU の run の完了処理（worker_finish::repair_git）の git を tick の外の worker へ移す（ADR tick-git-nfs-stall §22）

完了日: 2026-12-14

## 結論
- task 01M9T1CGCHWKGSQB93PNDQ4NAR の進捗の「提案」1 の (d)（trace (d) の表の #8）を扱った。#8 を今の main（基準 `git merge-base HEAD main`）で
  確かめ直し、下の表に「移した」「残した（理由）」を書いた。作業ツリーの読み（4 つの呼び元）は移し、打ち切りの巻き戻し（書き込み）は残した。
- 統合の repair の WU の run の完了処理を「読みの段」と「確定の段」に分けた。入口（`on_worker_finished`・`on_work_unit_checks_finished`）は store から
  仕事（`RepairJob`）を決め、答えが無ければ worker（`crate::repair_finish`、`ProcessTable` の欄 `repair_finish`）を起こして何も書かずに返る。worker は
  作業ツリーの事実（`RepairFacts`）を読んで答えを置いた後に、受けた完了を送り直す。送り直された完了の入口が今までと同じ判定で確定する（ADR §22）。
- 待つ間の状態の見せ方と daemon の再起動の扱いは ADR §22 に書いた（run は手元に残り task・WU は running、何も書かない、lease は延ばさない、
  再起動では読みを最初からやり直す）。
- 01M9R6N4KZH4 の提案 2（`task_ops::delivery::begin` の打ち切り）・提案 4（D3 の notice・`is_dirty`・D5 の残り）・提案 5（登録 repo の置き場・NFS・
  host の設定）には手を入れていない。本番の DB・config・systemd は変えていない。

## 表の #8 の確かめ直し（基準 `git merge-base HEAD main` の `crates/task-dispatch/src/dispatcher/worker_finish.rs` の行番号）
「単位」は git の結果を使う仕事のまとまり。「tick の段」は `Dispatcher::tick` の `steps.mark` の名前。

| # | 行（基準の時点） | git | 単位（tick の段） | 扱い | 理由・移した先 |
|---|---|---|---|---|---|
| 8a | `:315`（`on_worker_finished` の WU の検査の前の `integration_repair_result_trusted`、本体 `:181-232`） | `status --porcelain`・`symbolic-ref`・`rev-parse --git-path`×2・`merge-base --is-ancestor`×2（上限なし） | repair の WU の run の終わり（`drain_completions`） | 移した | 段 `RunEnd` の worker の答え（`RepairFinishRuns::trusted`）。答えが揃うまで入口は run を run の表に残して返る |
| 8b | `:551`（`finish_worker_result_with` の `integration_repair_result_trusted`。run の終わりから直接来る経路） | 8a と同じ | run の終わりの確定（`drain_completions`） | 移した | 8a と同じ答えを確定の段が取り出す（`RepairFinishRuns::take` → `RepairFacts::trusted`） |
| 8c | `:551`（WU の検査の後に `on_work_unit_checks_finished` から来る経路） | 8a と同じ | WU の検査の後の確定（`drain_completions` の `Completion::WorkUnitChecks`） | 移した | 段 `AfterChecks` の worker で読み直す（検査が作業ツリーに残したものも見る。今までと同じ）。検査の entry は外れるので worker を `ProcessTable` に持ち、`holds_task` を真に保つ |
| 8d | `:143-154`（`integration_repair_exhaustion` の「repair の前の commit のままか」の読み） | `rev-parse HEAD`・`symbolic-ref`・`rev-parse --git-path`×2・`status`（上限なし）と `is_dir` | 打ち切りの記録（`drain_completions`） | 移した | 8a〜8c と同じ答え（`RepairFacts::exhaustion`）。repair の前の commit のまま（clean・task の branch・rebase の途中でない）なら git を使わずに fallback。答えは書き込みの前に読んだもの（失敗の run は WU の commit をしない。信じられない結果は常に巻き戻しの側に行く） |
| 8e | `:9-49`・`:155`（`rollback_integration_repair`） | `symbolic-ref`・`status`・`reflog show`・`rev-parse --git-path`×2・`rebase --abort`・`reset --hard`・`rev-parse HEAD`・`status`（上限なし） | 打ち切りの巻き戻し（`drain_completions`） | 残した | 打ち切りは run の終わりの書き込みの transaction の中で決まる（他の unit の決定の止めが打ち切りを消す）。書く前に巻き戻すと止めた WU の作業ツリーを戻し、巻き戻した後・確定の前の daemon の入れ替えで孤児の回収が巻き戻した tree を「信じてよい結果」と読む。書いた後に回すには記録と遷移の延期とやり直しの設計が要る（ADR §22 の選択肢、「提案」1）。code は `crate::repair_finish` に移した（tick の thread で走るのは打ち切りが決まり、作業ツリーが動いた run だけ） |

## 変えた行
- `crates/task-dispatch/src/repair_finish.rs`（新規）: `repair_git`・`rollback_integration_repair`（`worker_finish.rs` から移した）、`RepairJob`、
  `RepairFacts`（`read`・`trusted`・`exhaustion`）、`Stage`（`RunEnd`・`AfterChecks`）、`RepairFinishRuns`（`needs_wait`・`ready`・`trusted`・`take`・
  `start`・`holds_task`・`holds_run`・`pending`。worker は std の thread、`still running` の log。確定が取り出さなかった答えは `pending` が
  worker の終わりを見た次の tick に外す）。inline の試験 `untaken_answer_is_dropped_after_the_resend_was_drained`。
- `crates/task-dispatch/src/dispatcher/worker_finish.rs`: `repair_git`・`rollback_integration_repair`・`integration_repair_result_trusted` を消した。
  `repair_wait`（store から仕事を決め、答えを待つなら `Some`）を足した。`on_worker_finished` は lease と WU を先に読み、repair の WU の答えが無ければ
  `Completion::Worker` を送り直す worker を起こして返る（`take_running_by_run_id` はその後）。WU の検査の前の判定は答えの `trusted`。
  `finish_worker_result_with` は答えを取り出して信頼と打ち切りに渡す。`integration_repair_exhaustion` は引数の答え（`Option<&RepairFacts>`）を使う。
- `crates/task-dispatch/src/dispatcher/work_units.rs`: `on_work_unit_checks_finished` は、`settle_health_row` の前に段 `AfterChecks` の答えを待ち、
  無ければ `Completion::WorkUnitChecks` を送り直す worker を起こして返る。
- `crates/task-dispatch/src/execution_coordination.rs`: `ProcessTable` の欄 `repair_finish` と `repair_finish()`、`holds_task` に読みの worker を足した。
  `offtick_pending`（§20・§21・§22 の pending の和）を足し、`dep_reads()` は試験だけに残した。`set_git_wait_here` が `repair_finish` にも写す。
  structure guard の field の一覧に `repair_finish` を足した。`ProcessTable::holds_run`（`checking` と `repair_finish` の和）を足し、`is_checking` は
  試験だけに残した。`ProcessTable::in_flight` に読みの run の数（`RepairFinishRuns::in_flight`）を足した（attempt 3）。
- `crates/task-dispatch/src/dispatcher/ownerless_runs.rs`（高 risk の path class `lease`）: `holds_run_in_hand` と `holds_run_or_check` が
  `is_checking` の代わりに `holds_run` を使う（2 行と doc）。
- `crates/task-dispatch/src/dispatcher.rs`: `report.offtick_pending` を `self.coord.offtick_pending()` にした（2 行 → 1 行）。
- `crates/task-dispatch/src/lib.rs`: `pub(crate) mod repair_finish;`。
- 試験: `dispatcher/tests/tick_git_stall_repair_finish.rs`（新規 3 件。3 件目は読みの間の `holds_run_or_check`・`holds_task_in_hand`・
  `finalise_from_result_json` も確かめる）、`dispatcher/tests/tick_git_stall_cleanup.rs` の `GitGate` に止めた git の印
  （`blocked.<pid>`）と `GitGate::blocked` を足した（出来事待ち）、`dispatcher/tests/target_sync.rs` の `integration_repair_exhaustion` の呼び出しに
  答えの引数（`None`。記録済みなので読まない）を足した。
- ADR: `agent-docs/adr/2026-12-13-tick-git-nfs-stall.md` に §22 を足した。

commit（件名）:
- `repair-finish-offtick repro: 統合の repair の WU の run の完了処理（結果の信頼の読み・検査の後の読み）が偽の git で返らない間も tick が返ることを確かめる試験（直す前は落ちる）`
- `repair-finish-offtick fix: 統合の repair の WU の run の完了処理の作業ツリーの読みを crate::repair_finish の worker へ移し、読みが揃ってから完了を確定する（巻き戻しは確定の段に残す）`
- `repair-finish-offtick fix: 完了処理の読みの worker を ProcessTable の欄に置き、入口の待ちの判断を RepairFinishRuns::needs_wait に寄せる（ExecutionCoordination の method と work_units.rs の行を増やさない）`
- `repair-finish-offtick record: ADR §22 と進捗を書く`
- `repair-finish-offtick fix: RepairFinishRuns の Default を derive にする（clippy derivable_impls。試験の既定のその場の読みは begin_tick の写しで決まる）`
- `repair-finish-offtick record: 提出時の HEAD の検査の結果を進捗に書く`
- `repair-finish-offtick repro: 検査の後の読みの間も run が手元にあり、result.json からもう一度確定しないことを確かめる（直す前は落ちる）`
- `repair-finish-offtick fix: 完了処理の読みの run を holds_run_or_check・holds_run_in_hand に数え（ProcessTable::holds_run）、確定が取り出さなかった答えを pending で外す（600 s の捨てを置き換える）`
- `repair-finish-offtick record: attempt 2（読みの間の run の手元・答えの外し方）を ADR §22 と進捗に書く`
- `repair-finish-offtick record: attempt 2 の提出時の HEAD の検査の結果を進捗に書く`
- `repair-finish-offtick repro: 検査の後の読みの間も in_flight に数えることを確かめる（直す前は落ちる）`
- `repair-finish-offtick fix: 完了処理の読みを手元に持つ run を ProcessTable::in_flight に数える（検査の後の読みの間に draining の daemon が exit しない）`
- `repair-finish-offtick record: attempt 3（drain の待ち・停止時の扱いの訂正）を ADR §22 と進捗に書く`

## 試験の結果
- 直す前の code（repro の commit の上で、fix の src を基準の版に戻して実行）: `cargo nextest run -p task-dispatch tick_git_stall_repair_finish` は
  3 件とも失敗（exit 100）。どれも `tick_until_blocked` の assert「tick は統合の repair の完了処理の git（結果の信頼の読み）の終わりを待たない」
  （観測の上限 5 s で見張りが gate を開けた）で落ちた（5.7 s・7.6 s・10.7 s）。
- 直した後: `cargo nextest run -p task-dispatch tick_git_stall integration_repair needed_before_hold_settle_race structure_guard execution_coordination`
  は 69 passed（新しい 3 件、`target_sync.rs` の `integration_repair_exhausted_*` 3 件、`needed_before_hold_settle_race.rs`、§17〜§21 の
  `tick_git_stall_*` を含む）。新しい 3 件を 3 回続けて実行して 3 回とも pass（1 回目の作成直後の実行は、観測の回数の上限が 500 回（約 5 s）で
  負荷の下の WU の起動に足りず落ちた。上限を 6000 回（約 60 s）にした。成否は回数に依らない）。
- repo health: `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)` は exit 0、delta が new・worsened の finding は 0 件。
  （最初の版は `ExecutionCoordination` の method 62（閾値 60）と `work_units.rs` の production_size 2001（閾値 2000）で exit 1。worker を `ProcessTable`
  の欄に移し、待ちの判断を `RepairFinishRuns::needs_wait` に寄せて直した。）
- 受け入れ条件の検査（test-affected・clippy・fmt）の結果は下の「提出時の HEAD の検査」。

## 本番への移行（昇格後に運用者が読むだけで確かめる手順）
DB・config・systemd の変更は無い。昇格の後に次を読む。
1. `slow tick` の log（`tick_loop.rs`。`?report` の `step_us`）: 段 `drain_completions` の時間に、統合の repair の WU の run の完了処理の作業ツリーの読み
   （`merge-base --is-ancestor` など）の時間が入らない。読みが遅い間（NFS の遅れ）は代わりに `integration repair finish read still running`
   （`task_id`・`run_id`・`running_secs`。600 s 未満は debug、以上は warn）が tick ごとに出る。読みを起こしたときは
   `integration repair finish read started off the tick`（debug）。
2. active の heartbeat の遅れ（`celeris_instances` の `heartbeat_at`、GUI の instance の表示）: 統合の repair の WU の run が終わった tick に、登録 repo の
   git が返らなくても heartbeat が遅れない。打ち切りで作業ツリーを巻き戻す run（`IntegrationRepairExhausted` の `rollback_to_sha` が入る run）だけは、
   巻き戻しの git の時間が今までどおり段 `drain_completions` に入る（残したもの）。
3. GUI・API: 統合の repair の WU の run は、run の process が終わった後も読みが揃うまで（ふつう 1 tick、検査のある run は検査の前後で 2 tick）
   task・WU とも `running` のまま見え、その後に今までと同じ遷移（WU の done・failed、打ち切りの review か人の確認）になる。

## 範囲の確認
- 01M9R6N4KZH4 の提案 2・4・5 の file（`task_ops::delivery`・D3 の notice・`is_dirty`・`repo_facts`・登録 repo・host の設定）は変えていない
  （`git diff $(git merge-base HEAD main) --stat` は `crates/task-dispatch` の 11 file と ADR・この進捗だけ）。
- 本番の DB・config・systemd は変えていない。

## 未解決事項
- 打ち切りの巻き戻し（表の 8e）は tick の thread に残っている。NFS で `reset --hard` などが返らなければ、その run の確定の tick は今までどおり止まる。
- `RunEnd` の読みの間は lease を延ばさない。run を長く使い切った repair の run の読みが lease の残り（`lease_grace` 程度）より長く止まると、lease の
  回収で run は InfraRequeue され、後で届いた答えは捨てられる（今までの「完了の処理の前に lease が切れた」run と同じ扱い）。
- 新しい 3 件の試験は adapter の run と worker の thread に順番を回すため、tick の間に 10 ms 眠る（成否は眠りの長さに依らず、止まった git の印で待つ）。

## 提案
1. 打ち切りの巻き戻しを tick の外へ移す設計（ADR §22 の選択肢の 3 つ目）: 確定の段は打ち切りの記録と task の遷移を「巻き戻し待ち」で延ばし、
   巻き戻しを worker で走らせ、答えで記録と遷移を書く。daemon の入れ替えをまたいでやり直せるよう、待ちを DB（WU の状態か events）に置く必要がある
   （高 risk の path class `worker-finish`・`events` の設計 review の対象）。
2. `repair_git`（上限なし）を §19 の `task_ops::changes::run`（上限つき・切り離し）に揃える。読みは worker の中なので tick は止まらないが、返らない git が
   worker と答えを抱え続ける。巻き戻しを残す間は、巻き戻しだけでも上限つきにすると tick の止まりに上限が付く。
3. §18・§20 の試験用の切替（`cfg(test)` の `wait_here`）と §21・§22 の `ExecutionCoordination::set_git_wait_here` の写しを 1 つにまとめる（§21 の提案と同じ）。
4. （attempt 4 で追加）`crates/celeris/tests/support/tick_git_stall.rs` の「daemon の起動から偽の git に届くまで」の待ち（上限 15 s の実時間）は、
   host の負荷で daemon の起動が遅いと落ちる（attempt 4 の 1 回目の test-affected で 3 件）。起動の出来事（例: instance の行の heartbeat・log の
   印）を待ってから偽の git の待ちを数える形にすると、負荷に依らず決まる（`agent-docs/guides/testing.md`）。別 task の案。

## 再提出（attempt 2）
1 回目の review は reviewer の基盤の失敗（`error_during_execution` ×3）で条件 2〜5 が判定されなかった。提出前に差分を読み直し、次の 2 点を直した。
- 検査の後の読み（`AfterChecks`）の間は検査の entry（`checking`）が外れ、run の単位の「手元にあるか」（`ownerless_runs::holds_run_or_check`・
  `Dispatcher::holds_run_in_hand`）が偽だった。毎 tick の手渡しの検査の引き継ぎ（`take_over_handed_off_checks`）や工程の lease の照合
  （`reconcile_parallel_tasks` の lease 切れ）が、読みの間の run を `finalise_from_result_json` でもう一度確定しにいけた（`lease-single-holder`）。
  `ProcessTable::holds_run`（`checking` と `repair_finish` の和）を足し、2 つの述語が使う。
- 確定が取り出さなかった答え（古い結果として捨てた run など）は、次の読みの `start` が 600 s を過ぎた物だけを捨てていたので、`holds_task` が真のまま
  残りえた。`RepairFinishRuns::pending`（各 tick の `drain_completions` の後）が、worker の終わりを見た次の tick に外す（600 s の捨ては消した）。
- 試験: 3 件目（`tick_git_stall_repair_finish_after_checks_read_blocks_without_stalling_tick`）に、検査の後の読みが止まった間の
  `holds_run_or_check`・`holds_task_in_hand` の assert と、`result.json`（done）を置いても `finalise_from_result_json` が `false` の assert を足した。
  inline の試験 `repair_finish::tests::untaken_answer_is_dropped_after_the_resend_was_drained` を足した。
- 直す前の code（repro の commit の上で、`repair_finish.rs`・`execution_coordination.rs`・`ownerless_runs.rs` を 1 つ前の commit の版に戻して実行）:
  `cargo nextest run -p task-dispatch tick_git_stall_repair_finish` は 3 件目が「検査の後の読みの間も run は手元にある」（`:196`）で落ちた（2 passed・
  1 failed）。その assert を外した版では「読みの間の run を result.json からもう一度確定しない」（`:208`）で落ちた。
- 直した後: `cargo nextest run -p task-dispatch tick_git_stall_repair_finish untaken_answer` は 4 passed。
  `cargo nextest run -p task-dispatch tick_git_stall integration_repair needed_before_hold_settle_race structure_guard execution_coordination ownerless
  orphan drain_hand_off hands_off repair_finish work_units` は 162 passed。
- ADR §22 の 5.・7.・「結果を待つ間の状態の見せ方」・試験の節に書き足した。

## 提出時の HEAD の検査（attempt 2。commit『repair-finish-offtick record: attempt 2（読みの間の run の手元・答えの外し方）を ADR §22 と進捗に書く』の時点。この節を直す commit は進捗だけ）
基準は `git merge-base HEAD main`（main は attempt 1 から動いていない。rebase なし）。
- `bash scripts/dev/test-affected.sh`: exit 0（745 s）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。nextest 4215 passed・
  11 skipped（490 s）、script bundle の SKIP 0 件。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。
- `cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)`: exit 0、verdict pass、finding 739 件はすべて existing（new 0・worsened 0）。
- `sh scripts/dev/progress-index.sh --check`: exit 0。

## 再提出（attempt 3）
2 回目の review も reviewer の基盤の失敗（`error_during_execution` ×3）で条件 2〜5 が判定されなかった（条件 0・1 は pass）。main は動いていない
（`git merge-base HEAD main` は main の先頭。rebase なし）。提出前に差分を読み直し、次を直した。
- draining の daemon は `in_flight == 0` で exit する（`crates/celeris/src/instance.rs` の drain の判定）。検査の後の読み（`AfterChecks`）の間は検査の entry が
  外れ、`Dispatcher::in_flight` が 0 になりえた。live handoff がこの間に来ると旧い daemon は読みの途中で exit し、次の daemon が孤児の回収で WU の検査を
  やり直す（直す前は検査の後の読みは `drain_completions` の中で終わっていたので起きなかった）。`ProcessTable::in_flight` に `RepairFinishRuns::in_flight`
  （`holds_run` が真の run の数）を足した。`RunEnd` の run は run の表と 2 重に数えるが、`in_flight` の使い手は drain の 0 の判定・dagbench の静止・log
  だけで、待つ側に倒れる。
- ADR §22 の「daemon の再起動」の SIGTERM の記述を直した: `interrupt_runs_on_shutdown` は error でない終端の `result.json` を書き終えた run の DB を
  触らず、次の daemon の孤児の回収に任せる（終わった repair の run はふつうこれ）。`interrupted: daemon shutdown` で戻すのは `result.json` が無い・error の
  run だけ。live handoff の記述に drain の待ちを書いた。
- 試験: `tick_git_stall_repair_finish_after_checks_read_blocks_without_stalling_tick` に、検査の後の読みが止まった間の `d.in_flight() > 0` の assert を
  足した（守る不変条件: 読みの間の run は drain の 0 に数えない。既存の引き継ぎの試験は repair の WU でなく読みの間が無いので検出できない）。inline の試験
  `untaken_answer_is_dropped_after_the_resend_was_drained` に `in_flight` の 1 → 0 を足した。
- 直す前の code（repro の commit の時点）: `cargo nextest run -p task-dispatch tick_git_stall_repair_finish_after_checks` は 1 failed（exit 100）。
  `tick_git_stall_repair_finish.rs:203` の「検査の後の読みの間は in_flight に数える（draining の daemon が読みの途中で exit しない）」で落ちた。
- 直した後: `cargo nextest run -p task-dispatch tick_git_stall integration_repair needed_before_hold_settle_race structure_guard execution_coordination
  ownerless orphan drain_hand_off hands_off repair_finish work_units untaken_answer` は 162 passed。

## 提出時の HEAD の検査（attempt 3。commit『repair-finish-offtick record: attempt 3（drain の待ち・停止時の扱いの訂正）を ADR §22 と進捗に書く』の時点。この節を直す commit は進捗だけ）
基準は `git merge-base HEAD main`（main は attempt 1 から動いていない。rebase なし）。
- `bash scripts/dev/test-affected.sh`: exit 0（754 s）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。nextest 4215 passed・
  11 skipped（479 s）、script bundle の SKIP 0 件。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。`cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)`: exit 0、verdict pass、finding 739 件はすべて existing（new 0・worsened 0）。
- `sh scripts/dev/progress-index.sh --check`: exit 0。

## 再提出（attempt 4。lead-session-open の昇格の後に人が開き直した run）
3 回目の review も reviewer の基盤の失敗（`error_during_execution` ×3。現役の Lead セッションの行が無い部署の reviewer run が resume で落ちる不具合）で
条件 2〜5 が判定されなかった（条件 0・1 は pass）。その不具合を直す task（lead-session-open）が main に入り、昇格された後に人がこの task を開き直した。
- main は lead-session-open の 8 commit だけ進んでいた。この branch を main の上に rebase した（衝突なし。lead-session-open が変えた file はこの差分の
  file と重ならない。`crates/task-dispatch/src/dispatcher/tests/mod.rs` の module の宣言の行は両方の行が残る）。基準は `git merge-base HEAD main`。
- code・試験・ADR §22 は attempt 3 から変えていない（この run の commit は進捗のこの節だけ）。表の #8 の扱い・変えた行・本番への移行の手順は上の節の
  とおり。
- 1 回目の `bash scripts/dev/test-affected.sh` は exit 100（1257 s）: nextest 4218 件中 4215 passed・3 failed。落ちたのは
  `celeris::instance_handoff` の `tick_git_stall::tick_git_stall_delivery_read_allows_heartbeat_handoff_and_dispatch`・
  `tick_git_stall_dispatch_sees_other_repo_while_one_repo_git_blocks`・`tick_git_stall_heartbeat_and_handoff_progress_while_worktree_base_git_blocks`
  の 3 件で、同じ時刻（試験の 636〜638 件目、host の load average 約 25）にどれも `crates/celeris/tests/support/tick_git_stall.rs:270` の
  「fake git did not reach the requested subcommand」（daemon の起動から偽の git に届くまでの待ちの上限 15 s）で落ちた。この 3 件はこの差分が変えて
  いない crate（`celeris`）の試験で、単独の `cargo nextest run -p celeris --test instance_handoff tick_git_stall` は 3 passed（1.7 s）。同じ HEAD で
  もう一度走らせた `test-affected.sh` は exit 0（下の節）。負荷の下で daemon の起動が 15 s を超えると落ちる待ちは、この task の範囲の外（提案 4）。

## 提出時の HEAD の検査（attempt 4。main の上に rebase した後、commit『repair-finish-offtick record: attempt 3 の提出時の HEAD の検査の結果を進捗に書く』の時点。この節を足す commit は進捗だけ）
基準は `git merge-base HEAD main`（main の先頭。lead-session-open の 8 commit を含む）。
- `bash scripts/dev/test-affected.sh`: exit 0（851 s。上の 1 回目の失敗の後の 2 回目）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・
  task-dispatch。nextest 4218 passed・11 skipped（644 s）、script bundle の SKIP 0 件。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。`cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)`: exit 0、verdict pass、finding 739 件はすべて existing（new 0・worsened 0）。
- `sh scripts/dev/progress-index.sh --check`: exit 0。
