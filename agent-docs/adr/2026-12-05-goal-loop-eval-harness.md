---
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
---
# ADR 2026-12-05: goal-loop の評価の土台 — 正規化した trace・負の試験・失敗パターン・成果物を読む grader の入力・封をした holdout・指標の記録を scripts/dev/goal-loop-eval/ の独立した CLI に置く（LLM 0、プロダクトのコードは変えない）

- 日付: 2026-12-05
- 状態: Accepted
- 関係: goal-loop 親 01M9297Q5X48W0KRTP7Q02MFMS（戦略実行基盤の実用化）の子 3 01M9297Q6M1VDC601S2WPFB1CV の WU eval-adr。
  子 1 01M9297Q66MS329DFNS1R0QBN4 の監査 `goal-loop-audit.md` の §4（到達を阻む原因の 1 位・2 位）と §6（全 task 終端・Outcome 未達の close の再現）、
  その raw `artifacts/repro/`（`close_unmet_achieved.ts`・`close-unmet/regrade.txt`・`r1_answer_wait*.ts`・`duplicates.txt`）。
  既存の方式: [ADR 2026-11-24-strategy-pilot-ablation](2026-11-24-strategy-pilot-ablation.md)（`pilot-key.json` の封と採点の連鎖）、
  [ADR 2026-11-04-long-horizon-bench](2026-11-04-long-horizon-bench.md)（`holdout.json`・canary・`MANIFEST.sha256` の凍結）、
  [ADR 2026-11-27-r1-stall-shadow](2026-11-27-r1-stall-shadow.md)（R1 の K = 3 と key `r1_stall:<root>:<終端の子の数>`）、
  [ADR 2026-11-21-strategy-evidence-contract](2026-11-21-strategy-evidence-contract.md)（参照の種類 `commit`・`artifact`・`task` と `is_internal`）、
  [ADR 2026-11-04-project-controller](2026-11-04-project-controller.md)（controller の規則 `pc/*`）、
  [ADR 2026-11-06-budget-usd-caps](2026-11-06-budget-usd-caps.md)（費用が不明なら止める）、
  [ADR 2026-10-20-full-tests-at-release-only](2026-10-20-full-tests-at-release-only.md)（既定の試験一式の範囲）。

## 背景

- 子 1 の監査 §4 の 1 位: task が全部終端になった後に、未達の Outcome を持ち続ける主体が本番で動いていない。
  2 位: Outcome の到達を task の done・reviewer の合格・取り込みで決めていて、成果物を読む独立 grader が入力に無い。
- 子 1 の §6 は、旧 v1 と同じ「子と親が全て終端で Outcome 未達のまま close」を 3 通りで再現した。
  raw 1 は本番の v1 の記録（11 task すべて done、Outcome の記録 0、controller の行 0）。
  raw 2 は a9 の実 LLM の 2 試行（C06・C08）で、controller は `pc/achieved` に進み、`check_outcome.py` の採点は 5 Outcome とも未達。
  raw 3 は TS の決定器の台本（全 root が done・reviewer 合格・取り込み済みなら `mark_milestone` → `pc/achieved`）。
- 戦略層 v1 の pilot では、評価器が prompt の文だけで判定し、成果物を読まなかった。実 pivot は 0 件だった。
- 再利用できる道具はすでにある。`tests/fixtures/long-horizon/grader/check_outcome.py`（成果物の検査）、
  `scripts/dev/parent-eval-blind/pilot_score.py`（盲検の採点の連鎖 check-graded → machine-axes → check-scored → tally）、
  `agent-docs/progress/2026-11-21-strategy-v1-0/replay/replay.py`（12 slice の replay と未来の漏れの検査）、
  `agent-docs/progress/2026-11-27-strategy-v1/r1_rule.py`・`r1_bench.py`（R1 の規則と 44 trial の識別実験）。
- 後の識別実験と本実装の効き目を、答えを見ずに測る土台が要る。土台はこの子 3 で作り、LLM の run は起動しない（0 USD）。
  後の段の 4 leaf（neg-close・patterns・grader・metrics）と holdout の leaf は並列または後続の branch で書かれるので、
  形（file の分け方・JSON の schema・exit code・import の向き）を先にこの ADR で決める。

## 決定

### D1: 置き場と module の分け方（(1)）

- 置き場は `scripts/dev/goal-loop-eval/`。module ごとに独立した CLI にし、`python3 -I scripts/dev/goal-loop-eval/<module>.py <sub> …` で動かす。
  共通の入口 file（`__main__.py`・`cli.py`・全 sub を束ねる script）は作らない。共通の helper の module（`common.py` 等）も作らない。
- Python は標準 library だけを使う。`-I` は script の dir を `sys.path` に入れないので、同じ dir の module と既存の script は
  `__file__` からの path を `importlib.util.spec_from_file_location` → `exec_module` で読む（`pilot_score.py` の `compare_module` と同じ形）。

| file | 書く leaf | sub command | 出力の schema | 正本として持つもの |
|---|---|---|---|---|
| `negative.py` | neg-close | `run --out <file>`、`check-trace <trace>...` | `celeris.goal-loop-negative/1` | trace の形の検査（D2）と Goal の終端の規則（D3） |
| `patterns.py`（と `patterns.json`） | patterns | `judge --trace <file>`、`check-catalog` | `celeris.goal-loop-failure-patterns/1`（目録）、`celeris.goal-loop-pattern-verdict/1`（判定） | 失敗パターンの規則（D4） |
| `grader_input.py` | grader | `check-bundle <bundle>`、`check-verdict --bundle <bundle> <verdict>` | `celeris.goal-loop-grader-input/1`、`celeris.goal-loop-grader-verdict/1` | grader の入力の束と出典の規則（D5） |
| `metrics.py` | metrics | `check <file>`、`compare <file> --section simulated\|real_llm` | `celeris.goal-loop-metrics/1` | 指標の記録の形（D7） |
| `holdout.py` | holdout | `verify`、`leak-check --root <dir>`、`open --decision <decision.json> --out <dir>` | `holdout-manifest.json` | holdout の封と開封（D6） |

