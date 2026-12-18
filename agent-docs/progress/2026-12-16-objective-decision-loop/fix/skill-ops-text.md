---
title: objective-decision-loop fix skill-ops-text — CoS の skill・運用手順・API 改訂履歴・ADR 付記に残る旧い I13 の範囲と旧い欄名の説明を直す
tasks: [01M9YC2H3QCA38P82CNKFFED7C]
status: done
updated: 2026-12-18
---
# fix / skill-ops-text: 旧い I13 の範囲と旧い欄名の説明を実装どおりに直す

完了日: 2026-12-18。基準は `$CELERIS_WU_BASE`（段 close の統合の後）。final review の criterion 9・10 と health advisory
（`removal_missing`）が指摘した旧い説明を、実装（`crates/task-api/src/cos/goal_guard.rs` の `action_class_of`・`target_project`・
`gated_without_project`・`authority_gate`、`crates/task-api/src/state.rs` の `NotifyState`、`crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs`
の `COS_INSTRUCTION`）と [ADR 2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) D4・付記 A11 を読んで直した。
code・試験・skill の版・C 01M9XHZM6FSF の §3 の文は変えていない。

## 確かめた実装（goal_guard.rs）

- 門の対象の操作は `action_class_of` の 1 か所: `production`（`release.promote`・`daemon.reload` など）、`external_publish`（`task.pr_merge`）、
  `destructive`（repo・account・org・skill の削除、`project.cancel` など）、`api_authorization`、`opaque_external_effect`、`launch_root`（`parent` の無い
  `task.create` と `task.accept`）、`human_required`（`standing_rule.create`）。
- 対象の案件は `target_project` が決める: `task.create` は本文の `project_id`、task の操作は task の案件、案件の操作は path の id、どれも無ければ
  thread の案件。controller の mode と thread の種類は読まない。
- 対象の案件が決まらない操作は `gated_without_project` が分ける: `production`（script の 3 操作を除く）・`api_authorization`・`external_publish`・
  `human_required` は global の台帳で判定し、人の発言の引用だけが通る。`destructive`・`opaque_external_effect`・`launch_root` は門の外。
- 通る条件は人の発言の引用（`instructed_by`）か対象の案件の生きている許可。`human_required` は許可では通らない。

## 直した箇所（file:line は提出時の HEAD）

| # | file:line | 旧 | 新 |
|---|---|---|---|
| 1 | `config/skills/cos-inbox-triage/SKILL.md:91-98`（§2 の追加の規則。v15 の本体） | 「controller が `off` でない案件では」本番の変更などを、引用か許可が無ければ 422 で断る | 対象の操作に `launch_root`・`standing_rule.create` を足した。対象の案件の決め方（`target_project` の 4 段）を書いた。門が controller の mode（`off`・状態行なしを含む）と thread の種類によらず掛かると書いた。案件が決まらない人限定の区分は global の台帳で、引用だけが通すと書いた。続きの `authority.check`・`grant_propose` の文は変えていない |
| 2 | `config/skills/cos-operator/project-controller.md:24-31`（してはいけないこと） | 「controller が `off` でない案件で」promote・PR の merge・削除をする。引用のときだけ通る | 「`off` でない案件で」を消した。`root_launch_requires_human` を足した。通る条件を「引用か、対象の案件の生きている許可」に直した（実装どおり）。門が mode と thread の種類によらないこと、対象の案件の決め方、global の台帳を書いた。採否は objectives.md を引く。`standing_rule.create`（`human_decision_required`）の項を足した |
| 3 | `docs/ops/project-controller.md:23-27`（仕組みの要点） | 「controller が `off` でない案件での本番 release の promote」を、引用のときだけ通る操作の列に入れていた | promote を列から外し、許可の門の操作は引用か生きている許可で通る、と「許可の範囲」節を引いた |
| 4 | `docs/ops/project-controller.md:56-66`（許可の範囲（authority ledger）の冒頭） | 「controller が `off` でない案件では」CoS と controller が行える範囲を許可で決める | 「`off` でない案件では」を消した。CoS の `/cos/operations` で門が掛かる分類、root の起票の採否が別に要ること、mode と thread の種類によらないこと、対象の案件の決め方、global の台帳を書いた |
| 5 | `docs/api/v1/api.md:8-9`（改訂履歴 2026-12-17、D5・A12-6） | `ApiSettings.notify_digest_schedule`（無い欄） | `ApiSettings.notify`（`NotifySettings` の `digest_schedule`）で渡し、`ApiState` は `notify: NotifyState` の `digest_schedule`（`CronSchedule`）に読む |
| 6 | `agent-docs/adr/2026-10-15-root-done-cos-summary.md:156-161`（付記 2026-12-16 の D3 の項） | 「task や組織は変更しないこと」は `objective.decide` が入るまで残す、で終わっていた | 実装の行を足した: unit objective-ledger が commit「objective-ledger facts fix: root の完了の facts に開いている目的・…・CoS の指示文の変更の範囲を objective.decide と basis に限る」で差し替えた。今の `COS_INSTRUCTION` の末尾 2 文をそのまま引いた。元の文は残した |
| 7 | `agent-docs/adr/2026-12-16-objective-decision-loop.md:570-574`（A12-6） | `ApiState` に 1 欄（`notify_digest_schedule`）を渡す、だけ | 「実装の欄」の行を足した: その欄は無く、celeris は `ApiSettings.notify`（`NotifySettings.digest_schedule: String`）で渡し、`ApiState::new` が `ApiState.notify: NotifyState` の `digest_schedule: CronSchedule` に読む。A12-9 を引いた。本文の決定は変えていない |

