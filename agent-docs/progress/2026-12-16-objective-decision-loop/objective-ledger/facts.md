---
title: objective-decision-loop objective-ledger facts — root の完了のまとめの facts（目的ごとの判断）と CoS の指示文
tasks: [01MA0AD5A8CJNY7HST91Y91X4N]
status: done
updated: 2026-12-17
---
# objective-ledger / facts

完了日: 2026-12-17。[ADR 2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) の D2・D3 と付記 A4・A5 の facts を、`task_ops::root_done` の `RootDoneFacts` と `facts_block` に足した。CoS の指示文の変更の範囲を `objective.decide` と、その記録を `basis` に持つ操作に限った。

## 実装前 brief
1. 根本原因: root の完了のまとめの facts（`task_ops::root_done::collect`・`facts_block`）は、目的ごとの判断の表（`objective_decisions`）を読まない。そのため同じ root の再完了（同じ指紋の再送）も毎回新しい件として CoS に届き、提案ゼロの未達・障害でも判断を求める行が無い。指示文は「task や組織は変更しないこと」のままで、CoS が判断を記録する経路を指していない。症状は CoS のまとめに出るが、原因は facts の材料と指示文にある。
2. 責務 owner: facts は `task_ops::root_done`（新しい子 module `root_done::objectives` に材料の読み `read_objectives` と判定 `judge`・文 `objective_lines`）。指示文は `task_dispatch::dispatcher::cos_chat::root_done` の `COS_INSTRUCTION`。読みを `RootDoneInputs` に載せるのは今までどおり `task_dispatch::root_done_probe`（`facts_unless_delivery_waits` が new の行で `now` を渡す）。
3. 既存の再利用先: `objective_ledger` の `fingerprint_of`・`last_answer`・`settled_answer`・`due_reevaluations`・`open_objectives`・`evidence_scopes`・`decided_line`・`reevaluation_line`、`project_budget::same_failure_count`・`failure_event_signature`、`objective_decisions::list_for_project`・`ADOPTED_ROOT_KEY_PREFIX`、`SqliteStore::db_waits_for`（DB の待ち）、`root_done::done_transition_seq`・`excerpt`・`LIST_MAX`、試験は `cos_chat_root_done.rs` の `root_with_progress`・`fixture`。
4. 選択肢: (a) 材料を `root_done_probe` が読んで `RootDoneInputs` に渡し、判定は `collect` の中の純粋関数（採用）。(b) dispatcher の `cos_chat/root_done.rs` で読む。(c) CoS に API で判断を読ませる。(a) は既存の分担（読みは呼び出し側、事実は `collect`）を保ち、dispatcher の本体の行を増やさない。(b) は dispatcher module の行が増え、Objective も禁じる。(c) は事実が run ごとに変わり、決定的でない。queued の行（通知の本文を作るだけ）では材料を読まない（同じ root で同じ失敗の数え上げを 2 回しない）。
5. 新しい状態・分岐・fallback・port: 状態・fallback・wake の種類は無し。port は `RootDoneInputs.objectives`・`RootDoneFacts.objectives`（`ObjectiveFacts`）と `FactsProbe.objectives`（読みの時間。`cos.root_done.facts.objectives.*`）。分岐は指紋ごとの答え 4 種（判断なし・判断済み〈close・reject・hold〉・対応中〈adopt・integrate〉・再評価）と、求める判断 3 種（要判断・達成・未確認）。未確認は、判定の記録が無い条件・受け入れ条件なし・進捗ファイルなしで、達成とも未達とも決められないとき（達成と扱わない。`completion-not-self-reported`）。
6. 撤去対象: 指示文の「task や組織は変更しないこと」、`objective_ledger::fingerprint_of` の失敗の種類の写し（`project_budget::failure_event_signature` の呼び出しに替えた。ledger-read の未解決事項）、`root_done_finish` の使っていない引数 `_facts`。
7. 不変条件: 同じ指紋の再送（reopen 後の再完了）は前の判断（close・reject・hold）で「判断済み」になり、何も求めない。dispatcher は再送で task・受信箱の件・escalation・通知の経路・wake を作らない。保留は再評価条件（違う指紋の失敗・期限）に当たったときだけ「再評価」になる。失敗の回数の数え方は `same_failure_count` の 1 つ。dispatcher に LLM を入れない。試験は下の表。

## 変更
- `objective-ledger facts repro: …（6 件が落ちる）` — 試験 6 件と、compile して落ちる最小の stub（`root_done::objectives` の型と、何も読まない `read_objectives`・何も判定しない `judge`・何も書かない `objective_lines`、`RootDoneInputs.objectives`・`RootDoneFacts.objectives`、`root_done_probe` の読みの配線）。指示文は旧いまま。
- `objective-ledger facts fix: …` — `root_done::objectives` の本体、指示文、`fingerprint_of` の写しの撤去。
- `objective-ledger facts record: …` — この記録。
- `objective-ledger facts test: …` — 提案・followups の指紋と、adopt から作った root の鍵の試験 1 件を足した（下の「足した試験」）。