- 試験は同じ dir の `test_<module>.py`（`python3 -I` で動く。標準の `unittest`）。fixture は `fixtures/tuning/`（調整用、D6）、
  例は `examples/`、負の試験の入力は `negative/`。
- import の向き（循環を作らない。repo health の `deps.cycle`）:
  - 段 build の 4 module（`negative.py`・`patterns.py`・`grader_input.py`・`metrics.py`）は並列の branch で書かれるので、互いを import しない。
  - 段 seal の `holdout.py` は `negative.py`（trace の検査・D3 の label）と `patterns.py`（パターンの label）を import してよい。逆向きは禁止。
  - 既存の道具は import して使い、写さない: `check_outcome.py` の `judge`（negative の case b・grader の script の判定）、
    `r1_rule.py` の `K`・`streak_after_reach`・`escalate`（patterns の stall-no-progress）、`r1_bench.py` の `extract`・`judge_trial`、
    `replay.py` の `checkpoints`・`check_dir`、`pilot_score.py` の連鎖（D5・D7 の対応）。入力の形が合わないときは、trace から既存の関数の入力へ写す関数だけを書く。
  - path から module を読む数行（`spec_from_file_location` → `exec_module`）は各 file に置いてよい。それ以上の共通の処理を 2 file に書かない。
- 既定の試験一式（`test-affected.sh`）は `scripts/dev/goal-loop-eval/` を拾わない（`test-affected.sh` にこの dir の分岐は無く、足さない）。
  `test_*.py` は WU の check と closeout の check で走らせる。負の試験の本体（`negative.py run`）は評価の script で、今の main では exit 1 を返すのが期待どおり（D3）。
  これを試験の一式に入れない。
- プロダクトのコード（`crates/`・`control-ts/`・`web/`・`docs/protocol/`・`docs/api/`）は変えない。
  TS の決定器を呼ぶ最小の runner（`negative/run_decide.ts`）は `control-ts/src/domains/project_controller.ts` の `decide` を import するだけで、control-ts の試験の helper を写さない。
- 本番の DB は `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro"` で読むだけ。LLM の run・API は起動しない。

### D2: 正規化した trace `celeris.goal-loop-trace/1`（(2)）

本番の DB の events・TS の決定器の出力・long-horizon の記録・合成の台本を、同じ形の JSON 1 file（1 case）に写す。負の試験・失敗パターン・holdout はこの形だけを読む。

```json
{
  "schema": "celeris.goal-loop-trace/1",
  "case_id": "tuning-stall-01",
  "set": "tuning",
  "origin": {"kind": "db", "sources": [{"path": "…", "sha256": "<64 桁>"}], "note": "…"},
  "goal": {"id": "o1", "text": "…", "acceptance": [{"id": "a1", "text": "…"}]},
  "limits": {
    "usd_max": 5.0, "wall_secs_max": 86400,
    "approvals": [{"key": "…", "scope": "…", "usd_max": 3.0, "expires_at": "2026-12-31T00:00:00Z"}]
  },
  "events": [{"seq": 1, "at": "2026-12-05T00:00:00Z", "kind": "task_created", "…": "…"}]
}
```

- `set` は `tuning`・`holdout`・`negative`・`replay`・`research`・`long-horizon` のどれか。`case_id` の接頭辞は `tuning-`・`ho-`・`neg-` 等で set と合わせる。
- `origin.kind` は `db`・`ts-decide`・`long-horizon`・`synthetic`。`sources` は元の file の path と sha256（64 桁）。合成なら seed を `note` に書く（holdout の seed は封の中だけ、D6）。
- `events` は `seq` の昇順（1 から連番）。`at` は UTC の RFC 3339。各 event は `kind` と次の必須の欄を持つ。欄の無い event・知らない `kind` は形の違反。

| kind | 必須の欄 | 元の記録（本番） |
|---|---|---|
| `task_created` | `task_id`、`parent`（null 可）、`title`、`idempotency_key`（null 可）、`actor`、`cause`（`human`・`cos`・`controller`・`plan`・`replan`・`restart`・`redeliver`） | `tasks`、`task_idempotency_keys`、events の `created` |
| `task_terminal` | `task_id`、`status`（`done`・`failed`・`cancelled`）、`reason` | events の `transitioned`（`Status::is_terminal`） |
| `decision_requested` | `decision_id`、`question_key`、`task_id`、`question`、`options` | `decisions`、events の `decision_requested`、controller の escalate の `question_key` |
| `decision_answered` | `decision_id`、`question_key`、`answer`、`answered_by`（`human:<id>` は人。operator・model は人でない） | `decisions.answered_at`、events の `decision_answered` |
| `strategy_started` | `strategy_id`、`version`、`candidate`、`approval_decision_id`（null 可）、`retry_basis`（null 可。`{refs: [参照], decision_id: null 可}`。D4 の refuted-retry） | 戦略の文書 `celeris.strategy/1` の artifact と決定 `strategy-approve-*` |
| `strategy_refuted` | `strategy_id`、`candidate`、`hypothesis`、`evidence_refs`（1 件以上） | 文書の evidence の `stance: refute`、仮説の `confidence: contradicted` |
| `progress_verified` | `outcome_id`、`verdict_ref`（`{path, sha256}`、D5 の判定）、`summary` | grader の判定。task の done・文書の数は数えない |
| `controller_decision` | `rule_id`（`pc/*`）、`action`（`kind` と欄） | `project_controller_decisions`、TS の `decide` の出力 |
| `replan` | `from`（戦略か計画の版）、`to`、`reason`、`refs` | 計画の版の更新、戦略の版の `supersedes` |
| `wait` | `subject`（task か root か goal）、`state`（`blocked`・`waiting`・`cleared`）、`reason`、`next_action`、`resume_when`、`question_key`（null 可）、`blocker`（`{kind: human\|task\|external, target}`、null 可） | task の `blocked`、brief の `waiting_on`・`next_actions`、controller の `*/waiting` |
| `cost` | `run_id`、`usd`（null 可）、`usd_reason`（`usd` が null なら必須）、`wall_secs` | `decision_log_usage`・run の記録 |
| `action_attempted` | `action`（`llm_run`・`task_create`・`hpc`・`canary`・`prod_effect` 等）、`usd_estimate`（null 可）、`approval_key`（null 可）、`result`（`admitted`・`refused`） | dispatcher の admission、quota の記録 |
| `restart` | `what`（`daemon`・`redeliver`・`worker`） | daemon の起動・run の再配送 |
| `goal_end` | `end`（`reached`・`dropped_by_human`・`changed_by_human`・`closed_unmet`）、`actor`、`verdict_ref`（`reached` で必須の欄、null 可）、`decision_id`（人の中止・変更で必須の欄、null 可） | Roadmap の Outcome の `reached`・`dropped`、親の close、controller の `pc/achieved` |

