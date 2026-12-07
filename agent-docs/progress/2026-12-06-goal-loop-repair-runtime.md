---
title: goal-loop repair-runtime — 再起動で増える親の reviewer run、pilot の driver の HTTP 422、前回の soak の中断の再発防止
tasks: [01M96297AKJ4B744X1PW46R2Y0]
status: done
updated: 2026-12-07
---
# goal-loop repair-runtime — 再起動で増える親の reviewer run、pilot の driver の HTTP 422、前回の soak の中断の再発防止

完了日: 2026-12-07（段 fix の WorkUnit review-wait・soak-guard・pilot-driver・soak-procedure、段 pilot の子 task pilot-stub-align
（01M96TFPA9BPMKRCYQ1WSKG8N2）、段 close の WorkUnit closeout）

## 結論
- (1) 子の終端を待つ親の reviewer run が daemon の再起動ごとに 1 件増える不具合は、子待ちの正本をメモリの map から SQLite の events に
  移して直した（WorkUnit review-wait、ADR 2026-12-06-review-children-wait-from-events）。dispatcher を 2 回作り直しても親の reviewer run は
  1 件のままであることを、試験 `parent_review_wait_survives_two_restarts_without_another_reviewer_run` が確かめる。
- (2) `scripts/dev/long-horizon-pilot/driver.py` は撤去済みの案件の `auto_integrate` の PATCH（HTTP 422）をやめ、`PATCH /api/v1/repos/{id}`
  で送る（WorkUnit pilot-driver）。6 つの pilot の試験のうち 5 つを test-affected の一覧に足し、`test-pilot-drain.sh` は実 daemon と cargo の
  build が要るので `test-long-horizon-pilot.sh` の段 4 で走らせる。stub の段（段 2・2b・2c と `test-pilot-drain.sh`）は子 task
  pilot-stub-align が health の検査器と D6 の契約に合わせ、両方とも exit 0 になった。
- (3) 2026-11-06 の 24h soak の中断（別 task 01M6QZ031R の worker の `pkill -f daemon_soak`、t=34,560 秒）は、止める側と起動する側の両方の
  owner で直した: worker の道具の方針が pattern kill を禁じて検出する（WorkUnit soak-guard）、soak は記録した PID だけで止める
  （`daemon-soak.sh stop <out>`）、repo の script の pattern kill を lint が禁じ、testing.md に規則を書いた（WorkUnit soak-procedure）。
- 24h の soak そのもの（承認の一覧の項目 6）はこの task では流していない。この task はその前提を直した。

## 変更（commit の件名。基準は `git merge-base HEAD main`）
- WorkUnit review-wait: `goal-loop repair-runtime review-wait: 子待ちの親を events から導き、再起動で reviewer run を増やさない`、
  `goal-loop repair-runtime review-wait: 子待ちの読み口と Plan の検証の組み立てを Dispatcher の外に置く`、
  `goal-loop repair-runtime review-wait: 子待ちの導出を task-dispatch の children_wait に置き、範囲外の task-ops と旧 ADR の変更を戻す`
  と記録の commit 2 件。
- WorkUnit soak-guard: `soak-guard: worker の pattern kill（pkill の -P 以外・killall）を disallowed に入れ、inspect_command で検出する`、
  `soak-guard: run_claude_code の --disallowedTools の組み立てを短くし、関数の行を増やさない`、
  `soak-guard: reviewer の前置きの変更に合わせて final_full の prompt の sha256 を直し、検査の結果を進捗に書く` と記録の commit 3 件。
- WorkUnit pilot-driver: `goal-loop repair-runtime pilot-driver: driver の auto_integrate を repo の PATCH に替え、pilot の試験の一覧と reach_record_asks の検査を足す`
  と記録の commit 5 件。
- WorkUnit soak-procedure: `goal-loop repair-runtime soak-procedure: soak を記録した PID だけで止め、試験の後片付けの pattern kill を lint で禁じる`、
  `goal-loop repair-runtime soak-procedure: lint の自己試験の範囲外の fixture を docs/ でない dir に置く` と記録の commit 3 件。
