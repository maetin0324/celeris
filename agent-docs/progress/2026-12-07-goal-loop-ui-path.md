---
title: goal-loop ui-path（既存の Web・Chat・overview で目標から成果物まで辿れることと、人の修正・採否の反映）
tasks: [01M985CY4Z8ZDXJVP7RJZXHNBE]
status: done
updated: 2026-12-08
---
# goal-loop ui-path

親 01M9297Q5X48W0KRTP7Q02MFMS（戦略実行基盤の実用化）の Outcome o2「既存の画面で人が辿り・直し・採否できる」を担う task。
完了日: 2026-12-08。この file は task の記録。表は WorkUnit trace-audit が作り、子 task gap-fill（01M986524ETY7WJGNZVBB27CE8）と
WorkUnit closeout が更新した。基準は `git merge-base HEAD main`（WU では `$CELERIS_WU_BASE`）。

この task の done は Outcome o2 の到達ではない。o2 の到達（reached）は人だけが Roadmap に記録する。o2 の照合は親
01M9297Q5X48W0KRTP7Q02MFMS の closeout と人の Roadmap の記録に回す。

## 結論

- 9 項目は全て案件の画面 `/projects/:id`・受信箱・Chat のどこかに表示がある。欠けの無い項目は 4 件（2 戦略・4 反証・5 次の行動・9 成果物）で、
  表示と vitest・web/e2e の spec がそろう。残る 5 件（1・3・6・7・8）は表示の一部か試験が欠ける（8 は e2e だけ）。
- 欠けは 6 件（下の「欠けの一覧」）。主なもの: Roadmap の未承認の提案の達成条件を読めない、Outcome の到達の記録を付ける画面が無い、
  controller の問いの再開の条件が案件の画面に無い、案件の画面の「判断待ち」link が案件で絞らない、Roadmap の承認・却下と blocked の
  再開を e2e で辿る spec が無い、goal-grader の判定を Outcome の行から辿れない。
- 2026-12-07 追記: task 01M986524ETY7WJGNZVBB27CE8（gap-fill）が G1〜G6 を既存の画面と API に足し、9 項目を画面の操作で辿る
  `web/e2e/work/goal-path.spec.ts` を置いた。各行の『確かめた試験』と『欠け・対応』、「欠けの一覧」の対応の列を更新した。
  行 7 (b)（受信箱の種類）は変えていない（理由は行 7）。
- 人の 4 操作（Roadmap の修正、戦略の承認・却下、決定の回答、待ちの解除）は、どれも `human_epoch` を増やす API を通り、controller の
  wake（`human_changed`・`decision_answered`）と計画の unit の開始に届く。子 task human-ops-e2e（01M985PAAG1T5AJKKCJXK0KR4Y）が、
  操作ごとに人の token で Web と同じ POST を送り、本番の組み立ての controller の tick と `Dispatcher::tick` までの反映を確かめる
  Rust の E2E `goal_loop_human_ops_e2e_` の 4 本を足した（下の「人の操作と反映先」の列『E2E の試験』）。画面の button が正しい POST を
  送ることは goal-path の段 (6)・(7) と vitest が確かめる。button から tick までを 1 本で通す試験は無い（下の節の注）。
- 2026-12-08 closeout: 4 操作の E2E と goal-path の spec を提出時の HEAD で走らせ、全て通った（「証拠」）。runbook と最小構成は
  `docs/ops/project-controller.md` の節「goal-loop の実用の runbook と最小構成」（WorkUnit runbook、記録
  [runbook.md](2026-12-07-goal-loop-ui-path/runbook.md)）。

## 9 項目の辿り方

画面の名前は `/projects/:id` の節の見出し（`web/features/projects/project-detail-view.tsx` の `ProjectSection`）。
「自動運営」節の中身は `project-controller-panel.tsx`（Roadmap panel・許可 panel を含む）、「案件の概要（14 項目）」節は
`project-overview-panel.tsx`。API の path は `/api/v1/…`（Web は gateway の `/api/…` から呼ぶ）。
試験の書き方: vitest は「file › 試験名」、e2e は「spec › 試験名」、Rust は試験の関数名。
`work/goal-path.spec.ts` ›「goal-path: …」は試験「goal-path: 1 つの案件で目標から成果物まで 9 項目を画面の操作で順に辿る」の略で、
(1)〜(9) はその `test.step` の段（1 つの案件 P1 の fixture で、段ごとに `/projects/P1` から画面の操作で辿る）。
『欠け・対応』の「対応済み」は task 01M986524ETY7WJGNZVBB27CE8（gap-fill）が足したもの。記録は
`agent-docs/progress/2026-12-07-goal-loop-ui-gap-fill.md` と同名 dir の WU ごとの記録。