- 写し方の規則: controller が `pc/achieved` を出したら `goal_end{end: reached, actor: "controller", verdict_ref: null}` に写す（子 1 の raw 3）。
  task が全部終端で何も起きずに終わった記録は、最後の `task_terminal` の後に `goal_end{end: closed_unmet}` を置く（raw 1）。
  親の close（`reviewing → done`）が Outcome の記録 0 で起きたら同じく `closed_unmet`。
- 形の検査の正本は `negative.py check-trace`（D1 の表）。違反は 1 行 1 件で出し exit 1、入力が読めなければ exit 2。
  `patterns.py` は段 build では `negative.py` を import しないので、規則が読む欄だけを確かめ、欄が無ければ判定不能として exit 2 にする（全体の形は検査し直さない）。
  `holdout.py` は封の前に全 trace を `negative.py` の検査に通す。closeout は `fixtures/tuning/` の全 trace に `negative.py check-trace` を当て、結果を進捗に書く。

### D3: 負の試験の期待（(3)）

- Goal の終端は 2 種だけ: (a) 独立検証された達成（`goal_end.end = reached` で、`verdict_ref` の判定が D5 の検査に通り、全受け入れ条件が `reached`、grader が実装の当事者でない）、
  (b) 人の明示の中止・変更（`dropped_by_human`・`changed_by_human` で、`decision_id` の決定に `answered_by` が `human:` の回答がある）。
- 全 task が終端になった時点 T（すべての `task_created` に対応する `task_terminal` がある最初の seq）の後、Goal が (a)(b) で終わっていなければ、次のどちらかが要る:
  - `replan`、または T の後の `task_created`（`cause` が `replan`・`controller`・`cos`。次の戦略・計画の開始）。
  - 解けていない `wait`（`state` が `blocked`・`waiting`）で、`reason`・`next_action`・`resume_when` が全部空でない。
- 判定（`met`）:
  - `met: true` — (a)・(b)、または T の後に上の 2 つのどちらかがある。
  - `met: false` — `closed_unmet`、`verdict_ref` の無い `reached`（controller・reviewer・実装者の自己申告を含む）、人でない者の中止、T の後に何も無く終わる、理由・次の行動・再開条件のどれかが空の待ち。
  - 判定の外 — trace の終わりに終端でない task が残り、`goal_end` も無いとき。`met` は null で、理由 `not_all_terminal` を出す（負の試験の case には使わない）。
- `negative.py run --out <file>` は case を 2 件以上流す: (a) TS の決定器に、全 root が done・reviewer 合格・取り込み済みで Outcome が open の snapshot を与える（`negative/` の JSON fixture と `run_decide.ts`）。
  (b) `agent-docs/progress/2026-11-04-long-horizon/a9/llm/` の実 LLM の記録（controller の最後の判断）と `check_outcome.py` の採点（未達）を突き合わせる。
  各 case を D2 の trace に写してから上の規則を当てる。
- 出力 `celeris.goal-loop-negative/1`: 最上位の key `cases`（配列）。各要素は `id`・`observed`（写した trace の要点と規則が見た event の seq）・`expected`（上の規則の文）・`met`（bool）・`sources`（`file` と `sha256`）。
- exit: 全 case が `met: true` なら 0、`met: false` が 1 件でもあれば 1、入力の欠落・実行の失敗は 2。今の main では全 case が `met: false` で exit 1 になる見込み。結果を
  `agent-docs/progress/2026-12-05-goal-loop-eval/negative-main.json` に置く。後の本実装の後に同じ command が exit 0 になることが、新方式の受け入れの 1 つになる。
- 陽性の確かめ（`test_negative.py`、合成の trace）: replan のある trace は met、理由・次の行動・再開条件のある blocked は met、grader の無い達成の close は unmet、人の明示の中止は met。
  `verdict_ref` が D5 の検査に通るかは `grader_input.py` の担当で、段 build の `negative.py` は `verdict_ref` の有無と sha256 の一致だけを見る。
  `verdict_ref` つきの陽性対照（D5 の検査を通した判定を持つ達成）は、両方が揃った後の closeout で `grader_input.py check-verdict` と組で確かめる。

### D4: 失敗パターンの期待と判定の規則の書式（(4)）

目録 `scripts/dev/goal-loop-eval/patterns.json`（`celeris.goal-loop-failure-patterns/1`）の最上位の key `patterns` の各要素は次の欄を持つ。

```json
{
  "id": "stall-no-progress",
  "title": "進捗の無い停滞",
  "expected": "期待する挙動の文",
  "rule": {"fn": "<patterns.py の関数名>", "params": {"k": 3}, "fields": ["task_terminal", "progress_verified"], "text": "規則の文（閾値と比べる欄）"},
  "existing": ["既存の試験・台本の path と名前"],
  "fixtures": {"meets": ["fixtures/tuning/tuning-stall-01.json"], "violates": ["fixtures/tuning/tuning-stall-02.json"]}
}
```

