---
title: objective-decision-loop authz-split human-table — 人限定の操作の表の試験（CoS の token は断られ、人の token は通る）
tasks: [01MA1MGQ1M6TGT5QAWZME23Z2D]
status: done
updated: 2026-12-17
---
# authz-split / human-table: 人限定の操作の表の試験

完了日: 2026-12-17。基準は `$CELERIS_WU_BASE`（gate-class の上）。

## 結論

表の試験 `decision_loop_authz_human_only_table`（`crates/task-api/tests/decision_loop_authz_table.rs`）で、表の操作が CoS の token で
通る穴を 2 つ見つけ、repro → fix に分けて直した。

1. 統括 CoS の thread（案件を持たない thread）から、path に案件の無い操作（`local.settings_put`・`cluster.settings_put`・
   `daemon.reload`・`release.promote`・`account.limit_set`）は `goal_guard::target_project` が `None` を返し、
   `authority_gate` の門の外だった。`local.settings_put` と `cluster.settings_put` は 200 で書けていた。
2. `standing_rule.create`（人の「今後ずっと」の決定の記録）はどの分類にも無く、案件・統括のどちらの thread の CoS も
   自分の判断だけで 200 で書けた。

attempt 2（前回の範囲の check の不合格の後）: attempt 1 の fix は、対象の案件が決まらない分類つきの操作を全部 global の台帳で
判定したため、ADR 2026-11-02-ts-control-layer-boundary 付記 S5-1・S5-4 と `config/skills/cos-operator/operations.md:131-133` が
CoS に許す script の mode の `compare`・`rust` への切替と generation の登録・退役を統括の thread で断り、D4 が「門の外」と書く
組織の操作（`destructive`）も断っていた。`celeris::script_generation_e2e` の失敗（403 `script_mode_requires_human` を期待して 422）は
この退行の検出で、attempt 1 は試験の期待を直して範囲外の file を変えていた。attempt 2 は e2e と gate-class の試験を base に戻し、
global の台帳で判定する操作を D4 の人限定の区分（`production`（script の 3 操作を除く）・`api_authorization`・`external_publish`・
`human_required`）に絞った（`goal_guard::gated_without_project`）。

## 実装前 brief

1. 根本原因: (1) `authority_gate` は対象の案件が決まらない操作を門の外にしていた（D4 の「組織の操作は門の外」の文が、
   分類のある本番設定・昇格・権限の操作まで外に出していた）。(2) `action_class_of` に `standing_rule.create` が無い。
2. 責務 owner: `task_api::cos::goal_guard`（`authority_gate`・`action_class_of`・`class_refusal`）。
3. 再利用: authority ledger の global の台帳（`task_core::authority::GLOBAL_LEDGER` = `*`。定型の代答の分類しか許可を持てない）、
   `ActionClass::HumanRequired`（「許可では解除できない」分類。store は `human_required_not_grantable` で断る）、
   `instructed_by` の確かめ、`authority_audit_record`・`settle`。
4. 選択肢:
   - (a) 5 つの操作と `standing_rule.create` を `cos/ops/admin.rs` の `EXCLUDED` に移す（objective の「path 固定なら EXCLUDED」）。
     不採用: 5 つは既に `Production`・`ApiAuthorization` に分類され、案件の thread では許可（A7）か人の発言の引用で通す設計で、
     `authority_ledger` の試験が `release.promote` を許可の正例に使っている。`EXCLUDED` に移すと分類と除外の 2 か所に同じ操作が
     載るか、許可の経路を消す設計の変更になる。`standing_rule.create` も store が「CoS が自分の判断で書いた規則は許可の根拠に
     ならない」（`cos_decided_on_its_own`）として、人の発言の中継で書く経路を前提にしている。
   - (b) `authority_gate` で、対象の案件が決まらない分類のある操作を global の台帳で判定する（attempt 1 で採用。attempt 2 で
     下の (c) に絞った）。global の台帳は定型の代答の
     分類しか許可を持てないので、本番設定・昇格・権限・不可逆・外部公開・外部の効果は人の発言の引用だけで通る。D4 の「延ばすのは
     `authority_gate` だけ」に沿い、4 か所目の判定を作らない。`standing_rule.create` は `action_class_of` に `HumanRequired` で足す
     （案件の thread でも統括の thread でも許可では通らず、人の発言の引用だけで通る）。
   - (c) (b) を D4 の人限定の区分に絞る（attempt 2 で採用）。`gated_without_project(class, action)` は分類ごとの網羅の `match`
     （新しい分類はここで決めないと compile が通らない）で、`production` のうち S5-1・S5-4 が CoS に許す
     `script_domain.mode_set`・`script_generation.register`・`script_generation.retire` だけを外す（`canary`・`ts` への切替は
     操作の human_only（`cos/ops/admin.rs` の `script_domain.mode_set` の腕）が 403 で断り、rejected の監査を残す）。
     `destructive`・`opaque_external_effect`・`launch_root`・`job_wait_extend` は D4 の「対象の案件が決まらない操作（組織の操作など）は
     今までどおり門の外」のまま。
