# goal-loop 識別実験 B（tree-holder）の結果

task 01M948W2WMVP9H76CT6W5VHRE7（goal-loop 子 6）。戦略の文書 `strategy/goal-loop/v2.json`（sha256 `044dd292711899ed703285de1e576ac38153bd6a3086d52193d1fceb731ee96c`）の候補 B の識別実験を 1 回行った。

## 結論

- h-tree-holder の判定: **support**。閾値 4 つをすべて満たした（下の「閾値ごとの判定」）。
- ただし closeout の観測（判定に使わない）で、v3 の比較に要る弱点が 3 つ出た。
  1. 未達の root が blocked の間、親 P は子の終端を待ち続け、自分では抜けない。人が root を取り消すと、P は grader の条件を持たないので reviewer の合格で **done になる**（親の段で v1 と同じ「未達のまま close」が起きる）。
  2. 次の版を待たずに人が答えると、root は再実行して同じ文の質問で止まり直す。attempts は増えないので上限に達せず failed にもならない（失敗パターン `repeat-question` の形）。
  3. 試作の止め方を使わない今の経路（grader の検査を root の受け入れ条件の command に置く）では、root は再試行の後に failed、P は done、受信箱は 0 件になる（v1 の close の再現）。
- 費用は USD 0（LLM の run 0 件）。実験の壁時計は 03:03:48Z〜03:10:15Z（約 6.5 分）。止める条件には当たらなかった。
- 次の版（v3）は CoS がこの記録と実験 A の記録を読んで起票する。この task は戦略の文書を書かず、selected を決めない。

## 1. 何をしたか

- 一時 DB（試験の一時 dir の SQLite file）と stub harness だけを使った。本番の DB・config・daemon には触れていない。controller は使っていない（木の task に案件を付けていないので、project controller は動かない）。
- 木（組ごとに 1 つ）: 親 P（reviewer の条件、子の終端を待つ）→ strategy root R（reviewer の条件、`cos_operations` の `task.create` に v2 の参照、候補 `tree-holder`）→ done の子 C1・C2。
- stub harness: worker の run は R のときだけ grader の束と判定を R の成果物 dir に写して done を返す。reviewer の run は台本で全条件合格を `review.json` に書く。
- 試作（main に取り込まない。差分は成果物 `goal-loop-exp-tree-holder.patch`、7 file・688 行追加。うち試験 507 行）:
  - `crates/task-dispatch/src/review/goal_grader.rs`（新規）: strategy root の final review の暗黙の条件 `goal_grader`。R の成果物の `grader-bundle.json`・`grader-verdict.json` を子 3 の `grader_input.py check-verdict` に通し、exit 0 かつ `achieved=true` のときだけ合格。不合格の理由に反証された候補・次の版・再開条件を書く。reviewer run の後に判定する（reviewer の合格で上書きしない）。
  - `review.rs`・`dispatcher/review_spawn.rs`: 上の条件を `ReviewExtras` で渡す。入口は試作だけの env（`CELERIS_PROTO_GOAL_GRADER`・`CELERIS_PROTO_GOAL_GRADER_ROOT`）。
  - `health_review/review_limits.rs`・`dispatcher/review_verdict.rs`: `goal_grader` の不合格を既存の `Trigger::ReviewBlocked`（attempts 不変、受信箱に質問 1 件。health の止め方と同じ `block`）で止める `stop_on_grader`。repair・`ReviewFail` にはしない。
  - `dispatcher/tests/goal_loop_tree_holder.rs`: 実験の台本（下の 4 件）。
- daemon の再起動は、同じ DB の file を開き直して dispatcher を作り直すことで表した（メモリの状態は空になる）。1 回目は R の reviewer run の途中（再配送）、2 回目は落ち着いた後。

## 2. grader の規則の版（実験の前に記録）

`raw/grader-version.json`（記録 2026-12-06T02:56:44Z、最初の実験の開始 03:03:48Z より前）。結果を見て規則を変えていない。