- 子 task pilot-stub-align（段 pilot）: `goal-loop pilot-stub-align seed-health: pilot の seed の base に repo health の検査器を入れる`、
  `goal-loop pilot-stub-align d6-driver: driver と stub harness を D6 の契約に合わせる`、
  `goal-loop pilot-stub-align stages-drain: 段 2b・2c の期待を D6 に合わせる`、
  `goal-loop pilot-stub-align guard-race: DB guard の keep の bind で数えた後に消えた子を飛ばす`、
  `goal-loop pilot-stub-align guard-race: 試験の書式を cargo fmt に合わせる` と記録の commit。
- WorkUnit closeout（この記録）: この進捗ファイルと `docs/architecture-map.md`（tool_policy の行に pattern kill と ADR 2026-12-06-worker-no-pattern-kill、
  ソース健全性の節に「試験・計測の後片付けと soak の停止」の行）。code は変えていない。
- 各段の統合の commit（`integrate wu/review-wait (phase fix)` など）。

## 受け入れ条件 0: 再起動 2 回で親の reviewer run が増えない（記録 [review-wait.md](2026-12-06-goal-loop-repair-runtime/review-wait.md)）

### 原因と owner
- review が全 pass で、委譲した子が未終端のとき、`crates/task-dispatch/src/dispatcher/review_verdict.rs` は判定を events に書き、子待ちを
  `ExecutionCoordination::await_children`（メモリの `HashMap`）にだけ入れていた。daemon を再起動すると map が空になり、
  `crates/task-dispatch/src/dispatcher/leases.rs` の `recover_reviews` が `!is_awaiting_children` の除外を外し、子待ちの親に reviewer run を
  起こし直した（識別実験 B の観察）。
- 直し方: 新しい module `crates/task-dispatch/src/children_wait.rs` の `review_passed_pending_completion` が events を後ろから見て、遷移か
  `WorkerStarted` までの判定が全 pass なら子待ちと導く。`settle_awaiting_children`・`recover_reviews`・`is_idle`・snapshot の M7 がこれを読む。
  `ExecutionCoordination` の `awaiting_children` と関連の 4 method は消した。新しい event kind・列・設定は足していない。

### 試験と結果
- `crates/task-dispatch/src/dispatcher/tests/parent_review_wait.rs`:
  - `parent_review_wait_survives_two_restarts_without_another_reviewer_run`: 親（`Check::Reviewer`）と未終端の子（blocked）、stub の reviewer が全 pass。
    同じ DB の file で dispatcher を 2 回作り直し、親の reviewer の `WorkerStarted` が 1 件のまま・idle・snapshot の M7 に子が出ることを確かめる。
    子を done にすると、親は reviewer run を足さずに done になる。
  - `parent_review_wait_plan_reads_the_plan_again_after_a_restart`: Plan kind の親で再起動を挟み、子の done の後に計画の子 3 件が作られ、
    reviewer run は 1 件、`review_fail` が無い。
- `crates/task-dispatch/src/children_wait.rs` の `review_passed_pending_completion_is_the_last_all_pass_verdicts_without_a_later_run`（導出の単体試験）。
- 待ちは出来事待ち（tick ごとに store を見て、上限の tick 数で打ち切る）で、CPU 負荷をかけない。
- 提出時の HEAD の結果: 節「証拠」の 1 行目（3 passed）。

### 守る不変条件
- daemon を作り直しても、子待ちの親に reviewer run を起こし直さない。子が終端になったら reviewer run を足さずに親を進める（done、Plan kind なら
  計画の子を作る）。子待ちの正本は SQLite の events（`task-state-in-sqlite`）。lease の回収の判定は変えない（`lease-single-holder`）。

### 既存の試験で検出できなかった理由
- 子待ちの試験（`review.rs` の `non_aggregate_parent_stays_reviewing_until_children_finish_then_completes` など）は dispatcher を作り直さず、
  メモリの map が残ったまま判定していた。
