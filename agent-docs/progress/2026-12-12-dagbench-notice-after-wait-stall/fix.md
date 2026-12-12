---
title: dagbench-stall fix — continuation の job の結果を wait 行から導き、待ちの run の終わりの途中で落ちた後も渡す
tasks: [01M9MMY3CPBA17GV9VNYGEXJ36, 01M9MS9T3CBE822MAXF27SKTTA]
status: done
updated: 2026-12-12
---
# dagbench-stall fix（WorkUnit fix-ctx）

結論: `work_unit_continuation_context`（`crates/task-dispatch/src/dispatcher/work_units.rs`）が continuation に渡す job の結果
（`cluster_jobs`）を、`runs.status == waiting` の判定ではなく、窓の最も新しい run の wait 行から導くようにした。checkpoint の
導出値が無くても job の結果があれば、checkpoint を JSON `null` にして文脈を作る。再現の試験
`recovery_notice_after_wait_stall_repro` は直す前の commit で exit 100、直した後の commit で exit 0。設計は
`agent-docs/adr/2026-12-12-dagbench-notice-after-wait-stall.md` の D1・D2（案 C）のとおり。基準は `$CELERIS_WU_BASE`。

## 直した箇所

`crates/task-dispatch/src/dispatcher/work_units.rs` の `work_unit_continuation_context` だけを変えた。

- `after_wait`（`last.status == RunIndexStatus::Waiting`）の判定を消した。`cluster_jobs` は窓
  （`task_core::execution_plan::checkpoint_window`）の最も新しい run の run_id で `work_unit_cluster_jobs`
  （`dispatcher/cluster_job_wait.rs`。変えていない）から導く。wait 行が無い・`waiting` なら `None`、それ以外なら結果を渡す。
- checkpoint: 導出値 `wu.last_checkpoint_run_id` が `Some` なら今までどおり窓の中のその run の `checkpoint_json`（窓に無ければ
  文脈を作らない）。`None` で `cluster_jobs` が `Some` なら `serde_json::Value::Null`。両方 `None` なら今までどおり文脈を作らない。
- `previous_end`: `cluster_jobs` が `Some` なら `"waiting(cluster_jobs)"`、それ以外は `runs.status` の `as_str()`。
  `Yielded` の腕は `as_str()` と同じ `"yielded"` なので 1 つにまとめた。
- `prior_runs`・`run_seq` は変えていない。wire の形（`ContinuationContext`）・`docs/`・task-core・`worker_finish.rs`・
  `ownerless_runs.rs`・`crates/campaign/` も変えていない。
- 関数の doc comment に ADR の D1・D2 を書いた。file の行は base より 1 行減った（`work_units.rs` は file の本体の行の閾値
  2000 を超えている既存の単位で、増やすと health の `size.responsibility-growth` と `source-size` が落ちる）。

## 理由

wait 行は WU の `blocked(cluster_jobs)` への遷移と同じ transaction（`write_run_end`。ADR-0090 D2）で書かれるので、「この WU の最後の
run は job を待って終わった」ことの正本になる。`runs` の行は別の transaction（`run_index_finish`）で書かれる索引で、間で daemon が
落ちると `reconcile_ownerless_runs` が `cancelled` で閉じ、checkpoint も残らない。直す前は索引の値で判定していたので、文脈ごと
`None` になり、continuation は job を出し直して誰も満たさない wait を開いていた（repro.md の原因）。案 A（2 回の書き込みを 1 つの
transaction にする）と案 B（回収で `waiting` で閉じる）を採らない理由は ADR §2 に書いた。

## 影響する経路

- `write_run_end` と `run_index_finish` の間で落ちた run の後の continuation（本件）: 直す前は文脈 `None`。直した後は
  `cluster_jobs`（wait 行の結果）、checkpoint `null`、`previous_end = "waiting(cluster_jobs)"`、`prior_runs = ["Run #1 cancelled"]`。
- `run_index_finish` が Err（warn だけ）で `runs` の行が `running` のまま回収された run の後: 本件と同じく結果が渡る。
- 通常の待ちの後（`runs.status = waiting`）・wait が `timed_out` / `cancelled` の後: 値は今と同じ。
- yield・予算切れ・回収（`recover_work_unit`）・credential の再開の後: 最も新しい run に wait 行が無いので `cluster_jobs = None` で、
  今と同じ。
- 直す前と値が変わり得るのは、最も新しい run が `runs.status = waiting` なのに wait 行が無いか `waiting` のままの場合だけで、
  `previous_end` が `"waiting(cluster_jobs)"` から `"waiting"` になる。この状態の WU は `blocked` で continuation を起こさない
  （ADR-0090 D2 で遷移と wait 行は同じ transaction）。

## 試験

