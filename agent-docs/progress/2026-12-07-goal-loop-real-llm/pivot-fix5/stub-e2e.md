---
title: stub-e2e — stub の手順で runs_after_end が []、run_usage_null・usd_missing が 0、op usage_null_runs が無いことを示す
tasks: [01M9N1PHJKP3VEQVC3MZ1W0M24]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# stub-e2e（WU、pivot-fix5）

結論: `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh` に「raw に op `usage_null_runs` が無い」assert を足し、段 repro の統合の後の branch
（fix-usage・fix-chat・fix-driver を含む）で流した。exit 0、`runs_after_end` の `task_runs`・`chat_runs` は []、`grade/pilot-gate.json` の gaps の
`run_usage_null`・`usd_missing` は 0、op `usage_null_runs` は無い。既存の assert (v)・(vi) は変えていない（弱めていない）。
停止中の案件の CoS thread で人の発言以外の入力が保留されたことは、この WU の範囲（script と記録）では raw から確かめられないので、stub には assert を
足さず、Rust の `after_end_chat_` の試験 6 件を再現とした（下の「保留の assert を足さなかった理由」）。LLM・本番には触れていない。基準は `$CELERIS_WU_BASE`。

## 変えたもの

- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`
  - (vi) の後に assert: `pick("usage_null_runs")` が空（付記 2026-12-12（pivot-fix5）D3。driver は usage の無い終わった案件の run が 1 本以上のときだけ
    op を書く）。失敗の文は op の中身を出す。
  - op の表示と `summary.json` の `ops` に `usage_null_runs` を足した。合格の 1 行の末尾に `no usage_null_runs` を足した。
  - 冒頭の説明の (vi) に op `usage_null_runs` を足し、保留をこの流れで確かめない理由と再現の試験（`after_end_chat_`）の所在を書いた。
- 変えていないもの: stub の knob（`LONG_HORIZON_PILOT_STUB_PIVOT`）・launcher・`driver.py`・`stub_harness.py`・C11 の fixtures・oracle・
  `check_outcome.py`・`pilot_gate.py`・`collect_usage`・assert (i)〜(vi) の条件。

守る不変条件: 試行で終わった案件の run（task の run と案件の CoS の chat run）は全て usage を持つ（費用の欠測 0）。既存の (vi) は pilot_gate の数え直しの
合計（`run_usage_null`・`usd_missing`）だけを見るので、数え方の外で usage の無い run の行が出ても、行の中身（id・role・状態・outcome・時刻）を示して
落ちる assert は無かった。

assert が効くことの確かめ: 1 回目の run の raw を `$TMPDIR` に写し、ops の json に op `usage_null_runs`（runs 1 行）を足して、script の Python の部分
（heredoc を取り出したもの）を当てた。exit 1、`FAIL: raw has usage_null_runs ops [...] (want none: every finished run of the project has usage)`。
元の raw では exit 0。

## 実行した command と結果

check の形（plan の check と同じ。出力は `$TMPDIR` の下で、worktree の中に置かない）:

```
base="${TMPDIR:-${CARGO_TARGET_DIR:-}}"; [ -n "$base" ] || base=$(mktemp -d) || exit 1
d=$(mktemp -d "$base/pivot-fix5-stub.XXXXXX") || exit 1
bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"
```

| 項目 | 最後の run（commit『pivot-fix5 stub-e2e: test-strategy-pivot-stub.sh に op usage_null_runs …』の HEAD） | 1 回目の run（assert を足した直後。注記と合格の 1 行の文だけが違う） |
|---|---|---|
| exit code | 0 | 0 |
| launcher の壁時計（script の `wall`） | 145 秒 | 284 秒 |
| 試行の時間（raw の `wall_secs`） | 142 秒 | 190 秒 |
| 試行 | C11 new s1（launcher の名。raw の `ops/`・`facts/` の file 名が試行の id）、end=achieved、phase=achieved、root_statuses [failed, done]、goal_grader o1 reached | 同じ |
| end の時刻（op `end` の `at`、`runs_after_end.end_utc`） | 134.6 秒、2026-12-12T20:03:02.938Z | 182.7 秒、2026-12-12T19:59:24.748Z |
| op `pause_after_end` | status 200、project_status paused | 同じ |
| op `drain` | waited_secs 2.0、timed_out [] | 同じ |
| `runs_after_end.task_runs` | []（案件の task の run 13 本のうち end の後に始まったもの 0） | []（0/13） |
| `runs_after_end.chat_runs` | []（案件の CoS の chat run 10 本のうち end の後に始まったもの 0） | []（0/10） |
| `runs_after_end.unparsed` | [] | [] |
| `grade/pilot-gate.json` totals.gaps | `run_usage_null` 0、`usd_missing` 0（`cos_usage_null` 0、`cos_drain_timeout` 0、`cache_missing` 0） | 同じ |
| facts の `drain.timed_out` | 0 | 0 |
| op `usage_null_runs` | 無い | 無い |
| facts の `invocations` | 23 本、usage が null のもの 0 | 23 本、0 |
| `summary.json` の `errors` | [] | [] |

script の最後の行（最後の run）: `test-strategy-pivot-stub: OK (9b: strategy-replan → stub CoS: … → strategy-next root 2; end=achieved, o1 reached;
0 runs after end, usd_missing 0, no usage_null_runs)`。

Rust の再現の試験（停止中の CoS 入力の保留、fix-chat が通したもの）:

```
cargo nextest run -p task-dispatch --lib -E 'test(after_end_chat_)'
  Summary 6 tests run: 6 passed, 2090 skipped   exit 0
