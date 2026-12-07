---
title: goal-loop ui-path（既存の Web・Chat・overview で目標から成果物まで辿れることと、人の修正・採否の反映）
tasks: [01M985CY4Z8ZDXJVP7RJZXHNBE]
status: running
updated: 2026-12-07
---
# goal-loop ui-path

親 01M9297Q5X48W0KRTP7Q02MFMS（戦略実行基盤の実用化）の Outcome o2「既存の画面で人が辿り・直し・採否できる」を担う task。
この file は WorkUnit trace-audit が作った監査の表（code は変えていない）。基準は `$CELERIS_WU_BASE`（task では `git merge-base HEAD main`）。

## 結論

- 9 項目は全て案件の画面 `/projects/:id`・受信箱・Chat のどこかに表示がある。欠けの無い項目は 4 件（2 戦略・4 反証・5 次の行動・9 成果物）で、
  表示と vitest・web/e2e の spec がそろう。残る 5 件（1・3・6・7・8）は表示の一部か試験が欠ける（8 は e2e だけ）。
- 欠けは 6 件（下の「欠けの一覧」）。主なもの: Roadmap の未承認の提案の達成条件を読めない、Outcome の到達の記録を付ける画面が無い、
  controller の問いの再開の条件が案件の画面に無い、案件の画面の「判断待ち」link が案件で絞らない、Roadmap の承認・却下と blocked の
  再開を e2e で辿る spec が無い、goal-grader の判定を Outcome の行から辿れない。
- 人の 4 操作（Roadmap の修正、戦略の承認・却下、決定の回答、待ちの解除）は、どれも `human_epoch` を増やす API を通り、controller の
  wake（`human_changed`・`decision_answered`）と計画の unit の開始に届く。Rust の試験はあるが、Web の操作から反映までを通す e2e は無い
  （WorkUnit human-ops-e2e が担う）。

## 9 項目の辿り方

画面の名前は `/projects/:id` の節の見出し（`web/features/projects/project-detail-view.tsx` の `ProjectSection`）。
「自動運営」節の中身は `project-controller-panel.tsx`（Roadmap panel・許可 panel を含む）、「案件の概要（14 項目）」節は
`project-overview-panel.tsx`。API の path は `/api/v1/…`（Web は gateway の `/api/…` から呼ぶ）。
試験の書き方: vitest は「file › 試験名」、e2e は「spec › 試験名」、Rust は試験の関数名。

