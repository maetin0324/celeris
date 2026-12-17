---
title: objective-decision-loop skills-v15 — CoS の skill と triage の policy 版を C の次（15）に上げ、目的ごとの判断の規則を書く
tasks: [01MA2ZX6564HJE9V1TZBHSFG48]
status: done
updated: 2026-12-17
---
# skills-v15（CoS の skill と policy 版を C の次に上げ、ADR 2026-12-16 の規則を書く）

完了日: 2026-12-17。[ADR 2026-12-16-objective-decision-loop](../../adr/2026-12-16-objective-decision-loop.md) D6 の unit。
先行 unit（proposal-path・objective-ledger・authz-split・question-digest）が main と親 branch に入れた API・facts・門・必須欄を、
CoS が読む skill（`config/skills/cos-inbox-triage`・`config/skills/cos-operator`）と config の既定の版に写した。

## 結論

- `cos-inbox-triage` は 14 → **15**（C 01M9XHZM6FSF の 14 の次）。`[cos.triage] policy_version` の既定（`crates/celeris/src/config/cos.rs`）・
  `config/celeris.example.toml`・`docs/ops/cos-chat.md` の例・試験の fixture（`cos-inbox-triage` を書く 3 本）・`standing.rs` の
  `TRIAGE_POLICY` の見出しを "15" に揃えた。`cos-operator` は 9 → **14**（10〜13 は task 01M985CY47M9 の branch が使うので ADR D6 のとおり飛ばした）。
- C の文（triage §3 の「reviewer が判定できなかった failed の件（v14 …）」の箇条と SOURCE.md の記録）は消していない。回帰試験
  `decision_loop_question_skills_v15_carry_the_objective_rules` がその文の有無を固定する。
- 新しい規則は triage の §13（目的ごとの判断と起票の採否）・§0 の v15 の要点・§2 の照合 `objective_decided`／`objective_reevaluate`・
  §3 の判断済みの指紋の再送の答え方・§6 の `to = human` の必須欄と urgency（Rust が決める値と一致）・§7 の日次の集約と即時、
  cos-operator の新しい `objectives.md`（提案ゼロが正常、5 種の判断と必須の欄、`adopt` を `basis` に root を起票する 3 条件と 422 の code、
  人限定の操作の列挙、推奨クリックを委任と推定しない）、`operations.md` の `objective.decide` の行と起票の節の `basis` の条件に書いた。
- 提案を「起票するか」人に聞く扱いの文は消した: triage §2 末尾と §6 の「運用者向け（の）task を起票」、cos-operator `explaining.md` の
  「運用者向けの task を起票し…その task の承認を頼む」、`production.md` の「運用者向け task を起票し…task 起票で解除されない」を、
  `escalation.to = "operator"` の経路（運用者は受信箱の `route = operator` の件を拾う）に替えた。`standing.rs` の grant が無いときの
  「任された範囲の件も人に確かめる」は「目的・委任・予算の内の起票は `objective.decide` と `basis` で判断する。人限定の件だけ人に回す」に替えた。
  `task-api` の `AWAITING_SKILL_VERSION`（skill の表に `objective.decide` の行が入るまでの除外）は行を足したので消した。

## 実装前 brief

1. 根本原因: 先行 unit が API（`objective.decide`、`basis` の `adopt`、`to = human` の必須欄、urgency、`route`）と facts（目的ごとの判断の節）を
   入れたのに、CoS が読む skill は policy 14 のままで、§2・§6 と cos-operator の 2 file が「運用者向け task を起票」と書き、grant が無い
   ときの前置きが「任された範囲の件も人に確かめる」と書いていた。CoS は新しい経路を知らず、旧い扱いを続ける。
2. 責務 owner: `config/skills/cos-inbox-triage/SKILL.md`・`SOURCE.md`、`config/skills/cos-operator/{SKILL.md,objectives.md,operations.md,explaining.md,production.md,consult.md,SOURCE.md}`、
   `crates/celeris/src/config/cos.rs`（`default_policy_version`）、`config/celeris.example.toml`、`crates/task-worker/src/cos_chat/standing.rs`
   （`TRIAGE_POLICY` の見出し、`grants_section` の文）、`docs/ops/cos-chat.md`（config の例）、`docs/ops/mlsys-main-4-ops-r1.md`（版の履歴の表）。