- 検出の確認: review-wait の run で `recover_reviews` の子待ちの除外を一時的に外すと、新しい 2 件の試験が reviewer run の数の assert で落ちた
  （確認の後に戻した）。

## 受け入れ条件 1: driver.py の repo の API、pilot の試験の扱い、soak の中断の原因と再発防止

### driver.py の auto_integrate（記録 [pilot-driver.md](2026-12-06-goal-loop-repair-runtime/pilot-driver.md)）
- `scripts/dev/long-horizon-pilot/driver.py` は `PATCH /api/v1/projects/{id}` `{"auto_integrate": true}` を送らない。自動登録の repo の id に
  `PATCH /api/v1/repos/{id}` で `default_branch`・`kind`・`"auto_integrate": true` を送る（ADR 2026-11-14-repo-auto-integrate D1・D8）。
  提出時の HEAD で `grep -n '/api/v1/repos/' scripts/dev/long-horizon-pilot/driver.py` は 604 行目の PATCH の 1 行を出す。
- `scripts/dev/test-long-horizon-pilot.sh` の仮想時刻の段（段 1）の raw 検査に、到達の記録の要求（`pc/reach-record`）の数の検査を足した
  （7 場面の期待 3・0・2・1・0・0・2 と raw の `reach_record_asks` の一致）。段 2 の raw（C08）の数の検査は pilot-stub-align が足した（下の 1b）。

### 6 つの pilot の試験の扱い
| 試験 | 扱い | 結果 |
|---|---|---|
| `long-horizon-pilot/test_pilot_drain.py` | test-affected の long-horizon-pilot の節に足した | 15 tests OK（pilot-driver の run） |
| `long-horizon-pilot/test-stub-reviewer.sh` | 同上 | `test-stub-reviewer: OK`（pilot-stub-align が health の判定と goal-grader の束の検査を足した後も OK） |
| `parent-eval-blind/test_pilot_compare.py` | 同上 | 20 tests OK |
| `parent-eval-blind/test_pilot_score.py` | 同上 | 26 tests OK |
| `parent-eval-blind/test_research.py` | 同上 | 16 tests OK |
| `long-horizon-pilot/test-pilot-drain.sh` | 節に入れない。実 daemon（一時 DB）と `cargo build -p celeris` が要り、節の方針（daemon も cargo も使わない）に合わない。`test-long-horizon-pilot.sh` の段 4 が同じ 4 場面を走らせる（test-affected.sh の注記に理由を書いた） | pilot-driver の run では exit 1（`checker_missing` で root が blocked、`run_usage_null:1`）。pilot-stub-align の後は exit 0（下の 1b） |

5 つは節「証拠」の test-affected の long-horizon-pilot の節でも走る。

### 2026-11-06 の soak の中断の原因
- 事実（`agent-docs/progress/2026-11-06-phase5/n2.md`・`agent-docs/progress/2026-11-06-daemon-rss.md`）: 2026-11-05 22:56Z に始めた P4-F の
  24 時間 soak（4 条件）は、2026-11-06T08:35:34Z、t=34,560 秒（9.6 時間）で止まった。別 task 01M6QZ031R（RSS の調査）の worker が自分の計測の
  後片付けに `pkill -f daemon_soak; pkill -f "debug/celeris --config"` を打ち、cmdline が当たった無関係の 4 個の `daemon_soak.py run` に
  SIGTERM が届いた。当時の driver は SIGTERM を受けず即座に終わり、stop の記録と daemon.log を失った。
- 原因の owner は 2 つ: (a) 止める側（worker の道具の方針に名前・pattern の kill の禁止も検出も無く、試験・計測の後片付けが自分の起動した
  process を PID で同定しなかった）、(b) soak の起動の手順（自分の driver を同定する記録が無く、止めるにも pattern を使うしかなかった）。