| # | 項目 | 画面と操作の手順 | API | 確かめた試験 | 欠け・対応 |
|---|---|---|---|---|---|
| 1 | 目標と達成条件 | `/projects/:id` →「自動運営」の「長期方針」（brief.objective、折りたたみ「人の依頼文（正本）」を開く）→「途中目標の到達」（Outcome ごとの達成・未達、根拠の root、到達の記録の有無）→ 同じ節の「Roadmap」（承認済みの版の Outcome の id・達成したい状態・acceptance の箇条・状態・担った root）。「案件の概要（14 項目）」の「原目的」は依頼文の sha256。Chat は頁の上の CoS の link（`ProjectCosLink`）で案件の CoS thread を開く（目標は CoS の発言としてだけ出る） | `GET /projects/{id}`（project.request・brief）、`GET …/controller`（summary.outcomes）、`GET …/roadmap`、`GET …/roadmap/history`、`GET …/overview`（original_goal） | vitest `project-controller-panel.test.tsx` ›「6 つの欄の中身を出す」「P2-J: 未達・達成・待機の理由・承認の範囲・次の wake・上限・最後の判断を出す」、`project-roadmap-panel.test.tsx` ›「Outcome の状態と担った root を出し、提案には承認・却下を置く」「承認済みの版が無ければ block を読むと伝え、送信中は押せない」。e2e `parity/project-controller.spec.ts` ›「parity: /projects/:id 自動運営の画面と mode の切り替え」（controller-policy・controller-outcomes の文と project-roadmap の表示）。Rust `project_roadmap_human_approval_advances_and_supersedes` | 欠け: 未承認の提案は change_reason と差の id（追加・取り下げ・条件の変更）だけを出し、提案の Outcome の title・acceptance を出さない。人は承認の前に達成条件を読めない。e2e は Roadmap の表を読まない（表示の有無だけ）。対応: 画面 Roadmap panel の提案の行に提案の版の Outcome の title・acceptance を出す。API は既存の `GET …/roadmap/history`（versions[].outcomes）で足りる |
| 2 | 現在の戦略と根拠 | `/projects/:id` →「案件の概要（14 項目）」の「承認戦略」（strategy_id・承認された版・承認者・回答待ちの版・古い理由）と「候補の比較」（候補の状態・選択・実験の task 数）→ 行の link「成果物 strategy/<id>/v<n>.json」で `/tasks/:id?tab=artifacts` の viewer を開き、根拠（候補・反証の条件・識別実験）を読む。承認の根拠は決定 `strategy-approve-v<n>`（task 詳細の決定の行）。Chat: CoS が出した戦略の案は会話の中の案として出て、採用・却下・コメントができる（「採用は承認ではない」と表示） | `GET …/overview`（items.approved_strategy・candidates と links の artifact）、`GET /tasks/{id}/artifacts`、`GET /decisions`、`POST /chat/threads/{t}/messages/{m}/review`（案の採否） | vitest `project-overview-panel.test.tsx` › `project_overview_panel_lists_fourteen_items_in_adr_order`、`entry_summary_formats_item_details`、`project_overview_panel_links_drill_down_to_existing_routes_and_https_only`。e2e `work/project-overview.spec.ts` ›「概要は 14 項目を決めた順に出し、印を文字で区別し、強い警告だけを先頭にまとめる」「log・Notebook・作業ツリー・task 付きの Git・文献・chat の thread・task へ移る」、`chat/proposal-review.spec.ts` ›「却下: CoS の戦略の案は添付の sha256 と path で送り、状態が却下になる」。Rust `project_overview_strategy_versions_from_decisions_not_artifact_scan`、`project_overview_unapproved_strategy_is_not_marked_approved`、`project_overview_operator_answered_strategy_is_not_approved`、`project_overview_stale_strategy_is_contradicted_with_strong_warning` | なし |
| 3 | 実測の進捗 | `/projects/:id` →「自動運営」の「途中目標の到達」（達成・未達、根拠の root、到達の記録）と「Roadmap」の Outcome の状態（未着手・進行中・到達・取り下げ）→「案件の概要」の「検証の状況」（仮説ごとの支持・反証・未確認の数）と「最新に得た知見」（評価の軸の値・判定）→「途中目標と仕事」（子 n/m 完了と状態）と「計画の DAG」。goal-grader の判定（root の成果物の `goal-grader/<o>/verdict.json`）は「成果物」節で root を開き、名前で探す | `GET …/controller`（summary.outcomes）、`GET …/roadmap`、`GET …/overview`（verification・latest_findings）、`GET /projects/{id}`（tasks・project_plan）、`GET /tasks/{id}/artifacts` | vitest `project-controller-panel.test.tsx` ›「P2-J: …」、`project-overview-panel.test.tsx` › `project_overview_panel_reads_task_status_from_project_detail`。e2e `parity/projects.spec.ts` ›「parity: /projects/:id 表示・計画 DAG・仕事の木・成果物」、`parity/project-controller.spec.ts` ›「parity: /projects/:id 自動運営の画面と mode の切り替え」。Rust `project_overview_evaluation_axes_shown_separately`、`project_roadmap_root_links_and_reached_need_rust_evidence` | 欠け: 成果物を読む独立 grader の判定（verdict.json）を Outcome の行から辿る link が無く、試験も無い。対応: 画面「途中目標の到達」の Outcome の行に根拠の root の verdict.json への成果物 link を出す。API は既存の `GET /tasks/{id}/artifacts` で名前を引く（新しい欄は要らない見込み。未確認） |
| 4 | 反証された仮説 | `/projects/:id` →「案件の概要」の「仮説」（印: 確認済み・推定・要判断・矛盾・反証）と「反証」（仮説・反証の文・参照の数）、「検証の状況」の反証の数。強い警告（「矛盾・反証・失効がある」「反証が戦略に反映されていない」）は概要の先頭にまとまる。「候補の比較」で選ばれなかった候補の状態を見る | `GET …/overview`（hypotheses・refutations・verification・warnings） | vitest `project-overview-panel.test.tsx` › `project_overview_panel_marks_are_distinct_text_and_unrecorded_items_have_no_mark`、`project_overview_panel_collects_only_strong_warnings_at_the_top`。e2e `work/project-overview.spec.ts` ›「概要は 14 項目を決めた順に出し、印を文字で区別し、強い警告だけを先頭にまとめる」。Rust `project_overview_contradicted_hypothesis_is_strong_warning`、`project_overview_unapplied_refutation_is_strong_warning` | なし |
| 5 | 次の行動・実験 | `/projects/:id` →「自動運営」の「今後の作業」（CoS の要約の next_actions、次の再評価の時刻、未処理のきっかけの種類）→「案件の概要」の「次の検証」「現在の実験と Task」→「計画の DAG」（段ごとの task と依存）→「途中目標と仕事」。Chat: CoS thread で CoS が要約を直した発言 | `GET /projects/{id}`（brief.next_actions・project_plan）、`GET …/controller`（summary.next_wake・pending_wakes）、`GET …/overview`（next_verification・experiments_and_tasks） | vitest `project-controller-panel.test.tsx` ›「6 つの欄の中身を出す」。e2e `parity/project-controller.spec.ts` ›「parity: /projects/:id 自動運営の画面と mode の切り替え」（controller-next「表 2 を出す」・controller-next-wake）、`parity/projects.spec.ts` ›「parity: /projects/:id 計画と途中目標」、`work/task-tree-waits.spec.ts` ›「task tree shows ordered stages, WU dependency keys, and child wait reasons on mobile」 | なし |
| 6 | blocked の理由と再開条件 | `/projects/:id` →「自動運営」の phase の badge（停止）→「待機と人の要件」: 停止の案内文（controller-blocked。問いへの回答・外からの応答・翌日の予算の回復で自動で再評価、それ以外は mode を置き直す）、待機の理由（種類・規則 id・待ち相手の行 `escalate <問いの key>: <要約>`・guard の詳細）、承認の範囲、CoS の要約の waiting_on →「途中目標と仕事」の判断待ち → task 詳細の待ちの理由。問いごとの再開の条件の文（`project_resume::resume_note`）は `/notifications` の通知「案件 … の controller が人の判断を待っています」の本文にある | `GET …/controller`（state.phase・summary.waiting・summary.authority）、`GET /projects/{id}`（brief.waiting_on）、`GET /notifications` | vitest `project-controller-panel.test.tsx` ›「P2-J: 未達・達成・待機の理由・…」「P2-J: 待機なし・許可なし・timer なし・block の誤りを出し分ける」「blocked は人への案内を出す」。e2e `parity/project-controller.spec.ts`（controller-waiting の文）、`work/wait-reasons.spec.ts` ›「board and task list show runnable and waiting tasks with links on mobile」。Rust `project_recovery_k34_answer_clears_once_and_records_the_basis`、`project_recovery_k37_unresolved_human_required_stays_blocked` | 欠け: (a) 問いごとの再開の条件は通知の本文にだけあり、案件の画面に無く、通知への link も無い（TS の要約に条件を書いた問いだけ画面に出る）。(b) blocked の phase・停止の案内・再開の条件を e2e で辿る spec が無い。(c) `reach_record:<o>`・`no_grader:<o>` の問いを解く到達の記録を付ける画面が無い（API `POST …/roadmap/outcomes/{oid}/status` だけ）。対応: 画面「待機と人の要件」の待機の理由に問いの再開の条件を出す（API `GET …/controller` の summary.waiting に条件の文を足す）、画面 Roadmap panel の Outcome の行に人の到達の記録の操作を足す（API は既存） |
| 7 | 承認の要求 | `/inbox`（`?project=<id>` で案件に絞る。種類 decision・plan_gate・authorization など）で項目を開き、選択肢を選んで回答 → 決定の行から task 詳細の決定へ（回答の履歴と revise）。Chat: CoS thread のカードで同じ選択肢をその場で回答。案件の画面では「途中目標と仕事」の「判断待ち N 件」と「待機と人の要件」の「受信箱の判断待ち N 件」の link、「許可」（許可の提案を許可・断る、生きている許可の取り消し）、「Roadmap」の提案の承認・却下。`/approvals` は承認の判定と常設の規則 | `GET /inbox/items?project=`、`POST /inbox/items/{id}/answer`、`POST /decisions/{id}/answer`・`…/revise`、`GET …/authority`、`POST …/authority/grants`、`POST …/authority/proposals/{p}/dismiss`、`POST …/roadmap/proposals/{version}/decide` | e2e `parity/inbox.spec.ts` ›「parity: /inbox 区画表示と承認・409 再取得」「parity: /inbox 案件・種類の絞り込みは URL の search param」、`work/decision-revise.spec.ts` ›「決定: 受信箱の決定から詳細（task 詳細の決定の行）へ移る」、`chat/cards.spec.ts` ›「7 種のカードが表示され、その場で回答できるカードは選択肢で答えられる」。vitest `chat-card.test.tsx` › `chat_cards_answer_sends_the_inbox_answer_with_the_option_key`、`decision-model.test.ts` › `decision_links_from_inbox_and_chat_cards`、`project-authority-panel.test.tsx` ›「提案の許可は提案の範囲・根拠と人が決めた期限・回数を送る」。Rust `answering_an_open_decision_resumes_and_records_the_event`、`inbox_lists_the_open_decision_and_the_count_drops_after_answering` | 欠け: (a) 案件の画面の 2 つの「判断待ち」link は件数を案件で絞って数えるが、移った先の `/inbox` は案件で絞らない。(b) 許可の提案と controller の問いは受信箱の種類（InboxKind）に無く、案件の「許可」と通知でしか見えない。対応: 2 つの link に既存の絞り込み `search: { project }` を付ける（API は既存）。(b) は受信箱に種類を足すかを gap-fill で決める（API `GET /inbox/items` の種類の欄） |
| 8 | 費用と予算 | `/projects/:id` →「案件の概要」の「予算と spent」（予算 USD・時間の上限 / 消費 token（確認済み）・定価換算の USD（推定））と強い警告（消費が予算を超えた・単価の分からない model の run がある）→「自動運営」の「今後の作業」の今日の使用量 / 上限（換算 USD、費用不明の run、CoS の起動と依頼、起票の数）と guard の上限 →「待機と人の要件」の許可の残り回数と期限 | `GET …/overview`（budget_spent・warnings）、`GET …/controller`（budget_today・summary.budget_limits・summary.authority） | vitest `project-controller-panel.test.tsx` ›「P2-J: …」（「換算費用 12.50 / 100 USD 相当」「起票 2 件 / 5」）、`project-overview-panel.test.tsx` › `entry_summary_formats_item_details`。e2e `work/project-overview.spec.ts` ›「概要は 14 項目を決めた順に出し、…」（budget_spent の行）。Rust `project_recovery_k39_chat_usd_stops_the_guard_and_are_measured`、`project_recovery_usd_unknown_cost_runs_stop_the_guard_and_priced_cache_does_not` | 欠け（試験だけ）: 今日の使用量と上限（controller-budget-today）を e2e で読む spec が無い（parity の spec はこの行を確かめない）。対応: gap-fill の 9 項目の spec で controller-budget-today を読む。画面と API は足さない |
| 9 | 成果物へのリンク | `/projects/:id` →「成果物」節で root task ごとの「<題> の成果物」を開く（一覧と viewer）→ 概要の各項目の link（成果物・Notebook・作業ツリー・log・Git・chat の thread・task）→ `/tasks/:id?tab=artifacts` の viewer（markdown・画像・PDF・HTML）。子 task の成果物（戦略の文書など）は「途中目標と仕事」の task から task 詳細を開く。Chat はカードの詳細 link で同じ画面へ移る | `GET /tasks/{id}/artifacts`、`GET /tasks/{id}/artifacts/{name}`、`GET …/overview`（links） | e2e `parity/projects.spec.ts` ›「parity: /projects/:id 表示・計画 DAG・仕事の木・成果物」、`work/project-overview.spec.ts` ›「log・Notebook・作業ツリー・task 付きの Git・文献・chat の thread・task へ移る」、`work/artifact-viewer.spec.ts` ›「markdown・text（範囲取得と行番号）・未対応の形式」、`chat/cards.spec.ts` ›「詳細 link は web 内の実在画面へ SPA で行き、戻るで元会話がそのまま残る」。vitest `project-overview-panel.test.tsx` › `project_overview_panel_links_drill_down_to_existing_routes_and_https_only` | なし（子 task の成果物は木から 2 手で開ける） |

