---
title: tick-git-stall gate-repro・gate-fix — release gate の dagbench_fault の restarts 2 の原因、repo facts の読みを止めて落ちる再現、直し
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN]
status: done
updated: 2026-12-14
---
# gate-repro: dagbench_fault の restarts 2 の原因と再現

結論: 仮説どおりだった。D5 で dispatcher の base の解決は repo facts（blocking worker で動く git の読み）に移った。読みが終わるまで dispatcher は dispatch を見送るが、dagbench の drive の静止判定は読みの未完了を見ない。そのため読みが tick 3 回分より長くかかると、drive は `stuck` の Err を返す。制御 process は非 0 で終わり、runner が再起動するので restarts が 1 つ増える。
再現の試験 `dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read` を `crates/campaign/tests/dagbench_fault.rs` に足した。この commit では exit 100 で落ちる。製品のコード（`crates/*/src`）はこの commit では変えていない。直しは gate-fix の unit が行い、この試験は通るようになった（下の「直した後」）。

## 症状（release gate）
- 配送 prepare（`/local/celeris/state/releases/.deliveries/01M9R6N4KZH4GBNCC9F5RAY3WN/1cb83697…/prepare.log`）の cargo-test の log（`/local/celeris/state/releases/.build/tree/.gate-cargo-test.log`）では、nextest の 9244 件のうち `celeris-campaign::dagbench_fault runner_stop_is_distinguished_from_control_stop` の 1 件だけが落ちた（21.347 s）。
- 落ちた箇所は `crates/campaign/tests/dagbench_fault.rs:550` の `assert_eq!(second, RunnerOutcome::Completed { restarts: 1 })` で、値は `left: Completed { restarts: 2 }`。
- 制御 process の stderr は試験の一時 dir（`control-logs/`）にあり、gate の log には残っていない。そのため、gate の run の中で drive が返した Err の文と、落ちたのが baseline・celeris のどちらの系かは未確認。下の経路は celeris の系だけにある（baseline は dispatcher も git も使わない）。