3. 既存の再利用先: 版の同期の試験 `repo_cos_skills_pass_the_gate_under_the_default_triage_config`（`task_ops::cos_skill_gate::check`）、
   表の一致の試験 `cos_operator_skill_table_matches_allowed`、`standing` の試験、`cos_skill_gate::write_fixture`。
4. 選択肢: (a) triage の SKILL.md に新しい節を足し、cos-operator は新しい参照 file `objectives.md` に置く（採用。SKILL.md は入口で
   「必要な場面でだけ参照 file を読む」設計。D3 の rule 3 のとおり link 先は同じ dir に置く）。(b) 既存の節を書き直す（C の文と v13 の
   説明を動かすので不採用）。(c) 規則を `consult.md` の委譲の節に書く（root の完了のまとめは案件 CoS の thread にも来るので不採用）。
5. 新しい状態・分岐・fallback・port: 無し（文書と config の既定の版だけ）。
6. 撤去対象: 上の「結論」の 4 点目の文、`AWAITING_SKILL_VERSION`。
7. 不変条件: `policy-change-needs-human`（版は人が config を書き換えて切り替える。D8）。skill の版 = config の既定（既存の gate の試験）、
   `operations.md` の表 = `allowed()`（既存の試験、除外無し）、`TRIAGE_POLICY` ≤ 800 字（既存の試験。14→15 で字数は同じ）、
   C の文と 7 つの規則の有無（新しい試験）。

## 変更（commit は件名）

- `merge main into skills-v15 (C の triage §3 と policy_version 14 を取り込む。…)` — main を取り込んだ。衝突 3 file: `cos_delivery_suite/main.rs`
  （main が selfdeploy の試験 2 本を消し、branch が decision_loop の 2 本を足した → 両方を反映）、`dispatcher/run_context.rs`（branch が
  `milestone_review_of` を消し、main が `repo_doc_items` を `run_prepare.rs` へ移した → どちらも残さない）、`docs/api/v1/api.md`（改訂の行は両方残す）。
  main が `FallbackCandidate` に `notice_group` を足していたので、branch の試験 `cos_chat_triage_fallback.rs` の構築子に `notice_group: None` を足した。
- `skills-v15 repro: …（直す前の code で 4 件落ちる）` — 試験 `decision_loop_question_skills_v15_carry_the_objective_rules`（celeris）を足し、
  `cos_triage_human_required_uses_the_routine_answer_vocabulary` の版を 15 に、`cos_standing_empty_sources_still_render_every_section` の文を新しい文に
  変え、`AWAITING_SKILL_VERSION` を消した。
- `skills-v15 fix: …` — skill・config・docs・fixture・standing.rs を直した。

### repro → fix

| 試験 | repro の commit | fix の commit |
|---|---|---|
| `celeris config::cos::tests::decision_loop_question_skills_v15_carry_the_objective_rules` | FAIL（`metadata.version` が "14"） | PASS |
| `celeris config::cos::tests::cos_triage_human_required_uses_the_routine_answer_vocabulary` | FAIL（既定が "14"） | PASS |
| `task-api cos::operations::skill_table_tests::cos_operator_skill_table_matches_allowed` | FAIL（表に `objective.decide` が無い） | PASS |
| `task-worker cos_chat::standing::tests::cos_standing_empty_sources_still_render_every_section` | FAIL（旧い文） | PASS |

repro の commit での実行: `cargo nextest run -p celeris -p task-api -p task-worker -E '…'` → `4 tests run: 1 passed, 3 failed`（exit 100）と
`cargo nextest run -p task-worker -E 'test(/cos_standing/)'` → `5 tests run: 4 passed, 1 failed`（exit 100）。fix の commit で同じ選択 13 件が
`13 passed`（exit 0）。版に依存する fixture の試験（`credential_wait_notify`・`root_done_summary`・`classify_tick`）16 件も pass。

## 受け入れ条件ごとの証拠（提出時の HEAD で実行。基準は `git merge-base HEAD main`）

