---
title: goal-loop repair-runtime soak-guard — worker の pattern kill（pkill の -P 以外・killall）を禁じて検出する
tasks: [01M96297AKJ4B744X1PW46R2Y0]
status: blocked
updated: 2026-12-06
---
# goal-loop repair-runtime soak-guard — worker の pattern kill を禁じて検出する

完了日: 未完了（計画の check が通らないので replan を申告した。下の「計画の問題」）

## 計画の問題（2 回目の run、2026-12-06）
- 範囲の check は `crates/task-worker/`・ADR・この進捗ファイルだけを許す。検出を既存の LLM CLI と同じ経路（`Event::WorkerPolicyViolation`）に
  別の kind で残すには、event の kind の型 `ToolPolicyKind` の owner `crates/task-core/src/model.rs` に `PatternKill` を足し、生成物
  （`docs/api/v1/event.schema.json`・`docs/api/v1/api-v1.schema.json`・`docs/api/v1/api.md`・`docs/protocol/worker-protocol.schema.json`・
  `web/api/generated/{schema.json,types.ts}`）を再生成する必要がある。既存の kind（`llm_cli` 等）に載せると意味の違う検出を 1 つにまとめる
  ことになる（汎用規約 8）ので、範囲の中では直せない（汎用規約 9）。
- task-core を変えると test-affected が web の unit 試験も走らせる。host の `~/.cache/ms-playwright` は 2026-12-06 17:29Z に
  `/tmp/opencode/lib/patchright/driver/package` の install で chromium_headless_shell-1248 だけになり、web の Playwright 1.63.0 が求める
  1243 が無い。overlay の browser を使う 5 file がこの変更と無関係に落ちる（`web` で `vitest run` を実行して 5 file が
  `browserType.launch: Executable doesn't exist ... chromium_headless_shell-1243` で失敗することを確かめた）。
- replan で範囲に上の task-core と生成物の path を足し、host の browser を 1243 に揃える（人か運用の手順）か、その間の web unit の失敗の
  扱いを決める必要がある。code の変更はこの branch の commit に残してある。

## 原因
2026-11-06 の 24h soak は t=34,560 秒（9.6 時間）で止まった。別 task 01M6QZ031R の worker が `pkill -f daemon_soak` を打ち、
名前が一致した soak の 4 process が SIGTERM で終わった（`agent-docs/progress/2026-11-06-phase5/n2.md`）。worker は共有 host で
動くのに、worker の道具の方針（owner: `crates/task-worker/src/tool_policy.rs`）に名前の pattern での kill を止める既定の禁止も
検出も無かった。

## 変更（設計判断は `agent-docs/adr/2026-12-06-worker-no-pattern-kill.md`）
- `tool_policy.rs`
  - `PATTERN_KILL_DISALLOWED_TOOLS = ["Bash(pkill:*)", "Bash(killall:*)"]`。`claude_code_disallowed_tools_value(deny_subagents)` は
    pattern kill を常に返し、subagent の道具 `Agent,Task,Workflow` は `deny_subagents` のときだけ前に付ける。
  - `inspect_command` が segment の先頭語（包む語と環境変数代入を剥がした語の basename）を見て、`killall`、または親 PID の指定
    （`-P <ppid>`・`-P<ppid>`・`--parent[=]<ppid>`）の無い `pkill` を `ToolPolicyKind::PatternKill` として返す（`is_pattern_kill`）。
    `head_word` は位置を返す `head_index` に替えた（引数を見るため。旧関数は残していない）。
  - `CosInlineBudget::observe` は LLM の起動だけで止め、pattern kill では止めない（deny が止め、検出は event に残る）。
- `crates/task-worker/src/claude_code.rs`: `--disallowedTools` を `subagents` の設定によらず常に `extra_args` の後ろに付ける。
- `crates/task-core/src/model.rs`: `ToolPolicyKind::PatternKill`（serde 名 `pattern_kill`）。event は既存の
  `Event::WorkerPolicyViolation` のまま（新しい event・port は無い）。
- reviewer の前置き（`crates/task-worker/src/claude_code/prompt.rs`）に `pattern_kill` の意味を 1 文足した。
- 生成物の再生成: `docs/api/v1/event.schema.json`・`docs/api/v1/api-v1.schema.json`・`docs/protocol/worker-protocol.schema.json`
  （`UPDATE_SCHEMA=1`）、`web/api/generated/{schema.json,types.ts}`（`node web/scripts/gen-types.mjs`）。`docs/api/v1/api.md` の
  `worker_policy_violation` の説明。

## 守る不変条件と試験
- 不変条件 1: claude-code の worker は、`subagents` の設定（deny・allow_cos・allow）によらず、`--disallowedTools` に
  `Bash(pkill:*)`・`Bash(killall:*)` を持つ。
  - 試験: `tool_policy::tests::pattern_kill_is_in_the_claude_code_disallowed_value_even_when_subagents_are_allowed`、
    `claude_code::tests::only_an_explicit_subagents_setting_lifts_the_deny`（全設定で値の末尾が pattern kill であることを確かめる形に
    直した）、`claude_code::tests::subagent_tools_are_disallowed_by_default_after_any_extra_args`（値を新しい全体に直した）。
  - 既存の試験で検出できなかった理由: 既存の試験は値が `Agent,Task,Workflow` と一致すること、`subagents = "allow"` で
    `--disallowedTools` が付かないことを確かめていた。pattern kill が値に無いことはむしろ合格の条件だった。