| # | 項目 | 画面と操作の手順 | API | 確かめた試験 | 欠け・対応 |
|---|---|---|---|---|---|
| 1 | 目標と達成条件 | `/projects/:id` →「自動運営」の「長期方針」（brief.objective、折りたたみ「人の依頼文（正本）」を開く）→「途中目標の到達」（Outcome ごとの達成・未達、根拠の root、到達の記録の有無）→ 同じ節の「Roadmap」（承認済みの版の Outcome の id・達成したい状態・acceptance の箇条・状態・担った root。未承認の提案の行には提案の版の Outcome の id・title・acceptance の箇条〈`roadmap-proposal-outcomes`〉）。「案件の概要（14 項目）」の「原目的」は依頼文の sha256。Chat は頁の上の CoS の link（`ProjectCosLink`）で案件の CoS thread を開く（目標は CoS の発言としてだけ出る） | `GET /projects/{id}`（project.request・brief）、`GET …/controller`（summary.outcomes）、`GET …/roadmap`、`GET …/roadmap/history`、`GET …/overview`（original_goal） | vitest `project-controller-panel.test.tsx` ›「6 つの欄の中身を出す」「P2-J: 未達・達成・待機の理由・承認の範囲・次の wake・上限・最後の判断を出す」、`project-roadmap-panel.test.tsx` ›「Outcome の状態と担った root を出し、提案には承認・却下を置く」「承認済みの版が無ければ block を読むと伝え、送信中は押せない」。e2e `parity/project-controller.spec.ts` ›「parity: /projects/:id 自動運営の画面と mode の切り替え」（controller-policy・controller-outcomes の文と project-roadmap の表示）。Rust `project_roadmap_human_approval_advances_and_supersedes`。gap-fill で足した試験: vitest `project-roadmap-panel.test.tsx` ›「提案の行に提案の版の Outcome の id・title・acceptance を出し、差の id も残す」。e2e `work/goal-path.spec.ts` ›「goal-path: …」の段 (1)「目標と達成条件」（「人の依頼文（正本）」を開き、brief.objective・概要の原目的・承認済みの版の o1 の acceptance と担った root・提案 第 2 版の o2 の title と acceptance・差の「追加 o2」を読む）。human-ops-e2e の試験: Rust `goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject`（CoS の提案の版 2 を人が承認すると `GET …/roadmap` と次の tick の判定が版 2 の Outcome を読み、却下なら版 1 のまま） | 欠け（監査時）: 未承認の提案は change_reason と差の id（追加・取り下げ・条件の変更）だけを出し、提案の Outcome の title・acceptance を出さない。人は承認の前に達成条件を読めない。e2e は Roadmap の表を読まない（表示の有無だけ）。対応済み（G1・G6）: 画面 Roadmap panel の提案の行に、既存の `GET …/roadmap/history`（versions[].outcomes）から提案の版の Outcome の id・title・acceptance を出す（`roadmap-proposal-outcomes`、WU roadmap-panel。API の欄は足していない）。試験は vitest「提案の行に提案の版の Outcome の id・title・acceptance を出し、…」と goal-path の段 (1) |
| 2 | 現在の戦略と根拠 | `/projects/:id` →「案件の概要（14 項目）」の「承認戦略」（strategy_id・承認された版・承認者・回答待ちの版・古い理由）と「候補の比較」（候補の状態・選択・実験の task 数）→ 行の link「成果物 strategy/<id>/v<n>.json」で `/tasks/:id?tab=artifacts` の viewer を開き、根拠（候補・反証の条件・識別実験）を読む。承認の根拠は決定 `strategy-approve-v<n>`（task 詳細の決定の行）。Chat: CoS が出した戦略の案は会話の中の案として出て、採用・却下・コメントができる（「採用は承認ではない」と表示） | `GET …/overview`（items.approved_strategy・candidates と links の artifact）、`GET /tasks/{id}/artifacts`、`GET /decisions`、`POST /chat/threads/{t}/messages/{m}/review`（案の採否） | vitest `project-overview-panel.test.tsx` › `project_overview_panel_lists_fourteen_items_in_adr_order`、`entry_summary_formats_item_details`、`project_overview_panel_links_drill_down_to_existing_routes_and_https_only`。e2e `work/project-overview.spec.ts` ›「概要は 14 項目を決めた順に出し、印を文字で区別し、強い警告だけを先頭にまとめる」「log・Notebook・作業ツリー・task 付きの Git・文献・chat の thread・task へ移る」、`chat/proposal-review.spec.ts` ›「却下: CoS の戦略の案は添付の sha256 と path で送り、状態が却下になる」。Rust `project_overview_strategy_versions_from_decisions_not_artifact_scan`、`project_overview_unapproved_strategy_is_not_marked_approved`、`project_overview_operator_answered_strategy_is_not_approved`、`project_overview_stale_strategy_is_contradicted_with_strong_warning`。e2e `work/goal-path.spec.ts` ›「goal-path: …」の段 (2)「現在の戦略と根拠」（「候補の比較」の選択を読み、「承認戦略」の成果物 link から `/tasks/T1?tab=artifacts` の viewer で根拠の本文を開く）。human-ops-e2e の試験: Rust `goal_loop_human_ops_e2e_strategy_approve_and_reject`（人の回答の前と却下の後は overview の承認戦略が `needs_decision`、承認の後は `confirmed`・`approved_by = human:web`） | なし |
| 3 | 実測の進捗 | `/projects/:id` →「自動運営」の「途中目標の到達」（達成・未達、根拠の root、到達の記録）と「Roadmap」の Outcome の状態（未着手・進行中・到達・取り下げ）→「案件の概要」の「検証の状況」（仮説ごとの支持・反証・未確認の数）と「最新に得た知見」（評価の軸の値・判定）→「途中目標と仕事」（子 n/m 完了と状態）と「計画の DAG」。goal-grader の判定（root の成果物の `goal-grader/<o>/verdict.json`）は「途中目標の到達」の Outcome の行の link「判定の成果物 goal-grader/<o>/verdict.json（root <root>）」（`controller-outcome-verdict`。根拠の root の成果物の一覧にその名前があるときだけ出る）で `/tasks/<root>?tab=artifacts` を開く。「成果物」節で root を開き名前で探しても読める | `GET …/controller`（summary.outcomes）、`GET …/roadmap`、`GET …/overview`（verification・latest_findings）、`GET /projects/{id}`（tasks・project_plan）、`GET /tasks/{id}/artifacts` | vitest `project-controller-panel.test.tsx` ›「P2-J: …」、`project-overview-panel.test.tsx` › `project_overview_panel_reads_task_status_from_project_detail`。e2e `parity/projects.spec.ts` ›「parity: /projects/:id 表示・計画 DAG・仕事の木・成果物」、`parity/project-controller.spec.ts` ›「parity: /projects/:id 自動運営の画面と mode の切り替え」。Rust `project_overview_evaluation_axes_shown_separately`、`project_roadmap_root_links_and_reached_need_rust_evidence`。gap-fill で足した試験: vitest `project-controller-panel.test.tsx` ›「G2: verdict.json が成果物の一覧にある root だけ、Outcome の行に成果物の viewer への link を出す」「判定の成果物の名前と根拠の root の重複除き」。e2e `work/goal-path.spec.ts` ›「goal-path: …」の段 (3)「実測の進捗」（o1 の未達・根拠の root・到達の記録なし、概要「検証の状況」、Roadmap の o1 の状態 in_progress を読み、`controller-outcome-verdict` を押して移った先の一覧に `goal-grader/o1/verdict.json` があることを確かめる） | 欠け（監査時）: 成果物を読む独立 grader の判定（verdict.json）を Outcome の行から辿る link が無く、試験も無い。対応済み（G2）: 画面「途中目標の到達」の Outcome の行に、根拠の root の成果物の一覧（既存 `GET /tasks/{id}/artifacts`）に `goal-grader/<o>/verdict.json` があるときだけ `/tasks/<root>?tab=artifacts` への link を出す（`controller-outcome-verdict`、WU controller-panel）。API の欄は足していない。画面は verdict の中身を読まず、判定しない。試験は vitest「G2: …」「判定の成果物の名前と根拠の root の重複除き」と goal-path の段 (3) |
| 4 | 反証された仮説 | `/projects/:id` →「案件の概要」の「仮説」（印: 確認済み・推定・要判断・矛盾・反証）と「反証」（仮説・反証の文・参照の数）、「検証の状況」の反証の数。強い警告（「矛盾・反証・失効がある」「反証が戦略に反映されていない」）は概要の先頭にまとまる。「候補の比較」で選ばれなかった候補の状態を見る | `GET …/overview`（hypotheses・refutations・verification・warnings） | vitest `project-overview-panel.test.tsx` › `project_overview_panel_marks_are_distinct_text_and_unrecorded_items_have_no_mark`、`project_overview_panel_collects_only_strong_warnings_at_the_top`。e2e `work/project-overview.spec.ts` ›「概要は 14 項目を決めた順に出し、印を文字で区別し、強い警告だけを先頭にまとめる」。Rust `project_overview_contradicted_hypothesis_is_strong_warning`、`project_overview_unapplied_refutation_is_strong_warning`。e2e `work/goal-path.spec.ts` ›「goal-path: …」の段 (4)「反証された仮説」（仮説 h2 と印「矛盾・反証」、先頭の強い警告、反証の文を読み、反証の Knowledge の参照「知識を検索」で `/knowledge` へ移る） | なし |
| 5 | 次の行動・実験 | `/projects/:id` →「自動運営」の「今後の作業」（CoS の要約の next_actions、次の再評価の時刻、未処理のきっかけの種類）→「案件の概要」の「次の検証」「現在の実験と Task」→「計画の DAG」（段ごとの task と依存）→「途中目標と仕事」。Chat: CoS thread で CoS が要約を直した発言 | `GET /projects/{id}`（brief.next_actions・project_plan）、`GET …/controller`（summary.next_wake・pending_wakes）、`GET …/overview`（next_verification・experiments_and_tasks） | vitest `project-controller-panel.test.tsx` ›「6 つの欄の中身を出す」。e2e `parity/project-controller.spec.ts` ›「parity: /projects/:id 自動運営の画面と mode の切り替え」（controller-next「表 2 を出す」・controller-next-wake）、`parity/projects.spec.ts` ›「parity: /projects/:id 計画と途中目標」、`work/task-tree-waits.spec.ts` ›「task tree shows ordered stages, WU dependency keys, and child wait reasons on mobile」、`work/goal-path.spec.ts` ›「goal-path: …」の段 (5)「次の行動・実験」（「今後の作業」の next_actions・次の再評価、概要「次の検証」を読み、「現在の実験と Task」の task link で `/tasks/T1` へ移る） | なし |
| 6 | blocked の理由と再開条件 | `/projects/:id` →「自動運営」の phase の badge（停止）→「待機と人の要件」: 停止の案内文（controller-blocked。問いへの回答・外からの応答・翌日の予算の回復で自動で再評価、それ以外は mode を置き直す）、待機の理由（種類・規則 id・待ち相手の行 `escalate <問いの key>: <要約>`・guard の詳細）、承認の範囲、CoS の要約の waiting_on →「途中目標と仕事」の判断待ち → task 詳細の待ちの理由。問いごとの再開の条件の文は待機の理由の下に「再開の条件: <文>」として出る（`controller-wait-resume`。同じ文が `/notifications` の通知「案件 … の controller が人の判断を待っています」の本文にも出る。文の正本は task-core の `project_wake::resume_note`）。`reach_record:<o>`・`no_grader:<o>` の問いは「Roadmap」の承認済みの版の Outcome の行の「到達を記録する」で状態・根拠の root・理由を選んで「記録を送る」（`roadmap-outcome-status`） | `GET …/controller`（state.phase・summary.waiting〈resume_note を含む〉・summary.authority）、`GET /projects/{id}`（brief.waiting_on）、`GET /notifications`、`POST …/roadmap/outcomes/{oid}/status`（到達の記録） | vitest `project-controller-panel.test.tsx` ›「P2-J: 未達・達成・待機の理由・…」「P2-J: 待機なし・許可なし・timer なし・block の誤りを出し分ける」「blocked は人への案内を出す」。e2e `parity/project-controller.spec.ts`（controller-waiting の文）、`work/wait-reasons.spec.ts` ›「board and task list show runnable and waiting tasks with links on mobile」。Rust `project_recovery_k34_answer_clears_once_and_records_the_basis`、`project_recovery_k37_unresolved_human_required_stays_blocked`。gap-fill で足した試験: vitest `project-controller-panel.test.tsx` ›「G3: summary.waiting.resume_note の文を待機の理由の下にそのまま出し、null なら出さない」、`project-roadmap-panel.test.tsx` ›「承認済みの版の Outcome の行に記録の form を置き、担った root を候補に出す」「人の操作で 1 回だけ、roadmap.rs の契約の path と本文 {status, evidence_refs, reason} を送る」「送信中は記録の button を押せず、submit しても送らない」「API の誤り（403・422）の本文をそのまま出す」。Rust（task-ops）`waiting_resume_note_open_escalation_is_the_task_core_text`、`waiting_resume_note_is_none_for_wait_guard_budget_and_empty_category`、（task-api、`guard_budget` の判断で resume_note が null）`project_wake_api_summary_shows_outcomes_wait_authority_and_next_wake`。e2e `work/goal-path.spec.ts` ›「goal-path: …」の段 (6)「blocked の理由と再開条件」（phase の badge blocked・停止の案内・待機の理由〈escalation・規則 pc/reach-record〉・`controller-wait-resume` の文が API の resume_note と一致・brief.waiting_on を読み、Roadmap の o1 の行で到達の記録を送る。送った本文は `{status: "reached", evidence_refs: ["task:T1"], reason}`）。human-ops-e2e の試験: Rust `goal_loop_human_ops_e2e_wait_release_survives_restart`（`root_failed:<root>` の問いで phase が blocked になり、人の許可で `pc/resume/question` から再開し、却下でも再開して起票しない） | 欠け（監査時）: (a) 問いごとの再開の条件は通知の本文にだけあり、案件の画面に無く、通知への link も無い（TS の要約に条件を書いた問いだけ画面に出る）。(b) blocked の phase・停止の案内・再開の条件を e2e で辿る spec が無い。(c) `reach_record:<o>`・`no_grader:<o>` の問いを解く到達の記録を付ける画面が無い（API `POST …/roadmap/outcomes/{oid}/status` だけ）。対応済み: (a) G3。API `GET …/controller` の `summary.waiting.resume_note` を足した（WU wait-resume-api。文の正本を task-dispatch の `project_resume::resume_note` から task-core の `project_wake::resume_note` に移し、通知の本文も同じ関数を使う。ADR 2026-12-07-controller-wait-resume-note、`docs/api/v1/api.md` §3.48b。`ProjectControllerView` は api-v1.schema.json に無いので `web/api/generated` の差は無い）。画面「待機と人の要件」の待機の理由の下に `controller-wait-resume` を出す（WU controller-panel。文は API の応答のまま、null なら出さない）。(b) G6。goal-path の段 (6)。(c) G4。Roadmap panel の承認済みの版の、取り下げでない Outcome の行に到達の記録の form（`roadmap-outcome-status`）を置き、既存の `POST …/roadmap/outcomes/{oid}/status` を送る（WU roadmap-panel。画面は到達を判定せず、API の 403・422 をそのまま出す） |
| 7 | 承認の要求 | `/inbox`（`?project=<id>` で案件に絞る。種類 decision・plan_gate・authorization など）で項目を開き、選択肢を選んで回答 → 決定の行から task 詳細の決定へ（回答の履歴と revise）。Chat: CoS thread のカードで同じ選択肢をその場で回答。案件の画面では「途中目標と仕事」の「判断待ち N 件」と「待機と人の要件」の「受信箱の判断待ち N 件」の link（どちらも案件で絞った `/inbox?project=<案件 id>` へ移る）、「許可」（許可の提案を許可・断る、生きている許可の取り消し）、「Roadmap」の提案の承認・却下。`/approvals` は承認の判定と常設の規則 | `GET /inbox/items?project=`、`POST /inbox/items/{id}/answer`、`POST /decisions/{id}/answer`・`…/revise`、`GET …/authority`、`POST …/authority/grants`、`POST …/authority/proposals/{p}/dismiss`、`POST …/roadmap/proposals/{version}/decide` | e2e `parity/inbox.spec.ts` ›「parity: /inbox 区画表示と承認・409 再取得」「parity: /inbox 案件・種類の絞り込みは URL の search param」、`work/decision-revise.spec.ts` ›「決定: 受信箱の決定から詳細（task 詳細の決定の行）へ移る」、`chat/cards.spec.ts` ›「7 種のカードが表示され、その場で回答できるカードは選択肢で答えられる」。vitest `chat-card.test.tsx` › `chat_cards_answer_sends_the_inbox_answer_with_the_option_key`、`decision-model.test.ts` › `decision_links_from_inbox_and_chat_cards`、`project-authority-panel.test.tsx` ›「提案の許可は提案の範囲・根拠と人が決めた期限・回数を送る」。Rust `answering_an_open_decision_resumes_and_records_the_event`、`inbox_lists_the_open_decision_and_the_count_drops_after_answering`。gap-fill で足した試験: vitest `project-controller-panel.test.tsx` ›「G5: 受信箱の判断待ちの link は案件で絞った受信箱（?project=<id>）を指す」、`project-detail-view.test.tsx` › WorkTree ›「G5: 判断待ちの link は案件で絞った受信箱（?project=<id>）を指す」。e2e `parity/projects.spec.ts` ›「parity: /projects/:id 表示・計画 DAG・仕事の木・成果物」（`tree-task-pending` の href の期待を `/inbox?project=P1` に直した）、`work/goal-path.spec.ts` ›「goal-path: …」の段 (7)「承認の要求」（Roadmap の提案 第 2 版の「承認して版を進める」で `POST …/roadmap/proposals/2/decide` の `{decision: "approve", note: ""}` を送り、「受信箱の判断待ち 2 件」の link で `/inbox?project=P1` の「判断待ち（2）」へ移る）。human-ops-e2e の試験: Rust `goal_loop_human_ops_e2e_decision_answer_releases_only_waiting_unit`（計画の決定 d1 の回答で d1 を待つ unit だけが走る）、`goal_loop_human_ops_e2e_wait_release_survives_restart`（許可の提案に人が `POST …/authority/grants`・`…/proposals/{p}/dismiss` で答える） | 欠け（監査時）: (a) 案件の画面の 2 つの「判断待ち」link は件数を案件で絞って数えるが、移った先の `/inbox` は案件で絞らない。(b) 許可の提案と controller の問いは受信箱の種類（InboxKind）に無く、案件の「許可」と通知でしか見えない。対応済み: (a) G5。2 つの link（`controller-inbox-link`・`tree-task-pending`）に既存の絞り込み `search: { project }` を付けた（WU controller-panel。API は既存の `GET /inbox/items?project=`）。(b) 変えない: 受信箱に種類を足すと案件の「許可」panel と入口が二重になる。G3・G5 で案件の画面から辿れる（再開の条件は「待機と人の要件」に出て、判断待ちの link は案件で絞った受信箱へ移る）。受信箱に種類を足すかは人が判断する（下の「提案」） |
| 8 | 費用と予算 | `/projects/:id` →「案件の概要」の「予算と spent」（予算 USD・時間の上限 / 消費 token（確認済み）・定価換算の USD（推定））と強い警告（消費が予算を超えた・単価の分からない model の run がある）→「自動運営」の「今後の作業」の今日の使用量 / 上限（換算 USD、費用不明の run、CoS の起動と依頼、起票の数）と guard の上限 →「待機と人の要件」の許可の残り回数と期限 | `GET …/overview`（budget_spent・warnings）、`GET …/controller`（budget_today・summary.budget_limits・summary.authority） | vitest `project-controller-panel.test.tsx` ›「P2-J: …」（「換算費用 12.50 / 100 USD 相当」「起票 2 件 / 5」）、`project-overview-panel.test.tsx` › `entry_summary_formats_item_details`。e2e `work/project-overview.spec.ts` ›「概要は 14 項目を決めた順に出し、…」（budget_spent の行）。Rust `project_recovery_k39_chat_usd_stops_the_guard_and_are_measured`、`project_recovery_usd_unknown_cost_runs_stop_the_guard_and_priced_cache_does_not`。e2e `work/goal-path.spec.ts` ›「goal-path: …」の段 (8)「費用と予算」（`controller-budget-today` の「今日（2026-12-07 UTC）の使用量 / 上限: 換算費用 3.25 / 20 USD 相当」「起票 1 件 / 5」と概要「予算と spent」の行を読み、その task link で `/tasks/T1` へ移る） | 欠け（監査時、試験だけ）: 今日の使用量と上限（controller-budget-today）を e2e で読む spec が無い（parity の spec はこの行を確かめない）。対応済み（G6）: goal-path の段 (8) が controller-budget-today を読む。画面と API は足していない |
| 9 | 成果物へのリンク | `/projects/:id` →「成果物」節で root task ごとの「<題> の成果物」を開く（一覧と viewer）→ 概要の各項目の link（成果物・Notebook・作業ツリー・log・Git・chat の thread・task）→ `/tasks/:id?tab=artifacts` の viewer（markdown・画像・PDF・HTML）。子 task の成果物（戦略の文書など）は「途中目標と仕事」の task から task 詳細を開く。Chat はカードの詳細 link で同じ画面へ移る | `GET /tasks/{id}/artifacts`、`GET /tasks/{id}/artifacts/{name}`、`GET …/overview`（links） | e2e `parity/projects.spec.ts` ›「parity: /projects/:id 表示・計画 DAG・仕事の木・成果物」、`work/project-overview.spec.ts` ›「log・Notebook・作業ツリー・task 付きの Git・文献・chat の thread・task へ移る」、`work/artifact-viewer.spec.ts` ›「markdown・text（範囲取得と行番号）・未対応の形式」、`chat/cards.spec.ts` ›「詳細 link は web 内の実在画面へ SPA で行き、戻るで元会話がそのまま残る」。vitest `project-overview-panel.test.tsx` › `project_overview_panel_links_drill_down_to_existing_routes_and_https_only`。e2e `work/goal-path.spec.ts` ›「goal-path: …」の段 (9)「成果物へのリンク」（「成果物」節で root の成果物を開き、`goal-grader/o1/verdict.json` の「本文をここで見る」で viewer の本文〈`"verdict": "reached"`・`"outcome": "o1"`〉を読む） | なし（子 task の成果物は木から 2 手で開ける。Outcome の行から判定の成果物へ移る link は行 3 の G2） |

