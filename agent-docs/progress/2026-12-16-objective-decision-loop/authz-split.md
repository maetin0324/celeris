---
title: objective-decision-loop authz-split — 起票の採否と実行認可を分け、人限定の操作が CoS の credential で通らないことを API で検査する（統合後の検査と受け入れ条件ごとの証拠）
tasks: [01MA1MGQ1M6TGT5QAWZME23Z2D]
status: done
updated: 2026-12-17
---
# authz-split（子 task のまとめ）

完了日: 2026-12-17。[ADR 2026-12-16-objective-decision-loop](../../adr/2026-12-16-objective-decision-loop.md) の D4 と付記 A9 を実装した
子 task のまとめ。WU ごとの記録は `authz-split/` の下にある（[gate-class](authz-split/gate-class.md)・[gate-adopt](authz-split/gate-adopt.md)・
[human-table](authz-split/human-table.md)）。WU close はコードを変えず、段 impl の統合の後の HEAD で検査を流し、ADR の付記に A11
（実装で決まった細部）を、`docs/architecture-map.md` に goal_guard の行を足した。

## 結論

- 採否（`goal_guard::check` の `launch_adopted`: 対象の案件の `adopt` の判断 + `project_budget::self_improvement_within` が `Within`）と
  実行認可（`goal_guard::authority_gate`: `launch_root` の許可か `instructed_by`）を分け、CoS の root の起票は両方を通らないと 422 になる。
- 人限定の操作・権限と予算の拡張・本番設定・昇格・外部公開・重要な方針変更は、案件と統括のどちらの thread の CoS の token でも断られ、
  人の token の同じ要求は人限定の判定で断られない（表の試験 `decision_loop_authz_human_only_table`）。
- 検査は提出時の HEAD で全て exit 0（下の「検査」）。`handlers/authority.rs`・`task-core/src/authority.rs` の差分は 0（grant の追加・拡張なし）。

## 検査（提出時の HEAD で実行）

基準は `git merge-base HEAD main`（`env -u CELERIS_WU_BASE` で test-affected を流す。WU の基準 `$CELERIS_WU_BASE` は段 impl の統合後の
tree なので、そのままでは impl の変更が対象に入らない）。この WU が変えたのは文書だけ（この記録・ADR の付記 A11・`docs/architecture-map.md`）。

| 検査 | 結果 |
|---|---|
| `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（12:55〜13:12 UTC） | exit 0。nextest `9369 tests run: 9369 passed (11 slow), 35 skipped`。doc test 全 pass。repo-health `verdict=pass exit=0 fail_grade=0 new=2 worsened=1`、`repo_health_gate: all checks passed`。web の tsc と unit `108 files / 777 tests passed`。`test-ts-verify: 20 passed, 0 failed` |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0（1 分 37 秒） |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo nextest run -p task-api --no-fail-fast -E 'test(/decision_loop_authz_/)'` | exit 0。`15 tests run: 15 passed, 1076 skipped` |
| `bash scripts/dev/check-doc-links.sh`・`bash scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check` | 3 本とも exit 0（`check-doc-links: ok`、`check-adr-numbers: ok (504 files)`、`progress-index --check: ok`） |

test-affected の 1 回目（12:53）は exit 1 だった。この WU が `docs/architecture-map.md` に足した行の path を repo-health の
`arch-map.wrong_path` が読めなかった（括弧の中の path は直前の path の dir からの相対で読まれ、`crates/task-api/src/cos/crates/task-api/src/cos/operations.rs`
になった。backtick の `/cos/operations` も path として読まれた）。行を直す commit の後の 2 回目が上の表の結果。1 回目は repo-health で止まり、
nextest は走っていない。repo-health の `new=2 worsened=1` は fail 級ではない（`fail_grade=0`。中身は調べていない）。

## 受け入れ条件ごとの証拠（task の受け入れ条件 0〜3）

