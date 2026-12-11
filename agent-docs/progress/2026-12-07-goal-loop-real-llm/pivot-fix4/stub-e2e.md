---
title: stub-e2e — stub の手順で、型に合わない v2 の後に正しい v2 が承認され achieved、end 後の run 0・usd_missing 0 を示す
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# stub-e2e（WU、pivot-fix4）

結論: `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh` に assert (i)〜(vi) を足し、手順を流して exit 0 を得た。
v2 の 1 回目（`rejected_by` が文字列）は決定にならず書き手の次の run に返り（rejected の決定 0）、次の run が `celerisctl strategy check` で
exit 1 → 0 を確かめて同じ版・同じ key（`strategy:c11-pilot:v2`）に書き直し、代役がその sha256 の `strategy-approve-v2` を承認した。
`strategy_idempotency_conflict` は出ていない。書き直した v2 の文書 task は `done` で、final review の `strategy_critic` は
「ok (1 subject(s))」で合格した（stub-writer の時点では同じ task が `failed`。leaf fix-critic の直しが効いた）。2 つ目の root が done で
end=achieved、goal_grader の o1 は reached。end の後に始まった run は task の run・CoS の chat run とも 0、pilot_gate の `usd_missing` は 0。
実 LLM は流していない。本番に触れていない。基準は `$CELERIS_WU_BASE`。

一時 DB は試行の後に launcher が消すので、(iii)・(v) の事実は driver が daemon の停止の後に一時 DB を読み取り専用で読んで raw の ops に書く
（下の「変えたもの」）。手順の script はその raw を読む。

## 実装前 brief
1. 根本原因（この WU が扱う分）: stub の手順は書き直しの経路（D1〜D4）・Critic の対象の直し（fix-critic）・end の後の run（D5）を assert して
   いなかった。end の後の run と文書 task の final review の判定は raw に無く、一時 DB は試行の後に消えるので、手順の script からは読めない。
2. 責務 owner: assert は `test-strategy-pivot-stub.sh`。一時 DB を読み raw に写すのは `driver.py`（`Trial.after_end` と、既存の
   `note_stub_cos_tasks`・`created_task_facts` と同じ置き場所）。
3. 既存の再利用先: ops の `stub_v2_type_rejected`・`stub_v2_check`（stub-writer）、`pause_after_end`・`drain`（fix-end）、`stub_cos_v2_task`
   （pivot-fix3）、run の読み方 `pilot_drain.read_task_runs`・`read_chat_runs`（drain・collect_usage と同じ範囲）、`grade/pilot-gate.json`
   （launcher が流す `pilot_gate.py judge` の出力）。
4. 選択肢: end の後の run は (a) facts の `invocations[].at`（collect_usage が整数秒に切り捨てる）と op `end` の `at` を比べる、(b) driver が停止の後に
   一時 DB の `started_at` を end の時刻と比べて op に書く、を考え (b) を採った。(a) は end の 0.9 秒以内に始まった run を見落とす。launcher の
   作業 dir を残す案は launcher の後始末（trap）を変えるので採らない。
5. 新しい状態・分岐・fallback・port: 無し。driver の読み手 2 つ（`runs_started_after`・`task_review_facts`）と op `runs_after_end`、`finish` が
   end の時刻を `end_at` に置くことだけ。どれも読むだけで、API を呼ばず daemon の挙動を変えない。
6. 撤去対象: 無し（置き換えた仕組みは無い）。手順の script の冒頭の説明は書き直した。
7. 不変条件と試験: 下の「試験」。今までの assert は全部残した。