| 検査 | 結果 |
|---|---|
| `bash scripts/dev/test-affected.sh` | exit 0（22:19〜22:41 UTC、約 1270 秒、load 約 20。対象は全 crate + web + test-ts-verify）。nextest `9522 tests run: 9522 passed (11 slow), 36 skipped`。doc test は全 crate `test result: ok`。web の tsc と unit `109 files / 783 tests passed`。`test-ts-verify: 20 passed, 0 failed`。repo-health `verdict=pass exit=0 fail_grade=0 new=3 worsened=1`、`repo_health_gate: all checks passed` |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo nextest run -p celeris -p task-api -p task-worker -p task-ops -E '<上の repro→fix の 4 件 + cos_standing + cos_skill_gate + gate の試験>'` | exit 0。`13 tests run: 13 passed` |
| `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/progress-index.sh --check` | `check-doc-links: ok`、`progress-index --check: ok` |

repo-health の `new=3 worsened=1` は fail 級ではない（`fail_grade=0`。question-digest の record の時点と同じ数）。record の commit（この file だけ）が
検査の後にあり、code は同じ。

- 0 `bash scripts/dev/test-affected.sh` が exit 0: 上の表の 1 行目。
- 1 clippy と fmt が exit 0: 上の表の 2・3 行目。

- 2 `v=$(sed -n 's/^  version: "\([0-9]*\)"$/\1/p' config/skills/cos-inbox-triage/SKILL.md | head -1); [ -n "$v" ] && [ "$v" -ge 15 ] && grep -q "policy_version = \"$v\"" config/celeris.example.toml` → exit 0（v=15）。
- 3 C の文が残る・「起票するか」人に聞く扱いが消えた・ADR の規則が skill にある: 試験 `decision_loop_question_skills_v15_carry_the_objective_rules`
  が C の文（`reviewer が判定できなかった failed の件（v14`）、7 つの規則の語（`提案ゼロ`・`objective.decide`・5 種の kind・`reevaluate_when`・
  `root_launch_needs_adopt`・`self_improvement_budget_exceeded`・`objective_decided`・`objective_reevaluate`・必須欄・`digest_schedule`・
  `cos_escalation_urgency_required`・`route = operator`・`委任と推定しない`）、人に残す件の列挙、撤去した文（`運用者向け task を起票`・
  `運用者向けの task を起票`・`起票するかを人に`・`起票するか人に`）の不在を 6 file で確かめる。版の切替を C と 1 回にまとめられるかは下の「本番判断の材料」。

## 本番判断の材料（人の作業と運用者の作業。ADR D8 と合わせて 1 か所で示す）

- **C の切替と 1 回にまとめることはできない**。C の 14 は 2026-12-16 11:50Z の昇格で本番に入り、本番の `[cos.triage] policy_version` も
  "14" に書き換え済み（path-table.md の「本番で有効な版」）。15 への切替はもう 1 回、昇格の後に人が config を書き換えて reload する
  （ADR 2026-11-11-cos-skill-sync D3: 書くまで CoS run は claim されず、`cos:skill-drift` の知らせが 1 件出る）。
- 人の作業（この unit の分。D8 の (1)(3)(4) は report が持つ）: 15 を含む release の昇格の後、本番の `config.toml` の `[cos.triage] policy_version`
  を `"15"` に書き換えて reload。確認は `GET /api/v1/health` の `cos_policy_version` が "15"、KB の `cos-inbox-triage` が 15、`cos-operator` が 14
  （昇格の `promote.sh` が `config/skills` を写す。ADR 2026-11-11-cos-skill-sync D2）。
- 運用者の作業: 無し（KB の写しは `promote.sh`。外部の台本の変更は question-digest の記録の手順）。
- 切り戻し: release の rollback の後に `policy_version` を "14" に戻す（旧い release の KB は 14 の skill）。`objectives.md` は旧い release の
  KB には無く、旧い skill は参照しないので影響しない。
- D3 の 3 欄（`[project_controller.budget]` の自己改善の上限）を書くまで、新しい skill が書く `adopt` → 起票は 422 `self_improvement_budget_exceeded`
  （`cap_unset`）で通らない。skill にはそのとおり書いた（人に聞くか `hold`・`close`）。

## 衝突の見込み（項目 5 の親 01M985CY47M9 の branch）

`git merge-tree --write-tree HEAD celeris/01M985CY47M9DDTT43VJNZPJYG` は `config/skills/cos-operator/SKILL.md`（その branch は `version: "13"`、
この unit は `"14"`。同じ行）と `config/skills/cos-operator/SOURCE.md`（両方が末尾に行を足す）で衝突する。`operations.md` は自動で merge される
（その branch は起票の節の前半、この unit は `authority.grant_revoke` の行の次と起票の節の末尾を変えた）。`explaining.md`・`production.md`・
`consult.md`・`objectives.md`・`cos-inbox-triage` はその branch が触っていない。解き方: 版は "14" を採り、SOURCE.md は両方の行を残す。
そのほかの衝突（`goal_guard.rs`・`ops_r1_trace.rs` など）はその branch が main より古いことによるもので、この unit の変更ではない。

## repair-2（reviewer_local、2026-12-17）

完了日: 2026-12-17。文書の誤記だけを修正し、設計・Rust・設定値は変更しない。
commit: `phase 1: align CoS skill evidence and digest wording with existing contracts`。

実装前 brief:
1. 根本原因: `evidence.value` を自由文と教える例と、退避通知を無条件に日次・集約を常に 1 通とする説明が、既存契約と食い違っていた。
2. owner: `config/skills/cos-operator/objectives.md` と `config/skills/cos-inbox-triage/SKILL.md`。
   owner 地図の CoS チャット・受信箱一次対応（76 行）と Discord 通知（175 行）の実装を参照した。
3. 再利用: ADR 付記 A6・A12-9・A12-10、`ReevaluateWhen::Evidence`・`append_tx`、`fallback_body` の `required_urgency`、既存の skill 回帰試験。
4. 選択肢: store を変える案は既存契約を崩すため採らず、文書を契約に合わせる。新しい設計判断はない。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: evidence の自由文の例、「再評価条件に不足の記録」、退避は常に日次・集約は常に 1 通という説明。
7. 不変条件: evidence は判断の project_id か同じ案件の root task id。退避にも即時条件が適用され、長い集約は分割される。
   C の文・版・認可規則を保つ。既存試験と ADR・実装との文面照合で確認する。文書のみの修正なので試験の追加・変更はない。

修正内容:
- hold の evidence の例を ID に直し、案件全体／root の木と retry の後継という範囲を明記した。不足する証拠の説明は `reason` に書く。
- CoS 不在の退避にも §6 の即時条件を適用すること、集約が 1,900 文字を超える場合は分割し 1 tick に 1 通ずつ送ることを明記した。
- レビュー指摘の再照合: ADR A6 と `crates/task-core/src/objective_decisions.rs` の型・`append_tx`、ADR A12 と
  `crates/task-dispatch/src/dispatcher/cos_chat/fallback.rs` の `required_urgency` を読み、上記の文が一致することを確認した。
  reviewer_local はコマンドの指定が無いため、この照合と既存試験で確認する。独立 reviewer の再判定自体はこの run では実行していない。

検査（提出時の HEAD で実行。WU の基準は `$CELERIS_WU_BASE`）:
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（vendor の既存の deprecated 警告のみ）。
- `cargo fmt --all -- --check` → exit 0。
- `cargo nextest run -p celeris -E 'test(decision_loop_question_skills_v15_carry_the_objective_rules)'` → exit 0、1 passed・856 skipped。
- 受け入れ条件 2 の版一致コマンド（上記）→ exit 0、triage と example は 15。
- `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check` → 各 exit 0。
- `git diff --check` → exit 0。差分は skill 2 file と本記録だけ。C の箇条・metadata.version・policy_version は変更していない。
- `bash scripts/dev/test-affected.sh` → exit 0。repo-health pass・fail_grade=0。WU 差分に変更 crate が無いため crate 試験は対象なし（skill の既存試験は上記で別途実行）。

## 未解決事項

- `docs/ops/project-controller.md` §3 の checklist は `cos-operator` 7・`cos-inbox-triage` 11 の時点の文のまま（この unit の範囲外。版の正本は
  `config/skills/*/SKILL.md` と `cos.rs`）。
- 試験は skill の語の有無を見る（文の意味は人の review が見る）。

## 提案

なし