変えていないもの: `docs/ops/mlsys-main-4-ops-r1.md:162`（日付つきの改訂表の 2026-11-04 の行）、過去の ADR の本文と進捗ファイル
（`agent-docs/progress/2026-12-16-objective-decision-loop.md:175`・`question-digest/inbox-route.md:72` の `notify_digest_schedule` は、指摘と差異の記録）。
C 01M9XHZM6FSF の §3 の文（「reviewer が判定できなかった failed の件（v14」）は SKILL.md に残る。

## 検査（提出時の HEAD で実行）

- 旧い文の残り: `grep -rn "off\` でない\|off でない" config/skills docs/ops/project-controller.md` → 0 件（exit 1）。
  `grep -rn 'notify_digest_schedule' docs/api config/skills` → 0 件。
- C の §3 の文: `grep -c 'reviewer が判定できなかった failed の件（v14' config/skills/cos-inbox-triage/SKILL.md` → 1。
- 版: triage `metadata.version` 15・operator 14 のまま（`git diff $CELERIS_WU_BASE -- config/skills/*/SKILL.md` の version 行の差分 0）。
- skill の gate と skill の試験: `cargo nextest run -p celeris -p task-ops -p task-dispatch -p task-api --no-fail-fast -E 'test(repo_cos_skills_pass_the_gate_under_the_default_triage_config) | test(decision_loop_question_skills_v15_carry_the_objective_rules) | test(cos_operator_skill_table_matches_allowed) | test(core_skill_files_follow_the_core_text) | test(/cos_skill_gate::/)'`
  → exit 0、7 tests run: 7 passed。版の更新を求めた試験は無い。
- `COS_INSTRUCTION` の引用: 付記に書いた 2 文を `grep -c` で `root_done.rs` に当てて各 1 件。commit の件名は `git log --format=%s` で 1 件。
- 残りの検査（test-affected・clippy・fmt・文書の検査）の結果は下の「検査の結果」に書く。

## 検査の結果

基準は `$CELERIS_WU_BASE`。直しの commit（件名「skill-ops-text: CoS の skill・運用手順の旧い I13 の範囲…を goal_guard の門…に直し、
API 改訂履歴と ADR 付記の notify_digest_schedule・COS_INSTRUCTION の説明を実装に合わせる」）の HEAD で実行し、この記録の commit（この file
だけを変える）の後に test-affected・fmt・文書の検査・範囲を流し直した。

- `bash scripts/dev/test-affected.sh` → exit 0。`--list` の対象は web だけ（理由: docs/api/ の変更）。repo-health `verdict=pass exit=0 fail_grade=0`、
  `repo_health_gate: all checks passed`、web の pnpm install（offline）・tsc -b・vitest 109 file / 783 tests passed・gateway 110 tests pass。
  config/skills と agent-docs の変更は crate の試験の対象にならないので、skill の試験は下の nextest で別に流した。
- skill の gate と skill の試験（上の nextest）→ exit 0、7 tests run: 7 passed（直しの commit の HEAD で 2 回目）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/check-doc-links.sh` → `check-doc-links: ok`、`sh scripts/dev/check-adr-numbers.sh` → `ok (508 files)`、
  `sh scripts/dev/progress-index.sh --check` → `progress-index --check: ok`。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は 7 つ（上の表の 6 file とこの記録）。compare-premise・ctl-followup-text の担当の file は無い。

## 未解決事項

- `crates/task-api/tests/authority_ledger.rs:38` の試験の doc comment に「controller は `shadow`（autonomy の中）」が残る。試験の前提の説明で、
  門の範囲の規則ではない。この WU の範囲（skill・運用手順・API 改訂履歴・ADR 付記）の外なので変えていない。

## 提案

なし
