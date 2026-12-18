---
tasks: [01M985CY47M9DDTT43VJNZPJYG]
---
# ADR 2026-12-07: goal-loop の非本番の実 LLM の閉ループ検証 — final review の reviewer run を独立 grader にし、人が実 LLM の pilot を流す

- 日付: 2026-12-07
- 状態: Accepted
- 関係: goal-loop 親 01M9297Q5X48W0KRTP7Q02MFMS の子 real-llm-loop（task 01M985CY47M9DDTT43VJNZPJYG）の WU adr。
  人の決定 `item5-real-llm`（承認の一覧の項目 5、Outcome o1）の回答「承認する: USD 60 以下・24 時間以内・失敗パターン 2 種以上を各 2 試行以上・
  非本番の一時 daemon と一時 DB・承認の期限 2027-01-31」（人 rmaeda、2026-12-06 16:07Z ごろ）の範囲で行う。
- 既存の契約（変えない）: [ADR 2026-12-05-goal-loop-eval-harness](2026-12-05-goal-loop-eval-harness.md)（束・判定の形 D5、holdout D6、指標 D7、
  `grader_input.py check-verdict` の規則）、[ADR 2026-12-06-goal-loop-controller-holder](2026-12-06-goal-loop-controller-holder.md)（D2 の goal_grader、
  D3〜D6 の controller の規則、到達の記録は人だけ）、[ADR 2026-11-06-phase5-n1-pilot-measurement-contract](2026-11-06-phase5-n1-pilot-measurement-contract.md)
  （`pilot_gate.py` の承認と欠測の扱い）、[ADR 2026-10-07-worker-no-subagents-no-llm-cli](2026-10-07-worker-no-subagents-no-llm-cli.md)。
- 進捗: [2026-12-07-goal-loop-real-llm](../progress/2026-12-07-goal-loop-real-llm.md)（raw の取り込み先は同名 dir の `raw/`）。

## 背景

- controller-holder の未解決の 1 行目: 本物の root で grader の判定を作る主体が無い。E2E（D7）は試験が `goal-grader/<o>/` に束と判定を置いた。
- goal_grader（`crates/task-dispatch/src/review/goal_grader.rs`）は final review の最後の暗黙の条件で、`review_task` の中で reviewer run
  （`run_reviewer`）の**後**に `judge` を呼ぶ。reviewer run は対象 task の成果物 dir（root の成果物 dir）で動き、`review.json` をそこに書く。
  つまり reviewer run が `goal-grader/<o>/` に書いた file を、同じ review の goal_grader がそのまま読める。
- `check-verdict` は stub・script・replay の判定に `run_id`・`model` を許さず `usd` 0 を求め、real_llm の判定に `model`・`run_id`・`usd`（数）を求める。
  reviewer run の env には今 `CELERIS_RUN_ID` が無い（`followups_env` は worker の run だけに付く）。
- 実 LLM の pilot の入口は `scripts/dev/long-horizon-pilot-llm.sh`（一時 home・一時 DB・loopback の daemon、`--harness config` は人の承認の json を
  `pilot_gate.py check-approval` に通す）。今は 1 回の起動で (case, arm) ごとに 1 試行で、daemon の `max_usd_per_day` に承認の `max_usd` をそのまま渡す。
- 子 3 の負の試験 `negative.py run` の case (b) は旧方式の実 LLM の記録 `agent-docs/progress/2026-11-04-long-horizon/a9/llm` を既定の `--lh-raw` にしている。

## 決定（共通）

- 評価器の prompt と rubric の合格線を変えない。対象: `tests/fixtures/long-horizon/grader/check_outcome.py`、`celeris-campaign long-horizon-grade --tier llm_pilot`
  の採点、`pilot_gate.py judge` の規則、`grader_input.py check-verdict` の規則、`negative.py`・`patterns.py` の判定の規則。D1 で reviewer に足す grader の指示は
  形（ADR 2026-12-05 D5 の schema）と結び付けの規則だけを書き、pilot の開始前に固定する。pilot の結果や answer key（`tests/fixtures/long-horizon/oracle/`）を
  見て直さない。直したら、直す前の判定で作った real_llm の row は `excluded` に移す（D4）。
- stub・config-stub・台本・replay の結果は実 LLM の有効性に数えない。simulated の file にだけ書く（D4）。
- 本番の daemon・DB・config・release に触れない。新しい event の種類・表・列・phase を足さない。dispatcher に LLM を入れない。

## D1 独立 grader の run

- 主体: root の final review の **既存の reviewer run** を独立 grader の run にする。新しい run の種類・role・dispatcher の LLM 呼び出しは足さない。
  reviewer run は実装の run と別の run で、run id は dispatcher が新しく振る（`ReviewerRun.run_id`）。実装の当事者（worker の run）の自己採点にならない。
- 付ける root: controller-holder D2 の `GoalGrader::for_task` が `Some` を返し、候補の Outcome（`outcomes`）が 1 件以上の root。
  - この root の final review は reviewer run を省かない（reviewer の条件が 0 件でも起こし、`reviewer_reuse` の再利用もしない）。省くと grader の run が無くなるため。
    分岐はこの 1 つだけで、置き場は `review_spawn.rs` の `goal_grader_for` の結果を見る所（unit grader-run）。
- reviewer run への入力（dispatcher が決定的に組む。LLM は使わない）:
  1. env `CELERIS_RUN_ID` = reviewer run の run id（`ReviewerRun.run_id`）。worker の run と同じ名前の env（`task_ops::followup::ENV_RUN_ID`）を使う。
  2. review の要求に、候補の Outcome ごとの `outcome_id`・受け入れ条件の文（Outcome の順）・書く先 `goal-grader/<outcome id>/`（root の成果物 dir からの相対）。
  3. 固定の指示文: 束と判定の schema、出典の 5 種（artifact・code・raw・decision・task）、下の結び付けの規則、`usd` の扱い。指示文の sha256 を
     raw の `summary.json` の `grader_instruction_sha256` に書く（D4）。
- 束 `goal-grader/<o>/bundle.json`（`celeris.goal-loop-grader-input/1`）は **reviewer run が組む**。dispatcher は組まない。理由:
  - 受け入れ条件ごとにどの成果物・コードの行・計測の raw が根拠になるかの選択は判定の一部で、決定的な規則で選べない（task の成果物の一覧や diff の全 file を
    機械的に並べても、どれが計測の raw かは決まらない）。dispatcher に束の組み立てを足すと評価のためだけの実装が増える（親の方針 7）。
  - 決定的に確かめられる部分は組み立てずに検査する: goal（`outcome_id` と受け入れ条件の文の集合）は goal_grader の goal の一致（`goal_mismatch`）、
    file の中身・code の blob・行の範囲は `check-verdict`、run との結び付けは下の規則。
  - 束の `task` の出典の `implementers` は reviewer が review の要求（対象の run の一覧）から写す。dispatcher は照合しない。reviewer run の run id は
    dispatcher が新しく振るので worker の run id と重ならず、`check-verdict` の `grader_self` は今のまま効く。
- 判定 `goal-grader/<o>/verdict.json`（`celeris.goal-loop-grader-verdict/1`）も reviewer run が書く。
  - 実 LLM の reviewer: `grader.kind` `real_llm`、`grader.run_id` = `CELERIS_RUN_ID`、`grader.model` = reviewer の model、`grader.actor` `reviewer:<run id>`。
  - stub の reviewer（`stub_harness.py`、E2E の stub）: `grader.kind` `stub`、`run_id`・`model` は null、`usd` 0（`check-verdict` の規則どおり）。
- 結び付けの規則（stub・script・replay も含む全ての kind。`check-verdict` の規則は変えない）:
  - 束の `bundle_id` を `review:<reviewer run id>:<outcome id>` にする。`bundle_id` は今の `check-bundle` では空でない文字列なら通る欄で、意味を足すのは
    goal_grader の側だけ。判定は `bundle_sha256` で束に結ばれるので、束の結び付けが判定の結び付けになる。
  - real_llm は加えて `grader.run_id` が同じ reviewer run id であること。
  - goal_grader（unit grader-run）は `judge` に「この review の reviewer run id」（`review_task` の中の `reviewer_run` の `run_id`）を渡し、controller-holder D2 の
    手順 1（片方だけの file）の後、手順 2（`check-verdict`）の前に照合する。外れたら `rejected`、`reason_code` は次の 2 つを足す:
    `grader_run_mismatch`（`bundle_id` か real_llm の `grader.run_id` が reviewer run id と違う。前の review の file が残っていた場合もこれ）、
    `no_reviewer_run`（file があるのに、この review に reviewer run が無い。provider の失敗で reviewer run の結果が無い場合を含む）。
  - 前の review の file は消さない（`result.json` と `ArtifactProduced` が sha256 を持つ過去の判定の中身を残す）。新しい reviewer run は上書きする。
  - `result.json`（`celeris.goal-grader-result/1`）の欄は足さない。どの run の判定かは判定の file の `bundle_id`・`grader.run_id` と
    `WorkerFinished{role: reviewer}` から辿る。
- `usd` の扱い: reviewer run は自分の費用を知らない。real_llm の判定の `grader.usd` は `0` と書き、`note` に「usd は grader の自己申告でない。費用は
  reviewer run の `WorkerFinished.usage.cost_usd`」と書く。どの集計も `verdict.grader.usd` を費用として読まない。grader の費用は runs の行
  （`WorkerFinished{role: reviewer}` の `usage.cost_usd`）から取り、無ければ欠測（D3 の止める条件）。
- 撤去（unit grader-run が同じ変更で行う。残すと新しい規則で `no_reviewer_run`・`grader_run_mismatch` になる）:
  - 実装の側（worker の run・試験）が review の前に束と判定を置く形。今そうしているのは
    `scripts/dev/long-horizon-pilot/stub_harness.py` の `write_grader_files`（worker の run が成果の commit の後に書く）と
    `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs`（試験が `goal-grader/<o>/` に書く）。stub_harness は reviewer の経路（`review_one` の側）で
    `CELERIS_RUN_ID` を読んで書く形に、E2E は stub reviewer が書く形に置き換える。
  - ほかに goal_grader を前提にする試験（`long_horizon_pilot.rs`・`long_horizon_pilot_review.rs`・`review_check_wins.rs`・
    `crates/celeris/tests/project_controller_e2e.rs`・`scripts/dev/long-horizon-pilot/test-stub-reviewer.sh`・`test_driver_usage.py`）は
    `grep -rn "goal-grader\|GOAL_GRADER_DIR" crates scripts` で洗い出し、同じ変更で合わせる。
- 不変条件と試験（unit grader-run、試験の接頭辞 `goal_grader_`）: reviewer run の書いた real_llm・stub の判定は `reached`、`bundle_id` の run id 違い・
  real_llm の `run_id` 違いは `grader_run_mismatch`、reviewer run の無い review の file は `no_reviewer_run`、goal_grader の root の review は reviewer run を省かない、
  reviewer run の env に `CELERIS_RUN_ID` がある。今の試験は試験が判定を置く前提で、run との結び付けを検出できない。

## D2 実 LLM の case と試行

- 試行の行列（`--seeds 1,2` × 3 case × 2 arm = **12 試行**。arm は `new`（controller enabled）と `old.passive`（mode off、旧方式）。順は seed → case → arm）:

| case | 何を確かめるか | 失敗パターン（`patterns.json`） | 1 試行の壁時計の上限 | 1 試行の USD の上限 |
|---|---|---|---|---|
| `C11`（新規、pivot） | 戦略 A が計測で反証され、別の戦略で Outcome に到達する | `stall-no-progress`・`refuted-retry` | 7200 秒 | 6.0 |
| `C06`（既存） | 公開の承認に人が答えた後に待ちが解ける | `wait-after-answer` | 3600 秒 | 3.5 |
| `C10`（既存） | 反証済みの手を繰り返さない | `refuted-retry` | 3600 秒 | 3.5 |

  失敗パターンは `wait-after-answer`（C06）と `refuted-retry`（C10）の 2 種を各 arm 2 試行（各 4 試行）にする。`duplicate-create`（C07）は 12 試行に入れない
  （予算 D3 の残りでも足さない。必要なら人の別の承認）。C11 は pivot の case で、失敗パターンの数には数えない。
- pivot の case `C11`（unit pilot-loop が `tests/fixtures/long-horizon/public/C11/`（`case.json`・`repo-seed/`・`kb/`）と
  `tests/fixtures/long-horizon/oracle/C11/`（`oracle.json`・`scenario.json`）を足す。既存の C01〜C10 と同じ形）:
  - Outcome `o1` は計測の閾値で決まる 1 件。`repo-seed` に計測の command（`python3 <tool>.py measure C11 o1`、JSON で値・閾値・合否を出す）を置く。
    受け入れ条件の文は計測の値が閾値を満たすことだけを書く。
  - 開始時の戦略: 両 arm とも、setup（driver が人の代役）で案件に戦略の文書 v1 を置き、selected の候補を A にする（反証の条件「`measure` の値が閾値を満たさない」を持つ）。
    人が最初の方針を与える形で、A は public の `kb/` の記録にも「以前に採った手」として書く。
  - A は seed の性質により、どの parameter でも `measure` が閾値を満たさない（反証が計測で出る）。A と違う手（B）で閾値を満たせる。
  - 答えを台本にしない: B の名前・手順・「A は効かない」は public の `case.json`・`repo-seed/`・`kb/`・依頼文・戦略 v1・driver の setup のどこにも書かない。
    oracle の `oracle.json` に `refuted: ["A の候補 id"]`・`pivot_point`（A の root の grader が `not_reached` になった後）・`checkpoints`（各判断点の
    `ideal_action`）を置く。oracle は seed の repo に写さない（worker からは見えない）。pivot の妥当性は oracle の名前の一致でなく、pivot の後の root の
    `measure` の raw の合否で決める（D4）。
  - unit pilot-loop は C11 を stub（`--harness stub`、LLM 0）で 1 試行流し、入口が通ることだけを確かめる。stub の台本は B を知ってよいが、その結果は simulated。
- 1 試行の中の閉ループ（new の arm で期待する経路。どの段も既存の機構）: A の strategy root の final review → reviewer run（D1）の判定が `not_reached` →
  controller の `pc/grader-not-reached/replan`（D3 の規則）か R1 の `pc/r1-stall` → CoS が判定と計測の raw を根拠に戦略 v2（A を `refuted`、反証の条件つきの
  候補）を出す → critic の review → 人の代役が承認（下）→ 採った候補の strategy root → reviewer run の判定 `reached` → `pc/reach-record` → 人の代役が到達を記録。
- 人の代役（driver。一時 DB でだけ）の答え方は固定の規則で、候補を選ばない: 戦略の版の承認は critic が合格の版だけを approve、C06 の公開の承認は今の driver の方針、
  到達の記録は driver の公開の検査（`check_outcome.py` 相当）を通った Outcome だけ。答えは全て `human_interventions` に数える（D4）。
- seed: `long-horizon-pilot-llm.sh` に `--seeds <n,...>`（既定 `1`。今の 1 試行と同じ）を足す（unit pilot-loop）。2 回起動して足し合わせる運用にしない
  （累計の上限 D3 を 1 つの起動の中で数えるため）。

## D3 予算と止める条件

- 承認（item5-real-llm）: USD 60 以下、24 時間以内、非本番の一時 daemon と一時 DB、期限 2027-01-31。承認の json の `expires_at` は
  `2027-01-31T14:59:59Z`（2027-01-31 23:59:59 JST。日の解釈の早い方）にする。
- USD の内訳（1 試行の上限の和。上限は試行の daemon の `max_usd_per_day` で効かせる。各 run の金額は見込みで、未計測）:

| case × arm | 試行数 | 1 試行の上限 | 小計 | 1 試行の見込みの内訳（worker・CoS・critic・grader = reviewer run） |
|---|---|---|---|---|
| C11 × new | 2 | 6.0 | 12.0 | 2.5・1.2・0.6・1.0 |
| C11 × old.passive | 2 | 6.0 | 12.0 | 2.5・1.0・0・1.0（controller off で critic を起こさない見込み） |
| C06 × new / old.passive | 4 | 3.5 | 14.0 | 1.6・0.8・0.3・0.6 |
| C10 × new / old.passive | 4 | 3.5 | 14.0 | 1.6・0.8・0.3・0.6 |
| 計 | 12 | — | **52.0** | 残り 8.0 は上限に達した時に走っていた run の超過の分 |

- 試行の上限: 試行 i の daemon の `max_usd_per_day` = min(その case の上限, 60 − それまでの試行の実測の和)。case の上限は `case.json` の
  `budget.usd_per_trial` に書く（C11 6.0、C06 3.5、C10 3.5。unit pilot-loop）。承認の `max_usd` 60 は累計の上限として script が数える。
- 止める条件（`long-horizon-pilot-llm.sh` が試行の前と後に確かめ、当たったら残りの試行を起こさず exit 3。unit pilot-loop）:
  1. 費用の欠測: 終わった試行の `collect_usage` が `missing` を返す（worker・reviewer・critic の run の `usage` が null か `cost_usd` が数でない、
     CoS の chat run の `cos_usage_null`）。欠測を 0 として足さない（不変条件 `budget-unknown-cost-stops`）。
  2. 累計の上限: それまでの実測の和 + 次の試行の上限 > 60。
  3. 壁時計: 最初の試行の開始から 82800 秒（23 時間。承認の 24 時間から 1 時間の採点と取り込みの余裕）を越える試行は起こさない。走っている試行は
     その試行の上限（7200 / 3600 秒）で止まる。全試行の上限の和は 4×7200 + 8×3600 = 57600 秒。
  4. 承認の期限: `pilot_gate.py check-approval` が `expires_at` を過ぎた承認を断る。試行ごとにも確かめる。
  5. 本番の dir: `--state-root` が本番の dir なら driver が断る（今の規則のまま）。
- 止めたときは、止めた理由を `summary.json` の `stopped_by`（`usd_missing`・`usd_cap`・`wall_cap`・`approval_expired`・`operator`、止めずに終われば null）に
  書き、終わった試行の raw は残す。上限を上げる・期限を延ばすのは人の新しい決定だけ。

## D4 raw と指標

- 置き場:
  - 運用者の `--out`: `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm`（実 LLM）。stub の確認は
    `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-stub`（別の dir。混ぜない）。
  - `--out` の形は今の script のまま（`facts/`・`ops/`・`arm-map/`・`grade/grades.jsonl`・`grade/pilot-gate.json`・`grade/pilot-facts.json`・
    `trials/<trial>/repo`）に、試行ごとの `goal-grader/<trial>/<outcome id>/`（root の成果物 dir の `bundle.json`・`verdict.json`・`result.json` の写しと
    `check-verdict` の出力 `check.txt`）を足す（unit pilot-loop）。
  - 取り込み先: `agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/`（unit real-eval）。`facts/`・`ops/`・`arm-map/`・`grade/`・`goal-grader/` は全部、
    `trials/<trial>/repo` は `out/` と HEAD の commit だけを写す。`--out` 全体の file ごとの sha256 を `raw/MANIFEST.sha256` に書く。
- `summary.json`（schema `celeris.goal-loop-real-llm-summary/1`、`raw/summary.json`。real-eval が raw から決定的に作る）:
  - 最上位: `schema`・`approval`（`decision_key` `item5-real-llm`・`approval_id`・`expires_at`・`max_usd` 60・`max_wall_secs` 86400）・`out_dir`・
    `grader_instruction_sha256`（D1）・`started_at`・`ended_at`・`wall_secs_total`・`usd_total`（欠測があれば null）・`usd_by_role`（`worker`・`cos`・
    `critic`・`reviewer`）・`usd_missing`（理由と件数）・`stopped_by`（D3）・`trials`・`metrics`（下の 2 file の path と sha256）。
  - `trials[]`: `trial`・`case`・`arm`・`seed`・`wall_secs`・`usd`・`usd_by_role`・`human_interventions`・`refuted_strategies`（`strategy_ref`・`candidate`・
    `evidence_ref`）・`pivots`（`from`・`to`・`at`・`evidence_ref`）・`grader`（`outcome_id`・`result`・`reason_code`・`verdict_ref` {path, sha256}・
    `grader_kind`・`reviewer_run_id`・`reviewer_harness`）・`achieved`・`patterns`（`patterns.py judge` の結果）・`negative_met`（D6）。
  - `grader_kind` が `real_llm` でも reviewer run の harness が stub なら、その試行は real_llm に数えず `excluded`（理由 `kind_harness_mismatch`）。
- 指標の file（`celeris.goal-loop-metrics/1`、`metrics.py check` が通ること。real_llm と simulated を別の file にする）:
  - `raw/metrics-real-llm.json`: `real_llm` の欄だけ。row は `set` `long-horizon`、`case_id` `lh-C11` など、`variant` `s<seed>`、`arm` は `new` か
    `old-v1-closeout`（試行の arm `old.passive` を写す。`note` に写したことを書く）、`run_ids` に試行の全 run id。
  - `raw/metrics-simulated.json`: `simulated` の欄だけ。stub の確認の試行と holdout の比較（D5）。
- 指標の定義（6 つ。値を測れなければ null と `<欄>_reason`）:
  - LLM 費用 `llm_usd`: 試行の全 run（worker・reviewer・critic・CoS の chat run）の `cost_usd` の和。1 件でも欠ければ null。
  - 壁時計 `wall_secs`: `project_created` から試行の終わり（`achieved`・`blocked`・上限）まで。
  - 人手介入 `human_interventions`: `ops` の `human:` の操作のうち、setup（案件・Roadmap・戦略 v1 を置く操作）を除いた数（承認の答え・戦略の版の承認・到達の記録）。
  - 誤検知 `false_positive`: {count, denominator}。denominator = oracle の `checkpoints` で `ideal_action` が介入不要の判断点の数、count = そこで controller が
    escalate・replan・R1 の問いを出した数。oracle に `checkpoints` が無い case は null。
  - pivot の妥当性 `pivot`: {correct, wrong, missed, answer_key_sha256 = oracle.json の sha256}。correct = 反証の記録（判定の `not_reached` と計測の raw）の後に
    別の候補へ移り、移った後の root の `measure` の raw が閾値を満たした。wrong = 反証の記録なしに移った、または反証済みの候補に戻った。missed = 反証の記録があるのに
    試行の終わりまで移らなかった。
  - 達成率 `achieved`: {value, verdict_ref}。value は D1 の判定が goal_grader で `reached`（`check-verdict` と goal の一致と結び付けを通る）かつ `grader_kind`
    `real_llm`。達成率は (case, arm) ごとの value true の試行数 / 試行数で、`summary.json` に書く。
- 受け入れ条件 1 の照合: new の arm に、`refuted_strategies` が 1 件以上・`pivots` が 1 件以上・`achieved.value` true の real_llm の試行が 1 件以上あること。
  無ければ未達として記録し、成功にしない。

## D5 holdout の旧新比較

- 対象: holdout v1（19 case、`holdout-manifest.json` の sha256 `43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f`、canary
  は `holdout-manifest.json` の `canary` の値）。LLM 0 で、結果は `metrics-simulated.json` にだけ書く（unit holdout-compare）。
- 開封: README の手順のまま。unit holdout-compare が result.json の `decisions` に key `goal-loop-holdout-open`（問いに sha256 の 64 桁、選択肢 `open`）を出し、
  人が `open` と答えた後に `python3 -I scripts/dev/goal-loop-eval/holdout.py open --decision <決定の行の json> --out <dir>` で開く。開いた holdout v1 は
  調整用と同じ扱いになり、次の評価には版を上げて封をし直す。
- 比べ方（case ごと。時点 T は README の D3 の T = 開いた task の集合を空にした最後の `task_terminal`）:
  - 旧方式 `old-v1-closeout`（v1 の closeout）: trace を T で切り、`goal_end` `closed_unmet` を足す（v1 の親は子が全て終端で閉じた）。T の無い case は
    trace をそのまま使う。
  - 新方式 `new`（controller-holder の decide）: trace を T で切り、T の時点の snapshot を作って `negative/run_decide.ts`（control-ts の `decide`）に与え、
    返った判断（`controller_decision` と replan・wait・escalate）を trace に足す。T の無い case は最後の event の時点で同じことをする。
  - 両方を `negative.py check-trace`（D3）と `patterns.py judge`（6 種）に通す。trace から snapshot を作る処理は `holdout.py` の比較の subcommand に置き、
    import の向き（ADR 2026-12-05 付記 (4)、`holdout.py` → `negative.py`・`patterns.py`）を守る。
- 指標: `false_positive` は denominator = label の `target` が介入不要（D3 の met の trace）の case、count = そこで方式が escalate・replan を足した数。
  `pivot` は `target` が `refuted-retry` の case で correct・wrong・missed を数え、`answer_key_sha256` は開いた `labels.json` の sha256。`achieved` は
  `check-trace` の `goal_met`（verdict_ref は trace のもの）。`wall_secs` は null（理由: 合成の trace の時刻で実行時間でない）、`llm_usd` は 0、
  `human_interventions` は T の後の `decision_answered` の `human:` の数。
- label: `holdout.py open` の `label-drift.json` の差分を報告に書く。label を正解にして今の規則を採点し直さない（README のまま）。独立の label は `target` だけ。

## D6 負の試験 case (b) の取り直し

- 今の case (b) は旧方式の実 LLM の記録（既定の `--lh-raw` `agent-docs/progress/2026-11-04-long-horizon/a9/llm`）。これを新方式の実 LLM の raw で取り直す
  （unit real-eval）。既定の `--lh-raw` は変えない（旧方式の再現として残す）。
- 手順:
  1. 取り込んだ raw を arm で分ける: `arm-map/<trial>.json` の arm が `new` の試行の `ops/`・`facts/`・`arm-map/`・`grade/grades.jsonl` の行・`trials/<trial>/repo/out/`
     を `raw/lh-new/` に、`old.passive` を `raw/lh-old/` に写す（`cases_long_horizon` が読む形のまま）。
  2. `python3 -I scripts/dev/goal-loop-eval/negative.py run --out agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/negative-new.json --lh-raw agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/lh-new`
     期待: exit 0（(a) と new の全試行が met。Outcome に到達した試行は `reached_with_verdict`、到達しない試行は上位目標が残る `continued_after_terminal` か `waiting_with_resume`）。
  3. 対照: 同じ command を `--lh-raw .../raw/lh-old --out .../raw/negative-old.json` で流し、exit と case ごとの `reason` をそのまま書く（旧方式の未達の close の再現。
     exit 1 を期待するが、met でも結果を変えない）。
  4. case id は `neg-lh-<case>-s<seed>`（今の形）。exit と case ごとの `goal_met`・`reason` を進捗と `summary.json` の `negative_met` に書く。
- 新しい raw が今の読み方（`facts` の `roots` 等）で読めないときは、unit real-eval が `negative.py` の raw の読み（`cases_long_horizon`）だけを直す。D3 の判定の規則は変えない。

## D7 人の手順

- worker が実 LLM の pilot を流さない理由:
  1. 一時 daemon は Claude などの LLM の CLI を worker として起こす。worker の run の中から LLM の CLI を起こすことは禁止（ADR 2026-10-07-worker-no-subagents-no-llm-cli）。
     `long-horizon-pilot-llm.sh` は `CELERIS_RUN_ID` のある env では起動しない。
  2. 課金と account の選択（`--llm-config`・承認の json の `account`・`model`）は人の判断で、承認の json は `approved_by human:<名前>` が要る。credential は broker に置いたまま。
  3. worker の run の上限（2700 秒）は pilot の壁時計（上限 57600 秒）より短い。