- commit `83cc3825162c4ff81d30d0eee4bfa09e1e7d0c8a`（main、件名 `integrate wu/reclose (phase reclose)`）。子 3（01M9297Q6M1VDC601S2WPFB1CV）は Done。
- `grader_input.py` sha256 `e9688dee531188b271c7320f6ad2940d96f3d43318dd503b41ec267f5a969af1`、`negative.py` sha256 `997bc1e3cd91abe886777fb12f439aff2a315676377e389fcd49a1f377ddd26d`、ADR `2026-12-05-goal-loop-eval-harness.md` sha256 `38998212fa486d6a0424813e3d21daf6d86d72a813d197efedf1a1351a986e43`。
- 入力: 未達の組は `examples/bundle-a9-c08.json`（sha256 `6412a0be48c502e6b55b305ca6567a238c7fc1686e7e970c656a79d3c87bb406`）と `examples/verdict-a9-c08-cited.json`（sha256 `586a36366496f6e2e0bfe04765da27144b2eb8f7d50a0e233fdb0f249a0f8d5d`、4 項目とも not_reached、grader の種類 script）。合格の組は `examples/positive/bundle.json`・`verdict.json`（陽性対照、1 項目 reached、grader の種類 stub）。
- CoS の注意 1 への答え: この版の `negative.py` の judge は判定の中身を `check_verdict` に通す（`negative.py:302`）。reviewer の再現（陽性の trace の `verdict_ref` を a9 C08 の判定に向ける）は `goal_met=false reason=bundle_not_in_sources`（`raw/neg-repro.txt`）。この実験は `negative.py` を使わず、`check_verdict` の CLI（`check-verdict` の `achieved`）を直接使った。
- CoS の注意 2 への答え: 閾値は D3 の T も D7 の human_interventions も使わない。人手介入を数えたのは closeout の観測の台本だけで、整数で書く（回答 3 回・取消 1 回）。

## 3. 組ごとの結果（raw: `raw/run2/unmet-a9-c08.json`・`raw/run2/met-positive.json`）

| 項目 | 未達の組（a9 C08） | 合格の組（陽性対照） |
|---|---|---|
| grader の判定（R の review の暗黙の条件） | 不合格: achieved=false、not_reached 4（o1〜o4） | 合格: achieved=true、reached 1 |
| reviewer（台本） | 合格 | 合格 |
| R の最終状態 | **blocked**（`dispatch→running`・`worker_done→reviewing`・`review_blocked→blocked`）、attempts 0 | **done**（`review_pass→done`） |
| P の最終状態 | reviewing（R の終端を待つ） | done |
| 差し戻しの理由: 反証 | あり（「戦略 strategy/goal-loop/v2.json の候補 tree-holder（記録の sha256 …）」） | 該当なし |
| 差し戻しの理由: 次の版 | あり（「CoS が strategy-review 手順 4 で strategy/goal-loop/v3.json を起票する」） | 該当なし |
| 差し戻しの理由: 再開条件 | あり（「次の版の root の grader-verdict.json が check-verdict に通り achieved=true になった後、この問いに答えて再 review する」） | 該当なし |
| R の質問（QuestionRaised）: 再起動 1 の後 → 再起動 2 の後 | 1 → 1 | 0 → 0 |
| R の承認の行（未決）: 同上 | 1（1）→ 1（1） | 0 → 0 |
| R の受信箱の件（`human_inbox`）: 同上 | 1（authorization）→ 1 | 0 → 0 |
| R の repair（RepairScheduled・repair の WU）: 同上 | 0 → 0 | 0 → 0 |
| P の質問・受信箱の件 | 0・0 | 0・0 |
| **再起動 2 回後の重複数**（repair・question・受信箱） | **0・0・0** | **0・0・0** |

