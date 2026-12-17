---
title: pivot-fix8 adr — 8 回目の止まりの原因 (a)〜(d) の code の位置と (d) の trigger・escalate の理由の調査
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
completed: 2026-12-16
updated: 2026-12-16
---
# pivot-fix8 adr（WU、調査と ADR 付記）

完了日: 2026-12-16。実 LLM の C11 new の 8 回目（raw `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-done-20261216T0842Z`、
exit 3）の止まりの原因 (a)〜(d) を code の file:line・raw の ops と facts・会話記録で確かめ、直し方を ADR
`agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の末尾の「付記 2026-12-16（pivot-fix8）」D1〜D5 に書いた。
code（`crates/`・`control-ts/`・`scripts/`）は変えていない。行番号は WU の基準（`$CELERIS_WU_BASE`）の木のもの。
試行は seed で呼ぶ（s1 は end `wall_limit`・7206 秒、s2 は end `blocked`・767 秒）。試行の id（16 桁の hex）は進捗の索引の検査が
commit hash と区別できないので書かない。会話記録からは秘密（認証の header・credential の値）を写していない。

## 実装前 brief

1. 根本原因: (a) worker の run の PATH に daemon と同じ build の celerisctl が無い。(b) 返した理由が次の run の prompt に入らず、
   文書の検査は serde の最初の誤りで止まる。(c) retry の上限で認可の問いになる（代役は答えない）。(d) 次の版の文書 task が失敗した
   root の子なので、その文書が旧 root の途中評価の trigger になる。詳細は下の節。
2. 責務 owner: (a) launcher の build と `RunAdapterPrep`、(b) dispatcher の前回の run の節と `task_core::strategy::parse_document`、
   (d) controller の規則 6b（`control-ts/src/domains/project_controller.ts`）。
3. 既存の再利用先: `path_with_first`、`previous_check_failure_lines` と prompt の節、`hint::FIELDS`、規則 9 の `replanOf`。
4. 選択肢と採った案: ADR 付記 pivot-fix8 の各 D と「却下した案」。
5. 新しい状態・分岐・fallback・port: この WU では無し（文書だけ）。
6. 撤去対象: この WU では無し。実装の unit が撤去するものは ADR 付記の各 D に書いた。
7. 不変条件: この WU は code を変えない。`git diff --name-only "$CELERIS_WU_BASE"` が `agent-docs/` だけであることを確かめた。

## (a) 書き手が daemon と同じ build の `celerisctl strategy check` を流せない

- launcher は celerisctl を build しない: `scripts/dev/long-horizon-pilot-llm.sh:124-125` の `cargo build` は `celeris`・`script-deploy`・
  `celeris-campaign` の 3 つだけで、`:126` の `bin="$CARGO_TARGET_DIR/debug"` の下に celerisctl はできない。
- worker の run の env は PATH を変えない: `crates/task-dispatch/src/dispatcher/worker_task.rs:16-31` の `RunAdapterPrep` の欄は
  `env`（`CARGO_TARGET_DIR`）・`followups_env`・`work_unit_env`・`run_tmp_env`・`container`・`permission_mode` だけで、`:42-70` の
  `prepare_run_adapter` はこの 4 つの env を重ねるだけ。`:608-615` で組む `prep` にも PATH は無い。local の host の判定は `:496`
  （`container_plan.is_none() && remote.is_none()`）、run の tmp も local の host だけ（`:597`）。
- daemon の exe の dir を PATH の先頭に置くのは CoS の run だけ: `crates/task-dispatch/src/dispatcher/cos_chat/launch.rs:51-68` の
  `cos_run_env` が `std::env::current_exe()` の dir を `path_with_first`（`:77-87`）で PATH の先頭に足す。
- stub は driver が build した path を直に渡す: `scripts/dev/long-horizon-pilot/driver.py:650-668` の `build_celerisctl` が
  `cargo build -p celerisctl` の `executable` を返し、`:1986-1987` で `--stub-pivot` のときだけ `a.celerisctl` に入れる。stub の書き手は
  PATH を引かないので、(a) は stub の試験では出ない。
- 会話記録（`~/.claude/projects/-tmp-long-horizon-pilot-JRmeTF-C11-new-s2-ws-01M9YZT3W0K338XTGTND2RK7NS-repos-trial-repo/` の 6 本）:
  書き手の `celerisctl strategy check` は 6 本とも `error: unrecognized subcommand 'strategy'`（exit 2）。書き手が確かめた
  `~/.local/bin/celerisctl` は `/local/celeris/state/current/bin/celerisctl`（本番 release）への symlink だった。

## (b) 返した理由が次の run に届かず、違反が 1 回に 1 件しか返らない

- 返した理由は outcome の文だけ: `crates/task-core/src/decision.rs:664-672` の `RETURNED_PREFIX`・`returned_outcome`。atomic の run は
  `crates/task-dispatch/src/run_settlement/task_run.rs:232` の `settle_task_run_decisions` の `:242-257` で、上限の前なら
  `error(retryable=true): <理由>` の outcome の retry、leaf の run は `crates/task-dispatch/src/run_settlement/work_unit.rs:286-305` の
  `return_to_writer` が outcome にだけ書く。outcome は `Event::WorkerFinished { run_id, outcome }`（`crates/task-core/src/model/events.rs:446-449`）に残る。
- 前回の run の節は WU の check の不合格だけ: `crates/task-dispatch/src/dispatcher/work_units.rs:1913-1945` の
  `previous_check_failure_lines` は `Event::WorkUnitChecksFailed` だけを読み、呼び出しは WU の run の `:1596` だけ。欄は
  `crates/task-worker/src/protocol.rs:1020` の `WorkUnitPromptContext` の `previous_check_failures`（`:1053`）、節は
  `crates/task-worker/src/claude_code/prompt.rs:213`・`:283-300`「前回の run の check の不合格」。atomic の run の RunContext は
  `work_unit` を持たない（例 `crates/task-dispatch/src/cos_context.rs:242` の `work_unit: None`）ので、この節も出ない。
- 会話記録: s2 の書き手の最初の 3 本の prompt（最初の user message）は同じ長さ（JSON で 16639 字）で、返した理由を含まない。
  4 本目以降が長いのは CoS のコメント（「書き直しの指示（CoS）」）が入ったためで、違反の文はそのコメントの中にだけある。
- 違反は serde の最初の誤りで止まる: `crates/task-core/src/strategy/mod.rs:650-660` の `validate_document` は `parse_document`（`:690-`）
  が `None` を返すと意味の検査（`CHECKS`）を走らせない。`parse_document` は必須の欄の欠け（`REQUIRED`、`:721-733`）は全部返すが、
  型の誤りは `serde_json::from_value::<StrategyDocument>`（`:735-`）の最初の 1 件だけで、しかも欠けが無いときだけ返す。期待する型と
  例の表は `crates/task-core/src/strategy/hint.rs:7` の `FIELDS`、文は `:437` の `expectation`。
- s2 の返しの順（CoS の会話記録 `-s2-cos-threads-01M9YZH6VJXNBQ73YJ3J62EF9G-workspace`）: `evidence[0].kind`（欄が型に無い）→
  `evidence[0].observed_at`（欠け）→ `actor.id`（成果物を記録した run の id と違う。serde の後の意味の検査）。

## (c) max_retries を使い切ると認可の問いになる

- `crates/task-dispatch/src/run_settlement/task_run.rs:250-253`: 返した run が `attempts >= max_retries` なら `Trigger::WorkerQuestion` と
  `crates/task-dispatch/src/execution_scheduler.rs:120-125` の `returned_cap_question`（「書き直しを続ける／分割し直す（replan）／中止」）。
- 代役は答えない: `scripts/dev/long-horizon-pilot/driver.py:477` の `APPROVAL_SUBJECT`（`strategy/<id>/v<n>.json（sha256:…）`）に当たる
  承認の要求だけに答え（`:1312`）、この問いの文には当たらない。この task はこの条件を変えない。
- s1 はここで壁時計の上限（7206 秒）まで待った（ops の end `wall_limit`、phase `waiting`）。s2 では retry の上限の問いが 3 回出て
  （受信箱の件 01M9Z02Y84GB2NSV6Z3VX80JAV・01M9Z04VHPPZX83D723S9MQG6Q・01M9Z06F3YFVTQR6JG6BR44DGA）、CoS がそのたびにコメントを書き
  （会話記録の 08:39:33Z・08:40:29Z・08:41:20Z）、その後に書き手の run が始まった（08:39:54Z・08:40:50Z・08:41:45Z）。

## (d) s2 の 708 秒の途中評価の trigger と escalate の理由

### raw で確かめたこと

- ops（s2）の state: 127.1 秒 `waiting`（roots `failed`）→ 708.5 秒 `active` → 732.6 秒 `blocked`。rules は `pc/outcome-open`・
  `pc/review-failed/strategy-replan`・`…/waiting` 3 回・`pc/checkpoint/evaluate`・`pc/checkpoint/act` の順。
  `open_decisions_at_end` の `decisions` は `[]`（問いは決定の行でなく controller の escalate の問い）。
- facts（s2）: `questions` は `checkpoint:01M9Z06T45VM0QFHC3K1K9CAG1` の 1 件。invocations の reviewer で費用が 0 でないのは
  708 秒の 1 本（0.1104142 USD）だけで、これが途中評価の run（reviews の `reviewer_runs` の最後 01M9Z06T6E5JT29KWFZYJ1H4Y2）。
  730 秒の worker は 3 件目を直す書き手の run。
- 受信箱の件（CoS の会話記録 `-s2-cos-threads-01M9YZH6N8NYJW70K1S36RP0HT-workspace`、08:42:18Z の prompt）: notice
  「案件 … の controller が人の判断を待っています（explicit_human）」、本文「strategy root 01M9YZJ9Y21V1WJ3AKHDTZ3TYJ の途中評価
  （判断 01M9Z06T45VM0QFHC3K1K9CAG1、checked）が人の判断を求めた。…問いの key: checkpoint:01M9Z06T45VM0QFHC3K1K9CAG1」。

### code で確かめたこと

- 次の版の文書 task は失敗した root の子: controller の規則 9 の strategy-replan の依頼文が「次の版の文書 task を root の子
  （body に "parent":"<root>"）に起票する」と書く（`control-ts/src/domains/project_controller.ts:1205-1212`）。s2 の CoS は
  その指示どおり文書 task 01M9YZT3W0K338XTGTND2RK7NS を root 01M9YZJ9Y21V1WJ3AKHDTZ3TYJ の子に起票した（会話記録 08:34:44Z）。
- 旧 root の checkpoint は root の subtree の戦略の文書を集める: `crates/task-ops/src/project_snapshot.rs:755-800`
  （`collect_documents` を root と子孫の `ArtifactProduced` に当て、直下の子の遷移も `children` に入れる）。
- 反証の trigger: `crates/task-core/src/parent_checkpoint.rs:390-418` の `refute_triggers` は、参照の版（v1）より新しい版の文書の
  refute の証拠のうち v1 に無い id ごとに `refute:<strategy>:v<n>:<id>` を作る。文書は `read_document`（`:376-380`）が serde で
  `StrategyDocument` に読めたときだけ数える。trigger の全体は `triggers`（`:248-305`。種類は `children`・`child_failed`・`refute`・`budget`、`:223-229`）。
- 規則の順: 規則 6（`s.waits`、`project_controller.ts:931`）→ 規則 6b（`:947-972`、due があり実行中の評価の無い root を
  `pc/checkpoint/evaluate`）→ 規則 7 以降 → 規則 9 の strategy-replan の待ち（`:1226`）。6b が 9 より前なので、旧 root に due が
  1 件でも立てば待ちより先に評価が起きる。
- 評価の写し: 規則 1d（`:787-850`）は表 `allowed` に replan があれば replan、無く escalate があれば `category: "explicit_human"`・
  `question_key: checkpoint:<判断 id>` の escalate（`:818-836`、規則 `pc/checkpoint/act`）。表は
  `parent_checkpoint.rs:1154-1177` の `allowed_actions`: 記録が `checked` のとき escalate だけになるのは next が `ask_human`、または
  verdict が `off_track`・`unknown` で next が `continue` の行（`:1173-1175`）。pivot・識別実験なら replan が先に選ばれる。

### 結論（推定と未確認）

- trigger の種類: `refute` と推定する。根拠: (1) 文書 task は root の子なので v2.json は旧 root の subtree の文書になる。
  (2) 1 回目と 2 回目の返しの文書は serde で読めない誤り（型に無い欄・欠け）で、`read_document` は `None` を返す。127〜697 秒の
  間 due が立たなかったことと合う。(3) 3 回目の返し（`actor.id`）は serde の後の検査なので、そのとき初めて文書が読め、v2 の
  refute の証拠（s2 の文書の `evidence` の stance refute の要素。CoS の指示も stance refute）が v1 に無い id として trigger になる。
  675 秒の書き手の run の直後、697〜708 秒に評価が起きたことと合う。
- 未確認: 評価の判断の行の `triggers`（判断 01M9Z06T45VM0QFHC3K1K9CAG1 の `ProjectAction::Evaluate`）は raw に無く、一時 DB は消えた。
  3 回目の文書の `ArtifactProduced` が記録されたこと（`actor.id` の文が「成果物を記録した run」と比べたことからの推定）。
  `budget`（root の木の token。文書 task の run も root の木に入る）が同時に立っていたか。root の `max_tokens` と 697 秒の木の
  token は raw に無い。`child_failed`・`children` は、文書 task が 730 秒にも run を始めているので終端に達していなかったと推定するが、
  DB の遷移は未確認。
- escalate の理由: 記録は `checked`（受信箱の件の本文）で、表から escalate だけが許される行は「next `ask_human`」か
  「verdict `off_track`・`unknown` と next `continue`」の 2 つ。どちらだったかは未確認（評価の記録は一時 DB の木の中にあり、
  途中評価の run の会話記録は `~/.claude/projects/` の s2 の dir に無い）。control-ts の規則は `project_controller.ts:818-836`
  （`pc/checkpoint/act` の escalate、category `explicit_human`）。

## 直し方

ADR `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の「付記 2026-12-16（pivot-fix8）」の D1〜D5。試験の接頭辞は
`worker_strategy_check_`（D1・D4）・`returned_reason_next_run_`（D2）・`checkpoint_during_next_version_`（D3）・`open_waits_at_end_`（D5）。

## 証拠（提出時の HEAD で実行）

- `git diff --name-only "$CELERIS_WU_BASE"`: `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` と
  `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix8/adr.md` の 2 件だけ（`crates/`・`control-ts/`・`scripts/` は不変）。
- `sh scripts/dev/progress-index.sh --check` と `bash scripts/dev/check-doc-links.sh`: 結果は WU の result.json の evidence に書く。
- cargo の試験・clippy・fmt は code を変えていないので走らせていない。

## 未解決事項

- (d) の trigger の種類と評価の next は未確認のまま。D3 は trigger の種類によらず、次の版を頼んだ旧 root の評価を出さない条件にした。
- (d) の確認のため、D5 の op に controller の評価の判断の `triggers` を足すかは、実装の unit（open-waits）の範囲の外として残す（提案 1）。

## 提案

1. driver の終わりの op（D5）か `rules` の欄に、`pc/checkpoint/evaluate` の判断の `triggers` を写す（次の止まりで trigger を確かめられる）。
   この task の受け入れ条件に無いので、人か次の段が決める。
