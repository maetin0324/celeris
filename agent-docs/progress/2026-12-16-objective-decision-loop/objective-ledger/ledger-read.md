---
title: objective-decision-loop objective-ledger ledger-read — 目的ごとの判断の読み取り（task_ops::objective_ledger）と triage の照合
tasks: [01MA0AD5A8CJNY7HST91Y91X4N]
status: done
updated: 2026-12-17
---
# objective-ledger / ledger-read

完了日: 2026-12-17。[ADR 2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) の D2 と付記 A3・A5・A6・A7 の読み取りを、新しい module `task_ops::objective_ledger` に置いた。`triage_match` は件の指紋と案件の判断を照合し、候補 `objective_decided`・`objective_reevaluate` を付ける。

## 実装前 brief
1. 根本原因: 判断の表（store の WU）はできたが、読む側が無い。同じ指紋の再送と前の判断を照合できず、保留の再評価条件に当たったかも判定できない。そのため受信箱の同じ件が、CoS には毎回新しい件として届く。
2. 責務 owner: `task_ops::objective_ledger`（読み取りと指紋）、`task_ops::triage_match`（候補）、`MatchInput` の作り手 `task_dispatch::cos_context::with_triage_match`・`task_api::cos::inbox::reserved`。
3. 既存の再利用先: `task_core::objective_decisions::list_for_project`、`project_budget::failure_signature`、`health_debt::DEBT_KEY_PREFIX`・`debt_key` の形、`human_inbox::item_task_id`・`InboxKind`、`store::idempotency_keys_with_prefix`、`decision_get`、`Event::Retried`、`tree::root_id_of`・`tree_parent`、`report::truncate_chars`。
4. 選択肢: (a) 件の指紋を平らな 1 つの集合で返す。(b) 件の中の仕事ごと（失敗した task 1 件、下書き 1 件、決定が名指す提案 1 件）に返す。(b) を採った。(a) だと、下書き 2 件のまとまりのうち 1 件だけが判断済みのときも、件全体が「判断済み」になり、もう 1 件を同じ理由で閉じてしまう。件の案件は thread からでなく、仕事の task から取る。統括 CoS の thread は案件を持たず、統括 CoS の判断は root の案件に記録されるため。
5. 新しい状態・分岐・fallback・port: 状態と fallback は無し。port は `MatchInput.source_key` と `Candidate.decision`（候補の根拠の 1 行）、候補の種類 `objective_decided`・`objective_reevaluate`。分岐は「仕事が全部判断済みのときだけ `objective_decided`」と「件と関わりの無い保留の期限は triage に出さない（定期の見直しが届ける。付記 A5 (3)）」。
6. 撤去対象: 無し。旧い仕組みは置き換えていない。
7. 不変条件: 同じ指紋の再送は前の判断（close・reject・hold）と照合され、違う指紋・判断の無い仕事・ほかの案件は判断済みにならない。再評価は保留の条件に当たったときだけ来て、同じ鍵の新しい判断で扱い済みになる。照合は store を読むだけで、LLM を呼ばない。確かめる試験は下の表。

## 変更
- `objective-ledger ledger-read repro: …（15 件が落ちる）` — 試験と、compile して落ちる最小の stub（`MatchInput.source_key`・候補の型・作り手の変更を含む）。
- `objective-ledger ledger-read fix: …` — `objective_ledger` の本体。

| 受け入れ条件 | 実装 | 試験（接頭辞 `decision_loop_objective_ledger_`） |
|---|---|---|
| 0 読み取り | `latest_by_key`・`open_objectives`・`fingerprint_of`（`FingerprintSource`）・`last_answer`・`settled_answer`・`due_reevaluations`・`item_fingerprints`・`item_objectives`・`match_occurrences`・`evidence_scopes`・`decided_line`・`reevaluation_line` | `reads_the_last_decision_of_each_key`、`fingerprints_use_the_existing_keys`、`settles_a_resend_only_by_close_reject_hold`、`reevaluates_a_hold_only_on_its_condition`、`a_newer_decision_handles_the_hit`、`a_due_hold_is_not_also_decided` |
| 1 作り手 | `MatchInput.source_key`。`with_triage_match` は `item.source_key`、`cos/inbox.rs::reserved` は `InboxItem.id` を渡す | `prompt_lines_show_the_decisions_on_record`（task-dispatch）、`matches_the_derived_inbox_items`（task-api。受信箱が導く件の id で照合が引ける） |
| 2 候補 | `triage_match::match_with` が `ItemObjectives` を受け、`OBJECTIVE_DECIDED`・`OBJECTIVE_REEVALUATE` を足す。`prompt_line` は「<種類> の候補（判断済み: <鍵> <種類> <理由>）」「…（再評価: <鍵> <当たった条件>）」 | `triage_marks_a_decided_failure`、`triage_reevaluates_a_due_hold`、`triage_needs_every_draft_and_proposal_decided` |
| 件の指紋 | 失敗・下書き・決定 | `failed_item_is_the_last_failure`、`draft_item_names_its_keys_findings_and_followups`、`decision_item_names_the_proposals_it_asks_about`、`evidence_scope_follows_the_tree_and_retries` |