facts の節「目的ごとの判断」（`facts_block` の提案の後）:
- `この root の目的の鍵`: adopt の判断から作った root（付記 A1 の結び付き。retry の元・木の root を含む）はその判断の鍵、ほかは `goal:<root id の先頭 12 字>`。
- `開いている目的`: 案件の今の判断が close・reject でない鍵（`open_objectives`）。
- `この root の指紋`: `root_done:<task id>`（完了）、`proposal:…:p<番号>`（提案）、`followup:…`（followups.json）、失敗の署名（この root の `Transitioned{to: Failed}`）ごとに「判断なし」「判断済み: <鍵> <種類> <理由>」「対応中: <鍵> <種類> <理由>」「再評価: <鍵> <当たった条件>」。
- この root の指紋の答えでない再評価の来た保留（期限の到来など）は「再評価: …」の行。
- `要判断（adopt か hold）`: 不合格の条件・未解決事項（完了の指紋）、障害（失敗の署名ごと）。指紋が判断なしか再評価のときだけ。
- `達成（close を記録）`: 全条件が合格で未解決事項なし。完了の指紋が判断済みでないとき（adopt・integrate の後の達成は close を求める）。
- `未確認（達成とも未達とも決められない）`: 判定の記録が無い条件・受け入れ条件なし・進捗ファイルなし。
- `同じ署名の失敗の回数`: `same_failure_count(store, project, 署名, since)`。since はその指紋に答えた最後の判断の時刻（無ければ全期間）。
- `案件の待ち`: blocked の root と、DB の待ち（依存先・一時停止・案件の停止。`db_waits_for`）のある終端でない root の数と id。
- 案件の無い root は「目的ごとの判断: 記録先なし（案件の無い root）」。

| 受け入れ条件 | 実装 | 試験 |
|---|---|---|
| 0 facts の項目 | `root_done::objectives`（`read_objectives`・`judge`・`objective_lines`）、`RootDoneInputs.objectives`・`RootDoneFacts.objectives`、`root_done_probe` の読み | task-ops `decision_loop_objective_facts_zero_proposals_with_unmet_or_incident_asks_for_a_judgment`・`_achieved_asks_close_and_a_resend_after_close_is_decided`・`_hold_settles_a_resend_and_reevaluates_on_evidence_and_deadline`・`_waiting_roots_and_same_failure_counts`・`_names_proposals_followups_and_the_adopted_key` |
| 1 失敗の回数 | `read_objectives` が `project_budget::same_failure_count` を呼ぶだけ。`fingerprint_of` の失敗の腕は `failure_event_signature` | `_waiting_roots_and_same_failure_counts`（全期間 2 回、判断の後 0 回） |
| 2 指示文 | `COS_INSTRUCTION` | task-dispatch `decision_loop_objective_facts_instruction_allows_only_recorded_decisions`（旧い文が無い、新しい文がある） |
| 3 再送で何も増えない | 判断済みの指紋は何も求めない | task-dispatch `decision_loop_objective_facts_resend_after_close_makes_no_task_or_question`（達成 → close の記録 → reopen → 再完了。tasks・cos_inbox_items・cos_notification_routes・root_done_summary 以外の通知・project_wakes・objective_decisions・作成と問いの events の数が同じ。まとめの通知だけが完了ごとに 1 行） |

既存の試験では検出できない理由: root_done の試験（task-ops・task-dispatch）は判断の表を読まず、「要判断」「達成」「判断済み」の行も、再完了で何も作らないことも見ていない。再起動の試験は同じ完了の event の読み直しだけを見ている。

## repro と fix の出力
command: `cargo nextest run -p task-ops -p task-dispatch -E 'test(decision_loop_objective_facts_)' --no-fail-fast`
- repro の commit: exit 100、`6 tests run: 0 passed, 6 failed`。stub は facts に節を出さず、指示文は旧いままなので、行の assert（`objectives/tests.rs` の 158・201・259・341 行、`cos_chat_root_done.rs` の 815・869 行）で落ちる。
- fix の commit: exit 0、`6 tests run: 6 passed`（`test(decision_loop_objective_) | test(root_done)` を合わせて `54 tests run: 54 passed`）。
- repro は stub で一様に落ちるので、fix の code から仕組みを外し、対応する試験だけが落ちることも確かめた（確かめた後に戻した）。3 つを同時に外して `4 tests run: 1 passed, 3 failed`。