## 原因（コードの根拠。行番号は提出時の HEAD）
1. 見送り: `crates/task-dispatch/src/dispatcher/dispatch_run.rs:46-50`。`dispatch_one` は最初に `cargo_target_fallback` を呼び、`Err` なら `repo_facts_pending` を debug に出して `Ok(false)` で見送る。
2. 読みの未完了が `Err` になる経路: `crates/task-dispatch/src/dispatcher/workspaces.rs:150-153` の `cargo_target_fallback` が `try_task_workspaces_for`（同 `:297`）を呼ぶ。dagbench の campaign は `workspace` に git の dir（`repos` は空）を渡すので、`:304` の `repo_facts.legacy_worktree_for` から `crates/task-dispatch/src/repo_facts.rs:253` の `base_for` に入る。`:273` の `.ok_or(())` は、答えがまだ無い（`get` が `None`）ときに `Err(())` を返す。
3. 読みは tick の外で走る: `repo_facts.rs:41` の `get` は、答えが無ければ `:69` で `running = true` にし、`:75` で `tokio::task::spawn_blocking` に `task_worker::local_worktree::probe_base`（`crates/task-worker/src/local_worktree.rs:441`）を渡す。root task の probe は、`rev-parse --git-dir` の後に `:475` の `probe_ref(repo, "refs/heads/main")`（`rev-parse --verify --quiet refs/heads/main`）を読む。どちらも `probe_read`（`:396-397`、上限 30 秒の `git_within`）。答えは後の tick の `get` で初めて見える。
4. drive は読みを数えない: `crates/task-dispatch/src/dispatcher.rs:1216` の `Dispatcher::in_flight` は worker・CoS・review・process・eval・health inventory の数の和で、repo facts の flight を含まない。`crates/campaign/src/dagbench/celeris_side.rs:1143` の `quiescent` は `:1145` で `in_flight() == worker_sleepers`（と poll の数の一致）を「全て眠っている」とみなし、論理時計の generation が変わらない周回が `QUIESCENT_TICKS = 3`（`:1480`）回続くと静止とする。周回の間は `TICK_GAP = 10 ms`（`:1482`、`:1256` の `tokio::time::sleep`）。
5. 静止で次の出来事が無いと Err: 静止のとき次の sleeper・到着・期限が無ければ、`:1251` で `check_stall` を呼ぶ。`cluster_job_waits` の `waiting` も無いので、`:1278` の `check_stall` は `:1289` の `stuck: nothing sleeping and campaigns not terminal …` を返す。制御 process が起動した直後（初回と再起動の後）は、repo facts の cache が空の Dispatcher で最初の読みを待つ。この間は他に動いている run が無いので、読みが「tick 3 回 + 10 ms × 3」より遅いと、この経路に入る。
6. 再起動: 試験の子の `child_control`（`crates/campaign/tests/dagbench_fault.rs:126`）は、drive の Err で `:181` の `panic!("drive failed: …")` を起こす。`crates/campaign/src/dagbench/fault.rs:339-357` の `FaultRunner::run` は、成功でない終了（runner が殺したもの以外）で制御 process を起こし直し、`restarts` に 1 を足す。`runner_stop_is_distinguished_from_control_stop` の 2 回目の runner は、前の session の再起動を数えた上で 1 回の再起動を期待している。余分な非 0 の終了が 1 回あると `restarts: 2` になる。
7. いつから: repo facts の読みと見送りを入れたのは commit『tick-git-stall offtick: implement repo probes and record remaining fixture failures』と『phase 1: fold pending workspace readiness into cargo_target_fallback and move its ADR into tick-git-nfs-stall』（ADR 2026-12-13-tick-git-nfs-stall D5・§12）。それより前は base を tick の中で同期に読んでいたので、dispatch の見送りは起きなかった。
8. test-affected で通り gate で落ちた理由: 読みの git は普段は数 ms で返り、drive の 3 周（30 ms 余り）より先に答えがそろう。gate は 12 並列で 9244 件を流す（nextest 700.6 s）ので、git の起動が遅れて 3 周を超えたときだけ落ちる。

## 再現の試験
- 名前: `dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read`（`crates/campaign/tests/dagbench_fault.rs:831`）。子の制御 process の入口は `child_probe_hold`（`:656`）。名前に `dagbench_probe_hold_` を含まないので、filter の対象にならない。
- 作り方: `ProbeHold::start`（`:698`）は、PATH の先頭に fake git を置く。fake git は、campaign の作業場所（`<dir>/workspaces/repos/*`）への `git -C <repo> rev-parse --verify --quiet refs/heads/main` の最初の 1 回だけを FIFO の `read` で止める（`crates/celeris/tests/support/tick_git_stall.rs` の作り方。`mkdir claimed` で 1 回だけ、止めたら `entered`、返したら `finished` を作る）。PATH を渡すのは子の process だけ。
- drive の周回の数え方: 子は store と router を開く前に、SQLite の自動拡張で全ての接続に `sqlite3_trace_v2`（`SQLITE_TRACE_STMT`）を置く（`install_drive_read_counter`、`:590`）。drive が 1 周に 1 回読む `work_units_for` の SQL（末尾 `FROM work_units WHERE task_id = ?1 ORDER BY seq ASC`）を、`entered` が出来た後から数える。`PROBE_HOLD_DRIVE_READS = 40`（`:582`、静止の判定 3 周の 10 倍余り）回で `drive-kept-ticking` を作る。
- 判定（全て出来事待ち。上限は scenario の `observation_caps.max_wall_secs` で、ハングを防ぐためだけに使う）:
  1. `entered` を待ち、止めた呼び出しが `rev-parse --verify --quiet refs/heads/main` であることを確かめる。
  2. `drive-kept-ticking` を待つ。その前に子が終わったら、終了の状態・`finished` の有無・子の log の末尾を出して落ちる（runner なら再起動する状態）。待てた後も、子が生きていて `finished` が無いことを確かめる。
  3. gate を開け、同じ子が exit 0（全 campaign が done）で終わり、`finished` があることを確かめる。
