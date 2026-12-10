---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fix-tick
status: done
completed: 2026-12-10
---
# WU fix-tick: tick の昇格・回答の再開・settle_external の判定を書き込みの transaction の中に移す

task 01M9E8CT4T25MBRKH0XPH7MZWT の段 race の修復の unit。ADR-0079 付記（2026-12-10）3. の表の 7〜10（dispatch gate の
`promote_newly_ready`、`finish_phase_integration` の昇格、回答の再開、`external_deps::settle_external`）を、fix-port の判定つきの書き込み
（`task_core::store::work_units_apply_judged_tx`。store が書き込みの IMMEDIATE transaction の中で節点の決定の行と events を読み、口に渡す）に
替えた。`tree_adopt` は fix-adopt の範囲なので変えていない。基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: 4 つの writer は、待ちの判定に使う決定の行・節点の events を書き込みの transaction の外（`hold::promotions` →
   `hold_promotions` → `held_unit_ids`、`hold::after_answer` → `held_rows`）で読み、別の transaction で `ready`（回答の再開は
   `needs_continuation` も）を書いていた。読みと書きの間に API の thread が決定を commit すると、決定に指された unit を `ready` で
   書く（repro-tick の 2 つの試験が示す）。読みの後に決定が答えられると、古い判定で止める（起こしの取りこぼし）。
2. 責務 owner: 待ちの規則は `task_ops::decision::hold`、判定つきの書き込みは `task_core::store::work_units_apply_judged_tx`（fix-port）。
   書き込みの呼び出しは各 writer（`Dispatcher::promote_newly_ready`・`wu_dispatch_gate` の回答の再開・`finish_phase_integration`、
   `task_ops::external_deps::settle_external`）。
3. 既存の再利用先: `work_units_apply_judged_tx` と口 `hold::judge_hold`（fix-port）、`SqliteStore::write_tx`、
   `SqliteStore::apply_transition_tx`（task-api・task-ops が `write_tx` の中で使う公開の関数）、`hold::dependency_promotions`・
   `hold::ready_holds`・`hold::hold_row`。試験は repro-tick の `needed_before_hold_race_promote`・`_race_after_answer` と既存の
   `needed_before_hold_*`（特に `_settle_external`）。
4. 選択肢: (A) 各 writer の書き込みを `write_tx` の中の判定つきの書き込みに替える（採用。付記 4. の案 A と同じ形で、fix-credential・
   fix-repair と同じ）。(B) store に tick の writer ごとの `*_tx` を足す（`SqliteStore` の method と store module の行が repo health の閾値を
   超えて悪化する。範囲の外の `store/mod.rs` も要る）。(C) 外の読みを残し、書く直前に読み直す（読みと書きの間は残る。不採用）。
5. 新しい状態・分岐・fallback・port: 状態・fallback・port は無し。task-ops の `hold` に関数を 3 つ足した（口の中身 `judge_promotion`、
   回答の遷移 `answer_transition`、判定つきの書き込み `write_judged`）。
6. 撤去対象: writer から `hold_promotions`（外の読み）・`hold::after_answer`（外の読み）・`store.work_unit_transition` の 1 行ずつの
   書き込み・`apply_transition_with_work_units`（口を受けない）の呼び出しを外した。`hold.rs` の関数は消していない（同じ段の他の unit が
   使う。使われなくなった `after_answer` などは remove-rehold が消す）。
7. 不変条件: 表の 7〜10 の writer の commit の直後に、他の unit の open の決定に指された leaf は `ready`・`needs_continuation` で記録されず、
   同じ transaction で `blocked(decision)` になる。規則（`held_by_decisions`）・解放の戻り先の規則（最後の止めの遷移の `from`）は変えない。
   確かめる試験: `needed_before_hold_race_promote`・`_race_after_answer`（読みと書きの間の決定）、既存の `needed_before_hold_*`・external・
   adopt・phase_integration・task-ops の試験。

## 直し方と理由（writer ごと）

| 表の行 | writer | 直す前 | 直した後 |
|---|---|---|---|
| 7 | `Dispatcher::promote_newly_ready`（dispatch gate、子 task の状態を写した後の `reconcile_tree_units` からも） | `hold::promotions` が外で決定を読み（`hold_promotions`）、1 行ずつ `work_unit_transition` | `hold::promotions` は昇格の行（`dependency_promotions`、決定を読まない）と止め直しの行（`ready_holds`）だけを返す。`hold::write_judged` が 1 つの `write_tx` の中で `work_units_apply_judged_tx(.., &judge_hold)` に通す |
| 8 | `finish_phase_integration` の昇格 | 同じ `hold::promotions` を `apply_transition_with_work_units`（口を受けない）で統合の完了と 1 回で書く | 同じ行を `write_tx` の中で `work_units_apply_judged_tx(.., &judge_hold)` に通し、続けて `SqliteStore::apply_transition_tx` で Task の遷移と extra events を書く（1 つの transaction のまま。遷移が通らなければ何も書かない） |
| 9 | 回答の再開（`resume_after_answer` → `hold::after_answer`） | `after_answer` が外で読み（`held_rows`）、`work_unit_transition_with_events` | 戻した行と回答の遷移（`hold::answer_transition`）を `hold::write_judged` で書く。待ちがあれば `judge_hold` が同じ transaction で止めの遷移（`from` は戻した状態）を積む（付記 2026-12-09 4. と同じ形） |
| 10 | `external_deps::settle_external` | `hold_promotions` が外で読み、1 行ずつ `work_unit_transition` | 昇格の行と遷移を `write_tx` の中で `work_units_apply_judged_tx(.., &hold::judge_promotion)` に通す |