| 外したもの | 落ちた試験 |
|---|---|
| 判断済みの指紋に判断を求めない条件（`FingerprintAnswer::open`） | `_hold_settles_a_resend_and_reevaluates_on_evidence_and_deadline` |
| 失敗の回数の数え始め（最後の判断の時刻） | `_waiting_roots_and_same_failure_counts` |
| 判断済みの完了に close を求めない条件 | `_achieved_asks_close_and_a_resend_after_close_is_decided` |

### 足した試験（test の commit）
- `decision_loop_objective_facts_names_proposals_followups_and_the_adopted_key`（task-ops）: 進捗の提案（番号ごと）と followups.json の件名が指紋に並び、答えた判断のあるものだけが判断済みになる。提案が判断なしでも要判断にしない。adopt の判断から作った root と、その retry の後継の目的の鍵がその判断の鍵になる。
- repro の commit の stub（`root_done/objectives.rs` を repro の commit の内容に戻した）で `cargo nextest run -p task-ops -E 'test(decision_loop_objective_facts_)' --no-fail-fast` → exit 100、`5 tests run: 0 passed, 5 failed`（新しい 1 件を含む。確かめた後に戻した）。
- 鍵の引き方を「この root の id だけ」に替えると（付記 A6 の閉包を見ない）、この試験だけが落ちた（`5 tests run: 4 passed, 1 failed`。戻した）。

## 証拠（提出時の HEAD（test の commit）で実行。基準は `$CELERIS_WU_BASE`）
- `bash scripts/dev/test-affected.sh` → exit 0（`7503 tests run: 7503 passed (32 slow), 33 skipped`、web の unit 試験 `777 passed`、`repo-health: verdict=pass … fail_grade=0`、`repo_health_gate: all checks passed`）。所要は約 30 分（05:35〜06:05 UTC）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `cargo nextest run -p task-ops -p task-dispatch -E 'test(decision_loop_objective_facts_)'` → exit 0（`7 tests run: 7 passed`）
- `cargo nextest run -p task-ops -p task-dispatch -E 'test(decision_loop_objective_) | test(root_done)'` → exit 0（`55 tests run: 55 passed`）
- 範囲 check（計画の command と同じ）→ exit 0（範囲の外の path なし）
- `git merge-tree --write-tree` で decide-op・review-due の branch との機械的な merge を試し、衝突なし。
- 前回の run の test-affected は、私が付けた timeout 1680 秒で打ち切られた（exit 124）。そのときの「12 failed」は、ログの末尾のとおり全部 SIGTERM で止まった試験で、試験の失敗ではない。

## 範囲と行数
- 変えた path: `crates/task-ops/src/root_done.rs`・`root_done/objectives.rs`（新規）・`root_done/objectives/tests.rs`（新規）・`root_done/tests.rs`、`crates/task-ops/src/objective_ledger.rs`・`objective_ledger/tests.rs`、`crates/task-ops/src/followup/tests.rs`、`crates/task-dispatch/src/root_done_probe.rs`、`crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs`、`crates/task-dispatch/src/dispatcher/tests/{cos_chat_root_done,followups}.rs`、この記録。
- `crates/task-dispatch/src/dispatcher` の本体は `cos_chat/root_done.rs` だけで、行は base から 1 行減った（指示文で 1 行増え、使っていない引数 `_facts` を消して 2 行減った）。`crates/task-core/src/store` は変えていない。

## 未解決事項
- 付記 D2 のとおり、close の後の同じ指紋は「判断済み」で、再完了の facts に新しい未達点があっても判断を求めない（未達点の行は facts に残る）。
- 失敗の署名は root 自身の失敗だけを見る（木の子の失敗・retry の元の root の失敗は入れない。付記 A4 と同じ範囲）。ほかの root の失敗による保留の再評価は、定期の見直し（review-due）と triage の候補が届ける。
- `same_failure_count` は案件の全 root の events を読む。失敗のある root の完了のときだけ、new の行で 1 回呼ぶ（queued の行では読まない）。案件の root が多いと tick の時間が延びうる（`cos.root_done.facts.objectives.*` に出る）。
- Outcome に結び付く root の鍵（`outcome:<id>`）は facts が自動では出さず、文で示すだけ（Roadmap の結び付きを読んでいない）。
- `objective.decide` は skill の表にまだ無い（decide-op の未解決事項。skills-v15 が足す）。それまで CoS は指示文と API の文書から操作を知る。
- `docs/architecture-map.md` に `root_done::objectives` を足していない（この WU の範囲の外）。
- [ADR 2026-10-15-root-done-cos-summary](../../../adr/2026-10-15-root-done-cos-summary.md) の付記 2026-12-16 は「task や組織は変更しないこと」を「残す（差し替えは unit objective-ledger）」と書いたまま。差し替えは済んだが、この ADR は WU の範囲の外なので直していない。

## 提案
なし