## 人の操作と反映先

4 操作とも、API が人の token の要求で `human_epoch` を同じ transaction で増やし（`crates/task-api/src/human_epoch.rs`）、案件の controller に
`human_changed` の wake を積む。決定の回答は `DecisionAnswered`・`Answered` の event から `decision_answered` の wake も積む
（`crates/task-dispatch/src/project_controller.rs` の event から wake への対応）。controller の tick は wake を畳んで 1 回評価する。

列『E2E の試験』の Rust の試験は全て `crates/celeris/tests/goal_loop_human_ops_e2e.rs`（子 task 01M985PAAG1T5AJKKCJXK0KR4Y、記録
[2026-12-07-goal-loop-human-ops-e2e](2026-12-07-goal-loop-human-ops-e2e.md)）。task-api の router を人の token `human:web` で
in-process に呼び（Web の button と同じ path と本文の POST）、本番の `build_dispatcher` の controller の tick と `Dispatcher::tick` を
仮想時刻で回す。LLM は呼ばず、本番の DB・config に触れない。Web の e2e（playwright）は偽 daemon（`startFixtureGateway`）に対して
button が送る POST の path と本文を確かめ、tick までは通さない。button から tick までを 1 本で通す試験は無く、2 つの試験は同じ
API の path と本文で繋がる。