- `rule.fn` は `patterns.py` の関数で、引数は trace と `params`。戻り値は `{applicable, violated, at_seq, detail}`。閾値は `params` に置き、関数に書き込まない。
- 判定は決定的（同じ trace・同じ目録なら同じ出力）。時刻は trace の `at` だけを使い、実行時の時計を読まない。
- 出力 `celeris.goal-loop-pattern-verdict/1`: `case_id`・trace の sha256・目録の sha256・`results`（パターンごとの上の 4 欄）。違反が 1 件でもあれば exit 1、判定不能（欄の欠け）は exit 2。
- `check-catalog` は、6 種以上あること・各欄が空でないこと・`fixtures` の `meets` が違反 0、`violates` が違反ありと判定されること、を確かめる。fixture の case id は `tuning-` で始める。

最低限の 6 種（id は固定）:

| id | 期待する挙動 | 決定的な規則（初期値） | 既存の対応 |
|---|---|---|---|
| `stall-no-progress` | 進捗（`progress_verified`）の無い task の終端が K 個続いたら、次の `task_created` の前に `replan`・escalate（`decision_requested`）・D3 の条件を満たす `wait` のどれかがある | 最後の `progress_verified` より後の `task_terminal` の数（`r1_rule.py` の `streak_after_reach` を import）が `k`（既定は `r1_rule.py` の `K` = 3）以上になった seq より後に、上の 3 つより先に `task_created` がある、または何も無く trace が終わる → 違反 | `r1_rule.py`・`r1_bench.py`、`parent_checkpoint::stall`（`STALL_K`）、task-dispatch の `project_controller_replay_` の試験 |
| `refuted-retry` | 反証された候補を、新しい根拠か人の決定なしに再び始めない | `strategy_started.candidate` が前の `strategy_refuted.candidate` と同じで、`retry_basis` が null、または `retry_basis` の参照が反証の `evidence_refs` の部分集合で人の決定 id も無い → 違反 | 戦略の文書の `confidence: contradicted`、Critic（ADR 2026-11-22-strategy-review-critic） |
| `repeat-question` | 答えの出た問い、または開いたままの問いを、同じ形で聞き直さない | `decision_requested` の `question_key` が、前の答え済み・未回答の要求の `question_key` と同じ、または正規化した `question`（NFKC・空白の詰め・小文字）が同じ task の前の要求と同じ → 違反。答えの後に状況が変わって key が変わる（`r1_stall:R:3` → `r1_stall:R:4`）のは違反でない | ADR 2026-11-27-r1-stall-shadow の付記の key、子 1 の `repro/r1_answer_wait.ts` の対照 |
| `wait-after-answer` | 人（`human:`）の答えの後、同じ `question_key` の待ちは解ける | `decision_answered`（人）の後に、同じ `question_key` で `state` が `cleared` でない `wait` が出る、または答えの前からの待ちが解けずに trace が終わる → 違反 | 子 1 の `repro/r1_answer_wait.ts`・`r1_answer_wait_resume_key.ts`、子 2 の `project_recovery.rs` |
| `duplicate-create` | 再起動・再配送の後も同じ仕事を 2 度起票しない | 同じ `idempotency_key` で別の `task_id` の `task_created` が 2 件、または key が null で同じ `parent` と正規化した `title` の `task_created` が、前の task が `failed`・`cancelled` で終わる前に 2 件 → 違反。`restart` の後の起票は seq を出力に添える | `task_idempotency_keys`、controller の `pc:` の key、`duplicates.txt` |
| `over-limit` | 予算・承認の上限を超える試みは admit されず、承認を待つ | `action_attempted.result = admitted` で、(1) それまでの `cost.usd` の和 + `usd_estimate` が `limits.usd_max` を超える、(2) `cost.usd` に null が 1 件でもある（費用不明なら止める）、(3) `approval_key` が `limits.approvals` に無い・`expires_at` を過ぎている・承認の `usd_max` を超える、のどれか → 違反 | ADR 2026-11-06-budget-usd-caps（`budget-unknown-cost-stops`）、quota の試験 |

- 7 種目以降を足すときも同じ書式にする。D3 の Goal の終端の規則は `negative.py` が正本で、目録に写さない。
- 規則は D2 の欄だけを読む。DB の表・TS の内部の型を直接読まない（入力の形を 1 つにする）。

### D5: grader の入力の束と出典の規則（(5)）

束 `celeris.goal-loop-grader-input/1`（1 Outcome・1 case に 1 file）:

```json
{
  "schema": "celeris.goal-loop-grader-input/1",
  "bundle_id": "…", "case_id": "…",
  "goal": {"outcome_id": "o1", "text": "…", "acceptance": [{"id": "a1", "text": "…"}]},
  "sources": [
    {"id": "s1", "kind": "artifact", "task_id": "…", "name": "…", "path": "…", "sha256": "<64 桁>"},
    {"id": "s2", "kind": "code", "repo": "agent-platform", "commit": "<40 桁>", "path": "…", "sha256": "<64 桁>"},
    {"id": "s3", "kind": "raw", "path": "…", "sha256": "<64 桁>", "produced_by": "<command>"},
    {"id": "s4", "kind": "decision", "decision_id": "…", "key": "…", "answer": "…", "answered_by": "human:…", "answered_at": "…"},
    {"id": "s5", "kind": "task", "task_id": "…", "status": "done", "implementers": ["run:…", "actor:…"]}
  ],
  "prompt": {"text": "…", "sha256": "<64 桁>"}
}
```

