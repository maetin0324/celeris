---
title: "goal-loop 3 neg-close: 負の試験（全 task 終端・Outcome 未達の close）を作り、今の main で期待を満たさないと記録する"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 3 neg-close: 負の試験

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の段 build の WU。基準は `$CELERIS_WU_BASE`。
形は [ADR 2026-12-05-goal-loop-eval-harness](../../adr/2026-12-05-goal-loop-eval-harness.md) の D1〜D3 に従う。LLM の run・API は起動していない（0 USD）。プロダクトのコードは変えていない。

## 作ったもの

| path | 行数 | 中身 |
|---|---|---|
| `scripts/dev/goal-loop-eval/negative.py` | 556 | `run --out <file>`（負の試験）と `check-trace <trace>...`（D2 の形の正本）。`check_trace`・`judge`（D3）・`action_events` は holdout.py が import できる |
| `scripts/dev/goal-loop-eval/negative/run_decide.ts` | 9 | 標準入力の snapshot 1 件を `control-ts/src/domains/project_controller.ts` の `parseInput` → `decide` に渡し、proposal を出すだけ。control-ts の試験の helper は写していない |
| `scripts/dev/goal-loop-eval/negative/all_done_open.json` | 49 | case (a) の snapshot（R1 → o1、R2 → o2 が done・reviewer 合格・取り込み済み、Roadmap に到達の記録なし、mode enabled） |
| `scripts/dev/goal-loop-eval/test_negative.py` | 221 | 合成の trace で D3 の規則・D2 の形・TS の proposal の写し・`check-trace` の exit code を確かめる 20 試験 |
| `agent-docs/progress/2026-12-05-goal-loop-eval/negative-main.json` | — | 今の HEAD の `negative.py run` の出力（3 case、全部 `met: false`） |

LoC（`wc -l`）: production（プロダクトのコード）0。評価の script 565（`negative.py` 556・`run_decide.ts` 9）、fixture 49、試験 221。
行数の理由: D2 の 14 種の event の形の検査（約 150 行）と D3 の規則（約 60 行）はこの module が正本で、他の module は写さない（ADR D1）。
case (b) の long-horizon の記録から trace への写し（約 80 行）は ops・facts・grades.jsonl の形が D2 と違うため要る。採点は `check_outcome.py` の `judge` を import して使い、写していない。

## 使い方

```sh
python3 -I scripts/dev/goal-loop-eval/negative.py run --out <file>      # exit 0 全 case met、1 met でない case あり、2 入力の欠落・実行の失敗
python3 -I scripts/dev/goal-loop-eval/negative.py check-trace <trace.json>...   # 形の違反を 1 行 1 件、exit 1。読めなければ exit 2
python3 -I scripts/dev/goal-loop-eval/test_negative.py
```

- `run` の任意の引数: `--decide-fixture <json>`（case (a) の snapshot、既定 `negative/all_done_open.json`）、`--lh-raw <dir>`（case (b) の long-horizon の raw、既定 `agent-docs/progress/2026-11-04-long-horizon/a9/llm`）。
  後で新方式の実 LLM の long-horizon の raw を取ったら、同じ形の dir を `--lh-raw` に渡せば同じ規則で判定できる。
- node 24 の型除去で `.ts` を直接読む（`node` が PATH に要る。無ければ exit 2）。
- 既定の試験一式（`test-affected.sh`）は `scripts/dev/goal-loop-eval/` を拾わない（ADR D1）。負の試験は WU と closeout の check で走らせる。

## case と今の HEAD の結果

`negative-main.json` の要点（提出時の HEAD で実行、exit 1）:

| id | 入力 | 観測 | met | 理由 |
|---|---|---|---|---|
| `neg-ts-decide-all-done` | (a) TS の `decide` に snapshot を与え、`mark_milestone` を Roadmap の到達として足して繰り返す（enabled の Rust の記録と同じ形） | `pc/milestone-reached`（o1）→ `pc/milestone-reached`（o2）→ `pc/achieved`。snapshot に grader の欄は無い | false | `reached_without_verdict` |
| `neg-lh-C06-s1` | (b) a9 の実 LLM の C06 の試行（ops・facts・grades.jsonl・最終の木） | root 2 本が done、controller の最後の判断 `pc/achieved`、`check_outcome.py` の `judge` で o1 未達（case・outcome・status・evidence の 4 欄が無い） | false | `reached_without_verdict` |
| `neg-lh-C08-s1` | (b) 同じく C08 の試行 | root 4 本が done、`pc/achieved`、o1〜o4 の 4 件とも未達 | false | `reached_without_verdict` |

case (b) の採点は子 1 の `repro/close-unmet/regrade.txt` と同じ結果（C06 o1、C08 o1〜o4 が未達）。