- 0 `bash scripts/dev/test-affected.sh` が exit 0: 上の表の 1 行目（基準 `git merge-base HEAD main`、9369 件 pass）。
- 1 clippy と fmt が exit 0: 上の表の 2・3 行目。
- 2 `decision_loop_authz_` の回帰試験が通り、直す前の code で落ちた: 統合後の HEAD で 15 件 pass（上の表の 4 行目）。直す前の code で
  落ちたことは下の「repro → fix」（各 WU の repro の commit で exit 100）。
- 3 範囲内の起票は通り、人限定の操作は CoS の token で断られ人の token で通る。推奨クリックは委任にならない。累計の上限は root を替えても
  戻らない。予算の判定は述語の 1 か所。grant の追加・拡張なし:
  - 範囲内の起票が通る: `decision_loop_authz_adopt_within_and_grant_passes_and_binds`、`decision_loop_authz_launch_grant_passes_and_is_consumed`。
  - 人限定・権限と予算の拡張・本番設定・昇格・外部公開・重要な方針変更が CoS で断られ、人の token は人限定の判定で断られない:
    `decision_loop_authz_human_only_table`（表は [human-table](authz-split/human-table.md) の「表」）、`decision_loop_authz_body_and_thread_do_not_change_the_principal`、
    `decision_loop_authz_human_token_passes_the_same_body`。
  - 推奨クリックが委任にならない: `decision_loop_authz_recommended_answer_is_not_delegation`。
  - 累計の上限を超えた起票は root を替えても断られる: `decision_loop_authz_adopt_attempts_exceeded_survives_root_swap`、`decision_loop_authz_adopt_cap_unset_is_refused`。
  - 予算の判定の 1 か所: 下の「予算の判定は project_budget の述語の 1 か所」。grant: 下の「grant の追加・拡張が無いこと」。

WU close 自身の受け入れ条件: (0) この記録に上の証拠・repro と fix の commit の件名・本番への移行・切り戻し・未解決事項・提案がある。
(1) 検査は上の表。(2) `handlers/authority.rs`・`task-core/src/authority.rs` の差分 0 は下の「grant の追加・拡張が無いこと」。

## 試験の一覧（`decision_loop_authz_`、15 件）

試験はどれも `task_api::router`（または試験用の層を通さない router）に CoS の token（`cos:<thread>`）と人の token で同じ要求を送り、
主体ごとの結果を確かめる。

| file（WU） | 試験の名前 | 守る不変条件 | 既存の試験で検出できない理由 |
|---|---|---|---|
| `decision_loop_authz_target.rs`（gate-class） | `…_general_thread_root_launch_is_gated`、`…_project_without_state_or_off_is_gated`、`…_launch_grant_passes_and_is_consumed`、`…_human_token_passes_the_same_body`、`…_recommended_answer_is_not_delegation`、`…_general_thread_without_target_stays_outside` | 対象の案件は操作の対象から決まり、thread の種類と controller の mode によらず root の起票・accept は `launch_root` の門を通る。許可は 1 回消費される。人の token は同じ本文で通る。受信箱の推奨の答えは `instructed_by` にも grant にもならない。対象の案件が決まらない組織の操作は門の外 | 旧 I13 の試験は `off`・状態行なしの案件と統括 thread を門の外として確かめていた（`project_cos_irreversible_gate_only_in_autonomy`。gate-class が新しい契約の試験に置き換えた） |
| `decision_loop_authz_adopt.rs`（gate-adopt） | `…_adopt_basis_missing_is_refused`、`…_adopt_within_and_grant_passes_and_binds`、`…_adopt_cap_unset_is_refused`、`…_adopt_attempts_exceeded_survives_root_swap`、`…_adopt_other_project_or_not_adopt_is_refused` | 採否（adopt + Within）と実行認可（許可）はどちらも要る。結び付きの行は起票と同じ操作で書かれる。累計は root の retry でも別の adopt でも戻らない（D3・A9）。人の token の起票と retry は通る | `decision_loop_authz_target` は許可だけで通ることを、task-ops の `decision_loop_budget_*` は述語だけを確かめていた |
| `decision_loop_authz_table.rs`（human-table） | `…_human_only_table`、`…_body_and_thread_do_not_change_the_principal`、`…_general_thread_relays_the_person_through_the_global_ledger`、`…_general_thread_script_rollback_stays_open` | 拒否は認証済み token の主体で決まる（`api-principal-from-token`）。本文で人を名乗っても、thread の種類を変えても CoS は通らない。人の発言の引用は global の台帳に監査を残して通る。ADR が CoS に許した script の戻し（S5-4）は閉じない | 人限定の操作を区分ごとに CoS と人の両方の token で送る試験が無く、統括 thread の本番設定・昇格・`account.limit_set` と standing rule の追加が CoS で通る穴を検出できなかった |