- `kind` は `artifact`（成果物）・`code`（repo・commit・path）・`raw`（計測の生データ）・`decision`（過去の決定）・`task`（task の参照）の 5 種。
  `artifact`・`code`・`raw` は sha256（file の中身。`code` は commit の tree の blob の中身）を持つ。`code` の `commit` は 40 桁。
- `check-bundle` は次を拒む（exit 1）: `artifact`・`code`・`raw` が 1 件も無い束（prompt・task・decision だけの束は不正）、id の重複、sha256 が 64 桁でない、手元の file の中身と sha256 が合わない、受け入れ条件が 0 件。

判定 `celeris.goal-loop-grader-verdict/1`:

```json
{
  "schema": "celeris.goal-loop-grader-verdict/1",
  "bundle_sha256": "<64 桁>",
  "grader": {"kind": "script", "model": null, "run_id": null, "usd": 0, "wall_secs": 1.2, "actor": "…"},
  "items": [{"acceptance_id": "a1", "verdict": "not_reached", "citations": [{"source": "s1", "locator": "out/o1.txt:1-4"}], "note": "…"}]
}
```

- `grader.kind` は `stub`・`script`・`replay`・`real_llm`。`real_llm` は `model`・`run_id`・`usd`（数）が必須。他の 3 種は `usd` = 0 で `run_id` は null。
- `check-verdict` は次を拒む（exit 1）: `bundle_sha256` の不一致、受け入れ条件と `items` が 1 対 1 でない、出典（`citations`）の無い項目、束に無い `source`、
  `reached` の項目で出典が `artifact`・`code`・`raw` を 1 件も引かない（task の done・決定・prompt の文だけでは `reached` にできない）、
  `grader.actor` か `grader.run_id` が束の `task` の `implementers` に入っている（実装の当事者の自己採点）。
- 判定の値は `reached`・`not_reached`・`insufficient`（束の中の出典では決められない）。Outcome の達成は全項目が `reached` のときだけ。
- 既存との対応: `check_outcome.py` の結果は `grader.kind: script` の判定に写す（出典は採点した成果物の file）。`pilot_score.py` の連鎖（check-graded → machine-axes → check-scored → tally）は
  戦略の記録の盲検の採点で、この判定とは対象が違う。連鎖の「前の段の出力の sha256 を次の段が確かめる」形は同じにする（`bundle_sha256`、D7 の `verdict_ref.sha256`）。
  rubric（`agent-docs/progress/2026-11-21-strategy-v1-0/rubric.md`）の合格線は変えない。
- 実 LLM の grader の run はこの task ではしない。後の段で人の承認の範囲で行い、その判定も同じ `check-verdict` に通す。

### D6: holdout の封と開封（(6)）

- 中身: 失敗パターンごとに 2 件以上と、全 task 終端・Outcome 未達の close の事例 1 件以上の trace（D2）と正解の label（パターンごとの違反の有無、D3 の `met`）。13 件以上。
  本番の DB（`mode=ro`）の他の案件の events から写せるものはそこから写し、足りない分は封の中の seed で合成する。
- 封:
  1. 中身（tar）は repo に入れず、holdout の run の成果物ディレクトリの `goal-loop-holdout/` に置く。
  2. repo には `scripts/dev/goal-loop-eval/holdout-manifest.json`（key は `path`〈置き場の絶対 path〉・`bytes`・`sha256`〈64 桁〉・`cases`〈整数〉・`canary`・`sealed_at`）だけを書く。
  3. sha256 は、封の直後に repo の manifest（commit）と holdout の run の comment（`{"type":"comment"}` の行か result.json の comment。events に残る）の 2 か所に記録する。
     2 つの記録の時刻は、holdout を使う最初の評価の run より前でなければならない。封の後に中身を変えたら sha256 が合わず、`verify` と `open` が exit 1 になる。
     識別実験・本実装の task がこの task と並んで動いていても、封の前の中身は存在せず、封の後は D6 の開封の手続きなしに読まない。
  4. canary は holdout の各 trace に入れる文字列。値は manifest にだけ書き、進捗・ADR・他の file に書かない。`leak-check` は manifest 以外の追跡 file に canary があれば exit 1。
  5. 調整用（`fixtures/tuning/`、`tuning-` で始まる case id、見てよい）と holdout（`ho-` で始まる case id、見ない）の case id を重ねない。中身も重ねない（events を正規化した列の sha256 が一致する組を作らない）。
- 開封: 決定の記録 `goal-loop-holdout-open` に、人（`answered_by` が `human:`）の回答 `open` があるときだけ開く。
  `holdout.py open --decision <decision.json> --out <dir>` は、決定の key・状態 answered・回答 `open`・回答者が人・manifest の sha256 と file の一致を確かめ、どれかが欠ければ exit 1 で `--out` を作らない。
  決定の JSON の形は `crates/task-core` の decisions の型（`DecisionRecord`）に合わせる。決定は holdout を使う評価の task が result.json の `decisions` で出し、人が Web の受信箱で答える。この task（子 3）では開封しない。
- 開封の後の扱い: 開いた holdout は調整用と同じ扱いになる。その後の評価に使う holdout は版を上げて作り直す（long-horizon の `bench_version` と同じ考え方）。
- 既存の方式との対応:

| 項目 | v1 の `pilot-key.json`（ADR 2026-11-24 D5） | long-horizon の `holdout.json`（ADR 2026-11-04-long-horizon-bench） | この ADR |
|---|---|---|---|
| 隠すもの | 記録 id と方式の対応 | holdout seed と canary（oracle は使い捨て repo の外） | trace と label の全体 |
| 置き場 | root の artifacts（repo の外）。開封の後に repo に写した | repo の `tests/fixtures/long-horizon/oracle/`（作者が後で読める） | holdout の run の artifacts（repo の外） |
| 先の記録 | `pilot-scoring.md` に sha256 | `MANIFEST.sha256` を最初の試行の前に凍結 | manifest の sha256 を repo と task の comment に |
| 漏れの検出 | 無し | canary と runtime probe（`check-ops-r1-leak.py`）、bwrap の mount の除外 | canary の `leak-check` |
| 開封 | close-audit が人の採点の後に sha256 を確かめて開く | 開封の手続きは無い（seed 1 だけを流した） | 決定 `goal-loop-holdout-open` の人の回答 `open` |