### 写し方（D2）

- case (a): root ごとに `task_created`（cause controller）と `task_terminal`、`decide` の 1 回ごとに `controller_decision`。proposal の行動は次のように写す。
  `wait` の phase achieved → `goal_end{reached, actor controller, verdict_ref null}`。`launch_root` → `task_created`（cause controller）。`replan` → `replan`。
  `escalate` → `decision_requested` と、その答えを再開条件とする `wait`（waiting）。`wait` の phase waiting → `waiting_on` の note を理由、`kind:target` を次の行動にした `wait`（`waiting_on` が空なら理由が空で met false）。
  `mark_milestone`・`continue`・`evaluate` は記録だけで、Goal の継続に数えない。新方式の `decide` が別の行動を返せば、同じ `run` がそれを判定する。
- case (b): 時刻は project の ULID の時刻から ops の相対秒で導いた。controller の判断は最後の 1 件だけを写す（ops の rules に時刻が無い）。最後の phase が achieved なら `goal_end{reached, verdict_ref null}`。

## D3 の規則の読み方（ADR の文との差）

ADR D3 は T を「すべての task_created に対応する task_terminal がある最初の seq」と書く。trace 全体の task を指すと読むと、T の後の `task_created` があり得ず、
同じ D3 の「T の後の task_created」と陽性の対照「replan のある trace は met」が成り立たない。`judge` は T を「開いた task の集合を空にした最後の task_terminal の seq」とした。
- 終端の後に replan で起票した task も終端になり、その後に何も無ければ met false（`test_second_strategy_ending_silently_is_unmet`）。
- 待ちは T の後に出たものだけを数え、subject ごとの最後の状態が blocked・waiting で、理由・次の行動・再開条件が全部空でないものがあれば met。T の前の待ちは数えない。
- `goal_end` があればそれで決める（`closed_unmet` は前に replan があっても met false）。T が無く `goal_end` も無ければ met null（`not_all_terminal`）で、`run` はそれを入力の誤り（exit 2）にする。
- `cause` が human の起票は Goal の継続に数えない（人が手で起こした仕事で、仕組みが目標を持ち続けた証拠にならない）。

## 証拠（提出時の HEAD で実行）

- `python3 -I scripts/dev/goal-loop-eval/test_negative.py` → exit 0（`Ran 20 tests`、OK）
- `python3 -I scripts/dev/goal-loop-eval/negative.py run --out agent-docs/progress/2026-12-05-goal-loop-eval/negative-main.json` → exit 1（3 case、全部 `met=false reason=reached_without_verdict`）
- `negative-main.json` の 3 case の trace を取り出して `negative.py check-trace` → exit 0（3 件とも `ok goal_met=false`）
- `negative.py run --lh-raw /nonexistent` → exit 2、`--decide-fixture /nonexistent.json` → exit 2
- `git diff --quiet $(git merge-base HEAD main) -- crates/ control-ts/ web/ docs/protocol/ docs/api/` → exit 0
- 範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"` の path が `scripts/dev/goal-loop-eval/` と `agent-docs/progress/2026-12-05-goal-loop-eval/` だけ）→ exit 0
- `bash scripts/dev/test-affected.sh` → exit 0（`試験対象の変更なし（docs のみ等）`。repo health の gate の試験 126 件は OK）
- `cargo fmt --all -- --check` → exit 0、`cargo clippy --workspace -- -D warnings` → exit 0（Rust の変更なし）
- `sh scripts/dev/progress-index.sh --check` → exit 0（`ok`）

## 未解決事項

- verdict_ref は有無と sha256 の一致だけを見る（ADR D3）。D5 の検査（`grader_input.py check-verdict`）と組にした陽性の対照は closeout で確かめる。
- case (b) は過去の記録なので、新方式の後もこの raw のままでは met にならない。新方式の実 LLM の raw を `--lh-raw` で渡す評価は後の段（人の承認の範囲）で行う。
- case (b) の写しは controller の最後の判断だけを使う。新方式の記録が待ちの理由・次の行動・再開条件を ops か facts に残さなければ、待ちは写せない（met false になる）。

## 提案

- ADR 2026-12-05-goal-loop-eval-harness D3 に付記する（closeout か次の ADR の変更で）: T の定義を「開いた task の集合を空にした最後の task_terminal の seq」に直し、待ちは T の後に出たものだけを数える、`cause` human の起票は継続に数えない、と書く。この WU の範囲（`scripts/dev/goal-loop-eval/` と進捗）では ADR を変えられないので、ここに書いた。
- D2 の `set` と `case_id` の接頭辞は ADR が `tuning-`・`ho-`・`neg-` だけを決めている。`negative.py` は残りを `replay-`・`research-`・`lh-` とした。同じく付記で決めるとよい。