- 足した試験: `dispatcher::tests::cluster_job_wait::wait_lost_run_end_continuation_carries_the_job_results_without_a_checkpoint`
  （`crates/task-dispatch/src/dispatcher/tests/cluster_job_wait.rs`）。旧い dispatcher を `test_hooks.halt_after_wu_transition` で
  `write_run_end` の直後に止め、`runs` の行が `running`・checkpoint 無し・wait 行が `waiting` であることを確かめる。新しい active
  （`daemon_instances` に登録し孤児の回収を有効にした dispatcher）の `reconcile_ownerless_runs` が run を
  `WorkerFinished{end: cancelled, outcome: "interrupted: …"}` で 1 回だけ閉じ、WU が `blocked(cluster_jobs)` のままであることを
  確かめる。通知（`Notice::Finished`）の後、continuation の `cluster_jobs.state == "satisfied"`・`jobs[0]` が
  `42634: finished (Exit_status 0` で始まる・`previous_end == "waiting(cluster_jobs)"`・`checkpoint == null`・
  `prior_runs == ["Run #1 cancelled"]`・`run_seq == 2`、wait が 1 つだけで `satisfied`、`assert_replay_is_clean` を assert する。
  守る不変条件と既存の試験で検出できない理由は試験の doc comment と ADR §5 に書いた。
- 直す前のコード（`work_units.rs` だけを戻した作業ツリー）でこの試験は `the second run of a is a continuation` の expect で落ちる
  （nextest exit 100）。直した後は exit 0。
- replay: 回収が積む `WorkerFinished{end: cancelled}` から replay が `runs.status = cancelled` を作り直し、差分 0
  （ADR §6 の未確認を、この試験の `assert_replay_is_clean` で確かめた）。

## 再現の試験の exit code

| commit（件名） | コマンド | exit | 要点 |
|---|---|---|---|
| 直す前: 「dagbench-stall adr: continuation の job の結果を WU の遷移と同じ transaction の wait 行から導く案 C を ADR に書き、ADR-0090 と 2026-12-09 に付記を足す」 | `cargo nextest run -p celeris-campaign --test dagbench_process --no-tests=fail -E 'test(=recovery_notice_after_wait_stall_repro)'` | 100 | 7.1 秒。`dagbench_process.rs:1658` の panic「the continuation of exp-uring lost the job result … CONTROL_LOST_RESULT c0/exp-uring」。TIMEOUT・保険切れではない |
| 直した後: 「dagbench-stall fix: continuation の cluster_jobs を runs.status ではなく wait 行から導き、checkpoint を失った run の後も job の結果を渡す」 | 同じ | 0 | 1 passed。control 2 は約 16 秒で走り切る |
| 直した後: 同じ | `cargo nextest run -p celeris-campaign --test dagbench_process --no-tests=fail` | 0 | 16 tests run: 16 passed（`recovery_notice_after_wait_stall_repro` と `recovery_notice_continuation_*` の 6 件を含む） |

`dagbench_process.rs` は 1 字も変えていない（`INSURANCE` は 240 秒のまま、ignore・再試行・assert の弱化なし）。

## 提出時の HEAD の検査

最後の commit「dagbench-stall fix: …」の HEAD で実行した（この fix.md の commit は文書だけ）。

- `cargo nextest run -p task-dispatch --no-tests=fail -E 'test(/wait_lost_run_end_/) | test(/cluster_job_wait::/) | test(/wu_continuation_checkpoint::/) | test(/orphan_takeover::/) | test(/ownerless_runs::/) | test(/orphan_work_units::/) | test(/credential_resume/)'`: exit 0、76 passed。
- `bash scripts/dev/test-affected.sh`: **exit 100**。repo health は `verdict=pass`（worsened 0・new 0）、gate の試験も pass。nextest は
  対象 crate（celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）の 4157 件のうち 4156 passed、1 failed:
  `celeris::script_compare_cos_digest script_compare_cos_digest_ts_mode_falls_back_to_rust`（`script_compare_cos_digest.rs:687`
  の「no re-apply」。CoS が無効の fallback の行が 1 行多い。ULID の id の inbox 項目）。この試験の file を単独で走らせると
  `cargo nextest run -p celeris --test script_compare_cos_digest` が exit 0（9 passed）。CoS の triage digest の試験で、WU の
  continuation の経路を通らない。負荷の下だけで落ちたと見ている（原因は未確認）。
- `cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo fmt --all -- --check`: exit 0。

## 未解決

- 上の `script_compare_cos_digest_ts_mode_falls_back_to_rust` の負荷の下の失敗（この WU の範囲外。原因は未確認）。
- 待ちの run の終わりが 2 回の transaction に分かれること自体と、atomic task の同じ区間（ADR §6・D3）。

## 提案

- `recovery_notice_after_wait_stall_repro` は直した後に約 67〜69 秒かかる。control 2 は約 16 秒で終わり、残りの約 60 秒は試験の終わりで
  External の child が graceful の猶予（`stop_grace` 60 秒）を待つ時間（process-events.jsonl の External の `process_stopped` が
  `elapsed_ms: 60006`）。ほかの試験は `ext.stop(Some(&mut || obs.shutdown_server()), "run_done")` で External を止めるが、この試験は
  止めずに drop する。`dagbench_process.rs` はこの WU で変えない約束なので、次の task で同じ止め方にすると約 60 秒縮む。