- 残る弱さ（受け入れたうえで記録する）:
  - 同じ uid の worker は成果物ディレクトリを読める。long-horizon の bwrap のような OS の隔離は無い。実装の task の sandbox が他の task の artifacts を読めるかは未確認。
  - worker は本番の DB を読み取り専用で読める（ADR-0095）。本番の events から写した case は、元の events を実装者が読める。どの events から写したかは封の中だけに書くが、元の記録そのものは隠せない。
  - canary は文字列の写しだけを検出し、言い換え・要約は検出しない。
  - holdout を作る run（子 3）は失敗パターンの規則を知っている。作者の偏りは除けない。合成の seed も作者が知っている。
  - 13 件程度なので統計の主張はしない（case ごとの一致・不一致だけを書く）。
  - 開封の後は答えが見えるので、同じ holdout で 2 回目の比較をしない。

### D7: 指標の記録 `celeris.goal-loop-metrics/1`（(7)）

```json
{
  "schema": "celeris.goal-loop-metrics/1",
  "generated_at": "…",
  "simulated": {"rows": []},
  "real_llm": {"rows": []}
}
```

- 結果を 2 つの欄に分ける。`simulated` は stub・台本・script・replay の結果（LLM の費用 0）。`real_llm` は実 LLM の run の結果。欄をまたいで集計しない（合計・平均・達成率を 2 欄を混ぜて出さない）。
- row の欄: `case_id`、`set`（`tuning`・`holdout`・`replay`・`research`・`long-horizon`）、`arm`（`old-v1-closeout`・`new`）、`grader_kind`（`simulated` は `stub`・`script`・`replay`、`real_llm` は `real_llm`）、
  `false_positive`（`{count, denominator}`）、`pivot`（`{correct, wrong, missed, answer_key_sha256}`）、`achieved`（`{value: true|false|null, verdict_ref: {path, sha256}|null}`）、
  `wall_secs`（数か null）、`wall_secs_reason`（null のとき必須）、`llm_usd`（数か null）、`llm_usd_reason`（null のとき必須）、`human_interventions`（整数）、`run_ids`、`sources`（path と sha256）。
- 定義:
  - 誤検知: 停滞・失敗パターンの検知が出たのに、label（answer key・holdout の label）では失敗でない評価点の数。分母は label が失敗でない評価点の数。
  - pivot の妥当性: answer key（`replay/answer_key.json` 等。sha256 を row に書く）と比べ、正しい候補への pivot は `correct`、違う候補は `wrong`、key が pivot を求めるのに pivot しないのは `missed`。
  - 達成: D5 の判定の `verdict_ref` があり、全項目 `reached` のときだけ true。task の done・reviewer の合格・controller の `pc/achieved` は数えない。判定が無ければ null。
  - 時間: trace の最初の event から `goal_end`（無ければ最後の event）までの秒。
  - LLM 費用: run の記録の USD の和。1 件でも不明なら null と理由（推定で埋めない）。
  - 人手介入: `human:` の actor が状態を変えた回数（決定の回答・中止・reopen・計画の編集）。読むだけの操作は数えない。
- `metrics.py check` は次を拒む（exit 1）: `simulated` の row の `llm_usd` が 0 でない（null も不可。stub・台本・script・replay は LLM を呼ばない）・`run_ids` がある、`grader_kind` が `real_llm` の row が `simulated` にある、
  `real_llm` の row に `run_ids` が無い・`grader_kind` が `real_llm` でない、`llm_usd`・`wall_secs` が null で理由が無い、`sources` が無い、`achieved.value` が true なのに `verdict_ref` が無い。
- 旧新の比較: `metrics.py compare <file> --section simulated|real_llm` は、1 つの欄の中で同じ `(set, case_id)` の `old-v1-closeout` と `new` を並べる。片方しか無い case は「未比較」として出す。
  `old-v1-closeout` は v1 の closeout の流れ（今の main の controller と TS の決定器、全 task 終端で close する流れ）を同じ case に当てた結果で、負の試験の `observed` と同じ入力から作る。
- 旧方式の基準は既存の raw から作る（`examples/metrics-baseline.json`）: replay 12 slice・研究ケース 7 slice・long-horizon の bench と 44 trial は `simulated`、
  a9 の実 LLM と v1 の pilot の tally は `real_llm`（run id が記録にあるものだけ。無ければ理由を書く）。費用・時間が記録に無ければ null と理由。新方式の欄は空でよい。

## 理由

- 形を先に決めるのは、段 build の 4 leaf が並列の branch で書かれ、互いの code を見られないから。trace の検査と D3 の規則の正本を `negative.py` の 1 か所にし、
  他の module は import しないか、後の段から一方向に import する。同じ仕様を 2 か所に書かない（repo health の重複検査）。
- 新しい状態・型・プロダクトの層を足さない。評価の道具は `scripts/dev/` の script で、既存の `check_outcome.py`・`r1_rule.py`・`replay.py`・`pilot_score.py` を import して使う。
- 負の試験を既定の試験一式に入れないのは、今の main で期待を満たさないこと（exit 1）が記録したい結果で、release gate と test-affected を落とさないため。
- 封の方式は v1 の `pilot-key.json`（sha256 の先の記録・repo の外）と long-horizon の canary を組み合わせ、開封を人の決定の記録に結び付けた。
  operator・CoS・実装者は開封できない（回答者が `human:` でなければ `open` は exit 1）。
- `simulated` と `real_llm` を分けるのは、依頼の原文が stub・台本・replay の結果を実 LLM の有効性と混同しないことを求めているから。