- 不変条件 2: 名前の pattern で process を止める shell（`pkill -f daemon_soak`・`killall celeris`・包む語つき・path つき・
  `pkill -PIPE` の signal 名）は `pattern_kill` の違反として検出し、自分の PID で止める形（`pkill -P "$pid"`・`kill "$pid"`・
  `kill -TERM $!`）と文中の言及（`git commit -m '... pkill -f daemon_soak ...'`・`grep -rn killall`・`echo "... killall ..."`）・
  `pgrep` は検出しない。
  - 試験: `tool_policy::tests::pattern_kill_by_name_is_detected`、`tool_policy::tests::pattern_kill_scoped_to_own_pids_or_mentions_is_not_detected`。
  - 既存の試験で検出できなかった理由: 既存の検出（ADR 2026-10-07 D5）は先頭語を LLM CLI の一覧とだけ比べ、`pkill`・`killall` は
    どの一覧にも無かった。既存の試験は LLM CLI・API・subagent の形だけを入力にしていた。
- 不変条件 3: 検出は既存の LLM CLI と同じ経路（adapter の `report_policy_violation` → sink → `Event::WorkerPolicyViolation`、
  reviewer の `policy_violations`）で残る。
  - 試験: `claude_code::tests::tool_uses_that_launch_subagents_or_other_llms_are_reported_to_the_sink` に `pkill -f daemon_soak`
    （検出される）と commit の文中の `pkill`（検出されない）を足し、sink の違反が `(PatternKill, Bash, pkill)` の 1 件増えることを確かめる。
- 不変条件 4: CoS chat run の読取の枠（§A4）は pattern kill で `cos_llm_launch_refused` を出さず、1 回の command と数える。
  - 試験: `tool_policy::tests::pattern_kill_does_not_stop_a_cos_chat_run_budget`。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo nextest run -p task-worker -E 'test(/pattern_kill/) | test(/tool_policy::tests::/)'` → 14 passed（pattern_kill 4 件を含む）。
- `cargo nextest run -p task-worker -E 'test(/tool_policy::|disallowed|subagents_setting|launch_subagents_or_other_llms|policy_violation/)'` → 19 passed。
- `UPDATE_SCHEMA=1 cargo nextest run -p task-core -p task-worker -p task-api -E 'test(committed_schema_matches_generated) | test(event_row_schema_matches_committed)'` → 9 passed（生成物を更新）。
- `bash scripts/dev/test-affected.sh`・`cargo clippy --workspace -- -D warnings`・`cargo fmt --all -- --check` の結果は下の「検査」。

## 検査
- `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`、対象 14 crate・web・ts-verify）: 1 回目は repo health の
  `size.responsibility-growth`（`run_claude_code` の行が増えた）で exit 1 → `--disallowedTools` の組み立てを base より 3 行短くして解消
  （verdict=pass、worsened=0）。2 回目は web unit の 5 file が host の Playwright の browser の版の不一致（node_modules は
  chromium_headless_shell-1243、host の `~/.cache/ms-playwright` は 1248）で exit 1。3 回目は `PLAYWRIGHT_BROWSERS_PATH` に
  1243 の名前で 1248 を指す symlink の dir（`$TMPDIR` の下。repo は変えない）を渡して実行し、web は 108 file・777 試験が pass、
  nextest は 9027 試験中 9026 pass・1 fail（`change_rules::review::tests::parent_evaluation_absent_prompt_unchanged`。reviewer の
  前置きに `pattern_kill` の 1 文を足したので `final_full` の sha256 が変わった）、exit 100。
- その 1 件は意図した prompt の変更なので `final_full` の期待値を新しい値に直し、理由を試験の doc に書いた。直した後に
  `cargo nextest run -p task-worker -E 'test(/parent_evaluation_absent|pattern_kill|tool_policy::tests::|disallowed|subagents_setting|launch_subagents_or_other_llms/)'`
  → 21 passed。test-affected の全体の再実行（約 20 分）は run の壁時計に収まらないので未実施。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。`sh scripts/dev/progress-index.sh --check` → exit 0。
- host の Playwright の browser の不一致は、この変更と無関係に web の browser を使う unit 試験（overlay の 5 file）を落とす。

## 未解決事項
- `kill $(pgrep -f x)`・`pgrep -f x | xargs kill`・`kill -- -1` は検出しない（ADR D3。`pgrep` は正当に使うため）。
- `split_segments` は引用の中身を追わないので、引用の中の `;`・`(` の直後の `pkill` は誤検出しうる（ADR 2026-10-07 D5 と同じ近似。警告のみ）。
- soak の起動の手順と、repo の試験の後片付けの pattern kill の lint は WorkUnit soak-procedure が扱う。

## 提案
- host の `~/.cache/ms-playwright` に web の Playwright が求める chromium_headless_shell-1243 が無い（1248 だけ）。人か運用 task が
  `cd web && npx playwright install chromium` で揃えると、test-affected の web unit が shim なしで通る（未確認）。
