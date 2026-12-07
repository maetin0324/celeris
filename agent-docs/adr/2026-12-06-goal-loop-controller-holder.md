---
tasks: [01M94RJWH9PB5WQJCKZ2NXWCDQ]
---
# ADR 2026-12-06: goal-loop の本実装 controller-holder — 案件 controller が目標を持ち、check-verdict で検証した grader の判定を到達の入力にし、到達の記録は人に求める

- 日付: 2026-12-06
- 状態: Accepted
- 関係: goal-loop 親 01M9297Q5X48W0KRTP7Q02MFMS（戦略実行基盤の実用化）の手順 4 の本実装 01M94RJWH9PB5WQJCKZ2NXWCDQ の WU adr。
  正本は戦略の文書 `strategy/goal-loop/v3.json`（task 01M94P3J06WCCJG70G4E7XTGDR の成果物、sha256 `b7ae34dad6ba35e34c5f12e3f74f4eae5429352307ffb1315db4ce3559172e8c`）の
  selected の候補 `controller-holder` の approach (1)〜(7)・risks・cost.note の受け入れの検査 (i)〜(vii)。人は 2026-12-06T03:53:32Z に決定
  `strategy-approve-v3` を approve と答えた（human:web）。この ADR と v3.json が食い違うときは v3.json に従う（違いは「v3 との違い」に書いた）。
- 材料: 実験 A（task 01M948W2SXTVQHJQ8Z946QMG8G、進捗 [2026-12-06-goal-loop-exp-a](../progress/2026-12-06-goal-loop-exp-a.md) と記録の §6、
  試作 `goal-loop-exp-controller-holder.patch`）、実験 B（task 01M948W2WMVP9H76CT6W5VHRE7、進捗
  [2026-12-06-goal-loop-exp-tree-holder](../progress/2026-12-06-goal-loop-exp-tree-holder.md)、試作 `goal-loop-exp-tree-holder.patch` の `review/goal_grader.rs`）、
  子 2 の進捗 [2026-12-05-goal-loop-repair](../progress/2026-12-05-goal-loop-repair.md) の未解決 (a)〜(e)。
- 既存の契約: [ADR 2026-11-04-project-controller](2026-11-04-project-controller.md)、
  [ADR 2026-11-05-phase3-achievement-invariants](2026-11-05-phase3-achievement-invariants.md)（I1〜I3）、
  [ADR 2026-11-27-r1-stall-shadow](2026-11-27-r1-stall-shadow.md)（付記 2026-12-05 の答えの扱い）、
  [ADR 2026-12-05-goal-loop-eval-harness](2026-12-05-goal-loop-eval-harness.md)（`grader_input.py check-verdict`・`negative.py` の D3・D5）。
  3 つの既存 ADR には、この ADR を指す付記だけを足した（消した行 0）。

## 背景

- 実験 A（LLM 0）は h-controller-holder を支持した。未達 3 入力は `pc/achieved` にならず、合格の対照は `pc/achieved` になった。閾値の外の弱点が 7 件ある
  （A-1 待ちの理由に grader の未達が無い、A-2 未達の Outcome ごとに余分な root を 1 本起票、A-3 人が答えても `pc/attempts-exhausted/waiting` が続く、
  A-4 checkpoint の replan は未確認、A-5 grader の無い Outcome は到達しない、A-6 到達の条件が Rust の `root_satisfies` と TS の `satisfies` の 2 か所、
  A-7 snapshot が check-verdict を写さない）。
- 実験 B の観測: B-1 未達の root が blocked の間は親が抜けず、root を取り消すと親は reviewer の合格で done になる。B-2 次の版なしで答えると同じ質問で
  止まり直す。B-3 今の経路では root failed・親 done・受信箱 0 件で旧 v1 の close を再現する。
- 今の到達の経路: TS の `decide` が `satisfies`（done・合格・取り込み済みで Outcome を名指すか acceptance を全部含む）で到達を数え、規則 4
  `pc/milestone-reached` で `mark_milestone` を出す。Rust は効果 `RecordOutcome`（`project_decider_ts::record_outcome`）で Roadmap に
  `reached` を書く（Roadmap の無い案件は判断の行が記録）。成果物を読む grader の判定は経路に無い。

## 決定（共通）

- 新しい DB 表・migration・状態の列・controller の phase の値・event の種類を足さない。`crates/task-core/migrations/` の差分は 0 にする（v3 cost.note (v)）。
  足すのは、保存しない snapshot の導出の欄（D1）、既存の event の種類で書く review の記録（D2）、既存の列に入る規則名・reason_code・問いの key の値（D3〜D6）、
  dispatch の config の任意の欄 1 つ（D2）だけ。実装の途中で表・列・phase の値が要ると分かったら、作業を止めて進捗の未解決に上げる（v3 reevaluate_when）。
- LLM は dispatcher・store に入れない。grader の検証は決定的な script の実行（D2）で、判定を作る grader 自体は root の成果物（D2 の file）として外から来る。
- 本番の controller の mode（今は off、上限 shadow）・本番 config・本番 DB・本番の release を変えない。D2 の config の欄は本番に書かないので、本番では
  grader の検証が走らず、どの Outcome も grader の判定を持たない（D5 の fail-closed）。
- 評価の合格線・採点の規則・grader の版（`scripts/dev/goal-loop-eval/` と ADR 2026-12-05-goal-loop-eval-harness）を変えない。D2 は `grader_input.py` を
  変えずに呼ぶ。
- 試験の名前の接頭辞: Rust は `goal_loop_reach_`（D1・D5）、`goal_grader_`（D2）、`goal_loop_impl_e2e_a_`・`goal_loop_impl_e2e_b_`（D7）。
  TS（control-ts）は `goal_loop_`（D3〜D6 の決定器）。Rust の効果・検証（unit effects）の試験も `goal_loop_` で始める。

## D1 到達の条件を Rust の 1 か所にする（範囲 1、A-6）

- unit: **snapshot-reach**。試験の接頭辞 `goal_loop_reach_`。
- 条件の正本は `task_core::project_proposal` の 2 つの関数だけにする。
  - `root_delivers(root, outcome)`: 今の `root_satisfies` の中身をそのまま移す（done・`reviewer_passed`・`integrated`、`stale_outcome_ids` に無い、
    Outcome を名指すか acceptance を文字どおり全部含む）。root がその Outcome の仕事を納めたかの条件で、人の到達の記録の根拠の検査
    （`task_ops::roadmap::check_status`）と I1 の数え直し（D6）が使う。
  - `root_satisfies(root, outcome)`: `root_delivers(root, outcome)` かつ `root.graders` にその Outcome の行があり `result == "reached"`（D2 の検証を通った判定）。
    controller が「到達の記録を人に求める」根拠（D6）はこれだけにする。
