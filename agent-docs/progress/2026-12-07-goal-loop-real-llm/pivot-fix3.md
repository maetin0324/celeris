---
title: pivot-fix3 — strategy-replan の後に CoS が root の失敗の件を待って次の版を書かない止まり方と、次の版の文書 task が案件・repo なしで振り分けられない止まり方の修復
tasks: [01M9GYPX19NPZQDVTP1KNT8RF6]
status: done
updated: 2026-12-11
completed: 2026-12-11
---
# pivot-fix3 — 次の版の起票が root の失敗の件を待つ止まり方と、次の版の文書 task の振り分け不能の修復

完了日: 2026-12-11

人の指示（rmaeda、2026-12-10 21:43Z、operator の取り次ぎ「直してから流し直す」）で、pivot-fix2 の直しの上の実 LLM の C11 new の 2 試行
（2026-12-10 17:38Z〜21:38Z、作業 tree の HEAD は commit「integrate wu/pivot-fix2 (phase pivot-fix2)」、raw は
`/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261210T1738Z`）を止めた 2 つの止まり方を直した。
2 試行とも root `o1:1` が review 3 回で failed になった後、戦略 v2 が承認まで進まず、試行の壁時計（7206 秒、`end` `wall_limit`）で launcher が exit 3 になった。
2 試行の `pilot-budget.json` の `usd_spent` は 1.326602 USD、`stopped_by` は null（pivot-fix2 の 2 つの直しは効き、usd の欠測は出なかった）。

基準は `git merge-base HEAD main`（この記録の unit closeout は `$CELERIS_WU_BASE`）。実 LLM の run は起こしていない。本番に触れていない。

## 結論
- (1) 規則 9b（`pc/review-failed/strategy-replan`）の依頼の文と wait の note、CoS の skill `cos-operator`（版 10）が、受信箱の root の失敗の件
  （やり直す・開き直す・諦める）の回答を待たずに次の版の文書 task を root の子に起票すること、人の判断は決定 `strategy-approve-v<n>` で受けることを書く。
- (2) 案件の thread の CoS の `task.create` は、parent も project_id も無ければ 422 `project_cos_task_needs_project`、組み立てた task が dispatcher と同じ
  matching で振り分け不能なら 422 `project_cos_task_unroutable` で書いた run に返る（task は作られず、`rejected` の監査が残る）。unroutable で blocked の
  task は、どの欄の編集の後でも matching で引き直し、振り分け先があれば ready に戻る。
- 再現の試験（Rust 11 件・control-ts 1 件・Python 4 件。下の表）は直す前に assert で落ち、直した後は通る。LLM 0 の stub の手順
  `test-strategy-pivot-stub.sh` は exit 0 で、root の失敗の件が未回答のまま v2 の文書 task が 2 つの 422 の後に作り直されて走り、`end=achieved` になった。
- 実 LLM の pivot の再試行はまだ流していない。流すのは人（運用者）で、手順は [runbook.md](runbook.md) の『pivot の再試行』（実行前の確認 1・4 に pivot-fix3 を足した）。

## 2 つの止まり方
### (1) 試行 1（seed 1）: CoS が root の失敗の件の回答を待ち、v2 を書かなかった
- 事実: raw の seed 1 の `ops/<trial>.json` の `rules` は `pc/review-failed/strategy-replan` と `pc/review-failed/strategy-replan/waiting` で、
  ops に `strategy_v2`・`strategy_v2_unanswered` が無い（v2 の承認の要求が出なかった）。CoS は依頼を受けた後、受信箱の root の失敗の件に人が答えていない
  として v2 を書かず、brief だけ更新して待った（task の目的の記述。CoS の発言の全文は raw に無い）。
- 原因: 戦略を持つ root が failed になると、controller はその root を再試行せず、承認済みの次の版で次の root を起票する（ADR の付記 2026-12-09（unit pivot-rule）(3)）。
  失敗の件の回答は次の版の起票の条件ではない。ところが規則 9b の question と wait の note、skill の『案件の controller から戦略の次の版の依頼』の節
  （手順 5「人の判断を待つ」）はこれを書いておらず、CoS は失敗の件を人の判断の待ちと読んだ。
