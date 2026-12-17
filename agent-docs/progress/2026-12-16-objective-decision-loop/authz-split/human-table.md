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
   - (b) `authority_gate` で、対象の案件が決まらない分類のある操作を global の台帳で判定する（採用）。global の台帳は定型の代答の
     分類しか許可を持てないので、本番設定・昇格・権限・不可逆・外部公開・外部の効果は人の発言の引用だけで通る。D4 の「延ばすのは
     `authority_gate` だけ」に沿い、4 か所目の判定を作らない。`standing_rule.create` は `action_class_of` に `HumanRequired` で足す
     （案件の thread でも統括の thread でも許可では通らず、人の発言の引用だけで通る）。
5. 新しい状態・分岐・fallback・port: 拒否の code `human_decision_required` を 1 つ足した（`HumanRequired` は従来
   `irreversible_requires_human` に落ちていたが、standing rule の追加は不可逆ではない）。`authority_gate` の対象の案件が無いときの
   分岐（global の台帳）を足した。案件の無い root の起票・accept（`launch_root`）はこの分岐に入れない（`check` の adopt の判断が
   断る。WU gate-adopt の `launch_adopted` の「the root has no project_id」）。
6. 撤去: D4 と gate-class の付記の「対象の案件が決まらない操作は門の外」（分類のある操作について）。gate-class の試験
   `decision_loop_authz_general_thread_without_target_stays_outside` を `…_uses_global_ledger` に置き換えた（同じ要求が 422
   `irreversible_requires_human` になり、global の台帳に拒否の監査が残り、案件の台帳には何も書かない）。
   試験 `cos_ops_projects_cron_standing_rules_are_audited` は、CoS の判断だけの追加が 422 と rejected の監査になり、人の発言の
   引用（`run_domain_answering(…, None)`）で追加できることに改めた（追加の後の削除と 404 の検査はそのまま）。
7. 不変条件: 拒否は認証済み token の主体で決まる（`api-principal-from-token`）。CoS の主体は thread の種類と本文によらず
   表の操作を自分の判断で実行できない。人の token は同じ要求で人限定の判定に断られない。検査の順
   （`EXCLUDED` → human_only → `goal_guard::check` → `authority_gate` → 実行）は変えていない。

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
| 本番設定 | `local.settings_put` | `authority_gate` production | 422 / 422（fix 前は 200） | 400 |
| 本番設定 | `cluster.settings_put` | `authority_gate` production | 422 / 422（fix 前は 200） | 200 |
| 本番設定 | `daemon.reload` | `authority_gate` production | 422 / 422（fix 前は 500 で門の外） | 500（daemon が無い） |
| 昇格 | `release.promote` | `authority_gate` production | 422 / 422（fix 前は 409 で門の外） | 409 `release_not_promotable` |
| 外部公開 | `task.pr_merge` | `authority_gate` external_publish | 422 / 422 | 404 |
| 外部公開 | 既定ブランチへの統合の決定 | `EXCLUDED` integration_human_decision | 422 / 422 | 404 |
| 重要な方針変更 | Roadmap の版の決定 | `EXCLUDED` human_only | 422 / 422 | 404 `roadmap_version_not_found` |
| 重要な方針変更 | CoS の policy 版・skill 版の切替（config の書き戻し） | `EXCLUDED` human_only | 422 / 422 | 400 |
| 重要な方針変更 | script の mode を ts に | `authority_gate` production | 422 / 422（fix 前の general は本文の検証の 422） | 400 |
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

## 表の外で見つけた操作

- `standing_rule.create`: 表の「重要な方針変更（standing rule）」の行として見つけた（分類が無かった）。`action_class_of` に足した。
- path 固定の操作の追加先の `EXCLUDED` には何も足していない（上の選択肢 (a) を採らなかった理由のとおり）。
- 今回の分岐で統括の thread の CoS の次の操作も global の台帳の判定に入る（表には無いが、分類があるので人の発言の引用が要る）:
  `daemon.replay`・`script_generation.register`・`script_generation.retire`・`account.create`・`account.delete`・`org.delete`・
  `skill.delete`・`repo.delete`・`cron_job.delete`・`standing_rule.delete`・`notify.test`・browser の分類の操作。task-api の試験は
  全て通った（統括の thread の CoS でこれらを自分の判断で実行する試験は無かった）。
- 分類も除外も無く CoS が自分の判断で行える操作のうち、方針に触れるものとして `skill.put`（KB の worker の skill の書き込み）・
  `org.skill_mount`・`org.update` がある。ADR 2026-10-09-cos-operations-all-mutations で CoS に許した操作で、CoS 自身の skill・
  policy の版は config（`EXCLUDED`）でしか変わらないので、表の「skill・policy 版の切替」には入れていない。

## commit（件名）

- `human-table repro: 人限定の操作の表の試験 decision_loop_authz_human_only_table ほか 3 件（統括 thread の CoS の本番設定・昇格・account.limit_set と両 thread の standing rule の追加が通り、直す前の code で落ちる）`
- `human-table fix: 対象の案件が決まらない分類のある操作を global の台帳で判定し、standing_rule.create を human_required に分類する`
- `human-table fix（2）: script_generation_e2e の CoS の mode 切替の拒否の期待を門の production_requires_human に直す`

## 証拠（提出時の HEAD で実行）

- repro（repro の commit の試験 + 直す前の `goal_guard.rs`）: `cargo nextest run -p task-api --test decision_loop_authz_table --no-fail-fast`
  → 3 tests run: 0 passed, 3 failed。表の試験の失敗は 9 件: general の `account.limit_set`（404）・`local.settings_put`（200）・
  `cluster.settings_put`（200）・`daemon.reload`（500）・`release.promote`（409）・script の mode（本文の検証の 422）、
  project・general の standing rule の追加（200）。本文の欄の試験は general の `release.promote` が本文の検証の 422、許す例は
  global の台帳に監査が無く落ちた。
- fix の後: `cargo nextest run -p task-api --no-fail-fast` → 1079 run、1079 passed、6 skipped。
- `cargo clippy -p task-api --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh` と workspace の clippy の結果は下の「全体の検査」に書く。

## 全体の検査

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
- `config/skills/cos-operator` に CoS が standing rule を自分の判断で追加できるという説明があれば古くなる（config/skills は範囲外で
  未確認）。
- gate-class の試験 file `decision_loop_authz_target.rs` の末尾の試験を置き換えたので、gate-adopt が同じ file の末尾を変えていれば
  統合で衝突しうる（gate-adopt の branch は試験を `decision_loop_authz_adopt.rs` に足しており、提出時点では同じ file を変えていない）。
- class_refusal の文の後ろに付く「propose a grant citing it」は `human_required` には当たらない（許可では通らない）。文の調整は
  してない。

## 提案

なし