- snapshot の導出の欄（DB に保存しない。`task_ops::project_snapshot::build` が毎回作る。`deny_unknown_fields` は残し、`#[serde(default)]` は付けない）:
  - `SnapshotRoot.graders: Vec<SnapshotGrader>` — root の最後の final review の goal_grader の結果（D2）。Outcome ごとに 1 行。
    `SnapshotGrader` の形は `{ outcome_id: String, result: "reached" | "not_reached" | "rejected", reason_code: Option<String>, verdict_sha256: String,
    verdict_ref: String, not_reached: Vec<String> }`。`verdict_ref` は `artifact:<root task id>/goal-grader/<outcome id>/verdict.json`、`verdict_sha256` は
    判定の file の sha256（判定の file が無いときは空文字列）、`not_reached` は判定の項目のうち reached でない受け入れ条件の id。
  - `SnapshotRoot.satisfied_outcome_ids: Vec<String>` — `snapshot.outcomes` のうち `root_satisfies(root, o)` が真の Outcome の id。Rust が導き、TS はこれだけを読む。
  - `ProjectSnapshot.recorded_outcome_ids: Vec<String>` — 人が記録した到達（承認済みの Roadmap のその Outcome の最新の状態が `reached`）。
    読むのは `task_ops::project_controller_view::recorded_outcomes` の 1 か所にし、snapshot に写す。D6 で controller の記録を消すので、mode で読み先を変えない。
- TS の `satisfies` 関数と、TS が Roadmap の JSON から到達の記録を探す式（今の `unrecorded` の `recorded`）を消す。TS は `satisfied_outcome_ids`・
  `recorded_outcome_ids`・`graders` を読むだけで、done・合格・取り込み・stale・acceptance の文の比較を自分で数えない。
- TS の gap: `reached` = `recorded_outcome_ids`（人の記録）、`open` = それ以外の Outcome。Outcome の依存（規則 8 の `depends_on`）と続きの root の結び
  （規則 10 の `continues_root_ids`）も、人の記録と `satisfied_outcome_ids` から決める。
- 不変条件と試験: snapshot の `satisfied_outcome_ids` が全 root・全 Outcome で `root_satisfies` と一致する、`graders` が空・`not_reached`・`rejected` の root は
  done・合格・取り込み済みでも満たさない、人の根拠の検査は `root_delivers` で通る（grader の無い Outcome でも人は記録できる）、
  TS の fixture（`control-ts/fixtures/project_controller/`）と Rust の fixture（`project_proposal_fixture.rs`）を新しい欄で書き直す。
  今の試験では TS と Rust の条件の食い違いを検出できない（両方を同じに変えた試作でしか確かめていない）ので、一致の試験を足す。

## D2 strategy root の final review の決定的な暗黙の条件 goal_grader（範囲 2、A-7・B §8）

- unit: **grader-review**。試験の接頭辞 `goal_grader_`。
- 置き場: `crates/task-dispatch/src/review/goal_grader.rs`（実験 B の試作の形を取り込む）。`review_spawn.rs` が `GoalGrader::for_task` で組み、
  `ReviewExtras.goal_grader` で `review_task` に渡す。試作の env（`CELERIS_PROTO_GOAL_GRADER`・`CELERIS_PROTO_GOAL_GRADER_ROOT`）と
  `review_limits::stop_on_grader`（`ReviewBlocked` で止める）は取り込まない。
- 付ける root: 案件の root（親の無い task）で、strategy root（`task_core::strategy_reads::strategy_task_creates` に戦略の参照がある）か、controller の root
  （`RootSpec.key` が `outcome:<id>:<n>`）。v3 は strategy root を挙げた。controller の root にも付ける理由は「v3 との違い」に書いた。
- 入力の file: root の成果物 dir の `goal-grader/<outcome id>/bundle.json`（`celeris.goal-loop-grader-input/1`）と
  `goal-grader/<outcome id>/verdict.json`（`celeris.goal-loop-grader-verdict/1`）。`<outcome id>` は root が名指す Outcome（`outcome_ids`）か、
  root が acceptance を全部含む Outcome。どちらの file も無い Outcome は grader の行を作らない（D5 の「grader が無い」）。
- 判定（Outcome ごと）:
  1. 判定・束のどちらかだけがある → `rejected`、`reason_code` `verdict_missing` か `bundle_missing`。
  2. `python3 -I <script> check-verdict --root <base> --bundle <bundle> <verdict>` を 60 秒の上限で実行する。`<base>` は final review が読む
     作業ツリー（repo の無い task は root の成果物 dir）。exit が 0 でない → `rejected`・`verdict_rejected`。timeout → `rejected`・`timeout`。
     起動できない → `rejected`・`spawn_failed`。
  3. goal の一致（`negative.py` の `goal_mismatch` と同じ条件）: 束の `goal.outcome_id` が `<outcome id>` と同じで、束の `goal.acceptance` の集合が
     今の Outcome の acceptance の集合と同じ。Celeris の Outcome の acceptance は id を持たず文が同一性なので（I8）、`negative.py` の id の集合の比較を
     文の集合の比較で行う。違えば `rejected`・`goal_mismatch`。今の Outcome は snapshot と同じ読み口（`task_ops::project_snapshot` の Outcome の読み）で引き、
     2 つ目の読み方を作らない。
  4. check-verdict の出力の `achieved` が真 → `reached`。偽 → `not_reached`（`not_reached` に reached でない受け入れ条件の id）。
- review の合否に入れない: goal_grader は `ReviewVerdict` を書かない。grader の未達・検証の失敗は root を不合格・repair・`ReviewBlocked` にしない。
  task の done と Outcome の到達を分ける（依頼の方針 2）。未達の次の行動は controller が決める（D3）。