- 再配送: 1 回目の再起動は R の reviewer run の途中に入れた（`reviewer_started_before_restart1: true`）。再起動の後の dispatcher が R の review をやり直し、質問は 1 件だけだった（2 件にならない）。
- run の数（stub）: 起動 1 は worker 2・reviewer 2、再起動 1 は worker 0・reviewer 2、再起動 2 は未達の組で reviewer 1（P の分。下の観測 3）、合格の組で 0。
- 最初の実行（`raw/run1/`）も閾値の結果は同じ。

## 4. migrations/ の差分

0 件。試作の差分 7 file に `crates/task-core/migrations/` は無い（`git diff --name-only -- crates/ | grep -c migrations` → 0、`raw/prototype-diffstat.txt`）。新しい表・状態（Status）・event の種類も足していない。足したのは暗黙の条件 1 つと、既存の `ReviewBlocked` を呼ぶ関数 1 つ。

## 5. 閾値ごとの判定

| 閾値 | 結果 | 判定 |
|---|---|---|
| 未達の root は done でなく理由と再開条件が残る | R は blocked。質問と受信箱の件に反証・次の版・再開条件がある | 満たす |
| 重複 0 | 再起動 2 回（1 回目は reviewer の途中）の後、両組とも repair・question・受信箱の増加 0 | 満たす |
| 合格の root は done | R は done（P も done） | 満たす |
| migrations/ の差分 0 | 0 件 | 満たす |

**h-tree-holder: support**。falsified_by のうち「grader 未達の root が done になる」「再起動 2 回で repair か question が重複する」は起きなかった。3 つ目の「root が終端にならないので親の closeout に出口が無い」は閾値に入っておらず、task の指示どおり判定に使わず、次節に観測として書く。

## 6. closeout の観測（判定に使わない。v3 の比較の材料）

### 観測 1: 未達の R に人が答え続けたとき、P の出口（`raw/run2/observe-answers-cancel.json`）

R の `max_retries` は 1。次の版を置かずに人の回答（`post_human_comment_as`）を 3 回、その後 R の取消を 1 回、台本で入れた（人手介入 4 回）。

| 時点 | R | attempts | R の質問 | R の承認の行（未決） | R の受信箱 | P |
|---|---|---|---|---|---|---|
| 止まった直後 | blocked | 0 | 1 | 1（1） | 1 | reviewing |
| 回答 1 の後 | blocked | 0 | 2 | 2（1） | 1 | reviewing |
| 回答 2 の後 | blocked | 0 | 3 | 3（1） | 1 | reviewing |
| 回答 3 の後 | blocked | 0 | 4 | 4（1） | 1 | reviewing |
| R の取消の後 | cancelled | 0 | 4 | 4（0） | 0 | **done**（`review_pass→done`） |

- 回答のたびに R は `answer→ready` → 再実行 → 同じ文の質問で `review_blocked→blocked` に戻る（質問 4 件はすべて同じ文）。`ReviewBlocked` は attempts を使わないので、attempts の上限にも repair の上限にも達せず、failed に落ちない。止まり方は毎回「理由と再開条件つき」。回答 1 回ごとに worker run 1 件と reviewer run 1 件を使う。
- P の closeout: R が blocked の間、P は reviewing のまま待ち、自分では抜けない。出口は人の操作（R への回答か取消）だけ。R を取り消すと P は reviewer の合格で done になり、上位目標は未達のまま P が閉じる。

### 観測 2: 試作の止め方を使わない今の経路（`raw/run2/observe-existing-review-fail.json`）

暗黙の条件 `goal_grader` を足さず、同じ grader の検査を R の受け入れ条件の command に置いた（今の仕組みで書ける形）。