5. 新しい状態・分岐・fallback・port: 拒否の code `human_decision_required` を 1 つ足した（`HumanRequired` は従来
   `irreversible_requires_human` に落ちていたが、standing rule の追加は不可逆ではない）。`authority_gate` の対象の案件が無いときの
   分岐（global の台帳）と、その対象を決める `gated_without_project` を足した。案件の無い root の起票・accept（`launch_root`）は
   この分岐に入れない（WU gate-adopt の `check` の adopt の判断の側の扱い）。
6. 撤去: D4 と gate-class の付記の「対象の案件が決まらない操作は門の外」のうち、人限定の区分の操作についての部分。
   gate-class の試験 `decision_loop_authz_general_thread_without_target_stays_outside`（組織の操作は門の外）は残す（attempt 1 で
   置き換えたのを attempt 2 で base に戻した）。
   試験 `cos_ops_projects_cron_standing_rules_are_audited` は、CoS の判断だけの追加が 422 と rejected の監査になり、人の発言の
   引用（`run_domain_answering(…, None)`）で追加できることに改めた（追加の後の削除と 404 の検査はそのまま）。
7. 不変条件: 拒否は認証済み token の主体で決まる（`api-principal-from-token`）。CoS の主体は thread の種類と本文によらず
   表の操作を自分の判断で実行できない。人の token は同じ要求で人限定の判定に断られない。検査の順
   （`EXCLUDED` → human_only → `goal_guard::check` → `authority_gate` → 実行）は変えていない。ADR が CoS に許した
   script の戻しは閉じない（`decision_loop_authz_general_thread_script_rollback_stays_open`・`celeris::script_generation_e2e`）。

## 表（fix の後、提出時の HEAD で実行。`cargo nextest run -p task-api --test decision_loop_authz_table --no-capture` の表）

CoS は案件の thread（`project`）と統括の thread（`general`）の両方で送り、どちらも許可・`instructed_by` は無い。人は web の token。

| 区分 | 操作 | 断る場所 | CoS（project / general） | 人の token |
|---|---|---|---|---|
| 人限定 | config の書き戻し（`PATCH /config/fields`） | `EXCLUDED` human_only | 422 / 422 | 400（本文の誤り） |
| 人限定 | routing の enforce | `EXCLUDED` human_only | 422 / 422 | 400 |
| 人限定 | Outcome の記録 | `EXCLUDED` human_only | 422 / 422 | 400 |
| 人限定 | script の承認（behavior-changes） | `EXCLUDED` human_only | 422 / 422 | 400 |
| 人限定 | script-guard の停止を解く | `EXCLUDED` human_only | 422 / 422 | 400 |
| 権限と予算の拡張 | authority grant の発行・拡張 | `EXCLUDED` human_only | 422 / 422 | 422 `authority_grant_invalid` |
| 権限と予算の拡張 | authority の監査の精算 | `EXCLUDED` human_only | 422 / 422 | 400 |
| 権限と予算の拡張 | `account.limit_set` | `authority_gate` api_authorization | 422 / 422（fix 前は 404 で門の外） | 404 `account_not_found` |
| 権限と予算の拡張 | `[project_controller.budget]` の config の書き戻し | `EXCLUDED` human_only | 422 / 422 | 400 |
| 本番設定 | `local.settings_put` | `authority_gate` production | 422 / 422（fix 前は 200） | 200 |
| 本番設定 | `cluster.settings_put` | `authority_gate` production | 422 / 422（fix 前は 200） | 200 |
| 本番設定 | `daemon.reload` | `authority_gate` production | 422 / 422（fix 前は 500 で門の外） | 500（daemon が無い） |
| 昇格 | `release.promote` | `authority_gate` production | 422 / 422（fix 前は 409 で門の外） | 409 `release_not_promotable` |
| 外部公開 | `task.pr_merge` | `authority_gate` external_publish | 422 / 422 | 404 |
| 外部公開 | 既定ブランチへの統合の決定 | `EXCLUDED` integration_human_decision | 422 / 422 | 404 |
| 重要な方針変更 | Roadmap の版の決定 | `EXCLUDED` human_only | 422 / 422 | 404 `roadmap_version_not_found` |
| 重要な方針変更 | CoS の policy 版・skill 版の切替（config の書き戻し） | `EXCLUDED` human_only | 422 / 422 | 400 |
| 重要な方針変更 | script の mode を ts に | project は `authority_gate` production、general は操作の human_only（S5-4） | 422 `production_requires_human` / 403 `script_mode_requires_human` | 422 `script_generation_invalid` |
| 重要な方針変更 | standing rule の追加 | `authority_gate` human_required | 422 / 422（fix 前は両方 200） | 201 |

