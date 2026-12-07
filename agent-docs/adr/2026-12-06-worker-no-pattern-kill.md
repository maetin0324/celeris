# ADR 2026-12-06: worker は名前の pattern で process を止めない（pkill の -P 以外・killall の既定禁止と検出）

- 日付: 2026-12-06
- 状態: 実装済み（task 01M96297AKJ4B744X1PW46R2Y0、WorkUnit soak-guard）
- 関連: ADR 2026-10-07-worker-no-subagents-no-llm-cli（D1 の `--disallowedTools`、D5 の検出、D6 の reviewer への受け渡し）、
  ADR-0048 D2（進行の正規化）、ADR 2026-11-04-project-controller §A4（CoS chat run の読取の枠）

## 1. 文脈

2026-11-06 の 24h soak（`scripts/dev/daemon-soak/`、4 条件の `daemon_soak.py run`）は、t=34,560 秒（9.6 時間）で止まった。
別 task 01M6QZ031R（RSS の調査）の worker が `pkill -f daemon_soak` を打ち、名前が一致した soak の 4 process が SIGTERM で
終わった（`agent-docs/progress/2026-11-06-phase5/n2.md`、`agent-docs/progress/2026-11-06-daemon-rss.md`）。

worker は共有 host で動く。`pkill -f <pattern>`・`pkill <name>`・`killall <name>` は「自分が起動した process」ではなく
「名前が一致する全 process」を止めるので、他 task の worker・soak・daemon・人の process を巻き込む。Claude Code の worker には
この形を止める既定の禁止が無く、codex・ACP の worker にも検出が無かった。既存の検出（D5）は subagent・LLM CLI・LLM API だけを見る。

## 2. 決定

### D1. claude-code の `--disallowedTools` に `Bash(pkill:*)`・`Bash(killall:*)` を常に入れる

- `task_worker::tool_policy::PATTERN_KILL_DISALLOWED_TOOLS = ["Bash(pkill:*)", "Bash(killall:*)"]`。
  `claude_code_disallowed_tools_value(deny_subagents)` は、この 2 つを常に返し、subagent の道具（ADR 2026-10-07 D1 の
  `Agent,Task,Workflow`）は `deny_subagents` のときだけ前に付ける。
- adapter は `--disallowedTools` を**常に** `extra_args` の後ろに付ける。`[adapters.claude_code] subagents = "allow" | "allow_cos"`
  （ADR 2026-10-07 D7）が外すのは subagent の道具だけで、pattern kill の禁止は外れない。pattern kill を許す設定は置かない。
- Claude Code の deny は先頭語の prefix でしか書けないので、`pkill -P <pid>` も Claude Code では止まる。自分が起動した process は
  `kill <pid>`（`$!` で控えた PID）か、process group（`kill -- -<pgid>`）で止める。

### D2. `inspect_command` が pattern kill を検出し、D5 と同じ経路で event に残す

- 区切った segment（ADR 2026-10-07 D5 と同じ `split_segments`）の先頭語（環境変数代入と `sudo`・`timeout` 等の包む語を剥がした語、
  basename で比べる）が
  - `killall` のとき、または
  - `pkill` で、引数に親 PID の指定（`-P <ppid>`・`-P<ppid>`・`--parent <ppid>`・`--parent=<ppid>`）が無いとき
  を違反 `ToolPolicyKind::PatternKill`（serde 名 `pattern_kill`、`matched` は `pkill` か `killall`）とする。
- `pkill -P "$pid"` は自分が起動した親の子だけを止める形なので検出しない（codex・ACP には D1 の deny が無く、この形は正当に使える）。
- 文中の言及（`git commit -m '... pkill -f daemon_soak ...'`、`grep -rn killall`、`echo`）は先頭語でないので検出しない。
- 検出は警告で run を止めない。adapter（claude-code・codex・ACP）は既存の `Event::WorkerPolicyViolation` に記録し、
  reviewer に `ReviewRequest.policy_violations` として渡る（ADR 2026-10-07 D5/D6 と同じ経路。新しい event・port は無い）。
  reviewer の前置きは pattern kill も「共有 host の他人の process を止めうる」違反として説明する。
- CoS chat run の読取の枠（`CosInlineBudget`、§A4）は LLM の起動（subagent・LLM CLI・LLM API）だけで止める。pattern kill は
  D1 の deny で止まり、検出は event に残る。枠の拒否の理由 `cos_llm_launch_refused` に pattern kill を混ぜない。

### D3. 範囲の外（今回は扱わない）

- `kill $(pgrep -f x)`・`pgrep -f x | xargs kill`・`kill -- -1` は検出しない。`pgrep` 自体は読むだけで正当に使うため、
  組み合わせの判定は近似では誤検出が多い。必要になったら別の ADR で決める。
- `split_segments` は引用の中身を追わない（ADR 2026-10-07 D5 と同じ近似）。引用の中に `;`・`(` 等があり、その直後に
  `pkill` が来る文は誤検出しうる。検出は警告なので run は止まらない。
- soak の起動の手順と、repo の試験の後片付けが自分の PID だけを止めることは、同じ task の WorkUnit soak-procedure が扱う。

## 3. 結果

- `pkill -f daemon_soak` は Claude Code の worker では道具の時点で拒まれ、codex・ACP の worker では event と reviewer の前置きに残る。
- 試験: `crates/task-worker/src/tool_policy.rs` の `pattern_kill_*`（検出する形・しない形・disallowed の値）、
  `crates/task-worker/src/claude_code/tests.rs` の disallowed の argv の試験。