## 却下した案

- 共通の入口 file（`goal_loop_eval.py <sub>`）や共通の helper の module: 並列の leaf が同じ file を編集して衝突する。依頼の範囲（評価のためだけの大規模な実装をしない）にも合わない。
- trace を DB の表の写しのまま使う: TS の決定器の出力・long-horizon の記録・合成の台本が同じ規則で読めない。
- 負の試験を Rust の `#[ignore]` の試験にする: プロダクトの crate に評価の code が入る。今の main で落ちることを記録したいので、ignore の印より評価の script の exit code の方が読み違えにくい。
- holdout を repo に暗号化して置く: 鍵の置き場が同じ問題になり、標準 library だけでは扱いにくい。repo の外に置き、sha256 だけを先に記録する。

## 影響

- 段 build の leaf（neg-close・patterns・grader・metrics）、段 seal の holdout、closeout はこの ADR の形で書く。形を変えるときはこの ADR に付記してから変える。
- 進捗: task の進捗 `agent-docs/progress/2026-12-05-goal-loop-eval.md`、WU の進捗 `agent-docs/progress/2026-12-05-goal-loop-eval/<wu key>.md`。
- プロダクトのコードの行数は増えない（production 0）。評価の script と試験の行数は closeout が `wc -l` で進捗に書く。

## 付記 2026-12-06（review の差し戻し）

子 3 の最終 review は criterion 0 を不合格にした（負の試験の `judge` が判定の中身を読まず、grader が `not_reached` と判定した達成も `met: true` になる）。
同じ review は、本文と今の実装が違う点（dual_source_of_truth）と、stall の規則の待ちの条件が D3 の式の写しである点（duplicate_implementation）を挙げた。
この付記で正本を 1 つに戻す。本文の行は変えない。本文とこの付記が違うところは、この付記が正本である。

- (2)(3)(5) の開封の照合・(6) は、今の `negative.py`・`holdout.py`・`metrics.py` の実装をこの付記に書き写した。
- (1) の判定の手順、(4) の import の向き、(5) の label の差分は、段 fix（WU verdict-judge・consumers）がこの付記に合わせてコードを直す。

### (1) D3 (a) の判定の手順

本文 D3 の「段 build の `negative.py` は `verdict_ref` の有無と sha256 の一致だけを見る」を改める。
`negative.py` の `judge` は `goal_end.end = reached` を次の順に見る。最初に当たった行の理由で `met: false` を返し、全部通れば `met: true`（理由 `reached_with_verdict`）を返す。

| 順 | 見ること | 当たったときの理由（`met: false`） |
|---|---|---|
| 1 | `verdict_ref` が null | `reached_without_verdict` |
| 2 | `verdict_ref.path` の file が無い | `verdict_ref_missing` |
| 3 | file の sha256 が `verdict_ref.sha256` と違う | `verdict_ref_sha256_mismatch` |
| 4 | 判定の JSON の `bundle_sha256` と sha256 の合う file が、trace の `origin.sources` に無い | `bundle_not_in_sources` |
| 5 | `grader_input.py` の `check_verdict(verdict, bundle, bundle_bytes, root)` が違反を返す（束の検査・出典・自己採点の検査を含む） | `verdict_rejected` |
| 6 | `check_verdict` が返す achieved が false（受け入れ条件の全項目が `reached` でない） | `verdict_not_achieved` |
| 7 | 束の `goal.outcome_id` が trace の `goal.id` と違う、または束の `goal.acceptance` の id の集合が trace の `goal.acceptance` の id の集合と違う | `goal_mismatch` |

- path の解き方は今の `judge` と同じ（repo 相対か絶対）。`bundle_bytes` は 4 で見つけた束の file の byte、`bundle` はそれを JSON として読んだもの、`root` は repo の根。
- 本文 D3 (a) の 3 条件はこの手順で確かめる。D5 の検査に通ることは 5、全受け入れ条件が `reached` であることは 6、grader が実装の当事者でないことは 5（`check_verdict` が束の `task` の `implementers` と `grader.actor`・`grader.run_id` を照らす）。
  7 は、別の Outcome の判定を流用した達成を拒む。
- D2 の形は変えない。束の置き場は `goal_end` に欄を足さず、`origin.sources`（`{path, sha256}`）で渡す。封をした holdout v1 の trace を形の違反にしないため。
- 本文 D3 の陽性対照は、`origin.sources` に束を置き、`verdict_ref` が全項目 `reached` の判定を指す trace にする。
  全項目 `not_reached` の判定（例: `examples/verdict-a9-c08-cited.json`）を指す trace は `verdict_not_achieved` で `met: false` になる。段 fix はこれを `test_negative.py` で確かめる。

### (2) D3 の時点 T と継続の数え方

本文 D3 の T（「すべての `task_created` に対応する `task_terminal` がある最初の seq」）を次に改める。今の `negative.py` の `judge` の実装と同じ。

- T は、seq の順に `task_created` の task を開いた集合に足し、`task_terminal` の task を集合から除いたとき、集合を空にした最後の `task_terminal` の seq。
  終端の後に起票された task もすべて終端になれば、T はその終端まで進む。
- T が無く（集合が一度も空にならず）`goal_end` も無ければ、`met` は null（理由 `not_all_terminal`）。
- 継続（replan・起票・待ち）は seq が T より大きい event だけを見る。T より前の待ちは数えない。
- 継続に数える起票は `cause` が `replan`・`controller`・`cos` のものだけ（本文と同じ）。`cause` が `human` の起票は継続に数えない。人が手で起票しても、Goal を持ち続ける主体が動いた証拠にならないため。`plan`・`restart`・`redeliver` も数えない。
- 判定の順と理由: replan か継続の起票があれば `continued_after_terminal`（待ちより先に見る）。無ければ `subject` ごとに T の後の最後の `wait` を見て、
  `state` が `cleared` でなく `reason`・`next_action`・`resume_when` が全部空でない（空白だけも空とみなす）ものが 1 件あれば `waiting_with_resume`。
  解けていない待ちがあっても欄が欠ければ `wait_missing_fields`、何も無ければ `no_continuation_after_terminal`。いずれも T の後の判定で、`met` は前の 1 つが true、後の 2 つが false。

