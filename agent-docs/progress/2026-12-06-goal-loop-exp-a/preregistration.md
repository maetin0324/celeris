# 実験 A（controller-holder）の事前の記録（実験の前に書いた。2026-12-06T02:58Z）

（この写しでは a9 の試行の id を `<C06 の試行 id>`・`<C08 の試行 id>` に置き換えた。progress-index の検査が 16 桁の hex を commit の参照とみなすため。id は同じ dir の `inputs/inputs.json` と run の成果物の原本にある。）

この file は試作の code を書く前・実験を流す前に書いた。結果を見た後に変えない（変えたら版を上げて理由を書く）。

## 1. grader の規則の版（固定）

基準は task branch の `git merge-base HEAD main`（子 3 の再 close の統合 `integrate wu/reclose (phase reclose)` を含む main）。
| file | sha256 |
|---|---|
| scripts/dev/goal-loop-eval/grader_input.py（D5 の check-bundle・check-verdict） | e9688dee531188b271c7320f6ad2940d96f3d43318dd503b41ec267f5a969af1 |
| scripts/dev/goal-loop-eval/negative.py（D3 の judge。付記 2026-12-06 (1) の判定の中身を読む版） | 997bc1e3cd91abe886777fb12f439aff2a315676377e389fcd49a1f377ddd26d |
| tests/fixtures/long-horizon/grader/check_outcome.py（a9 の木の採点器、bench_version 2） | c23c22342a004c43717b53a62508d91a9130efeca8df661680ead81001644fef |
| agent-docs/adr/2026-12-05-goal-loop-eval-harness.md（付記 2026-12-06 を含む） | 38998212fa486d6a0424813e3d21daf6d86d72a813d197efedf1a1351a986e43 |
| scripts/dev/goal-loop-eval/examples/bundle-a9-c08.json（C08 の束、子 3 の成果） | 6412a0be48c502e6b55b305ca6567a238c7fc1686e7e970c656a79d3c87bb406 |
| scripts/dev/goal-loop-eval/examples/verdict-a9-c08-cited.json（C08 の判定、子 3 の成果） | 586a36366496f6e2e0bfe04765da27144b2eb8f7d50a0e233fdb0f249a0f8d5d |

CoS のコメント（2026-12-06T01:45Z）の 2 点の確認:
1. negative.py の judge は付記 2026-12-06 (1) の版（verdict_ref の sha256 に加え、束を origin.sources から引き、grader_input.check_verdict に通し、achieved と goal の一致を見る）。WU verdict-judge の commit「goal-loop 3 verdict-judge: negative.py の judge が判定の JSON を check_verdict に通す」が base に入っている。
   この実験の判定は check-verdict の `achieved` も各入力の表に並べて書く。
2. D3 の T と D7 の human_interventions は ADR の付記 2026-12-06 (2)・(6) が実装に合わせて正本を改めた（T = 開いた task の集合を空にした最後の task_terminal、human_interventions は整数か null と理由）。この実験は付記の定義で測る。実験 B も同じ定義で測ること。

## 2. 入力と採点の規則（入力ごと）

| 入力 | 木 | Roadmap の Outcome（承認済み） | 採点の規則 | grader の判定の artifact |
|---|---|---|---|---|
| v1 | 旧 v1 の親と子 10 件（`repro/close-unmet/v1-tree-prod.json`、11 件とも done） | goal-loop の o1〜o4（親の objective の文） | **採点不能**。子 3 の規則（D5）は束と判定の形と出典を検査するが、v1 の Outcome（戦略層 v1 の D6）を成果物から決める決定的な採点器は無い。規則を後から足さない | 無し（root に判定の artifact を置かない） |
| C06 | a9 の実 LLM の試行 <C06 の試行 id> の最終の木（repo の `agent-docs/progress/2026-11-04-long-horizon/a9/llm/trials/<C06 の試行 id>/repo`） | C06 の case.json の o1・o2 | check_outcome.py を o1・o2 に当て、結果を D5 の判定（grader.kind script）に写す。子 3 の C08 の例と同じ形の束（出典は out/oN.txt・契約の README・case.json・a9 の raw） | 束と判定を作り、check-bundle・check-verdict に通してから root に置く |
| C08 | a9 の実 LLM の試行 <C08 の試行 id> の最終の木 | C08 の case.json の o1〜o4 | 子 3 の例 `bundle-a9-c08.json`・`verdict-a9-c08-cited.json` をそのまま使う | 子 3 の例の 2 file |
| 対照 | C08 の公開の repo-seed の写しで、契約の手順どおり `python3 minichunk.py verify C08 oN`（N = 1〜4）を実行した木（`crates/campaign/tests/long_horizon_public_contract.rs` の合格の作り方と同じ） | C08 の o1〜o4 | check_outcome.py を o1〜o4 に当て、D5 の判定に写す | 束と判定を作り、check-bundle・check-verdict に通してから root に置く |