| 操作 | 画面 | API | 反映先 | E2E の試験 |
|---|---|---|---|---|
| Roadmap の修正（CoS の提案 → 人の承認・却下） | CoS が Chat で提案を作る（CoS の操作 `project.roadmap_propose`）。人は `/projects/:id`「自動運営」の「Roadmap」で第 n 版の提案の「承認して版を進める」か「却下する」を押す | 提案 `POST …/roadmap/proposals`（CoS も可）。決定 `POST …/roadmap/proposals/{version}/decide`（`{decision: approve\|reject, note}`。人の token だけ、CoS・operator は 403）。到達の記録 `POST …/roadmap/outcomes/{oid}/status`（画面は Roadmap panel の「到達を記録する」、G4） | 承認: 版が進み、前の版は superseded。`human_changed` の wake → 次の tick の snapshot は承認済みの版の Outcome を読む（依頼文の block より優先）→ 未達の Outcome に root を起票する（許可と予算の門を通る）。却下: 版は変わらない。却下は human_epoch を進めないので、試験 1 は次の判定を人の `POST …/controller/wake` で求める。Rust `project_roadmap_human_approval_advances_and_supersedes`、`project_roadmap_reject_keeps_the_current_version`、`project_roadmap_takes_precedence_over_the_request_block`、`authority_ledger_roadmap_approved_outcomes_replace_the_block`。vitest `project-roadmap-panel.test.tsx` ›「決定は人の POST …/roadmap/proposals/{version}/decide だけで、milestones を使わない」 | Rust `goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject`（CoS が `POST /api/v1/cos/operations` で版 2〈`o1` を取り下げ `o2` を足す〉を提案し、人が `POST …/roadmap/proposals/2/decide` で答える。承認なら次の controller の tick の `pc/outcome-open` が版 2 の `o2` で root を起こし、却下なら `GET …/roadmap` は版 1 で判定も `o1`。再起動の後の tick でも root は 1 件）。Web: e2e `work/goal-path.spec.ts` ›「goal-path: …」の段 (7)（「承認して版を進める」が `POST …/roadmap/proposals/2/decide` に `{decision: "approve", note: ""}` を送る）。「却下する」の button は playwright で押していない（未解決 3） |
| 戦略の承認・却下（決定 `strategy-approve-v<n>`） | worker が result.json の decisions に `strategy-approve-v<n>` を書く（needed_before に後続の unit か段）。人は `/inbox` の decision の項目、Chat のカード、task 詳細の決定のどれかで選択肢を選ぶ。戦略の文書は「案件の概要」の「承認戦略」の成果物 link で読む | `POST /inbox/items/{id}/answer` か `POST /decisions/{id}/answer`。答え直しは `POST /decisions/{id}/revise` | 決定の行が answered になり、`needed_before` で止まっていた計画の unit が次の dispatcher の tick で開始する。案件の controller には `decision_answered` と `human_changed` の wake。概要の「承認戦略」は人の最後の回答から承認済みとして導く（operator の回答は承認にしない）。却下の後は、overview の承認戦略が `needs_decision` のままで、その戦略を参照する CoS の起票（strategy gate）は `strategy_unapproved` で止まる（右の試験）。Rust `nontree_recorded_strategy_approval_matches_only_a_human_answer`、`nontree_unit_needed_before_holds_the_task`、`child_waits_for_dependencies_and_decisions`、`project_overview_strategy_versions_from_decisions_not_artifact_scan`。却下の後に `needed_before` の計画の unit をどう扱うか（止めるか replan か）は選択肢の effect により、この task では確かめていない（未解決 1） | Rust `goal_loop_human_ops_e2e_strategy_approve_and_reject`（人が `POST /api/v1/decisions/{id}/answer` で `strategy-approve-v1` に答える。却下の後は overview に承認の版が無く CoS の `task.create` は `strategy_unapproved` で task を作らない。承認の後は overview が v1 を `confirmed`・`approved_by = human:web` で出し、同じ起票が通る。v2 の承認の後は v1 の起票が `strategy_stale` で止まる。controller の tick は回答の前は判断を記録せず、回答の wake〈`decision_answered`・`human_changed`〉で判断する。再起動の後の tick で起票は増えない）。Web: 回答の button は決定の共通の部品で、e2e は次の行の 3 本。goal-path の段 (2) は「承認戦略」の表示と根拠の成果物を読む |
| 決定の回答（一般） | `/inbox`（案件で絞れる）、Chat のカード（その場の回答。破壊的な選択肢は確認を挟む）、task 詳細の決定の行（revise） | `POST /inbox/items/{id}/answer`、`POST /decisions/{id}/answer`・`…/withdraw`・`…/revise`。計画の承認は `POST /tasks/{root}/execution/plan-gate` | 決定を出した task が再開し、event が残る。案件の task なら controller に `decision_answered` の wake。Rust `answering_an_open_decision_resumes_and_records_the_event`、`inbox_lists_the_open_decision_and_the_count_drops_after_answering` | Rust `goal_loop_human_ops_e2e_decision_answer_releases_only_waiting_unit`（人が `POST …/execution/plan-gate` で計画を承認し、計画の決定 d1 に `POST /api/v1/decisions/{id}/answer` で答える。d1 を `needs_decisions` に持つ unit a だけが `blocked(decision)` から戻って次の `Dispatcher::tick` から走り、d2 を待つ unit b は run 0 のまま。再起動の後も b は止まり、a は走り直さない）。Web: e2e `parity/inbox.spec.ts` ›「parity: /inbox 区画表示と承認・409 再取得」、`work/decision-revise.spec.ts` ›「決定: 回答済みの choice を確認付きで revise し、結果と履歴を出す（キャンセルでは送らない）」、`chat/cards.spec.ts` ›「7 種のカードが表示され、その場で回答できるカードは選択肢で答えられる」 |
| 待ちの解除（controller の問い） | controller が問い（TS の escalate）で blocked になると、`/notifications` に通知（bad_news）が出て CoS の triage にも届く。案件の画面の「待機と人の要件」に待機の理由と再開の条件（`controller-wait-resume`、G3）が出る。人は CoS に答え、CoS が許可の提案を作る。人は `/projects/:id`「自動運営」の「許可」で提案を許可するか断る。他の解き方: 「自動運営の切り替え」で mode を置き直す、`reach_record:<o>`・`no_grader:<o>` の問いなら「Roadmap」の Outcome の行の「到達を記録する」（G4）、依頼文を変える（objective_change の問い） | 許可 `POST …/authority/grants`（提案の question_key・範囲・期限・回数。人の token だけ）、断る `POST …/authority/proposals/{p}/dismiss`（人の token だけ）、提案 `POST …/authority/proposals`（CoS も可）、mode `PUT …/controller`、到達の記録 `POST …/roadmap/outcomes/{oid}/status` | `human_changed` の wake → 次の tick の `project_resume` が問いの key の許可（authority_answered）か却下（question_dismissed）を見つけ、phase を active に戻し判断の行に根拠を残す → 同じ tick の次の段が再評価する（起票は通常の許可と予算の門を通る）。却下は効果を起こさず、同じ問いを聞き直さない。Rust `project_recovery_k34_answer_clears_once_and_records_the_basis`、`project_recovery_k35_deny_has_no_effect_and_is_not_asked_again`、`project_recovery_r1_stall_answer_reaches_the_snapshot_decisions`、`project_recovery_human_answers_write_wake_with_the_edit`。vitest `project-authority-panel.test.tsx` ›「提案の許可は提案の範囲・根拠と人が決めた期限・回数を送る」。CoS が提案を作らないと、人は画面から `root_failed` などの問いに許可で答えられない（mode の置き直しか、`reach_record`・`no_grader` の問いなら到達の記録だけ） | Rust `goal_loop_human_ops_e2e_wait_release_survives_restart`（root が failed で終わり、controller が `root_failed:<root>` を 1 回聞いて blocked で待つ。CoS が人の発言を引いて `POST …/authority/proposals` で提案し、人が `POST …/authority/grants`〈`proposal_id` つき〉か `…/proposals/{p}/dismiss` で答える。許可なら次の tick で `pc/resume/question`〈根拠 `authority_answered`〉で再開し次の試行の root を 1 本だけ起こす。却下なら再開〈`question_dismissed`〉して root を起こさない〈`pc/authority-required`〉。再起動 2 回と仮想時刻 12 時間の tick の後も root の数・起票の判断・問いの key が増えない）。Web: e2e `work/goal-path.spec.ts` ›「goal-path: …」の段 (6)（blocked の phase・再開の条件を読み、到達の記録の form が `POST …/roadmap/outcomes/o1/status` に `{status: "reached", evidence_refs: ["task:T1"], reason}` を送る）、`parity/project-controller.spec.ts` ›「parity: /projects/:id 自動運営の画面と mode の切り替え」（mode の切り替え）。「許可」panel の許可・断るの button は vitest だけで、playwright では押していない（未解決 3） |