件の指紋の規則（付記 A3。ほかの種類の件は指紋を持たず、今までどおり）:
- `failed`: task の最後の失敗の署名。範囲（付記 A6）は案件と、閉包にこの task を含む root（木の root と `Event::Retried` を上って辿る）。
- `draft_accept`: 下書きごとに、冪等キー、repo health の起票なら finding の fingerprint、worker の run が宣言した後続なら `followup:<root の先頭 12 字>:<件名の sha256 の先頭 12 hex>`。
- `decision`: 問いが名指す提案ごとに `proposal:<12 字>:p<番号>`（「提案 2・3」「01M9XHZM5SNR の提案 6」、指紋そのもの）。持ち主か番号を決められない書き方（「提案 4 の提案 1」「提案 3 件」）なら指紋を持たない。

## repro と fix の出力
- repro の commit: `cargo nextest run --no-fail-fast -p task-ops -p task-dispatch -p task-api -E 'test(decision_loop_objective_ledger_)'` → exit 100、`15 tests run: 0 passed, 15 failed`。stub は空の判断・空の指紋を返すので、`left: None` / `left: []` / `left: [None, None]` などで落ちる。
- fix の commit: 同じ command → exit 0、`15 tests run: 15 passed`（triage・reviewer_not_judged を足した `206 tests run: 206 passed`）。
- repro は stub で一様に落ちる。そのため fix の code から仕組みを 1 つずつ外し、対応する試験だけが落ちることも確かめた（確かめた後に戻した）。

| 外したもの | 落ちた試験 |
|---|---|
| 保留より後の出来事だけを数える条件 | `reevaluates_a_hold_only_on_its_condition`・`a_newer_decision_handles_the_hit` |
| 証拠から保留が答えた指紋を除く条件 | `reevaluates_a_hold_only_on_its_condition`・`triage_reevaluates_a_due_hold` |
| `Event::Retried` を辿る項 | `evidence_scope_follows_the_tree_and_retries` |
| 仕事が全部判断済みのときだけの条件 | `a_due_hold_is_not_also_decided`・`triage_needs_every_draft_and_proposal_decided` |
| 件と関わりの無い期限を除く条件 | `triage_reevaluates_a_due_hold` |
| `hold` を判断済みに数える項 | `a_due_hold_is_not_also_decided`・`settles_a_resend_only_by_close_reject_hold`・`triage_reevaluates_a_due_hold`・`triage_marks_a_decided_failure` |

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- 前回の run の後、celeris の check `bash scripts/dev/test-affected.sh` は `exec failed: io error: No such file or directory (os error 2)` で不合格になった。これは command を起動できなかった失敗で（`review.rs` の `exec_check_once` が `Workspace::exec` の `Err` をそう書く）、試験の結果ではない。起動の何が無かったか（作業場所・check の枠の置き場所など）は、この run からは未確認。成果は変えず、同じ cwd から同じ command を走らせ直した（下の結果）。
- `bash scripts/dev/test-affected.sh` → exit 0（`7483 tests run: 7483 passed (8 slow), 33 skipped`、web の tsc と unit 試験も通過）。repo health は `verdict=pass`、`fail_grade=0 new=0 worsened=0`。
- `cargo nextest run -p task-ops -p task-dispatch -p task-api -E 'test(/decision_loop_objective_ledger_/)'` → exit 0、`15 tests run: 15 passed`
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 範囲（`objective_ledger`・`triage_match`・`lib.rs`・`cos_context`・`cos/inbox.rs`・試験・この記録）の外の path は無い。`crates/task-core/src/store` と `crates/task-dispatch/src/dispatcher` の本体は変えていない。

## ADR との違い（後続の unit と close へ）
- `item_fingerprints(store, source_kind, source_key)` は付記 A3 の 4 つ目の引数 `project_id` を取らない。案件は件の仕事の task から決める。統括 CoS の thread には案件が無いため。
- `due_reevaluations(decisions, occurrences, now)` は store を読まない（計画の objective のとおり、材料と `now` を引数で受ける）。材料の読み（定期の見直しの「範囲の task の失敗」、完了のまとめの指紋）は review-due・facts の unit が組み立てる。失敗 1 件の範囲は `evidence_scopes` で、件の読みと同じものを使える。

## 未解決事項
- 失敗の種類の対応（理由が `review_fail` なら `review_failed`）は `fingerprint_of` にあり、並行の budget の WU が足した `project_budget::failure_event_signature` と同じ規則が 2 か所になる（この WU の範囲に `project_budget.rs` が無く、budget の WU は未統合だった）。統合の後、facts の unit（範囲に `objective_ledger` がある）が `FingerprintSource::Failure` の腕をその呼び出しに替える。
- reviewer の不合格の理由は常に `review_fail` なので、その署名は案件のすべての review の不合格で同じになる（付記 A4 の規則どおり）。ある review の不合格を `close`・`reject` すると、同じ案件の別の review の不合格も「判断済み」の候補になる。候補には判断の理由が出るので CoS が見分けられるが、skills-v15 の規則で扱う必要がある。
- 付記 A5 のとおり、同じ鍵に新しい判断があると前の `hold` は再評価の対象から外れる。その `hold` が答えた指紋の再送は、「判断済み（hold）」と出る。
- 付記 D2 のとおり、`close` の後の同じ指紋は「判断済み」で、実際の再発と再送を区別しない（再評価条件は `hold` にだけ効く）。
- 下書きの件は、task から冪等キーを引く口が store に無いので、鍵の行を全部 1 回読む（下書きの件のときだけ）。
- `docs/architecture-map.md` に `task_ops::objective_ledger` の行を足していない（この WU の範囲の外）。

## 提案
なし