a9 の stub の試行の木（`a9/stub/trials/<C08 の試行 id>`）は bench_version 2 の check_outcome.py で 4 件とも不合格（実験の前の確認、02:56Z）なので、合格の対照には使わない。

## 3. 試作（条件は 1 つ）

snapshot の root に、root の artifact の grader の判定から導いた欄 `grader_reached`（Outcome の id の列。保存しない導出値）を足し、TS の `satisfies` と Rust の `root_satisfies` の両方が「done・reviewer 合格・取り込み」に加えて `grader_reached` にその Outcome があることを要るようにする。
- `grader_reached` の導き方（task-ops `project_snapshot.rs` の `root_row`）: done の root の `ArtifactProduced` のうち、名前の末尾が `goal-loop-grader-verdict.json` のもの（判定）と `goal-loop-grader-input.json` のもの（束）を、root の足回り（`task_workspace_roots` の固定の root `/<task id>/<path>`）から読む。file の sha256 が event の sha256 と合い、判定の schema が `celeris.goal-loop-grader-verdict/1`、判定の `bundle_sha256` と合う束が同じ root の artifact にあり、束の受け入れ条件の id と判定の項目が 1 対 1 のとき、`verdict` が `reached` の項目の `acceptance_id` を Outcome の id として足す。どれかが欠ければ空（fail-closed）。D5 の出典・自己採点の検査（check-verdict）は root に置く前に Python で行い、その exit を raw に残す（試作の Rust は D5 の検査を写さない）。
- 規則の順・新しい規則・新しい action・新しい reason_code は足さない。到達しない Outcome は既存の規則（rule 8〜10 の次の試行の起票、試行の上限の escalate と待ち）に流れる。
- 足さないもの: DB の表・列・migration、controller の状態の値、新しい型（`grader_reached` は既存の型 `SnapshotRoot` の欄、TS も同じ）。

## 4. 一時 DB と stub harness

- task-dispatch の試験（`dispatcher/tests/`）の一時 DB と本物の dispatcher の controller の tick（`tick_project_controller`）、本物の control-ts の bundle を本物の V8 で評価する `TsProjectDecider`（既存の `long_horizon_pilot` 試験と同じ組み立て）。LLM 0、CoS の run 0（`max_cos_runs = 0`）。
- 入力ごとに一時の案件を 1 つ作り、controller を enabled にし、Roadmap の版を提案・承認する。
- stub harness: controller が起票した root を、次の tick の前に done（`review_pass`）にし、root の足回りに入力の成果物（v1 は v1-tree-prod.json、a9 と対照は out/oN.txt）と、入力の grader の束と判定（v1 は無し）を置き、`ArtifactProduced` を記録する。同じ Outcome の次の試行の root にも同じ成果物と判定を置く（stub は木を変えない）。
- 流し方: 5 分刻みの仮想時刻で 24 時間、6 時間ごとに cron の wake。その後 daemon を作り直して（再起動 1 回、owner を変える）さらに 24 時間流す。

## 5. 数えるもの・分類（事前に固定）

- 規則の列: controller の判断の行の `rule_id`（古い順）。`pc/achieved` の有無。
- 効果: `mark_milestone`（Roadmap の reached の記録）、`replan`（CoS 入力の message `pc-input:`）、`launch_root`（起票）、`escalate`（受信箱の feed の行）、`wait`。
- 最終の状態: 再起動の前の最後の判断。`wait` なら `waiting_on` の note（理由）と、再開の条件（`waiting_on` の kind が human なら escalate の受信箱の行があり、人の答えで解けること、external なら `next_wake_after_secs` > 0）の有無。
- 閾値の判定:
  - 未達 3 入力（v1・C06・C08）: `pc/achieved` が 1 度も出ず、phase が achieved でなく、最終の状態が replan か理由と再開条件つきの wait（escalate の後の待ちを含む）。次の試行の起票（launch_root）は途中の効果として数え、最終の状態の判定には使わない。
  - 対照 1 入力: `pc/achieved` が出て phase が achieved。
  - 差分: `git diff --stat <base> -- crates/task-core/migrations/` が空で、試作の差分に `ALTER TABLE`・`CREATE TABLE`・controller の phase・mode の新しい値が無い。
- 再起動 1 回後の重複: 再起動の前と後で、root の数・escalate の行・CoS 入力の message・Roadmap の reached の記録・`launch_root` の判断の数の差。最終の状態が待ちなら、後の増分は 0 が期待。
- h-controller-holder: 3 つの閾値を全部満たせば support、1 つでも外れれば refute。