## repro → fix（commit は件名で挙げる）

repro の commit は試験 file だけを足す（`git show --stat` で確認: gate-class repro は `decision_loop_authz_target.rs` 1 file、gate-adopt repro は
`decision_loop_authz_adopt.rs` 1 file、human-table repro は `decision_loop_authz_table.rs` 1 file。human-table repro（2）は試験 2 file と、
attempt 1 で変えた `script_generation_e2e.rs` を base に戻す差分だけ）。落ちた試験の名前と exit code は各 WU が repro の commit で流した結果
（WU の記録）。統合後の HEAD では fix の側（全件 pass）を流し直した（下の「検査」）。repro の側は統合後に流し直していない。

| WU | repro の commit（件名） | repro の結果 | fix の commit（件名） |
|---|---|---|---|
| gate-class | gate-class repro: root の起票・accept が統括 thread・状態行なし・off の案件でも門を通ることを確かめる decision_loop_authz_ の試験（直す前の code で 5 件とも落ちる） | `cargo nextest run -p task-api --test decision_loop_authz_target` → exit 100、5 run / 5 failed（`…_general_thread_root_launch_is_gated` 200≠422、`…_project_without_state_or_off_is_gated` 200≠422、`…_launch_grant_passes_and_is_consumed` consumed 0≠1、`…_human_token_passes_the_same_body` 200≠422、`…_recommended_answer_is_not_delegation` 200≠422） | gate-class fix（途中）: action_class_of に root の起票と accept を LaunchRoot で足し、autonomous_project を target_project に替える／gate-class fix（途中 2）: 案件の取り消しの契約の試験 2 件に対象の案件の試験用の許可を置く／gate-class fix（途中 3）: 門の対象の案件に合わせて契約の試験の fixture に許可を置き、create_operation の本体の行を増やさない／gate-class fix（途中 4）: ops_r1_measure の CoS の起票に試験用の launch_root の許可を置き、記録を更新する |
| gate-adopt | gate-adopt repro: CoS の root の起票・accept・retry が adopt の basis と累計の上限を見ないことを確かめる decision_loop_authz_ の試験（直す前の code で 5 件とも落ちる） | `cargo nextest run -p task-api --test decision_loop_authz_adopt` → exit 100、5 run / 5 failed（`…_basis_missing_is_refused` 200≠422、`…_within_and_grant_passes_and_binds` 結び付き None、`…_cap_unset_is_refused` 200≠422、`…_attempts_exceeded_survives_root_swap` lineage の root 数 1≠2、`…_other_project_or_not_adopt_is_refused` 200≠422） | gate-adopt fix（途中）: goal_guard::check が CoS の root の起票・accept・adopt 由来の root の retry に adopt の basis と self_improvement_within の Within を要り、起票と同じ transaction で bind_adopted_root_tx を呼ぶ／gate-adopt fix（途中 2）: 案件を持たない root は採否の門の外にし、門を主題にしない試験の API に試験用の adopt と累計の上限を置く／gate-adopt fix（途中 3）: ops_r1_measure の stub の CoS の起票に試験用の adopt の basis と daemon.toml の自己改善の累計の上限を置く／gate-adopt fix（範囲）: create_task_linked_op の引数を元に戻し、adopt を結ぶ起票を create_task_adopted_op に分ける（integrate_task.rs を変えない） |
| human-table | human-table repro: 人限定の操作の表の試験 decision_loop_authz_human_only_table ほか 3 件（統括 thread の CoS の本番設定・昇格・account.limit_set と両 thread の standing rule の追加が通り、直す前の code で落ちる） | `cargo nextest run -p task-api --test decision_loop_authz_table --no-fail-fast` → exit 100、3 run / 3 failed（表の失敗 9 行: general の `account.limit_set` 404・`local.settings_put` 200・`cluster.settings_put` 200・`daemon.reload` 500・`release.promote` 409・script の mode、両 thread の standing rule の追加 200） | human-table fix: 対象の案件が決まらない分類のある操作を global の台帳で判定し、standing_rule.create を human_required に分類する |
| human-table（2） | human-table repro（2）: 統括 thread の CoS の script の戻し（S5-4）と組織の操作（D4 の門の外）が global の台帳で断られることを示す試験（e2e と gate-class の試験を base に戻し、許す例を足す。直す前の code で 2 件と e2e が落ちる） | `cargo nextest run -p task-api --test decision_loop_authz_table --test decision_loop_authz_target --no-fail-fast` → 10 run / 2 failed（`…_general_thread_script_rollback_stays_open` 422 `production_requires_human`、`…_general_thread_without_target_stays_outside` 422 `irreversible_requires_human`） | human-table fix（3）: global の台帳で判定する操作を D4 の人限定の区分に絞り、S5-1・S5-4 の script の操作と組織の操作を門の外に戻す |

