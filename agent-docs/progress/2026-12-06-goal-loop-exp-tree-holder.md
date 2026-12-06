---
title: goal-loop 子 6 識別実験 B（tree-holder: strategy root の final review に grader の判定を要る条件として足す）
tasks: [01M948W2WMVP9H76CT6W5VHRE7]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 子 6 識別実験 B（tree-holder）

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS（戦略実行基盤の実用化）の子。戦略の文書 `strategy/goal-loop/v2.json`（子 1 01M9297Q66MS329DFNS1R0QBN4 の成果物、sha256 `044dd292711899ed703285de1e576ac38153bd6a3086d52193d1fceb731ee96c`）の候補 B の識別実験を 1 回行った。
結果の記録は成果物 `goal-loop-exp-tree-holder.md`（写しは [raw/goal-loop-exp-tree-holder.md](2026-12-06-goal-loop-exp-tree-holder/raw/goal-loop-exp-tree-holder.md)）。raw は [2026-12-06-goal-loop-exp-tree-holder/raw/](2026-12-06-goal-loop-exp-tree-holder/raw/)。
基準は `git merge-base HEAD main`。

## 結論

- h-tree-holder は **support**。閾値 4 つ（未達の root は done でなく理由と再開条件が残る・再起動 2 回で重複 0・合格の root は done・migrations/ の差分 0）をすべて満たした。
- closeout の観測（判定に使わない）: 未達の root が blocked の間、親は自分では抜けない。人が root を取り消すと親は reviewer の合格で done になる。次の版なしの回答では同じ質問で止まり直し、attempts の上限に達しない。試作の止め方なしの今の経路では root は failed・親は done・受信箱 0 件。
- 費用 USD 0（LLM の run 0 件）。実験の壁時計 03:03:48Z〜03:10:15Z。

## 実装前 brief（試作）

1. 根本原因: strategy root の final review に、成果物を読む grader の判定を要る条件が無い。暗黙の条件は `strategy_critic` だけで、reviewer の合格で root が done になる（旧 v1 の親は 2026-11-28 に review_pass で done）。
2. 責務 owner: final review の暗黙の条件は `crates/task-dispatch/src/review.rs`、review の不合格の止め方は `dispatcher/review_verdict.rs` の `try_review_repair` と `health_review/review_limits.rs`。
3. 既存の再利用先: 暗黙の条件の形（`review/critic.rs`）、`Trigger::ReviewBlocked` と `record_question_approval`（`review_limits::block`）、strategy root の判別（`task_core::strategy_reads::strategy_task_creates`）、子 3 の `grader_input.py check-verdict`。試験は dispatcher の試験の土台（`dispatcher/tests/mod.rs`）。
4. 選択肢: (a) grader の検査を受け入れ条件の command に置く（code 変更なし。`ReviewFail` → 再試行 → failed で理由が残らない。観測 2 で確かめた）。(b) 暗黙の条件 + `ReviewBlocked`（採用。仮説の「理由・再開条件つきで止まる」に合い、既存の止め方を使う）。(c) 新しい状態・表（a-no-new-layer に反するので採らない）。
5. 新しい状態・分岐・fallback・port: 暗黙の条件 `goal_grader` 1 つ、`stop_on_grader` 1 つ、試作の入口の env 2 つ。新しい状態・表・event の種類は無し。
6. 撤去対象: 無し（試作は main に取り込まない）。
7. 不変条件: migrations/ の差分 0、`ReviewBlocked` は attempts を変えない、再起動で質問・承認・受信箱・repair が増えない。実験の試験 `goal_loop_tree_holder_*` で確かめた。

## 変更

- `goal-loop 6: grader の規則の版と実験 B の raw を記録する` — この進捗 file と raw の写し（grader の規則の版の記録・組ごとの raw・観測の raw・試験の log・結果の記録の写し）。
- 試作（暗黙の条件 `goal_grader`・`stop_on_grader`・実験の試験、7 file・688 行追加）は commit していない。差分は成果物 `goal-loop-exp-tree-holder.patch`（sha256 `2645ce6b6609c393ff75e3bc2258203e5d7f9d19d40dea1c71c5198b8b173594`）で、基準に clean に当たる（`git apply --check` exit 0）。

## 証拠

- grader の規則の版: `raw/grader-version.json`（2026-12-06T02:56:44Z、実験の開始の前）。commit `83cc3825162c4ff81d30d0eee4bfa09e1e7d0c8a`、`grader_input.py` sha256 `e9688dee531188b271c7320f6ad2940d96f3d43318dd503b41ec267f5a969af1`。結果を見て変えていない。
- 実験: 試作を当てた作業ツリーで `GOAL_LOOP_EXP_RAW_DIR=<artifacts>/raw/run2 cargo nextest run -p task-dispatch goal_loop_tree_holder` → 4 tests run: 4 passed（`raw/run2-nextest.log`）。観測 2 の command の path を直した後の流し直し → 1 passed（`raw/run2-o2-rerun-nextest.log`）。
- migrations/: 試作の差分に `crates/task-core/migrations/` は 0 件（`raw/prototype-diffstat.txt`）。
- 提出時の HEAD の検査は下の「検査」。

## 検査（提出時の HEAD で実行。基準は git merge-base HEAD main）

- `bash scripts/dev/test-affected.sh` → exit 0（試験対象の変更なし。docs のみ。repo-health verdict=pass、new 0・worsened 0）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）
- 取り込まれる差分は `agent-docs/progress/` の下だけ（`git diff --stat $(git merge-base HEAD main)` で `crates/` の変更 0）

## 未解決

- CoS が受信箱の件から次の版（v3）の文書 task を起票する手順（strategy-review 手順 4）は流していない。起票しない失敗・二重の起票は未確認。
- 試作は束の goal と root の目標の一致を確かめていない（本実装で要る）。
- 再起動は同じ process で dispatcher を作り直したもの。daemon の process の再起動ではない。
- 待っている親の reviewer run が再起動ごとに 1 件増える（観測 3）。試作なしの挙動としては確かめていない。

## 提案（v3 の比較の材料。判断は CoS と人）

- 候補 B を選ぶなら、親の closeout にも grader の条件（または「子の strategy root が grader 未達で止まっている・取り消された」ことを親の review の不合格にする条件）が要る。今のままでは root の取消で親が未達のまま done になる。
- 次の版なしの回答で同じ質問を繰り返さないよう、再開の条件を「新しい grader の判定（sha256 が変わった判定）」に結び付ける必要がある（失敗パターン `repeat-question`）。
