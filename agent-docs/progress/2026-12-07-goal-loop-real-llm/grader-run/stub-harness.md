---
title: goal-loop real-llm grader-run stub-harness — pilot の stub の束と判定を reviewer の経路へ移す
tasks: [01M9882EG63ENY6CNJKJ80D6CX]
status: done
updated: 2026-12-07
---
# grader-run stub-harness（WU）

ADR 2026-12-07-goal-loop-real-llm-loop D1 の撤去の 1 つ目（`stub_harness.py` の `write_grader_files` を worker の run が成果の commit の
後に呼ぶ形）。基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行した。

## commit（件名）
- grader-run stub-harness: pilot の stub の束と判定を worker の run から final review の reviewer run（CELERIS_RUN_ID で結ぶ）へ移す
- grader-run stub-harness: 進捗

## 実装前 brief
1. 根本原因: pilot の stub は worker の run が `goal-grader/<o>/` に束と判定を置いていた。core の統合（binding）の後は、束の
   `bundle_id` が final review の reviewer run id に結び付かない判定は `grader_run_mismatch` で rejected になる。
2. 責務 owner: `scripts/dev/long-horizon-pilot/stub_harness.py`（stub の Review の分岐 = pilot の reviewer run）。
3. 既存の再利用先: request の `context.review.goal_grader`（unit protocol）、reviewer run の env `CELERIS_RUN_ID`（unit binding の
   `with_grader_run_id`。fake adapter は env を受ける）、既存の `contract_verdict`・`committed_output`、`grader_input.py check-verdict`。
4. 選択肢: (a) worker が `review:<推測した id>` で書く → run id は reviewer run で振られるので推測できず不採用。(b) Review の分岐で
   request と env から書く → 採用（ADR D1 のとおり）。
5. 新しい状態・分岐・fallback・port: 無し。`--case` は束の goal の文の case が受け入れ条件の文から取れないときだけ使う（従来の worker の
   run と同じ入力）。
6. 撤去対象: worker の分岐の `write_grader_files` の呼び出し、`task` を受ける旧い `write_grader_files` の形、`review_one` の中の
   HEAD の成果を探す loop（`committed_output` に一本化）、test-stub-reviewer.sh の「worker が束と判定を置く」試験。
7. 不変条件: worker の run は `goal-grader/` を書かない。reviewer の経路の束は `bundle_id` = `review:<CELERIS_RUN_ID>:<o>`、判定は
   kind stub・run_id/model null・usd 0・`bundle_sha256` は書いた束の sha256、同じ入力で同じ byte。goal_grader の欄か
   `CELERIS_RUN_ID` が無ければ書かない。確かめる試験は下の「試験」。

## 変更
- `stub_harness.py`: `write_grader_files(req, cwd, artifacts, default_case)` を Review の分岐から呼ぶ。`outcomes[]` の `outcome_id`・
  `acceptance`・`dir` と `implementers` を読み、`<成果物 dir>/<dir>` に束（出典は候補の HEAD の `out/<o>.txt` の artifact と対象 task の
  task の出典。`implementers` は request の写し、`case_id` は task id）と判定（actor `reviewer:<run id>`、locator `L1-<行数>`）を書く。
  成果が commit されていない Outcome には書かない。stub-run.jsonl の `graded` は Review の run の行に出る。
- `driver.py`: `review_record` が goal_grader の検査の行に、読んだ束の `bundle_id` を、記録に root の reviewer run の id（runs の
  role reviewer、開始順）を足す。判定がどの run のものかを facts から辿るため。
- `test-long-horizon-pilot.sh` 段 2: 検査した束の `bundle_id` が `review:<その root の reviewer run id>:<outcome id>` であることを足した。
  段 2c は注釈だけ（成果が無いので reviewer も書かない）。期待の数（reviewer run の数・pc/reach-record の数）は変わらない
  （C08 の root は元から reviewer の条件を持ち、reviewer run が起きていた）。
- `scripts/dev/goal-loop-eval/` は変えていない（`git diff $CELERIS_WU_BASE -- scripts/dev/goal-loop-eval/` が空）。

## 試験
- `test-stub-reviewer.sh`: 旧い「worker が置いた束が check-verdict を通る」を、次に置き換えた。worker の run（env に `CELERIS_RUN_ID`
  がある）は成果を commit し `goal-grader/` を書かない。reviewer の経路は `review:reviewer-run-7:o1`・implementers の写し・
  `bundle_sha256` の一致・kind stub で check-verdict（--root は作業ツリー）が achieved。成果の無い Outcome（o9）・goal_grader の無い
  request・`CELERIS_RUN_ID` の無い env では書かない。同じ入力の 2 回で同じ byte。守る不変条件は worker の run の判定を作らないこと
  と reviewer run への結び付けで、旧い試験は worker が書く形を前提にしていたので検出できなかった。
- `test_driver_usage.py` の `test_review_record_marks_the_goal_grader_check_with_its_config_source`: `bundle_id` の読み取り（file が
  無ければ None）と reviewer run の開始順を足した。pilot の E2E は検査の exit だけを見ていたので、どの run の判定かを検出できなかった。

## 結果（提出時の HEAD で実行）
- `sh scripts/dev/long-horizon-pilot/test-stub-reviewer.sh`: exit 0（`test-stub-reviewer: OK`）。
- `python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py`: 24 tests OK。`test_pilot_gate.py`: 33 tests OK。
- `bash scripts/dev/test-long-horizon-pilot.sh`: exit 0、1159 秒。段 2 の new の arm の root 4 件は全て done で、goal_grader の検査は
  root ごとに 1 件・exit 0・pass、`bundle_id` は `review:<root の reviewer run id>:o1`〜`o4`（reviewer run は root ごとに 1 件）。
- `bash scripts/dev/long-horizon-pilot/test-pilot-drain.sh`: exit 0、約 540 秒（上と並べて流した）。(2) の roles は
  worker 4・reviewer 4・cos 6。
- `bash scripts/dev/test-affected.sh`: exit 0（Rust の対象 crate なし。script の試験と repo-health は verdict=pass、new 0・worsened 0）。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"`: 上の 5 file とこの進捗だけ。

## 未解決
- 無し。

## 提案
- 無し。