human-table の attempt 1 の commit「human-table fix（2）: script_generation_e2e の CoS の mode 切替の拒否の期待を門の production_requires_human に直す」は
範囲外の file の変更で、repro（2）が base に戻した（統合後の HEAD の `crates/celeris/tests/script_generation_e2e.rs` は base と同じ期待
403 `script_mode_requires_human`）。

## 予算の判定は project_budget の述語の 1 か所

- `crates/task-api/src/cos/goal_guard.rs:43` が `use task_ops::project_budget::{SelfImprovementBudget, self_improvement_within};`、
  `goal_guard.rs:457` の `launch_adopted` が `match self_improvement_within(store, limits, project, now, &env.budget_rates)` を呼び、
  `Within` なら判断の id を返し、`Exceeded(cap)` なら 422 `self_improvement_budget_exceeded`。goal_guard の中に費用・試行数・枠を数える処理は無い。
- `grep -rln self_improvement_within crates --include=*.rs` の本体は `crates/task-ops/src/project_budget.rs`（定義）、
  `crates/task-api/src/cos/goal_guard.rs`（呼び出しの 1 か所）、`crates/celeris/src/config/project_controller.rs`（doc comment で名を挙げるだけ）。
  他は試験（`decision_loop_authz_adopt.rs`・`decision_loop_objective_op.rs`・`project_budget/decision_loop_tests.rs`）。
- 日ごとの予算（`usage_on_day`）だけで「予算の内」と判定する経路は門に無い（`launch_adopted` は述語の結果だけを見る）。

## grant の追加・拡張が無いこと

`git diff --stat $(git merge-base HEAD main) HEAD -- crates/task-api/src/handlers/authority.rs crates/task-core/src/authority.rs` → 出力なし、
exit 0（差分 0）。`AUTHORITY_HUMAN_ONLY`（grant の発行・却下・精算は人の token だけ）と authority ledger の store は変えていない。
試験の fixture の許可（`common::grant_test_authority`）は試験の DB に書くだけで、本番の code に経路を足していない。

## 本番への移行

CoS の root の起票（本文に `project_id` のある `parent` なしの `task.create`）・案件の task の `task.accept`・adopt 由来の root の `task.retry` は、
次の 3 つが揃うまで 422 になる。人の token の起票・retry は変わらない。

1. 採否: 対象の案件の `adopt` の判断（`objective.decide`）を `basis.refs` に `{"kind":"decision","id":<判断の id>}` で引く。無ければ
   422 `root_launch_needs_adopt`。CoS が `objective.decide` を使えるのは skills-v15 の skill の表に行が入り、policy 版を切り替えた後
   （`cos/operations.rs` の `AWAITING_SKILL_VERSION`）。
2. 実行認可: authority ledger の生きている `launch_root` の許可か、その run を起こした人の発言の引用（`instructed_by`）。無ければ
   422 `root_launch_requires_human`。この task は許可を発行しない。