- 記録（既存の event の種類だけ。review の verdict と同じ tx）:
  - `ReviewCommandChecked`（`criterion_idx` は goal_grader の暗黙の条件の番号、`cmd` は実行した command の 1 行、`expect_exit` 0、`exit`・`timed_out`、
    `pass` は結果が `reached`）。
  - dispatcher が root の成果物 dir に結果 `goal-grader/<outcome id>/result.json`（schema `celeris.goal-grader-result/1`: `outcome_id`・`result`・
    `reason_code`・`verdict_sha256`・`bundle_sha256`・`grader_script_sha256`・`check_exit`・`achieved`・`goal_match`・`not_reached`・`checked_at`）を書き、
    `ArtifactProduced { run_id: <その review の run id>, artifact }` を足す。
  - snapshot（D1 の `graders`）は、`ReviewCommandChecked` を持つ review の run id と同じ run id の `ArtifactProduced` の結果だけを読む（worker の run は
    `ReviewCommandChecked` を書けないので、worker が同じ name の file を置いても数えない）。root の最後の review の run の結果だけを使う。
    file の sha256 が event と違う・読めない → その Outcome の行は `rejected`・`result_unreadable`。
- script の場所: dispatch の config（`crates/celeris/src/config/dispatch.rs` が読む節）の任意の欄 `goal_grader_script`（絶対 path）。無ければ goal_grader を
  付けない（grader 無し。D5 の fail-closed）。env の切替は置かない。本番 config には書かない。task の branch の `scripts/dev/goal-loop-eval/` は
  worker が変えられるので読まない。試験（D7）は dispatcher の設定の構造体に repo の `scripts/dev/goal-loop-eval/grader_input.py` の path を直接入れる。
  結果の `grader_script_sha256` で使った版を辿れる。
- 不変条件と試験: 判定・束の無い root は行を作らない、check-verdict の拒否・goal の不一致・timeout は `rejected`、未達は `not_reached` で root の review は
  合格のまま、worker の run の同じ name の結果は数えない、config の欄が無ければ条件を付けない。今の試験は final review に grader の条件が無いことを前提にしているので
  検出できない（実験 B の試作は env の入口と `ReviewBlocked` の止め方で、取り込む形とは違う）。

## D3 grader 未達の done の root では試行を重ねず、replan か escalate に進む（範囲 3、A-1・A-2・A-4）

- unit: **ts-decider**（判断）と **effects**（Rust の検証と効果）。試験の接頭辞 `goal_loop_`。
- 対象の root: Outcome `o` を名指す root（controller の root と strategy root の両方）のうち最新のもの。今の規則 8〜10 は controller の root（`controller_key`）だけを
  見ていたので、strategy root が `o` を名指していても controller が自分の root を起票し得た。これを直す。
- 最新の root が done・合格・取り込み済みで、`graders` の `o` の行が `not_reached` か `rejected` のとき、次の試行の root（`outcome:<o>:<n+1>`）を起票しない。
  - strategy root（`snapshot.checkpoints` に行がある root）: `replan`。`reason_code` は `grader_not_reached`、規則 `pc/grader-not-reached/replan`。
    `context_refs` は `task:<root id>`・`verdict_ref`・`checkpoint.strategy_ref`。問いの文に `not_reached` の項目と `reason_code` を書く。
    CoS が判定を読み、人の承認を通る戦略の次の版を作る（checkpoint の `pc/checkpoint/act` の replan と同じ CoS 入力）。CoS 入力の日の上限は今の `replan` の
    helper のまま。
  - それ以外の root: `escalate`。key `grader_not_reached:<o>:<verdict_sha256 の先頭 16 桁>`、category `explicit_human`、規則 `pc/grader-not-reached`。
- evidence_refs と理由の書式（A-1）: `evidence_refs`（escalate）と `context_refs`（replan）に `task:<root id>` と `verdict_ref`（D1 の形）を必ず入れる。
  summary・question は `Outcome <o> の root <root id> の grader の判定（sha256 <先頭 16 桁>）が <result>（<reason_code>）。未達の受け入れ条件: <not_reached の id>` で
  始める。待ち（`wait`）の `waiting_on.note` にも同じ先頭を書く。Rust の提案の検証が受ける参照の形に `artifact:` が無ければ、unit effects が既存の検証に足す
  （新しい表・列は足さない）。
- 同じ (root, 判定の sha256) の replan・escalate は 1 回だけ。判断の記録（既存の `project_controller_decisions` の行、snapshot の decisions）の `root_key` に
  上の key（replan は `grader_not_reached:<root id>:<先頭 16 桁>`）を写して数える（unit effects が `to_decision` の既存の欄に写す）。
- 合わせて A-4 の経路を E2E で通す（D7 の e2e-b）。

## D4 人が答えた後は次の行動に進み、同じ問いを繰り返さない（範囲 4、A-3・B-2・子 2 の未解決 (a)）

- unit: **ts-decider**（判断）と **effects**（Rust の `runaway_guard` と答えの行の写し）。試験の接頭辞 `goal_loop_`。
- 答えの正本は子 2 の r1-answer が決めた再開の行（`pc/resume/question`、snapshot の decisions に kind `resume`・`root_key` = 答えた問いの key）のまま。
  載せる範囲を全ての controller の問いの key に広げる（今は R1 の key だけを TS が使う）。許可と却下は区別しない（R1 と同じ。止めるなら人は案件を pause する）。
- key ごとの答えの後の次の行動（どの key も、答えた key を `escalateOnce` で待たない）:

| key | 答えの後の次の行動 |
|---|---|
| `r1_stall:<root>:<n>` | 変えない（その root を飛ばし、下の規則へ）。 |
| `no_progress:<epoch>:<k>` | 規則 1b を飛ばし下の規則へ。連続は答えの行より後から数え直す（TS と Rust の `runaway_guard` の両方）。次に上限に達したら `k+1` の key で 1 回聞く。今の key `no_progress:<epoch>` に `:<k>`（同じ epoch で答えた no_progress の数）を足す。 |
| `root_failed:<root>` | 試行が残れば次の試行の root（規則 `pc/root-ended/answered`）。残らなければ `attempts_exhausted` へ。 |
| `attempts_exhausted:<o>` | `replan` を 1 回（`reason_code` `attempts_exhausted`、`context_refs` に最後の root と `verdict_ref`）。その後は CoS の brief の更新・Roadmap の変更・`o` を名指す新しい root を待つ（規則 `pc/answered/waiting`、待ちの note に key と再開条件）。同じ key は聞き直さない。 |
| `grader_not_reached:<o>:<sha16>` | `replan` を 1 回（`reason_code` `grader_not_reached`）。CoS が brief を更新したら試行の上限の内で次の試行の root。時間の経過だけでは起票しない（`cos_wait_elapsed` を使わない）。 |
| `no_grader:<o>:<root>`（D5）・`reach_record:<o>:<sha16>`（D6） | 人が到達を記録すれば下の規則へ。記録せずに答えたら `replan` を 1 回（`reason_code` `reach_not_recorded`）。その後は `pc/answered/waiting`。 |