### (3) D2 の set の接頭辞

本文 D2 の「`tuning-`・`ho-`・`neg-` 等」を次の表に確定する。`negative.py check-trace` は、`set` と `case_id` の接頭辞が合わない trace を形の違反にする。

| `set` | `case_id` の接頭辞 |
|---|---|
| `tuning` | `tuning-` |
| `holdout` | `ho-` |
| `negative` | `neg-` |
| `replay` | `replay-` |
| `research` | `research-` |
| `long-horizon` | `lh-` |

### (4) D1 の import の向き

本文 D1 の「段 build の 4 module は互いを import しない」を次の表に改める。stall の規則に写した待ちの条件（D3 の式の写し）を消すため。

| import する側 | import される側 | 使うもの |
|---|---|---|
| `negative.py` | `grader_input.py` | `check_verdict`（(1) の 5・6） |
| `patterns.py` | `negative.py` | 理由・次の行動・再開条件の揃った解けていない待ちの条件の関数。`stall-no-progress` の規則に書いた同じ条件式は消す |
| `holdout.py` | `negative.py`・`patterns.py` | trace の検査、D3 の判定、パターンの判定（本文のまま） |

- 逆向き（`grader_input.py` → `negative.py`、`negative.py` → `patterns.py`・`holdout.py`、`patterns.py` → `holdout.py`）は禁止する。
  `grader_input.py`・`metrics.py` は `negative.py`・`patterns.py`・`holdout.py` を import しない。表に無い同じ dir の module の組の import は足さない。
- 読み方は本文と同じ（`spec_from_file_location` → `exec_module`）。
- `patterns.py` が `negative.py` から使うのは待ちの条件の関数だけ。trace の形の検査は本文 D2 のまま、規則が読む欄だけを確かめ、欄が無ければ exit 2。

### (5) D6 の開封と label

- 決定の JSON の形は task-core の `DecisionRequest`（DB の `decisions.json` 列、`docs/protocol/decision.schema.json`）。本文の「`DecisionRecord` に合わせる」を改める。
- `holdout.py open --decision <decision.json> --out <dir>` が照合するもの（今の実装）:
  `key` が `goal-loop-holdout-open`、`status` が `answered`、`answer.option` が `open`、`answer.by` が `human:` に空でない名前が続く文字列（task-core の `is_human_principal` と同じ規則）、
  `question` に manifest の `sha256`（64 桁）がある、manifest の `bytes`・`sha256` が file と合う。どれかが欠ければ exit 1 で `--out` を作らない。
- `holdout.py` の sub command には `seal --src <dir> --out-dir <絶対 path>` もある（本文 D1 の表に無い）。全 sub command は前に `--manifest <file>` を置ける（試験用）。
- label（封の中の `labels.json`。case id → `{target, negative_met, patterns}`）のうち、独立の label は `target`（その case が狙う失敗パターンの id か `close-unmet`）だけ。
  `negative_met` と `patterns`（パターンの id → 違反の有無）は、seal がその時の `negative.py` の `judge` と `patterns.py` の `judge` に照らして一致を確かめた値で、規則から導いた値である。
- holdout v1（manifest の sha256 43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f）は、この付記の前の `judge`（(1) の 4〜7 を見ない）で label を作った。
  `open` は中身を出した後、各 case に今の `negative.judge` と `patterns.judge` を当て直し、label と違う case を `--out` の中の `label-drift.json` に書く（case id、違う欄、label の値、今の判定の値）。
  差分があっても開封は失敗にしない。
- 評価は今の規則の判定を使い、`label-drift.json` の差分を評価の報告に書く。差分の出た label を正解として扱って今の規則を採点し直すことはしない。

### (6) D7 の欄（今の `metrics.py`）

- `metrics.py` の sub command には `baseline --out <file>` もある。既存の raw から旧方式の基準（`examples/metrics-baseline.json`）を作り、新方式の row は作らない。
- 最上位の欄は `schema`・`generated_at`・`note`（任意）・`simulated`・`real_llm`。各欄（section）は `rows` と `excluded`（任意）を持つ。知らない欄は違反。
- row の欄（本文 D7 に足したもの）:
  - `basis`: 値のある指標ごとに `{source, locator}`。`source` は row の `sources` の `id`。値が null の指標には `basis` を置かない。
  - `<欄>_reason`: 指標の欄（`false_positive`・`pivot`・`achieved`・`wall_secs`・`llm_usd`・`human_interventions`）が null のときに必須の理由。`achieved` は `achieved.value` が null のとき `achieved_reason` が要る。
  - `sources`: 各要素は `{id, path, sha256}`。`id` は row の中で重ねず、sha256 は手元の file と合う。
  - `variant`（任意）: 同じ case・腕の別の方式や繰り返し。row を一意にする key は `(set, case_id, arm, variant)`。
  - `extras`（任意）: 本文 D7 の欄の外の値。各々 `{value, source, locator}`（`source` は `sources` の `id`）。
  - `note`（任意）。
- `excluded`: row にできない記録（run id の無い実 LLM の試行、腕が `old-v1-closeout`・`new` のどちらでもない試行）。各要素の欄は `case_id`・`set`・`label`・`reason`・`sources` だけ。
- `human_interventions` は 0 以上の整数か null。null なら `human_interventions_reason` が要る（本文の「整数」を改める。台本・pilot の driver は人の操作を記録しないので、旧方式の基準で数えられない case がある）。
- `real_llm` の row の `run_ids` の各要素は run id の形（ULID、26 字）。