- 直した owner:
  - `control-ts/src/domains/project_controller.ts` の規則 9b（`replanOnce` の question と wait の note）。question に「受信箱の root の失敗の件の回答を待たずに、
    次の版の文書 task を root の子（`"parent"` と `"project_id"` を書き、genre は書かない）に起票する。人の判断は決定 `strategy-approve-v<n>` で受け…」を足し、
    note は「回答を待たず」と決定の key を、長さの決まらない戦略の id・候補より前に置いた（256 字で切っても残る）。規則の判断（key・reason_code・refs・rule id・
    `next_wake_after_secs`）は変えていない（unit fix-ctl、記録 [fix-ctl.md](pivot-fix3/fix-ctl.md)）。CoS 入力は question をそのまま写すので Rust は変えていない。
  - `config/skills/cos-operator/strategy-review.md` の手順 2・4・5（回答を待たない起票、`parent` と `project_id`、genre を書かない、brief の `waiting_on` に
    失敗の件を書かない、人の判断は `strategy-approve-v<n>`）、`operations.md`・`project-controller.md` の 422 の次の手、`SKILL.md` の `metadata.version` 9 → 10、
    `SOURCE.md` に 1 行（unit fix-skill、記録 [fix-skill.md](pivot-fix3/fix-skill.md)）。

### (2) 試行 2（seed 2）: v2 の文書 task が案件・repo なし、genre `doc` で作られ、unroutable で blocked
- 事実: raw の seed 2 の `facts/<trial>.json` の roots に、daemon が作った `o1:1`（review 3 回で failed）と、CoS が作った logical_id `None:1`
  （文書 task 01M9GQPR2MNY5XFCY1M33A3PD1、作成 281 秒、`ready → blocked`）がある。parent を持たないので root として数えられた。CoS の操作の拒否は 1 件。
  CoS が後から project_id と repos を編集したが、task は blocked のままだった（task の目的の記述）。CoS の body の全文・拒否の code・試行の `--llm-config` の中身は
  raw に無く未確認（記録 [adr.md](pivot-fix3/adr.md)）。
- 原因: 下の『harness が doc に決まった理由』のとおり、task の genre（＝ matching の harness）が `doc` で、pilot の組織に `doc` を受けるノードが無かった。
  案件の CoS の起票の経路は、組織の誰も受けられない genre の task や案件の外の task を作っても受け付け、欠けは作った後に人への unroutable の質問として出て、
  書いた CoS には返らなかった。編集の後始末（`task_ops::edit::finish_edit`）は、編集した欄が `workspace` か `assignee` のときだけ ready に戻し、matching の結果を見なかった。
- 直した owner:
  - `crates/task-api/src/handlers/tasks.rs` の `create_task_linked_op` と `crates/task-api/src/cos/goal_guard.rs`: 案件の thread（kind `project`）の CoS の
    `task.create` に 2 つの 422 を足した。(ii) は `task_ops::matching::assign`（dispatcher と同じ純粋関数 `decide`）を引く。人の `POST /tasks`・統括 CoS・
    integrate の起票は変えていない。既存の task-api の試験 6 件は body に thread の案件の `project_id` を足して正しい形にした（期待値は変えていない）
    （unit fix-create、記録 [fix-create.md](pivot-fix3/fix-create.md)）。
  - `crates/task-ops/src/edit.rs` の `finish_edit`: unroutable で blocked の task は、編集した欄によらず編集後の task で `matching::assign` を引き、
    `Unroutable` でなければ既存の `Trigger::Answer`・`Event::Answered`・`gate::settle_pending_approvals` の経路で ready に戻す。答えの文は
    `解決済み（編集した欄: …）`。欄の条件（`workspace`・`assignee`）は消した（unit fix-reroute、記録 [fix-reroute.md](pivot-fix3/fix-reroute.md)）。

## harness が doc に決まった理由
記録 [adr.md](pivot-fix3/adr.md) の『harness が doc に決まった理由（code）』の要点:
1. dispatcher は ready の task ごとに `task_ops::matching::decide` を呼び、`Assignment::Unroutable` なら質問を立てて `Trigger::Unroutable` で blocked にする。
2. `decide` が読む task の欄は `assignee`・`genre`・`skills`・`workspace` だけで、harness は `task.genre` そのもの（`crates/task-core/src/matching_candidates.rs`）。
   **parent・project_id・repos・`harness_id` は読まない。**