- 子は drive の Err で `eprintln!` の後すぐ `exit(1)` する。tokio の runtime の drop は blocking worker（止めた git の読み）が返るまで待つ。panic で抜けると、`git_within` の上限 30 秒で git が殺されるまで process が残るためである（最初の実行は 30.7 s かかった。直してからは 0.5 s）。
- 守る不変条件: dispatcher が repo facts の答えを待って dispatch を見送っている間、drive は静止とみなして `stuck`・`stalled` の Err を返さず、制御 process は非 0 で終わらない（runner の再起動が起きない）。答えがそろえば同じ制御 process が完走する。
- 既存の試験で検出できなかった理由: 既存の dagbench の試験（`dagbench_fault`・`dagbench_celeris`・`dagbench_process` など）は本物の git を使う。読みは普段 3 周より先に答えるので、落ちるかどうかが負荷の時間で決まっていた。repo facts 側の試験（`crates/task-dispatch/src/repo_facts.rs` の `tick_git_stall_repo_*`、`dispatcher/tests/build_cache.rs` の `tick_after_repo_facts`）は dispatcher の見送りと cache を見るだけで、drive の静止判定を通らない。celeris の `tick_git_stall_*`（`crates/celeris/tests/support/tick_git_stall.rs`）は daemon の heartbeat・handoff・dispatch を見るだけで、dagbench の drive を通らない。
- gate-fix への注意: 判定 2 は、読みを止めている間も drive が周回を続ける（静止とみなさずに tick を回す）ことを前提にしている。直しで drive が読みの完了まで block する形にすると、周回が進まないので判定 2 が上限まで待つ。その形を選ぶときは、この待ちの出来事も合わせて替える。

## 実行と結果
- commit: 『tick-git-stall gate-repro: repo facts の読みを止めて dagbench の drive の stuck を再現する試験と記録を足す』（`crates/campaign/tests/dagbench_fault.rs` と、この記録だけ）。
- `cargo nextest run -p celeris-campaign -E 'test(dagbench_probe_hold_)'`（この commit の HEAD で実行）→ exit 100、`Summary [0.974s] 1 test run: 0 passed, 1 failed, 993 skipped`（commit の前の同じ試験のコードでも exit 100・0.520 s）。失敗の出力の要点:
  - `the control process exited (exit status: 1) while waiting for the drive to keep ticking while the probe is held (held git answered: false); the runner would restart it`
  - 子の stderr: `drive failed: stuck: nothing sleeping and campaigns not terminal at logical 0 ([Ready]); recent events: c0: ["Created { … }"]`
  - git の読みを止めたまま（`finished` が無いまま）、root task が Ready の論理 0 秒で drive が `stuck` を返した。上の原因 1〜5 の経路と一致する。
- 直した状態で試験が通ることの確認（commit していない一時の変更。確認の後に `git checkout` で戻した）: `Dispatcher::in_flight` に repo facts の実行中の flight の数を足した。同じ command が exit 0、1 passed（5.158 s）。判定 1〜3 が全て通った。
- `cargo clippy -p celeris-campaign --all-targets -- -D warnings` → exit 0。`cargo fmt --all` を当てた。
- `git diff --stat "$CELERIS_WU_BASE" -- 'crates/*/src'` → 差分なし。

## 直した後（unit gate-fix）
直しは仮説どおりの形にした。設計と退けた案は [ADR 2026-12-13-tick-git-nfs-stall](../../adr/2026-12-13-tick-git-nfs-stall.md) §15。