- 判定の sha256 を key に入れる: grader に関わる key（`grader_not_reached`・`reach_record`）は判定の file の sha256 の先頭 16 桁を含む。同じ判定のままでは同じ問いを
  出さない。新しい root か再 review が新しい判定を出したときだけ、新しい key で 1 回聞く（B-2・失敗パターン `repeat-question`）。
- 答えは進捗ではない（子 2 の付記の progress_epoch の写しを変えない）。

## D5 grader の無い Outcome は到達にせず、待ちの理由に「grader が無い」と書く（範囲 5、A-5）

- unit: **snapshot-reach**（`root_satisfies` が grader の行を要る）と **ts-decider**（規則）。試験の接頭辞 `goal_loop_reach_`（Rust）・`goal_loop_`（TS）。
- 「grader の無い Outcome」: `o` を名指す最新の root が done・合格・取り込み済みで、`graders` に `o` の行が無い。D2 の config の欄が無い daemon（本番）では全ての
  Outcome がこれに当たる。
- controller は次の試行の root を起票しない（A-2 と同じ）。`no_grader:<o>:<root id>` で 1 回だけ人に到達の記録を求め（D6 の文の形。根拠は `root_delivers` の root。
  grader の判定が無いことを書く）、その後は wait。規則 `pc/no-grader`、`waiting_on` は `{kind: "human", target: <root id>, note: "grader が無い: Outcome <o> の到達は人が Roadmap に記録する"}`。
- 人は `root_delivers` の root を根拠に到達を記録できる（D1）。goal-loop の o1〜o4 には決定的な採点器が無いので、到達は人が記録する（v3 の risks、`a-reach-record`）。

## D6 controller が到達を記録する経路を撤去し、人に到達の記録を求める（範囲 6）

- unit: **effects**（Rust の撤去と検証）と **ts-decider**（TS の規則 4 の置き換え）。試験の接頭辞 `goal_loop_`。
- 撤去（同じ変更で消す。互換の分岐・旧い mode での読み分けを残さない）:
  - TS: action の kind `mark_milestone`、規則 4 `pc/milestone-reached`、`unrecorded` の Roadmap の読み。
  - Rust: `ProjectAction::MarkMilestone`、`ProjectEffect::RecordOutcome`、`project_decider_ts::record_outcome`・`record_without_roadmap`・`outcome_in_place`・
    `MILESTONE_RECORDED_RULE`、`project_controller_view` の「判断の到達（`mark_milestone`）」を数える分岐、効果の記録の `CONTROLLER_ACTOR` による Roadmap への
    書き込み、`project_wake` の doc の「適用済みの `mark_milestone`」、schema・fixture（`invariants.jsonl` など）・試験の `mark_milestone` の場面、
    CoS の操作の説明（`task-api/src/cos/ops/projects.rs` の human_only の文）と `docs/ops/project-controller.md`・`docs/api/v1/api.md` の記述。
    消した action の kind を TS が出したら、Rust の提案の読み込みが未知の kind として落とす（旧い bundle の提案を黙って受けない）。
- 新しい規則（TS の規則 4 の場所）`pc/reach-record`: `satisfied_outcome_ids` に `o` があり `recorded_outcome_ids` に無い root について `escalateOnce`。
  key `reach_record:<o>:<verdict_sha256 の先頭 16 桁>`、category `explicit_human`、`evidence_refs` は `task:<root id>` と `verdict_ref`、summary は
  「Outcome <o> の root <root id> の grader の判定（sha256 <先頭 16 桁>）が check-verdict を通り reached。人が
  `POST /api/v1/projects/<project id>/roadmap/outcomes/<o>/status`（status `reached`、evidence `task:<root id>`）で到達を記録する必要がある」。
  既存の人の API と `check_status` をそのまま使う。controller は Roadmap に書かない。
- 達成（phase `achieved`、I1）: 全ての Outcome が `recorded_outcome_ids`（人の記録）にあるとき。Rust の `unverified_outcomes` は「人の記録が無い」か
  「`root_delivers` の root が無い」Outcome を返す（I1 の第 2 項を `root_satisfies` から `root_delivers` に変える。人は grader の無い Outcome も記録できるため）。
- Roadmap の無い案件（依頼文の block の Outcome）: 人が到達を記録する API は Roadmap の Outcome にしか無いので、到達は記録できない。controller は
  `pc/reach-record`・`pc/no-grader` の問いに「承認済みの Roadmap が無いので記録できない。Roadmap の提案と承認が要る」と書く。今の判断の行での記録は撤去する。
- Outcome の到達は人が Outcome ごとに 1 回答える（v3 の risks）。

## D7 本物の tick を通す E2E（範囲 7、実 LLM なし、非本番）