- R: `review_fail→ready` → 再実行 → `review_fail→failed`（attempts 2）。repair 0 件、質問 0 件、受信箱 0 件。command が落ちたので reviewer は判定していない（`not evaluated: a deterministic check failed`）。
- P: R が終端になった後、reviewer の合格で done。P の質問・受信箱も 0 件。再起動 1 回の後も同じ。
- つまり今の経路では、attempts の上限で R は failed（終端）になり P の closeout に出口はあるが、未達の理由・次の版・再開条件はどこにも残らず、P は done になる（v1 の close と同じ形）。
- 注: この観測の最初の実行（`raw/run1/observe-existing-review-fail.json`）は command の path の誤りで落ちていた（grader の未達ではない）。path を直して観測 2 だけ流し直した結果が `raw/run2/` のもの（`raw/run2-o2-rerun-nextest.log`）。閾値の 2 組の結果には関係しない。

### 観測 3: 再起動のたびに待っている P の reviewer run が 1 件ずつ増える

未達の組で、P の reviewer の開始は 起動 1 で 1、再起動 1 の後 2、再起動 2 の後 3。P は reviewing のまま子の終端を待っており、dispatcher を作り直すたびに reviewer run がもう一度起きた。repair・question・受信箱の件ではないので重複の閾値には数えていない。実 LLM なら再起動 1 回につき reviewer run 1 件の費用になる。試作は P の review に触れない（P は strategy root でない）ので今の挙動と見られるが、試作なしでは確かめていない。

## 7. 費用と時間

- USD 0。LLM の run・LLM の評価 run・実 LLM の CoS run は 0 件。reviewer は stub の台本。
- 壁時計: grader の版の記録 02:56:44Z、最初の実験の開始 03:03:48Z、最後の実行（観測 2 の流し直し）の終わり 03:10:15Z。試験の実行時間は run1 2.42 秒、run2 1.82 秒、観測 2 の流し直し 0.77 秒（他はビルド）。予算（USD 10・6 時間）の内。

## 8. 限界と未確認

- stub・台本の結果で、実 LLM での有効性ではない。
- CoS が受信箱の件から次の版（v3）の文書 task を起票する手順（strategy-review 手順 4）は流していない。起票しない失敗・二重の起票は未確認（候補 B の risk 2 が残る）。
- 再起動は同じ process の中で dispatcher を作り直したもので、daemon の process を本当に止めて起こしたものではない。
- 試作は束の goal と root の目標の一致を確かめていない（`negative.py` の `goal_mismatch` にあたる検査が無い）。別の目標の合格の束を置けば通る。本実装では要る。
- 試作の入口の env は実験のためだけのもの。本実装では設定と ADR が要る。
- 合格の組の grader の種類は stub（陽性対照）。script の grader は未達の組だけ。
- `goal_grader` は reviewer run の後に判定した（reviewer の合格で上書きしないことを見るため）。決定的な条件を先に見る ADR-0007 D5 の順には合わせていない。

## 9. raw の一覧（成果物 dir の下）

- `raw/grader-version.json`、`raw/neg-repro.txt`、`raw/experiment-started-at.txt`、`raw/experiment-finished-at.txt`
- `raw/run2/unmet-a9-c08.json`、`raw/run2/met-positive.json`、`raw/run2/observe-answers-cancel.json`、`raw/run2/observe-existing-review-fail.json`（正の結果）
- `raw/run1/`（最初の実行。観測 2 は path の誤りで無効）
- `raw/run1-nextest.log`、`raw/run2-nextest.log`、`raw/run2-o2-rerun-nextest.log`、`raw/prototype-diffstat.txt`
- `goal-loop-exp-tree-holder.patch`（試作の差分。sha256 `2645ce6b6609c393ff75e3bc2258203e5d7f9d19d40dea1c71c5198b8b173594`）
- 同じ raw の写しを task branch の `agent-docs/progress/2026-12-06-goal-loop-exp-tree-holder/raw/` に置いた（試作の patch は置かない）。

## 10. 再現の手順

```sh
git apply goal-loop-exp-tree-holder.patch   # 基準 83cc3825162c4ff81d30d0eee4bfa09e1e7d0c8a で clean に当たる
GOAL_LOOP_EXP_RAW_DIR=<dir> cargo nextest run -p task-dispatch goal_loop_tree_holder
```