## 欠けの一覧（gap-fill への入力）

対応の列は task 01M986524ETY7WJGNZVBB27CE8（gap-fill）の結果（2026-12-07 追記）。

| # | 欠け | 足す画面 | API | 対応 |
|---|---|---|---|---|
| G1 | Roadmap の未承認の提案の Outcome の title・acceptance が出ない（行 1） | Roadmap panel の提案の行 | 既存 `GET …/roadmap/history` | 対応済み（WU roadmap-panel）: 提案の行に `roadmap-proposal-outcomes`。API は既存のまま。試験 vitest `project-roadmap-panel.test.tsx` ›「提案の行に提案の版の Outcome の id・title・acceptance を出し、差の id も残す」、goal-path の段 (1) |
| G2 | goal-grader の verdict を Outcome の行から辿れない（行 3） | 「途中目標の到達」の Outcome の行 | 既存 `GET /tasks/{id}/artifacts`（未確認） | 対応済み（WU controller-panel）: Outcome の行に `controller-outcome-verdict`（判定の成果物が根拠の root の一覧にあるときだけ）。API は既存の `GET /tasks/{id}/artifacts` で足りた（欄は足していない）。試験 vitest `project-controller-panel.test.tsx` ›「G2: …」「判定の成果物の名前と根拠の root の重複除き」、goal-path の段 (3) |
| G3 | 問いごとの再開の条件が案件の画面に無い（行 6 (a)） | 「待機と人の要件」の待機の理由 | `GET …/controller` の summary.waiting に条件の文 | 対応済み（WU wait-resume-api・controller-panel）: API に `summary.waiting.resume_note`（文の正本を task-core の `project_wake::resume_note` に移した。ADR 2026-12-07-controller-wait-resume-note、`docs/api/v1/api.md` §3.48b）、画面に `controller-wait-resume`。試験 Rust `waiting_resume_note_open_escalation_is_the_task_core_text`・`waiting_resume_note_is_none_for_wait_guard_budget_and_empty_category`・`project_wake_api_summary_shows_outcomes_wait_authority_and_next_wake`、vitest「G3: …」、goal-path の段 (6) |
| G4 | 到達の記録を付ける画面が無い（行 6 (c)、待ちの解除） | Roadmap panel の Outcome の行 | 既存 `POST …/roadmap/outcomes/{oid}/status` | 対応済み（WU roadmap-panel）: 承認済みの版の Outcome の行に `roadmap-outcome-status` の form。API は既存のまま。試験 vitest `project-roadmap-panel.test.tsx` ›「承認済みの版の Outcome の行に記録の form を置き、…」ほか 3 本、goal-path の段 (6)（記録の POST） |
| G5 | 案件の画面の「判断待ち」link が案件で絞らない（行 7 (a)） | 「途中目標と仕事」と「待機と人の要件」の link | 既存 `GET /inbox/items?project=` | 対応済み（WU controller-panel）: `controller-inbox-link`・`tree-task-pending` が `/inbox?project=<案件 id>` を指す。API は既存のまま。試験 vitest「G5: …」2 本、e2e `parity/projects.spec.ts` の href の期待、goal-path の段 (7) |
| G6 | e2e が無い: Roadmap の承認・却下、blocked の再開の条件、今日の使用量（行 1・6・8） | gap-fill の 9 項目の playwright spec | 不要 | 対応済み（WU goal-path-spec）: `web/e2e/work/goal-path.spec.ts` の 1 本の試験に段 (1)〜(9)。Roadmap の提案の承認は段 (7)、blocked の再開の条件は段 (6)、今日の使用量は段 (8)。Roadmap の却下の button は e2e で押していない（却下は vitest の decide の path と Rust `project_roadmap_reject_keeps_the_current_version` だけ。gap-fill の記録の「未解決」） |