- 止めの形: 表の 7・8 は `judge_hold` の形（昇格 `pending` → `ready` の後に `ready` → `blocked`、理由 `decision`）。repro-tick の
  `needed_before_hold_race_promote` がこの形（解放は `ready` に戻る）を求め、付記 2. も止めの遷移の `from` を writer が書いた状態とする。
  表の 10 は既存の形（`pending` → `blocked` の 1 遷移、`ready` を記録しない、解放は `pending` に戻り次の昇格が上げる）を保つ。既存の
  `needed_before_hold_settle_external` がこの形を求める（付記 2026-12-09 8.）。そのため口の中身 `judge_promotion` を足した: 規則は
  `judge_hold`（`held_by_decisions`）をそのまま使い、待ちがあれば同じ行の昇格の遷移を `hold_row`（`from` は `pending`）に替える。
  規則（どの unit を止めるか）と解放の規則（最後の止めの遷移の `from` に戻す）は変えていない。表の 7・8 の解放の戻り先は `pending` から
  `ready` に変わったが、昇格の時点で依存は満たされているので、次の dispatch gate が上げた後と同じ状態になる。
- hook: repro-tick の `BEFORE_PROMOTE_WRITE` は昇格の行を外で読んだ後・`write_judged` の前、`BEFORE_ANSWER_RESUME_WRITE` は戻す行と
  回答の遷移を組んだ後・`write_judged` の前に残した（どちらも書き込みの transaction の外。hook の中の書き込みが `SqliteStore::lock` を
  待たない）。hook の doc を新しい読みの場所に合わせた。
- 止め直し（`ready_holds`）は remove-rehold の範囲なので `hold::promotions` に残した（表の 7・8 の行と同じ書き込みに入る。行は
  `blocked` なので `judge_hold` は変えない）。
- 行数: repo health の閾値に合わせた。`work_units.rs` の file の本体の行 2044 → 2039、`wu_dispatch_gate` は 200 → 195 行、dispatcher の
  module の本体の行は減った（`phase_integration.rs` 1654 → 1653、`work_units.rs` 1759 → 1752）。`hold.rs` は 302 → 337（閾値の下）。

## 試験

- 試験は足していない。repro-tick の 2 つの試験（読みと書きの間に決定を commit する hook）が表の 7・9 の直す前の失敗と直した後の通過を
  示す。直す前の失敗の出力は `repro-tick.md` の「直す前の失敗の出力」（2 つとも exit 100）。
- 試験の本文は変えていない（`git diff $CELERIS_WU_BASE -- crates/task-dispatch/src/dispatcher/tests/` は空）。

## 通過の出力（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch --lib --no-fail-fast --status-level pass -E 'test(/::needed_before_hold_race_(promote|after_answer)$/) | test(/::needed_before_hold_settle_external$/)'`
  → exit 0、`3 tests run: 3 passed, 2090 skipped`（`needed_before_hold_race_promote`・`needed_before_hold_race_after_answer`・
  `needed_before_hold_settle_external` が PASS）。
- WU の check 1: `cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_/) | test(/external/) | test(/adopt/) | test(/phase_integration/)'`
  → exit 0、`70 tests run: 70 passed, 2023 skipped`。`cargo nextest run -p task-ops --lib` → exit 0、`671 tests run: 671 passed, 0 skipped`。

## 検査（提出時の HEAD で実行）

commit は「fix-tick: tick の昇格・回答の再開・統合の昇格・settle_external を判定つきの書き込み（transaction の中で決定を読む）に替える」と
この file の commit。基準は `$CELERIS_WU_BASE`。

- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（`verdict=pass`、new 0・worsened 0・existing 742）。
- `bash scripts/dev/test-affected.sh` → exit 0（約 15 分）。冒頭の repo-health は pass（new 0・worsened 0）。対象は celeris・
  celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・task-ops・task-worker と web の型検査・unit 試験。
  Rust は `7283 tests run: 7283 passed (8 slow), 33 skipped`、web の unit は `Tests 777 passed (777)`。
- `sh scripts/dev/progress-index.sh --check` → exit 0。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path は `phase_integration.rs`・`work_units.rs`・`hold.rs`・`external_deps.rs` と
  この file。計画の範囲 check の正規表現で exit 0（`scope ok`）。

## 未解決・引き継ぎ

- **外で読んだ行を書く（古い行の書き戻し）**: 表の 7〜10 の writer は、書く行（昇格の行・戻した行）を transaction の外で読んだ unit の行から
  組む。判定は transaction の中の決定で行うので決定の見落とし・古い判定の止めは起きないが、読みと書きの間に API の replan が同じ unit を
  `superseded` にした場合などは、古い行で書き戻しうる（直す前と同じ。fix-credential の `requeue_work_unit` も同じ形）。直すには store が
  transaction の中で今の行を読む関数（`select_work_units` の tx 版）を公開し、writer が今の行から組む必要がある。`store/mod.rs` の
  公開は範囲の外なので、この unit では足していない（closeout の提案の候補）。
- 表の 8（統合の昇格）と 10（`settle_external`）には、読みと書きの間に決定を commit する競合の試験が無い（repro-tick の範囲は 7・9）。
  2 つとも 7 と同じ判定つきの書き込みに通り、10 の形は既存の `needed_before_hold_settle_external` が見ている。
- remove-rehold へ: `hold::after_answer` と `hold::promotions` の止め直しの部分は、この変更で書き込みの判定に使われなくなった
  （`after_answer` は production の呼び出しが無い）。`hold.rs` の module doc は表の 7〜10 を「書く時点で同じ関数を使う」と書いたままで、
  remove-rehold が止め直しの説明と一緒に直す。`SqliteStore::apply_transition_with_work_units` の WU の行の引数は、production では空でしか
  呼ばれなくなった（`approvals.rs` は範囲の外。撤去の候補）。