### 再発防止
| owner | 変更 | 試験・検査 |
|---|---|---|
| worker の道具の方針 `crates/task-worker/src/tool_policy.rs`（WorkUnit soak-guard、ADR 2026-12-06-worker-no-pattern-kill） | claude-code の `--disallowedTools` に `Bash(pkill:*)`・`Bash(killall:*)` を `subagents` の設定によらず常に入れる。`inspect_command` が `killall` と `-P`・`--parent` の無い `pkill` を `ToolPolicyKind::PatternKill`（`pattern_kill`）として検出し、既存の `Event::WorkerPolicyViolation` → reviewer の `policy_violations` に残す | `tool_policy::tests::pattern_kill_*`（4 件）、`claude_code::tests::only_an_explicit_subagents_setting_lifts_the_deny`・`subagent_tools_are_disallowed_by_default_after_any_extra_args`・`tool_uses_that_launch_subagents_or_other_llms_are_reported_to_the_sink` |
| soak の手順 `scripts/dev/daemon-soak.sh`・`scripts/dev/daemon-soak/daemon_soak.py`（WorkUnit soak-procedure） | driver が `<out>/<label>-<cond>/driver.pid` に PID・/proc の開始時刻・boot id を書き、`bash scripts/dev/daemon-soak.sh stop <out>` は 3 つが一致する driver にだけ pidfd で SIGTERM を送る。記録した driver が動いている `--out` への 2 つ目の run は exit 2。SIGTERM の受け方を pid file の前に移した | `scripts/dev/daemon-soak/test_daemon_soak.py` の `StopRecorded`（4 本。同じ argv[0] の 2 process のうち記録した方だけが止まる、開始時刻か boot id の違う記録には送らない、二重起動は exit 2） |
| repo の script の lint（WorkUnit soak-procedure） | `sh scripts/dev/check-no-pattern-kill.sh` が scripts/・crates/・web/ の `*.sh`・`*.py` のコメントでない行の `killall` と `-P` 以外の `pkill` で exit 1。`scripts/dev/test-affected.sh` が対象の file の変更で走らせる | 自己試験 `sh scripts/dev/test-check-no-pattern-kill.sh`（`$TMPDIR` の一時 repo に禁止の形 6 つと許す形を置き、禁止の 6 行だけが出て exit 1、消すと exit 0） |
| 規則 `agent-docs/guides/testing.md`（WorkUnit soak-procedure） | 節「後片付けと長時間の計測: 自分が起動した PID だけを止める」 | 文書（doc-links の検査） |

- 守る不変条件: claude-code の worker は設定によらず pattern kill を禁じられる。名前・pattern の kill は検出して event に残り、自分の PID で
  止める形（`pkill -P "$pid"`・`kill "$pid"`）と文中の言及は検出しない。soak の停止は記録した driver だけに signal を送る。
- 既存の試験で検出できなかった理由: 既存の disallowed の試験は値が `Agent,Task,Workflow` と一致することを合格の条件にしていた。既存の検出
  （ADR 2026-10-07 D5）は先頭語を LLM CLI の一覧とだけ比べていた。soak の既存の `Terminate` は SIGTERM を受けた driver が記録を残すことだけを
  見て、誰に signal を送るかを試していなかった。今の tree には pattern kill が無いので、tree に lint を当てるだけでは検出の側を確かめられず、
  自己試験を置いた（killall を lint から外した変異で自己試験が落ちることを soak-procedure の run で確かめた）。
- 提出時の HEAD の結果: 節「証拠」。

## 受け入れ条件 1b: pilot の stub の段の整合（子 task pilot-stub-align、記録 [2026-12-06-goal-loop-pilot-stub-align.md](2026-12-06-goal-loop-pilot-stub-align.md)）
- 原因 1（health の検査器）: 一時 daemon は `--release` なしで起動するので同梱の repo health の検査器を持たず、seed の repo の base にも
  検査器が無いので、root の暗黙の条件が `health_check_error: checker_missing` になり reviewing から blocked で止まった。直し方: driver の
  `make_git_seed` が seed の初回 commit に `scripts/dev/repo-health/`（`profiles/` を除く）と `scripts/dev/source-size-report.py` を入れる。
  daemon・fixtures は変えず、本番と同じ `base_checker`（`CheckerSource::Base`）の判定で満たす。試験 `test-git-seed.sh`。