3. 候補はノードの `EffectiveProfile::allows_harness`（`harnesses_allowed` に harness があるか）で選ぶ。pilot の組織は根 `secretary`（候補にしない）と
   profile の無い `pilot-delivery` だけで、`harnesses_allowed` が空なので、組み込みでない genre の task はどれも振り分けられない。
4. task の genre は作成時に `spec.genre` → role から一意に引ける分野 → assignee のノードの分野、の順で決まり、親からは継がない（`crates/task-ops/src/add.rs`）。
   driver の config も CoS の起票の経路も genre を足さないので、genre `doc` は CoS の body から来た（role からの導出の可能性は `--llm-config` が raw に無く未確認）。
5. 案件・repo の検査（`missing_repository_reason`）は genre `coding` か repo の字句のときだけ理由を返し、genre `doc` の task を止めない。

## 計画 v1 の (b)(c) では直らず、v2 で直した経緯
- 計画 v1 は (b) を「parent も project_id も無い task.create を 422 `project_cos_task_needs_project`」、(c) を「project_id・repos・harness の編集で振り分け直す」とした。
- leaf adr（記録 [adr.md](pivot-fix3/adr.md)）が code を読んで、どちらも試行 2 を直さないことを確かめ、ADR の付記を書かずに plan_issue を返した:
  - (b): CoS が `parent` か `project_id` を足して送り直しても genre `doc` は残り、matching は同じ `Unroutable` を返す。
  - (c): matching は project_id・repos・`harness_id` を読まないので、振り分け直しても結果は同じ。genre は編集の API で変えられない。
- 計画 v2 は leaf adr-b（記録 [adr-b.md](pivot-fix3/adr-b.md)）が ADR の付記を決め直した: D2(ii)（作る前に matching を引き、`Unroutable` なら 422
  `project_cos_task_unroutable` で書いた run に返す）を足し、D3 を「編集した欄の一覧」から「編集後の matching の結果」に替えた。root の案件・repo・genre を
  補う案は採らなかった（matching の結果が変わらない、書いた値を黙って捨てる、承認の無い既定値。ADR の D2 に理由）。skill には「genre を書かない」を足した。
- 止まった leaf adr の記録は adr-b が merge で取り込み、adr は計画から外した（superseded）。

