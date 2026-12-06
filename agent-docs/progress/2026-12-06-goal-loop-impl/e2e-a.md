---
task: 01M94RJWH9PB5WQJCKZ2NXWCDQ
unit: e2e-a
status: done
completed: 2026-12-06
---
# WU e2e-a: 本物の tick の E2E（前半）

ADR [2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) D7 の前半。実験 A の 4 入力と、
5 種の問いの key（attempts_exhausted・root_failed・no_progress・r1_stall・grader_not_reached）の答えを、一時 DB・本物の dispatcher の
controller の tick・control-ts の `buildBundle` で作った本物の TS bundle・仮想時刻・`start_daemon` の再起動で流した。LLM は 0、
本番の DB・config・daemon・release に触れていない。stub・台本の結果で、実 LLM の有効性ではない。

## 置いたもの・変えたもの
- 試験 `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs`（`long_horizon_pilot.rs` の子 mod。接頭辞 `goal_loop_impl_e2e_a_`、7 件）。
- `long_horizon_pilot.rs`: mod 宣言と、`Pilot::start_daemon` の TS の判定の上限（`DeciderLimits`）を `[project_controller.budget]` から導く変更。
  直す前は `DeciderLimits::default()` の固定で、`Pilot::new` の budget の closure の `max_no_progress_decisions` が TS と Rust の
  `runaway_guard`（どちらも snapshot の `limits` を読む）に届かなかった。本番は `celeris` の config の `decider_limits` が同じ値を写すので、
  試験の harness だけの不具合（owner は試験の harness。本番の code は変えていない）。既定の値は同じなので既存の `long_horizon_pilot_` 7 件は
  そのまま通る（下の検査）。