- `crates/task-dispatch/src/repo_facts.rs`: 読み取り専用の口 `RepoFacts::pending_reads(self: &Arc<Self>) -> PendingReads`（スナップショット）を足した。
  `PendingReads::is_pending` は、ある repo の flight が走っていて（`Entry.running`）、その repo に観測の無い query（`answers` の値が `None`）があるとき真
  （`Entry::awaiting`）。観測のある query の再読み、不明の観測（probe の `Err`）、flight の無い間に積まれた `requested` は数えない（数えると、答えを持ったまま
  別の理由で見送られる task や容量で照合されない task がある間、drive の論理時計が進まなくなる）。`PendingReads::wait(timeout)`（async）は、読みが走っていれば
  口を読む前に控えた完了の連番から変わるまで（`Flight` の drop の通知）最大 `timeout` を `spawn_blocking` の Condvar で待ち、走っていなければ
  `tokio::time::sleep(timeout)` だけをする。flight を起こさず、cache・世代・枠を変えない。`get`・`base_for`・`invalidate` は変えていない。
- `crates/campaign/src/dagbench/celeris_side.rs`: `drive` は 1 周ごとに `self.dispatcher.repo_facts().pending_reads()` を読む。`quiescent` は `is_pending` の間
  静止と数えない（`stable` を 0 に戻す）。tick の間の待ちは `reads.wait(TICK_GAP).await`（読みが無ければ今までの `tokio::time::sleep(TICK_GAP)` と同じ）。
  通知主導では今までどおり受信の有界の待ちが間隔を兼ねる。`QUIESCENT_TICKS = 3`・`TICK_GAP = 10 ms` は変えていない。doc の壊れた参照 `Self::stall_reason` を
  `Self::check_stall` に直した。同じ関数の `let pushed = self.pump_notices()?; if pushed > 0 {` を `if self.pump_notices()? > 0 {` にまとめた（下の repo health）。
- 足した試験（`crates/task-dispatch/src/repo_facts.rs`）:
  - `tick_git_stall_repo_pending_reads_are_unanswered_running_flights` — 守る不変条件: 観測の無い query の flight だけが「答えを待つ読み」で、口は状態を変えない。
    確かめた後の完了で `wait` が返る。読みの無いスナップショットの `wait` は timer の sleep だけ（`start_paused`）。既存の repo facts の試験は答えと dispatcher
    自身の待ち手の起床を見るだけで、dispatcher がどの読みで見送っているかを問わないので検出できない。
  - `tick_git_stall_repo_pending_reads_wait_wakes_on_completion` — 守る不変条件: 待ちは時間でなく完了の通知で起きる（上限 30 秒の `wait` が別 thread の flight の drop で返る）。

### repo health の不合格と直し（attempt 2）
attempt 1 の後、celeris の check `celeris:repo-health/1` が rule `size.responsibility-growth` の finding（鍵 `module_lines:crates/campaign/src/dagbench`）で不合格だった。
`python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base "$CELERIS_WU_BASE" --head worktree --policy-version 1` で同じ結果を出して確かめた:
`module_lines:crates/campaign/src/dagbench` が base 13180 → head 13188（閾値 8000）で worsened。dagbench の module は base で閾値を超えているので、本体の論理行が
1 行でも増えると fail になる。attempt 1 の drive は `match` で `spawn_blocking` と sleep を分け、`quiescent` の条件を 1 行足していた（計 +8 行）。
attempt 2 では、待ち方の分岐を owner の `PendingReads::wait`（async）へ移し、`quiescent` の条件を既存の `if` の行に入れ、上の `pushed` をまとめた。挙動は attempt 1 と同じ。
同じ command は exit 0、`verdict=pass`・`new=0 worsened=0`、この finding は existing（13180 → 13180）になった。

結果（attempt 2 の作業ツリーで実行。commit の前と後でコードは同じ）:
- `cargo nextest run -p celeris-campaign -E 'test(dagbench_probe_hold_) or binary(dagbench_fault) or binary(dagbench_process)'` → **exit 0**、
  `Summary [37.033s] 24 tests run: 24 passed, 970 skipped`（再現の試験 `dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read` を含む）。