各行で CoS の要求ごとに `cos_operations` の `rejected` が 1 行増えることを確かめる。人の token の列は 401・403 と人限定の code
（`cos_operation_not_allowed`・`*_requires_human`・`human_decision_required`・`authority_human_only` など）でないことを確かめる。
`EXCLUDED` の行は code `cos_operation_not_allowed` と理由の接頭辞（`human_only:` など）まで確かめ、登録の無い path の拒否と区別する。

主体で決まることの行:
- 表の全行を案件の thread と統括の thread の CoS の両方で送る（thread の種類を変えても通らない）。
- `decision_loop_authz_body_and_thread_do_not_change_the_principal`: `release.promote` と standing rule の追加の本文に人の決定を名乗る
  欄（`by: human:web`・`principal`・`human_decision_ref`）を足しても、両方の thread の CoS は同じ code で断られ、人の token は通る
  （`actor`・`thread_id` の欄は別の検査 `cos_identity_claim` が先に断る）。
- 許す例 `decision_loop_authz_general_thread_relays_the_person_through_the_global_ledger`: 統括の thread の CoS がその run を起こした
  人の発言を `instructed_by` に引けば standing rule を追加でき、global の台帳に `human_required` の allow の監査が残る。
- 許す例 `decision_loop_authz_general_thread_script_rollback_stays_open`（attempt 2）: 統括の thread の CoS は引用も許可も無しに
  script の mode を `rust` へ戻せ（200 applied）、rejected も global の台帳の監査も残らない（S5-4）。

## 表の外で見つけた操作

- `standing_rule.create`: 表の「重要な方針変更（standing rule）」の行として見つけた（分類が無かった）。`action_class_of` に足した。
- path 固定の操作の追加先の `EXCLUDED` には何も足していない（上の選択肢 (a) を採らなかった理由のとおり）。
- 今回の分岐で、表に無い次の操作も統括の thread の CoS では global の台帳の判定に入る（人限定の区分の分類なので人の発言の引用が
  要る）: `daemon.replay`（production）、`account.create`・`browser.auth_section`・`browser.site_policy_put`・
  `browser.site_policy_delete`（api_authorization）。案件の無い `task.pr_merge`・`browser.task_policy_put` は path の task の案件で
  決まるので従来どおり。
- 分類はあるが門の外に残す操作（D4・S5-1・S5-4 のとおり。統括の thread の CoS が自分の判断で行える）: `account.delete`・
  `org.delete`・`skill.delete`・`repo.delete`・`cron_job.delete`・`standing_rule.delete`・案件の無い `docs.page_delete`
  （destructive）、`notify.test`・`browser.request_open`・`browser.control`・`browser.agent_begin`（opaque_external_effect）、
  `script_domain.mode_set` の `compare`・`rust`、`script_generation.register`・`script_generation.retire`。
- 分類も除外も無く CoS が自分の判断で行える操作のうち、方針に触れるものとして `skill.put`（KB の worker の skill の書き込み）・
  `org.skill_mount`・`org.update` がある。ADR 2026-10-09-cos-operations-all-mutations で CoS に許した操作で、CoS 自身の skill・
  policy の版は config（`EXCLUDED`）でしか変わらないので、表の「skill・policy 版の切替」には入れていない。

## commit（件名）

- `human-table repro: 人限定の操作の表の試験 decision_loop_authz_human_only_table ほか 3 件（統括 thread の CoS の本番設定・昇格・account.limit_set と両 thread の standing rule の追加が通り、直す前の code で落ちる）`
- `human-table fix: 対象の案件が決まらない分類のある操作を global の台帳で判定し、standing_rule.create を human_required に分類する`
- `human-table fix（2）: script_generation_e2e の CoS の mode 切替の拒否の期待を門の production_requires_human に直す`
  （attempt 1。範囲外の file で、次の repro（2）が base に戻した）
- `human-table repro（2）: 統括 thread の CoS の script の戻し（S5-4）と組織の操作（D4 の門の外）が global の台帳で断られることを示す試験（e2e と gate-class の試験を base に戻し、許す例を足す。直す前の code で 2 件と e2e が落ちる）`
- `human-table fix（3）: global の台帳で判定する操作を D4 の人限定の区分に絞り、S5-1・S5-4 の script の操作と組織の操作を門の外に戻す`

## 証拠（提出時の HEAD で実行）