## 人の操作と反映先

4 操作とも、API が人の token の要求で `human_epoch` を同じ transaction で増やし（`crates/task-api/src/human_epoch.rs`）、案件の controller に
`human_changed` の wake を積む。決定の回答は `DecisionAnswered`・`Answered` の event から `decision_answered` の wake も積む
（`crates/task-dispatch/src/project_controller.rs` の event から wake への対応）。controller の tick は wake を畳んで 1 回評価する。

| 操作 | 画面 | API | 反映先 |
|---|---|---|---|
| Roadmap の修正（CoS の提案 → 人の承認・却下） | CoS が Chat で提案を作る（CoS の操作 `project.roadmap_propose`）。人は `/projects/:id`「自動運営」の「Roadmap」で第 n 版の提案の「承認して版を進める」か「却下する」を押す | 提案 `POST …/roadmap/proposals`（CoS も可）。決定 `POST …/roadmap/proposals/{version}/decide`（`{decision: approve\|reject, note}`。人の token だけ、CoS・operator は 403） | 承認: 版が進み、前の版は superseded。`human_changed` の wake → 次の tick の snapshot は承認済みの版の Outcome を読む（依頼文の block より優先）→ 未達の Outcome に root を起票する（許可と予算の門を通る）。却下: 版は変わらない。Rust `project_roadmap_human_approval_advances_and_supersedes`、`project_roadmap_reject_keeps_the_current_version`、`project_roadmap_takes_precedence_over_the_request_block`、`authority_ledger_roadmap_approved_outcomes_replace_the_block`。vitest `project-roadmap-panel.test.tsx` ›「決定は人の POST …/roadmap/proposals/{version}/decide だけで、milestones を使わない」。Web の操作から tick までの e2e は無い（human-ops-e2e が担う）。到達の記録 `POST …/roadmap/outcomes/{oid}/status` は画面が無い |
| 戦略の承認・却下（決定 `strategy-approve-v<n>`） | worker が result.json の decisions に `strategy-approve-v<n>` を書く（needed_before に後続の unit か段）。人は `/inbox` の decision の項目、Chat のカード、task 詳細の決定のどれかで選択肢を選ぶ。戦略の文書は「案件の概要」の「承認戦略」の成果物 link で読む | `POST /inbox/items/{id}/answer` か `POST /decisions/{id}/answer`。答え直しは `POST /decisions/{id}/revise` | 決定の行が answered になり、`needed_before` で止まっていた計画の unit が次の dispatcher の tick で開始する。案件の controller には `decision_answered` と `human_changed` の wake。概要の「承認戦略」は人の最後の回答から承認済みとして導く（operator の回答は承認にしない）。Rust `nontree_recorded_strategy_approval_matches_only_a_human_answer`、`nontree_unit_needed_before_holds_the_task`、`child_waits_for_dependencies_and_decisions`、`project_overview_strategy_versions_from_decisions_not_artifact_scan`。却下を選んだ後の計画の扱い（後続の unit を止めるか replan か）は選択肢の effect による（この監査では未確認） |
| 決定の回答（一般） | `/inbox`（案件で絞れる）、Chat のカード（その場の回答。破壊的な選択肢は確認を挟む）、task 詳細の決定の行（revise） | `POST /inbox/items/{id}/answer`、`POST /decisions/{id}/answer`・`…/withdraw`・`…/revise` | 決定を出した task が再開し、event が残る。案件の task なら controller に `decision_answered` の wake。Rust `answering_an_open_decision_resumes_and_records_the_event`、`inbox_lists_the_open_decision_and_the_count_drops_after_answering`。e2e `parity/inbox.spec.ts` ›「parity: /inbox 区画表示と承認・409 再取得」、`work/decision-revise.spec.ts` ›「決定: 回答済みの choice を確認付きで revise し、結果と履歴を出す（キャンセルでは送らない）」、`chat/cards.spec.ts` ›「7 種のカードが表示され、…」 |
| 待ちの解除（controller の問い） | controller が問い（TS の escalate）で blocked になると、`/notifications` に通知（bad_news）が出て CoS の triage にも届く。人は CoS に答え、CoS が許可の提案を作る。人は `/projects/:id`「自動運営」の「許可」で提案を許可するか断る。他の解き方: 「自動運営の切り替え」で mode を置き直す、Outcome の到達を記録する（画面無し）、依頼文を変える（objective_change の問い） | 許可 `POST …/authority/grants`（提案の question_key・範囲・期限・回数。人の token だけ）、断る `POST …/authority/proposals/{p}/dismiss`（人の token だけ）、提案 `POST …/authority/proposals`（CoS も可）、mode `PUT …/controller`、到達の記録 `POST …/roadmap/outcomes/{oid}/status` | `human_changed` の wake → 次の tick の `project_resume` が問いの key の許可（authority_answered）か却下（question_dismissed）を見つけ、phase を active に戻し判断の行に根拠を残す → 同じ tick の次の段が再評価する（起票は通常の許可と予算の門を通る）。却下は効果を起こさず、同じ問いを聞き直さない。Rust `project_recovery_k34_answer_clears_once_and_records_the_basis`、`project_recovery_k35_deny_has_no_effect_and_is_not_asked_again`、`project_recovery_r1_stall_answer_reaches_the_snapshot_decisions`、`project_recovery_human_answers_write_wake_with_the_edit`。vitest `project-authority-panel.test.tsx` ›「提案の許可は提案の範囲・根拠と人が決めた期限・回数を送る」。e2e は mode の切り替えだけ（`parity/project-controller.spec.ts`）。CoS が提案を作らないと、人は画面から問いに答えられない（mode の置き直しだけ） |