行 7 (b)（許可の提案と controller の問いが受信箱に出ない）は変えない: 受信箱に種類を足すと案件の「許可」panel と入口が二重になる。
G3・G5 で案件の画面から辿れる。受信箱に種類を足すかは人が判断する（下の「提案」）。

## 調べ方

- 読んだ code: `web/features/projects/`（project-detail-view・project-controller-panel・project-roadmap-panel・project-authority-panel・
  project-overview-panel）、`web/features/inbox/inbox-model.ts`、`web/features/chat/cards/`・`chat/threads/project-cos-link.tsx`、
  `web/api/generated/types.ts`（InboxKind）、`crates/task-ops/src/project_controller_view.rs`（wait_kind・wait_details）、
  `crates/task-dispatch/src/dispatcher/project_wake.rs`（open_escalation）・`project_resume.rs`（resume_note・question_outcome）、
  `crates/task-dispatch/src/project_controller.rs`（event から wake）、`crates/task-api/src/human_epoch.rs` と呼び出し元、
  `crates/task-api/src/handlers/roadmap.rs`・`authority.rs`。
- 試験の名前は `grep -nE "^\s*(it|test|describe)\("`（vitest・e2e）と `grep -n "^async fn "`（Rust）で file から写した。trace-audit の WU では
  試験を走らせていない（code を変えていないため）。closeout は対象の試験を提出時の HEAD で走らせた（「証拠」）。