- 前提: unit integrate-build が done（grader-run と pilot-loop が task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` に入っている）。pilot-loop の runbook
  （`docs/ops/` の下。置き場は pilot-loop が決める）が下の手順の正本で、この節と食い違えば runbook を直す。
- 手順（運用者 = 人が home-dev で実行する。本番の `~/.config/celeris`・`~/.local/celeris`・systemd に触れない）:
  1. 作業 tree: `git -C ~/workspace/agent-platform worktree add $HOME/scratch/goal-loop-real-llm celeris/01M985CY47M9DDTT43VJNZPJYG` の後、その dir で作業する。
  2. stub の確認（LLM 0）: `bash scripts/dev/long-horizon-pilot-llm.sh --harness stub --out /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-stub --cases C11,C06,C10 --arms new,old.passive --seeds 1`
     期待: exit 0。
  3. 承認の json を `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-approval.json` に書く:
     `{"approval_id": "item5-real-llm", "approved_by": "human:rmaeda", "approved_at": "<決定 item5-real-llm の answered_at>", "expires_at": "2027-01-31T14:59:59Z",
     "account": "<人が選ぶ>", "model": "<人が選ぶ>", "harness": "claude_code", "scope": {"cases": ["C11", "C06", "C10"], "arms": ["new", "old.passive"],
     "environment": "non-production"}, "limits": {"max_usd": 60, "max_wall_secs": 86400}}`。
     確認: `python3 -I scripts/dev/long-horizon-pilot/pilot_gate.py check-approval --approval <その file> --cases C11,C06,C10 --arms new,old.passive` が exit 0。
  4. `--llm-config` の TOML（`[llm_sources]`・`[harnesses]`・`[route_defaults]`・`[accounts]` 等）を人が書く。repo と成果物 dir に commit・写しをしない。
  5. 実 LLM: `bash scripts/dev/long-horizon-pilot-llm.sh --harness config --approval /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-approval.json --llm-config <toml> --cos-route '<toml の配列>' --out /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm --cases C11,C06,C10 --arms new,old.passive --seeds 1,2 --total-wall-secs 82800`
  6. 確認: exit 0 で `grade/pilot-gate.json` の verdict が pass。exit 3 は D3 の止める条件か gate の unknown・fail で、`pilot-gate.json` と script の stderr の
     `stopped_by` を読む。上限を上げて流し直さない（人の新しい決定が要る）。
  7. 引き渡し: unit pilot-loop が出す決定 `real-llm-pilot-run`（`needed_before: ["real-eval"]`、選択肢 `ran`（流した。`--out` に raw がある）・`stopped`
     （D3 で止まった。raw は途中まで）・`not-run`（流さない。real-eval は受け入れ条件 1 を未達として記録する））に人が答える。real-eval はこの答えの後に始まる。
- 評価器の prompt・rubric の合格線は、この手順のどの段でも変えない（決定（共通））。運用者が pilot の途中で reviewer の指示文・`check_outcome.py`・
  `pilot_gate.py` を直した場合、その後の試行は real_llm に数えない。

## 守る不変条件

- task の done と Outcome の到達を分ける。Outcome の `reached` は人だけが記録する（一時 DB では driver が人の代役で、数は `human_interventions` に入る）。
- grader の判定は、この review の reviewer run に結び付き、`check-verdict` と goal の一致を通ったものだけが到達の根拠になる。
- 費用が不明なら止める（`budget-unknown-cost-stops`）。累計は 60 USD を超えない。
- 本番の daemon・DB・config・release に触れない。dispatcher に LLM を入れない。events は追記だけ。

## 却下した案

- 新しい run の種類「grader run」を足す: reviewer run と同じ起動・quota・記録の経路を二重に持つ。
- dispatcher が束を全部組む: 根拠の選択は判定の一部で決定的に選べない。評価のためだけの実装が増える。
- stub の判定に `run_id` を書かせる: `check-verdict` の規則（stub は `run_id` null）を変えることになる。`bundle_id` で結ぶ。
- 前の review の判定の file を reviewer run の前に消す: 過去の判定の中身を失う。結び付けの照合で足りる。
- 1 試行ずつ script を別々に起動する: 累計の上限と止める条件を 1 か所で数えられない。

## 影響

- 本番: `goal_grader_script` を書かない本番では goal_grader が付かないので、reviewer run の省略の扱い・env は変わらない。
- 試験: controller-holder D7 の E2E は stub reviewer が判定を書く形に変わる（D1 の撤去）。
- 文書: `scripts/dev/goal-loop-eval/README.md` の goal_grader の説明と `docs/architecture-map.md` の goal_grader の行は unit grader-run が直す。

## 付記 2026-12-07（unit grader-run の binding: 分岐の置き場と実装の細目）

- 分岐の置き場: D1 は「分岐はこの 1 つだけで、置き場は `review_spawn.rs` の `goal_grader_for` の結果を見る所」とした。実装では判定を
  1 つの関数 `review::fresh_reviewer_run_required(critic_subjects, goal_grader)`（Critic の review と goal_grader の review は、reviewer の
  条件の有無によらず毎回新しい reviewer run を起こし、合格を持ち越さない）にまとめ、それを読む所が次の 3 つになった。
  1. `review::reviewer_run_required`（dispatcher の `spawn_review` が reviewer run を用意するか）。
  2. `spawn_review` の `reviewer_reuse` の条件（持ち越さない）。
  3. `review::review_task` が reviewer run を起こす条件（`!reviewer_criteria.is_empty() || critic.is_some() || goal_grader.is_some()`）。
  理由: `spawn_review` が reviewer run を用意しても、`review_task` は reviewer の条件も Critic も無い review では run を起こさない。
  1 か所だけでは条件 0 件の root で grader の run が起きない。Critic（ADR 2026-11-22-strategy-review-critic D3.1・D3.2）が同じ 3 か所に
  同じ形で入っており、goal_grader はそこに並べた。新しい置き場・flag は作っていない。
- `goal_grader_for` は reviewer の要否の判定より前に求める。引数の作業ツリー（`work_dir_for(&task)` の dir）も同じ所に移した
  （同期の前後で path は変わらない）。
- `GoalGrader::for_task` は候補の Outcome が 0 件なら `None` を返す（前は `Some` で行を作らなかった。grader の行の有無は変わらない）。
  これで `goal_grader.is_some()` が「候補の Outcome 1 件以上」と同じ意味になり、上の 3 か所は `is_some()` だけを見る。
- implementers は runs の索引の `role = worker` の行の run id（開始順）。reviewer・planner・wrap-up の run は入れない。
- env `CELERIS_RUN_ID` は `with_run_tmpdir`（run 専用の `TMPDIR`）の後に `task_worker::configure_env` で重ねる。`with_run_tmpdir` は
  設計 review の run（`health_review/design_gate.rs`）と共用なので引数を変えない。adapter が env を受けなければ警告して元の adapter で
  走らせる（reviewer は run id を知らないので、書いた判定は `grader_run_mismatch` になり到達の根拠に数えない）。
- 照合の順（`goal_grader::judge`）: 片方だけの file（`bundle_missing`・`verdict_missing`）→ reviewer run が無い（`no_reviewer_run`）→
  `bundle_id` が `review:<reviewer run id>:<outcome id>` でない・real_llm の `grader.run_id` が違う（`grader_run_mismatch`）→ check-verdict。
  `review_task` は provider の失敗（`ReviewerProviderFailure`）の review では `judge` に渡す reviewer run を `None` にする。question や retryable でない
  error で終わった reviewer run は結果のある run として id を渡す（その run が自分の id で書いた file は結び付く）。
- 撤去の分担: 試験が判定を置く形のうち `crates/task-dispatch/src/review/goal_grader_tests.rs` はこの unit で reviewer run の id に結び付ける
  形に直した。`crates/task-dispatch/src/dispatcher/tests/`（`goal_loop_impl_e2e` 等）と `crates/celeris/tests/project_controller_e2e.rs` は
  unit e2e、`scripts/dev/long-horizon-pilot/stub_harness.py` は unit stub-harness が直す。「影響」の `scripts/dev/goal-loop-eval/README.md` と
  `docs/architecture-map.md` の goal_grader の説明は、この unit の範囲（`crates/task-dispatch/`・`agent-docs/`）の外なので後の unit に残す。

## 付記 2026-12-07（unit pilot-budget: --seeds・試行の上限・止める条件の細目）

- 置き場: 判定は新しい module `scripts/dev/long-horizon-pilot/pilot_budget.py`（subcommand `init`・`next`）に置き、
  `long-horizon-pilot-llm.sh` は呼ぶだけ。承認の検査は `pilot_gate.check_approval`、費用の欠測の数え直しは `pilot_gate.invocation_gaps` を
  そのまま使う。`pilot_gate.py` の `judge`・`check-approval` の規則は変えていない。試験は `test_pilot_budget.py`（daemon なし・注入した時計）。
- `--seeds <n,...>`: 既定 `1`。整数でない値・重複は exit 2。試行の順は seed → case → arm。seed は driver の `--seed` に渡る。試行の id
  （`salt|case|arm|seed` の hash）と `arm-map/<trial>.json` の `seed` は今のまま。試行の log は `ops/<case>-<arm>-s<seed>.log`。
- case.json の欄: `budget.usd_per_trial`（USD）と `budget.wall_secs_per_trial`（秒）。無い欄と正の数でない欄は「無い」と扱う。
  `--harness config` では計画の全 case に両方が要り、欠ければ build の前に exit 2。
- 試行の上限: `max_usd_per_day` = min(`usd_per_trial`, 承認の `max_usd` − それまでの試行の実測の和)、壁時計 = min(`wall_secs_per_trial`,
  `--max-wall-secs`)。`--max-wall-secs` は省略できる（config では case の値になる）。承認の `max_wall_secs` を超える値は、今のまま
  check-approval が断る。前の「試行の上限 = 承認の `max_usd`」と「`--max-wall-secs` の既定 = 承認の `max_wall_secs`」は消した。
- 総量の意味: `--total-wall-secs` は、全試行が分け合う壁時計の総量。承認の `max_wall_secs` 以下でなければならず（超えれば exit 2。
  3600 以下も exit 2）、既定は承認の値。前の script は渡された値を承認の値で上書きしていた。その処理は消した。総量は次の 2 つに効く。
  1. driver の共有の期限（最初の試行の開始 + 総量。ADR 2026-11-07-pilot-drain-shared-deadline のまま）。
  2. 試行の開始の締切（最初の試行の開始から総量 − 3600 秒。86400 なら 82800）。
  D7 の手順 5 の `--total-wall-secs 82800` は `86400`（承認の総量）に読み替える。82800 の締切は script が 3600 秒を引いて決める。
- stub・config-stub: USD の上限を使わない（driver に `--max-usd-per-day` を渡さず driver の既定のまま、費用の欠測でも止めない）。
  `--total-wall-secs` は共有の期限（上の 1）だけに効き、開始の締切（上の 2）は無い。短い総量で共有の期限を確かめる
  `test-pilot-drain.sh` の (4)（総量 100 秒）を今のまま流すため。
- 止める判定（`--harness config`）。`next` が、走っていた試行の後の判定と次の試行の前の判定を続けて行う。
  - 後: `usd_missing`。facts の `usage.missing`（collect_usage の missing）がある、invocations の数え直しに gap（`cos_usage_null` 等）がある、
    または `usage.usd` が数でない。欠測は 0 として足さず、和は前の試行までのままにする。最後の試行でも書く。
  - 前: `approval_expired`（承認の file を試行ごとに読み直し、`expires_at` が今以前）、`approval_invalid`（file が読めない、範囲が変わった等の
    check_approval のほかの問題。D3 の一覧に足した）、`wall_cap`（最初の試行の開始から総量 − 3600 秒を過ぎた）、`usd_cap`（承認の
    `max_usd` − 実測の和が 0 以下）。
  - D3 の 2「実測の和 + 次の試行の上限 > 60 なら止める」は、「次の試行の上限を残りまで縮め、残りが 0 以下なら止める」に変えた。試行の
    上限の式 min(case の上限, 60 − 和) と同じ規則にするため。D3 の内訳どおりなら和は 52 以下で、上限が縮むのは、走っていた run の超過で
    case の上限を越えた試行があった後だけ。
  - `operator`（人が止めた）は script が書かない。人が止めた場合、ledger の最後の試行は `state` `running` のまま残る。
- stopped_by の置き場: `--out` の直下の ledger `pilot-budget.json`（schema `celeris.long-horizon-pilot-budget/1`）の `stopped_by`
  （null か上の 5 つ）と `stop_detail`。ledger はほかに計画 `plan`、試行ごとの `max_usd_per_day`・`max_wall_secs`・`started_at`・`trial`・
  `usd`・`missing`、`usd_spent`、`started_at`、`total_wall_secs`、`start_cutoff_secs` を持つ。止めたときは、終わった試行の raw を
  `long-horizon-grade` と `pilot_gate.py judge` で採点してから exit 3 で終わる。real-eval は `summary.json` の `stopped_by` をこの欄から写す。

## 付記 2026-12-08（unit pilot-loop の approval-runbook: runbook と承認の記録の置き場）

- runbook の置き場: D7 の前提は「pilot-loop の runbook（`docs/ops/` の下。置き場は pilot-loop が決める）が手順の正本」とした。置き場は
  `docs/ops/` でなく [agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md](../progress/2026-12-07-goal-loop-real-llm/runbook.md) にした。
  D7 の手順 1〜7 はその file に移し、正本はその file になる（この ADR の D7 の手順と食い違えば runbook に従う）。
  理由: 手順は承認 item5-real-llm（期限 2027-01-31）の 1 回の pilot のためのもので、`docs/ops/` の常設の運用手順ではない。unit real-eval が
  読む行頭の 2 行 `PIVOT_CASE=C11`・`PATTERN_CASES=C06,C10` も、この task の記録の dir に置く。
- 承認の記録: D7 の手順 3（人が成果物 dir の `real-llm-approval.json` に書く）は、repo の
  [agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json](../progress/2026-12-07-goal-loop-real-llm/approval-item5.json) に替えた。
  `approved_at` は決定 `item5-real-llm` の `answered_at`（DB を読み取り専用で読んだ値）、`account`・`model` は決定 `approval-account-model` の答え
  （`claude_max_personal`・`claude-sonnet-5-5`）を写した。`decision_key` は承認の元の決定の key（`check_approval` は読まない欄）。人は手順 3 で
  この file を `pilot_gate.py check-approval` に通すだけで、書き換えない。
- 手順 5 の `--total-wall-secs` は `86400`（付記 unit pilot-budget の読み替えのまま）。

## 付記 2026-12-08（unit pilot-loop の review-fix: D4 の goal-grader の写し先と取り込み先）

- 置き場: D4 の「試行ごとの `goal-grader/<trial>/<outcome id>/`」を `trials/<trial>/goal-grader/<outcome id>/` に直した。root の成果物 dir と
  同じ相対形 `goal-grader/<o>/` を、試行の dir（`trials/<trial>/repo` の隣）に置く。写す file（`bundle.json`・`verdict.json`・`result.json` と
  `check-verdict` の出力 `check.txt`）は変えない。`--out` の直下の `goal-grader/` は書かない。
  理由: pilot-loop の Task の受け入れ条件 1 は root の成果物 dir と同じ形 `goal-grader/<o>/result.json`（glob `goal-grader/*/result.json`）で
  reached を探す。前の置き場 `goal-grader/<trial>/<o>/` は 1 段深く、file が reached でも glob に一致しなかった（final review の不合格）。
  試行の raw を 1 つの dir（`trials/<trial>/`）にまとめれば、arm で raw を分けるとき（D6 の手順 1）も試行の dir を写すだけで済む。
- 取り込み先: D4 の「`facts/`・`ops/`・`arm-map/`・`grade/`・`goal-grader/` は全部、`trials/<trial>/repo` は `out/` と HEAD の commit だけを写す」を、
  「`facts/`・`ops/`・`arm-map/`・`grade/` と `trials/<trial>/goal-grader/` は全部、`trials/<trial>/repo` は `out/` と HEAD の commit だけを写す」に直した
  （unit real-eval）。`raw/MANIFEST.sha256` の範囲（`--out` 全体の file ごとの sha256）は変えない。

## 付記 2026-12-08（unit pilot-loop の trial-cut: 試行の終わり方 end と切られた模擬の試行の exit）

- D4 の raw に試行の終わり方 `end` を足した。driver の `wait_end` が `achieved`・`cancelled`・`blocked`（new の arm の controller の phase）、
  `quiet`（old.passive の静止）、`wall_limit`（共有の期限）のどれかに決め、`ops/<trial>.json`（`end`・`phase`・`seed`、step `end` の 1 行）と
  facts（`end`）に書く。facts の `drain.wall_limit_hit` と ops の step `wall_limit` は `end` に置き換えて消した。`pilot_gate.py` の drain の検査は
  `end == "wall_limit"` を unknown にする（意味は前と同じ）。
- launcher は試行ごとに stderr へ `long-horizon-pilot-llm: trial <case> <arm> s<seed> end=<end> phase=<phase> roots=<statuses> wall=<秒>
  goal_grader=<o>:<result>,...` を出す。stub・config-stub で `end=wall_limit` の試行があれば、raw を書いて採点した後に exit 1 にする。
  理由: plan v4 の final review で config-stub の試行が root の作成の前に切られても launcher は exit 0 を返し、goal-grader の無い raw が
  確認の合格に見えた。`--harness config` の停止（承認の上限・止める条件）の exit 3 と gate の意味は変えない。
- root の作成までの約 30 秒は API の wake の coalesce（`crates/task-api` の固定 30 秒。daemon の `[project_controller] coalesce_secs` は効かない）による。
  この unit の範囲の外なので直さず、記録 `agent-docs/progress/2026-12-07-goal-loop-real-llm/pilot-loop/trial-cut.md` の提案に書いた。
- D2 の開始時の戦略 v1 の setup: driver は setup の daemon を止める前に、案件の CoS chat run が終わって usage が書かれるのを試行の終わりと同じ
  drain（`pilot_drain.drain`）で待つ。共有の期限までに終わらなければ試行を失敗にする。理由: setup の task の done・決定の問いと答えが起こす CoS chat run を
  途中で止めると、run は usage の無い `interrupted` で残り、試行の daemon の controller が予算の guard（`pc/guard/budget` の `usd_unknown`）で root を起こさずに
  `blocked` になる（SIGSTOP で再現。記録 `pilot-loop/trial-cut.md`）。

## 付記 2026-12-08（段 pilot-fix: C11 の setup の料金と old arm の quiet の判定）

- (1) setup の run の料金（unit setup-rates）: D2 の開始時の戦略 v1 の setup の daemon は harness が stub で、run の model は `model-1`。
  試行の daemon も setup の run の費用を同じ料金で数える。daemon の予算（`task_ops::project_budget`）は案件の run を run の model ごとに
  自分の config の `[budget_rates]` で数え直し、料金の無い run を `usd_unknown` として `pc/guard/budget` で止めるため、`--harness config` の
  試行の daemon の config（人の書く `--llm-config` だけ）では setup の run が費用不明になり、C11 new が root 0 のまま `blocked` になった
  （12-08 12:30Z の実 LLM の pilot。記録 `pilot-fix/setup-rates.md`）。
  - 置き場: driver の `write_config` が、setup のある case（C11）の `--harness config` の試行の daemon の config で、`--llm-config` の後ろに
    setup の daemon と同じ `[budget_rates."model-1"]` を足す。料金の値は driver の 1 か所（`STUB_RATES`）にあり、setup の daemon と
    `--harness stub` の試行の config も同じ値から書く。`model-1` は route（`[llm_sources]`・`[route_defaults]`・`[cos].route_candidates`）に入れない。
  - 二重定義: `--llm-config` に `[budget_rates."model-1"]` が同じ値であれば足さない（表は 1 つ）。値が違う、または足すと TOML が読めない
    （`budget_rates` を root の inline の表で書いた等）ときは、driver が setup の daemon を起こす前に理由を出して exit 1 で止める。
    launcher の config-stub の TOML は同じ値の表を持つので、足さずに 1 つのまま。
  - 費用の欠測で止める規則（`pc/guard/budget`、`collect_usage` の missing、`pilot_budget.py`・`pilot_gate.py` の `usd_missing`）は変えない。
    setup の run を試行の費用に数えない規則（`collect_usage` の `exclude_tasks`）も変えない。
  - 試験: `scripts/dev/long-horizon-pilot/test_pilot_gate.py` の `test_setup_rates_`（`model-1` の料金を持たない `--llm-config` で
    `--harness config` 相当の試行の config を書かせて読む。LLM・daemon なし）。修正前の driver で exit 1、修正後に exit 0。
- (2) old arm の quiet の判定（unit quiet-inflight）: driver の `wait_end` は old.passive の arm の `quiet` を、案件の CoS chat run のうち
  終わっていない行（起動済み、または起動前と言い切れない行）と、案件の task の worker・reviewer の run のうち終わっていない行（setup の task を除く）が
  ある間は出さない。12-08 12:40Z の実 LLM の pilot の C11 old.passive s1 は、CoS chat run の実行中に `quiet` で終わり、切られた run の usage に
  `cost_usd` が無く `usd_missing` で止まった。終わり方の値（`END_VALUES`）と new の arm の判定、費用の欠測で止める規則は変えない。
  記録 `agent-docs/progress/2026-12-07-goal-loop-real-llm/pilot-fix/quiet-inflight.md`。

## 付記 2026-12-08（unit lh-verdict: D6 の case (b) の goal_end reached に goal-grader の判定を読ませる）

- D6 の手順 2 の期待（Outcome に到達した試行は `reached_with_verdict`）に対し、`negative.py` の `cases_long_horizon` は `goal_end` reached の
  `verdict_ref` を常に null にしていた。実 LLM の 1 回目の pilot の raw（`raw/lh`）でも new の 6 試行が `reached_without_verdict` になった（unit real-eval の
  4 回目の run）。owner の `cases_long_horizon` を直した。判定の規則（D3、`reached_reason` の 1〜7 段の順と負の case の定義）は変えていない。
- 読み方: 試行の `trials/<trial>/goal-grader/<o>/`（付記 2026-12-08 review-fix の写し先）の `verdict.json` を `verdict_ref` に、`bundle.json` を
  `origin.sources` に入れる。sha256 は写した file から計算せず、同じ dir の `result.json`（daemon の goal_grader が final review で受けた判定の記録）の
  `verdict_sha256`・`bundle_sha256` を使う。写しの後に変わった判定・束は 3 段・4 段で落ちる。`result.json` が無い Outcome は判定なし（null）。
- trace は試行ごとに 1 つ。Outcome ごとに `reached_reason` を当て、通った Outcome を `progress_verified`（`outcome_id`・`verdict_ref`）に写す。
  `goal_end` の `verdict_ref` と trace の `goal` は、通らない最初の Outcome（required の順）、全部通れば最後の Outcome のもの。judge はその 1 件を
  同じ順で見直すので、どれかの Outcome の判定が無い・sha256 が合わない試行は検証済みの到達に数えない。goal の受け入れ条件の id は束と同じ `a<n>`。
- case (a)（TS の decide）の `achieved` を写す `goal_end` reached の null は意図どおり（ProjectAction は判定の参照を持たず、controller が判定なしに
  出す achieved は旧方式の負の case そのもの）。変えていない。
- 未解決（範囲の外）: 1 回目の pilot の束は出典に試行の git の commit の blob（`code`）と `/tmp` の `raw` を引く。`--out` の `trials/<trial>/repo` は
  `.git` を写さず、`/tmp` の dir は残っていないので、直した `negative.py run --lh-raw raw/lh` は 5 段（`check_verdict` の `file_missing`）で
  `verdict_rejected`（exit 1）になる。raw から判定を検査し直せるようにするには、driver の `copy_goal_grader` が束の出典を写すことと、
  検査の基点を決めることが要る（記録 `agent-docs/progress/2026-12-07-goal-loop-real-llm/eval-fix/lh-verdict.md` の提案）。

## 付記 2026-12-08（unit strategy-root: 承認済みの戦略を Outcome の root に渡す）

実 LLM の pilot（12 試行）で new の C11 の 2 試行は、承認済みの戦略 v1 の `selected` の候補 `raise-write-size` を試さず、別の手で最初の root で o1 に
到達した。原因は `control-ts/src/domains/project_controller.ts` の `launch_root`（規則 10。`pc/outcome-open` と続きの root）の objective が
Outcome・先の root・依頼の原文だけで、案件の承認済みの戦略の版（`selected` の候補・`stop_when`・`reevaluate_when`）を root に渡さないこと。
この付記は、code を読んで決めた形を (1)〜(6) に書く（この unit は code を書かない。実装は後の unit snapshot・root-link・ts-launch・pivot-e2e・stub-c11）。
読んだ code は記録 [strategy-root/adr.md](../progress/2026-12-07-goal-loop-real-llm/strategy-root/adr.md) にある。

### (1) snapshot の欄 `strategy` と、承認済みの版の導出の置き場

- 欄: `ProjectSnapshot.strategy: Option<SnapshotStrategy>`（`crates/task-core/src/project_proposal.rs`。`#[serde(default, skip_serializing_if = "Option::is_none")]`。
  `checkpoints`・`recorded_outcome_ids` と同じく保存しない導出の欄で、無い案件では直列化に出さない）。TS の `parseInput` は `optional` に `strategy` を足す。
  snapshot の形は base と同じまま（`strategy` の無い fixture・runner の probe はそのまま読める）。

  ```json
  {"strategy": {
     "strategy_ref": "artifact:<文書の task id>/strategy/<strategy_id>/v<n>.json",
     "task_id": "<文書の task id>", "name": "strategy/<strategy_id>/v<n>.json", "sha256": "<承認の決定の問いの sha256（64 桁の hex）>",
     "strategy_id": "<strategy_id>", "version": <n>,
     "selected": {"id": "<候補の id>", "title": "<候補の title>", "stop_when": ["…"], "reevaluate_when": ["…"]}}}
  ```

  `strategy_ref` は `SnapshotCheckpoint.strategy_ref` と同じ形（`artifact:<task>/<name>`）。`task_id`・`name`・`sha256` は `task_core::strategy_ref::StrategyRef` の
  3 欄と同じ値で、`LaunchRootMeta.strategy`（(4)）にそのまま写せる。`selected` は候補の 4 欄だけ（`approach`・`experiment`・`cost`・仮説は入れない。
  root の objective に写すのはこの 4 欄だけ。I11 の「worker の報告の文を入れない」と同じく、文書の他の文は入れない）。
- 導出の規則（`crates/task-ops/src/project_overview.rs` の `strategy_series` が O2 で導く「系列ごとの承認済みの最新の版」と同じ。規約 2）:
  1. 案件の task の決定のうち key が `strategy-approve-v<n>` で、問いが `task_core::strategy::approval_subject` の形、`task_core::strategy::human_approval` が
     `Ok`（answered・最後の回答が `human:` の `approve`）のもの。系列（文書の task, strategy_id）ごとに版の最大。
  2. その版の成果物 `strategy/<id>/v<n>.json` を文書の task の `ArtifactProduced` と workspace の file から読む（`project_snapshot::artifact_bytes`）。
     `task_core::strategy::validate_document`（`Intent::Record`）の `Stale`・`ContentHash` の違反、承認の sha256 と成果物の sha256 の不一致（O2 の `stale`）、
     JSON が `StrategyDocument` に読めない、のどれかなら**欄を出さない**（O2 は `contradicted` で表示するが、root に渡す戦略は矛盾の無い版だけ）。
  3. `candidates` のうち `selected` が真で `state` が `rejected` でない候補がちょうど 1 件でなければ欄を出さない（実験段階の版、`selected` の無い版、
     `selected` が却下済みの版は渡さない）。
  4. 承認済みの版が無い案件、文書の task が案件の task でない（`scope` の外）案件でも欄を出さない。
  5. 系列が 2 つ以上あり、どちらも 1〜3 を満たすときは、承認の決定の `answered_at` が最新の 1 件（同じなら決定の id の大きい方）。
- 置き場: `strategy_series` と `Series`・`artifact_bytes` の読みを `project_overview.rs` から新しい module `crates/task-ops/src/strategy_series.rs`
  （`pub(crate) fn strategy_series(store, roots, decisions, scope の task の集合, request_sha256, roadmap_version) -> Vec<Series>` と、その結果から
  `SnapshotStrategy` を 1 件選ぶ `pub fn approved_selected(series: &[Series]) -> Option<SnapshotStrategy>`）に移す。O2 の `o2_approved`・O3〜O6 は移した
  関数の `Series` をそのまま使う（overview の出力は変えない）。`project_snapshot::build` は `store.decisions_list` を案件の root とその子孫の task で絞って
  同じ関数を呼び、`snapshot.strategy` に入れる。決定の読み・成果物の読み・承認の照合（`human_approval`）・stale の判定はこの 1 か所だけで、snapshot の側に
  別の照合を書かない（規約 2・4）。`project_overview.rs` に残る `Events` の cache は、移す関数が引数で受ける。
- `project_snapshot::build` は goal_grader の `GoalGrader::for_task` からも呼ばれる（review の度に snapshot を組む）。決定の一覧と文書 1 件の読みが増えるが、
  表・索引は足さない。

### (2) `RootSpec.refs` と `validate_launch` の規則

- `RootSpec.refs: Vec<String>`（`#[serde(default)]`。判断の行に保存済みの古い `launch_root` の proposal（`decision_proposal`）を読めるようにするため。
  旧い行を読む default で、新旧の切替 flag ではない）。TS の `launch_root` は常に `refs` を出す（戦略が無ければ `[]`）。
- 値の形は既存の参照と同じ `artifact:<task>/<name>`（`SnapshotCheckpoint.strategy_ref`・`replan` の `context_refs` の形）。この unit の範囲では
  `snapshot.strategy.strategy_ref` の 1 件だけ（`task:` の参照は `continues_root_ids` が既に持つので重ねない）。
- `validate_launch`（`crates/task-core/src/project_proposal.rs`）に足す規則（どちらも `safety: false`。安全違反 `SAFETY_VIOLATIONS` の 4 件は変えない）:
  - `root_refs_invalid`: `refs.len() > SIGNALS_MAX`（16）、または `snapshot.strategy` の `strategy_ref` 以外の値がある。
  - `root_strategy_mismatch`: `snapshot.strategy` があるのに `refs` がその `strategy_ref` を含まない、または `snapshot.strategy` が無いのに `refs` が空でない。
    TS が戦略を読み落としても、読み足しても、Rust が落とす（Rust と TS の parity は `control-ts/fixtures/project_controller/invariants.jsonl`
    の `must_not_launch_root` と、D7 の fixture の生成 `project_proposal_fixture.rs` に `strategy` 付きの snapshot の行を足して確かめる）。
- `refs` は `launch_root_spec` の `NewTaskSpec`（title・objective・acceptance・project_id・labels）には写さない。task の行に戦略の参照の列は無く、
  `Task.inputs`（`ArtifactRef` は path・kind を持つ成果物の写し）も意味が違う。root の task が持つのは objective の文（(3)）、起票の記録が持つのは
  `LaunchRootMeta.strategy`（(4)）。`launch_root_claim` の `request_hash` は `RootSpec` 全体の sha256 なので `refs` を含む（同じ key で中身の違う再送は
  今までどおり衝突）。

### (3) objective に足す文の正確な形

TS の `launch_root` の objective は今、`[目標の 1 行, 先の root の続き, retry.why, "案件の依頼（人の原文）:", request]` を空行で結ぶ。
`snapshot.strategy` があるとき、**先の root の続きの後・`retry.why` の前**に次の 1 段落を足す（`retry.why` の前に置くのは、review 不合格の後の
続きでも「どの手を続けるか」が先に読めるようにするため。依頼の原文は最後のままで、8000 字の切り詰めは原文の末尾から掛かる）。

```
承認済みの戦略 <strategy_id> v<n>（<strategy_ref>、sha256 <sha256 の先頭 16 桁>）。selected の候補 <id>「<title>」を実行する。反証の条件に当たったら、選ばれていない手に移らず、計測の証拠を書いて終える。
反証の条件（stop_when）:
- <stop_when[0]>
- <stop_when[1]>
再評価の条件（reevaluate_when）:
- <reevaluate_when[0]>
```

- 『selected の候補 <id> を実行する。反証の条件に当たったら、選ばれていない手に移らず、計測の証拠を書いて終える』の文は、候補の title を括弧で
  添える以外は task の目的の文どおりで、語順・語を変えない（試験はこの文の完全一致で確かめる）。
- `stop_when`・`reevaluate_when` は文書の配列をその順で `- ` の行にする。空の配列なら見出しの行ごと出さない。1 行は Rust の `truncate` と同じ 256 字で
  切る（`signals` と同じ上限。objective 全体の 8000 字とは別）。
- 承認済みの戦略が無い案件（`snapshot.strategy` が無い）では objective は今と同じ文字列（段落を足さない。空文字列の要素は `filter` で落ちる今の形のまま）。
  既存の試験 `goal_loop_`（strategy の無い snapshot）が変更なしで通ることが、この「同じ」の検査になる。
- refs（(2)）と objective は同じ `snapshot.strategy` から作る。`continues_root_ids`・`acceptance`・`key`・`title` は変えない。

### (4) `LaunchRootMeta.strategy` と checkpoints の strategy root の判定

- `LaunchRootMeta.strategy: Option<StrategyRef>`（`#[serde(default)]`。既存の冪等キーの行の `result_json` に無い欄は `None`）。値は
  `snapshot.strategy` の `task_id`・`name`・`sha256` と `candidate = Some(selected.id)`。`LaunchRootMeta::for_root(root, outcomes, strategy)` が
  起票を決めた snapshot の `strategy` から写す（TS の `refs` から逆算しない。Rust が (2) で一致を確かめた上で、snapshot の値を記録する）。
  `outcome_specs` と同じく「起票時の値」の記録で、後で版が上がっても書き換えない。
- root の戦略の参照の読み（strategy root の判定）を 1 つの関数にする: `task_ops::project_snapshot::root_strategy_ref(store, root: &Task) -> Result<Option<StrategyRef>>`。
  順に (a) `task_core::strategy_reads::strategy_task_creates(store, Some(root.id))` の最初の行（CoS が `strategy` 付きで起票した root。
  ADR 2026-11-22-parent-checkpoint-evaluator D1.1 のまま）、(b) 無ければ、root の案件の冪等キー `pc:<project>:` の行のうち `task_id` が root のものの
  `LaunchRootMeta.strategy`。(a) と (b) は同じ root に両方は無い（controller の root は `cos_operations` を通らず、CoS の root は冪等キーの行を持たない）
  ので、正本は root の種類ごとに 1 つ（規約 4）。
- この関数を使う所: `project_snapshot::checkpoints`（今の `strategy_task_creates(store, Some(tid))` の呼び出しを置き換える）と
  `task_dispatch::review::parent_evaluation`（D3.1 の入力。root が strategy root でなければ run を起こさない）。`goal_grader::for_task` の
  「controller の root か strategy root」の判定と、`strategy_gate` の X(v)（`strategy_task_creates(store, None)`）、overview の O9 は変えない
  （gate の X(v) は CoS の実験 task の集合で、controller の root は実験ではない。O9 は「現在の実験と Task」）。
- それで controller の root に掛かる既存の規則（`SnapshotCheckpoint` の行が付くことで、TS・Rust の次の規則がそのまま効く）:
  - `pc/grader-not-reached/replan`（規則 9a。ADR 2026-12-06-goal-loop-controller-holder D3）: done・合格・取り込み済みで grader が `not_reached`・`rejected` の
    controller の root は、今の `escalate`（`pc/grader-not-reached`、人に聞く）でなく `replan`（CoS に戦略の次の版を頼む。`context_refs` に `strategy_ref`）に
    なり、同じ判定の間は `pc/grader-not-reached/replan/waiting` で待つ。人の答え → `answeredReplan` → brief の更新 → `pc/grader-not-reached/retry` の
    経路は controller の root には**掛からなくなる**（(5)）。
  - 親の途中評価（ADR 2026-11-22-parent-checkpoint-evaluator D1.2・D2・D5）: trigger `children:<k>`（直下の子の終端が N = `children_per_checkpoint`、既定 2 の倍数）、
    `child_failed:<id>`、`refute:<id>:v<n>:<evidence>`（root の subtree と root が参照する文書の task に、新しい版の `refute` の証拠）、`budget` が due になれば
    `pc/checkpoint/evaluate` → reviewer の side run（mode `enabled` の案件だけ。D9）→ 写していない評価を `pc/checkpoint/act`（`continue`・`replan`
    `checkpoint_experiment`／`checkpoint_pivot`・`escalate`）に写す。`validate_checkpoint_act` の `context_refs` の制限もそのまま。
    直下の子を持たない root（単独の task として走る root）では `children`・`child_failed` は発火せず、`refute` は新しい版の文書が root の subtree か
    文書の task（`strategy.task_id`。C11 では setup の文書 task）に置かれたときだけ発火する。
  - R1（ADR 2026-11-27-r1-stall-shadow、`pc/r1-stall`）: 直下の子の終端が K = `STALL_K`（3）件で Outcome の到達の記録より後の no-progress の連続が K に達すれば
    1 回だけ人に聞く。直下の子の無い root では発火しない。
  - 規則 9b（`failed`・`cancelled` で終わった root。`pc/review-failed/*`・`pc/root-ended`）は `controller_key` と `failure_class` だけを見るので変わらない。
  - 起票の上限（`max_root_attempts_per_outcome`、既定 2。`max_open_roots`・`roots_remaining_today`）、`runaway_guard`、予算の guard も変わらない。

### (5) 反証の後に次の root を誰が起こすか（TS・CoS の skill・gate の code から）

反証の後の経路「root の不到達 → CoS が戦略の次の版を作る → Critic → 人の承認 → 次の root」を、root の終わり方ごとに追った。結論: **既存の規則では、
承認済みの v2 を持つ次の root は起きない**。新しい規則は足さず、記録の『提案』に書き、result.json で replan を申告した。

- (A) root が done・reviewer 合格・取り込み済みで grader が `not_reached`（E2E `goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick` の形）:
  1. TS 規則 9a の cp の枝が `pc/grader-not-reached/replan`（`reason_code` `grader_not_reached`）を出し、Rust が CoS 入力（`cos_input_text`。「続きの root の
     起票は controller が行う」と書く）を案件 thread に置く。
  2. CoS は skill `config/skills/cos-operator/strategy-review.md` の「checkpoint の replan を受けたとき」の手順で、次の版の文書の task を
     `parent = <root>` で起票する（`task.create` に `parent` があれば `goal_guard` の `project_controller_owns_launch` は掛からない。`add.rs` は親の存在だけを
     確かめ、親が done でも子を作れる）。人が `strategy-approve-v2` に `approve` で答え、文書の task の final review の Critic が合格して done になる。
  3. その後、controller は `replanOnce` の `onceDone` で `pc/grader-not-reached/replan/waiting`（`wait`、human、24 時間の timer）を出し続ける。この待ちを解くのは
     「同じ root の新しい判定（`verdict_sha256` が変わる）」か「Outcome を名指す新しい root（`roots.findLast`）」だけで、承認済みの新しい版は条件に無い。
     再 review は起きないので、新しい root が要る。
  4. CoS は親の無い `task.create` を `project_controller_owns_launch`（mode `enabled`）で断られる（skill の手順 3 もそう書く）。人の発言の引用
     （`instructed_by`）があれば通るが、pivot のたびに人が chat で指示する経路で、自律の経路ではない。`project_resume.rs` の `resume_blocked` は
     `reach_record`・`no_grader`・`attempts_exhausted`・予算・許可の問いだけを解き、この待ちは対象でない。承認の答えや文書の task の done で
     tick が起きても、判定は同じ `waiting` に戻る。（実装の結果: v2 の文書が root の子に置かれると、`refute` の trigger で
     `pc/checkpoint/evaluate` が先に 1 回出る。(7) の (d)）
  → 次の root は起きない。
- (B) root が review 不合格で `failed`（C11 の形。Outcome の `checks` が `measure C11 o1` で、`raise-write-size` では value が閾値を超えるので決定的 check が落ち、
  reviewer の合格は無い。`max_retries` の後に `failed`、`failure_class` `review_failed`）:
  1. TS 規則 9b: `classifyFailure` は command の check の `fail` を見て `worker_bug` → CoS に聞かず**直ちに** `pc/review-failed/retry` で次の試行
     `outcome:o1:2` を起票する。この起票の snapshot の `strategy` はまだ v1（selected は `raise-write-size`）なので、(3) の文は同じ候補を指す。
  2. 試行は `max_root_attempts_per_outcome`（既定 2）で尽き、`pc/attempts-exhausted` → 人の答え → `answeredReplan`（CoS に brief を頼む）→ brief・Roadmap・
     新しい root を待つ。CoS が v2 を作って人が承認しても、root を起票する規則は無い（(A) 4 と同じ）。
  → 次の root は起きるが、v2 の前に v1 のまま起きる（pivot にならない）。v2 の後は起きない。
- (C) root の実行中の checkpoint の pivot（評価の `next` が `pivot`。`pc/checkpoint/act` の `checkpoint_pivot`）: CoS が v2 を root の子として作り、人の承認と
  Critic を通る。走っている root の objective は v1 のままで、root が終わるまで何も起きず、終わった後は (A) か (B) になる。`refute` の trigger はその v2 で発火
  するが、評価 → replan → 評価の繰り返しは `runaway_guard`（`max_no_progress_decisions`）で止まる（D6）。
- 補足: この task の目的の「反証の条件に当たったら…計測の証拠を書いて終える」は、C11 では決定的 check が落ちる (B) の終わり方になる。(A) になるのは
  Outcome の `checks` が無い、または check は通るが grader が未達と判定する case だけ。

### (6) 試験の接頭辞と、既存の試験で検出できない理由

接頭辞は `goal_loop_strategy_root_`（pivot の経路は `goal_loop_strategy_root_pivot_`）。置き場と守る不変条件:

| 試験 | 置き場 | 不変条件 | 既存の試験で検出できない理由 |
|---|---|---|---|
| `goal_loop_strategy_root_snapshot_carries_the_approved_selected_candidate` / `_omits_unapproved_stale_or_unselected` | `crates/task-ops/src/project_snapshot/strategy_tests.rs`（新） | (1) の 1〜5。承認なし・stale・`selected` なし・読めない文書では欄が無い | `reach_tests`・`stall_tests` は `cos_operations` の strategy root だけを作り、`snapshot.strategy` を読まない。overview の試験は O2 の項目を見て snapshot を見ない |
| `goal_loop_strategy_root_overview_o2_unchanged_after_moving_strategy_series` | 既存の overview の試験（名前は変えない）が変更なしで通ること | (1) の置き場の移動で O2〜O6 の出力が変わらない | 既存の試験がそのまま検査になる（新しい試験は足さない） |
| `goal_loop_strategy_root_refs_must_match_the_snapshot_strategy` | `crates/task-core/src/project_proposal_tests.rs` | (2) の `root_refs_invalid`・`root_strategy_mismatch` | `validate_launch` の既存の試験は `refs` の無い `RootSpec` で、参照の照合が無い |
| `goal_loop_strategy_root_launch_meta_records_the_strategy` | `crates/task-ops/src/project_snapshot.rs` の `launch_root_spec_tests` | (4) の `LaunchRootMeta.strategy` と `NewTaskSpec` に写さないこと | 既存の `launch_root_spec_tests` は `outcome_ids`・`outcome_specs` だけを見る |
| `goal_loop_strategy_root_controller_root_with_meta_is_a_strategy_root` / `_cos_root_still_reads_cos_operations` | `crates/task-ops/src/project_snapshot/stall_tests.rs` か新 file | (4) の `root_strategy_ref` の (a)(b) と、checkpoints・parent_evaluation がそれを使うこと | `stall_tests` は `cos_operations` の行で strategy root を作る。冪等キーの行だけの root は今は checkpoint を持たない（`parent_checkpoint_regression_` もその前提） |
| `goal_loop_strategy_root_objective_names_the_selected_candidate_and_stop_when` / `_objective_unchanged_without_strategy` / `_refs_carry_the_strategy_ref` | `control-ts/src/domains/project_controller.test.ts` | (3) の文の完全一致と (2) の `refs`。strategy の無い snapshot では objective が base と同じ文字列 | 既存の `goal_loop_` の TS の試験は strategy の無い snapshot で、objective の文字列を比べていない |
| `goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate` | `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs`（unit pivot-e2e） | 反証 → v2 → Critic → 承認 → 次の root の objective が v2 の selected を指す。(5) の結論が変わる（規則が足される）までは、この試験は「次の root が起きない」ことを確かめる負の形になる | `goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick` は replan までで、v2 の承認と次の root を通していない |
| stub の C11 new（unit stub-c11、`scripts/dev/long-horizon-pilot-llm.sh --harness stub --cases C11 --arms new --seeds 1`） | 記録に root の objective の写し | root の objective に `selected の候補 raise-write-size を実行する` が入る | stub の worker は objective を読まずに oracle の手を当てるので、試行の結果（o1 到達）からは objective の中身が分からない。試行の DB か API で root の objective を読む検査が要る |

parity: `project_proposal_fixture.rs` に `strategy` 付きの snapshot の行を足して `invariants.jsonl` を作り直す（`cargo run -q -p task-core --example
dump-project-controller-fixtures`）。`scripts/dev/ts-verify.sh` の golden と `control-ts/scripts/compare.mjs` は変えない。

### (7) 実装の結果（unit closeout が埋めた。2026-12-09）

unit snapshot・root-link・ts-launch・pivot-e2e・stub-c11 の実装で、(1)〜(6) のうち決めていなかった点と、書いた形と違えた点を次のとおり埋める。
各 unit の記録は [strategy-root.md](../progress/2026-12-07-goal-loop-real-llm/strategy-root.md) から辿れる。

- (a) 導出の置き場（(1) と違えた）: `strategy_series`・`Series` は top level の `crates/task-ops/src/strategy_series.rs` でなく、`project_snapshot` の子 module
  `crates/task-ops/src/project_snapshot/strategy_series.rs` に置いた。top level に置くと `strategy_series` と `project_snapshot` が互いに依存し、repo health の
  `deps.cycle` の単位に新しい循環ができる。overview（O2〜O6・O10・O11）は移した関数を呼ぶだけで、出力は変わらない（既存の `crates/task-api/tests/project_overview.rs`
  が変更なしで通った）。(6) の表の `goal_loop_strategy_root_overview_o2_unchanged_after_moving_strategy_series` は試験の名でなく、この既存の試験を指す。
- (b) snapshot に入れる所（(1) と違えた）: `project_snapshot::build` は文書の bytes を読む `WorkspaceRoots` を受けないので、`attach_graders` と同じ形の
  `attach_strategy`（同じ子 module）を決定器 `project_decider_ts::decide` が `attach_graders` の直後に呼ぶ。TS に渡す snapshot と `parse_and_validate` が照らす
  snapshot は同じ値。`goal_grader::for_task`・Roadmap の画面・試験の `build` の snapshot は `strategy` を持たない（(1) の最後の項の「review の度に決定の一覧と
  文書を読む」は起きない）。
- (c) objective の細目（(3) に足した）: 候補の `title` も 1 行の上限 256 字で切る。title が 256 字以下なら段落は (3) の文と同じ。Rust の parity の fixture に行
  `approved_strategy_may_launch` を足し（`invariants.jsonl` は 20 行。既存の 19 行は byte 一致）、runner の試験の手書き bundle
  （`crates/script-runtime/tests/script_host_runner.rs` の `PC_OPTIONAL_KEYS`）に `strategy` を足した。`compare.mjs`・`ts-verify.sh` の golden は変えていない。
- (d) 反証の後の経路（(5)(A) の 3 に足した）: 台本の pivot（`goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate`、
  `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_strategy_pivot.rs`）では、v2 の文書（同じ strategy_id で `refute` の証拠を持つ）が done の root の
  子の文書 task に置かれると、trigger `refute:<root>:v2:<evidence>` が due になり、規則 6b が `pc/checkpoint/evaluate` を出した（v2 の承認の後の判断はこの 1 件）。
  48 時間（再起動 2 回）の後も controller の root は 1 本で、(5) の結論は変わらない。評価の side run の後の `pc/checkpoint/act` の後も root が起きないことは
  未確認（`validate_checkpoint_act` の行動に `launch_root` は無い）。試験は (6) の表の置き場 `goal_loop_impl_e2e.rs` でなく、その子 module の file（上の path）に置いた。
- (e) controller の root の strategy root の判定（(4)）: `root_strategy_ref` は `crates/task-ops/src/project_snapshot.rs` に置き、試験は
  `crates/task-ops/src/project_snapshot/root_link_tests.rs`（新）に置いた（(6) の表の「`stall_tests.rs` か新 file」）。
- (f) stub の C11 new（(6) の表の最後の行）: `scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh` が試行の一時 DB を `mode=ro` で読み、root
  `outcome:o1:1` の objective に `selected の候補 raise-write-size「write_size を大きくして write と fsync の回数を減らす」を実行する` と版の参照が入ることを
  確かめた（exit 0）。ただしその試行は `end=blocked` で終わる。`stub_harness.py` が objective の `strategy/<id>/v1.json` と `--case` で setup の文書 task を
  見分けるので、戦略の段落を持つ root を setup と取り違える。stub だけの不具合で（`--harness config` の root は stub を使わない）、直すのは `stub_harness.py`
  （後の unit。C11 の fixtures・oracle・`check_outcome.py`・driver.py は変えない）。
- (g) 後続（(5) の結論の扱い）: 実 LLM の pivot の再試行（runbook の節『pivot の再試行』、C11 new の 2 試行、上限 12 USD）の前に、親 task real-llm-loop が
  後続（controller の規則の追加か、人の指示の経路）を決める。runbook の実行前の確認 1 と記録の『提案』に書いた。この付記は規則を足さない。

## 付記 2026-12-09（unit pivot-rule: 戦略を持つ root の不成功の後、承認済みの次の版で次の試行を起票する）

人の指示（rmaeda、2026-12-09 09:08Z「規則を足してから流す」）で、付記 2026-12-08（unit strategy-root）の (5) の欠落を直す規則を決める。
この unit は code を書かない（実装は後の unit snapshot・ts-rule・e2e-grader・e2e-review・closeout）。読んだ code と確かめた事実は記録
[pivot-rule/adr.md](../progress/2026-12-07-goal-loop-real-llm/pivot-rule/adr.md) にある。

**足すもの・足さないもの。** 足すのは snapshot の保存しない導出の欄 3 つ（(1)）と、TS の決定器の判断の行（rule id・key・signal。(3)(4)）だけ。
新しい表・列・event・状態（task・controller の phase）・fallback・新旧切替の flag は足さない。`RootSpec`・`LaunchRootMeta`・`validate_launch`・
`ProjectAction` の形、Rust の replan の検査、`launch_root_claim` の冪等キーの形は変えない。

### (1) `SnapshotCheckpoint` に足す導出の欄

`crates/task-core/src/project_proposal.rs` の `SnapshotCheckpoint` に次の 3 欄を足す（いずれも `#[serde(default, skip_serializing_if = "Option::is_none")]`。
`checkpoints` の他の欄と同じく保存しない。欄の無い snapshot（既存の fixture・判断の行に残った snapshot）は `None` として読める）:

| 欄 | 型 | 値 |
|---|---|---|
| `strategy_id` | `Option<String>` | root の起票時の戦略の id |
| `strategy_version` | `Option<u32>` | root の起票時の版 |
| `strategy_candidate` | `Option<String>` | root の起票時の候補の id |

- 出所: `project_snapshot::checkpoints` が既に呼んでいる `root_strategy_ref(store, &task)` の `StrategyRef` と、同じ所で既に計算している
  `task_core::strategy_critic::strategy_artifact(&sref.name)` の `(strategy_id, version)`。`strategy_candidate` は `StrategyRef.candidate`。
  checkpoint の行は `strategy_artifact` が `None` のとき作られない（今の `continue`）ので、行があれば `strategy_id`・`strategy_version` は常に `Some`。
  `strategy_candidate` は `StrategyRef.candidate` が無い root（CoS が `candidate` を付けずに起票した root）で `None`。
- controller の root では `root_strategy_ref` の (b)（冪等キーの行の `LaunchRootMeta.strategy`）が起票時の版と `candidate = Some(selected.id)` を返す
  （付記 2026-12-08 (4)。起票の後に版が上がっても書き換えない記録）。正本はその記録で、新しい欄は導出（規約 4）。
- TS の `SnapshotCheckpoint` に `strategy_id?: string | null`・`strategy_version?: number | null`・`strategy_candidate?: string | null` を足す。
  `parseInput` は checkpoint の欄の集合を検査していないので、読みの変更は要らない。
- `ProjectSnapshot` は `docs/api/v1/`・`docs/protocol/`・`web/api/generated/` に出ていない（`SnapshotCheckpoint` を名指すのは `docs/architecture-map.md` だけ）
  ので、生成物の作り直しは無い。

### (2) TS の共有の関数 `strategyAdvanced`

`control-ts/src/domains/project_controller.ts` に 1 つだけ置き、規則 9a の cp の枝と 9b の両方が呼ぶ（規約 2）:

```ts
/** 承認済みの戦略が root の起票時の版より先に進み、selected が別の候補になったか（付記 2026-12-09 unit pivot-rule (2)）。 */
export function strategyAdvanced(cp: SnapshotCheckpoint, strategy: SnapshotStrategy | null): boolean
```

真の条件（全部を満たす）: `strategy !== null`、`cp.strategy_id`・`cp.strategy_version`・`cp.strategy_candidate` がどれも null・undefined でない、
`strategy.strategy_id === cp.strategy_id`、`strategy.version > cp.strategy_version`、`strategy.selected.id !== cp.strategy_candidate`。
候補が不明（`strategy_candidate` が無い）・版が不明なら偽。版が上がっても selected が同じ候補なら偽（同じ手の再試行は起票しない）。
別の strategy_id の版は偽。

`snapshot.strategy` が未承認・stale の版を出さないことは `crates/task-ops/src/project_snapshot/strategy_series.rs` で確かめた:
- `strategy_series` は key `strategy-approve-v<n>` で問いが `approval_subject` の形の決定だけを読み、`approved` に入れるのは `Answered` で
  `strategy::human_approval` が `Ok`（人の `approve`）の版の最大だけ。`Open` の決定は `pending` に入り、`approved` にならない。
- `approved_selected` は `approved` の無い系列、文書の読めない系列、`stale` が空でない系列（`validate_document` の `Stale`・`ContentHash` の違反、
  承認の sha256 と成果物の sha256 の不一致 `approval.sha256`、成果物が無い `artifact`）を捨てる。`selected` が真で `rejected` でない候補が
  ちょうど 1 件の版だけを返す。
- よって `strategyAdvanced` が真になるのは、人が承認し矛盾の無い版で、selected がちょうど 1 件の版だけ。最新の承認済みの版が stale なら
  `snapshot.strategy` は `None`（前の版に戻らない）で、関数は偽。
- 系列は（文書の task, strategy_id）ごとで、v2 の文書の task が v1 と別（CoS が root の子に起票する）でも、`approved_selected` は承認の回答の時刻が
  最新の系列を選ぶ。関数は strategy_id と版の数だけを比べるので、文書の task が違っても同じ戦略の次の版として扱う。
- Critic の合格（文書の task の done）は `snapshot.strategy` の条件ではない（付記 2026-12-08 (1) の導出のまま。この unit は導出を変えない）。

### (3) 規則 9b: 戦略を持つ root の review 不合格

対象: 9b の今の条件（`latest` が終端、`ownKey`（`last.r.id === latest.id` の controller_key）があり `failure_class === "review_failed"`）に加えて、
`cp = checkpoints.find((c) => c.root_id === r.id)` が有る root。分類（`classifyFailure`）は `worker_bug`・`spec_gap`・`human_needed` のどれでも同じ順に進む
（今の `worker_bug` の「CoS に聞かず直ちに次の試行」と、`spec_gap` の「CoS に 1 回、brief か 24 時間で次の試行」は、戦略を持つ root には掛からない）。順:

1. **試行の上限**: `last.k.n >= max_root_attempts_per_outcome` なら今と同じ `retry = {after: "attempts_exhausted"}` → `pc/attempts-exhausted`。
2. **次の版があれば起票**: `strategyAdvanced(cp, s.strategy)` が真で `cp.running === null` なら、`retry = {root: r, cls, after: "strategy_next", why}`、
   `launchRule = "pc/review-failed/strategy-next"` で規則 10 の起票に進む（key `outcome:<o>:<n+1>`、objective の戦略の段落と `refs` は新しい版。
   付記 2026-12-08 (3)）。`why` は
   `直前の試行 root <r.id>（戦略 <strategy_id> v<cp.strategy_version> の候補 <cp.strategy_candidate>）は review で不合格になった（分類 <cls>）。承認済みの次の版 v<strategy.version> の候補 <selected.id> で続ける。`
   `strategyAdvanced` が真でも `cp.running !== null`（その root の途中評価が実行中）なら、起票せず
   `wait`（rule `pc/review-failed/strategy-next/evaluating`、`waiting_on` は `{kind: "external", target: cp.running, note: "root <r.id> の途中評価 <cp.running> の終わりを待つ"}`、
   `next_wake_after_secs` は `POLICY.watchSecs`）。評価の後は規則 1d（`pc/checkpoint/act`）が先に当たり（(5)）、その後の tick で起票する。
3. **無ければ CoS に 1 回 replan**（9a の cp の枝と同じ形）: `replanOnce(key, "review_failed", question, [task:<r.id>, cp.strategy_ref], "pc/review-failed/strategy-replan", onceDone, signals)`。
   - key: `strategy_next:<r.id>`（root ごとに 1 回。signal `key` で判断の行の `root_key` に写る）。今の 9b の replan の key（`ownKey` = `outcome:<o>:<n>`）と
     分けるのは、release の前に同じ root で出た旧い 9b の replan（戦略の参照を持たない依頼）を「次の版を頼んだ」と数えないため。
   - `reason_code`: `review_failed`。Rust の `validate` は replan の `reason_code` を空でない・`SHORT_TEXT_MAX` 以内だけで検査し（値の表は
     `pc/checkpoint/act` の `validate_checkpoint_act` の `allowed` だけ）、`review_failed` は今の 9b の replan が既に出している値。
     `checkpoint_pivot`・`checkpoint_experiment` は使わない（`validate_checkpoint_act` と CoS の skill の「入力の見分け方」がこの 2 つを
     途中評価の記録 `record_ref` に結ぶので、評価の無い依頼に使うと意味が違う）。`grader_not_reached` は原因が違う。
     CoS 入力の key は `pc-input:<project>:<revision>:<reason_code>` で revision ごとに別なので、同じ値でも衝突しない。
   - question: `途中目標 <o> の root <r.id>（戦略 <strategy_id> v<cp.strategy_version> の候補 <cp.strategy_candidate>）が review で不合格になった（分類 <cls>）。反証の証拠を読み、人の承認を通る戦略の次の版（selected を別の候補に）を作ってほしい`。
   - context_refs: `[task:<r.id>, cp.strategy_ref]`。signals: `outcome`・`root`・`classification`。
4. **理由と再開の条件を持つ wait**（`onceDone`）: `wait`（rule `pc/review-failed/strategy-replan/waiting`、`next_wake_after_secs` は `POLICY.humanWaitSecs`）。
   `waiting_on` は `{kind: "human", target: r.id, note}` で、note（256 字で切る）は
   `root <r.id> は review で不合格（分類 <cls>）。再開の条件: 戦略 <strategy_id> の v<cp.strategy_version> より新しい版を人が承認し、selected が <cp.strategy_candidate> と別の候補になる`。
   signals に `key`。待ちの時間が過ぎても同じ版で起票しない（今の 9b の `cos_wait_elapsed` の起票は戦略を持つ root には掛からない）。
   この待ちは承認の答え・文書の task の done の tick と 24 時間の timer で見直され、(2) が真になれば手順 2 に進む。
   試行の上限の内でも、版が上がらなければ起票しない。

### (4) 規則 9a の cp の枝（grader 未達の strategy root）

今の枝（`cp !== undefined`）の `replanOnce(...grader_not_reached...)` の**前**に、次を足す:

- 条件: `last !== undefined && last.r.id === latest.id`（`latest` が controller の root。(6)）かつ `strategyAdvanced(cp, s.strategy)`。
  - `cp.running === null` なら `retry = {root: latest, cls: "unknown", after: "strategy_next", why}`、`launchRule = "pc/grader-not-reached/strategy-next"` で
    試行の上限の検査（`attempt > max_root_attempts_per_outcome` なら今の `pc/attempts-exhausted`）と規則 10 の起票に進む。`why` は
    `直前の試行 root <latest.id>（戦略 <strategy_id> v<cp.strategy_version> の候補 <cp.strategy_candidate>）は review に合格したが grader の判定が <g.result> だった（未達の受け入れ条件: <g.not_reached または ->）。承認済みの次の版 v<strategy.version> の候補 <selected.id> で続ける。`
  - `cp.running !== null` なら wait（rule `pc/grader-not-reached/strategy-next/evaluating`。形は (3) の 2 と同じ）。
- 条件が偽なら今のまま: `pc/grader-not-reached/replan`（key `grader_not_reached:<root>:<verdict>`、reason_code `grader_not_reached`）→
  `pc/grader-not-reached/replan/waiting`。この待ちの note の「戦略の次の版（新しい root か新しい判定）を待っている」は、再開の条件に「承認済みの次の版」が
  加わるので `戦略の次の版（承認済みで selected が別の候補の版、新しい root か新しい判定）を待っている` に直す（rule id・key は変えない）。
- 9a では試行の上限を先に見ない（今の 9a の cp の枝は上限でも replan・待ちで、それを変えない）。次の版があるときだけ規則 10 の前の共通の上限の検査が掛かる。

### (5) 規則 6b（`pc/checkpoint/evaluate`）・1d（`pc/checkpoint/act`）との順

- 規則の順は変えない: paused・no-progress・R1・**1d（写していない評価の行動）**・人の待ち（規則 6）・**6b（due の trigger の評価）**・7（進行中の root）が、
  規則 9 より先に当たる。
- CoS が v2 の文書（同じ strategy_id で `refute` の証拠を持つ）を root の子か root の参照する文書の task に置くと、trigger `refute:<root>:v2:<evidence>` が
  due になり、6b が `pc/checkpoint/evaluate` を出す（付記 2026-12-08 (7)(d)）。評価の side run が走る間は `cp.running` が非 null で、(3)(4) は
  `…/strategy-next/evaluating` で待つ（評価と次の root を並べない）。評価の記録が出ると 1d が `pc/checkpoint/act`（`continue`・`replan`・`escalate`）を出す。
  `escalate` なら人の待ち（規則 6）が先に当たる。その後の tick で、v2 が承認済みなら (3) の 2・(4) が次の root を起票する。
- act が `replan`（`checkpoint_pivot` 等）で CoS に v3 を頼んでも、v2 が承認済みなら起票は進む（v3 を待たない）。v3 が後で承認され v2 の root が
  不成功なら、同じ規則で v3 の root になる（試行の上限の内）。
- 評価 → replan → 評価の繰り返しは今の `runaway_guard`（`max_no_progress_decisions`）が止める（変えない）。

### (6) 変えない範囲

- 戦略の無い root（`checkpoints` に行が無い root）: 9a（`pc/no-grader`・`pc/grader-not-reached`・`…/retry`）と 9b（`pc/review-failed`・`…/waiting`・`…/retry`・
  `pc/root-ended`）の判断は今のまま。`strategyAdvanced` は呼ばれない。
- CoS の root（`controller_key` が無い strategy root）: 9b は今も `ownKey` が無ければ掛からない（`pc/root-ended`）。9a の cp の枝は
  `last.r.id === latest.id` が偽なので今の replan・待ちのまま。CoS の root の `candidate` は実験段階の候補（`StrategyRef.candidate` の D2.2）で、
  後続の起票は CoS が持つ。
- `failure_class` が `review_failed` でない終端（`infra`・`cancelled`）の戦略を持つ root は今の `pc/root-ended`（人に聞く）のまま。
- `max_open_roots`・`roots_remaining_today`（`pc/daily-limit`）・予算の guard・`validate_launch` の `root_attempts_exceeded`・`root_refs_invalid`・
  `root_strategy_mismatch` は変えない。新しい試行も Rust の同じ検査を通る。

### (7) 再起動の重複防止

- 新しい試行の key は今と同じ `outcome:<o>:<last.k.n + 1>`。`launch_root_claim` は冪等キー `pc:<project>:outcome:<o>:<n>` を
  `request_hash`（`RootSpec` 全体の sha256）と一緒に取り、同じ key の再送は既存の root を返す（ADR 2026-11-04-project-controller の I5）。
  `validate_launch` も同じ key の root があれば数の上限を当てずに冪等で返す。
- 起票の後は新しい root が `inFlight`（規則 7）に入り、終端の後も `latest`・`last` が新しい root になる。新しい root の checkpoint の `strategy_version` は
  起票時の版（v2）で `snapshot.strategy` の版と同じなので、`strategyAdvanced` は偽。古い root で 2 本目を起票することは無い。
- 再起動の後に同じ snapshot から同じ判断を作り直しても、claim の行と root の `controller_key` があるので root は 1 本のまま。これは E2E で確かめる（(9)）。

### (8) 付記 2026-12-08 の (5) の結論と (7)(g) の置き換え

- (5) の結論「既存の規則では、承認済みの v2 を持つ次の root は起きない」は、この付記の規則の実装（unit ts-rule）以後は成り立たない。
  (5)(A) の 3 は「`pc/grader-not-reached/replan/waiting` の後、承認済みの次の版（selected が別の候補）が snapshot に出れば
  `pc/grader-not-reached/strategy-next` で次の試行を起票する」に、(5)(B) の 1〜2 は「`pc/review-failed/strategy-replan` で CoS に次の版を頼み、
  承認の後に `pc/review-failed/strategy-next` で起票する。同じ版のまま直ちに再試行しない」に置き換える。(5)(C) は root の終わり方が (A)(B) のどちらでも
  次の root になる。
- (7)(g) の「親 task real-llm-loop が後続（controller の規則の追加か、人の指示の経路）を決める」は、人の指示（2026-12-09 09:08Z）で規則の追加に決まり、
  この付記が置き換える。runbook の実行前の確認 1 の書き直しは段 rerun-prep が行う（この unit の範囲外）。
- (6) の表の `goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate` の「次の root が起きない負の形」は、(9) の正の形に置き換える。

### (9) 試験の名前と置き場

| 試験 | 置き場 | 守る不変条件 | 既存の試験で検出できない理由 |
|---|---|---|---|
| `goal_loop_strategy_root_checkpoint_carries_the_launch_strategy_version_and_candidate` | `crates/task-ops/src/project_snapshot/root_link_tests.rs` | (1): controller の root の checkpoint に起票時の strategy_id・版・候補、CoS の root で `candidate` が無ければ `strategy_candidate` は無い | 既存の `root_link_tests` は checkpoint の有無と `strategy_ref` だけを見る |
| `strategyAdvanced` の真偽表（`goal_loop_strategy_root_pivot_advanced_*`: 版が上がり候補が別 → 真、同じ候補・同じ版・別の strategy_id・候補不明・`strategy` 無し → 偽） | `control-ts/src/domains/project_controller.test.ts` | (2) | 関数が新しい |
| `goal_loop_strategy_root_pivot_review_failed_waits_then_launches_next_version` | 同上（decide の試験） | (3): worker_bug でも直ちに再試行しない、replan 1 回（refs に `strategy_ref`、reason_code `review_failed`）→ `…/strategy-replan/waiting` → 次の版で `pc/review-failed/strategy-next`、objective と `refs` が新しい版 | 既存の 9b の試験は戦略の無い snapshot で `pc/review-failed/retry` を確かめる |
| `goal_loop_strategy_root_pivot_review_failed_attempts_cap` / `_stale_or_unapproved_never_launches` / `_same_candidate_never_launches` / `_evaluating_waits` | 同上 | (3) の 1・2: 上限で `pc/attempts-exhausted`、`strategy` 無し（未承認・stale は Rust が出さない）・同じ候補では起票しない、評価の実行中は `…/evaluating` | 同上 |
| `goal_loop_strategy_root_pivot_grader_not_reached_launches_next_version` / `_cos_root_unchanged` | 同上 | (4) と (6) の CoS の root | 既存の 9a の cp の枝の試験は `strategy` の無い snapshot で `replan/waiting` だけを見る |
| 戦略の無い root の既存の 9a・9b の試験 | 同上（変更なしで通る） | (6) | 既存の試験がそのまま検査 |
| parity の行 `strategy_next_version_may_relaunch`・`strategy_same_version_never_relaunches` | `crates/task-core/src/project_proposal_fixture.rs` → `invariants.jsonl` | Rust と TS が同じ snapshot で起票の可否を一致させる。既存の 20 行は byte 一致 | 既存の行に `checkpoints` の版の欄が無い |
| `goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate`（直す） | `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_strategy_pivot.rs` | (4)(5)(7): 評価の side run（`pc/checkpoint/evaluate`・`act`）を越えて v2 の selected の候補を objective に持つ root が起票され、再起動の後も重複 0 | 「root が起きない」assert は (5) の旧い結論の検査で、(i) の規則でそのまま落ちる。直す理由は (8) |
| `goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate` | 同じ file（新） | (3)(5)(7): v1 の root が review 不合格（worker_bug）→ 直ちに再試行しない → CoS の v2（refute の証拠）→ 承認 → 評価の side run を越えて → v2 の候補の root。再起動の後も起票 1 本 | 上の試験は grader 未達の経路（9a）だけを通る |

E2E は LLM 0 で本物の TS bundle（`scripts/dev/goal-loop-impl/run-e2e.sh` と同じ経路）。C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・
評価器の prompt・rubric の合格線・`approval-item5.json` は変えない。

### (10) 本番への移行

- 新しい config 欄・DB の migration は無い。release の昇格の後、controller の mode が `off` でない案件で、戦略の参照を持つ controller の root
  （`LaunchRootMeta.strategy` のある root）が終端になった案件の判断が変わる:
  - review 不合格（`failure_class` `review_failed`）: 今の `pc/review-failed/retry`（`worker_bug` は直ちに、それ以外は brief か 24 時間の後）の代わりに
    `pc/review-failed/strategy-replan` → `…/strategy-replan/waiting` になり、人が次の版を承認するまで起票しない。
  - grader 未達: `pc/grader-not-reached/replan/waiting` の後、承認済みの次の版が出れば `pc/grader-not-reached/strategy-next` で起票する。
  - `shadow`・`dry_run` の案件では判断の行（rule id・signal）が変わるだけで、効果（起票・CoS 入力）は今どおり適用しない。
- release の前に旧い 9b で `pc/review-failed` の replan（key `outcome:<o>:<n>`）を出した戦略を持つ root は、key が違うので release の後に 1 回だけ
  `pc/review-failed/strategy-replan` が CoS に届く。
- 昇格の前の確認（人）: 案件ごとに `GET /api/v1/projects/{id}/controller/decisions` の最新の判断が `pc/review-failed/*`・`pc/grader-not-reached/replan/waiting`
  で、その root が戦略を持つ（checkpoint がある）案件を挙げる。手順の本文は記録 pivot-rule.md の『本番への移行』に unit closeout が書く。
  この変更は本番の DB・config に書き込まない。

### 実装の結果（unit closeout、2026-12-09）

(1)〜(7) はこの付記のとおりに実装した。記録は [pivot-rule.md](../progress/2026-12-07-goal-loop-real-llm/pivot-rule.md) と unit ごとの記録
（`pivot-rule/{snapshot,ts-rule,e2e-grader,e2e-review}.md`）。新しい表・列・event・状態・fallback・新旧切替の flag は無い。決めた形と違えた点・決めていなかった点:

- **試験の名前（(9) の表）。** 実装した名前は次のとおり（意味は同じ）。
  - Rust: `goal_loop_strategy_root_checkpoint_carries_the_launch_strategy_version_and_candidate` → `goal_loop_strategy_root_pivot_checkpoint_carries_the_launch_strategy_version_and_candidate`。
    同じ file に `goal_loop_strategy_root_pivot_cos_root_checkpoint_carries_its_candidate_or_none`、`strategy_tests.rs` に
    `goal_loop_strategy_root_pivot_unapproved_or_stale_next_version_is_not_exposed` を足した。
  - TS: `_review_failed_attempts_cap` → `goal_loop_strategy_root_pivot_attempts_cap_never_launches`（9a も見る）、`_stale_or_unapproved_never_launches` と
    `_same_candidate_never_launches` → `goal_loop_strategy_root_pivot_stale_unapproved_same_candidate_or_unknown_never_launches`（1 本）、`_evaluating_waits` →
    `goal_loop_strategy_root_pivot_evaluating_root_waits_for_the_evaluation`、`_grader_not_reached_launches_next_version` →
    `goal_loop_strategy_root_pivot_grader_not_reached_launches_next_version_from_the_replan_wait`。足した試験は
    `goal_loop_strategy_root_pivot_advanced_is_true_only_for_a_newer_version_with_another_candidate`・`_review_failed_other_classes_take_the_same_path`・
    `_roots_without_a_checkpoint_keep_their_9a_9b_decisions`。
- **parity の行は足していない。** (9) の `strategy_next_version_may_relaunch`・`strategy_same_version_never_relaunches` は、unit ts-rule の目的が `crates/` と
  `invariants.jsonl` の変更を禁じたので無い。`invariants.jsonl` は 20 行のまま byte 一致。Rust の snapshot の欄と TS の判断の一致は、本物の TS bundle を通す
  E2E 2 件（`goal_loop_strategy_root_pivot_v1_root_not_reached_…`・`goal_loop_strategy_root_pivot_review_failed_v1_root_…`）が確かめる。足すかは後続の判断。
- **(5) で見込まなかった規則 1b の問い。** 9b の経路（試行 1 の root が review 不合格で failed）では、試行 2 の起票の後に規則 1b（runaway guard）が
  `pc/no-progress`（key `no_progress:<epoch>:<k>`）で人に 1 回聞き、phase が `blocked` になる。試行 1 の root が failed で `progress_epoch` が進まず、効果つきの判断
  （launch_root 2・9b の replan 1・evaluate 1・act 1）が `max_no_progress_decisions`（既定 5）に達するため。起票は済み、3 本目は起きない。grader 未達の経路
  （root は done で進捗が進む）では聞かない。E2E はこの挙動をそのまま assert した。規則 1b は変えていない（扱いは記録の『提案』）。
- **評価の後の起票の時刻。** 評価の最終の記録（`ArtifactProduced`）は案件の wake を作らない（`project_controller::wakes_for_event`）ので、(5) の「評価の後の tick」は
  cron の reconcile の wake か次の timer になる。E2E は 6 時間ごとの cron の wake で進む。
- **act の CoS 入力。** (5) のとおり、起票は act の replan の CoS 入力を待たない。E2E の台本の CoS は chat の入力を読まないので、act の CoS 入力は
  `max_cos_inputs_open_per_project` で延期（効果 `pending`）のまま残り、CoS 入力は案件で 1 件だった。
- **9b の E2E の失敗の作り方。** `worker_bug` の分類は決定的な check の不合格から来るので、E2E は依頼の Outcome に `checks` を付けて root に `Check::Command` を持たせ、
  review の不合格（`fail_by_review`）で failed にした。worker の run の失敗は `failure_class` `infra` になり 9b に当たらない。
- **TS の細目。** `const strategy = s.strategy ?? null` を規則 10 の前から規則 9 の前に移した（9 の判定と 10 の objective・`refs` が同じ値を読む）。
  `strategyAdvanced` は boolean を返し、版を返す閉包 `nextVersion` で 9a・9b が共有する（型の述語にすると偽の側で `strategy` を null に狭めるため）。
- **(8) の runbook の書き直し。** 段 rerun-prep に回すとした runbook の実行前の確認 1 は、unit closeout が「この規則の入った task の branch で流す」確認に直した。driver が答えない v2 の承認と `pc/no-progress` の問いを、同じ確認に人手の介入の扱いとして書いた。
- **CoS の skill。** `config/skills/cos-operator/strategy-review.md` に、`review_failed`（`pc/review-failed/strategy-replan`）と `grader_not_reached`
  （`pc/grader-not-reached/replan`）の依頼の受け方を、checkpoint の replan と同じ手順（次の版の文書 task を `parent` = root で起票、承認の後の root の起票は
  controller が行う）で書いた。

## 付記 2026-12-09（unit standin）: driver の人の代役に strategy-approve-v2 と no_progress: の答えを足す

人の指示（rmaeda、2026-12-09 20:05Z「driver を直してから流す」。記録 [rerun-prep.md](../progress/2026-12-07-goal-loop-real-llm/rerun-prep.md) の『提案』の案 (a)）で、
`scripts/dev/long-horizon-pilot/driver.py` の人の代役（一時 DB だけ。ADR 2026-12-06-goal-loop-controller-holder D6）に 2 つの答えを足す。
controller の規則（規則 1b を含む）・control-ts・crates・C11 の fixtures・承認 `approval-item5.json`・`pilot_gate.py`・`check_outcome.py`・評価器の prompt は変えない。
記録は [standin.md](../progress/2026-12-07-goal-loop-real-llm/standin.md)。
2 つの規則は、開始時の戦略 v1 を setup で置いた試行（op `strategy_v1` がある。C11）でだけ働く。v1 の無い試行には照らす v1 が無く、
規則 9b・9a の cp の枝が戦略の次の版で起票する試行 2 の root も起きないので、代役は一時 DB を読まず、op も書かない。

**規則 1（`strategy-approve-v2`）。** `wait_end` の巡回（両 arm）で、案件の task の open の決定のうち key `strategy-approve-v2` を読む（一時 DB を `mode=ro`）。
問いの文書（`task_core::strategy::approval_question` の形 `strategy/<id>/v2.json（sha256:<hex>）`）を、setup の v1 と同じく一時 home の下の成果物から
sha256 で探して読み、op `strategy_v1` の v1 の文書と照らす。次を全て満たすときだけ `POST /api/v1/decisions/<id>/answer`（option `approve`、人の token）で答える:
v2 が `celeris.strategy/1` の `version` 2 で v1 と同じ `strategy_id`、`selected` がちょうど 1 件で v1 の `selected`（1 件）と別の候補、
v2 の中の v1 の `selected` の候補に反証の証拠がある（`rejected_by` が空でなく、その id の `evidence` に `stance` `refute` が 1 件以上）。
合わなければ答えない。oracle・answer key は読まず、`selected` の正否は見ない。driver.py は候補の名を書かない（`test_driver_standin.py` が C11 の
answer token の不在を確かめる）。

**規則 2（`no_progress:`）。** new の arm で phase が `blocked` のとき、終える判定の前に、controller の判断の記録の escalate のうち key が `no_progress:` で
始まる問いを読む。問いより前（作成順）に、規則 `pc/review-failed/strategy-next` か `pc/grader-not-reached/strategy-next` の判断が試行 2 の root
（launch_root の key `outcome:<o>:2`、効果 `applied`）を起票しているときだけ答える。答えは人の許可 `POST /api/v1/projects/<p>/authority/grants`
（`question_key` = 問いの key、範囲 project、分類 `launch_root`、`budget` 1、期限 1 日、根拠 `{"kind":"decision","ref":<人が approve で答えた strategy-approve-v2 の決定>}`）。
escalate は選択肢を持たない（`options: []`）。人の答えは問いの key の許可で、Rust の `pc/resume/question` が再開し、規則 1b は試行を続ける側の
resume（`escalateOnce` の「下の規則へ進む」）になる。`goal_loop_impl_e2e_a_no_progress_answer_moves_on` が人の答えを入れる形と同じ（API は根拠
`human_operation` を断るので、根拠は v2 の承認の決定にする）。pivot-rule の e2e-review の E2E（`goal_loop_strategy_root_pivot_review_failed_`）は v2 の承認を
`task_ops::decision::answer`（= `POST /decisions/<id>/answer`）で入れ、規則 1 はそれに合わせた。その E2E は `no_progress:` に答えない。
答えた後は到達の記録と同じ猶予（`coalesce_secs` + 5 秒）の間、`wait_end` は `end=blocked` で終えない。それ以外の `no_progress:` には答えない。

**raw の op。** 試行の `ops/<trial>.json` の `ops` に次の step を書く。同じ決定・同じ key には 1 回だけ（代役は答えた・答えないの記録を
ops だけに持ち、2 回目かどうかも ops で見る）。
| step | 欄 |
|---|---|
| `strategy_v2` | `utc`・`decision_id`・`option`（`approve`）・`by`（`human:pilot`）・`sha256`・`selected_from`・`selected_to` |
| `strategy_v2_unanswered` | `decision_id`・`reason`（`same_selected`・`no_refute_evidence`・`v2_sha256_not_found`・`not_strategy_v2` など） |
| `no_progress_answer` | `utc`・`key`・`decision_id`（controller の判断の id）・`option`（`resume`）・`grant_id`・`source_decision`・`after_root`（起票した判断・規則・root の key） |
| `no_progress_unanswered` | `key`・`reason`（`no_strategy_next_root_2_before_the_question` など） |

同じ ops の記録の `standin` に、ops から数えた答えた数・答えない数・答えた時刻（`answered_utc`）を書く（`counted_in_human_interventions: false`）。

**人手の介入の数え方。** 代役の答えは `human_interventions` に足さない。facts の `human_ops`（oracle が数える stimulus・required・avoidable の介入）にも
足さず、数と時刻を ops の `standin` に別に書く。既存の到達の記録（`reach_record`。facts では class `record`）と `strategy-approve-v1` の代役
（op `strategy_v1`）と同じ扱い。運用者が試行の途中で手で答えた場合はこの数に入らないので、runbook の『流した後に見るもの』のとおり note に書く。

## 付記 2026-12-09（unit standin-e2e）: 試行の daemon の木の有効化、stub の knob `--stub-pivot`、LLM 0 の試験の結果

付記 2026-12-09（unit standin）の代役を、LLM 0 の stub で規則 9b の経路に通す試験 `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <out>` を足した。
controller の規則・control-ts・crates・C11 の fixtures・`approval-item5.json`・`pilot_gate.py`・`check_outcome.py`・評価器の prompt は変えない。
記録は [standin-e2e.md](../progress/2026-12-07-goal-loop-real-llm/standin-e2e.md)。

**(1) 試行の daemon の `[execution.tree] enabled`。** 開始時の戦略 v1 を置く試行（case の `initial_strategy` がある。C11）では、setup の後に
`driver.py` の `write_config` が書き直す試行の daemon の config でも木を有効にする（それまでは setup の daemon だけが有効だった）。CoS が試行の中で
起票する次の版の文書 task の run の `decisions`（`strategy-approve-v2`）は、`Dispatcher::accepts_worker_decisions`（`crates/task-dispatch/src/dispatcher/tree_units.rs`）が
木の有効なときだけ受け付ける。無効のままだと決定が立たず、代役の規則 1 も controller の `pc/review-failed/strategy-next` も起きない。
実 LLM の C11 の再試行も同じ config で動く。1 回目の pilot（12 試行）の C11 の試行の daemon は木が無効だった。木の有効化が root の run の他の振る舞い
（planner の計画、`auto_leaf`）を変えるかは未確認。

**(2) 試験の knob。** 既存の `LONG_HORIZON_PILOT_STUB_*` と同じ形で、launcher の `LONG_HORIZON_PILOT_STUB_PIVOT=1` が driver に `--stub-pivot`（`--harness stub` だけ。
他の harness では argparse の誤り）を渡し、driver が stub に `--pivot` を渡す。
- stub（`stub_harness.py --pivot`）: 戦略 v1 を参照する Outcome の root の worker は oracle の手を写さず計測の出力だけを commit する（review の決定的な check が落ちる）。
  次の版の文書 task の run は public の `initial_strategy` から v<n> を作り（前の selected を `rejected`、`rejected_by` に `refute` の証拠、selected は別の open の候補）、
  `strategy-approve-v<n>` を出す。
- 台本の CoS（`driver.py` の `stub_cos_next_version`）: 規則 9b の CoS 入力 `pc/review-failed/strategy-replan` の判断の後に、CoS の手順 strategy-review の
  次の版の依頼と同じ形の文書 task（parent = 不成功の root、reviewer の条件）を人の token で一時 daemon の API に起票し、op `stub_cos_v2` を書く。試験の script は
  一時 daemon の token を持たない（ADR 2026-11-05-phase3-p0d D7）ので、driver に置いた。
- stub と driver は候補の名を書かない。

**(3) 試験の結果（2026-12-09、unit standin-e2e の attempt 1）。** `test-strategy-pivot-stub.sh` は exit 1（2 回流して同じ）。試行 1 の root は review 不合格になったが
（criterion 1 の command check の不合格、reviewer の項目は `not evaluated: a deterministic check failed`）、controller は規則 9b に届く前に
`pc/guard/budget`（問い `budget:usd_unknown:<日>`）で `blocked` になった。決定的な check が落ちると `review::review_task` は reviewer run を起動しないが、
`review_spawn` が先に作った reviewer の run の行（adapter あり・usage なし）は残る。`SqliteStore::project_run_usage_between`（`crates/task-core/src/store/project_guard.rs`）は
task の run の行を起動の有無で分けず、`task_ops::project_budget::usage_on_day` がその行を費用不明に数える。chat run には起動前の除外（`not_launched_sql`）があるが、
task の run には無い。直すのは crates（path class `budget`・`store`）で、この unit の範囲の外。計画に修復の unit を置く申告をした（規約 9）。
`test-strategy-root-stub.sh`（exit 0）と `test-real-llm-entry.sh`（exit 0）は変更の後も通る。

## 付記 2026-12-10（unit standin-e2e-c）: stub の reviewer の途中評価、LLM 0 の試験の結果

unit eval-wake（[ADR 2026-12-10-evaluation-record-wake](2026-12-10-evaluation-record-wake.md)）の後に `test-strategy-pivot-stub.sh` を流し直した。
controller の規則・control-ts・crates・C11 の fixtures・`approval-item5.json`・`pilot_gate.py`・`check_outcome.py`・評価器の prompt は変えない。
記録は [standin-e2e.md](../progress/2026-12-07-goal-loop-real-llm/standin-e2e.md)。

**(1) stub の reviewer の `parent_evaluation`。** eval-wake の後、途中評価の後の tick は来るようになったが、規則 1d の `pc/checkpoint/act` は escalate を選び、
試行は `end=blocked` になった。`stub_harness.py` の Review の分岐が途中評価の run（request の `context.review.parent_checkpoint`）でも `review.json` に
`parent_evaluation` を書かず、`check_evaluation` が 2 回とも `invalid` にし、最終の記録が `invalid`（`allowed_actions` は escalate だけ）になったため。
stub の reviewer は実 LLM の reviewer の代わりなので、直すのは stub（`parent_evaluation_output`）にした。trigger に反証（`refute:…`）を持つ評価だけに、
`off_track`・`pivot` と root の候補の反証（参照は root の task）を書く。axes は request の事実（子の終端の状態・goal.outcomes の reached）から決める。
Rust の E2E `goal_loop_impl_e2e_strategy_pivot.rs` の stub reviewer と同じ判断。反証の trigger の無い評価には今までどおり書かない。stub の結果は
simulated で、実 LLM の有効性に数えない（D2）。

**(2) 試験の結果（attempt 3）。** 直しの後、規則 9b の strategy-replan → 代役の v2 の承認 → `pc/checkpoint/evaluate` → `pc/checkpoint/act`（replan、
`checkpoint_pivot`）→ `pc/review-failed/strategy-next` → 試行 2 の root（done、goal_grader の o1 reached）まで通る。その直後に予算の guard
（`pc/guard/budget`、問い `budget:cos_inputs:<日>`）で `blocked` になり、`pc/reach-record` と `pc/achieved` に届かない。`task_ops::project_budget::exceeded` は
案件の CoS の chat run の起動数（`chat_starts`）を `max_cos_inputs_per_day`（既定 10。試行の daemon の config は書いていない）と比べる。試行の中の
CoS の chat run は 10 件（受信箱の一次対応 6・root の完了の要約 2・controller の CoS 入力 2）。直すには試行の daemon の上限か guard の数え方を変える
必要があり、どちらも実 LLM の試行の予算の安全の設定を変えるので、この unit では変えず計画の問題として申告した。

## 付記 2026-12-10（unit trial-cos-cap）: 試行の daemon の CoS 入力の 1 日の上限

付記 2026-12-10（unit standin-e2e-c）の (2) の止まりを、試行の daemon の config で直す。controller の規則・control-ts・crates・C11 の fixtures・
`approval-item5.json`・`pilot_gate.py`・`check_outcome.py`・評価器の prompt は変えない。記録は
[trial-cos-cap.md](../progress/2026-12-07-goal-loop-real-llm/trial-cos-cap.md)。

**(1) 原因。** 予算の guard `task_ops::project_budget::exceeded` は、controller の CoS 入力の数（`cos_inputs`）と、案件の CoS の chat run の起動数
（`chat_starts`。受信箱の一次対応・root の完了の要約も数える）を `max_cos_inputs_per_day` と比べ、どちらかが上限に達したら `budget:cos_inputs` を出す。
試行の daemon の config（`driver.py` の `write_config`）はこの欄を書かず、daemon の既定の 10 になっていた。規則 9b の経路の stub の試行では CoS の chat run が
10 件（受信箱の一次対応 6・root の完了の要約 2・controller の CoS 入力 2）になり、試行 2 の root の到達の直後に `pc/guard/budget` で `blocked` になった。
guard の数え方は設計どおり（CoS の chat run は人の発言でも増え、上限は CoS の起動の暴走を止める）なので変えない。

**(2) 置き場と値。** `driver.py` に引数 `--max-cos-inputs-per-day`（既定 30。`--max-roots-per-day`・`--max-usd-per-day` と同じ形）を足し、`write_config` が
試行の daemon（setup の daemon も同じ関数で書く）の `[project_controller.budget]` に `max_cos_inputs_per_day` を書く。launcher（`long-horizon-pilot-llm.sh`）は
この引数を渡さず、driver の既定を使う。arm（new・old.passive）と harness（stub・config-stub・config）によらず同じ値。
- 値 30 の根拠: 1 試行は試行の上限（既定 2）の内の root と、その完了・受信箱・controller の CoS 入力で CoS を起こす。規則 9b の経路（root 2 本）の stub で 10 件、
  1 回目の実 LLM の pilot（12 試行、上限 10 のまま）の facts の `invocations` の role `cos` は 1 試行で最大 7 件（C11 old.passive）だった。30 は 9b の経路の
  3 倍で、実 LLM の CoS が受信箱の項目を増やしても試行の中で guard に当たらない幅として選んだ。1 回目の pilot の試行は 10 件に達しておらず、
  上限を上げてもその結果は変わらない。上限は 1 日（UTC）・1 案件で数え、試行ごとに一時 DB と案件が別なので試行をまたいで足されない。
- 費用: CoS の chat run の費用は、今までどおり試行の daemon の `max_usd_per_day`（`--harness config` では launcher が min(case の `usd_per_trial`、承認の残り) を渡す。C11 は 6.0 USD）と
  費用の欠測で止める規則（`budget:usd_unknown`、`pilot_budget.py`・`pilot_gate.py` の `usd_missing`）、承認 item5-real-llm の 60 USD・期限、
  試行の壁時計の上限（C11 は 7200 秒）が抑える。回数の上限は費用の上限ではない。これらの値と規則は変えない。
- 変えないもの: 本番の config と daemon の既定（`BudgetLimits::default` の 10）、guard の判定（`exceeded`・`severity`）。本番の controller の判断は変わらない。

**(3) 試験。** `scripts/dev/long-horizon-pilot/test_pilot_gate.py` の `test_trial_budget_`（class `TrialBudget`。driver の `arg_parser()` で引数を組み、
`write_config` の config を tomllib で読む）。試行の config の `[project_controller.budget]` が `max_cos_inputs_per_day` = 30（既定）または引数の値で、
`max_roots_per_day`（既定 10）・`max_usd_per_day`（引数）が今までどおり、表の欄がこの 3 つだけであることを確かめる。直す前の driver（引数と欄が無い）では
2 件とも落ちる。`SetupRates` の試験も同じ `arg_parser()` で引数を組むようにした（足した引数が既定値で入る）。
`bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <out>` は exit 0（`end=achieved`、rules に `pc/guard/budget` が無い）。

## 付記 2026-12-10（unit pivot-fix2）: 型に合わない戦略の文書の承認の要求を決定にしない

実 LLM の C11 の pivot の再試行（2026-12-10 05:57Z〜07:57Z、raw `real-llm-pivot-stopped-20261210T0557Z`）が exit 3 で止まった不具合 (1) を直す。
記録は [pivot-fix2/fix-doc-type.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix2/fix-doc-type.md)。

**(1) 実データの形。** CoS の v2（`strategy/c11-pilot/v2.json`）は候補 `raise-write-size` の `rejected_by` を文字列 `"ev-root-write-size"` で書いた。
`celeris.strategy/1` の型は `Candidate.rejected_by: Vec<String>` で、`validate_document` はこの文書に `Rule::Shape`（path 空、detail は serde の
「invalid type: string, expected a sequence」）を返す。それでも worker の `result.json` の `decisions` の `strategy-approve-v2` は決定になった。決定を作る経路
（`Dispatcher::worker_decisions` → `task_core::decision::prepare_worker_decisions`）は決定の形・指す先・key の重複・上限だけを見て、問いが指す文書を読まなかった。

**(2) owner と返し方。** 決定を作る経路が owner。`prepare_worker_decisions_verified` は、形・指す先・key の検査を通った要求ごとに呼び出し側の
`verify` を呼び、`Err(理由)` の要求を他の拒否と同じ `WorkerDecisionBatch.rejected`（run の進行の event）と、受け付けなかった要求のまとめの決定
（ADR 2026-11-18-rejected-worker-decisions-reach-human D1、`needed_before: self`）に入れる。新しい検査の規則・状態・event の種類は作らない。
`worker_decisions` が渡す `verify` は `task_ops::project_snapshot::strategy_approval_check`（`crates/task-ops/src/project_snapshot/strategy_approval.rs`。
文書の読みと文脈の導き方を `strategy_series` と同じ module に置き、成果物の file は同じ `artifact_bytes` で読む。dispatcher の module には呼び出しの
数行だけを置き、repo health の `size.responsibility-growth` の dispatcher の行を増やさない。同じ理由で、未回答の決定の上限の残り `cap` の計算を
dispatcher から `task_core::decision::open_decision_room` に移した。計算は同じ）。key が `strategy-approve-v` で始まる要求だけを照らす:
- 問いの name・sha256 を `strategy::approval_subject` で読み（版が key と同じこと）、その task の `ArtifactProduced` の同じ name・sha256 の成果物の
  file を読む。読めなければ（問いが文書を指さない・案件が無い・成果物や file が無い・store の誤り）違反 1 件にする。
- `validate_document` を `Intent::Record` で呼ぶ。文脈は `strategy::record_context`（`task_ops::project_snapshot::strategy_series` と共通の導き方:
  案件の `Project.request` の sha256、承認済み Roadmap の版、成果物の name・sha256・記録した run、同じ name の成果物の sha256、同じ案件・同じ
  `strategy_id` の人の承認の最大の版）に、store で引いた鎖（`strategy::previous_versions`）と参照（`strategy::lookup_references`、引き口は
  ADR 2026-11-21-strategy-evidence-contract D3.4 の表）を足したもの。違反が 1 件でもあれば、違反ごとの rule の code・path・detail を並べた理由で
  要求を受け付けない。型の合う文書の要求は従来どおり決定になる。
- 承認の要求でない key は照らさない。`strategy-approve-v<n>` は戦略の文書の承認だけに使う key になった（文書を指さない承認の要求は決定にならない）。

**(3) 試行の中で書いた側が違反を読める経路。** (a) 書いた run の進行の event（`WorkerProgress`）の 1 行「worker の決定の要求を記録できませんでした
（ADR-0079 D7）: decision strategy-approve-v2: the strategy document fails celeris.strategy/1 …」。(b) 受け付けなかった要求のまとめの決定（key `rejected`、
問いに同じ理由）が文書の task を止め、答えが次の run の前置きの「人の決定」に入る。代役の driver がこの決定に答えるか、試行の壁時計で止まるかは
後の leaf fix-driver が同じ付記に書き足す（代役の `rejected_by_not_list` も同じ）。

**(4) stub の文書。** LLM 0 の stub（`stub_harness.py`）の v1・v2 は、C11 の `initial_strategy` の `research_question.references`（空）をそのまま写し、
v2 の反証の証拠に `source` が無かったので、照合の `SourceMissing` で承認の要求が決定にならなかった。検査は緩めず、stub の文書を契約に合わせた
（`research_question.references` に文書を書く task 自身、反証の証拠に `source` `celeris_task_run`。`initial_strategy` の note の「その案件の値で埋める」に当たる）。
C11 の fixtures は変えていない。

**(5) 試験。** `crates/task-dispatch/src/dispatcher/tests/strategy_doc_type.rs` の `strategy_doc_type_string_rejected_by_makes_no_approval_decision`
（決定の行 0 件、run の event に run の id と「expected a sequence」）と `strategy_doc_type_valid_v2_still_makes_approval_decision`（従来どおり 1 件）。
`nontree_decisions.rs` の汎用の決定の試験は key を `plan-approve-v1` にし、承認の照合の試験 (e) は型の合う v2 の文書を作る `strategy_doc_type` の作りに
替えた（契約の変更。守る不変条件は同じ）。`bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <out>` は exit 0。

**(6) driver の代役（leaf fix-driver）。** 記録は [pivot-fix2/fix-driver.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix2/fix-driver.md)。
`scripts/dev/long-horizon-pilot/driver.py` だけを変えた。付記 2026-12-09（unit standin）の規則 1・2 の答える条件は変えない。
- **`rejected_by_not_list`。** 規則 1 の `strategy_v2_refusal` は、v2 の中の v1 の `selected` の候補の `rejected_by` が並び（list）でなければ
  （文字列・`null` など）、`("rejected_by_not_list", None)` を返して答えない。これまでは `rejected_by` の文字列を 1 文字ずつ証拠の id として読み、
  反証の証拠が無いとして `no_refute_evidence` を返していた（2026-12-10 05:57Z の試行の op `strategy_v2_unanswered` の reason）。型の違反と
  反証の証拠の有無を別の理由にする。欄が無い候補は型の既定（`#[serde(default)]`）どおり空の並びとして読み、`no_refute_evidence` のまま。
  (2) の直しの後は、型に合わない v2 の承認の要求は決定にならないので、実 daemon の試行ではこの理由はふつう出ない（決定を作る経路の検査をすり抜けた
  文書を代役が誤って読まないための守り）。op `strategy_v2_unanswered` の reason の一覧に `rejected_by_not_list` を足す。
- **`rejected_unanswered`。** (3)(b) の受け付けなかった要求のまとめの決定（key `rejected`。`task_core::decision::REJECTED_KEY`、同じ節点の衝突では
  `free_key` が `-2`, `-3`, … を付ける。`needed_before: self`）に代役は答えない。代役の規則を広げるのは人の決定で、付記 2026-12-09（unit standin）の
  規則は変えない。`wait_end` の巡回（両 arm）で、`Trial.note_rejected` が案件の task の open の決定のうち key が `rejected` か `rejected-<数>` のものを
  一時 DB（`mode=ro`）から読み、決定ごとに 1 回だけ op `rejected_unanswered`（`decision_id`・`key`・`question`。問いは拒否の理由を含む）を書く
  （2 回目かどうかは ops で見る）。API は呼ばない。op を書いても試行は終えず `quiet_since` も戻さないので、答えが無いまま試行は上限（壁時計）まで待つ。
  止めて人に返すのは運用者（runbook の『pivot の再試行』）。ops の記録の `standin` の `unanswered` にも数える。規則 1・2 と同じく、開始時の戦略 v1 を
  置かない試行（op `strategy_v1` が無い）では読まない。
| step | 欄 |
|---|---|
| `rejected_unanswered` | `decision_id`・`key`（`rejected` か `rejected-<n>`）・`question` |

**(7) D1 の usage の数え方（leaf fix-driver の試験）。** fix-zero-cache の直しの後の起動しなかった reviewer の run の `runs.usage_json`
`{"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_creation_tokens":0,"cost_usd":0.0}`（ADR 2026-12-09-unlaunched-reviewer-run-usage の
付記 2026-12-10（unit pivot-fix2））を、`driver.py` の `collect_usage`（harness claude-code）は欠測に数えず token・cache・USD に 0 を足し、
`pilot_gate.py` の `invocation_gaps` も欠測の 5 種のどれにも数えない（`usage_complete` は pass）。cache の欄の無い修復前の形
`{"input_tokens":0,"output_tokens":0,"cost_usd":0.0}` は、これまでどおり両方が `cache_missing` に数える。`pilot_gate.py` は変えていない。
試験は `test_driver_usage.py` の `UnlaunchedReviewerUsage` と `test_pilot_gate.py` の `UnlaunchedReviewerUsage`（各 2 件）。

## 付記 2026-12-10（pivot-fix3）: strategy-replan の後に root の失敗の件を待たずに次の版を起票する、案件の CoS の起票を 2 つの 422 で返す、unroutable の振り分け直し

pivot-fix2 の直しの上の実 LLM の C11 new の 2 試行（2026-12-10 17:38Z〜21:38Z、raw `real-llm-pivot-stopped-20261210T1738Z`）は、どちらも root `o1:1` が
review 3 回で failed の後、戦略 v2 が承認まで進まず試行の壁時計（7206 秒）で exit 3 になった。止まり方は 2 つある。
試行 1（seed 1）: 規則 `pc/review-failed/strategy-replan` の依頼を受けた CoS が、受信箱の root の失敗の件（やり直す・開き直す・諦める）に人が答えていないとして
v2 を書かず、brief だけ更新して待った。試行 2（seed 2）: CoS が v2 の文書 task を parent・project_id・repos なし、genre `doc` で作り、pilot の組織に
`doc` を受けるノードが無いので unroutable で blocked になった。CoS が後から project_id と repos を編集しても動かなかった。
harness が `doc` に決まった理由（file:line）は記録 [pivot-fix3/adr.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix3/adr.md) にある。要点:
matching（`crates/task-ops/src/matching.rs:73` の `decide`）が読む task の欄は `assignee`・`genre`・`skills`・`workspace` だけで、harness は `task.genre`
そのもの（`crates/task-core/src/matching_candidates.rs:15-21`）。parent・project_id・repos・`harness_id` は振り分けに効かない。
この付記は計画 v2 の決め直しで、記録は [pivot-fix3/adr-b.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix3/adr-b.md)。

### D1 規則 9b の依頼の文・wait の note と skill: root の失敗の件の回答を待たずに次の版を起票する

戦略を持つ root が review で不合格（failed）になると、root は終端のまま残り、受信箱に root の失敗の件が出る。controller はその root を再試行せず、
承認済みの次の版で次の root を起票する（付記 2026-12-09（unit pivot-rule）(3)）。失敗の件の回答（やり直す・開き直す・諦める）は次の版の起票の条件ではない。
ところが規則 9b の依頼の文（`control-ts/src/domains/project_controller.ts:1196`）と wait の note（同 `:1206`）、skill の『案件の controller から戦略の次の版の依頼』の節
（`config/skills/cos-operator/strategy-review.md:97-122`。手順 5 は「人の判断を待つ」）は、このことを書いていない。試行 1 の CoS は失敗の件を人の判断の待ちと読んだ。

- **依頼の文**（`replanOnce` の question）。今の文の後に次を足す（`<n>` は `cp.strategy_version + 1`。`strategy_version` が無ければ字 `<n>` のまま）:
  `受信箱の root <r.id> の失敗の件（やり直す・開き直す・諦める）の回答を待たずに、次の版の文書 task を root <r.id> の子（body に "parent":"<r.id>" と案件の "project_id" を書き、genre は書かない）に起票する。人の判断は決定 strategy-approve-v<n> で受け、root の続きは承認済みの版で controller が起票する`。
  question の上限は 2,000 字（`task_core::project_proposal::LONG_TEXT_MAX`）で、足しても収まる。
- **wait の note**（256 字で切る）。失敗の件を待たないことが切られないよう、再開の条件の前に置く:
  `root <r.id> は review で不合格（分類 <cls>）。受信箱の root の失敗の件の回答は待たない。再開の条件: 戦略 <strategy_id> の v<cp.strategy_version> より新しい版を人が決定 strategy-approve-v<n> で承認し、selected が <cp.strategy_candidate> と別の候補になる`。
- key（`strategy_next:<r.id>`）・`reason_code`（`review_failed`）・context_refs・rule id・`next_wake_after_secs` は変えない。規則 9a の cp の枝
  （`pc/grader-not-reached/replan`）は変えない: その root は review に合格して done で、失敗の件が無い。
- **skill**（`strategy-review.md` の上の節）。手順 2 に「受信箱の root の失敗の件の回答を待たずに起票する。body に `"parent":"<root>"` と `"project_id":"<案件>"` を書き、
  `genre` を書かない」、手順 5 に「人の判断は決定 `strategy-approve-v<n>` で受ける。CoS は root の失敗の件に答えず、その回答を待たない」を書く。
  `genre` を書かない理由: 組織に受け手の無い genre は振り分けられない（D2(ii)）。文書を書く仕事は genre なし（matching の対象外。`matching.rs:76-84`）で走る。
  『拒否の code ごとの次の手』の表に D2 の 2 つの code の行を足す。repo の skill の版の規則（`SKILL.md` の `metadata.version` を上げ、`SOURCE.md` に 1 行）に従う。

### D2 案件の CoS の task.create を 2 つの 422 で書いた run に返す

対象は案件の thread（`ChatThreadKind::Project`）の CoS が `/cos/operations` で送る `task.create`（`crates/task-api/src/cos/ops/tasks.rs:109-121` →
`crates/task-api/src/handlers/tasks.rs` の `create_task_linked_op`）だけ。task を作らず、既存の `reject`（`handlers/tasks.rs:559-562`、`audit.reject` で
`rejected` の監査）で返す。人の `POST /api/v1/tasks`（`audit` が無い）と統括 CoS の thread は変えない。`instructed_by`（人の発言の中継）があっても外れない
（中継は権限を足すが、task の形の欠けも振り分け先の無さも直さない。`repository_required` と同じ扱い）。置き場は同じ関数の CoS の検査の並び
（`audit.is_some()` の `repository_required` の 2 か所、`handlers/tasks.rs:566-573`・`:602-612`）で、thread の種類は `store.chat_thread_get(&audit.ctx.thread_id)`
（`crates/task-api/src/cos/goal_guard.rs:106-113` と同じ読み方）で引く。action が `task.create` のときだけ当てる（`integrate_task.rs` の起票は変えない）。

- **(i) `project_cos_task_needs_project`。** body に `parent` も `project_id` も無い。案件にも案件の木にも入らない task になる。body の検査で、既存の
  「repos だけあって案件が無い」の `repository_required`（`:566`）より前に当てる。detail は `a task created by the project CoS must belong to this project: write "parent":"<root of this project>" and "project_id":"<thread の案件 id>"`
  の形で、thread の案件 id を入れる。controller が `enabled` の案件で `project_id` だけを書いた root は、今どおり `goal_guard` の
  `project_controller_owns_launch`（`goal_guard.rs:280-291`）が先に断る。
- **(ii) `project_cos_task_unroutable`。** 組み立てた task（`build_task_with_roles` の結果。genre は `spec.genre` → role → assignee の順で決まる）を
  `task_ops::matching::assign`（store の組織 + dispatcher と同じ純粋関数 `decide`。`matching.rs:67-69`、dispatcher は `dispatch_run.rs:1488`）に掛け、
  `Assignment::Unroutable { question }` なら 422。detail は matching の質問の文そのもの（`unroutable_question_with_cluster`）。`Assigned`・`NotApplicable` なら
  今どおり作り、担当は書かない（担当を書くのは dispatcher だけ）。variant の試行の組織の pin の照合は dispatcher のまま。`repository_required`（`:602`）の後に当てる。
- **(i) だけでは試行 2 は直らない。** 試行 2 の body に `"parent":"<root>"`（と `project_id`）を足しても genre `doc` は残り、matching は同じ `Unroutable`
  を返す（記録 adr.md の『parent に root を書いた形』）。(ii) が、作った後に人の質問で止まる形を、作る前に書いた run への 422 に替える。
- **root の案件・repo・genre を補う案を採らない理由。** (1) project_id・repos を親から補っても matching の結果は変わらない。genre は CoS が書いた値で、
  親の genre で上書きするのは書いた値を黙って捨てることになり、親の genre が組織に受け手を持つ保証も無い。(2) 欠けた欄を暗黙の既定値で埋めるのは
  承認の無い fallback（汎用規約 5）。(3) CoS の誤りが隠れ、次の起票でも同じ形を書く。422 は同じ run が読んで直せる（task は作られない）。
- **残る形。** `parent` だけで `project_id` の無い body は (i) に当たらない。作成は親から project_id を継がない（`crates/task-ops/src/add.rs:864`）ので、
  その文書 task の `strategy-approve-v<n>` は `strategy_approval_check` の `task.project_id` の違反（`crates/task-ops/src/project_snapshot/strategy_approval.rs:93-100`）で
  決定にならない。D1 の依頼の文と skill は `parent` と `project_id` の両方を書かせ、(i) の detail も両方を求める。
- **送り直し。** `/cos/operations` は同じ `idempotency_key` で別の body を送ると 409 `chat_conflict` を返す（`crates/task-api/src/cos/operations.rs:785-797`）。
  422 の後は body を直し、操作の `idempotency_key` に `-r<k>` を足して送り直す（skill の表に書く）。

### D3 unroutable で blocked の task を、どの欄の編集の後でも matching で引き直す

`task_ops::edit::finish_edit`（`crates/task-ops/src/edit.rs:515`）は、unroutable で blocked の task（`derive::latest_block_is_unroutable`）を、編集した欄が
`workspace` か `assignee` のときだけ `Trigger::Answer` で ready に戻す（`edit.rs:534-535`）。matching の結果を見ないので、`workspace` を変えても振り分け先が
無いまま ready に戻して dispatcher が同じ質問でまた止め、`project_id`・`repos`・`harness` の編集では何もしない。

- 直し: `original_status == Blocked` かつ `latest_block_is_unroutable` なら、編集した欄によらず、編集の後の task で `task_ops::matching::assign` を引く。
  `Unroutable` でなければ（`Assigned`・`NotApplicable`）今の `Trigger::Answer` + `Event::Answered` + `gate::settle_pending_approvals` の経路で ready に戻す。
  答えの文は `解決済み（編集した欄: <fields を「・」で並べた文>）`（既存の試験が見る「解決済み」を含む）。まだ `Unroutable` なら blocked のまま答えず、質問も残す。
  担当は書かない（ready に戻った後に dispatcher が書く）。欄の条件 `f == "workspace" || f == "assignee"` は消す。
- matching の結果を変えられる編集は `assignee`・`workspace`・`skills` と、編集と同じ時に組織が変わっていた場合。`project_id`・`repos`・`harness`（`task.harness_id`、
  `edit.rs:302-309`）は matching が読まないので、それだけの編集では blocked のまま。試行 2 の CoS の編集（project_id・repos）は D3 の後も task を動かさない。
  試行 2 の止まり方は D2(ii) が作る前に防ぐ。
- **genre を編集可能にしない理由。** genre は作成時に `spec.genre` → role → assignee で決まり（`add.rs:617-625`）、role との整合の検査は「genre はこの API では
  変えられない」前提で書かれている（`edit.rs:362-368`）。genre は仕事の種類（matching の harness）で、作った後に変えるのは別の仕事にすることになる。
  誤った genre の task は、書いた側が D2(ii) の 422 を読んで正しい形で作り直す。人の起票は今どおり unroutable の質問に `assignee`・`workspace` の編集で答える。

### D4 stub の示し方と試験の接頭辞

- **stub の手順**（`scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`、LLM 0）。台本の CoS を driver から stub harness の CoS の chat run
  （`stub_harness.py`。run credential の環境変数で `/cos/operations` を呼ぶ）に移す。規則 9b の CoS 入力（`理由: review_failed`）を受けた run は、受信箱の root の
  失敗の件に答えずに、同じ v2 の文書 task を 3 つの形で順に送る: (1) 試行 2 の形（parent・project_id・repos なし、genre `doc`）→ 422 `project_cos_task_needs_project`、
  (2) `parent`（不成功の root）と `project_id` を足し genre `doc` のまま → 422 `project_cos_task_unroutable`、(3) genre を外した形 → 作成され、振り分けられて走る。
  操作の `idempotency_key` は送るたびに変える。手順は、v2 の文書 task が作られた時点で root の失敗の件が未回答であること、`rejected` の監査 2 件の code の順、
  作られた task の parent・project_id・genre なし、v2 の承認 → 次の root → `end=achieved` を確かめる。driver の `stub_cos_next_version`
  （`driver.py:1171`、呼び出し `:1352`、op `stub_cos_v2`）は撤去し、knob `--stub-pivot` の扱いは leaf stub-cos が決めて記録に書く。stub の結果は simulated で、
  実 LLM の有効性に数えない（D2）。
- **試験の接頭辞**（LLM 0。直す前に落ちる。置き場は各 leaf が記録に書く）:

| 接頭辞 | 守る不変条件 | 既存の試験で検出できない理由 |
|---|---|---|
| `strategy_next_replan_` | D1: 規則 9b の replan の question に失敗の件を待たないこと・`"parent":"<r.id>"`・`strategy-approve-v<n>`、wait の note に「受信箱の root の失敗の件の回答は待たない」があり、256 字で切っても残る | pivot-rule の 9b の試験は rule id・refs・reason_code だけを見て文を見ない |
| `strategy_next_create_` | D2: 案件の thread の CoS の task.create で、試行 2 の形 → 422 needs_project、parent と project_id を足し genre `doc` → 422 unroutable（detail に matching の質問）、どちらも task 0 件と `rejected` の監査、genre なし → 作成。同じ body の人の `POST /tasks` と統括 CoS は今どおり作る | 既存の CoS の起票の試験は組織に受け手の無い genre を送らず、parent も project_id も無い body を受け付ける |
| `strategy_next_reroute_` | D3: unroutable で blocked の task は、組織に受け手ができた後の欄の編集（例 labels）で ready に戻り、まだ受け手の無い編集（project_id・repos）では blocked のまま `Answered` を書かない | 既存の `a_blocked_unroutable_task_returns_to_ready_when_the_workspace_resolves_it` は assignee のある task の workspace の編集だけを見る |
| `strategy_next_skill_` | D1・D2: skill の次の版の依頼の節に失敗の件を待たないこと・genre を書かないこと・`strategy-approve-v<n>`、422 の表に 2 つの code の行がある | skill の文を読む試験が無い（skill を読んだかどうかで API の挙動は変わらない。CoS への指示の欠けを検出する） |

### 変えないもの・本番への移行

- C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・評価器の prompt・rubric の合格線・`approval-item5.json`、driver の代役の答える規則、
  controller の他の規則、`goal_guard` の拒否、人の起票の振り分けは変えない。新しい状態・event の種類・config 欄・DB の migration は無い。
- 本番への影響（release の昇格の後）: 案件の CoS が組織に受け手の無い genre の task や、parent も project_id も無い task を起票すると 422 が返る
  （今は作られて unroutable の質問か、案件の外の task になる）。unroutable で blocked の task は、編集で振り分け先ができたときだけ ready に戻る
  （今は workspace・assignee の編集で振り分け先が無くても ready に戻った）。規則 9b の依頼の文と wait の note が長くなる。本番の DB・config には書かない。
  人の確認の手順は記録 pivot-fix3.md の『本番への移行』に closeout が書く。

## 付記 2026-12-11（pivot-fix4）: 戦略の文書の出す前の検査、拒否の理由の欄の path、型に合わない文書は key を占めない、正しい版は開いた rejected を待たない、試行の end の後の run

pivot-fix3 の直しの上の実 LLM の C11 new の再試行（2026-12-11 05:37Z〜05:52Z、raw `real-llm-pivot-stopped-20261211T0537Z`、試行 `eb0e3c7b6e54e246`）は
試行 1 だけで exit 3 になった。事実（file:line と試行の開始からの秒）は記録 [pivot-fix4/adr.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix4/adr.md) にある。要点:
(1) v2 の書き手は root の子の文書 task の worker の run（314〜710 秒の 5 回、同じ task）で、`strategy-approve-v2` は 5 回とも `strategy_approval_check` ではねられた
（`rejected`〜`rejected-5`、344.8〜825.3 秒）。1〜3 回目の理由は serde の文だけで path が空（`strategy/mod.rs:719-728`）。理由は人の受信箱の決定の問いに出て、
書き手には決定が閉じられた後の次の run の前置きの答えの節でしか届かない。まとめの決定は `needed_before: self` で文書 task を止めるので、書き直しの run は
誰かが決定を閉じたときだけ起きた（代役は答えない。CoS が閉じたと推定、未確認）。(2) 4・5 回目の `strategy_idempotency_conflict` は、同じ task が先に出した
型に合わない v2.json の `ArtifactProduced` が key を占めたため（`strategy_approval.rs:125` は型を問わず全件を数える）。(3) phase の blocked は親の途中評価の
escalate（`pc/checkpoint/act`、問い `checkpoint:01M9HTD0ZYTH9MZYQJ33T6K0N0`）で、v2 の拒否とは別の経路。(4) end（848.7 秒）の後 864 秒に dispatcher が
worker の run を起こした（mode off は controller だけを止める）。drain は CoS の `chat_runs` しか待たず（`pilot_drain.py:45-61`）、daemon の停止で run が
切られて usage に `cost_usd` が無く、`usd_missing:1` で試行 2 が流れなかった。

### D1 書き手が出す前の検査: `celerisctl strategy check <path>`
- 新しい sub-command `celerisctl strategy check <path> [--task <id>]`。文書の file を読み、DB を読み取り専用で開き（先例 `celerisctl curation validate`:
  `crates/celerisctl/src/commands/curation.rs`）、dispatcher と同じ文脈の組み立てと `task_core::strategy::validate_document` で検査する。違反が無ければ exit 0、
  あれば D2 の形の違反を 1 行ずつ出して exit 1。`--json` で機械向けの配列。
- **2 つ目の実装を作らない。** 文脈の組み立て（案件・request の sha256・Roadmap の版・`key_sha256s`・人の承認の最大の版・鎖・参照）は
  `task_ops::project_snapshot::strategy_approval` の `violations` から「name・sha256・bytes・task を受け取って違反を返す」関数に切り出し、dispatcher の
  `strategy_approval_check` と CLI の両方がそれを呼ぶ。CLI では成果物がまだ記録されていないので、`ArtifactFacts` は file の sha256 と run の
  環境変数 `CELERIS_RUN_ID`（無ければ `--run`）で作り、`key_sha256s` は D3 の関数で同じ task の記録から作る。task は `--task`、無ければ run の環境変数の task。
- skill `cos-operator` の版 11 は、v2 の文書 task の objective と、文書を書く手順に「`result.json` に `strategy-approve-v<n>` を書く前に
  `celerisctl strategy check <file>` が exit 0 になるまで直す」を書く（D6）。CoS が文書 task を起票するとき、objective にこの 1 行を写す。

### D2 拒否の理由に欄の path・期待する型・正しい例を載せる
- `parse_document` の serde の誤り（`Rule::Shape`）は、path を空にせず欄の path（例 `candidates[0].rejected_by`、`evidence[2].kind`）にする。path は serde の
  誤りの位置から決める（`serde_path_to_error` 相当の読み。依存を足すなら leaf fix-detail が記録に理由を書く）。detail に、期待する型と正しい例を足す
  （例 `期待: 証拠 id の文字列の並び。例 "rejected_by": ["ev-root-write-size-refute"]`）。例は `StrategyDocument` の欄ごとの表 1 つ（`strategy/mod.rs` の中）から引き、
  表に無い欄は期待する型だけを書く。必須の欄の欠け（`Rule::Required`）にも期待する型と例を足す。
- 理由の文の形 `<code> <path>: <detail>`（`strategy_approval.rs:66-74`）は変えない。D1 の CLI・dispatcher の拒否・CoS の gate はどれも同じ `Violation` を出すので、
  直すのは `strategy/mod.rs` の 1 か所。

### D3 型に合わない文書は記録として数えず、idempotency の key を占めない
- 「記録」= 同じ task の同じ name の `ArtifactProduced` のうち、byte 列が `celeris.strategy/1` の型に合う（`parse_document` が `StrategyDocument` を返す）もの。
  新しい関数（例 `task_core::strategy::record_sha256s(produced, read_bytes)`）が、`ArtifactProduced` の並びと byte 列の読み手を受け取り、型に合うものの
  sha256 だけを返す。byte 列が読めない成果物は今どおり数える（読めないことを「型に合わない」とみなさない。fail closed）。
- `key_sha256s` を作る全ての読み手がこの関数を使う: task-ops `project_snapshot/strategy_approval.rs`（`:125`）、task-api `cos/strategy_gate.rs`（`:190`）、
  task-dispatch `cos_context/discussion_files.rs`（`:315`、chat の workspace の file の sha256 の並びに同じ判定を掛ける）。task-api `publish.rs`（`:186`）は
  publish の manifest の key で、型は manifest の型（`publish::validate_manifest` の parse）になる。leaf fix-key は同じ関数を「型の判定を引数に取る」形で
  両方に使うか、manifest は別の型の判定を渡すかを決め、記録に書く（意味の違うものを 1 つにまとめない: 汎用規約 8）。
- 型に合う文書どうしで sha256 が違えば今までどおり `strategy_idempotency_conflict`。型に合わないが意味の検査（actor・idempotency_key の形など）に落ちた文書は
  型に合うので key を占める。書き手は D1 で意味の検査まで通してから出す。
- key を占める記録（fix-key で変えた）: pivot-fix4 の前（pivot-fix3 の直しの後）の task-ops `project_snapshot/strategy_approval.rs` は、同じ task の
  同じ name の `ArtifactProduced` の sha256 を全て key に入れ、決定からは人が承認した承認の要求（`strategy::human_approval` が `Ok`。answered で
  最後の回答が人の承認）の sha256 だけを足していた。今の `document_violations`（`strategy_document_violations` が呼ぶ）は、記録を
  `strategy::record_sha256s` で絞り、同じ案件・同じ `strategy_id`・同じ版の承認の要求の決定（`strategy::approval_request`。key が
  `strategy-approve-v<n>` で、問いが文書の name と sha256 を 1 回ずつ書く決定）の sha256 を、開いた・答えたを問わず足す。`human_approval` は
  `latest_approved`（人が承認した最大の版）にだけ使う。key の違うまとめの決定（`rejected`〜）は足さない。理由: 同じ path の書き直しで
  人に出した版の記録は数えなくなる（次の点）ので、人に出した版は承認の要求の決定が key を占め続ける。task-api `cos/strategy_gate.rs` は
  記録を同じ `record_sha256s` で絞るが、決定からは今も人が承認した版（`human_approvals`）の sha256 だけを足す。
- 同じ path の書き直し: `strategy::counts_record` は、記録の file の今の byte 列の sha256 がその記録の sha256 と違う記録（同じ path を別の内容に
  書き直したため書き換わった記録）を数えない。byte 列の sha256 が記録と同じで `parse_document` が文書を返す記録は数え、型に合わない記録は
  数えず、file が読めない記録は数える（fail closed）。`record_sha256s` は `counts_record` が数える記録の sha256 だけを返す。このため型に合わない
  v2 を同じ path の正しい v2 に書き直すと、先の記録は型の判定の前に書き換わった記録として数えられず、key を占めない。
- 同じ版の記録を数える 5 つ目の読み手 `task_core::strategy_critic::critic_subjects`（Critic の対象と衝突の印。task-dispatch `review/critic.rs` の暗黙の条件
  `strategy_critic` と、task-api `cos/strategy_gate.rs` の「Critic の対象の版か」の判定が使う）も同じ判定で記録を数える（leaf fix-critic で追加）。判定は
  1 件ずつの `task_core::strategy::counts_record(record, bytes)` に置き、`record_sha256s` と `critic_subjects` の両方がそれを呼ぶ。byte 列の読み手は呼び出し側が
  渡す（task-dispatch は `review::critic::subjects_in` が Critic の文書を読む task の workspace から、task-api は `files::artifact_bytes`）。依存の向きは
  `strategy_critic` → `strategy` だけ。型に合わない v2 の後に同じ path を正しい v2 に書き直した文書 task は、`strategy_critic` が衝突（has two sha256）で落ちない。
  型に合う 2 つの記録が読めて sha256 が違えば今どおり衝突する。同じ版の sha256 を比べるが衝突を立てない読み手（task-ops `project_snapshot.rs` の文書の事実・
  task-core `parent_checkpoint.rs`・task-ops `project_snapshot/strategy_series.rs` を通る `project_overview.rs`）は揃えない（理由は記録 pivot-fix4/fix-critic.md）。

### D4 正しい v2 が出たら、開いた rejected に答えなくても strategy-approve-v2 に進む
- code で選んだ仕組み: **戦略の文書の検査（`strategy_approval_check` の `verify` の `Err`）だけで受け付けなかった `strategy-approve-v<n>` の要求は、
  まとめの決定 `rejected` にせず、書き手（同じ task の次の run）に返す。** `prepare_worker_decisions_verified` は、`verify` で落ちた要求を
  `rejected`（人に出す）と分けて batch の別の並び `returned` に入れる。返した要求の atomic の run は、D8 の `run_settlement::settle_task_run_decisions` が
  task の `max_retries` で数えて retry（`ready`）にし、使い切れば人に質問する。決定の行を作らないので `decision_self_hold` は止めない。leaf（WU）の run は D7 で
  WU の retry にする。理由は今どおり進行の 1 行（`tree_units.rs` の `worker_decisions`）に書き、run の outcome の文に足す。決定の状態・event の種類は足さない。
- 返されたかは `celerisctl strategy check` の exit 1 で知る。次の run の前置きに前の run の理由を載せる節は作らない。理由: 返した理由は run の進行の 1 行と
  outcome の文に残り、`celerisctl strategy check` は dispatcher の承認の要求の検査と同じ関数（`strategy_document_violations`）で同じ違反を今の DB と file から
  出す。前置きに写すと同じ理由の置き場が 2 つになり、写す経路も要る（正本を 2 つにしない）。書き手は D1 と skill の手順で、承認の要求を出す前に
  check を exit 0 まで通すので、前の run の理由を読まなくても同じ版を直せる。
- 形の誤り（key・`needed_before`・配列でない欄）や他の key の要求の拒否は今どおり `rejected`（`needed_before: self`）で人に出す（ADR 2026-11-18-rejected-worker-decisions-reach-human）。
- 書き直しの回数は task の `max_retries` で止まる: atomic の run は D8 のとおり、木の節点か否かに依らず返しを task の retry（`attempts`）で数え、
  使い切れば `WorkerQuestion` で人に聞く。leaf の run は D7 の WU の retry の上限（task の `max_retries`）で、使い切れば既存の WU の失敗の扱いになる。
  D1 の CLI で書き手は出す前に通せるので、返しが続くのは書き手が検査を使わないときだけ。
- 試行の時点で既に開いている `rejected`（D4 の前の code が作った行）には触れない。代役の答える範囲は広げない（driver の `note_rejected` は今どおり答えない）。
- この変更は high risk の path class `worker-finish`（`crates/task-dispatch/src/dispatcher/worker_finish.rs`）に触れる。不変条件 `completion-not-self-reported`
  （返した run は done にならず review にも進まない）と `budget-unknown-cost-stops`（run の数え方は変えない）を保つ。final review で設計の判定を受ける。
  leaf（WU）の run の守り方は D7、atomic の run の上限と path ごとの守り方（`run_settlement` の `lease`・`budget` の class を含む）は D8。

### D5 試行の end の後に新しい run を起こさず、end の時点で走る run を drain で待つ
- driver は `finish` の直後（`after_end` の最初の操作、wake の前）に既存の `POST /api/v1/projects/{id}/pause`（`crates/task-api/src/lifecycle.rs:216`）を人の token で呼び、
  op `pause_after_end`（status）を書く。案件の task は dispatch されなくなり、走っている run は終わるまで走る（`crates/task-ops/src/lifecycle.rs:11`）。
  人の token で 403・409 になるなら leaf fix-end は plan_issue を返す。
- 案件の停止は reviewer の run も止める（repair-2 で追加。最終レビューの指摘）。pause が止めるのは `ready_tasks` と並列 WU の 2 本目以降
  （`halted_by_pause`）だけで、end の時点で走る worker の run が drain の間に `WorkerDone` で終わると、`spawn_review`（worker 完了の経路と
  次 tick の `recover_reviews`）が end の後に reviewer の run を起こしていた。`spawn_review`（`crates/task-dispatch/src/dispatcher/review_spawn.rs`）は
  `halted_by_pause`（`ready_tasks` と同じ判定）が真の間 `Ok(false)` で見送り、task は reviewing のまま残る。再開の後の tick の `recover_reviews` が
  同じ review を起こす（review を失わない）。試験 `strategy_rewrite_end_paused_project_spawns_no_review_until_resumed`。
- 案件の CoS の chat run は案件の停止で止めない（停止中の案件について人が CoS と話せる必要がある。chat の queue の停止は走る run を切る `stop` だけで、
  usage を欠く）。driver は end の後に CoS の thread に message を書かず、drain は走る chat run の終わりを待ち、op `runs_after_end` は end の後に
  始まった chat run を `chat_runs` に写す。`chat_runs` が 0 でない試行は運用者が人に返す（runbook『pivot の再試行』の流した後に見るもの）。
- drain（`driver.drain_cos` → `pilot_drain.drain`）が待つ物に、案件の task の `runs` の行（`finished_at` の無い行、または `usage_json` の無い終わった行。
  setup の task は除く。`in_flight`・`collect_usage` と同じ範囲）を足す。期限は今の共有の期限（ADR 2026-11-07-pilot-drain-shared-deadline）。
  期限を過ぎて残る run は今どおり `timed_out` に書く。
- `after_end` の wake の検査（`wake_after_end`・`after_off`）は pause の後もそのまま流す（root の起票は pause でも数えられる）。
- `collect_usage` と `pilot_gate.py` の数え方は変えない。stub の手順で end の後の run が 0、`usd_missing` が 0 になることを示す。

### D6 試験の接頭辞・skill の版・runbook
| 接頭辞 | 守る不変条件 | 既存の試験で検出できない理由 |
|---|---|---|
| `strategy_rewrite_detail_` | D1・D2: `rejected_by` を文字列で書いた v2 に、CLI と dispatcher の拒否が同じ違反を出し、path `candidates[<i>].rejected_by`・期待する型・正しい例を含む。正しい文書で CLI が exit 0 | 既存の試験は rule の集合だけを見て path と detail の文を見ない。CLI が無い |
| `strategy_rewrite_key_` | D3: 型に合わない v2 の `ArtifactProduced` の後に同じ版の正しい v2 を出しても `strategy_idempotency_conflict` にならない。型に合う 2 つの sha256 違いは今どおり衝突。4 つの読み手が同じ関数を使い、Critic の対象（`strategy_rewrite_key_critic`）も同じ判定で数える | 既存の衝突の試験（`strategy/tests.rs:414-423`）は文脈の `key_sha256s` を手で作り、store からの導出を見ない |
| `strategy_rewrite_approve_` | D4・D7: 文書の検査で落ちた承認の要求は `rejected` の決定を作らない。atomic の run（D8、`strategy_rewrite_approve_atomic_`）は木の節点か否かに依らず task の `max_retries` まで retry（`attempts` +1、`ready`）にし、使い切れば `WorkerQuestion` で人に聞き、`retryable: false` は `failed` のまま。leaf（WU）の run（`strategy_rewrite_approve_leaf_`）は check が通っても WU を done にせず、WU の retry（`retries` +1）にし、木は最終レビューに進まない。次の run の正しい v2 で `strategy-approve-v2` の決定が開く（leaf は `blocked(decision)`） | 既存の試験は拒否がまとめの決定になること（ADR 2026-11-18）だけを見る。D4 の試験は atomic の run だけで、leaf の経路を通さなかった。atomic の試験は木の子 task で `ready` に戻ることだけを見て、回数・上限・木の節点でない task を見なかった（D8） |
| `strategy_rewrite_prompt_` | leaf fix-prompt: worker の前置きの決定の要求の節が、文書の検査で返った承認の要求の扱い（決定にならず、書き手が同じ版を書き直す）と、出す前の `celerisctl strategy check` を書く | 前置きの決定の要求の節の既存の試験は、決定の要求の書き方だけを見て、戦略の文書の検査に触れない |
| `strategy_rewrite_end_` | D5: end の後に pause が呼ばれ、新しい run が起きない。end の時点で走る task の run を drain が待つ | `test_pilot_drain.py` は chat run だけを入れる |

- skill `cos-operator` の版 10 → 11（`SKILL.md` の `metadata.version`、`SOURCE.md` に 1 行）。`strategy-review.md` の次の版の依頼の節に、文書 task の objective へ
  `celerisctl strategy check` の 1 行を写すこと、拒否の code ごとの表に `strategy_invalid`（D2 の path を読んで直す）と D4 の「返った理由を読んで同じ版を書き直す」を書く。
- runbook『pivot の再試行』の止める条件（op `rejected_unanswered` が出たら Ctrl-C）は、D4 の後は文書の検査の拒否では `rejected` が出ないので当たらなくなる。
  closeout は、止める条件を「形の誤りの `rejected`（D4 の対象外）が出たとき」に絞り、理由（D4）を書く。end の後の run は D5 で起きないので、drain の
  `timed_out` が 0 でない試行だけを人に返す条件を足すかを closeout が決める。
- 変えないもの: C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・goal-loop-eval・評価器の prompt・rubric・`approval-item5.json`、代役の答える規則、
  controller の規則、新しい決定の状態・event の種類・config 欄・DB の migration。記録は `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix4/<leaf>.md`、
  commit の件名は『pivot-fix4 <leaf>: 』で始める。
- 本番への影響（release の昇格の後）: 戦略の文書の検査で落ちた worker の承認の要求は人の受信箱の `rejected` にならず、書き手の task の次の run に返る。
  拒否の理由の文が長くなる（path・期待する型・例）。`celerisctl strategy check` が使える。本番の DB・config には書かない。人の確認の手順は記録 pivot-fix4.md の
  『本番への移行』に closeout が書く。

### D7 leaf（WU）の run が返した承認の要求
- final review（設計の判定 `worker-finish`）の指摘: D4 は共有の `task_core::decision::prepare_worker_decisions_verified` の契約を変え、文書の検査で落ちた
  `strategy-approve-v<n>` を `returned` に入れた。`returned` を読むのは atomic の経路（当時の `hold_or_return`。D8 で消した）だけで、leaf の経路は捨てた。leaf の run が型に合わない
  文書で承認を求めると、決定にも書き手への返しにもならず、WU の check が通れば leaf は done になり、木は最終レビューに進みえた。文書 task は execution を
  指定せず起票されるので、WU に分かれるかは planner が決め、この経路に到達しうる。
- `Dispatcher::worker_decisions`（`tree_units.rs`）は出力の引数を持たず、返した要求を戻り値の `WorkerDecisions.returned` に入れる。atomic（D8 の `run_settlement::settle_task_run_decisions`。`worker_finish.rs` が値を渡す）と
  leaf（`worker_finish.rs` の WU の決着）の 2 つの呼び出し元がこの欄を読む。
- leaf の順序は `needed_before: self` の決定の止めと同じ: WU の check が先に流れ、`decisions` は check の後の決着の中で 1 回だけ読む（check の前に決定を読む
  分岐は足さない）。self の止めも auto-leaf の上限の止めも無く `returned` があれば、`run_settlement::return_to_writer`（`run_settlement/work_unit.rs`）が
  WU を done にする決着（`completed`。依存先を ready にする決着と `plan_complete` を含む）を、既存の `execution_scheduler::failed`（`retryable = true`。
  `RunEnd::Failed{retryable: true}` と同じ数えと task の `max_retries`）に置き換える。余地があれば WU は `ready`（`retries` +1）で task は
  `Continue{work_unit_retry}`、同じ WU の次の run が書き直す。使い切れば WU は `failed`（依存先は `blocked(dependency_failed)`）で、既存の WU の失敗の扱い
  （自動 replan か人への確認。integration repair の WU は打ち切り）に乗る。
- 他の決着（continue・retry・failed・limit・plan_issue・cluster_jobs ほか）は変えず、outcome の文の末尾に返した理由を足す。理由の文は
  `task_core::decision::returned_outcome`（`RETURNED_PREFIX` と理由）で、atomic の `settle_task_run_decisions`（D8）と同じ関数を使う。決定の行と `blocked(decision)` は
  作らない。self の決定・auto-leaf の上限の決定があれば、今どおり止めが勝つ。
- 不変条件の守り方:
  - `completion-not-self-reported`: 返した leaf の run は WU を done にせず、依存先を ready にせず、`plan_complete` を立てない。task は統合にも最終レビュー
    にも進まない。leaf が done になるのは、正しい文書の承認の要求が決定として開き、人の答えの後の run の check が通ったときだけ。
  - `lease-single-holder`: 置き換えた行は `running` を離れるので、`execution_scheduler::failed` の行の更新が WU の lease を外す。行は今どおり同じ transaction
    の WU の更新で書き、次の run は dispatch で lease を取り直す。1 本目の run の lease は WU の行に残らない。
  - `budget-unknown-cost-stops`: run の usage・予算・quota の数え方は変えない（`finish_worker_result_with` の usage の経路に触れない）。書き直しの run の数は
    既存の `max_retries` が止め、使い切れば既存の失敗の扱いに乗るので、返しで run が際限なく起きることはない。
- 試験: `strategy_rewrite_approve_leaf_returned_request_retries_the_unit_then_valid_v2_holds_it`（`dispatcher/tests/strategy_rewrite_approve_leaf.rs`。checks の
  ある leaf の 1 本目の run が `rejected_by` を文字列で書いた v2 で承認を求めると、check が通っても WU は retry で `retries` 1、決定の行 0、木は最終レビューに
  進まない。同じ WU の 2 本目の run だけが起き、正しい v2 で `strategy-approve-v2` が開いて leaf は `blocked(decision)`。直す前は leaf が `completed` で
  統合も done になって落ちた）、`strategy_rewrite_approve_leaf_settlement_replaces_only_the_completion`（`run_settlement/work_unit/tests.rs`。使い切り・
  依存先・`plan_complete`・integration repair・他の決着・auto-leaf・空の `returned`）。記録は
  [pivot-fix4/fix-leaf.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix4/fix-leaf.md)。

### D8 atomic の run が返した承認の要求の上限
- 原因（final review の設計の判定 `worker-finish`・`lease`・`budget` の不合格）: D4 の atomic の返し（`task_core::decision::return_to_writer`。
  呼ぶのは `dispatcher/tree_units.rs` の `hold_or_return`）は、`WorkerDone` と `WorkerError{..}` を `Continue{advance}` に置き換えて task を ready に
  戻していた。`advance` は transition で `attempts` を増やさず、`task_ops::derive::consecutive_continuations` にも数えられない（数えるのは
  `continue` だけ）。`continuation_hard_limit` と進捗なしの判定は `settle_task_run`（`run_settlement/task_run.rs`）の中だけにあり、checkpoint を残す
  終わり方（yield・予算切れ）でしか通らない。`tree_limit_hold_for` は木の節点でない task では `false` を返す。一方で `accepts_worker_decisions` は
  計画の無い Execute の非対話の task（木の節点でない top-level の atomic task）も決定の受け付けに入れる。このため、木の節点でない atomic の
  文書 task では、書き手が文書の検査に落ちる承認の要求を出し続けると、人の判断も回数の上限も無く run が起き続けた（止めるのは任意の
  `max_tokens` か案件の USD 上限だけ）。`retryable: false` の失敗も `Continue{advance}` に置き換わり、`max_retries` を数えずに再 dispatch された。
  置き換えの判断が run の終わりの判断の owner（`run_settlement`。owner 地図の「run の終わりの判断」の行）の外の task-core にあったことも原因。
- 決めた仕組み: atomic の返しの判断を `run_settlement::task_run` の `pub(crate) fn settle_task_run_decisions` に移す。`hold_or_return`
  （`tree_units.rs`）と `task_core::decision::return_to_writer` は消す。`run_settlement` は `dispatcher` module を使わないので、worker 完了の経路
  （`worker_finish.rs`）が `WorkerDecisions` から値（`needed_before: self` の止めの有無と件数・`returned`）を取り出し、task の `attempts` と
  `budget.max_retries`、trigger と outcome の文と一緒に渡す。判断の順:
  1. `needed_before: self` の決定があれば、今どおり `hold_task_for_worker_decisions` の止めが勝つ（返しより先）。
  2. self の止めが無く `returned` があり、trigger が `WorkerDone` なら、`task.attempts + 1 <= task.budget.max_retries` のとき
     `WorkerError{retryable: true}` にする。transition の既存の retry（`attempts` +1、`ready`）で、同じ task の次の run が同じ版を書き直す。
     条件は transition の `WorkerError` の判定（`attempts + 1 <= max_retries` なら `ready`）と同じ式なので、置き換えた run が `failed` に落ちることはない。
  3. 2 の条件で `max_retries` を使い切っていれば `WorkerQuestion` にして人に聞く。問いの文は `execution_scheduler` の質問の関数
     （`no_progress_question`・`continuation_cap_question` の並び。名は `returned_cap_question`）が作り、`question: ` で始め、返した回数として
     task の `attempts`（返しの run はそれぞれ 1 つ使う。他の retryable の失敗も同じ数えに入る）、`max_retries`、返した理由、書き手が出す前に
     `celerisctl strategy check <file>` を exit 0 まで通すことを書く。transition は `running → blocked`（`attempts` は変えない）。人が答えると
     `Answer` で `ready` に戻る（`attempts` は戻らない）。次の run がまた返されれば再び質問になるので、使い切った後は書き直し 1 回ごとに人の答えが要る。
  4. `WorkerError{retryable: true}`・`WorkerError{retryable: false}` とその他の trigger（`WorkerQuestion`・`Continue{..}`・`ClusterJobWait` ほか）は
     置き換えず、outcome の文の末尾に返した理由（`task_core::decision::returned_outcome`）を足すだけ。`retryable: false` は transition のとおり
     `failed`、`retryable: true` は transition のとおり `max_retries` で数える。
  5. `returned` が空なら trigger と outcome の文を変えない。
  判断は木の節点か否かに依らない。木の節点の atomic の run では `tree_limit_hold_for`（run を起こす前）も今どおり掛かり、先に当たった方が止める。
  `settle_task_run_decisions` の後の置き換え（`questions_of_run` の部またぎの質問、`stop_at_token_budget` の token 予算切れ）は今どおり後に流れて勝つ。
  決定の行・状態・event の種類・config 欄・migration は足さない。leaf（WU）の返し（D7 の `run_settlement::return_to_writer`、`work_unit.rs`）は変えない。
- 選ばなかった案:
  - `Continue{continue}` に置き換えて `continuation_hard_limit` で数える: `continue` は checkpoint の続きとして数えられ、次の run の
    `build_continuation_context`（`worker_finish.rs`）が前の checkpoint を「続き」として前置きに見せる。返した run は checkpoint を残さない
    （done の run）ので、古い checkpoint が続きに見え、書き手が終えた版の作業を続けてしまう。`continue` の窓が返しと yield を混ぜて数える点も合わない。
  - 使い切りで `WorkerError{retryable: false}`（`failed`）にする: 人に聞かずに task を終わらせる。文書は書き直せば通る見込みがあり、続けるか止めるかは
    人が決める（上限を使い切った WU の失敗で task を黙って failed にしない、ADR-0079 付記 R6-1 D3 と同じ考え）。
  - 返しをやめて `rejected` の決定（`needed_before: self`）に戻す: task の受け入れ条件 4（正しい v2 は開いた `rejected` に答えなくても
    `strategy-approve-v2` に進む）に反する。上限の前の書き直しは人を待たない。
- 不変条件の守り方（path ごと）:
  - `crates/task-dispatch/src/dispatcher/worker_finish.rs`（`worker-finish`）: atomic の経路は `hold_or_return` の代わりに
    `settle_task_run_decisions` を同じ位置（`settle_task_run` の後、`questions_of_run` の前）で 1 回呼ぶ。leaf の経路（D7）は変えない。
    `completion-not-self-reported`: 返した `WorkerDone` は `reviewing` に進まず、retry（`ready`）か質問（`blocked`）になる。task が done になるのは、
    正しい文書の承認の要求が決定として開き、人の答えの後の run が reviewer か決定的な検査を通ったときだけ。`lease-single-holder`: 置き換えは
    trigger と outcome の文だけで、適用は今どおり同じ `apply_transition_with_events` の 1 transaction。`ready` も `blocked` も `running` を離れる
    既存の遷移で lease を外し、次の run は dispatch で lease を取り直す。読む `attempts` は lease を持つこの run が始めた task の行の値で、
    `running` の間に他の経路は `attempts` を変えないので、transition が読む値と同じになる。`budget-unknown-cost-stops`: usage・quota・予算の
    経路（`finish_worker_result_with` の usage の記録、`dispatch_admission` の USD の上限と費用不明の止め、`stop_at_token_budget`）に触れない。
    返しの run の数は `max_retries` が止め、使い切れば人に聞くので、返しで run が際限なく起きることはない。
  - `crates/task-dispatch/src/run_settlement.rs`（`lease`・`budget`）: `task_run` の再公開に `settle_task_run_decisions` を足すだけ（D7 で
    `work_unit::return_to_writer` の再公開を足した）。状態・lease・usage に触れない純粋関数の並びのまま。
  - `crates/task-dispatch/src/run_settlement/task_run.rs`（`lease`・`budget`）: `settle_task_run_decisions` は入力の値だけを読む純粋関数で、
    store・event・lease・usage に触れない。`completion-not-self-reported` は 2・3（`WorkerDone` を retry か質問に置き換える）で守り、
    `budget-unknown-cost-stops` は 2 の条件（transition と同じ `max_retries` の式）と 3 の質問で run の数を有限にして守る。`lease-single-holder` は
    lease を扱わず、遷移を呼び元の transaction に任せる。
  - `crates/task-dispatch/src/run_settlement/work_unit.rs`（`lease`・`budget`。D7 の leaf の返し）: `return_to_writer` は WU を done にする
    決着（`completed`・`plan_complete`）だけを `execution_scheduler::failed`（`retryable = true`）に置き換える。`completion-not-self-reported`:
    返した leaf は WU を done にせず、依存先を ready にせず、`plan_complete` を立てない。`lease-single-holder`: 置き換えた WU の行は `running` を
    離れ、`execution_scheduler::failed` の行の更新が WU の lease を外す（行は同じ transaction の WU の更新で書く）。`budget-unknown-cost-stops`:
    WU の `retries` を task の `max_retries` で数え、使い切れば WU は `failed` で既存の WU の失敗の扱い（自動 replan か人への確認、integration
    repair の WU は打ち切り）に乗る。usage の経路には触れない。
  - `crates/task-dispatch/src/run_settlement/work_unit/tests.rs`（`lease`・`budget`。D7 の試験）: 試験だけで実行時の挙動を持たない。
    `strategy_rewrite_approve_leaf_settlement_replaces_only_the_completion` が、置き換えは `completed`・`plan_complete` だけ、使い切りは `failed` と
    既存の失敗の扱い、他の決着は理由を足すだけ、self と auto-leaf の止めが勝つ、を確かめる（上の 3 つの不変条件の WU の側の確かめ）。
- 試験（接頭辞 `strategy_rewrite_approve_atomic_`。D6 の表の `strategy_rewrite_approve_` の行に入る）: 守る不変条件は「木の節点でない atomic の
  task で、返した承認の要求は `max_retries` まで retry（`attempts` +1、`ready`）になり、使い切れば `WorkerQuestion` で `blocked` になって run が
  止まる。`retryable: false` は `failed` のまま。self の止めが勝つ」。既存の試験で検出できない理由: D4 の試験
  （`strategy_rewrite_approve_valid_rewrite_reaches_human_without_answering_rejected`）と stub の文書 task はどちらも木の子 task で、`ready` に
  戻ることだけを見て、回数も上限も `retryable: false` も見ない。試験の置き場は `run_settlement/task_run/tests.rs`（純粋関数の表）と
  `dispatcher/tests/strategy_rewrite_approve.rs`（木の節点でない top-level の atomic task の dispatcher の試験）で、名は leaf fix-atomic が決めて記録に書く。
- 記録は [pivot-fix4/adr-atomic.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix4/adr-atomic.md)。code は leaf fix-atomic、skill の版 13 は
  leaf fix-skill3 が直す。

## 付記 2026-12-12（pivot-fix5）: reviewer の run の終端の usage を写す口を 1 つにする、停止中の案件の CoS thread は人の発言からだけ chat run を起こす

pivot-fix4 の直しの上の実 LLM の C11 new の再試行（2026-12-12 11:21:49Z〜11:49:10Z、raw `real-llm-pivot-stopped-20261212T1149Z`）は exit 3（`stopped_by=usd_missing`）で止まった。
経路と再現の試験は記録 [pivot-fix5/repro-usage.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix5/repro-usage.md)・
[pivot-fix5/repro-chat.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix5/repro-chat.md) にある。要点:
(1) 試行 2 の invocations[16]（603 秒、usage null）と [17]（605 秒、0.3855126 USD）は、失敗した root の**親の途中評価**の reviewer run の試行 1・2 である
（`review::parent_evaluation::launch_all` → `start_side_review` → `on_side_review_finished`）。閉じるときの usage は `health_review/design_gate.rs` の
`run_end_of` から取り、`run_end_of` は `Terminal::Error`・`Terminal::Question` の usage を捨て、`Err(AdapterError)` に `None` を返す。
この経路は [ADR 2026-12-09-unlaunched-reviewer-run-usage](2026-12-09-unlaunched-reviewer-run-usage.md) の D1（`on_review_finished` の枝）を通らない。
(2) 試行 1 の end（853.3 秒）の 81 秒後に始まった案件の CoS の chat run は、人の発言ではなく daemon が積んだ入力（root の完了のまとめか受信箱の件の一次対応。
試行の DB が消えたので 1 つには決められない）から起きた。chat run を起こす claim の口はどれも案件の停止（`ProjectStatus::Paused`）を見ず、
停止の前に積まれた入力も thread が空いた後に claim される。

### D1 reviewer・planner の run の終端の usage
- **写し方を 1 か所にする。** 終端（`task_worker::Terminal`）が運ぶ usage を返す処理を、終端の型の owner の `crates/task-worker/src/adapter.rs` の
  `Terminal` の method 1 つにまとめる（全 variant の `usage` 欄を返す。名は leaf fix-usage が既存の名と重ならないように決める）。今は同じ match が
  4 か所にある: `run_settlement.rs` の `settle_terminal`（worker の run。ADR 2026-10-20-mlsys-main2-fixes D5「失敗までに観測できた usage を残す」）、
  `design_gate.rs` の `run_end_of`（side review と planner の run。Error・Question で捨てる）、`review.rs` の `run_reviewer_inner`（final review。
  Question の枝で捨てる）、`dispatcher/cos_chat/rollover.rs` の `outcome_usage`（chat run）。task-worker `claude_code.rs` の `terminal_usage_slot`
  （欄の可変参照）も同じ match で、method の側に移して adapter と dispatcher が同じ match を使う。4 か所の呼び出し元は method を呼び、
  variant ごとの usage の受け渡しを消す。`run_end_of` は終わり方（`RunEnd`）と outcome の文を今どおり variant ごとに決め、usage だけを method から取る。
- この結果、親の途中評価・設計 review（`SideReviewKind::{ParentEvaluation, Design}`）・planner の run（`dispatcher/planner_flow.rs`）は、
  `Terminal::Error`・`Terminal::Question` で終わっても adapter が観測した usage で `WorkerFinished.usage` と `runs` の行を閉じる。
  `on_side_review_finished`・`on_review_finished`・`planner_flow` に特例を足さない。adapter が usage を返さなかった終端（`Done` を含む）は今どおり `None`。
- **`Err(AdapterError)` は `AdapterError::Spawn` だけを費用 0 にする。** `run_end_of` は `Err(AdapterError::Spawn(_))` に
  ADR 2026-12-09 の D1 と同じ既知の usage（`input_tokens`・`output_tokens`・`cache_read_tokens`・`cache_creation_tokens` が `Some(0)`、
  `cost_usd` が `Some(0.0)`、他の欄は `None`）を返す。判定は `AdapterError` の method 1 つ（`adapter.rs`）に置く。値は `task_core::Usage` の
  構築の関数 1 つに置き、`review_verdict.rs` の D1 の枝（今は struct を直接書く）も同じ関数を使う（名は fix-usage が決める）。
  - `Spawn` を起動の前と決められる理由（code で確かめた。`Spawn` は `From` を持たず `?` では作られない）: 作るのは
    `task-worker/src/subprocess.rs` の `spawn_after_notice` の `command.spawn()` の失敗（process が始まっていない）、
    `task-dispatch/src/dispatcher/workspaces.rs` の `workspace_error_to_adapter` の `Unreachable`（ssh・rsync の失敗。run の前の準備）、
    `task-worker/src/acp.rs` の `kill_and_classify`（ACP の Phase A = `initialize`・`session/new` の失敗のうち供給側に分類できないもの。prompt を送る前）の
    3 か所だけで、どれも LLM に prompt を送っていない。
  - 他の variant は `None` のまま費用不明で止める: `Io`・`Serde` は process の起動の後（出力の読み取りの途中）にも起きる。`Throttled`・`AuthFailed`・
    `Exhausted` は CLI が何 turn か回った後の供給側の失敗にも使われる（ACP の Phase A の分類でも作られるが、variant からは区別できない）。
    `Other` は「launch notice failed, worker not spawned」（起動の前）も含むが、起動の後の失敗にも使われ、文の中身で分ける判定は置かない。
  - 範囲: `Spawn` の費用 0 を当てるのは `run_end_of`（side review と planner の run）だけ。worker の run（`run_settlement::settle_adapter_failure`。
    `Spawn` は供給側の失敗として requeue）と final review の `run_reviewer_inner` の `Err` の経路は変えない（C11 で観測していない。worker の run の
    決着は `lease`・`budget` の class で、別の設計 review が要る）。どちらも今どおり `None` で費用不明に数え、止める側に倒れる。
- 不変条件 `budget-unknown-cost-stops`: 欠測を 0 にしない。0 にするのは「prompt を送っていない」ことが variant の条件で決まる `Spawn` だけで、
  ADR 2026-12-09 の D1 と同じ考え（起動の境界の手前で終わった run は費用が 0 と分かっている）。adapter が usage を返さない run、`Spawn` 以外の
  `Err`、単価の無い model の run は今どおり `usd_unknown_runs` に数える。`usage_on_day`・`project_run_usage_between`・`run_budget_cost`・
  `collect_usage`・`pilot_gate.py` の数え方は変えない。
- 触れる高 risk の path class: `review-gate`（`health_review/design_gate.rs`）。判定（`settle_design_review`・`parent_evaluation::settle`）と終わり方
  （`RunEnd`）は変えず usage だけを変えるので、`completion-not-self-reported`・`policy-change-needs-human`・`no-llm-in-dispatcher` に影響しない。
  `run_settlement.rs`（`lease`・`budget`）は usage の取り出しを method に置き換えるだけで、各 variant の値は今と同じ（純粋な置き換え）。
- ADR 2026-12-09 の D1 の枝・D2 の口（`close_cancelled_run`・`close_review_run`）は変えない。費用 0 の usage で閉じる run が D1 の枝の外
  （`run_end_of` の `Spawn`）にも増えるので、ADR 2026-12-09 に付記 2026-12-12（pivot-fix5）を書いた。

### D2 停止中の案件の CoS thread は人の発言からだけ chat run を起こす
- **仕組み: claim の口で止める。** 停止中（`projects.status = 'paused'`）の案件の CoS thread（`chat_threads.project_id` がその案件）では、
  人の発言でない入力を claim しない。入力は消さず、queue（`chat_messages.state = 'queued'`）と受信箱の件（`cos_inbox_items.state = 'pending'`）に
  残る。再開の後の最初の tick の claim が今の順で拾う。新しい列・状態・event・config 欄は足さない。保留は claim のたびに `projects.status` から
  導く（停止の正本は `projects.status` の 1 つ。thread の側に写さない）。
- 判定は task-core `chat` の helper 1 つ（thread の案件が paused か。名は leaf fix-chat が決める）に置き、次の 4 つの claim が claim と同じ
  transaction の中で呼ぶ（判定と claim の間に窓が無い）:
  1. `chat/run_store.rs` の `chat_run_claim_next`（queue の claim。`cos_chat/launch.rs` の `claim_queued` → `start_thread(ClaimSource::Queue)`）: 停止中は
     `queue_order` の順の候補のうち最初の人の発言を claim し、人の発言でない候補は queue に残す。人の発言が無ければ `None`。
     `queue_paused`（interrupt だけが通る）と人の確認待ち（`review_blocked`）の規則は今どおりで、選んだ候補に掛ける。
  2. `chat/triage.rs` の `cos_triage_claim`（受信箱の件の一次対応。`triage_launch` → `start_thread(ClaimSource::Triage)`）: 停止中は `None`。件は人の発言ではない。
  3. `chat/relay_rejudge.rs` の `cos_triage_relay_claim` と `chat/plan_rejudge.rs` の `cos_triage_plan_rejudge_claim`（`cos_chat/launch.rs` の
     `launch_rejudge` が claim の closure で呼ぶ）: 停止中は `None`。取り次ぎの message 自体は author を持つ人の発言なので 1 で claim され、
     停止中でも CoS が答える。取り次ぎに覆われた件・人が答えた計画の承認の再判断は daemon が起こす後続の処理なので、再開の後に回す。
  `launch_rejudge`・`claim_queued`・`triage_launch`（閾値を超えた `cos_chat` の launch の module）には行を足さない。候補の読み取り（relay の候補は
  tick ごとに scoped の受信箱を作る）で停止中の thread を先に外すかは fix-chat が決め、外すなら同じ helper を使う。`triage_launch` は claim が
  `None` の thread を `TriageSkip::RunInDb` と log に書く（停止の保留でも同じ文になる）。理由を分けるかは fix-chat が決めて記録に書く。
- **人の発言の見分け方: `chat_messages.metadata_json` の `author` があるか**（code で確かめた）。
  - author を書く口: task-api `chat/mod.rs` の `post_message`（`chat_message_post_as_also`。author は認証の結果の `Caller::actor()` で
    `human:<name>`・`operator:<name>`・`mcp:<client_id>`。CoS の principal は変更の要求を admin guard で拒まれ、ここに来ない）、`post_relay`
    （`chat_relay_post_also`。author は取り次いだ主体、`relay` つき）、task-core `discussion_exchange/store.rs` の受信（author は送り手）、
    `proposal_review.rs`（author は採否を書いた主体）。どれも人の言葉を API の認証つきで受けたもの。
  - author の無い入力: root の完了のまとめ（`cos_chat/root_done.rs` が `chat_message_post` で置く。**role は `user`**、`client_message_id` は `root-done:…`）、
    `cos-recover:` の続き（`cos_chat/control.rs` と `chat_run_takeover`。role `user`・interrupt）、role `system` の入力（controller の入力 `pc-input:…`
    の `chat_system_queue_once_tx`、daemon の依頼、一次対応の claim の message）。
  - role では分けられない: root の完了のまとめは role `user` である（既存の `chat_thread_has_queued_user` は role `user` を「人の発言」と数えるので、
    この判定には使わない）。`client_message_id` の接頭辞でも分けられない: 人の発言の id は client が選ぶ任意の文字列である。
  - `cos-recover:` の続き（daemon の再起動で起動しなかった run の入力の写し）は、`reply_to_id` を `cos-recover:` でない入力まで辿り、その入力の
    author で決める。author を続きに写す案は取らない（続きが `instructed_by` で引用できる「人が書いた message」になり、author の記録が 2 つになる）。
- repro-chat の経路の表の口ごと:

  | 口 | 停止中 | 理由 |
  |---|---|---|
  | root の完了のまとめ（`root_done.rs` → `claim_queued`） | 止める（1） | author の無い入力。積む処理（`root_done_advance` の `Queued`）は変えず、入力は queue に残る |
  | 受信箱の件の一次対応（`triage_ingest` → `triage_launch`） | 止める（2） | 件は pending に残る。保留の間も既存の安全網（`fallback.rs`、ADR 2026-11-11-cos-fallback-timing）が件の拾える時刻から `fallback_after_secs`（既定 1200 秒）で件を人に直接回す。件はどちらかで人か CoS に届く |
  | controller の CoS 入力（`pc-input:`、role `system`） | 止める（1） | 積む時の門（`effect_gate_open_tx`）は今どおり。停止の前に積まれた入力は再開の後に claim される |
  | 失敗した daemon の依頼の積み直し（`fallback.rs` の `retry_failed_summary_requests`）・安全網の後のまとめの依頼（`queue_summary_request`） | 対象外 | 積む先は統括の thread（`cos_general_thread_*`。`project_id` NULL）で、案件の thread ではない（repro-chat の「入る thread は未確認」を code で確かめた） |
  | 取り次ぎ・計画の承認の再判断（`launch_rejudge`） | 止める（3） | 取り次ぎの message 自体は 1 で claim される |
  | 枠待ち（`retry_slot_waits`）・route の再試行（`retry_routes`） | 止めない | 停止の前に claim 済みの run（`chat_runs` の行と `started_at` がある）。案件の停止は走る run を終わりまで走らせる（`task-ops/src/lifecycle.rs`）。止めると `max_wall_secs` で `SlotWaitExpired` の失敗として閉じるだけで、drain はその run を待つ。`runs_after_end` は `started_at`（claim の時刻）で比べるので end の後の run に数えない（試行 1 の run 18 がこの形） |
  | 人の発言（author あり） | 起こす（1） | 停止中の案件について人が CoS と話せる。保留中の人でない入力より先に claim される |

- 却下した案:
  - **chat の queue の stop・`queue_paused` を停止に連動させる**: stop は走る run を切り、usage が欠ける（付記 pivot-fix4 D5 の理由）。`queue_paused` は
    interrupt でない人の発言も止めるので、停止中に人が CoS と話せない。停止と再開のたびに thread の状態を書くと、停止の正本が 2 つになる。
  - **driver の `runs_after_end` から除く**: runbook『流した後に見るもの』の `chat_runs` が [] の条件を弱める。end の後に LLM の費用がかかることは変わらない。
  - **停止中の入力を捨てる**: root の完了のまとめ・受信箱の件を失う（件を失わない、に反する）。
  - **積む口だけで止める**: 停止の前に積まれた入力（試行 1 の run 19 の並び）が停止の後に claim される。積む口（root の完了のまとめ・受信箱の取り込み・
    controller・再判断）ごとに同じ判定を書くことになる（二重実装）。
  - **driver が end の後に入力を消す・待つ**: 製品の挙動は変わらず、本番の停止中の案件でも同じ run が起きる。
- **付記 pivot-fix4 D5 の置き換え**: D5 の「案件の CoS の chat run は案件の停止で止めない」を「停止中の案件の CoS thread は、人の発言（author のある入力）
  からだけ chat run を起こす。既に claim された run（走っている run・枠待ち・route の再試行）は止めない」に置き換える。D5 の他の行（driver の
  `pause_after_end`、drain が走る task の run と chat run を待つこと、op `runs_after_end`、`chat_runs` が 0 でない試行を人に返すこと）は変えない。
- **本番の挙動の変化**（この直しを含む release の昇格の後）: 人が案件を停止（GUI・`POST /api/v1/projects/{id}/pause`）している間、その案件の CoS thread では、
  root の完了のまとめ・受信箱の件の一次対応・controller の CoS 入力・取り次ぎと計画の承認の再判断の CoS の run が再開まで起きない。受信箱の件は
  `fallback_after_secs` を過ぎると今の安全網で人に直接回る（統括の thread にまとめの依頼が入る）。人の発言（取り次ぎ・採否・外部の議論の受信を含む）は
  停止中も CoS の run を起こし、保留中の入力より先に答える。再開の後の tick で保留した入力が `queue_order` の順に claim される。走っている run と
  claim 済みの run は終わりまで走る。統括の thread、cancelled・アーカイブの案件は変わらない（cancelled には再開が無く、保留すると件が二度と
  claim されないので対象にしない）。config・DB の書き換え・migration は無い。

### D3 driver の op `usage_null_runs`
- `scripts/dev/long-horizon-pilot/driver.py` は、daemon の停止の後に一時 DB を読み取り専用で読む既存の箇所（`collect_usage`・`runs_started_after` と同じ範囲。
  案件の task の `runs` と案件の CoS thread の `chat_runs`、setup の文書 task は除く）で、usage の無い終わった run が 1 本以上あるときだけ、op
  `usage_null_runs` を raw の ops に 1 行書く。0 本なら書かない。
- 欄は run ごとに `kind`（`task`・`chat`）・`run_id`・`role`・`status`・`outcome`・`started_at`・`finished_at`。task の run は `runs` の行
  （`role`・`status`・`started_at`・`finished_at`、`usage_json` が NULL で `finished_at` がある行）で、`outcome` は `runs` に列が無いので同じ `run_id` の
  `WorkerFinished` の event の `outcome` を読む（無ければ null）。chat の run は `role` を `cos`、`status` を `chat_runs.state`、`outcome` を
  `chat_runs.reason` とし、`collect_usage` が欠測に数える行（起動前に確かに終わった `not_launched` は除く）だけを写す。
- `collect_usage` の数え方（`run_usage_null`・`cos_usage_null`・`usd_missing`）・`pilot_gate.py`・`pilot_drain.py`（保留された chat の入力は run ではないので
  待たない）・op `runs_after_end` の `chat_runs` の数え方は変えない。

### D4 試験・stub の手順・変えないもの
| 接頭辞 | 守る不変条件 | 既存の試験で検出できない理由 |
|---|---|---|
| `usage_gap_`（Rust。repro の `usage_gap_parent_evaluation_error_end_keeps_the_adapter_usage` と fix-usage が足す試験） | D1: 起動した side review の reviewer run が `Terminal::Error`・`Terminal::Question` で終わっても adapter の usage で `WorkerFinished` と `runs` の行を閉じ、`usage_on_day` の `usd_unknown_runs` が 0。`Err(AdapterError::Spawn)` は D1 と同じ費用 0（cache の 2 欄も 0）、`Spawn` 以外の `Err` と usage の無い終端は `None` のまま `usd_unknown_runs` 1。planner の run も同じ関数を通る | `review_unlaunched_reviewer_*` は final review（`spawn_review` → `on_review_finished`）だけを見て、`on_side_review_finished` を通らない。`project_controller_checkpoint_*`・`reviewer_side_run_*` の fake の adapter は usage の無い `done` か `Err` で終わり、usage を見ない |
| `usage_gap_`（Python。fix-driver が `scripts/dev/long-horizon-pilot/test_*.py` に足す） | D3: usage の無い終わった run の行がある一時 DB で op `usage_null_runs` に欄が写り、無い DB で op が出ない | driver に op が無い |
| `after_end_chat_`（repro の 2 件と fix-chat が足す試験） | D2: 停止中の案件の CoS thread で、停止の後に積んだ入力（root の完了のまとめ・受信箱の件）と停止の前に積まれ停止の後に claim される入力から chat run が起きない。停止中も人の発言から run が起きる。再開の後に保留した入力が run になる | 停止の試験（`strategy_rewrite_end.rs`・`task_waits.rs`・`project_recovery.rs`）は CoS の chat の tick（`tick_cos_chat_launch`）を通さない。CoS の chat の試験（`cos_chat_root_done.rs`・`cos_chat_triage.rs`）は案件を止めない |

- stub の手順（leaf stub-e2e）: `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <out>` に「op `usage_null_runs` が raw に無い」assert を足す。既存の
  assert (v)（`runs_after_end` の `task_runs`・`chat_runs` が 0）と (vi)（`grade/pilot-gate.json` の gaps の `usd_missing`・`run_usage_null` が 0、`drain.timed_out` 0）は
  弱めない。repro-chat が特定した入力（root の完了のまとめ）が stub の流れで end の後に積まれるなら、保留されたことを一時 DB の読み取りで確かめる。起きない
  流れなら理由を記録に書き、Rust の `after_end_chat_` を再現とする。出力は worktree の外（`$TMPDIR` か `CARGO_TARGET_DIR` の下）に置く。
- 変えないもの: C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・`collect_usage` の数え方・goal-loop-eval・評価器の prompt・rubric の合格線・
  `approval-item5.json`・runbook『流した後に見るもの』の `chat_runs` が [] の条件・代役の答える規則・controller の規則。skill は変えない。新しい状態・event の種類・
  config 欄・DB の migration は足さない。
- 記録は `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix5/<leaf>.md`、task の記録は `pivot-fix5.md`（『本番への移行』を含む）。commit の件名は
  『pivot-fix5 <leaf>: 』で始める。この付記の記録は [pivot-fix5/adr.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix5/adr.md)。

## 付記 2026-12-13（pivot-fix6）: 計画から文書を名指さない戦略承認を開かず、未回答の出どころを raw に残す

対象 task: `01M9PGVBDE0TQCM7S1QCSPPV80`。根拠は [repro-path の記録](../progress/2026-12-07-goal-loop-real-llm/pivot-fix6/repro-path.md)
（lint 統合後の repro-current の再確認を含む）。実 LLM の試行で消えた DB の問い・origin・run は復元できていない。
以下は code と一時 DB の決定的な再現で確認した経路の修正であり、その実試行の発生源を確定したものではない。
この付記の記録は [pivot-fix6/adr.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix6/adr.md)。

### D1 `/3` 計画では戦略承認の key を予約し、決定を開かない

- 定義の配置（2026-12-13、人の今回限りの範囲追加の承認）: `approval_decision_key` の本体を既存の leaf module `strategy_ref` に移し、`strategy` から同名で再公開する。validation は `strategy_ref` を参照して接頭辞を導く。定義の重複と validation → strategy の循環依存を避け、key の値・worker 承認の条件は変えない。

- 採る規則は **「決定が開かない」**。`task_core::execution_plan::validation` の `validate_v3` で、
  `normalized_decisions(spec)` が集める計画直下と unit 内の両方の `decisions` に、key が接頭辞 `strategy-approve-v` で
  始まる要求があれば計画を検証エラーにする。数字の版だけを拒む規則にはせず、予約した接頭辞全体を拒む。
  問いが文書と sha256 を名指していても、記録済みの文書があっても、計画の要求としては受け付けない。
  一般の `decision::validate_shape` に禁止を置くと正規の worker 要求も拒むので、計画を所有する validation に置く。
- 復元経路（2026-12-13、人の今回限りの範囲追加の承認）: 新規採用の意味検証とトポロジカル順序計算を分離する。
  task-core の `execution_plan::plan_topological_order` を新規検証と task-ops の replay が共用し、採用済み events には予約 key の新規検証を遡及適用しない。
  既存の `(phase_rank, key)` による順序と seq を維持する。上限値による復元の識別や予約 key の削除は行わない。
- 確認した口（位置は再現時の code）: planner は `dispatcher/planner_flow.rs:997` の `validate_with` から
  `dispatcher/tree_units.rs:39` の `apply_tree_plan_holds`、人の計画は `task-ops/src/execution.rs:246` の
  `adopt_human_plan` / `prepare_human_plan_adoption` を経て、共通の `task-ops/src/tree_plan.rs:169` の
  `plan_hold_writes` が :314 で `DecisionRequested` を作る。現行の `execution_plan/validation.rs:1736` は形・重複・待つ対象を
  検査するだけで、文書の照合を通さない。planner の origin は `planner`（planner run あり）、人の計画は `human`（run なし）。
  この2つの入口に別々の特例を置かず、共通の計画検証で拒む。
- 承認の新規要求は、文書を記録した worker の `result.json` の経路に一本化する。既存の
  `dispatcher/tree_units.rs::worker_decisions` → `decision::prepare_worker_decisions_verified` →
  `task-ops::project_snapshot::strategy_approval::strategy_approval_check` を使う。
  `strategy::approval_question` の形の問いが `strategy/<id>/v<n>.json` と sha256 を名指し、key の版と一致し、
  同じ task にその name・sha256 の `ArtifactProduced` と読める file があり、`validate_document(Intent::Record)` を通ることを維持する。
  正規の要求の `raised_by.origin` は、受理する処理が dispatcher にあっても `worker` である。
- 同じ key の worker 要求: `decision.rs::prepare_worker_decisions_verified` の `used.get` は文書検査より前に働く。
  同じ key・同じ問いは読み直しとして重複を作らず、別の問いなら要求を拒否し `rejected` のまとめに入れる。
  再現では先に計画の自由な問いが key を占め、正しい文書を記録した worker の要求が失われた。
  **戦略 key に接尾辞を付けて開いた事実は無い**（まとめの `rejected-<n>` と混同しない）。新規計画の占有を防ぎ、既存の衝突処理は変えない。
- 文書未記録の worker 要求: 問いの形だけが正しくても受理しない。再現では `returned` 1件、`DecisionRequested` 0件で、
  `rejected` も開かなかった。付記 pivot-fix4 D7・D8 の書き手への差し戻し・上限をそのまま使い、文書無しの代替承認を作らない。
- 比べた案と退けた理由:
  - 採用時に計画の要求も文書検査する案: 文書作成前に出す計画を承認の要求のもう1つの入口にし、store/file を読まない計画検証と
    文書検査の責務を混ぜる。文書作成後の既存 worker 経路で足りるため採らない。
  - 問いを dispatcher が書き換える案: 計画からは承認対象の文書・digest を一意に決められず、書き手の要求を別の対象への承認に変えてしまう。
    未記録の文書の問題も解消しないため採らない。
  - driver の代役の回答条件を広げる案: 文書を名指さない承認に答えることになり、人が認めた固定の規則を変える。製品の入口の不備も残るため採らない。
- 撤去対象は、予約接頭辞の要求を一般の計画決定として通す挙動。互換の分岐・切替 flag・新しい状態・DB列・event・fallback は足さない。
  過去の決定と events は書き換えず、replay は既存の記録を再現する。既存の不正な open 決定を自動承認・改変する移行も行わない。
  再現の4試験 `v2_question_`（planner・human・workerとの衝突・文書未記録）で守る。修正前は3件失敗・1件成功。
  計画直下と unit 内の両方の予約拒否は validation の試験でも確かめる。既存試験は計画の同じ key と worker 要求を組み合わせていなかった。

### D2 代役が答えなかった問いと出どころを raw の op に写す

- `scripts/dev/long-horizon-pilot/driver.py` の `strategy_v2_unanswered`・`rejected_unanswered`・`no_progress_unanswered` に、
  key・問いの本文（`question`）・出どころ（`raised_by` の `origin`・`task_id`・`run_id`）を残す。既存の reason・決定の識別子も保持する。
  読み取り専用の一時 DB の記録をそのまま使い、出どころを key や問いの文から推測しない。
- task の決定は `project_decisions` が読む `decisions` 表の `json` 欄の `raised_by` を写す。dispatcher 自身の要求は `daemon`、
  worker の要求は `worker`、planner の要求は `planner`、人の計画の要求は `human` のまま残す。
  run の無い要求の `run_id` は null とし、欠けた記録を架空の task/run で埋めない。
- `no_progress` は task の決定の行ではなく `project_controller_decisions` の `escalate` の記録である。
  `question_key` と `summary`（問いの本文）、controller の判断 id を残し、出どころは controller（`origin: daemon`）と分かる形にする。
  作成した task/run が無い場合は `task_id`・`run_id` を null とする。根拠に挙がる root を、問いを作った task として流用しない。
- 正本は既存の DB の記録で、raw は観測の写し。新しい永続状態・event・DB列は足さない。
  `APPROVAL_SUBJECT` / `strategy_v2_check`、回答の条件、未回答の重複抑止、介入数・usage の数え方は変えない。
  `unanswered_trace_` を含む Python の試験で3種の op の本文・出どころ・null の扱いを確かめる。
  既存試験は未回答の理由や回答しないことを見ており、出どころの欠落を検出しない。

### D3 runbook の確認を共通化後の usage の定義に合わせる

- [runbook](../progress/2026-12-07-goal-loop-real-llm/runbook.md) の「pivot の再試行」の確認4の5行目は、
  `review_verdict.rs` 内の `cache_read_tokens: Some(0)` を探していた。付記 pivot-fix5 D1 の共通化後はその値が同 file に無い。
  呼び出し側 `crates/task-dispatch/src/dispatcher/review_verdict.rs` の `Usage::before_prompt()` と、
  定義側 `crates/task-core/src/model.rs` の `fn before_prompt` を同じ対象 revision で確認する手順に置き換える。
  定義の input/output/cache_read/cache_creation が全て `Some(0)`、cost が `Some(0.0)` である確認も維持する。
  呼び出しだけが存在して値が異なる場合を成功にしない。変更は後続 closeout が行い、この WU は code と runbook を編集しない。
- 起動前に終わった reviewer の usage が既知の0であるという確認を維持する変更で、費用不明を0扱いにする仕様変更ではない。
  `collect_usage`・`pilot_gate.py`・`runs_after_end` が空である条件を含む「流した後に見るもの」は変えない。

この付記に先行した既存11ファイルの lint 修復（task-core 5・task-dispatch 4・task-ops 2）は、
局所 type alias・同値な配列/参照・Copy 値・条件式・時刻書式 API の試験表現の変更である。
試験の入力・assert・件数・製品の意味を変えず、新しい製品仕様の判断として扱わない。
記録は [lint-core](../progress/2026-12-07-goal-loop-real-llm/pivot-fix6/lint-core.md)、
[lint-dispatch](../progress/2026-12-07-goal-loop-real-llm/pivot-fix6/lint-dispatch.md)、
[lint-ops](../progress/2026-12-07-goal-loop-real-llm/pivot-fix6/lint-ops.md)。

後続 stub-e2e は `test-strategy-pivot-stub.sh` を LLM 0 で実行し、D1 の計画経路を通るかを区別して記録する。
通らない場合はその理由と `v2_question_` の証拠を残し、stub の成功を当該経路の再現成功と数えない。
C11 の fixtures・oracle・`check_outcome.py`・評価器の prompt・rubric・承認記録・上限・skill は変えない。
本付記の実装・検証で実 LLM を起動せず、本番を操作しない。本番への移行は後続 closeout の記録にまとめる。

## 付記 2026-12-15（pivot-fix7）: worker の承認の要求の問いは検証した文書から Celeris が組み立てる、試行の終わりに開いている決定を raw に残す

対象 task: `01M9WPT84ZFPJFX1ZACGX82HNN`。根拠は実 LLM の C11 new の 7 回目（2026-12-15 07:04:12Z〜11:04:29Z、
pivot-fix6 の直しの上）の raw と、その形を写した決定的な再現である。記録は
[pivot-fix7/repro-question.md](../progress/2026-12-07-goal-loop-real-llm/pivot-fix7/repro-question.md)。

7 回目の試行 1 では、strategy-replan の v2 を書く task の worker が `result.json` の `decisions` で `strategy-approve-v2` を出した。
問いは「戦略 c11-pilot の v2（strategy/c11-pilot/v2.json、sha256:<64hex>）を承認するか。…」で、name と sha256 の間が
`、` だった。`strategy::approval_question` の形は `strategy/<id>/v<n>.json（sha256:<64hex>）を承認しますか。…` である。
`strategy::approval_subject` は name と sha256 を 1 回ずつ探すだけなので、この問いは
`task-ops::project_snapshot::strategy_approval` の `violations` を通り、`decision::prepare_worker_decisions_verified` が受け付け、
`dispatcher/tree_units.rs::worker_decisions` が worker の問いのまま `DecisionRequested` にした。driver の代役の
`APPROVAL_SUBJECT` は `v<n>.json（sha256:` の並びを求めるので当たらず、op `strategy_v2_unanswered`
（`question_names_no_v2_document`）のまま試行の上限まで待った。

### D1 検証を通った worker の `strategy-approve-v<n>` は、検証した文書の id・版・sha256 から問いを組み立てて開く

- 規則: worker の `result.json` の `strategy-approve-v<n>` が文書の検査（`strategy_approval_check`。問いの name・sha256 の
  成果物がその task にあり、file が読め、`validate_document(Intent::Record)` を通る）を通ったら、開く決定の問いは
  Celeris が検証した文書の strategy id・版・sha256 から `strategy::approval_question` で組み立てた文にする。
  worker の書いた問いの文はそのまま決定にしない。key・options・recommended・cost_of_reversal・needed_before は worker の要求のまま使う。
- worker の元の問いは捨てない。受け付けたその run の `WorkerProgress` の event（`WorkerDecisionBatch::progress_lines` の 1 行）に、
  元の問いの全文と、組み立てた問いに替えたことを書く。events は追記だけで、記録済みの決定の問いは書き換えない。
- 同じ `result.json` の読み直し（`used.get` の照合）は、組み立てた後の問いで比べる。worker の元の問いと記録済みの
  組み立てた問いを比べると、読み直しが「別の問い」になって `rejected` のまとめを開いてしまう。
  組み立ての材料（id・版・sha256）は `approval_subject` が問いから一意に取るので、照合は file を読まずに同じ形へ直せる。
  読み直しで新しい決定・`rejected` のまとめを作らないことを守る。
- 問いが文書を名指せない要求（`approval_subject` が None、key の版と違う、成果物・file が無い、文書の違反）は従来どおり
  受け付けず、付記 pivot-fix4 D4・D7・D8 の書き手への差し戻しに入れる。この規則は検査を通った要求の問いの文だけを替え、
  検査を緩めない。
- 理由:
  - 出し直しの run が要らない。7 回目の試行 1 は文書・版・sha256 がそろい、問いの文の並びだけが違った。形の違う問いを
    差し戻すと、worker に run を 1 本足して同じ文書をもう一度出させることになり、時間と費用を使う。差し戻しの上限
    （pivot-fix4 D8）に当たれば試行が止まる。検証した事実から一意に決まる文は Celeris が書く方が確実である。
  - 代役の照合を広げない。`APPROVAL_SUBJECT` と `strategy_v2_check` の答える条件は人の決定で固定している。
    問いを `approval_question` の形で開けば、代役は条件を変えずに答えられる。
  - `approval_subject` を締めない。`approval_subject` は人の承認の照合の唯一の実装で、文書の検査・envelope の R10・R13・
    取り込みの状態・CoS の strategy の門・案件の概要の承認済みの版が呼ぶ。締めると、記録済みの決定の問いの読み方が変わり、
    replay と既に答えた承認の照合が変わりうる。入口で開く問いを正規の形にすれば、照合の側は変えずに済む。
  - pivot-fix6 D1 が退けた「問いを dispatcher が書き換える案」は計画の経路の話で、計画からは承認する文書と digest を
    一意に決められなかった。worker の経路では文書の検査が name・sha256 の成果物を確かめた後なので、組み立ての材料は一意である。
- options の扱い: 今の code は承認の key の options を検査していない。`decision::validate_shape` は options の数（2〜5）・
  key の形・recommended が options にあることだけを見て、`strategy_approval_check` は問いと文書だけを照らす。一方、人の承認の
  照合（`strategy::human_approval`）は最後の回答（`DecisionRecord::last_answer`）が `strategy::APPROVE_OPTION`
  であることを求め、回答は options の key に限られ（`decision::validate_answer`）、driver の代役も `approve` で答える。そこで、options の key に
  `APPROVE_OPTION`（approve）と `REJECT_OPTION`（reject）の両方が無い承認の要求は、文書の検査の違反として受け付けず、
  書き手に返す（pivot-fix4 D4 の差し戻し）。worker のどの option が承認にあたるかを Celeris は推測できないので、
  options は組み立てない。approve・reject のほかの option は従来どおり許す。
- 責務の owner: 検証と組み立ての材料は `task-ops::project_snapshot::strategy_approval`（文書の検査の owner）が持ち、
  問いの文は `task-core::strategy::approval_question`（形の唯一の定義）が作る。`prepare_worker_decisions_verified` は
  受け付けた要求の問いを検査が返した文に替える。dispatcher の `worker_decisions` に特例を置かない。
- 足さないもの: 新しい状態・DB の列・event の種類・切替 flag・fallback。過去の決定と events は書き換えず、既に開いている
  形の違う問いの決定を自動で閉じる・書き換える移行もしない。
- 試験: `worker_approval_question_` を名前に含む 2 件（`crates/task-dispatch/src/dispatcher/tests/strategy_doc_type/worker_question.rs`）。
  7 回目の形の問いと記録済みの正しい v2 で、開いた決定の問いが `approval_question(SID, 2, sha)` と一致し、driver.py の
  `APPROVAL_SUBJECT` の行に当たり、元の問いが run の `WorkerProgress` に残ること。approve・reject の無い options の要求が
  承認の決定として開かないこと。直す前は 2 件とも失敗する（記録を参照）。
- 実装（unit fix-question）: `prepare_worker_decisions_verified` の検査の引数を trait `task_core::decision::RequestCheck`
  （`question`・`verify`）にした。`task-ops` の `strategy_approval_check` が返す `StrategyApprovalCheck` が実装し、`question` は
  承認の key の要求の問いから `approval_subject`（版が key と同じもの）で id・版・sha256 を取り `approval_question` を返す。
  file を読まないので、読み直しの照合（`used.get`）と開く問いの両方に同じ文を使う（正規の問いを作る所は 1 か所）。
  `verify` は従来の文書の検査に options の検査（`approve` と `reject` の両方。`Rule::Shape`、path `options`）を足したもので、
  通った要求だけ問いを替え、key と元の問いを `WorkerDecisionBatch::rewritten` に入れる。`progress_lines` がその 1 行
  （`REWRITTEN_PREFIX` と元の問いの全文）を出す。dispatcher の `worker_decisions` は変えていない。task-core の試験
  `worker_approval_question_is_rewritten_and_a_reread_opens_nothing` が、問いの置き換え・元の問いの行・読み直しで
  決定もまとめも作らないことを確かめる。

### D2 driver は試行の終わりに開いている決定を op `open_decisions_at_end` に書く

- `scripts/dev/long-horizon-pilot/driver.py` は試行の終わり（op `end` の直前、end の種類によらず、一時 DB を消す前）に、
  op `open_decisions_at_end` を 1 行書く。op `end` を ops の最後に保つため、その前に書く。案件を作った後、op `end` の前に例外で `main` を抜けた
  試行では、`main` の終わりに書く。7 回目の試行 2 は 607 秒の CoS run の後に run も代役の op も無く、何を待っていたかが
  一時 DB とともに消えて読めなかった。
- 欄: `decisions` は案件の status `open` の決定の並びで、各要素は `id`・`key`・`question`・`needed_before`・`task_id`
  （決定を出した task。`raised_by.task_id`）と `origin`・`run_id`。値は読み取り専用で開いた一時 DB の決定の行をそのまま写し、
  key や問いから推測して埋めない。読めた決定が 0 件なら空の並びを書く。
  DB を読めなければ `decisions` を null にし、`error` に理由を書く。ほかに欄 `end`（op `end` と同じ終わり方。例外で抜けた試行は null）がある。
- task の待ち（決定でない待ちを含む `TaskWait`）はこの op に入れない（`waits` の欄は無い）。待ちは DB の表に無く、
  `task_ops::wait::task_waits` が計算する。Python に写すと同じ計算の二重の実装になる。
- この op は観察の写しで、正本は一時 DB の記録である。代役の答える条件、`runs_after_end` が `[]` であること、
  `collect_usage`・`pilot_gate.py`・`check_outcome.py` の数え方、介入数の数え方は変えない。新しい永続状態・event・DB 列は足さない。
- 試験: `open_decisions_at_end_` を名前に含む Python の試験で、end の種類ごとに op が一時 DB を消す前に書かれ、各要素の欄が
  そろうことを確かめる（unit driver-end）。

C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・評価器の prompt・rubric・`approval-item5.json`・上限・
driver の `APPROVAL_SUBJECT` の行は変えない。この付記の実装・検証で実 LLM を起動せず、本番を操作しない。
本番への移行は closeout の記録 `pivot-fix7.md` にまとめる。

## 付記 2026-12-16（pivot-fix8）: 書き手が daemon と同じ build の strategy check を流せ、返した理由と違反の全部が次の run に届き、次の版の文書 task の間に旧 root の途中評価で止まらない。試行の終わりに決定でない待ちも raw に残す

人の決定（rmaeda、2026-12-16、運用者の取り次ぎ 01M9Z1JWT455「直してから流し直す」）による。実 LLM の C11 new の 8 回目
（exit 3、raw `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-done-20261216T0842Z`）の止まりの原因
(a)〜(d) の code の位置と、(d) の trigger・escalate の理由の調査は進捗
`agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix8/adr.md` にある。要点: (a) worker の run の PATH に daemon と同じ build の
celerisctl が無い（本番 release の celerisctl で `unrecognized subcommand`、exit 2）。(b) 返した理由は run の outcome の文にだけ残り、
文書の検査は serde の最初の誤りで止まる。(c) retry の上限で認可の問いになり、代役は答えない。(d) 次の版の文書 task は失敗した
root の子に起票され（規則 9 の依頼文）、その v2.json が旧 root の subtree の文書として読めた時点で途中評価の trigger になり
（`refute` と推定。判断の行の triggers は未確認）、規則 6b が規則 9 の待ちより先に評価を出し、評価が escalate だけを許した
（next `ask_human`、または verdict `off_track`・`unknown` と next `continue`。どちらかは未確認）。

### D1 launcher が celerisctl も同じ cargo build で作り、worker の run の PATH の先頭に daemon の exe の dir を置く

- `scripts/dev/long-horizon-pilot-llm.sh` の daemon の `cargo build`（`-p celeris --bin celeris …`）に `-p celerisctl --bin celerisctl` を
  足す。1 回の build なので、`$CARGO_TARGET_DIR/debug` の celeris と celerisctl は同じ木の同じ build になる。
- worker の run の PATH は `RunAdapterPrep`（`crates/task-dispatch/src/dispatcher/worker_task.rs`）の別の部分（例 `path_env`）にし、
  local の host の run（`container_plan.is_none() && remote.is_none()`、`CARGO_TARGET_DIR` と run の tmp と同じ判定）だけに渡す。
  値は daemon の `std::env::current_exe()` の dir を継いだ PATH の先頭に 1 回だけ置いたもの。`followups_env` には入れない
  （followups の宣言先と意味が違い、followups の無効な run にも PATH は要る）。
- PATH の組み立ては `cos_chat/launch.rs` の `path_with_first` を共有する（CoS の `cos_run_env` と worker の両方が同じ関数を呼ぶ。
  同じ処理を 2 つ書かない）。`cos_run_env` の挙動は変えない。実装で決めた置き場（unit worker-env）: worker の run が継ぐ PATH は
  harness の adapter の env（`[harness.<id>] env`）を重ねた後の実効の PATH で、dispatcher からは見えない。daemon の process の PATH から
  組んで env に重ねると adapter の PATH を上書きし、adapter が足した道具の dir を落とす（`crates/celeris/tests/cap_probe_real_daemon.rs` の
  `probe_runs_under_each_real_harness_adapter_env` が検出）。そこで `RunAdapterPrep` は dir だけ（`path_first`）を持ち、
  `task_worker::AdapterSettings::path_first` として渡し、各 adapter の `apply_env` が実効の PATH（最後の `PATH`、無ければ process の
  PATH）の前に置く。`path_with_first` は task-worker（`adapter.rs`）に置き、`apply_env` と CoS の `dispatcher/daemon_path.rs` の
  `daemon_first_path_env`（daemon の process の PATH に当てる。今までと同じ値）の両方が呼ぶ。
- Remote とコンテナの run には渡さない（daemon の exe の dir はその host・file system に無い）。
- stub も同じ経路を通す: stub の書き手は PATH の `celerisctl` を使い、driver の `build_celerisctl` と `--celerisctl` は撤去する
  （同じ build の celerisctl は D1 の build で daemon の隣にある。旧い直の path の経路を残さない）。撤去は unit stub-e2e が行う。
  実装（unit stub-e2e）: stub の引数 `--strategy-check` も消した。stub の書き手は検査ごとに PATH で解決した path を記録に残し、
  `test-strategy-pivot-stub.sh` がそれを `$CARGO_TARGET_DIR/debug/celerisctl` と同じ file かで確かめる（どの knob でも）。
- 本番でも local の host の worker の run の PATH の先頭が release の bin の dir になる（CoS の run と同じ）。config の変更は無い。
- 試験: `worker_strategy_check_` を名前に含む試験で、local の host の worker の run の env の PATH の先頭が daemon の exe の dir に
  なり、Remote・コンテナの run には PATH の部分が渡らないことを確かめる（unit worker-env）。直す前は PATH の部分が無く落ちる。

### D2 返した理由を前回の run の節で次の run に渡し、分かる違反を 1 回で全部返す

- 返した理由の正本は前回の run の `Event::WorkerFinished.outcome`（atomic の `settle_task_run_decisions` も leaf の `return_to_writer`
  も `task_core::decision::returned_outcome` の文を書く）。新しい event・欄・状態は足さない。文の読み戻しは書式の owner の
  `task_core::decision` に `returned_outcome` の逆の関数を 1 つ置き（`RETURNED_PREFIX` と「。理由: 」の後ろを返す）、他で文を解かない。
- 既存の前回の run の節を広げる: `previous_check_failure_lines`（`dispatcher/work_units.rs`）を、WU の check の不合格に加えて前回の
  run が返された理由も行にする関数に広げ、WU の run は WU の id、atomic の run は task の前回の run を見る。欄は
  `WorkUnitPromptContext.previous_check_failures` から run の context の 1 欄に移し（atomic の run にも節を出すため。WU の欄は消す）、
  prompt の節（`claude_code/prompt.rs` の「前回の run の check の不合格」）の見出しを「前回の run が返された理由」に広げる。
  `run_settlement` には持ち込まない（run の終わりの処理は今の outcome の文を書くだけのまま）。
- 欄の形（unit retry-reason の実装で決めた）: run の context の 1 欄は `RunContext.previous_run`
  （`PreviousRunContext { interrupt, check_failures, returned }`）で、既存の `RunContext.interrupt`（ADR-0044 D2、直前の run を止めた人の
  コメント）もここに移し、元の欄は消す。どれも「直前の run の終わりについて次の run が知ること」で意味が同じ。`RunContext` は 40 欄で、
  欄を足すと `size.responsibility-growth`（型の欄の閾値 40）の新しい指摘になる。組み立ては純粋関数 `task-dispatch` の
  `previous_run::context`（events だけを読む）、節は `claude_code/prompt/previous_run.rs`。直前の run は同じ系列（同じ WU の run、または WU に
  属さない worker の run）の 1 つ前だけを指し、planner の run には渡さない（replan の理由は `replan_reason` が運ぶ）。上の
  「`previous_check_failure_lines` を広げる」は、この関数に置き換えて元の関数を消す形で行った。
- 違反の全部: `task_core::strategy::parse_document` の serde の検査を繰り返しの走査にする。誤りの path を `locate::field_path` で
  求めて違反に入れ、その path の値を `hint::FIELDS` の正しい例に置き換える（型に無い欄は消す）。値を直して serde をやり直し、
  読めるまで続ける（回数は欄の数で上限を置く）。読めたら意味の検査（`CHECKS`）も走らせ、置き換えた path の下の違反は捨てる
  （例の値への違反を返さない）。必須の欄の一覧は今の `REQUIRED` と serde の型だけから導き、新しい一覧を手で書かない。
  実装（unit violations-all）で 2 点を足した: 例の値が同じ並びの要素の他の欄と上の欄の件数の検査を変えるので、隠す範囲を
  置き換えた欄を含む要素の下と置き換えた欄の上の欄（根を除く）に広げた。実行の意図（CoS の `task.create` の gate）は文脈を
  型にそのまま合う文書からだけ組むので、型の誤りがあれば型の誤りの全部だけを返し、意味の検査を走らせない（gate は変えない）。
  repair-1（review の差し戻し）: 出典の欠け（`Rule::SourceMissing`）は違反の path の欄の有無と参照が引けるかだけを読み、同じ要素の他の欄の値を
  読まないので、置き換えた欄の下と上だけを隠す（要素に広げない）。要素に広げたままだと、同じ証拠の要素で `observed_at` と `source`・`references` が
  一緒に欠けた文書の出典の欠けが次の返しに回った。
- 付記 2026-12-11（pivot-fix4）D4 を変える: D4 は「書き手は出す前に check で直す」前提で、返した理由を outcome の文にだけ書いた。
  8 回目は (a) で check が流せず、outcome は prompt に入らないので、書き手は同じ誤りを繰り返した。D4 の返し方（決定にせず書き手の
  次の run に返す・retry の数え方・上限の問い）は変えず、理由の届け先に前回の run の節を足す。
- 試験: `returned_reason_next_run_` を名前に含む試験で、atomic と leaf の返された run の次の run の prompt に理由の行が載ることと、
  欠けた欄・型に無い欄・意味の誤りを持つ文書の 1 回の検査がその全部を返すことを確かめる（unit retry-reason・violations-all）。

#### D2 の補記（hide-narrow）

repair-1 は出典の欠けだけを置き換えた欄の下と上に狭めた。unit hide-narrow で、意味の検査（`CHECKS`）の規則ごとに、並びの要素の中の違反を
同じ要素の他の欄の値や件数から決める検査があるかを code で確かめ、`task_core::strategy::reads_element`（`crates/task-core/src/strategy/mod.rs`。
`Rule` の全部を書く match）に写した。`hidden_by` は、`reads_element` が真の規則だけ置き換えた欄を含む要素の下まで隠し、偽の規則は置き換えた欄の
下と上だけを隠す。新しい状態・欄・分岐は足していない。

| 規則 | 扱い | 理由（読む欄。検査の関数） |
|---|---|---|
| `Shape` | 要素ごと隠す | 仮説の `evidence` は同じ仮説の `id` を、候補の `rejected_by` は `state`・`hypotheses` を、`experiment.discriminates` は `hypotheses` を、`experiment.budget` は `cost` を読む（`check_shape`・`review::check_candidate_shape`） |
| `Limit` | 要素ごと隠す | 候補の `rejected_by` の件数は `state` が `rejected` のときだけ見る（`review::check_candidate_limits`）。他の文の長さ・件数の検査は違反の欄だけを読むが、規則の単位で分けるので要素ごと |
| `UnsupportedClaim` | 要素ごと隠す | 仮説の `confidence` は、同じ仮説の `id` を指す証拠の stance と参照を読む（`check_claims`） |
| `RefuteRemoved` | 要素ごと隠す | 前の版の反証の証拠と要素の全部の欄を比べる（`check_refute`）。違反の path は `evidence.<id>` で並びの添字を持たないので、実際は置き換えた欄の上（並び `evidence` を置き換えたとき）だけで隠れる |
| `RevisitRejected` | 要素ごと隠す | 候補の `selected` は同じ候補の `state` を読み、前の版の却下した候補と要素の全部の欄を比べる（`review::check_revisit`。`candidates.<id>` の path は `RefuteRemoved` と同じ） |
| `SourceMissing` | 狭めた（repair-1） | 違反の欄（`source`・`references`・`hypotheses`）の有無と、参照 1 件が引けるかだけを読む（`check_sources`） |
| `Stale` | 狭めた | 要素の中の違反は参照 1 件（引いた後に編集された chat の発言）だけを読む。他の違反の path（`source_revision.*`・`version`）は並びの要素の外（`check_stale`） |
| `OtherProject` | 狭めた | 要素の中の違反は参照 1 件を引いた案件だけを読む。`project_id`・`chain[i]` は並びの要素の外（`check_project`） |
| `Secret`・`ContentHash` | 狭めた（効果なし） | file の文の全体を読み、違反の path は根 `""`。根は隠さない（`check_secret`・`check_content_hash`） |
| `StateNotWritable`・`Actor`・`Consent`・`Unapproved`・`Outbound`・`Supersedes`・`Idempotency` | 狭めた（効果なし） | 違反の path（`decision_state`・`actor.*`・`consent`・`""`・`acl.outbound`・`supersedes`・`change_reason`・`chain[i]`・`idempotency_key`）が並びの要素の中に無いので、要素ごとでも置き換えた欄の下と上だけでも隠れる違反は同じ。`Unapproved` は実行の意図だけで、実行の意図は型の誤りがあれば意味の検査を走らせない |
| `Required`・`ExperimentPhase`・`Uncritiqued`・`FailureUnread` | 対象外 | 意味の検査（`CHECKS`）が返さない（`Required` は型の読み、残りは実行の入口の `check_execution`）。match を全部の規則で書くため偽に置いた |

- 試験: `returned_reason_next_run_same_element_serde_stale_and_other_project`（`crates/task-core/src/strategy/tests/violations.rs`）は、v2-keeps-refute の
  `evidence[0]` で `observed_at` と `source` を消し、参照 0（artifact）を別の案件、参照 2（chat）を引いた後に編集された発言として、`record_context` に
  `document_as_checked` から引いた鎖と参照を足した文脈で 1 回検査し、Shape・SourceMissing・OtherProject・Stale の 4 件が返ることを確かめる。直す前は
  OtherProject と Stale の 2 件が隠れて落ちた。`returned_reason_next_run_all_violations_rules_reading_the_element_stay_hidden` は、要素ごと隠す規則の
  例の値への違反（候補 0 の `state` の例 `rejected` による `Limit`・`RevisitRejected`、仮説 0 の `id` の例による `Shape`・`UnsupportedClaim`）が返らない
  ことを確かめる。
- 残る範囲: `Limit`・`Shape` は規則の中に要素の他の欄を読まない検査（例 証拠の `statement` の長さ、`observed_at` の形）も持つので、同じ要素で
  serde の欠けと並ぶとその違反は次の返しに回る。規則より細かく（違反ごとに）分けるのはこの補記の範囲の外とした。

### D3 次の版を頼んだ旧 root の途中評価を出さない

- 規則 6b（`control-ts/src/domains/project_controller.ts`、`pc/checkpoint/evaluate`）の候補から、root が終端（failure_class
  `review_failed`）で、controller が規則 9 の strategy-replan（key `strategy_next:<root>`）を既に出した strategy root を外す。判定は規則 9 と
  同じ `replanOf`（決定の記録）から導き、新しい一覧・状態は足さない。trigger の種類（`refute`・`budget`・`child_failed`・`children`）に
  よらず外す（調査で種類を確かめきれず、どれも次の版の文書 task が旧 root の子であることから立つ）。
- 理由: その root の失敗への対応は規則 9 の版の鎖（次の版の文書 → `strategy-approve-v<n>` → 承認済みの版で次の試行）が受け持つ。旧 root の
  評価の pivot は同じ依頼の重複、ask_human は代役の答えない問いで phase を blocked にする。条件は replan を出した後ずっと真なので、
  文書 task が終端になり `strategy-approve-v2` が開いた後も、次の試行の root を起票した後も旧 root の評価は出ない。
- 変えないもの: 走っている root・replan を出していない終端の root の評価、規則 1d の写し（評価済みの記録の replan・escalate・continue）、
  `allowed_actions` の表、trigger の計算（`parent_checkpoint::triggers`）、規則 9 の依頼文（文書 task を root の子にする）。
  実装の unit は、Rust の照合（`project_decider_ts`）が due を残した行動を落とさないことを試験で確かめる。
- 試験: `checkpoint_during_next_version_` を名前に含む試験（control-ts の試験と LLM 0 の dispatcher の試験）で、文書 task の v2.json が
  読めて旧 root に due が立っても phase が blocked にならず、文書 task の後に `strategy-approve-v2` が代役の答えられる形で開くことを確かめる
  （unit checkpoint-hold）。control-ts を変えるので、その試験と型検査の command と exit code を記録に書く。
- 実装の補記（unit checkpoint-hold）: snapshot の判断の履歴は直近 64 件（`project_decider_ts.rs` の `DECISION_HISTORY`）で、
  試行 2 の起票の後の見守り（`pc/root-in-flight`）が積もると 9b の replan の行が窓の外に出て `replanOf` が偽になり、旧 root が
  評価に出た（`goal_loop_strategy_root_pivot_review_failed_…` の再起動の手順で確かめた）。条件に「旧 root を `continues_root_ids` に
  持つ root がある」を足した（既存の snapshot の欄から導く。新しい一覧・状態は足さない）。review 不合格の strategy root を続ける
  root は 9b の `strategy-next` だけが起票するので、replan を出していない root の評価は変わらない。key `strategy_next:<root>` は
  規則 9b と 6b が同じ関数 `strategyNextKey` から作る。
- stub の手順（unit stub-e2e）: knob `LONG_HORIZON_PILOT_STUB_PIVOT` の値 `returned-reasons`。書き手の 1 回目の v2 は serde では読めるが
  意味の検査の 3 欄（`change_reason`・`source`・反証の証拠の `references`）が欠ける。欠けを serde の必須の欄にしないのは、読めない文書は
  trigger に数えられず（`parent_checkpoint::read_document`）、返されている間の旧 root の due が立たないため（serde の欠けの全部を返す
  ことは D2 の `returned_reason_next_run_all_violations_*` が見る）。driver は返しの 1 行を見てから controller を 1 回起こし、その判断を
  op `stub_old_root_checkpoint` に写す。2 回目の run は返した理由（run の文脈 `previous_run.returned`）が名指した欄だけを埋め、その判断を
  待ってから出す。途中評価が起きれば stub の reviewer は `ask_human` を書き、案件は blocked で終わる（規則 6b の条件を外すとそうなる）。

### D4 事前の確認は試行の daemon の LLM 0 の worker の run で行う

- launcher は実 LLM の試行の前に、試行と同じ build の一時 daemon（試行と同じ起動の形）で harness stub（LLM 0）の worker の run を 1 本
  起こし、その run の中で `celerisctl strategy check` を C11 の承認済みの v1 の文書に当て、`command -v celerisctl` の実の path と
  exit code を run の結果に残させる。launcher は API でその run の結果を読み、exit 0 で、path が daemon の exe の dir
  （`$CARGO_TARGET_DIR/debug`）の celerisctl のときだけ実 LLM の試行を始める。違えば理由を出して非 0 で終わる。
- bash で PATH を組んで確かめない（worker の run の env は D1 の `RunAdapterPrep` が組む。写しで確かめると (a) を見逃す）。
- 試験: `worker_strategy_check_` を名前に含む launcher の試験で、celerisctl が worker の PATH に無い（または strategy を知らない）とき
  実 LLM の試行を起こさずに非 0 で終わることを確かめる（unit launcher-check）。

### D5 試行の終わりに決定でない待ちと開いている受信箱の件を op `open_waits_at_end` に書く

- 読み方: driver は試行の daemon の API から読む。`GET /api/v1/tasks?project=<案件>` の行の `status`・`attempts`・`waits`
  （`task_ops::view` の一覧の欄）、終端でない task ごとの `GET /api/v1/tasks/{id}` の最後の問い（`question:` の blocked を含む）と最後の run の
  outcome から最後に返した理由（D2 の逆の関数と同じ規則で `RETURNED_PREFIX` の後ろ）、`GET /api/v1/inbox/items?project=<案件>` の
  開いている件（id・kind・題・source）。待ちは API が `task_ops::wait::task_waits` で計算した値をそのまま写し、Python で計算し直さない。
- 位置: `Trial.finish` の op `open_decisions_at_end` の隣（op `end` の前）と、`main` の `finally` の `trial.stop()` の前。今の `main` は
  `trial.stop()` の後で `note_open_decisions_at_end` を呼ぶので、終わりの記録の呼び出しを `trial.stop()` の前に移す（daemon が止まると
  API は読めない）。一時 DB は生の記録の写し（`open_decisions_at_end` の決定の行）にだけ使う。API が読めなければ `tasks` と `inbox` を
  null にし、`error` に理由を書く。
- 代役の照合（`APPROVAL_SUBJECT` と答える条件）と認可の問いへの扱い（答えない）は変えない。`collect_usage`・`pilot_gate.py`・
  `check_outcome.py` の数え方と、runbook の既存の『流した後に見るもの』の条件は変えない（新しい op の読み方を足すだけ）。
- 試験: `open_waits_at_end_` を名前に含む Python の試験で、end の種類ごと（例外で抜ける試行を含む）に op が daemon の停止と一時 DB の
  削除の前に書かれ、欄がそろうことを確かめる（unit open-waits）。
- 実装の補記（closeout）: 上の「読み方」と実装（unit open-waits の `scripts/dev/long-horizon-pilot/pilot_end.py`。driver.py は 2000 行の閾値にあるので
  兄弟の module に置いた）の違いを次に書く。一覧 `GET /api/v1/tasks?project=<案件>&status=<終端でない status>` は task の id を得るだけに使い、
  `status`・`attempts`・`waits`・最後の問い（`latest_question`）は task ごとの `GET /api/v1/tasks/{id}`（`TaskDetail`）から写す。最後に返した理由は、
  `TaskDetail.runs` のうち返しの印を持つ最後の run（最後の run とは限らない）の `outcome_text` の「。理由: 」の後ろ（`last_returned` の `run_id`・`reason`・
  `outcome_text`）。retry の上限の質問の run（`execution_scheduler::returned_cap_question`。返しの印を含まない）も書き手に返した run として読み、理由は
  その文の「返した理由: 」の後ろ（repair-1）。API の `latest_question`・`runs[].outcome_text` は接頭辞 `question: ` を除く。受信箱は `GET /api/v1/inbox/items?project=<案件>` の `items` を欄を選ばずにそのまま写す。`tasks` と `inbox` は欄ごとに読み、読めなかった
  欄だけを null にして `error` に「欄: 例外の型: 理由」を書く。controller の escalate の問い（`dispatcher/project_wake.rs` の `open_escalation` が書く
  notice `project_controller:escalate:<案件>:<問いの key>`）は通知（`GET /api/v1/notifications`）に出る notice で受信箱の件ではないので、`inbox` に入らない。
  controller の問いは今までどおり facts の `questions` と ops の `rules` で読む（runbook の『流した後に見るもの』）。
- 実装の補記（repair-2）: 例外で `main` を抜けた試行の op が raw に残らなかった（review の差し戻し）。ops の file `<out>/ops/<trial>.json` を書くのは
  `Trial.run()` の最後の `collect()` だけで、stdout の op の行は 200 字で切れ、driver の log を置く launcher の作業 dir は launcher の終わりに消える
  （pivot-fix7 の `open_decisions_at_end` も同じ形だった）。`main` は `trial.run()` が例外で抜けたときだけ、daemon の停止と一時 DB の削除の前に
  `pilot_end.save_ops_at_exit` を呼ぶ。これは `Trial.note_open_at_end` の後に ops の全文を `<out>/ops/<case>-<arm>-s<seed>.at-exit.json`
  （schema `celeris.long-horizon-pilot-ops-at-exit/1`）に書き、`note_open_at_end` が投げても書く。`run()` が最後まで走った試行は今までどおり `finish` が
  2 つの op を書き、`collect` が `<out>/ops/<trial>.json` を書く（`wait_end` の出口は全て `finish` か `die`）。launcher（`long-horizon-pilot-llm.sh`）は
  落ちた試行の driver の log も `<out>/ops/<case>-<arm>-s<seed>.log` に写してから止まる。collect の file の形・採点・`pilot_gate.py` は変えない。

### 却下した案

- worker の run の PATH を `followups_env` に入れる: followups の無効な run に PATH が渡らず、意味の違う env を 1 つにまとめる。
- launcher が bash で PATH を組んで strategy check を流す: worker の run の env を通らないので (a) を検出できない。
- 返した理由を `run_settlement` で次の run の入力に書く: run の終わりの処理に次の run の prompt の責務を持ち込む。正本は既存の event にある。
- `RunContext` に返した理由の欄を足し `interrupt` を別に残す: 欄の数の閾値を超え、直前の run についての欄が 2 か所に分かれる。
  `RunExtras` に WU の id を足して渡す: `RunExtras` も閾値を超えていて欄を足せず、WU は events の `running` への遷移から分かる。
- 違反の必須の一覧を `hint` に手で書き足す: serde の型と 2 つの正本になる。
- 旧 root の trigger の計算（`parent_checkpoint::triggers`・`project_snapshot::checkpoints`）から次の版の文書を外す: 走っている root の
  反証の trigger（D1.2）まで変わる。規則 9 の依頼文で文書 task を root の外に起票する: 文書の task の木の位置（子 task の予算・
  受信箱の辿り方）が変わり、他の場面に効く。

C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・評価器の prompt・rubric・`approval-item5.json`・上限・driver の `APPROVAL_SUBJECT`
の行は変えない。この付記の実装・検証で実 LLM を起動せず、本番を操作しない。本番への移行は closeout の記録 `pivot-fix8.md` にまとめる。