## 変えたもの
- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`: 冒頭の説明（(c) 書き手の書き直し、(d) end の後の pause・drain・raw への写し、
  assert (i)〜(vi)）と assert。使い方・exit（0 合格・1 失敗・2 使い方の誤り）・出力（launcher.log・summary.json）は変えていない。
  summary.json に `stub_v2_type_rejected`・`stub_v2_check`・`rejected_unanswered`・`pause_after_end`・`drain`・`runs_after_end` の op と
  `pilot_gate_gaps`・`drain` を足した。
- `scripts/dev/long-horizon-pilot/driver.py`:
  - `runs_started_after(conn, pid, end_at, exclude_tasks)` と `Trial.note_runs_after_end`: `after_end` で daemon を止めた後に op `runs_after_end`
    （`end_utc`・`task_runs`・`chat_runs`・`unparsed`・`task_runs_total`・`chat_runs_total`）を書く。全試行で書く（実 LLM の再試行でも同じ
    事実が raw に残る）。`Trial.finish` が end の時刻を `end_at` に置く。
  - `task_review_facts(conn, task)`: op `stub_cos_v2_task` に `verdicts`（final review の判定）と `conflict_mentions`（events・decisions で
    `strategy_idempotency_conflict` を含む行の数）を足す。
  - `collect_usage`・`pilot_gate.py`・代役の答える規則（`serve_strategy_v2`・`note_rejected`）は変えていない。
- 試験: `test_driver_usage.py`・`test_stub_cos.py`（下の表）。`test_stub_cos.py` の偽の `decisions` 表に本物の `json` 列を足し、列名を省いた
  INSERT 4 行に列名を書いた（期待値は変えていない）。`test_driver_usage.py` の偽の dispatcher が書く `started_at` を daemon と同じ RFC 3339 にした。

### 一時 DB を読む表と列（driver が読み取り専用で開く。`file:<db>?mode=ro`）
| op | 表と列 |
|---|---|
| `runs_after_end` | `runs`(run_id, task_id, role, status, started_at) と `tasks`(id, project_id)（setup の task を除く）、`chat_runs`(run_id, thread_id, state, started_at) と `chat_threads`(id, project_id)。`started_at` を epoch 秒にして driver の end の時刻（`end_at`）より後の行を数える。`started_at` の無い queued の chat run は数えず、読めない行は `unparsed` |
| `stub_cos_v2_task`（足した欄） | `events`(task_id, json の type・run_id・criterion_idx・pass・reason。`review_verdict` の行)、`events`(task_id, json) と `decisions`(task_id, json) の `strategy_idempotency_conflict` を含む行の数 |

## 試験（守る不変条件と既存の試験で検出できない理由）
| 試験 | 守ること | 既存の試験で検出できない理由 |
|---|---|---|
| `test_driver_usage.py` `test_strategy_rewrite_end_runs_after_end_lists_a_run_started_after_end` | pause が断られる退行（409）を注入すると、end の 15 秒後に偽の dispatcher が起こした worker の run と end の 6 秒後の CoS の chat run が op `runs_after_end` に出る。end の前の run・setup の task・他の案件の run は出ない。op は daemon の停止の後の最後の op | D5 の後の stub の手順ではいつも 0 なので、読み手がいつも空を返す誤りを手順では検出できない |
| 同 `test_strategy_rewrite_end_runs_after_end_does_not_count_an_unreadable_start_as_before_end` | `started_at` が読めない行を end の前と数えず `unparsed` に出す | 同上 |
| 同 `test_strategy_rewrite_end_pause_comes_first_and_no_run_starts_after_end`（assert を 1 つ足した） | 直した手順では op `runs_after_end` が 1 行で、task の run・chat run が 0 | — |
| `test_stub_cos.py` `test_strategy_rewrite_key_critic_review_facts_reads_verdicts_and_conflict_mentions` | `task_review_facts` が文書 task の判定（合格・『has two sha256』の不合格）をそのまま写し、`strategy_idempotency_conflict` の言及を events・decisions ごとにその task の行だけ数える | 直した後の stub の手順では Critic は合格し言及は 0 なので、判定を落とす・言及を数えない誤りを手順では検出できない |

## 実行した command（提出時の HEAD で実行。結果は下の「提出時の検査」にも書く）
1. `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/stub-e2e-out"`: **exit 0**、実時間 4 分 16 秒（celerisctl と daemon の build を含む）、
   launcher exit 0、launcher の wall 256 秒、試行の wall 167 秒。出力の最後の行は `test-strategy-pivot-stub: OK (...)`。summary.json の要点:
   - (i) `stub_v2_type_rejected`: 1 行。shape `rejected_by_string`、v2 の文書 task、version 2、key `strategy:c11-pilot:v2`。returned 1 行:
     「戦略の文書の検査で承認の要求を受け付けず、決定にせず書き手の次の run に返しました（…）。理由: decision strategy-approve-v2: the strategy document
     fails celeris.strategy/1 (…; 1 violation(s)): strategy_invalid candidates[0].rejected_by: 欄の型・語彙が違う: invalid type: string "…", expected a
     sequence。期待: 証拠 id の文字列の並び。例 "rejected_by": ["ev-root-write-size-refute"]」。`rejected_decisions` `[]`、`later_runs` 1。
     op `rejected_unanswered` 0 行（代役が答えない rejected の決定は開いていない）。
   - (i) `stub_v2_check`: 1 行。checks before exit 1（violation `strategy_invalid`、path `candidates[0].rejected_by`）→ after exit 0（violations なし）。
     rewrote = 型に合わない版の sha256、sha256 は別の値、version 2、key `strategy:c11-pilot:v2`、error null。順は stub_v2_type_rejected →
     stub_v2_check → strategy_v2。
   - (ii) `strategy_v2`: option approve、sha256 = stub_v2_check の sha256、selected `raise-write-size` → `defer-dir-fsync`。文書 task の決定
     `strategy-approve-v2` は answered。`conflict_mentions` は events 0・decisions 0。raw と facts の文に `strategy_idempotency_conflict` が無い。
   - (iii) `stub_cos_v2_task`: status **done**、run は worker 3・reviewer 1（全部終わった）、unroutable の blocked 0。final review の判定 3 件が全部合格:
     criterion 0（stub reviewer）、1（`health: pass`）、2「reviewer(…): strategy_critic: ok (1 subject(s))」。『has two sha256』の判定は無い。
   - (iv) root_statuses `['failed', 'done']`、rules に `pc/review-failed/strategy-replan`・`pc/review-failed/strategy-next`・`pc/achieved`、
     `pc/review-failed/retry` は無い。strategy_v2（123.5 秒）の後に 2 本目の root（155.2 秒）。end=achieved、phase achieved、goal_grader o1 reached。
     代役の答えは 1 件（strategy_v2）、答えなかった問い 0。
   - (v) `pause_after_end` status 200（project_status paused）。`drain` waited 2.0 秒、timed_out `[]`。`runs_after_end`（drain の後、停止の後の最後の op）:
     end_utc `2026-12-11T13:50:47.287+00:00`、task_runs `[]`（案件の task の run 13 本のうち end の後に始まったもの 0）、chat_runs `[]`（CoS の chat run
     10 本のうち 0）、unparsed `[]`。
   - (vi) `grade/pilot-gate.json` の totals.gaps: usd_missing 0・run_usage_null 0・cos_usage_null 0・cos_drain_timeout 0・cache_missing 0。facts の
     drain.timed_out 0。gate の verdict は unknown・g7 pending（stub の facts は `usage.missing = tier=stub` で USD を出さない。今までどおり）。
   - summary.json と pilot-gate.json の写しは run の成果物 dir（`stub-e2e-summary.json`・`stub-e2e-pilot-gate.json`）に置いた。