## 欠けの一覧（gap-fill への入力）

| # | 欠け | 足す画面 | API |
|---|---|---|---|
| G1 | Roadmap の未承認の提案の Outcome の title・acceptance が出ない（行 1） | Roadmap panel の提案の行 | 既存 `GET …/roadmap/history` |
| G2 | goal-grader の verdict を Outcome の行から辿れない（行 3） | 「途中目標の到達」の Outcome の行 | 既存 `GET /tasks/{id}/artifacts`（未確認） |
| G3 | 問いごとの再開の条件が案件の画面に無い（行 6 (a)） | 「待機と人の要件」の待機の理由 | `GET …/controller` の summary.waiting に条件の文 |
| G4 | 到達の記録を付ける画面が無い（行 6 (c)、待ちの解除） | Roadmap panel の Outcome の行 | 既存 `POST …/roadmap/outcomes/{oid}/status` |
| G5 | 案件の画面の「判断待ち」link が案件で絞らない（行 7 (a)） | 「途中目標と仕事」と「待機と人の要件」の link | 既存 `GET /inbox/items?project=` |
| G6 | e2e が無い: Roadmap の承認・却下、blocked の再開の条件、今日の使用量（行 1・6・8） | gap-fill の 9 項目の playwright spec | 不要 |

行 7 (b)（許可の提案と controller の問いが受信箱に出ない）は、受信箱に種類を足すと案件の「許可」panel と二重の入口になる。gap-fill が
G3・G5 で足りるかを決める（提案の節）。