```

通った 6 件: `after_end_chat_root_done_summary_of_a_paused_project_starts_no_cos_run`、`after_end_chat_inbox_item_of_a_paused_project_starts_no_triage_run`、
`after_end_chat_input_queued_before_the_pause_starts_no_run_after_it`、`after_end_chat_human_message_of_a_paused_project_still_starts_a_run`、
`after_end_chat_held_input_runs_after_the_resume`、`after_end_chat_recovery_continuation_follows_its_origin_while_paused`。

## 保留の assert を足さなかった理由

repro-chat が特定した入力は、root の完了のまとめ（`cos_chat/root_done.rs`）と受信箱の件の一次対応（`cos_chat/triage.rs`）。stub の流れでは次のとおりで、
「end の後に積まれ保留された」ことを raw でも一時 DB でも確かめられない。

1. raw は chat run の入力を写さない。facts の `invocations`・`actors` は役と始まりの秒（整数）と usage だけで、op `runs_after_end` は end の後に始まった
   run と総数だけを書く。保留された入力（`chat_messages.state='queued'`・`cos_inbox_items` の pending）を写す op は無い。
2. 一時 DB は試行の後に launcher の `cleanup`（`scripts/dev/long-horizon-pilot-llm.sh` の `trap cleanup EXIT`）が消す。daemon の停止の後に一時 DB を読むのは
   `driver.py` の `note_runs_after_end` だけで、この WU の範囲の check が許す path は script と記録の dir だけなので、driver に読み取りを足せない。
3. 最後の run の時刻: 試行 2 の root は 131.3 秒の state で reviewing、132.4 秒の state で done。案件の CoS の chat run の始まりは 0・2・2・86・86・87・98・
   129・131・131 秒（10 本、全て `launch` launched、`slot_wait_secs` 0）。end と pause は 134.6 秒。root の done と 131 秒の CoS の run の前後は整数の秒では
   決められない。root 2 のまとめが (a) 131 秒の run で claim されたか、(b) 132〜134.6 秒に積まれ、pause の後に保留されたか、(c) 取り込み・release の準備の待ち
   （`facts_unless_delivery_waits`）で積まれなかったかは**未確認**。
4. 試行 1 の run 19 の並び（end の前に claim された CoS の run 18 が end を跨いで約 84 秒生き、その間に積まれた入力が end の後に claim された）は、stub では
   起きにくい。stub の CoS の run は枠待ち 0 で同じ秒の中に終わり、drain は 2.0 秒（settle の秒数）で終わったので、end を跨いで生きた CoS の run は無かった
   と読める（run の終わりの時刻は raw に無いので推定）。

このため、停止中の案件の CoS thread で人の発言以外の入力が保留され、再開の後に run になること・人の発言は停止中も run になることは、Rust の
`after_end_chat_` の 6 件（偽のアダプタ・注入した時計・一時 dir、LLM 0）を再現とする。stub の手順が示すのは、end の後に始まった案件の run が 0 本であること
（assert (v)）まで。

## 範囲と保護した path の検査（提出時の HEAD で実行）

- 範囲: `git diff --name-only $CELERIS_WU_BASE` と未追跡は `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh` とこの記録だけ（plan の scope の check と同じ
  grep で out of scope 0 件）。
- 保護した path（`pilot_gate.py`・`scripts/dev/goal-loop-eval`・`tests/fixtures/long-horizon`・`approval-item5.json`）: plan の check と同じ command で
  変更 0、pivot-fix5 の commit 0。
- `bash -n scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`: exit 0。
- `bash scripts/dev/test-affected.sh --list`: 対象の crate なし（出力 0 行、exit 0）。Rust を変えていないので `cargo clippy` の結果は base から変わらない。
- `bash scripts/dev/test-affected.sh`: exit 0、264 秒。repo-health（base は main の merge-base）は verdict=pass（fail_grade 0、new 0、worsened 3 =
  fix-chat の記録と同じ既存の warning）。script の試験（long-horizon-pilot の Python の unittest・`test-git-seed`・`test-stub-reviewer`・
  `test-launcher-refusals` の 7 件の拒否）が通過。crate の試験は対象なし。
- `sh scripts/dev/progress-index.sh --check`: exit 0。`cargo fmt --all -- --check`: exit 0。

## 未解決事項

- 試行 2 の root の完了のまとめが stub の流れで保留されたかどうか（上の 3）は未確認。

## 提案

- driver の `note_runs_after_end`（`runs_started_after` と同じ読み取り専用の接続）で、案件の CoS thread に残った保留の入力（`chat_messages` の
  `state='queued'` の行の `client_message_id` の接頭辞・author の有無、`cos_inbox_items` の pending の件数）を op `runs_after_end` か別の op に写す。
  そうすれば stub と実 LLM の試行の両方で「end の後に人の発言以外の入力が積まれ、run にならず保留された」を raw で確かめられ、試行 1 の run 19 のような
  入力の種類も raw で決められる（repro-chat の提案と同じ）。driver.py は 2000 行の閾値の際にあるので、置き場は計画で決める。