- 走らせ方 `scripts/dev/goal-loop-impl/run-e2e.sh <raw_dir> <filter>`（buildBundle で bundle を $TMPDIR に作り、
  `CELERIS_SCRIPT_BUNDLE_DIR`・`CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で流す。bundle が無い・0 件・SKIP・失敗は exit 1）。
- raw `raw/e2e-a/`（e2e.jsonl 7 行・nextest.log・bundle_sha256.txt・started_at.txt・finished_at.txt）。

## 入力ごとの結果（`bash scripts/dev/goal-loop-impl/run-e2e.sh "$TMPDIR/e2e-a-raw" goal_loop_impl_e2e_a_` → exit 0、7 passed）

key の `<sha16>` は判定の file の sha256 の先頭 16 桁（値は raw の e2e.jsonl）。

| 入力・試験 | grader（本物の final review の check-verdict） | 規則の列（判断の行の古い順。同じ規則の連続は省略） | 最後の phase | 問いの key | root | 重複 |
|---|---|---|---|---|---|---|
| 旧 v1（`v1_no_grader_is_not_reached`） | 判定なし | pc/outcome-open → pc/no-grader | blocked | `no_grader:o1:<root>` | 1 | 0 |
| C06（`c06_unmet_asks_once_and_answer_moves_on`） | not_reached（o1・o2、verdict_not_achieved） | pc/outcome-open → pc/grader-not-reached → 答え → pc/resume/question → pc/answered/replan → pc/answered/waiting | waiting | `grader_not_reached:c06:<sha16>` | 1 | 0 |
| C08（`c08_unmet_is_not_reached`） | not_reached（o1〜o4） | pc/outcome-open → pc/grader-not-reached | blocked | `grader_not_reached:c08:<sha16>` | 1 | 0 |
| 対照（`control_asks_human_to_record_reach`） | reached | pc/outcome-open → pc/reach-record → 人の記録 → pc/resume/question → pc/achieved | achieved | `reach_record:c08:<sha16>` | 1 | 0 |
| v1 の o1・root を取り消す（`root_failed_then_attempts_exhausted_answers_move_on`） | 判定なし | pc/outcome-open → pc/root-ended → 答え → pc/resume/question → pc/root-ended/answered（2 本目）→ pc/root-in-flight → 取消 → pc/root-ended → 答え → pc/resume/question → pc/attempts-exhausted → 答え → pc/resume/question → pc/answered/replan → pc/answered/waiting | waiting | `root_failed:<root1>`・`root_failed:<root2>`・`attempts_exhausted:o1` | 2 | 0 |
| v1 の o1・上限 1（`no_progress_answer_moves_on`） | 判定なし | pc/outcome-open → pc/no-progress → 答え → pc/resume/question → pc/root-in-flight | active | `no_progress:0:0` | 1 | 0 |
| v1 の o1・strategy root と done の子 3 件（`r1_stall_answer_moves_on`） | 判定なし | pc/outcome-open → pc/r1-stall → 答え → pc/resume/question → pc/checkpoint/evaluate → pc/root-in-flight | active | `r1_stall:<root>:3` | 1 | 0 |

### 受け入れ条件との対応
- 条件 0（未達の 3 入力）: 旧 v1・C06・C08 は `pc/achieved`・`pc/reach-record` にならず、Roadmap の reached は 0（人・controller とも）。受信箱の行は 1 件で、
  C06・C08 は root の id・判定の sha256 の先頭 16 桁・`not_reached`・未達の受け入れ条件の id・次の行動（「試行は重ねない」）を含み、escalate の
  `evidence_refs` に判定の参照 `artifact:<root>/goal-grader/<o>/verdict.json` がある。旧 v1 は「grader の判定が無い」・root の id・記録の API の path
  （`roadmap/outcomes/o1/status`）を含む。3 件とも行に再開条件「人が問いに答える（許可・却下）か controller の mode を置き直すまで判断しません」が
  あり、試験が確かめる（`RESUME`）。余分な試行の root は 0（どれも root 1 本）。
- 条件 1（対照）: controller は `pc/reach-record` で 1 回だけ人に記録を求め、controller の Roadmap の reached は 0。人が API と同じ経路で記録した後に
  `pc/achieved`。reached は人の記録 1 件だけ。
- 条件 2（再起動 2 回）: 7 件とも `SqliteStore::open` で開き直し dispatcher を作り直す再起動を 2 回挟み、root key・escalate の key・受信箱の行・CoS 入力・
  controller の Roadmap の記録の重複が 0（`assert_no_duplicates`、raw の `duplicates`）。
- 条件 3（5 種の key の答え）: 人の答えは `authority_grant_insert_tx` と `authority_unblock_tx` を同じ tx で書いて模した。どの key も答えの後 48 時間の仮想時刻で
  同じ key の escalate は 1 回のまま、答える前の待ち（同じ key の `<rule>/waiting`）は出ない（`Pilot::answer_and_watch`）。ADR D4 の表の次の行動:
  - `grader_not_reached`: `pc/answered/replan`（CoS に 1 回）→ `pc/answered/waiting`。時間だけでは起票しない（root は 1 本のまま）。
  - `root_failed`: 試行が残る 1 本目は `pc/root-ended/answered` で次の試行の root。残らない 2 本目は `pc/attempts-exhausted` へ。
  - `attempts_exhausted`: `pc/answered/replan` → `pc/answered/waiting`。3 本目の root は起票しない。
  - `no_progress`: 連続を答えの行より後から数え直し、規則 1b を飛ばして下の規則（`pc/root-in-flight`）へ。
  - `r1_stall`: その root を飛ばし、下の規則（`pc/checkpoint/evaluate`・`pc/root-in-flight`）へ。
- 条件 4（raw）: `agent-docs/progress/2026-12-06-goal-loop-impl/raw/e2e-a/`。

## 入力の扱い（試験の中の変換。grader の版・規則・合格線は変えていない）
- 実験 A の束の `goal.outcome_id` は case の名前（`C06`・`C08`）で、Celeris の Outcome の id の形（`[a-z0-9_-]{1,32}`）に合わず、Roadmap が受けない。
  試験は束の `goal.outcome_id` だけを小文字にし、判定の `bundle_sha256` を付け直す（受け入れ条件・出典・items は変えない）。
- 対照の束は出典の成果物を実験 A の run の成果物 dir（絶対 path）で指す。repo の写し `inputs/control-C08-tree-out/` の相対 path に置き換え（中身の sha256 が
  同じことを試験が確かめる）、判定の `bundle_sha256` を付け直す。
- grader の入力の案件は primary repo を repo の根にし、controller の root が repo を継ぐ（check-verdict の `--root` が repo の作業ツリーになり、code の出典の
  blob を読める）。取り込みは台本の `IntegrationMerged`。
- 5 種の key のうち grader に関わらない 4 種は旧 v1 の Outcome o1 で流した（root の取消は `Status::Cancelled` の遷移の event、strategy root は戦略の文書を参照する
  CoS の `task.create` 操作と done の直下の子 3 件、no_progress は `max_no_progress_decisions = 1`）。

## E2E で見つけた不具合
- `Pilot::start_daemon` が TS の判定の上限を `DeciderLimits::default()` に固定し、budget の `max_no_progress_decisions` を捨てていた（上の「変えたもの」）。
  試験の harness で直した。本番の経路（`celeris` の `decider_limits`）は同じ値を写しており不具合は無い。
- control-ts と crates の本番の code の不具合は見つからなかった。

## 検査（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `bash scripts/dev/goal-loop-impl/run-e2e.sh "$TMPDIR/e2e-a-raw" goal_loop_impl_e2e_a_` → exit 0、7 passed。
- `bash scripts/dev/goal-loop-impl/run-e2e.sh "$TMPDIR/e2e-a" 'goal_loop_impl_e2e_a_|long_horizon_pilot_'` → exit 0、14 passed（harness の変更で既存の Pilot の試験が落ちないこと）。
- `git diff --stat $CELERIS_WU_BASE -- crates/task-core/migrations/` → 0 行。
- `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`。対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）→ exit 0、
  nextest 4084 passed・11 skipped、repo-health verdict pass（new 0・worsened 0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（前回の run の check の不合格 `progress.index` は、この記録の表の key に
  書いた判定の sha256 の先頭 16 桁を commit hash と読んだもの。key を `<sha16>` と書き直して解消）。`sh scripts/dev/progress-index.sh --check` → exit 0。

## 未解決
- no_progress の答えの後に同じ epoch で再び上限に達したときの `no_progress:<epoch>:1` は、この E2E では出していない（Rust の単体
  `goal_loop_effects_no_progress_key_counts_answers` と TS の単体が見る）。
- 実験 B の 2 組・root 取消と親 done の形・checkpoint の replan・trace の検査は unit e2e-b。