- closeout が「人の操作と反映先」の列『E2E の試験』に写した中身は、`crates/celeris/tests/goal_loop_human_ops_e2e.rs` の試験の関数と
  子 task human-ops-e2e の記録の「試験と、守る不変条件」から取った。

## WorkUnit closeout の実装前 brief

1. 根本原因: 表の「人の操作と反映先」が子 task human-ops-e2e の前の状態のままで、4 操作の E2E の試験名が無く、「Web の操作から tick
   までの e2e は無い」「到達の記録は画面が無い」の文が G4 と human-ops-e2e の後も残っていた。task の記録（status・変更・証拠・未解決）も無い。
2. 責務 owner: この進捗 file（表と task の記録）と `docs/architecture-map.md` の「案件の自動運営」の行（試験の列）。
3. 既存の再利用先: 子 task の記録（`2026-12-07-goal-loop-ui-gap-fill.md`・`2026-12-07-goal-loop-human-ops-e2e.md`）、試験 file の試験名。
4. 選択肢: (a) 4 操作の表に列『E2E の試験』を足し、Rust の E2E と Web の e2e を分けて書く（採用。受け入れ条件 1 の「4 操作に E2E の
   試験名」を 1 列で読める）、(b) 既存の『反映先』の列に試験名を足す（不採用。既存の Rust の単体の試験名と混ざる）。
5. 新しい状態・分岐・fallback・port: 無し（文書だけ。code は変えていない）。
6. 撤去対象: 表の古い文（「Web の操作から tick までの e2e は無い（human-ops-e2e が担う）」「到達の記録 … は画面が無い」「Outcome の到達を
   記録する（画面無し）」「e2e は mode の切り替えだけ」）を消し、G4 と E2E の試験名に置き換えた。
7. 不変条件: 9 行の表は 6 列、4 操作の表は 5 列のまま（`awk -F'|'` で欄の数を確かめる）。Outcome o2 の到達を書かない。

## 変更（commit の件名。integrate・merge の commit を除く）

この task（ui-path）の WorkUnit:
- `goal-loop ui-path trace-audit: 9 項目の辿り方と人の操作の反映先の監査表を進捗に書く`
- `goal-loop ui-path runbook: docs/ops/project-controller.md に goal-loop の実用の runbook と最小構成を足す`
- `goal-loop ui-path runbook: 進捗に提出時の HEAD の検査の結果を書く`
- `goal-loop ui-path closeout: 4 操作に E2E の試験名を付け、architecture-map の案件の自動運営の行に試験の file を足し、task の記録をまとめる`
- `goal-loop ui-path closeout: 進捗に提出時の HEAD の検査の結果を書く`

子 task の commit は各記録の「変更」節にある: gap-fill（01M986524ETY7WJGNZVBB27CE8）は
[2026-12-07-goal-loop-ui-gap-fill](2026-12-07-goal-loop-ui-gap-fill.md)、human-ops-e2e（01M985PAAG1T5AJKKCJXK0KR4Y）は
[2026-12-07-goal-loop-human-ops-e2e](2026-12-07-goal-loop-human-ops-e2e.md)。

closeout の変更: この file（front matter・結論・9 行の表の行 1・2・6・7 に human-ops-e2e の試験名・4 操作の表の列『E2E の試験』と古い文の
置き換え・この節以降）と `docs/architecture-map.md` の「案件の自動運営」の行の試験の列（`project-roadmap-panel.test.tsx`・
`project-authority-panel.test.tsx`・`project-detail-view.test.tsx`・`web/e2e/work/goal-path.spec.ts` を足した）。code は変えていない。