## 調べ方

- 読んだ code: `web/features/projects/`（project-detail-view・project-controller-panel・project-roadmap-panel・project-authority-panel・
  project-overview-panel）、`web/features/inbox/inbox-model.ts`、`web/features/chat/cards/`・`chat/threads/project-cos-link.tsx`、
  `web/api/generated/types.ts`（InboxKind）、`crates/task-ops/src/project_controller_view.rs`（wait_kind・wait_details）、
  `crates/task-dispatch/src/dispatcher/project_wake.rs`（open_escalation）・`project_resume.rs`（resume_note・question_outcome）、
  `crates/task-dispatch/src/project_controller.rs`（event から wake）、`crates/task-api/src/human_epoch.rs` と呼び出し元、
  `crates/task-api/src/handlers/roadmap.rs`・`authority.rs`。
- 試験の名前は `grep -nE "^\s*(it|test|describe)\("`（vitest・e2e）と `grep -n "^async fn "`（Rust）で file から写した。この WU では試験を
  走らせていない（code を変えていないため。対象の試験は closeout が提出時の HEAD で走らせる）。

## 未解決事項

- 行 2 の戦略の却下（`strategy-approve-v<n>` に reject を答えた）後の計画の扱いは、この監査では確かめていない。
- G2 の verdict の artifact 名（`goal-grader/<o>/verdict.json`）は ADR 2026-12-06-goal-loop-controller-holder の記録に拠り、画面での表示は
  確かめていない。

## 提案

- 受信箱の種類に controller の問いと許可の提案を足すかは、G3・G5 を入れた後に人が判断する（足すと入口が 2 つになる）。