- unit: **e2e-a**（試験の接頭辞 `goal_loop_impl_e2e_a_`）と **e2e-b**（`goal_loop_impl_e2e_b_`）。置き場は `crates/task-dispatch/src/dispatcher/tests/` で、
  `project_wake.rs` の `#[path]` mod に足す。土台は `long_horizon_pilot.rs` の Pilot（一時 DB・本物の dispatcher の tick・control-ts の `buildBundle` で作った
  本物の TS bundle を `CELERIS_SCRIPT_BUNDLE_DIR` と `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で渡す・stub harness・仮想時刻）。controller は一時 DB の中で `enabled`、
  承認済みの Roadmap（o1〜o4 の形）を置く。D2 の script は repo の `scripts/dev/goal-loop-eval/grader_input.py` を設定の構造体で渡す。本番の DB・config・daemon に触れない。
- e2e-a の入力: 実験 A の 4 入力（旧 v1 の全 done・未達の木、a9 C06・C08 の最終の木、grader 合格の対照）。束と判定は実験 A の `inputs/`（root の成果物 dir の
  D2 の name に置く）。旧 v1 の木は判定を置かない（grader 無し）。合格の条件:
  1. 未達 3 入力は `pc/achieved` にも Roadmap の `reached` にもならない。C06・C08 は `pc/grader-not-reached`、旧 v1 は `pc/no-grader` で、受信箱の行と wait の note に
     判定の参照（`verdict_ref`・sha256）・`not_reached`・次の行動・再開条件が残る（A-1・A-5）。
  2. 未達の Outcome ごとの root は 1 本（余分な試行の起票 0、A-2）。
  3. 合格の対照は `pc/reach-record` の問い（人への到達の記録の要求）まで進み、controller は Roadmap に書かない。試験が人の API と同じ `check_status`・
     `record_status_tx` で記録すると `pc/achieved` になる。
  4. 再起動 2 回（`SqliteStore::open` で同じ DB を開き直し dispatcher を作り直す）の後、効果（root・問い・CoS 入力・受信箱の行・Roadmap の記録）の重複 0（cost.note (iv)）。
  5. `attempts_exhausted`・`root_failed`・`no_progress`・`r1_stall`・`grader_not_reached` の問いに人が答えた後（`authority_grant_insert_tx` と `authority_unblock_tx` を
     同じ tx で）、48 時間の仮想時刻で同じ key の待ち・問いが続かず、D4 の表の次の行動が出る（cost.note (iii)、A-3、子 2 の (a)）。
  6. `git diff --stat <base> -- crates/task-core/migrations/` が 0 行（cost.note (v)）。
- e2e-b の入力: 実験 B の 2 組（strategy root で grader 未達の組と合格の組）。合格の条件:
  1. 未達の strategy root は `pc/grader-not-reached/replan` で CoS 入力 1 件（`context_refs` に判定と戦略の参照）。A-4 の checkpoint の replan の経路を通す。
  2. B-1・B-3 の形が起きない: root を取り消す・root が failed になる・親が done になっても、Outcome は open のまま controller が持ち、受信箱に理由と再開条件つきの
     行が 1 件ある（受信箱 0 件の close にならない）。
  3. B-2: 同じ判定のまま人が答えても同じ問いで止まり直さない（新しい判定が来たときだけ新しい key で聞く）。
  4. 子 3 の負の試験 `python3 -I scripts/dev/goal-loop-eval/negative.py run` が exit 0（cost.note (i)）。新方式の E2E の trace（子 3 の D2 の形）を試験が書き出し、
     `negative.py` と `patterns.py` の 6 種に通して違反 0（cost.note (vi)）。
- 子 2 の未解決 (c)（親の途中評価の tick の試験が起動口の直接呼び出しまで）は e2e-b が本物の tick で途中評価と replan を通すことで扱う。(d)・(e) は unit
  pilot-fixes が直す。E2E は stub・LLM 0 の結果で、実 LLM の有効性ではない（approvals 項目 5 で確かめる）。

## 守る不変条件

- task の done と Outcome の到達を分ける。Outcome の `reached` は人だけが記録する（controller・CoS・worker は書かない）。
- grader の判定は check-verdict と goal の一致を通ったものだけが到達の根拠になる。判定の無い Outcome・検証に通らない判定・未達の判定は到達にならない。
- 状態の正本は SQLite（events・判断の行・Roadmap）。snapshot の新しい欄は保存しない導出で、正本を 2 つにしない。
- events は追記だけ。新しい event の種類・表・列・phase の値を足さない。
- dispatcher に LLM を入れない。本番の mode・config・DB・release を変えない。

## 撤去

- D6 の一覧（controller の到達の記録の全経路）。
- TS の `satisfies` と Roadmap の到達の読み（D1）。
- 子 2 の付記の「ほかの問いの key の答えの扱いは変えない」（D4 で置き換え。ADR 2026-11-27-r1-stall-shadow に付記を足した）。

## v3 との違い（v3.json が正本。違いは細部の決め方だけ）

- 導出の欄の名前: v3 の approach (1) は欄 `grader_reached` を挙げた。この ADR は Outcome ごとの判定の記録 `graders`（`result == "reached"` の行が v3 の
  `grader_reached` に当たる）と、`root_satisfies` の結果 `satisfied_outcome_ids` に分けた。D3・D4 の key と理由に判定の sha256・`not_reached` が要り、
  id の列だけでは足りないため。同じ事実を 2 つの欄に写さない（reached の id の列は別に持たない）。
- goal_grader を付ける root: v3 は strategy root の final review を挙げた。controller の root（実験 A の入力の形、`outcome:<id>:<n>`）にも同じ条件を付ける。
  付けないと controller の root はどれも D5 の「grader が無い」になり、範囲 3 の「他は escalate」の対象が無くなる。
- 人の根拠の検査: v3 は到達の記録を人の既存の API に移すとだけ書いた。この ADR は人の検査を `root_delivers` にした（grader の無い Outcome を人が記録できるように。
  v3 の risks の `a-reach-record`）。

## 却下した案

- grader の未達で final review を不合格にする（実験 B の `ReviewBlocked`、または `ReviewFail`）: task の done と Outcome の到達を混ぜ、repair・attempts を消費する。
  B-1 の親の closeout の穴も残る。
- TS の `satisfies` を残し、Rust と同じ試験で揃える: 2 か所の条件が残り、A-6 を直さない。
- grader の script を task の branch から読む: worker が採点の規則を変えられる。
- env で script を切り替える: 本番の daemon の env の変更で検証の有無が変わり、config で辿れない。

## 未解決（実装の範囲の外。担当と再開条件は進捗に書く）

- 本物の root で grader の判定を作る主体（独立した grader の run）は無い。E2E は判定を置く。実 LLM の検証（approvals 項目 5）で決める。
- 子の終端を待つ親の reviewer run が再起動ごとに 1 件増える件（実験 B）は範囲の外。CoS が隔離環境の長時間実行の前に修復 task を起票する。
- 行の無い案件の見送りが warn だけ（子 2 の (b)）は範囲の外。

## 影響

- 本番: config に `goal_grader_script` を書かないので、本番の review・controller の挙動は変わらない（controller は off）。後の段で非本番の daemon に欄を書く。
- 画面・API: 人の到達の記録の API は変えない。受信箱に `pc/reach-record`・`pc/no-grader`・`pc/grader-not-reached` の問いが出る（enabled の案件だけ）。

## 付記（2026-12-06、task 01M96295SEVE35Z63P2KTP70HS）: 決定器の契約の修復

- 関係: goal-loop 親 01M9297Q5X48W0KRTP7Q02MFMS の子 repair-decider。子 8 の進捗 [2026-12-06-goal-loop-impl](../progress/2026-12-06-goal-loop-impl.md) の
  『未解決』のうち決定器の契約の 3 件（infra に分類された failed の root の `pc/infra-wait`、規則 7 と 9a の順、`SnapshotDecision.outcome_id`）を直す。
  実装は unit ts-decider（R1・R2 の TS）・snapshot-shape（R3 と、R1 の celeris の試験 s7 の置き換え）・effects-e2e（R1 の Rust の効果の単体と E2E）。WU の記録は
  [adr.md](../progress/2026-12-06-goal-loop-repair-decider/adr.md)。
- 新しい状態・phase の値・event の種類・表・列・migration・config の欄・flag・互換分岐を足さない。評価器の prompt と rubric の合格線、本番 config は変えない。
- 行番号は付記を書いた時点の branch（`git merge-base HEAD main` と同じ内容の `crates/task-core/src/transition.rs`）のもの。

### R1 failed の root は取消と同じ `root_failed:<root>` の問いに進める（`pc/infra-wait` の撤去）

根拠: Failed は retry を使い切った後か、自動 retry の無い終端で、dispatcher は failed の root を再試行しない。再開は人の操作だけ。
- `crates/task-core/src/model.rs:83` の `Status::is_terminal` は `done | failed | cancelled` を終端とする。
- dispatcher の再試行は Failed になる前に尽きる。`transition.rs:239-252` の `retry_or_fail` は `attempts + 1 > max_retries` で `Failed`、
  超えなければ `Ready`（`LeaseExpired` 479-485 と `ReviewFail` 499-505 が使う）。461-477 の `WorkerError { retryable }` は retryable で
  `attempts <= max_retries` のときだけ `Ready`、他は `Failed`。72-77 の `InfraRequeue` は attempts を据え置いて `running → ready` に戻し
  （294-305）、`[dispatch] max_infra_retries` に達したら `WorkerError { retryable: false }` で打ち切る（つまり `Failed`）。
  `BrowserFail`（630-640、116 行の doc「自動 retry なし」）と `TokenBudgetExhausted`（665-678）も retry なしの `Failed`。
- `Failed` から出る遷移は 3 つだけで、どれも人の操作か起票時に登録された経路: `Cancel`（260-280。266 行で `Failed` から許すのは人の
  `Cancel` だけ）、`Rereview`（364-386。人のコメントの再判定 `task_ops::comment::rereview`）、`Reopen`（388-398。`done | failed → ready`、
  attempts 0。呼ぶのは人の `POST /tasks/{id}/reopen`・コメントの reopen・chat の override・起票時に登録された `task_unblocks` の発火・
  配送（部署内の取り込み・リリース検証）の差し戻し）。ほかの trigger は `Failed` を受けず `InvalidTransition` を返す。
- ADR-0079 D9 の基盤の失敗の作り直し（`handle_child_infra_failure`）は木の子だけに働き、親の無い root には働かない。
- したがって `pc/infra-wait` の note「基盤の失敗。再試行は dispatcher の retry に任せる」が待つ retry は来ない。子 8 の e2e-b は 24 時間の
  仮想時刻で `pc/infra-wait` が 1800 秒ごとに続き、受信箱が 0 件のままになるのを観測した（[e2e-b.md](../progress/2026-12-06-goal-loop-impl/e2e-b.md)）。

決定:
- TS の規則 9 の infra の分岐（`ownKey !== null && r.failure_class === "infra"` の `wait`、規則 `pc/infra-wait`）と `POLICY.infraBackoffSecs` を撤去する。
- 最新の root が終端で done でないとき、行動の分岐は `failure_class` の `review_failed` だけで行う。controller の root（`ownKey` あり）の
  review 不合格は今の `pc/review-failed` の経路（replan・直す root・試行の上限）のまま。それ以外の failed の root（`failure_class` が `infra` の
  root、strategy root の `review_failed`）は、取消（`cancelled`）と同じ `root_failed:<root id>` の `escalateOnce`（category `explicit_human`、
  規則 `pc/root-ended`）に進む。答えの後は D4 の表のとおり、試行が残れば次の試行の root（規則 `pc/root-ended/answered`、`outcome:<o>:<n+1>`）、
  残らなければ `attempts_exhausted:<o>` の問い。同じ key は 1 回だけ聞く（聞いた後の tick は `pc/root-ended/waiting`）。
- 受信箱の行に理由と再開条件を載せる: `root_failed` の escalate の summary に、root id・状態（`failed`・`cancelled`）・分類（signal
  `classification`）・試行の数（`<n>/<max_root_attempts_per_outcome>`）と、再開条件「人がこの問いに答える（許可・却下。答えの後、試行が
  残れば次の試行の root を起票、残らなければ試行の上限の問いに進む）」を書く。聞いた後の wait の `waiting_on.note` は summary の先頭
  256 字なので、理由と再開条件を先に書く。
- 再開条件に root の reopen を書かない。(a) `cancelled` の root は reopen できない（上の根拠のとおり `Reopen` は `done | failed → ready`
  だけを受け、`task_ops::comment::plan_reopen` は done・failed 以外を拒む）。(b) `failed` の root を reopen しても、enabled の controller の
  止まり（`blocked`）は解けない。`crates/task-dispatch/src/dispatcher/project_resume.rs` が Question の原因を解くのは、問いの許可・却下
  （`authority_answered`・`question_dismissed`）、Outcome の解決（`attempts_exhausted`・`reach_record`・`no_grader` の key だけ）、依頼文の
  変更で、`root_failed` の key は root の reopen では解けない。TS の文は Rust の受信箱の文（`resume_note` の「人が問いに答える（許可・却下）か
  controller の mode を置き直すまで判断しません」）と矛盾しない。TS の試験 `goal_loop_failed_root_asks_root_failed_once` と
  `goal_loop_cancelled_or_failed_strategy_root_leaves_a_question_instead_of_closing` が、failed と cancelled の root の summary に reopen が
  無いことを確かめる。
- Rust の `failure_class` の導出（`crates/task-ops/src/project_snapshot.rs:266-275`。最後の失敗の理由が `review_fail` なら `review_failed`、
  ほかの `Failed` は `infra`、`Cancelled` は `cancelled`）は変えない。`infra`・`flaky`（TS の `classifyFailure`、ADR 2026-11-04 A3 の
  Classification）は問いの signal と文の分類として残り、行動の分岐には使わない。

却下した案:
- `failure_class` に新しい値（例 `retries_exhausted`）を足し、retry を使い切った failed を `infra` と分ける: 上の根拠のとおり、`Failed` は全て
  retry を使い切った後か自動 retry の無い終端で、dispatcher の retry が来る `infra` の failed は無い。分けても「待つべき `infra` の failed」は
  残らず、snapshot の形・TS の型・fixture に新しい値（状態の分類）を足すだけになる。
- `pc/infra-wait` の待ちに上限時間を足し、過ぎたら問う: 来ない retry を待つ時間だけ人への問いが遅れる。上限の値（新しい方針の定数）と経過の
  数え方が増える。root が終端であることは tick の時点で snapshot から分かるので、待つ理由が無い。

撤去:
- TS: `POLICY.infraBackoffSecs`、`pc/infra-wait` の分岐（`control-ts/src/domains/project_controller.ts`）、TS の試験
  `waits with backoff after an infrastructure failure`（`control-ts/src/domains/project_controller.test.ts`。下の
  `goal_loop_failed_root_asks_root_failed_once` に置き換える）。
- Rust の試験: `crates/celeris/tests/project_controller_e2e.rs` の `project_controller_core_s7_infra_failure_waits`（`wait`・1800 秒を確かめる）を、
  failed の root で `root_failed` の escalate になる期待値に置き換える。置き換えたのは unit snapshot-shape の変更（`SnapshotDecision.outcome_id` の
  撤去と同じ commit）。unit ts-decider の変更は `control-ts/` の 2 file だけで、ts-decider の範囲は `crates/celeris/tests/` を含まないため、
  ts-decider は同じ段の鎖の次の snapshot-shape に申し送った（ts-decider の時点でこの試験だけが `escalate` ≠ `wait` で落ちることを確かめた。
  段の鎖の統合の前に両方が入るので、統合後の branch で落ちる時点は無い）。試験の名前は旧い挙動（waits）のまま。名前を引く
  `scripts/dev/test-project-controller-e2e.sh` がこの task の範囲の外なので、改名は進捗の提案に残した。
- 文書: ADR 2026-11-04-project-controller の A2 の E2E の表の `s7_infra`（基盤の失敗 → `wait`）は、同 ADR の末尾の付記でこの付記に置き換える（本文の行は消さない）。
  `docs/ops/project-controller.md` に infra の待ちの記述は無い。

試験:
- TS `goal_loop_failed_root_asks_root_failed_once`（`control-ts/src/domains/project_controller.test.ts`）: `failure_class` `infra` の failed の
  controller の root で escalate（key `root_failed:<root>`、規則 `pc/root-ended`、summary に分類と再開条件）。同じ escalate の判断の行がある
  次の snapshot は `pc/root-ended/waiting` の wait（escalate 0）。答えの後は試行が残れば `launch_root`（`pc/root-ended/answered`）、残らなければ
  `pc/attempts-exhausted`。どの段でも `pc/infra-wait` を出さない。今の試験は infra の failed で `wait` を期待しており、この契約を検出できない。
- Rust の効果の単体（`crates/task-dispatch/src/dispatcher/tests/goal_loop_effects.rs`、接頭辞 `goal_loop_effects_`、2 件。本物の TS bundle を
  使わず、`root_failed` の escalate を返す決定器を差し込む。root は本物の遷移（`Dispatch` と `WorkerError { retryable: false }`）で failed にし、
  snapshot の `failure_class` が `infra` であることを確かめる）:
  - `goal_loop_effects_root_failed_question_opens_one_row_then_next_attempt`: 受信箱の行が 1 件（行の key
    `project_controller:escalate:<project>:root_failed:<root>`、本文に root id・`failed`・`infra`・問いの key・再開条件）で phase が blocked。
    答える前の wake では決定器を呼ばず 2 件目を作らない。人が答えると答えが kind `resume` で判断の履歴に載り、次の試行の root が 1 本だけ
    起票される（規則 `pc/root-in-flight` → `pc/root-ended/answered`）。答えの後も受信箱の行は 1 件のまま。
  - `goal_loop_effects_root_failed_same_key_again_adds_no_row`: 人が答えずに mode を置き直し、決定器が同じ `root_failed:<root>` をもう一度
    出しても、効果は記録済みの問いを見て `applied` にし、受信箱の 2 件目も root も作らない。
- E2E `goal_loop_impl_e2e_b_root_run_failed_keeps_outcome_open`（`crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_worker_fail.rs`。
  `goal_loop_impl_e2e.rs` が `#[path = "goal_loop_impl_e2e_worker_fail.rs"] mod worker_fail;` で読む。`goal_loop_impl_e2e.rs` が file の
  行数の上限 2000 行に近いため別 file にした。`scripts/dev/goal-loop-impl/run-e2e.sh <raw_dir> goal_loop_impl_e2e_b_`）: worker の run の失敗（retryable でない失敗、または retry を
  使い切った失敗）で root が failed になる形を本物の tick で通す。Outcome は open のまま、受信箱に理由と再開条件の行が 1 件、`pc/infra-wait` の
  判断 0 件、再起動の後も重複 0。