- `cargo nextest run -p task-dispatch -E 'test(repo_facts)'` → **exit 0**、`6 tests run: 6 passed, 2136 skipped`（足した 2 件、既存の
  `tick_git_stall_repo_*` 3 件、`checkpoint::tests::missing_cwd_yields_empty_repo_facts`）。
- 検出力: `quiescent` の `!reads_pending` を一時に `(reads_pending || !reads_pending)` に替えると、`cargo nextest run -p celeris-campaign -E 'test(dagbench_probe_hold_)'`
  は exit 100（`drive failed: stuck: nothing sleeping and campaigns not terminal at logical 0 ([Ready])`）に戻った。変異は戻した。
- 本当に止まった状態: `cargo nextest run -p celeris-campaign -E 'test(dagbench_notice_celeris_side_stall_names_the_waits_no_notice_can_reach)'`
  （`crates/campaign/tests/dagbench_ipc.rs`）→ exit 0、`1 test run: 1 passed`（5.251 s）。`stalled:` の Err を返し、壁時計の上限まで回らない。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0、`cargo fmt --all -- --check` → exit 0。必須 3 検査（test-affected を含む）は unit gate-verify が
  提出時の HEAD で流す。
- DB・config・本番の daemon の挙動は変えていない（`pending_reads` の呼び出し元は dagbench の drive だけ）。

## 提出時の HEAD での検査（unit gate-verify）
gate-fix の後の HEAD（commit `tick-git-stall gate-fix: gate-flake.md の repo health の finding を鍵で書く`）で実行した。code は変えていない。
基準は `git merge-base HEAD main`（commit `integrate wu/resync-config (phase resync)`）で、`env -u CELERIS_WU_BASE` で WorkUnit の基準を外した。
結果の全体は親の進捗の「検査（提出時の HEAD）」にある。

| command | exit | 試験数・要点 |
|---|---|---|
| `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` | 0 | 837 秒。対象 crate 5（celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）。nextest 4201 passed・0 failed・11 skipped。doc test の失敗 0。repo-health pass（new 0・worsened 0） |
| `bash scripts/dev/test-affected.sh`（`$CELERIS_WU_BASE`） | 0 | 試験対象の変更なし（基準の tree が HEAD と同じ）。repo-health gate pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 87 秒 |
| `cargo fmt --all -- --check` | 0 | 出力なし |
| `cargo nextest run -p celeris -E 'test(tick_git_stall_) or test(delivery_git_unknown_) or binary(instance_handoff)'` | 0 | 24 passed、779 skipped |
| `cargo nextest run -p celeris-campaign -E 'test(dagbench_probe_hold_) or binary(dagbench_fault)'` | 0 | 8 passed、986 skipped（`runner_stop_is_distinguished_from_control_stop` と `dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read` を含む） |
| `sh scripts/dev/check-doc-links.sh` | 0 | `check-doc-links: ok` |
| `sh scripts/dev/check-adr-numbers.sh` | 0 | `ok (496 files)` |
| `sh scripts/dev/progress-index.sh --check` | 0 | `progress-index --check: ok` |

全体の試験（release gate の cargo-test）はこの task では流していない。`runner_stop_is_distinguished_from_control_stop` が gate の 12 並列の負荷の下で
通るかは、配送のリリース準備（release gate）で再び確かめる。

## 未解決
- gate の run の中で落ちた系（baseline・celeris）と、Err の文は、log が残っていないので未確認（上の「症状」）。gate での再確認は次の release gate になる。
- 通知主導の drive は、読みの完了では起きない（受信の有界の待ち、上限 `MAX_RECEIVE_WAIT_MS` が間隔を兼ねる）。静止と数えないので誤った `stuck` にはならない。
