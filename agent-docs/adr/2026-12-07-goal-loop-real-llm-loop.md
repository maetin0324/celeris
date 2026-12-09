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