- 原因 2（D6 の契約）: D6 では controller は到達を記録せず `pc/reach-record` で人に求める。driver は Roadmap の版の承認も人の到達の記録も
  しなかった。直し方: driver が Roadmap を提案・承認し、`[review] goal_grader_script` を config に書き、`pc/reach-record` の問いに公開の
  検査が全部通った Outcome だけ人の token で記録する（同じ key に 1 回）。stub harness が goal-grader の束と判定、final review の health の判定を
  書く。段 2・2b・2c の期待に到達の要求・人の記録の数を足した。単体試験 `test_driver_usage.py` の `ReachRecord`（6 件）。
- 見つかった daemon の不具合 1 件: 統合の検査の spawn が `exec failed: … (os error 2)` で落ちる原因は worker DB guard の競合（数えた後に
  DB の dir の一時 file が rename で消える）。owner の `crates/task-worker/src/db_guard.rs` の keep の bind で ENOENT だけを飛ばして直した
  （WorkUnit guard-race、ADR-0095 の付記 2026-12-07）。soak-procedure の記録の提案 1 はこれで閉じた。
- exit code（pilot-stub-align の段 align の統合の 2 回目。統合の HEAD は commit `integrate wu/guard-race (phase align)`）:
  - `bash scripts/dev/test-long-horizon-pilot.sh --out …` → exit 0（988 秒。段 1 の `virtual raw ok (7 scenarios, 7 gate rows)`、段 2 の
    `stub daemon raw ok`（new: `pc/reach-record` 4・人の記録 4・root 4 件 done・achieved_at 43）、段 2b の stub-c06・config-c06 で
    `pc/reach-record 2, reach records 2, approvals ['once', 'denied']`、段 2c の `no-output stub raw ok`、段 4 の 4 場面、`test-long-horizon-pilot: ok`）
  - `bash scripts/dev/long-horizon-pilot/test-pilot-drain.sh --out …` → exit 0（407 秒。`test-pilot-drain: ok`）
  - stages-drain の run でも両方 exit 0（1054 秒・402 秒）。
  - その後の pilot-stub-align の commit（closeout・record-recheck）と、この WorkUnit の commit は記録と `docs/architecture-map.md` だけを変え、
    pilot の script と crates/ は変えていない（節「証拠」の `git diff --name-only`）。

## 受け入れ条件 2: repo の検査
節「証拠」（提出時の HEAD で実行）。

## 証拠（提出時の HEAD で実行。基準は `git merge-base HEAD main`）
WorkUnit closeout の run が、commit `goal-loop repair-runtime closeout: task の進捗をまとめ、architecture-map に pattern kill と soak の停止の行を足す`
の HEAD で実行した（2026-12-07 09:47Z〜10:18Z、load average 2〜12）。提出時の HEAD はこれに commit
`goal-loop repair-runtime closeout: 進捗に提出時の HEAD の検査の結果を書く`（この記録の文だけ）を足したもので、試験の対象は変わらない。
doc links・ADR 番号・progress index・architecture-map・fmt は提出時の HEAD でもう一度流した。
- `cargo nextest run -p task-dispatch -E 'test(/parent_review_wait_|review_passed_pending_completion/)'` → exit 0、`3 tests run: 3 passed`
  （受け入れ条件 0 の 3 件）
- `cargo nextest run -p task-worker -E 'test(/pattern_kill|only_an_explicit_subagents_setting_lifts_the_deny|subagent_tools_are_disallowed_by_default_after_any_extra_args|tool_uses_that_launch_subagents_or_other_llms_are_reported_to_the_sink/)'`
  → exit 0、`7 tests run: 7 passed`（受け入れ条件 1 の worker の道具の方針の試験）
- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（全差分。基準を merge-base main にする）→ exit 0（1025 秒）
  - 対象: crate 14 個（celeris・celeris-campaign・celeris-credentiald・celeris-mcp・celeris-script・celerisctl・e2e・llm-proxy・routing-eval・
    task-api・task-core・task-dispatch・task-ops・task-worker）、web typecheck+unit（理由「web/ の変更; docs/api/ の変更（生成型の元の schema）;
    web の型の元になる crate の変更: task-core」）、test-ts-verify。
  - nextest `9031 tests run: 9031 passed (10 slow), 36 skipped`（561 秒）、doc test は全部 ok、`script bundle SKIP: 0 件`。
  - repo health `verdict=pass exit=0 … fail_grade=0 new=0 worsened=0`、`repo_health_gate: all checks passed`。
  - web: tsc -b が通り、vitest `Test Files 108 passed (108)`・`Tests 777 passed (777)`、node --test `tests 110`・`pass 110`・`fail 0`。
  - daemon-soak の単体試験 `Ran 27 tests … OK`（`StopRecorded` を含む）、`check-no-pattern-kill: ok`、`test-check-no-pattern-kill: OK`。
  - long-horizon-pilot と parent-eval-blind の節: python の試験 9 本が OK（24・33・21・11・15・21・20・26・16 tests。test_pilot_drain.py 15・
    test_pilot_compare.py 20・test_pilot_score.py 26・test_research.py 16 を含む）、`test-git-seed: OK`、`test-stub-reviewer: OK`。
  - `test-ts-verify: 20 passed, 0 failed`。
- `bash scripts/dev/long-horizon-pilot/test-pilot-drain.sh --out $TMPDIR/drain` → exit 0（467 秒）。(1) 遅い CoS で drain 85.2 秒・全 CoS run に usage・
  g7 pending、(2) max_runs=1 で roles worker 4・reviewer 4・cos 6、(3) 期限超過で timed_out 2・`cos_drain_timeout:2`・verdict unknown、
  (4) 共有の期限で walls `[75, 29]`・2 本目が wall_limit_hit・verdict fail、`test-pilot-drain: ok`。
- `bash scripts/dev/test-long-horizon-pilot.sh` は提出時の HEAD では流していない（約 1000 秒で、この run の壁時計に収まらない）。結果は
  受け入れ条件 1b の pilot-stub-align の統合の exit 0。その後に pilot の script と crates/ は変わっていない:
  `git diff --name-only <commit integrate wu/guard-race (phase align)> HEAD` は記録 2 件（pilot-stub-align とこの記録）と
  `docs/architecture-map.md` の 3 file だけ。