ADR の付記: [ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-10（pivot-fix3）（D1〜D4）。

## 再現の試験と直す前後の結果
| 試験（接頭辞・file） | 守ること | 直す前 | 直した後（提出時の HEAD） |
|---|---|---|---|
| Rust `strategy_next_create_trial2_shape_is_refused_as_needs_project`（`crates/task-api/tests/strategy_next.rs`） | D2(i): 試行 2 の形（parent・project_id・repos なし、genre `doc`）は 422 `project_cos_task_needs_project`、task 0 件、監査 +1 | fail（`strategy_next.rs:214`、`left: 200`、`right: 422`） | pass |
| Rust `strategy_next_create_doc_genre_under_root_is_refused_as_unroutable`（同） | D2(ii): parent と project_id を足し genre `doc` のままは 422 `project_cos_task_unroutable`、detail は matching の質問 | fail（`:232`、`left: 200`、`right: 422`） | pass |
| Rust `strategy_next_create_without_genre_under_root_is_created_and_routable`・`strategy_next_create_human_and_general_cos_still_create`（同） | 正しい形は作られ振り分けられる。人と統括 CoS の起票は変わらない | pass | pass |
| Rust `strategy_next_reroute_edit_after_org_gains_receiver_returns_to_ready`（同） | D3: 受け手ができた後の編集で ready に戻る | fail（`:406`、`left: Blocked`、`right: Ready`） | pass |
| Rust `strategy_next_reroute_edit_without_receiver_stays_blocked`（同） | D3: 受け手が無いままの編集では blocked のまま、`Answered` 0 件 | fail（`:447`、workspace の編集で `left: Ready`、`right: Blocked`） | pass |
| Rust `strategy_next_reroute_worker_question_block_is_not_reopened`（同） | worker の質問の blocked は編集で戻らない | pass | pass |
| Rust `strategy_next_skill_next_version_section_does_not_wait_for_the_failure_item`（同） | D1: skill の次の版の依頼の節に「回答を待たず」「strategy-approve-v」「genre を書かない」 | fail（`:526`、「回答を待たず」が無い） | pass |
| Rust `strategy_next_skill_refusal_table_has_the_two_create_codes`（同） | D2: skill の拒否の表に 2 つの code の行 | fail（`:543`、`project_cos_task_needs_project` の行が無い） | pass |
| Rust `strategy_next_replan_question_and_wait_note_say_do_not_wait_for_the_failure_item`（`crates/task-dispatch/src/dispatcher/tests/strategy_next.rs`、本物の TS bundle） | D1: 規則 9b の question・CoS 入力・wait の note（256 字で切った後）に「回答を待たず」と `strategy-approve-v2` | fail（`strategy_next.rs:145`、question・CoS 入力・note の 6 か所の欠け） | pass |
| Rust `an_edit_after_the_org_gains_a_receiver_reroutes_an_unroutable_block`・`an_edit_that_leaves_no_receiver_keeps_the_unroutable_block`・`an_edit_never_reopens_a_worker_question_block`（`crates/task-ops/src/edit/tests.rs`） | D3 を task-ops の単体で守る | 2 件 fail（`left: Blocked`／`left: Ready`）、1 件 pass（守りの試験） | pass |
| control-ts `strategy_next_replan_question_and_wait_note_say_do_not_wait_for_the_failure_item`（`project_controller.test.ts`） | D1 の句が 200 字の戦略 id・候補でも note に残る、v2 起票なら `strategy-approve-v3`、版が null なら字 `<n>` | （fix-ctl で文と一緒に足した） | pass |
| Python `test_stub_cos.py`（`scripts/dev/long-horizon-pilot/`） | 台本の CoS が `/cos/operations` に欠けた形 → 422 → 作り直しを送る。driver が root の失敗の件と作られた task の事実を ops に写す | 直す前の driver で exit 1（stub-cos の 19 件: `failures=1, errors=18`、stub-e2e の追加分: `errors=8`） | pass（23 件） |

直す前の失敗の出典（WU の check の log、`/local/celeris/data/workspaces/01M9GYPX19NPZQDVTP1KNT8RF6/work-unit-checks/`）:
- `repro-api/1796947405998-1.log`（2026-12-11 00:03Z）: `-E 'test(/^strategy_next_create_/)'` が `4 tests run: 2 passed, 2 failed`（上の 2 件、`left: 200`・`right: 422`）。
- `repro-api/1796947405998-2.log`: `strategy_next_reroute_` が `3 tests run: 1 passed, 2 failed`（`left: Ready`／`left: Blocked`）。
- `repro-api/1796947405998-3.log`: `strategy_next_skill_` が `2 tests run: 0 passed, 2 failed`（`strategy_next.rs:526`・`:543`）。
- `repro-ctl/1796951944055-1.log`（2026-12-11 01:19Z）: `strategy_next_replan_…` が `1 test run: 0 passed, 1 failed, 2086 skipped`（`strategy_next.rs:145`）。
- 同じ dir の `-0.log`・`-4.log`（repro-api）と `-0.log`・`-2.log`（repro-ctl）は 0 byte（出力の無い段）。
- task-ops の 3 件と Python の直す前の結果は各 leaf の記録（[fix-reroute.md](pivot-fix3/fix-reroute.md)・[stub-cos.md](pivot-fix3/stub-cos.md)・[stub-e2e.md](pivot-fix3/stub-e2e.md)）にある。
  直す前の版を `git archive` で `$TMPDIR` に展開して流した結果で、WU の check の log ではない。

## LLM 0 の stub の手順（記録 [stub-e2e.md](pivot-fix3/stub-e2e.md) から）
- command: `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/e2e1"` → **exit 0**（wall 194 秒、試行 190 秒。leaf stub-e2e の提出時の HEAD で実行）。
  最後の行は `test-strategy-pivot-stub: OK (9b: strategy-replan → stub CoS: 422 needs_project → 422 unroutable → v2 task (root failure item unanswered) → v2 run → strategy_v2 approve → strategy-next root 2; end=achieved, o1 reached)`。
- その commit（「pivot-fix3 stub-e2e: stub の手順に 2 つの 422・未回答の root の失敗の件・v2 の文書 task の run の assert を足す」）と提出時の HEAD の差分は
  `git diff --stat` で 0 file（この記録と runbook の変更の前）。code・試験・script は同じ。
- C11 new seed 1 の要点:
  - rules: `pc/outcome-open`・`pc/review-failed/strategy-replan`・`pc/checkpoint/evaluate`・`pc/checkpoint/act`・`pc/review-failed/strategy-next`・`pc/reach-record`・
    `pc/resume/question`・`pc/achieved`（`pc/review-failed/retry` は無い）。root 2 本（`failed`・`done`）、`end` `achieved`、goal_grader の o1 `reached`、errors 0。
  - 140.9 秒に op `stub_cos_v2_rejected` が code `project_cos_task_needs_project`（422、parent・project_id なし、genre `doc`）→ `project_cos_task_unroutable`
    （422、parent・project_id あり、genre `doc`）の順に 2 行、続けて op `stub_cos_v2`（作成、artifact `strategy/c11-pilot/v2.json`）。3 回の idempotency_key は互いに違う。
  - `stub_cos_v2` の `root_item`: root の status `failed`、retry の複製なし、CoS の受信箱の行は state `fallback`（CoS は答えていない）、**unanswered true**。
  - op `stub_cos_v2_task`: status `done`、parent は試行 1 の root、project_id は試行の案件、genre なし、run は worker 2 本・reviewer 1 本、**unroutable_blocks 0**、
    決定 `strategy-approve-v2` がこの task にある。142.0 秒に代役が `strategy_v2` に approve で答え、174.8 秒に 2 本目の root、182.5 秒に phase `achieved`。
  - 代役は answered 1（`strategy_v2`）・unanswered 0。root の失敗の件には答えていない。
- stub の結果は simulated で、実 LLM の CoS が同じ順で直すことは示していない（実 LLM の有効性に数えない）。

## 変えていないもの
- C11 の fixtures（`tests/fixtures/long-horizon`。oracle・`grader/check_outcome.py` を含む）・`scripts/dev/long-horizon-pilot/pilot_gate.py`・
  `scripts/dev/goal-loop-eval`・評価器の prompt・rubric の合格線・`approval-item5.json`。task の最初の commit
  （「pivot-fix3 adr: 試行 2 の文書 task が harness doc で振り分け不能になった理由の記録（計画の (b) では直らない）」）の親と提出時の HEAD の
  `git diff` はこれらの path で 0 行（`git merge-base HEAD main` との比較は、親 task の branch の C11 の fixtures の変更を含むので使わない）。
- driver の代役の答える規則、controller の他の規則（9a の cp の枝を含む）、`goal_guard` の既存の拒否、人の起票の振り分け。新しい状態・event の種類・config 欄・
  DB の migration は無い。

## 変更（commit の件名。基準は git merge-base HEAD main）
- `pivot-fix3 adr: 試行 2 の文書 task が harness doc で振り分け不能になった理由の記録（計画の (b) では直らない）`
- `pivot-fix3 adr-b: leaf adr の記録の取り込みと ADR 付記 pivot-fix3（D1〜D4・2 つの 422・試験の接頭辞）`
- `pivot-fix3 repro-api: 再現の試験 strategy_next_create_・strategy_next_reroute_・strategy_next_skill_（今の code で落ちる）と記録`
- `pivot-fix3 fix-create: 案件の CoS の task.create を project_cos_task_needs_project・project_cos_task_unroutable の 422 で書いた run に返す`
- `pivot-fix3 fix-skill: CoS の skill に root の失敗の件の回答を待たない次の版の起票・genre を書かないこと・2 つの 422 の次の手を書き、cos-operator を version 10 に上げる`
- `pivot-fix3 fix-reroute: unroutable の blocked を編集の後に matching で引き直して振り分け直す（欄の条件を撤去）`
- `pivot-fix3 repro-ctl: 再現の試験 strategy_next_replan_（規則 9b の依頼の文と wait の note に『回答を待たず』と strategy-approve-v2 が無い）`
- `pivot-fix3 fix-ctl: 規則 9b の依頼の文と wait の note に『回答を待たず』と strategy-approve-v<n> を書く`
- `pivot-fix3 stub-cos: 台本の CoS を stub の CoS の chat run の /cos/operations に移す`
- `pivot-fix3 stub-e2e: stub の手順に 2 つの 422・未回答の root の失敗の件・v2 の文書 task の run の assert を足す`
- `pivot-fix3 closeout: 記録 pivot-fix3.md と runbook の確認 1・4 に pivot-fix3 を足す`
- `pivot-fix3 closeout: 記録に提出時の HEAD の検査の結果を書く`
- 他は各 leaf の記録の commit（`pivot-fix3 fix-ctl: 記録 fix-ctl.md`・`pivot-fix3 stub-cos: 記録 stub-cos.md`）と、統合の commit
  `integrate wu/adr-b (phase design)`・`integrate wu/fix-create (phase fix)`・`integrate wu/fix-reroute (phase fix)`・`integrate wu/fix-skill (phase fix)`・
  `integrate wu/fix-ctl (phase fix)`・`integrate wu/stub-e2e (phase stub)`。

## leaf の記録
- [adr.md](pivot-fix3/adr.md) — harness が doc に決まった理由（計画 v1 の (b)(c) では直らない）
- [adr-b.md](pivot-fix3/adr-b.md) — ADR の付記 pivot-fix3（D1〜D4）の決め直し
- [repro-api.md](pivot-fix3/repro-api.md)・[repro-ctl.md](pivot-fix3/repro-ctl.md) — 再現の試験
- [fix-create.md](pivot-fix3/fix-create.md)・[fix-reroute.md](pivot-fix3/fix-reroute.md)・[fix-skill.md](pivot-fix3/fix-skill.md)・[fix-ctl.md](pivot-fix3/fix-ctl.md) — 修復
- [stub-cos.md](pivot-fix3/stub-cos.md)・[stub-e2e.md](pivot-fix3/stub-e2e.md) — stub の台本の CoS と手順

## runbook の『pivot の再試行』
[runbook.md](runbook.md) の『実行前の確認』を直した。起動の形・上限・費用の累計の手順は変わらない。
- 確認 1 に、2026-12-10 17:38Z の再試行の 2 つの止まり方と pivot-fix3 の直し（回答を待たない起票、2 つの 422、振り分け直し、skill 版 10）の 1 項を足した。
  pilot の一時 KB は作業 tree の `config/skills` を写す（`driver.py` の `install_cos_skills`）ので、作業 tree の HEAD が pivot-fix3 を含めば CoS は版 10 を読む。
- 確認 4 に `git grep` の 4 行（`project_controller.ts` の「回答を待たず」、`goal_guard.rs` の `project_cos_task_unroutable`、`edit.rs` の「編集した欄」、
  `SKILL.md` の `version: "10"`）を足し、11 行とも `ok` を求める形にした（pivot-fix2 の 3 行と同じ形）。

## 実行したコマンドと結果（提出時の HEAD で実行）
2026-12-11 03:57Z〜04:05Z に、commit「pivot-fix3 closeout: 記録 pivot-fix3.md と runbook の確認 1・4 に pivot-fix3 を足す」の HEAD で流した。
その後の差分はこの節の結果の行だけで、最後の commit の後に文書の検査を流し直した。
- `cargo nextest run -p task-api -p task-ops -p task-dispatch --no-fail-fast -E 'test(/strategy_next_/) | test(/edit::tests::an_edit_/)'` → exit 0、
  `15 tests run: 15 passed, 3826 skipped`（task-api の `strategy_next_` 9 件、task-dispatch の `strategy_next_replan_…` 1 件〈試験が control-ts から bundle を作る〉、
  task-ops の `an_edit_` 5 件）。
- `corepack pnpm@12.6.0 exec vitest run -t strategy_next_replan_`（`control-ts/`）→ exit 0、`Tests 1 passed | 183 skipped`。
- `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_stub_cos.py` → `Ran 23 tests`・`OK`。
- runbook の確認 4 の 11 行を、branch 名を `HEAD` に替えて手元の repo で流した → 11 行とも `ok`。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0（67 秒）。
- `bash scripts/dev/test-affected.sh` → exit 0（約 190 秒）。変更は文書だけで「試験対象の変更なし（docs のみ等）」（Rust・web・Python の試験は選ばれない。上の行で別に流した）。
  repo health は `verdict=pass`（`fail_grade=0`・`new=0`・`worsened=1`。worsened は optional の `dup.contract`）、`doc.links`・`adr.numbers`・`progress.index`・
  `human-text`・`deps.cycle` は pass。health の道具の試験 `Ran 126 tests`・OK、`repo_health_gate: all checks passed`。
- `bash scripts/dev/check-doc-links.sh`・`bash scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check`・
  `sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv`・`python3 scripts/dev/check-human-text.py` → 5 つとも exit 0（`check-doc-links: ok`、
  `check-adr-numbers: ok (496 files)`、`progress-index --check: ok`、`check-doc-layout: ok`、`0 findings`）。
- 禁止の path: task の最初の commit の親と HEAD の `git diff` を `tests/fixtures/long-horizon`・`scripts/dev/long-horizon-pilot/pilot_gate.py`・
  `scripts/dev/goal-loop-eval`・`approval-item5.json` に当てた → 0 行。
- 範囲の確認 `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path はこの記録と `runbook.md` だけ。
- stub の手順は流し直していない（上の節は leaf stub-e2e の実行。その commit と提出時の HEAD の差分は文書 2 file だけ）。

## 未解決事項
- 実 LLM の C11 の pivot の再試行は未実施。人（運用者）が [runbook.md](runbook.md) の『pivot の再試行』で流す。その前に確認 4 の 11 行が `ok` になること
  （この task の branch が親 task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` に取り込まれた後）。
- 実 LLM の CoS が 422 の detail を読んで正しい形で作り直すことは、stub（台本の CoS）でしか示していない。
- `parent` だけで `project_id` の無い案件の CoS の `task.create` は D2(i) に当たらず作られ、その文書 task の `strategy-approve-v<n>` は
  `strategy_approval_check` の `task.project_id` の違反で決定にならない（adr-b の未解決）。依頼の文・skill・(i) の detail が両方を書かせることで防いでいる。
- ADR の付記 D1 の例文と、実装した文（fix-ctl）が 3 点で違う: note は「回答は待たない」でなく「回答を待たずに次の版を待つ」、決定の key を戦略の id の前に置いた、
  question は案件 id の値を入れ、末尾を「root は承認済みの次の版で controller が起票し直す」にした。D4 の表の `strategy_next_replan_` の行も「回答は待たない」のまま。
  意味は同じで、試験は実装の文を見る。この unit の範囲（記録と runbook）の外なので ADR は直していない。
- 担当のある task の unroutable（B1・variant pin・`prepare_failed`）は、matching が `NotApplicable` を返すので、どの欄の編集でも ready に戻る（dispatcher が次の
  tick で同じ質問で止め直す）。`TaskEdit.workspace` の doc comment（API の schema に出る）は D3 の規則（編集した欄によらない）を書いていない（fix-reroute の未解決）。
- [fix-skill.md](pivot-fix3/fix-skill.md) の未解決の 1 行目の「`celerisctl skills import` で人が KB に取り込む」は誤り。本番の KB には昇格の `promote.sh` が写す
  （下の『本番への移行』。ADR 2026-11-11-cos-skill-sync は `skills import` を配備に使わないと決めている）。
- repo health の `dup.contract` の warning（Python の `UsageError` の重複）は親 task の branch の先行の commit 由来で、この task は変えていない。

## 提案
- `scripts/dev/test-affected.sh` の long-horizon-pilot の単体試験の一覧に `test_stub_cos.py`・`test_driver_standin.py`・`test_copy_goal_grader.py` を足す
  （今は pilot の script を変えても test-affected がこれらを走らせない。stub-cos・stub-e2e の提案）。
- `Pilot` を使う Rust の試験の WU の check は、bundle を作って `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` を渡し、filter を `goal_loop_impl_e2e::strategy_pivot::` にする
  （素の `cargo nextest run` は skip で exit 0 になる。repro-ctl・fix-ctl の提案）。
- D2(i) の条件を「`project_id` が無い」に広げる（`parent` だけの body も 422 にする。adr-b の提案）。広げるかは次の計画で決める。
- ADR の付記 D1 の例文と D4 の表を実装の文に合わせる（上の未解決）。

## 本番への移行
- **昇格は人が行う。** 本番に効く変更は 3 つで、どれも release に入る: control-ts の bundle（規則 9b の文。release の `script-bundle/`）、task-api（D2 の 2 つの 422）、
  task-ops（D3 の振り分け直し）。`scripts/selfdeploy/release.sh` と `verify.sh` の後、人が GUI の「リリース」画面（または `promote.sh`）で昇格する。
  この task は本番の daemon・DB・config・release に触れていない。
- **CoS の skill の版 10。** 昇格の `promote.sh`（いま動いている版のもの）が、昇格の記録の後に release の `skills/cos-operator/` を KB の `skills/cos-operator/` に写し、
  KB の git に `selfdeploy: sync CoS skills from release <sha12>` で commit する（[ADR 2026-11-11-cos-skill-sync](../../adr/2026-11-11-cos-skill-sync.md) D2）。
  写しが失敗すると `promote.sh` は exit 4 で、CoS の run は KB が合うまで止まる（同 D3）。そのときは昇格の直後に
  `bash <state>/releases/<sha12>/scripts/sync-skills.sh <state>/releases/<sha12> <knowledge root>` を手で 1 回実行する（[docs/ops/selfdeploy.md](../../../docs/ops/selfdeploy.md)）。
  `<state>` は `$CELERIS_STATE_DIR`（既定 `~/.local/celeris`）、`<knowledge root>` は本番 config の `[knowledge] root`（無ければ `~/.local/share/celeris/knowledge`）。
- **config の変更は無い。** config の欄・DB の migration・本番の config の書き換えは無い。
- **確認の command**（昇格の後、人が実行する。どれも読むだけ）:
  ```
  sha12=$(basename "$(readlink "${CELERIS_STATE_DIR:-$HOME/.local/celeris}/current")")
  rel="${CELERIS_STATE_DIR:-$HOME/.local/celeris}/releases/$sha12"
  grep -c '回答を待たず' "$rel/script-bundle/bundle.mjs"                  # 1 以上（規則 9b の文）
  grep -m1 -n 'version:' <knowledge root>/skills/cos-operator/SKILL.md   # version: "10"
  git -C <knowledge root> log -1 --format=%s -- skills/cos-operator      # selfdeploy: sync CoS skills from release <sha12>
  ```
  task-api・task-ops の変更は binary の中にあり、file では確かめられない。release の元の commit（`$rel/script-bundle/manifest.json` の `source_commit`）が
  pivot-fix3 を含むことを `git -C ~/workspace/agent-platform grep -q project_cos_task_unroutable <source_commit> -- crates/task-api/src/cos/goal_guard.rs && echo ok` で確かめる。
- **昇格の後の挙動の変化。**
  - 案件の thread の CoS が parent も project_id も無い task、または組織に受け手の無い genre の task を起票すると 422 が返り、task は作られない（今は作られて、
    案件の外の task か unroutable の質問になる）。CoS は detail を読んで body を直し、`idempotency_key` を変えて送り直す（skill 版 10 の表）。
  - unroutable で blocked の task は、編集の後に振り分け先があるときだけ ready に戻る（今は workspace・assignee の編集で、振り分け先が無くても ready に戻った）。
    既に blocked の task と記録済みの events は書き換えない。
  - 規則 9b の依頼の文と wait の note が長くなる。本番の goal-loop の案件の controller の mode は off（2026-12-05 時点の記録。今の mode は未確認）で、mode が off の間は規則 9b は走らない。
- pilot の driver・stub harness・stub の手順・runbook の変更は一時 daemon・一時 DB だけで使うもので、本番の移行は要らない。