2. `python3 -I -W ignore::ResourceWarning test_driver_usage.py -k test_strategy_rewrite_end_`（`scripts/dev/long-horizon-pilot` で）: exit 0、`Ran 7 tests`、OK。
3. `python3 -I -W ignore::ResourceWarning test_stub_cos.py`: exit 0、`Ran 35 tests`、OK。
4. `python3 -I -W ignore::ResourceWarning -m unittest discover -s scripts/dev/long-horizon-pilot -p 'test_*.py'`: exit 0、`Ran 222 tests`、OK（58.5 秒）。

## 提出時の検査
commit「pivot-fix4 stub-e2e: stub の手順に assert (i)〜(vi)（…）。driver は停止の後に一時 DB から end 後の run と文書 task の判定を raw に写す」の後、提出時の HEAD で実行した。
- `bash scripts/dev/test-affected.sh`: exit 0（check-health の試験 OK、`repo_health_gate: all checks passed`、`check-no-pattern-kill: ok`、
  long-horizon-pilot の単体試験 10 file が全部 OK（`test_driver_usage.py` は `Ran 46 tests`）、`test-git-seed: OK`、`test-stub-reviewer: OK`、
  `test-launcher-refusals: ok (7 refusals, cargo not started)`）。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0（Rust は変えていない）。
- `sh scripts/dev/progress-index.sh --check`: exit 0（ok）。`sh scripts/dev/check-doc-links.sh`: exit 0。`sh scripts/dev/check-adr-numbers.sh`: exit 0。
- `git diff --quiet "$CELERIS_WU_BASE" HEAD -- scripts/dev/long-horizon-pilot/pilot_gate.py scripts/dev/long-horizon-pilot/check_outcome.py scripts/dev/goal-loop-eval tests/fixtures/long-horizon`:
  exit 0（差分なし）。変えた path に approval-item5・rubric・prompt は無い。`collect_usage` の関数を base と HEAD で ast で比べた: 一致（`True`）。
- `sh "$CELERIS_WU_SCOPE_PATHS"`: driver.py・test-strategy-pivot-stub.sh・test_driver_usage.py・test_stub_cos.py とこの記録の 5 件だけ。

## 変えていないもの
C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・goal-loop-eval・評価器の prompt・rubric・`approval-item5.json`、`collect_usage`、
代役の答える規則、Rust、launcher（`long-horizon-pilot-llm.sh`）。

## 未解決事項
- 手順の (iii) が直す前に落ちることは、この WU では流し直していない（fix-critic の Rust を戻して build し直す必要がある）。直す前の結果は
  記録 [stub-writer.md](stub-writer.md) の「`stub_cos_v2_task`: status **failed**」と [fix-critic.md](fix-critic.md) の直す前の出力にある。
- op `runs_after_end` の end の時刻は driver が end を記録した時刻（`finish`）。controller が achieved を書いてから driver が読むまで（1 秒以内の
  poll）に始まった run は「end の前」に数える。pause はその後に呼ぶので、その間の run は D5 の対象の外（drain が待つ）。

## 提案
- closeout: runbook『pivot の再試行』の確かめの手順に、raw の op `runs_after_end` の `task_runs`・`chat_runs` が空であることを足す
  （実 LLM の再試行でも driver が書く）。

## 本番への移行
無し。変えたのは pilot の driver（一時 daemon の試行の raw に op を足す）と stub の手順の script・試験だけで、daemon・DB・config・skill に触れない。