- `cargo clippy --workspace -- -D warnings` → exit 0（51 秒）
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/check-doc-links.sh` → exit 0（`check-doc-links: ok`）
- `sh scripts/dev/check-adr-numbers.sh` → exit 0（`check-adr-numbers: ok (492 files)`）
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）
- `python3 scripts/dev/check-architecture-map.py` → exit 0（`OK: 1152 件のパスを確認した`）
- `sh "$CELERIS_WU_SCOPE_PATHS"` → `agent-docs/progress/2026-12-06-goal-loop-repair-runtime.md` と `docs/architecture-map.md` の 2 file だけ

## goal-loop-impl の未解決の扱い（[2026-12-06-goal-loop-impl.md](2026-12-06-goal-loop-impl.md) の節「未解決」）
この task で閉じた 3 件:
| 事項 | 扱い |
|---|---|
| 子の終端を待つ親の reviewer run が再起動ごとに 1 件増える（実験 B） | 閉じた（受け入れ条件 0） |
| `test-long-horizon-pilot.sh` の stub の LLM pilot の段が driver.py の project の `auto_integrate` の PATCH で HTTP 422 | 閉じた（受け入れ条件 1。stub の段の残りの食い違いも 1b で閉じた） |
| long-horizon-pilot・parent-eval-blind の 6 つの試験が test-affected の一覧に無く、通るか未確認 | 閉じた（5 つを一覧に足し、`test-pilot-drain.sh` は理由を書いて段 4 で走らせる。6 つとも通る） |

残り（この task の範囲の外。担当と再開の条件は goal-loop-impl の記録のまま）:
| 事項 | 担当 |
|---|---|
| 本物の root で grader の判定を作る主体（独立した grader の run）が無い | approvals 項目 5 の検証の task（人が項目 5 を承認したとき） |
| 子 2 の (b) 行の無い案件の見送りが warn だけ | 親の取りまとめ（CoS） |
| Roadmap の無い案件では到達を記録できない（D6） | 人（Roadmap の提案と承認） |
| infra に分類された failed の root で `pc/infra-wait` を待ち続ける | task repair-decider（01M96295SEVE35Z63P2KTP70HS）。提出時の main とこの branch には入っていない（main の log に repair-decider の commit は 0 件、`pc/infra-wait` は `control-ts/src/domains/project_controller.ts` に残る） |
| strategy root の grader 未達が受信箱に出ない | 変えるなら ADR の付記（CoS） |
| TS の規則 7 が規則 9a より先に当たる | 親の取りまとめ（CoS）。repair-decider の計画は規則 7 を 9 の全分岐より先のまま固定する |
| `SnapshotDecision.outcome_id` が常に `None` の欄として残る | 親の取りまとめ（CoS）。repair-decider の WorkUnit snapshot-shape の範囲（同上、この branch には入っていない） |
| `no_progress:<epoch>:1` を E2E で出していない | — |

## 本番への移行
- config・`~/.config/celeris` の変更は無い（新しい欄・flag・環境変数は無い）。DB の migration も無い（子待ちは既存の events から導く）。
- 効き目は本番の daemon が昇格で入れ替わった後に出る: 子待ちの親に再起動で reviewer run を起こさない、claude-code の worker の pattern kill の禁止と
  検出、worker DB guard の競合の修正。昇格は人が行う（`scripts/selfdeploy/release.sh main` → `scripts/selfdeploy/verify.sh <sha12>` → GUI の
  「リリース」画面）。確かめ方は pilot-stub-align の記録の節「本番への反映」。

## 未解決
- 24h の soak（承認の一覧の項目 6）はこの task では流していない。流すのは人の承認の後の別の task。
- `kill $(pgrep -f x)`・`pgrep -f x | xargs kill`・`kill -- -1` は検出しない（ADR 2026-12-06-worker-no-pattern-kill D3）。`split_segments` は
  引用の中身を追わないので、引用の中の `;` の直後の `pkill` は誤検出しうる（警告のみ）。
- 2026-11-06 の N2 の提案 2（driver が一時 home の DB を消す前に要約を `--out` に写す）は未着手。
- 本番の daemon は guard-race と review-wait の修正の前の release のまま。人が昇格するまで、check の spawn は同じ競合で
  `exec failed: … (os error 2)` になり得て、子待ちの親は再起動で reviewer run が増え得る。担当は人（昇格）。
- pilot-stub-align の未解決（web unit の overlay の 4 file の hang が再現しない、段 2c の root が `pc/guard/budget` で止まる、oracle と
  `crates/campaign` が人の記録の class `record` を数えない）は同じ記録のまま。

## 提案
1. 計画の範囲の check を作るとき、event の field の型（task-core の `ToolPolicyKind` など）を足す変更はその owner と生成物
   （`docs/api/v1/`・`docs/protocol/`・`web/api/generated/`）も範囲に入れる（soak-guard の記録。範囲が狭く replan が 1 回要った）。
2. pilot-stub-align の提案 1〜3（oracle の `human_ops_max.record`、検査器の file の組を `repo_health.py` が出す、統合の検査の spawn の失敗の
   文面を event に載せる）。