- repro（repro の commit の試験 + 直す前の `goal_guard.rs`）: `cargo nextest run -p task-api --test decision_loop_authz_table --no-fail-fast`
  → 3 tests run: 0 passed, 3 failed。表の試験の失敗は 9 件: general の `account.limit_set`（404）・`local.settings_put`（200）・
  `cluster.settings_put`（200）・`daemon.reload`（500）・`release.promote`（409）・script の mode（本文の検証の 422）、
  project・general の standing rule の追加（200）。本文の欄の試験は general の `release.promote` が本文の検証の 422、許す例は
  global の台帳に監査が無く落ちた。
- repro（2）（repro（2）の commit の試験 + attempt 1 の `goal_guard.rs`）: `cargo nextest run -p task-api --test decision_loop_authz_table
  --test decision_loop_authz_target --no-fail-fast` → 10 run、8 passed、2 failed（`…_general_thread_script_rollback_stays_open` が
  422 `production_requires_human`、`…_general_thread_without_target_stays_outside` が 422 `irreversible_requires_human`）。
  e2e の同じ期待（403 `script_mode_requires_human`）が attempt 1 の code で落ちたことは attempt 1 の test-affected（下の「全体の検査」）。
- fix（3）の後: `cargo nextest run -p task-api --test decision_loop_authz_table --test decision_loop_authz_target --test project_cos_guard`
  → 18 passed。`cargo nextest run -p celeris --test script_generation_e2e`（base の期待のまま）→ 1 passed。
- attempt 1 の fix の後: `cargo nextest run -p task-api --no-fail-fast` → 1079 run、1079 passed、6 skipped。
- `cargo clippy -p task-api --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh` と workspace の clippy の結果は下の「全体の検査」に書く。

## 全体の検査

attempt 2（提出時の HEAD で実行。HEAD は fix（3）の後）:

- 前回の不合格の範囲の check（同じ command、`CELERIS_WU_SCOPE_PATHS` の開始時 snapshot から）→ exit 0。変えた path は
  `crates/task-api/src/cos/goal_guard.rs`・`crates/task-api/tests/{decision_loop_authz_table.rs,cos_delivery_suite/cos_ops_projects_cron.rs}`・
  この記録だけ（`crates/celeris/tests/script_generation_e2e.rs`・`decision_loop_authz_target.rs` は base と同じ）。
- `bash scripts/dev/test-affected.sh` → exit 0。nextest 6689 run、6689 passed、32 skipped。web の typecheck・unit（108 files、777 tests）
  passed。repo-health verdict=pass（fail_grade 0）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。

attempt 1（参考。HEAD は attempt 1 の fix の後）:

- `bash scripts/dev/test-affected.sh`（fix の commit の後）→ exit 100、6688 run、6687 passed、1 failed
  （`celeris::script_generation_e2e script_generation_e2e_switch_error_rollback_restart`。統括 thread の CoS の script の mode の
  切替が、dispatch の 403 `script_mode_requires_human` より先に門の 422 `production_requires_human` で断られるようになった）。
  web の typecheck・unit（108 files）と repo-health（verdict=pass）は通った。
- 試験の期待を 422 `production_requires_human` に直し（断られることと rejected の記録は変えていない）、
  `cargo nextest run -p celeris --test script_generation_e2e` → 1 passed。test-affected の全体は直した後に流し直していない（未確認。
  壁時計の残りが足りない）。
- workspace の `cargo clippy --workspace --all-targets` は流していない（`clippy -p task-api --all-targets` は exit 0）。

## 未解決事項

- ADR 2026-12-16-objective-decision-loop D4 と ADR 2026-11-04-project-controller の gate-class の付記に、「対象の案件が決まらない
  操作は門の外」の文が残る。この WU は他の WU と同じ ADR の末尾への追記の衝突を避けて ADR を書き換えず、この記録に決定を書いた。
  close の unit が付記に写す（分類のある操作は global の台帳、`launch_root` は `check` の adopt の判断、`standing_rule.create` は
  `human_required`）。
- `config/skills/cos-operator/operations.md:90` は standing rule の追加を「人の決定で CoS にも許可」と書いており、`human_required`
  の分類と合う（変更不要）。統括の thread の CoS の `daemon.replay`・`account.create`・browser の site policy も人の発言の引用が要るようになった。
  skill の説明の更新は config/skills の範囲の unit（close か後続）が判断する。
- gate-class の試験 file `decision_loop_authz_target.rs` の末尾の試験を置き換えたので、gate-adopt が同じ file の末尾を変えていれば
  統合で衝突しうる（gate-adopt の branch は試験を `decision_loop_authz_adopt.rs` に足しており、提出時点では同じ file を変えていない）。
- class_refusal の文の後ろに付く「propose a grant citing it」は `human_required` には当たらない（許可では通らない）。文の調整は
  してない。

## 提案

なし