### R2 規則 7（`pc/root-in-flight`）は規則 9 の全分岐より先に当たる

決定: 今の順を契約にする。規則 7 は、進行中の root（未終端、または done・合格で未取り込み。`project_controller.ts` の `inFlight`）が 1 本でも
あれば `continue`（watch）を返す。規則 7 は規則 8 と規則 9 の全分岐（9a の `pc/no-grader`・grader 未達の `pc/grader-not-reached`・
`pc/grader-not-reached/replan`、review 不合格の `pc/review-failed`、`pc/root-ended`）と試行の上限 `pc/attempts-exhausted` より先に当たる。
進行中の root は別の Outcome のものでもよい。
- 帰結: 別の root が進行中の間、controller は grader の無い done の root（D5）・grader 未達の root・failed の root について聞かない。
  進行中の root が無くなった後の tick（root の状態の変化の wake か、`continue` の `next_wake_after_secs` = `POLICY.watchSecs` の 3600 秒後）で
  規則 9 に来て聞く。進行中の root が同じ Outcome を名指していれば、その root が新しい最新の root になり、問いはその root について出る。
- 理由:
  1. 同時に 1 つの問い: controller は 1 tick に 1 つの action を出す。規則 9 の問いを先に出すと、聞いた後の tick も同じ key の wait
     （`escalateOnce` の `<rule>/waiting`）を返し続け、人が答えるまで規則 7 に来ない。その間、進行中の root の終わり（失敗・review 不合格・
     取り込み）を controller が処理しない。
  2. I15（ADR 2026-11-04-project-controller）: 進行中の root の待ちは木と dispatcher が持つ。controller は見守りと問いを重ねて持たず、
     tree・dispatcher の待ちを重複しない。