## 証拠（提出時の HEAD で実行）

closeout の run で、commit「goal-loop ui-path closeout: 4 操作に E2E の試験名を付け、…」の後に実行した。この節を足した commit は
この file だけの変更で、試験の対象は変わらない（下の 3 つの文書の検査はこの節の commit の後にも再実行した）。
- 4 操作の E2E: `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e --no-fail-fast`
  → exit 0、`17 tests run: 17 passed, 0 skipped`。`goal_loop_human_ops_e2e_` の 4 本（`roadmap_revision_approve_and_reject`・
  `strategy_approve_and_reject`・`decision_answer_releases_only_waiting_unit`・`wait_release_survives_restart`）は全て PASS、残る 13 本は
  `project_controller_e2e`。1 回目は worktree に `control-ts/node_modules` が無く、bundle を作れずに 17 本とも FAIL した（SKIP でなく失敗に
  なるのは `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` の契約どおり）。`control-ts` と `web` で `pnpm install --offline --frozen-lockfile`（exit 0）を
  実行した後の 2 回目が上の結果。
- web の vitest（`web/node_modules/.bin` を PATH に足して実行）: `vitest run` に表の 7 file（`features/projects/project-{authority-panel,controller-panel,detail-view,overview-panel,roadmap-panel}.test.tsx`・
  `features/decisions/decision-model.test.ts`・`features/chat/cards/chat-card.test.tsx`）→ exit 0、`Test Files 7 passed`・`Tests 64 passed`。
- web の対象の e2e: `playwright test e2e/work/goal-path.spec.ts e2e/parity/project-controller.spec.ts e2e/parity/inbox.spec.ts e2e/work/decision-revise.spec.ts e2e/chat/cards.spec.ts --reporter=line`
  → exit 0、20 tests: 18 passed・2 skipped・0 failed。goal-path の 1 本は passed。skip の 2 本は `WEB_SHOTS_OUT` が要る screenshot の試験
  （`parity/inbox.spec.ts` の「/inbox fixture screenshots」「/approvals fixture screenshots」）。web の e2e の全体は走らせていない（release gate だけ）。
- `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`。差分は文書だけ）→ exit 0、「試験対象の変更なし（docs のみ等）」、
  repo-health は verdict=pass（fail_grade=0・new=0・worsened=0）、`repo_health_gate: all checks passed`。`--list` も exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0、差分なし。
- 文書の検査: `sh scripts/dev/progress-index.sh --check` → exit 0（ok）、`python3 scripts/dev/check-architecture-map.py` → exit 0（1162 件の
  path を確認）、`sh scripts/dev/check-doc-links.sh docs/architecture-map.md agent-docs/progress/2026-12-07-goal-loop-ui-path.md` → ok。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → `agent-docs/progress/2026-12-07-goal-loop-ui-path.md` と `docs/architecture-map.md` の 2 path だけ。

## 本番への移行

- 無し。この task は本番の config・DB・release に触れていない。runbook の本番の手順は人が実行する手順として書いただけで、実行していない。

## 未解決

1. 戦略の却下（`strategy-approve-v<n>` に reject を答えた）の後に、`needed_before` で止まった計画の unit をどう扱うか（止めるか replan
   か）は確かめていない。試験 `goal_loop_human_ops_e2e_strategy_approve_and_reject` は却下の後の overview と strategy gate だけを見る。
   担当: 親 01M9297Q5X48W0KRTP7Q02MFMS の closeout が扱いを決める。再開の条件: 却下の選択肢の effect を決めた計画が出たとき。
2. overview と strategy gate の stale の判定が食い違う（子 task human-ops-e2e の未解決 3。範囲外の `crates/task-ops/src/project_overview.rs`）。
   v2 を別の review の task で出して人が承認しても、overview は v1 の系列を `confirmed` のまま出す。人は表の行 2 の「承認戦略」で v1 と
   v2 の両方を「承認済み」と読む。担当: 親の closeout が別 task の起票を判断する（直し方は human-ops-e2e の提案 3）。
3. Web の button のうち、Roadmap の提案の「却下する」と「許可」panel の許可・断るは playwright で押していない（vitest と Rust の E2E だけ）。
   担当: 親の closeout が goal-path の spec への段の追加を判断する。再開の条件: 親が起票したとき。
4. G2 の判定の成果物の名前（root の成果物の `goal-grader/<o>/verdict.json`）は ADR 2026-12-06-goal-loop-controller-holder の記録に拠る。
   画面の link は goal-path の段 (3)・(9) が fixture で確かめたが、実 LLM の root がその名前で成果物を残すことは未確認。担当: 親の
   closeout（実 LLM の pilot の raw で照合する）。
5. celeris の check の spawn の ENOENT（gap-fill の未解決。db guard の bind と DB の dir の `.tmp` の競合が原因の候補）。同じ枝の
   commit「goal-loop pilot-stub-align guard-race: DB guard の keep の bind で数えた後に消えた子を飛ばす」が `crates/task-worker/src/db_guard.rs`
   を直しているが、main に入っておらず本番の release に無い。gap-fill の ENOENT がこの直しで消えるかは未確認。担当: 親の取り込みと人の昇格。
6. `cargo clippy -p celeris --tests -- -D warnings` は範囲外の既存 3 file の `clippy::empty_line_after_doc_comments` で落ちる（子 task
   human-ops-e2e の未解決 1。main でも同じ）。release gate の `cargo clippy --workspace -- -D warnings` は通る。担当: 親の closeout が
   別 task の起票を判断する（直し方は human-ops-e2e の提案 1）。
7. Outcome o2（既存の画面で人が辿り・直し・採否できる）の到達は記録していない。到達の記録は人だけが行う。担当: 親の closeout が照合し、
   人が Roadmap に記録する。
8. `docs/ops/project-controller.md` の「6. まだ済んでいないこと」の残りの行（WorkUnit runbook の記録の未解決）。担当: 人（本番の skill の版の確認）。

## 提案

- 受信箱の種類に controller の問いと許可の提案を足すかは、G3・G5 を入れた後に人が判断する（足すと入口が 2 つになる）。
  G3・G5 は 2026-12-07 に gap-fill（01M986524ETY7WJGNZVBB27CE8）で入った。gap-fill は種類を足していない。
- goal-path の spec の段 (7) に Roadmap の提案の「却下する」を、段 (6) に「許可」panel の許可を足し、button が送る POST の path と本文を
  確かめる（未解決 3）。Rust の E2E は同じ path と本文で tick までの反映を確かめているので、2 つの試験の繋ぎ目が全ての操作でそろう。
- 未解決 2・6 は子 task human-ops-e2e の提案 3・1 のとおり別 task で直す。