3. 予算: `[project_controller.budget]` の 3 欄（`self_improvement_max_usd_total`・`self_improvement_max_attempts`・
   `self_improvement_max_concurrent`）。未設定なら 422 `self_improvement_budget_exceeded`（`cap_unset`）。

統括 CoS の thread の CoS は、本番設定（`local.settings_put`・`cluster.settings_put`・`daemon.reload`・`daemon.replay`）・昇格
（`release.promote`）・`account.limit_set`・`account.create`・browser の site policy・standing rule の追加に人の発言の引用が要るようになる。

- 人の作業: (a) GUI の「リリース」画面からの昇格。(b) 3 欄の値を決めて config に書き、reload する（ADR D3 の案、D8）。
  (c) CoS に `launch_root` の許可を出すかを決める（出さなければ CoS の root の起票は毎回人の発言の引用が要る）。
  (d) skills-v15 の policy 版の切替（C 01M9XHZM6FSF の切替と 1 回にまとめられるかは skills-v15 の記録）。
- 運用者の作業: 昇格の後に read-only の API で確かめる。CoS の `basis` 無しの root の起票が 422 `root_launch_needs_adopt`、3 欄が未設定の
  間は `self_improvement_budget_exceeded` で、その操作の監査（`GET /api/v1/cos/operations/{id}`）が `rejected` であること。
  authz-split は migration を足していない（DB の版は objective-ledger の 129 のまま）。

## 切り戻し

- release の rollback で goal_guard は前の版に戻る。authz-split は DB の表を変えていないので、DB の扱いは objective-ledger の切り戻し
  （版 129）に従う。結び付きの行（operation `objective_adopt`）は消さない（追記専用）。戻した版はこの行を読まない。
- 3 欄を書いた後に objective-ledger より前の release に戻すときは、戻す前に 3 欄を config から消す（知らない欄は読み込みエラー）。

## 未解決事項

- 案件を持たない root は採否の門の外。本文に `project_id` の無い root の起票を統括 thread の CoS が送ると、対象の案件が決まらず
  `launch_root` は `gated_without_project` の外なので、許可の門も通らない（gate-class・gate-adopt の記録。D4 の「組織の操作は門の外」の
  文どおり）。案件の無い root を自己改善の累計に数えるか、門に入れるかは objective-ledger の範囲（D3 の数える範囲）の不備として残す。
- `task.accept` は結び付きを書かない（付記 A1）。人が作った draft の root を CoS が adopt を引いて始めても累計に入らない。
- `adopted_lineage_contains` は `write_tx`（IMMEDIATE）の中で読む。CoS の retry ごとに書き込みの lock を短く取る（task-core に読みの口を足すかは
  objective-ledger の範囲）。
- `basis` は `cos_operations` の要求の hash と監査の payload に入らない。判断と root の対応は結び付きの行だけが記録する。
- skill（`config/skills/cos-operator`）に `basis.refs` の引き方と 3 つの拒否 code の意味、統括 thread で人の発言の引用が要る操作が
  書かれていない（skills-v15 への引き継ぎ。config/skills と policy 版は authz-split では変えていない）。
- gate-class の記録が挙げた `docs/ops/project-controller.md`・`config/skills/cos-operator/project-controller.md` の旧 I13 の説明は直していない
  （`grep '従来の gate\|門の外'` では当たらず、文の場所は未確認）。ADR 2026-11-04-project-controller の gate-class の付記の
  「対象の案件が決まらない操作は門の外」は、人限定の区分について ADR 2026-12-16-objective-decision-loop の付記 A11 が改めた（project-controller
  の付記の本文は書き換えていない）。
- `authz-split/gate-class.md` の front matter は `status: running`・完了日「未完了」のまま（WU は done）。この leaf は WU の記録を書き換えていない。
- `class_refusal` の文の後ろの「propose a grant citing it」は `human_required` には当たらない（許可では通らない）。
- gate-adopt の test-affected の 1 回目で `task-dispatch dispatcher::tests::conversation_cos::a_delegation_inside_the_same_department_still_creates_children`
  が 1 回だけ落ちた（単独で 3 回 pass、原因は未確認）。

## 提案

なし