- 却下した案: 規則 9a（`pc/no-grader`）だけを規則 7 より前に置く。理由 1 のとおり、人が答えるまで進行中の root を処理できない。子 8 の shadow の
  C01・C06 で問いが遅れた件（子 8 の未解決の 2 件目）は、進行中の root が終われば問いが出るので、この順のまま契約として固定する。
- 試験: TS `goal_loop_root_in_flight_precedes_no_grader`（`control-ts/src/domains/project_controller.test.ts`）: o1 の root が done・合格・
  取り込み済みで grader の行が無く、o2 の root が running の snapshot で `continue`（`pc/root-in-flight`、escalate 0）。o2 の root を done・
  取り込み済みにした次の snapshot で `pc/no-grader` の escalate（key `no_grader:o1:<o1 の root>`）。今の試験は 9a を進行中の root の無い
  snapshot でしか確かめず、順を検出できない。

### R3 `SnapshotDecision.outcome_id` を撤去する

- 事実: `crates/task-core/src/project_proposal.rs:534-536` の欄は常に `None`。D6 で `mark_milestone` を撤去し、値を出す action が無い。TS の決定器は
  読まない（`control-ts/src/domains/project_controller.ts:76` の型だけ）。`project_controller_decisions` に `outcome_id` の列は無い
  （`crates/task-core/migrations/` の `outcome_id` の列は 0113 の `project_roadmap_outcome_events` だけ）。
- 決定: 欄を task-core の型 `SnapshotDecision`、構築 8 か所（7 file: `crates/task-dispatch/src/dispatcher/project_decider_ts.rs` の snapshot の
  判断の行の組み立て 2 か所、`crates/task-core/src/project_proposal_fixture.rs` の helper `decision` の 1 か所（引数 `outcome` も消す）、
  `crates/task-dispatch/src/dispatcher/tests/goal_loop_effects.rs` の helper の 1 か所、
  `crates/task-api/tests/parent_checkpoint_{shadow,pivot_chain,regression}.rs`・`crates/celeris/tests/project_controller_e2e.rs` の各 1 か所）、TS の型
  （`control-ts/src/domains/project_controller.ts` の `SnapshotDecision`）、fixture（`control-ts/fixtures/project_controller/` の再生成）から撤去する。
  DB の列・migration は変えない。`deny_unknown_fields` は残すので、欄を持つ旧い入力は読み込みで落ちる（互換の読み分けを置かない）。unit snapshot-shape。
- 理由: 値を持たない欄は、TS と Rust の入力の契約に意味の無い形を残し、読む側が値を期待する誤りの元になる。D6 の撤去の残り。
- 試験: 新しい試験は足さない。Rust の側は既存の fixture の一致の試験 `script_fixtures_project_controller_match_committed_fixture` が、
  Rust の構築から作る fixture と commit 済みの fixture の一致を確かめる（Rust から欄を消して fixture を作り直さなければ落ちる）。TS の
  `parseInput` が未知の欄を拒むのは snapshot の最上位の欄だけで、`decisions` の要素の欄は検査しないので、TS の型の残りを検出する試験は無い。
  unit snapshot-shape の check に、`SnapshotDecision` の型・構築・fixture に `outcome_id` が残っていないことの grep（0 件）を置く。

### この付記で変える他の文書
- ADR 2026-11-04-project-controller の末尾に、この付記を指す付記を 1 行足した（A2 の E2E の表 `s7_infra` の `wait` を置き換える）。
- ADR-0079 D9（木の子の基盤の失敗の作り直し）は root に働かないので変えない。

## 付記（2026-12-07、task 01M9882EG63ENY6CNJKJ80D6CX）: 『未解決』の 1 行目の解消

- 関係: goal-loop 親 01M9297Q5X48W0KRTP7Q02MFMS の子 real-llm-loop（task 01M985CY47M9DDTT43VJNZPJYG）の子 grader-run。
  記録は進捗 [grader-run](../progress/2026-12-07-goal-loop-real-llm/grader-run.md)。
- 『未解決』の 1 行目「本物の root で grader の判定を作る主体（独立した grader の run）は無い。E2E は判定を置く。」は、
  [ADR 2026-12-07-goal-loop-real-llm-loop](2026-12-07-goal-loop-real-llm-loop.md) D1 で解消した。『未解決』の本文の行は消さない。この付記は 1 行目だけを扱う（2 行目・3 行目の扱いはこの付記では変えない）。
- 主体: D2 の goal_grader が付く root（`GoalGrader::for_task` が `Some`。候補の Outcome が 1 件以上）の final review の既存の reviewer run。
  reviewer run が `goal-grader/<outcome id>/` に `bundle.json` と `verdict.json` を書く。dispatcher は束を組まず、LLM を呼ばない。新しい run の種類・role は足していない。
- 結び付け: 束の `bundle_id` は `review:<reviewer run id>:<outcome id>`、real_llm の判定は加えて `grader.run_id` が同じ reviewer run id。goal_grader の
  `judge` は D2 の手順 1（片方だけの file）の後、手順 2（`check-verdict`）の前に照合し、外れは `grader_run_mismatch`、reviewer run の無い review の
  file は `no_reviewer_run` で `rejected` にする。worker の run（実装の当事者）が置いた判定は到達の根拠に数えない。
- D2 で変えない点: goal_grader は review の合否に入れない。dispatcher に LLM 呼び出しを入れない。本番 config に `goal_grader_script` を書かない。
  `check-verdict` の規則と `result.json`（`celeris.goal-grader-result/1`）の欄は変えない。
- D2 に足した点: goal_grader の root の final review は、reviewer の条件が 0 件でも reviewer run を起こし、`reviewer_reuse` で合格を持ち越さない
  （`review::fresh_reviewer_run_required`。読む所は real-llm-loop の付記の 3 か所）。reviewer run の env に `CELERIS_RUN_ID`（reviewer run の id）を渡す。
- D7 の E2E: 試験が `goal-grader/<o>/` に束と判定を置く形は撤去した。`goal_loop_impl_e2e_` は stub reviewer（試験の `WorkerAdapter`、LLM 0）が
  env の `CELERIS_RUN_ID` で書く判定で通る。worker の run が置いた判定が `rejected`・`grader_run_mismatch` になり、controller が到達の記録を求めない
  ことを `goal_loop_impl_e2e_a_worker_placed_verdict_is_rejected` が確かめる。pilot の stub（`scripts/dev/long-horizon-pilot/stub_harness.py`）も
  reviewer の経路で書く。
- 残る点: 実 LLM の reviewer が形どおりの束と判定を書けるかは未確認（stub でしか通していない）。人が real-llm-loop の D7 の手順で流す実 LLM の pilot で
  確かめる。書けなければ goal_grader が `rejected` にし、到達にならない。担当と再開の条件は進捗
  [2026-12-07-goal-loop-real-llm](../progress/2026-12-07-goal-loop-real-llm.md) の『未解決』に書いた。
