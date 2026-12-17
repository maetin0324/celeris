---
title: pivot-fix4 — v2 の文書の書き直しが型の検査を通らない止まり方と、試行の end の後に起きた run の費用の欠測の修復
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
updated: 2026-12-12
completed: 2026-12-12
---
# pivot-fix4 — v2 の文書の書き直しの止まり方と、試行の end の後の run の費用の欠測の修復

完了日: 2026-12-12

人の指示（rmaeda、2026-12-11 06:11Z、operator の取り次ぎ「直してから流し直す」）で、pivot-fix3 の直しの上の実 LLM の C11 new の再試行
（2026-12-11 05:37Z〜05:52Z、raw は `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261211T0537Z`、
試行 1 だけで launcher exit 3）を止めた 2 つの止まり方を直した。

基準は `git merge-base HEAD main`（この記録の unit closeout・reclose・reclose2 は `$CELERIS_WU_BASE`）。実 LLM の run は起こしていない。本番に触れていない。

## 結論
- (1) 戦略の文書の書き手は出す前に `celerisctl strategy check <path> [--task <id>]`（dispatcher と同じ関数、DB は読むだけ、exit 0/1/2）で検査できる。
  拒否の理由には欄の path・期待する型・正しい例が入る（例 `strategy_invalid candidates[0].rejected_by: … 期待: 証拠 id の文字列の並び。例 "rejected_by": ["ev-root-write-size-refute"]`）。
  型に合わない記録と同じ path の書き直しで書き換わった記録は idempotency の key を占めず、Critic の対象にも数えない。文書の検査で落ちた
  `strategy-approve-v<n>` は決定 `rejected` にならず、書き手の task の次の run に返る。atomic の task は task の retry（`attempts` +1）で次の run に戻り、
  返した run は task の `max_retries` で数えられ、使い切ると人への質問（`WorkerQuestion`）で止まる（付記 D8。木の節点か否かに依らない）。leaf（WU）の run は
  check が通っても WU を done にせず WU の retry になる（付記 D7）。次の run の前置きに返した理由の節は作らず、書き手は返されたかを `celerisctl strategy check` の exit 1 で知る
  （付記 D4）。worker の前置きの決定の要求の節にこの扱いと出す前の検査を書いた。書き手が同じ版を正しく書き直せば、誰も決定に答えなくても
  決定 `strategy-approve-v2` が開く。CoS の skill `cos-operator` は版 13 で（版 11 で出す前の検査と書き直し、版 12 で返された要求の知り方と
  key を占めるものを code に揃え、版 13 で返しの戻り方と上限を D8 に揃えた）、文書 task の objective に検査と書き直しの手順を写させる。
- 最初の提出の final review は、設計の判定（path class `worker-finish`）で「共有の関数の契約を変えたのに atomic の呼び出し元だけを直した」と落とした
  （leaf の経路は返した要求を捨て、leaf が done に進みえた）。段 leafret の 4 つの leaf（fix-leaf・fix-prompt・fix-skill2・adr-note）がこれを直し、
  前置き・skill・ADR の返し方の文を実装に揃えた。
- 2 回目の提出の final review は、設計の判定（path class `lease`・`budget`、不変条件 `lease-single-holder`・`budget-unknown-cost-stops`）で落とした。
  atomic の返し（task-core の `return_to_writer`）は `WorkerDone` と `WorkerError{..}`（`retryable: false` を含む）を `Continue{advance}` に置き換え、
  `attempts` を増やさなかった。木の節点でない top-level の atomic の文書 task では、型に合わない文書で承認を求め続ける run が上限なく起きた。
  段 atomret の 3 つの leaf（adr-atomic・fix-atomic・fix-skill3）が直した。返しの判断を run の終わりの判断の owner（`run_settlement::task_run` の
  `settle_task_run_decisions`）に移し、返した `WorkerDone` を task の `max_retries` まで `WorkerError{retryable: true}`（retry）、使い切れば
  `WorkerQuestion`（問いは `execution_scheduler::returned_cap_question`）にする。`WorkerError{retryable: true/false}` は置き換えず理由を足すだけ
  （`retryable: false` は transition のとおり `failed`）。task-core の `return_to_writer` と `tree_units.rs` の `hold_or_return` は消した。CoS の skill は版 13。
- (2) driver は試行の end の直後に案件を pause し（op `pause_after_end`）、drain は CoS の chat run に加えて案件の task の run を待つ。
  案件の停止の間は `spawn_review` も reviewer の run を起こさない（repair-2。end の時点で走る worker の run が drain の間に終わっても、
  end の後に新しい task の run は起きない）。案件の CoS の chat run は停止で止めず、drain が待ち、op `runs_after_end` の `chat_runs` に写す（付記 D5）。`collect_usage` と `pilot_gate.py` の数え方は変えていない。
- 再現の試験（接頭辞 `strategy_rewrite_`）は直す前に assert で落ち、直した後は通る（下の表。提出時の HEAD で Rust 28 件・Python 19 件が pass）。LLM 0 の stub の手順
  `test-strategy-pivot-stub.sh` は提出時の HEAD（reclose2）で **exit 0**: `rejected_by` が文字列の v2 は書き手に返り（`rejected` の決定 0）、書き手が
  検査 exit 1 → 0 で同じ版を書き直し、代役が承認し、2 本目の root が done で `end=achieved`。end の後の run は 0、`usd_missing` は 0。
- 実 LLM の pivot の再試行はまだ流していない。流すのは人（運用者）で、手順は [runbook.md](runbook.md) の『pivot の再試行』（確認 1・4 に pivot-fix4 を足し、
  止める条件を直した）。

## raw で確かめた事実（記録 [adr.md](pivot-fix4/adr.md) から）
秒は試行の開始からの秒（`ops/<trial>.json` の `at`、`facts/<trial>.json` の `invocations[].at`）。
- **v2 の書き手**は CoS ではなく、root の子の文書 task の worker の run（314・363・395・554・710 秒の 5 回、同じ task）。決定 `rejected`〜`rejected-5` の問いが
  「worker が出した決定の要求 1 件を受け付けられなかった」で始まり、この決定は dispatcher が worker の run の `result.json` の `decisions` から作る。
  key が `rejected`・`rejected-2`… と進むのは同じ task の既存の key を避けるため。文書 task の id・run の id は raw に無く未確認。
- **拒否の届き方**: 理由は (a) 人の受信箱の決定の問いの文、(b) run の進行の 1 行に出た。まとめの決定は `needed_before: self` で文書 task を止め、
  書き手には決定が閉じられた後の次の run の前置きの答えの節でしか届かない。代役は答えていない（`standin` の answered 0・unanswered 5）。
  各拒否の 1 秒以内に CoS の run があり、その後に worker の run が起きたので CoS が閉じたと推定する（CoS の操作は raw に無く未確認）。
  1〜3 回目の理由は serde の文だけで欄の path が空（1 回目 `invalid type: string "ev-root-write-size-refute", expected a sequence`、
  2 回目 ``unknown field `kind` ``、3 回目 ``missing field `observed_at` ``）。
- **key を占めた成果物**: 承認の要求の検査の `key_sha256s` は、同じ task の同じ name（`strategy/c11-pilot/v2.json`）の `ArtifactProduced` を型を問わず全部数えた。
  5 回目（825.3 秒）の `strategy_idempotency_conflict` は、同じ task が先に出した 4 件の v2（どれも人は承認していない）が key を占めたため。4 回目の衝突は先の 3 件。
  5 回目には `idempotency_key` が `strategy:<strategy_id>:v<version>` でない違反、4 回目には `actor.id` が記録した run と違う違反も出た。
- **phase が blocked になった理由**: 712.0 秒に規則 `pc/checkpoint/evaluate`（waiting → active）、848.7 秒に規則 `pc/checkpoint/act` で blocked。facts の `questions` は
  `checkpoint:01M9HTD0ZYTH9MZYQJ33T6K0N0` の 1 件で、これは親の途中評価の escalate の問い。v2 の拒否とは別の経路。driver は phase blocked で `end` `blocked` にした。
  評価の verdict・next・記録の状態と checkpoint の trigger は raw に無く未確認。
- **end の後の run**: end（848.7 秒）・mode off（851.8 秒）の後、864 秒に worker の run が起きた（usage に `cost_usd` が無い）。mode off は controller だけを止め、
  dispatcher は案件の ready の task に run を起こし続けた。drain（854.8〜881.9 秒）は CoS の `chat_runs` だけを待ち、daemon の停止で run が切られた。
  `collect_usage` が `usd_missing:1` に数え、`pilot-budget.json` は `stopped_by` `usd_missing`、試行 2 は流れなかった。run の task は文書 task と推定する（未確認）。
- **費用**: `pilot-budget.json` の `usd_spent` は 0.0（usd が欠けた試行は足さない）。facts の `invocations` 23 件のうち `cost_usd` のある 22 件の和は 2.087546 USD、
  欠けは 864 秒の 1 件。

## 直した owner
ADR の付記: [ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-11（pivot-fix4）（D1〜D8）。
返す要求の例外の付記: [ADR 2026-11-21-worker-decisions-fail-closed](../../adr/2026-11-21-worker-decisions-fail-closed.md)・
[ADR 2026-11-18-rejected-worker-decisions-reach-human](../../adr/2026-11-18-rejected-worker-decisions-reach-human.md) の付記 2026-12-11（pivot-fix4）。

| 付記 | owner（file） | 直したこと | leaf の記録 |
|---|---|---|---|
| D1 | `crates/celerisctl/src/commands/strategy.rs`（新規）、`crates/task-ops/src/project_snapshot/strategy_approval.rs`（`strategy_document_violations` を切り出し） | 出す前の検査 `celerisctl strategy check`。dispatcher の `strategy_approval_check` と同じ関数を呼ぶ（2 つ目の検査を作らない） | [fix-detail.md](pivot-fix4/fix-detail.md) |
| D2 | `crates/task-core/src/strategy/{mod,hint,locate}.rs` | `parse_document` が serde_json の誤りの位置から欄の path を決め、detail に期待する型と例（欄ごとの表 1 つ）を足す。依存は足していない | [fix-detail.md](pivot-fix4/fix-detail.md) |
| D3 | `crates/task-core/src/strategy/records.rs`（`counts_record`・`record_sha256s`）、task-ops `strategy_approval.rs`、task-api `cos/strategy_gate.rs` | 型に合わない記録と、同じ path の書き直しで別の sha256 に書き換わった記録は key を占めない。読めない記録は数える（fail closed）。人に出した版は承認の要求の決定が占める | [fix-key.md](pivot-fix4/fix-key.md) |
| D3（5 つ目の読み手） | `crates/task-core/src/strategy_critic.rs`（`critic_subjects`）、task-dispatch `review/critic.rs`（`subjects_in`）、task-api `strategy_gate.rs` | stub の段で見つかった。Critic の対象も `counts_record` で数え、書き直した文書 task が final review の `strategy_critic` で「has two sha256 (conflict)」で落ちない。leaf fix-critic で直した | [fix-critic.md](pivot-fix4/fix-critic.md) |
| D4 | `crates/task-core/src/decision.rs`（`WorkerDecisionBatch::returned`・`return_to_writer`）、`crates/task-dispatch/src/dispatcher/tree_units.rs`（`hold_or_return`）、`worker_finish.rs`（atomic の経路の 5 行を 4 行に） | 文書の検査（`verify`）で落ちた承認の要求は `rejected` にせず書き手の次の run に返す（当時は trigger を `Continue{advance}` に）。形・指す先・key の誤りは今どおり `rejected`。atomic の返しの関数（`return_to_writer`・`hold_or_return`）は D8 で消した | [fix-key.md](pivot-fix4/fix-key.md) |
| D5 | `scripts/dev/long-horizon-pilot/driver.py`（`after_end`・`run_drain`・`collect`）、`pilot_drain.py`（`read_task_runs`・`unsettled_task_runs`）、`crates/task-dispatch/src/dispatcher/review_spawn.rs`（`spawn_review`、repair-2） | end の直後に `POST /api/v1/projects/{id}/pause`、drain が案件の task の run（setup の task を除く）も待つ。停止の間は `spawn_review` が `halted_by_pause` で reviewer の run を見送る（再開の後の `recover_reviews` が起こす）。`controller_achieved` は end の時点の phase から読む | [fix-end.md](pivot-fix4/fix-end.md) |
| D6 | `config/skills/cos-operator/{strategy-review,SKILL,SOURCE}.md` | 版 10 → 11。手順 1 と次の版の依頼の節に出す前の検査と同じ版の書き直し、開いた `rejected` に CoS が答えない規則、拒否の表の書き手の手 | [fix-skill.md](pivot-fix4/fix-skill.md) |
| D7（leaf fix-leaf） | `crates/task-dispatch/src/dispatcher/tree_units.rs`（`worker_decisions` の戻り値 `WorkerDecisions.returned`、`hold_or_return`）、`dispatcher.rs`、`worker_finish.rs`（leaf の経路）、`run_settlement/work_unit.rs`（`return_to_writer`・`route_failure`）、`execution_scheduler.rs`（`failed`）、`crates/task-core/src/decision.rs`（`returned_outcome`） | final review の設計の判定（`worker-finish`）の指摘「共有の関数 `prepare_worker_decisions_verified` の契約を変えたのに atomic の呼び出し元だけを直した」を直した。`worker_decisions` は出力の引数を捨て、返した要求を戻り値で返す。leaf の run は check の後の決着で、WU を done にする決着（`completed`・`plan_complete`）を既存の `execution_scheduler::failed`（retryable）に置き換え、WU の retry（`retries` +1、task の `max_retries`）にする。使い切れば既存の WU の失敗の扱い。決定の行は作らない。付記 D4 から前置きの節の文を消し D7 を足した | [fix-leaf.md](pivot-fix4/fix-leaf.md) |
| D4・D7（前置き、leaf fix-prompt） | `crates/task-worker/src/preamble.rs`（`decision_requests_section`） | 決定を受け付ける run の前置きの決定の要求の節に、文書の検査だけに落ちた `strategy-approve-v<n>` は決定にならず done にならずに次の run に戻ること、前置きに理由は載らず `celerisctl strategy check` の exit 1 で知ること、出す前に check を exit 0 にすることを書いた。RunContext・worker protocol・`docs/protocol` は変えていない | [fix-prompt.md](pivot-fix4/fix-prompt.md) |
| D6（版 12、leaf fix-skill2） | `config/skills/cos-operator/{strategy-review,SKILL,SOURCE}.md` | 版 11 → 12。手順 1・次の版の依頼の節の手順 2・5・拒否の表の前の段落の「返った理由を次の run の前置きで読む」を、「返されたかは `celerisctl strategy check` の exit 1 で知る」と戻り方（当時は atomic は ready、leaf は WU の retry。atomic の文は版 13 で D8 に直した）に替えた。表の `strategy_idempotency_conflict` の行の key を占めるものを code（`key_sha256s`）のとおり「同じ版の承認の要求の決定（開いた・答えたを問わない）」にした | [fix-skill2.md](pivot-fix4/fix-skill2.md) |
| D3・返す要求の例外（leaf adr-note） | ADR 2026-11-21・2026-11-18 の付記、付記 pivot-fix4 の D3（文書だけ） | 計画 v3 の設計 review の advisory（`removal_missing` 2 件）を直した。ADR 2026-11-21 の D1（fail closed）と 2026-11-18 の D1（まとめの決定）に、文書の検査（`verify`）で落ちた `strategy-approve-v<n>` だけは返す例外と返し方（当時は atomic は ready、leaf は WU の retry。atomic の文は adr-atomic が D8 に直した）を付記した。付記 D3 に key を占める記録（同じ版の承認の要求の決定、`approval_request`）と同じ path の書き直し（`counts_record`）を code の関数名で書いた | [adr-note.md](pivot-fix4/adr-note.md) |
| D8（leaf adr-atomic） | ADR 2026-12-07 の付記 pivot-fix4 の D8、D4・D6・D7、ADR 2026-11-18・2026-11-21 の付記（文書だけ） | 2 回目の final review の設計の判定（`lease`・`budget`）を受けて D8 を足した。atomic の返しの owner は `run_settlement::task_run`、返しは task の `max_retries` で数え、使い切れば `WorkerQuestion`、`WorkerError` は置き換えない。選ばなかった案（`Continue{continue}` で数える・使い切りで `failed`・`rejected` に戻す）と path ごとの不変条件の守り方を書いた | [adr-atomic.md](pivot-fix4/adr-atomic.md) |
| D8（leaf fix-atomic） | `crates/task-dispatch/src/run_settlement/task_run.rs`（`settle_task_run_decisions`）、`execution_scheduler.rs`（`returned_cap_question`）、`dispatcher/worker_finish.rs`（`atomic_decisions`）、`dispatcher/tree_units.rs`・`crates/task-core/src/decision.rs`（旧い atomic の返しの関数を消した）、`scripts/dev/long-horizon-pilot/stub_harness.py`・`test_stub_cos.py`（stub の文書 task の `max_retries` 2） | 返した `WorkerDone` を、残りがあれば `WorkerError{retryable: true}`（`attempts` +1、`ready`）、使い切れば `WorkerQuestion`（`blocked`）にする。`WorkerError{retryable: true/false}`・`WorkerQuestion`・`Continue{continue}` は置き換えず理由を足すだけ。self の止めが返しより先に勝つ。leaf の経路（D7）は変えていない | [fix-atomic.md](pivot-fix4/fix-atomic.md) |
| D6（版 13、leaf fix-skill3） | `config/skills/cos-operator/{strategy-review,SKILL,SOURCE}.md`、試験 `crates/task-api/tests/strategy_next.rs` | 版 12 → 13。手順 1・次の版の依頼の節の手順 2・5・拒否の表の前の段落の「atomic は ready」「木の run の上限」を、atomic は task の retry で戻り task の `max_retries` で数え使い切ると人への質問、leaf は WU の retry で WU の `retries` を task の `max_retries` で数える、に替えた | [fix-skill3.md](pivot-fix4/fix-skill3.md) |

stub の書き手と手順: `stub_harness.py` の次の版の書き手が型に合わない v2 を出し、返された run で検査して同じ版を書き直す（[stub-writer.md](pivot-fix4/stub-writer.md)）。
driver は停止の後に一時 DB から end の後の run（op `runs_after_end`）と文書 task の判定（op `stub_cos_v2_task` の `verdicts`）を raw に写し、
`test-strategy-pivot-stub.sh` が assert (i)〜(vi) を見る（[stub-e2e.md](pivot-fix4/stub-e2e.md)）。

## 再現の試験と直す前後の結果
| 試験（file） | 守ること | 直す前 | 直した後（提出時の HEAD） |
|---|---|---|---|
| task-ops `strategy_rewrite_detail_string_rejected_by_names_path_type_and_example`（`project_snapshot/strategy_rewrite_tests.rs`） | D2: 拒否の文に path `candidates[0].rejected_by`・期待する型・例 | fail（`strategy_rewrite_tests.rs:197`、path が空） | pass |
| task-ops `strategy_rewrite_key_invalid_first_v2_does_not_hold_the_key`（同） | D3: 型に合わない v2 の後の正しい v2 が衝突しない | fail（`:241`、`strategy_idempotency_conflict`） | pass |
| task-dispatch `strategy_rewrite_approve_valid_rewrite_reaches_human_without_answering_rejected`（`dispatcher/tests/strategy_rewrite_approve.rs`） | D4: 決定に答えなくても次の run の正しい v2 で `strategy-approve-v2` が開き、`rejected` の行が無い | fail（`:89`、`left: 1`、`right: 2`。`rejected` の open の行が 2 本目の run を止めた） | pass |
| Python `test_strategy_rewrite_end_` の 3 件（`test_driver_usage.py` の class `StrategyRewriteEnd`） | D5: end の後に pause が先に呼ばれ run が起きない、end の時点で走る run を drain が待つ、期限を過ぎた run は `timed_out` | fail（3 件。pause 0 回・end の 15 秒後の run・停止で切られる run・`timed_out` が空） | pass |
| task-core `strategy_rewrite_key_critic_rewritten_v2_is_one_subject_without_conflict`・task-dispatch `strategy_rewrite_key_critic_rewritten_v2_passes_strategy_critic` | D3 の 5 つ目の読み手: 書き直しで Critic の対象が 1 件、衝突が無い | fail（`conflict: true`、verdict の reason `has two sha256 (conflict)`） | pass |
| task-dispatch `strategy_rewrite_approve_leaf_returned_request_retries_the_unit_then_valid_v2_holds_it`（`dispatcher/tests/strategy_rewrite_approve_leaf.rs`、leaf fix-leaf） | D7: leaf の 1 本目の run が `rejected_by` を文字列で書いた v2 で承認を求めると、check が通っても WU は retry（`retries` 1）で決定の行 0、木は最終レビューに進まない。2 本目の run の正しい v2 で `strategy-approve-v2` が開き leaf は `blocked(decision)` | fail（`strategy_rewrite_approve_leaf.rs:66`、`reasons=["dispatch", "completed"]`、doc の WU が `Done`・統合も `Done`） | pass |
| task-worker `strategy_rewrite_prompt_decision_section_tells_how_returned_approval_requests_work`（`preamble/tests.rs`、leaf fix-prompt） | 決定を受け付ける run の前置きに、返った承認の要求の扱い・前置きに理由が載らないこと・`celerisctl strategy check` の exit 1 で知ること・出す前の check があり、受け付けない run の前置きには節が無い | fail（`preamble/tests.rs:1172`、``missing "`strategy-approve-v<n>`"``） | pass |
| task-api `strategy_rewrite_skill_returned_known_by_check`（`tests/strategy_next.rs`、leaf fix-skill2） | skill 版 12: 手順・次の版の依頼の節・表の前の段落が「返されたかは `celerisctl strategy check` の exit 1 で知る」「done にならず」「WU の retry」を含み、返した理由が次の run に届くという文が無い。衝突の行が「承認の要求の決定」を含む | fail（`strategy_next.rs:631`、『手順』に『返されたかは … exit 1 で知る』が無い） | pass |
| task-dispatch `strategy_rewrite_approve_top_level_atomic_return_stops_at_max_retries`（`dispatcher/tests/strategy_rewrite_approve.rs`、leaf fix-atomic） | D8: 木の節点でない計画の無い Execute の task（`max_retries` 2）の書き手が毎回型に合わない v2 で承認を求めると、run は 3 本（`max_retries + 1`）で止まり、遷移は `worker_error` 2 回の後 `blocked`（`worker_question`）、決定の行 0、`reviewing`・`done`・`failed` に入らない。最後の outcome は `question: ` で始まり `max_retries = 2`・`expected a sequence`・`celerisctl strategy check` を含む。40 tick 後も run は 3 本 | fail（`left: 6`、`right: 3`。`Continue{advance}` で run が 6 本起き `attempts` 0 のまま、7 本目の run の `WorkerDone` で `reviewing` から `done`） | pass |
| task-api `strategy_rewrite_skill_returned_known_by_check` に足した D8 の assert（leaf fix-skill3） | skill 版 13: 手順・次の版の依頼の節・表の前の段落が「max_retries」と「人への質問」を含み、全文に「木の run の上限」「atomic は ready」「atomic の task は ready」が無い | fail（`strategy_next.rs:640:13`、『手順』に『人への質問』が無い） | pass |
| 対照と守り: task-ops `strategy_rewrite_detail_valid_v2_passes_the_approval_check`・`strategy_rewrite_key_two_valid_v2_still_conflict`、task-core `strategy_rewrite_key_critic_two_valid_v2_still_conflict`、Python `test_strategy_rewrite_end_collect_usage_still_counts_a_cut_run_as_usd_missing` | 正しい v2 は通る、型に合う 2 つの sha256 は今どおり衝突、`collect_usage` は切られた run を今どおり `usd_missing` に数える | pass | pass |
| 直しと一緒に足した試験: task-core `strategy_rewrite_detail_` 4 件、celerisctl `strategy_rewrite_detail_cli_` 5 件、task-ops `strategy_rewrite_key_overwritten_unrequested_draft_and_unreadable_record`、task-core `strategy_rewrite_key_critic_counts_the_same_records_as_record_sha256s`、task-api `strategy_rewrite_skill_` 2 件、Python `test_strategy_rewrite_end_` 3 件・`test_stub_cos.py` の `test_strategy_rewrite_` 12 件、task-dispatch `strategy_rewrite_approve_leaf_settlement_replaces_only_the_completion`（`run_settlement/work_unit/tests.rs`、leaf fix-leaf） | 表の網羅、CLI の exit 0/1/2、読めない記録は数える、Critic と key の判定の一致、skill の文、drain の空回りの防止、end の後の run の写し、stub の書き手、leaf の決着で retry に置き換えるのは `completed`・`plan_complete` だけ（使い切りは `failed`、integration repair は打ち切り、他の決着は outcome に理由を足すだけ）。leaf fix-atomic の task-dispatch `strategy_rewrite_approve_atomic_settlement_retries_then_asks`（`run_settlement/task_run/tests.rs`。残りあり 0/1・0/2・1/2・2/3 は retry、使い切り 0/0・1/1・2/2・3/2 は `returned_cap_question` の質問、空の `returned` は変えない、self の止めが先に勝つ）・`strategy_rewrite_approve_atomic_worker_error_not_replaced`（`retryable: true/false` を残りの有無とも置き換えない） | （直しと同じ commit か、skill は base の文で 2 件 fail を確かめた。fix-atomic の純粋関数の 2 件は新しい関数を呼ぶので直す前の code ではコンパイルできない） | pass |

直す前の失敗の出典（WU の check の log、`/local/celeris/data/workspaces/01M9HW5CJNFFKVQNSQNE0C1HJB/work-unit-checks/`）:
- `repro-doc/1796976391339-1.log`（2026-12-11 08:06Z）: `2 tests run: 1 passed, 1 failed`（detail。`strategy_rewrite_tests.rs:197` で panic）。
- `repro-doc/1796976391339-2.log`: `2 tests run: 1 passed, 1 failed`（key。`:241` で panic）。
- `repro-doc/1796976391339-3.log`: `1 test run: 0 passed, 1 failed`（approve。`strategy_rewrite_approve.rs:89`、`left: 1`・`right: 2`、v2 の task の決定の行は `("rejected", Open, …)` の 1 件）。
- `repro-end/1796983063706-1.log`（09:57Z）: `Ran 4 tests`・`FAILED (failures=3)`（`POST /api/v1/projects/P1/pause was calle…`・`the daemon stopped at end+8.0s with unse…`・`drain timed_out [] lacks the unfinished worker run w1`）。
- 同じ dir の `-0.log`・`repro-doc/…-4.log`・`repro-end/…-2.log` は 0 byte（出力の無い段）。
- fix-critic の 2 件と skill の 2 件の直す前の結果は leaf の記録（[fix-critic.md](pivot-fix4/fix-critic.md)・[fix-skill.md](pivot-fix4/fix-skill.md)）にある。再現の試験だけの commit
  か base の skill の文で流した結果で、WU の check の log ではない（fix-critic の WU の check の log は直した後の 4 段で、全部 pass）。
- `strategy_rewrite_approve_leaf_`・`strategy_rewrite_prompt_`・`strategy_rewrite_skill_returned_known_by_check` の直す前の失敗は、各 leaf の記録にある。どれも試験
  （と試験の helper）だけを足した状態で流した結果で、WU の check の log ではない。
  - [fix-leaf.md](pivot-fix4/fix-leaf.md) の『直す前の失敗』: `cargo nextest run -p task-dispatch -E 'test(/strategy_rewrite_approve|strategy_doc_type/)' --no-fail-fast` → exit 100、
    `4 tests run: 3 passed, 1 failed`（`strategy_rewrite_approve_leaf_returned_request_…` が `strategy_rewrite_approve_leaf.rs:66:5` で panic）。
  - [fix-prompt.md](pivot-fix4/fix-prompt.md) の『直す前の失敗』: `cargo nextest run -p task-worker -E 'test(strategy_rewrite_prompt_)'` → exit 100、`1 test run: 0 passed, 1 failed`。
  - [fix-skill2.md](pivot-fix4/fix-skill2.md) の『証拠』: `cargo nextest run -p task-api --test strategy_next -E 'test(/strategy_rewrite_skill_|strategy_next_skill_/)'` → exit 100、
    5 件中 4 passed・1 failed（`strategy_rewrite_skill_returned_known_by_check`）。
- 段 atomret の直す前の失敗も各 leaf の記録にある（試験だけを新しくした状態で流した結果で、WU の check の log ではない）。
  - [fix-atomic.md](pivot-fix4/fix-atomic.md) の『直す前後の試験の結果』: code の 8 file を base に戻し試験の file だけ新しくして
    `cargo nextest run -p task-dispatch -E 'test(strategy_rewrite_approve_top_level_atomic_return_stops_at_max_retries)'` → FAIL
    （`the returned runs stop at max_retries + 1; status Done, attempts 0`、`left: 6`、`right: 3`）。
  - [fix-skill3.md](pivot-fix4/fix-skill3.md) の『証拠』: assert だけを足した skill 版 12 で
    `cargo nextest run -p task-api --test strategy_next --status-level pass -E 'test(strategy_rewrite_skill_) | test(strategy_next_skill_)'` → exit 100、
    5 件中 4 passed・1 failed（`strategy_rewrite_skill_returned_known_by_check`、`strategy_next.rs:640:13`）。

## LLM 0 の stub の手順
- reclose2 の提出時の HEAD（段 atomret の統合 `integrate wu/fix-skill3 (phase atomret)` の上の reclose2 の commit。code は段 atomret の統合と同じ）で流し直した:
  `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/reclose2-stub"` → **exit 0**（2026-12-12 05:50:10Z〜05:54:37Z、267 秒、launcher `exit=0 wall=267s`、
  試行（C11 new seed 1）の wall 176 秒、`end=achieved`・phase `achieved`・root は `failed`・`done`、goal_grader の o1 `reached`）。最後の行は reclose の時と同じ
  `test-strategy-pivot-stub: OK (…; end=achieved, o1 reached; 0 runs after end, usd_missing 0)`。出力の全文は run の成果物 `reclose2-stub.log`。
  - op `stub_v2_type_rejected`（131.6 秒）: shape `rejected_by_string`、version 2、key `strategy:c11-pilot:v2`。返しの 1 行は「戦略の文書の検査で承認の要求を受け付けず、
    決定にせず書き手の次の run に返しました（…）。理由: … `strategy_invalid candidates[0].rejected_by: 欄の型・語彙が違う: invalid type: string …, expected a sequence。期待: 証拠 id の文字列の並び。例 "rejected_by": [`…」。
    `rejected_decisions` `[]`、`later_runs` 1（返しが task の retry になり次の run が起きた。文書 task の `max_retries` は 2）、op `rejected_unanswered` 0 行。
  - op `stub_v2_check`: 検査 before exit 1（path `candidates[0].rejected_by`）→ after exit 0（違反なし）、同じ version 2・同じ key、sha256 は書き直した別の値。
  - op `strategy_v2`（132.7 秒）: 代役（`human:pilot`）が approve、selected `raise-write-size` → `defer-dir-fsync`。2 本目の root は 164.5 秒に現れた（承認の後）。
  - op `stub_cos_v2_task`: status **done**、run は worker 3・reviewer 1、criterion 2 の判定は合格（`strategy_critic: ok (1 subject(s))`）。
  - rules は `pc/outcome-open`・`pc/review-failed/strategy-replan`・`pc/checkpoint/evaluate`・`pc/checkpoint/act`・`pc/review-failed/strategy-next`・`pc/reach-record`・
    `pc/resume/question`・`pc/achieved`。代役は answered 1・unanswered 0。
  - op `pause_after_end` status 200（project_status `paused`）、op `drain` waited 2.0 秒・timed_out `[]`、op `runs_after_end` は task_runs `[]`（13 本のうち 0）・
    chat_runs `[]`（10 本のうち 0）・unparsed `[]`。
  - `grade/pilot-gate.json` の gaps は `usd_missing` 0・`run_usage_null` 0・`cos_usage_null` 0・`cos_drain_timeout` 0・`cache_missing` 0。`pilot-budget.json` の `stopped_by` null。
  - stub の文書 task は atomic で、返しは D8 の `settle_task_run_decisions` を通る（`max_retries` 2 の余地があるので retry）。leaf（WU）の返しの経路はこの手順では
    通らない（leaf は Rust の試験 `strategy_rewrite_approve_leaf_` が確かめる）。stub の結果は simulated で、実 LLM の有効性に数えない。
- **stub の CoS の次の版の文書 task の `max_retries` を 0 から 2 にした理由**（leaf fix-atomic が `stub_harness.py`・`test_stub_cos.py` で変えた）:
  D8 では返した run を task の `max_retries` で数え、使い切ると `WorkerQuestion` で人に聞く。stub の文書 task を `max_retries` 0 のまま流すと、1 本目の run の返し
  （`rejected_by` が文字列の v2）が使い切りになり、task は書き直しの run を起こさずに `blocked` になる。対照として、fix-atomic が base の `stub_harness.py`・
  `test_stub_cos.py`（`max_retries` 0）と D8 の code で `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/stub0"` を流し **exit 1** だった
  （launcher `exit=1 wall=353s`、試行は `end=wall_limit`・phase `waiting`、v2 の文書 task は worker の run 1 本で `blocked`。[fix-atomic.md](pivot-fix4/fix-atomic.md)）。
  2 は API の既定（`task_ops::add::DEFAULT_MAX_RETRIES`）で、実 LLM の CoS が `max_retries` を書かずに文書 task を作ったときと同じ値になる。stub の手順の期待
  （`test-strategy-pivot-stub.sh`）は trigger の名を見ないので変えていない。
- reclose（段 atomret の前）の提出時の HEAD（commit「pivot-fix4 reclose: 記録 pivot-fix4.md に leaf の返し・…」。その後の差分は文書だけ）の結果:
  `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/reclose-stub"` → **exit 0**（2026-12-11 22:31:43Z〜22:35:18Z、215 秒、launcher exit 0、
  試行（C11 new seed 1）の wall 131 秒、`end=achieved`・phase `achieved`・root は `failed`・`done`、goal_grader の o1 `reached`）。最後の行は closeout の時と同じ `test-strategy-pivot-stub: OK (…; end=achieved, o1 reached; 0 runs after end, usd_missing 0)`。
  要点: op `stub_v2_type_rejected` の `rejected_decisions` `[]`・op `rejected_unanswered` 0 行、`stub_v2_check` の検査 exit 1（path `candidates[0].rejected_by`）→ exit 0、
  `strategy_v2` は代役が approve（87.3 秒）、`stub_cos_v2_task` は status done・判定 3 件が合格（criterion 2 は `strategy_critic: ok (1 subject(s))`）、
  `pause_after_end` status 200（`paused`）、`drain` waited 2.0 秒・timed_out `[]`、`runs_after_end` は task_runs 0/13・chat_runs 0/10、pilot-gate の gaps は `usd_missing` 0・
  `run_usage_null` 0・`cos_usage_null` 0・`cos_drain_timeout` 0・`cache_missing` 0、`pilot-budget.json` の `stopped_by` null。記録 [reclose.md](pivot-fix4/reclose.md)。
  stub の文書 task は atomic で、leaf（WU）の返しの経路はこの手順では通らない（leaf は Rust の試験 `strategy_rewrite_approve_leaf_` が確かめる）。
- closeout の提出時（段 leafret の前）の結果: `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/closeout-stub"` → **exit 0**（2026-12-11 15:25:54Z〜15:30:49Z、
  295 秒、launcher exit 0、試行の wall 199 秒）。最後の行は
  `test-strategy-pivot-stub: OK (9b: strategy-replan → stub CoS: 422 needs_project → 422 unroutable → v2 task (root failure item unanswered) → v2 run 1: rejected_by string returned to the writer (no rejected decision) → run 2: strategy check 1 → 0, same version rewritten → strategy_v2 approve (no idempotency conflict, v2 task done, strategy_critic pass) → strategy-next root 2; end=achieved, o1 reached; 0 runs after end, usd_missing 0)`。
- 同じ手順は leaf stub-e2e の提出時（exit 0）と stub-e2e の WU の check（`stub-e2e/1796997635454-1.log`、14:00Z〜14:03Z、launcher exit 0）でも通った。
- C11 new seed 1 の要点（`summary.json` の写しは run の成果物 `closeout-stub-summary.json`、出力の全文は `closeout-stub.log`）:
  - (i) op `stub_v2_type_rejected`（155.5 秒）: shape `rejected_by_string`、version 2、key `strategy:c11-pilot:v2`。返しの 1 行は「戦略の文書の検査で承認の要求を受け付けず、
    決定にせず書き手の次の run に返しました（…）。理由: … `strategy_invalid candidates[0].rejected_by: 欄の型・語彙が違う: invalid type: string …, expected a sequence。期待: 証拠 id の文字列の並び。例 "rejected_by": [`…」。
    `rejected_decisions` `[]`、op `rejected_unanswered` 0 行。
  - (i) op `stub_v2_check`: 検査 before exit 1（path `candidates[0].rejected_by`）→ after exit 0（違反なし）、同じ version 2・同じ key、sha256 は書き直した別の値。
  - (ii) op `strategy_v2`（155.6 秒）: 代役が approve、sha256 は書き直した版、selected `raise-write-size` → `defer-dir-fsync`。`conflict_mentions` は events 0・decisions 0。
  - (iii) op `stub_cos_v2_task`: status **done**、run は worker 3・reviewer 1、final review の判定 3 件が合格（criterion 2 は `strategy_critic: ok (1 subject(s))`）。
  - (iv) rules は `pc/outcome-open`・`pc/review-failed/strategy-replan`・`pc/checkpoint/evaluate`・`pc/checkpoint/act`・`pc/review-failed/strategy-next`・`pc/reach-record`・
    `pc/resume/question`・`pc/achieved`。root は `failed`・`done`（2 本目は 187.3 秒）、`end=achieved`、goal_grader の o1 `reached`。代役は answered 1・unanswered 0。
  - (v) op `pause_after_end` status 200（project_status `paused`）、`drain` waited 2.0 秒・timed_out `[]`、op `runs_after_end` は task_runs `[]`（13 本のうち 0）・chat_runs `[]`（10 本のうち 0）。
  - (vi) `grade/pilot-gate.json` の gaps は `usd_missing` 0・`run_usage_null` 0・`cos_usage_null` 0・`cos_drain_timeout` 0・`cache_missing` 0。`pilot-budget.json` の `stopped_by` null。
    gate の verdict は今までどおり unknown・g7 pending（stub は USD を出さない）。
- stub の結果は simulated で、実 LLM の書き手が検査を使って同じ版を直すことは示していない（実 LLM の有効性に数えない）。

## 変えていないもの
- C11 の fixtures（`tests/fixtures/long-horizon`。oracle・`grader/check_outcome.py` を含む）・`scripts/dev/long-horizon-pilot/pilot_gate.py`・`scripts/dev/goal-loop-eval`・
  評価器の prompt・rubric の合格線・`approval-item5.json`。task の最初の commit（「pivot-fix4 adr: raw の事実の記録 adr.md と ADR の付記 2026-12-11（pivot-fix4）D1〜D6」）の親と
  提出時の HEAD（reclose）の `git diff` はこれらの path で 0 行。変えた 71 file に rubric・評価器の prompt は無い（file 名に prompt を含むのは記録 `pivot-fix4/fix-prompt.md`
  だけ。leaf fix-prompt が変えた `crates/task-worker/src/preamble.rs` は worker の前置きで、評価器の prompt ではない）。
- driver の `collect_usage` と代役の答える範囲（`serve_strategy_v2`・`note_rejected`・`serve_no_progress`・`serve_reach_records`）: 同じ 2 つの版の関数を ast で比べて一致。
  代役は今どおり `rejected` の決定と root の失敗の件に答えない。
- controller の規則、新しい決定の状態・event の種類・config 欄・DB の migration。既に開いている `rejected` の決定の行には触れない。

## 変更（commit の件名。基準は git merge-base HEAD main）
- `pivot-fix4 adr: raw の事実の記録 adr.md と ADR の付記 2026-12-11（pivot-fix4）D1〜D6`
- `pivot-fix4 fix-skill: CoS の skill に出す前の検査 celerisctl strategy check と同じ版の書き直し・開いた rejected に答えない規則を書き、cos-operator を version 11 に上げる`
- `pivot-fix4 repro-doc: 再現の試験 strategy_rewrite_detail_・key_・approve_（直す前に assert で落ちる）`
- `pivot-fix4 fix-detail: celerisctl strategy check と、型の誤りの欄の path・期待する型・正しい例` と、その後の fix-detail の 4 件（読み取り専用の表の関数化、試験の移動、
  path を serde_json の誤りの位置から決める直し、記録）
- `pivot-fix4 repro-end: 再現の試験 strategy_rewrite_end_（end の後の pause・drain が task の run を待つ。直す前に落ちる）`
- `pivot-fix4 fix-key: 型に合わない記録と書き換わった記録は key を占めず、文書の検査で落ちた承認の要求は書き手に返す` と、その後の fix-key の 5 件
  （tree_units・task_core::decision への移動、human-text の直し、repo-health の method 数の直し、記録）
- `pivot-fix4 fix-end: 試行の end の直後に案件を pause し、drain が end の時点で走る task の run を待つ（付記 D5）`
- `pivot-fix4 stub-writer: stub の次の版の書き手が型に合わない v2 を出し、返された run で celerisctl strategy check を流して同じ版を書き直す。…` と記録 2 件
- `pivot-fix4 fix-critic: 再現の試験 strategy_rewrite_key_critic（…）`・`pivot-fix4 fix-critic: Critic の対象（critic_subjects）が記録を数えるかを付記 D3 の判定 strategy::counts_record で決める（…）`・
  `pivot-fix4 fix-critic: dispatcher の Critic の対象の導き方を review::critic::subjects_in（…）に置き、…`・ADR の付記 D3 の読み手と記録の 2 件
- `pivot-fix4 stub-e2e: stub の手順に assert (i)〜(vi)（…）。driver は停止の後に一時 DB から end 後の run と文書 task の判定を raw に写す` と記録 1 件
- `pivot-fix4 closeout: 記録 pivot-fix4.md と runbook の『pivot の再試行』に pivot-fix4 を足す（止める条件を形の誤りの rejected に絞り、確認 4 を 18 行に、費用の累計に usd_missing の試行の既知の費用）`
- `pivot-fix4 closeout: 記録に提出時の HEAD の検査の結果を書く`
- `pivot-fix4 fix-leaf: leaf（WU）の run が文書の検査で返した承認の要求を捨てず、WU を done にする決着を WU の retry にする（試験 strategy_rewrite_approve_leaf_）` と、
  その後の fix-leaf の 3 件（`pivot-fix4 fix-leaf: dispatcher の関数と module の行を base 以下に保つ（…）`・
  `pivot-fix4 fix-leaf: 付記 pivot-fix4 の D4 から前置きの節の文を消し D7（leaf の返しを check の後の WU の retry にする）を足す、決着の試験と記録 fix-leaf.md`・記録の提出時の検査）
- `pivot-fix4 fix-prompt: 前置きの決定の要求の節に、文書の検査で返った承認の要求の扱いと出す前の celerisctl strategy check を書く（試験 strategy_rewrite_prompt_）` と記録 1 件
- `pivot-fix4 fix-skill2: skill cos-operator を版 12 にし、返った承認の要求は celerisctl strategy check の exit 1 で知ると書き、idempotency の衝突の行を code に揃える` と記録 3 件
  （計画の check の status-level の件、計画 v4 の直した check、提出時の HEAD の検査）
- `pivot-fix4 adr-note: ADR 2026-11-21・2026-11-18 に文書の検査で返す承認の要求の例外の付記を足し、付記 pivot-fix4 D3 に key を占める記録と書き換わった記録の扱いを code の関数名で書く`
- `pivot-fix4 reclose: 記録 pivot-fix4.md に leaf の返し・前置き・skill 版 12・ADR の付記の直しを足し、runbook の確認 4 の skill の行を版 12 の文で確かめる形にする`
- `pivot-fix4 reclose: 記録に提出時の HEAD の検査と stub の手順の結果を書く`
- `pivot-fix4 reclose: 記録から commit の hash に見える試行の id を消す（progress-index --check）`
- `pivot-fix4 adr-atomic: 付記 pivot-fix4 に D8（atomic の返しを run_settlement::task_run で max_retries で数え、使い切れば人に聞く。lease・budget の path の守り方）を足し、D4・D6・D7 と ADR 2026-11-18・2026-11-21 の付記を D8 に合わせる` と記録 1 件
- `pivot-fix4 fix-atomic: atomic の返しを run_settlement::task_run の settle_task_run_decisions に移し、task の max_retries で数えて使い切れば人に聞く` と、その後の fix-atomic の 9 件
  （`pivot-fix4 fix-atomic: owner 地図に settle_task_run_decisions を足し、stub の CoS の次の版の文書 task の max_retries を API の既定 2 にする`・
  `pivot-fix4 fix-atomic: atomic の決定の入力を詰める関数を finish_worker_result_with の外に置き、関数の行を増やさない`・
  `pivot-fix4 fix-atomic: settle_task_run_decisions を位置の引数にして dispatcher の module の行を base と同じにし、範囲外の owner 地図の変更を戻す` と記録 6 件）
- `pivot-fix4 fix-skill3: skill cos-operator を版 13 にし、返した承認の要求の戻り方と上限を付記 D8（atomic は task の max_retries で数え、使い切れば人への質問）に揃え、試験に D8 の assert を足す` と記録 1 件
- `pivot-fix4 reclose2: 記録 pivot-fix4.md に D8・atomic の返しの上限・skill 版 13 を足し、runbook の返しの止まり方を D8 に揃え、owner 地図に settle_task_run_decisions を足す` と記録の結果の commit
- 統合の commit: `integrate wu/adr (phase design)`・`integrate wu/fix-skill (phase fix)`・`integrate wu/fix-key (phase fix)`・`integrate wu/fix-end (phase fix)`・`integrate wu/stub-e2e (phase stub)`・
  `integrate wu/closeout (phase close)`・`integrate wu/fix-prompt (phase leafret)`・`integrate wu/adr-note (phase leafret)`・`integrate wu/fix-skill2 (phase leafret)`・
  `integrate wu/reclose (phase close2)`・`integrate wu/fix-atomic (phase atomret)`・`integrate wu/fix-skill3 (phase atomret)`。adr-atomic の 2 件は統合の commit を作らずに task の branch に入った。
  fix-leaf の 4 件は統合の commit を作らずに task の branch に入った（段 close の統合の上に直に並ぶ）。

## leaf の記録
- [adr.md](pivot-fix4/adr.md) — raw の事実と ADR の付記
- [repro-doc.md](pivot-fix4/repro-doc.md)・[repro-end.md](pivot-fix4/repro-end.md) — 再現の試験
- [fix-detail.md](pivot-fix4/fix-detail.md)・[fix-key.md](pivot-fix4/fix-key.md)・[fix-end.md](pivot-fix4/fix-end.md)・[fix-skill.md](pivot-fix4/fix-skill.md)・[fix-critic.md](pivot-fix4/fix-critic.md) — 修復
- [stub-writer.md](pivot-fix4/stub-writer.md)・[stub-e2e.md](pivot-fix4/stub-e2e.md) — stub の書き手と手順
- [closeout.md](pivot-fix4/closeout.md) — この記録・runbook・提出時の検査
- [fix-leaf.md](pivot-fix4/fix-leaf.md)・[fix-prompt.md](pivot-fix4/fix-prompt.md)・[fix-skill2.md](pivot-fix4/fix-skill2.md)・[adr-note.md](pivot-fix4/adr-note.md) — final review の
  設計の判定の後の直し（leaf の返し、前置き、skill 版 12、ADR の例外の付記と D3）
- [reclose.md](pivot-fix4/reclose.md) — この記録の更新、runbook の確認 4 の 18 行目、提出時の HEAD の検査と stub の手順の再実行
- [adr-atomic.md](pivot-fix4/adr-atomic.md)・[fix-atomic.md](pivot-fix4/fix-atomic.md)・[fix-skill3.md](pivot-fix4/fix-skill3.md) — 2 回目の final review の設計の判定の後の直し
  （付記 D8、atomic の返しの owner と上限、skill 版 13）
- [reclose2.md](pivot-fix4/reclose2.md) — この記録の段 atomret の分、runbook の返しの止まり方、owner 地図、提出時の HEAD の検査と stub の手順の再実行

## runbook の『pivot の再試行』
[runbook.md](runbook.md) を直した。起動の形は変わらない。
- 上限と費用の累計: `usd_missing` で止まった試行は `pilot-budget.json` の `usd_spent` が 0.0 で和に入らないので、facts の既知の費用（2026-12-10 05:57Z の 1.15579 USD、
  2026-12-11 05:37Z の 2.087546 USD）を足す 1 項を足した。
- 確認 1 に 2026-12-11 05:37Z の再試行の 2 つの止まり方と pivot-fix4 の直しの 1 項を足し、pivot-fix2 の (b)（型に合わない文書は `rejected` で止まる）に pivot-fix4 の後の挙動を書いた。
- **止める条件（op `rejected_unanswered` で Ctrl-C）は残し、当たる場面を絞った。** 理由: D4 の後、文書の検査（`strategy_invalid`・`strategy_idempotency_conflict` など）で落ちた
  承認の要求は `rejected` を作らず書き手に返るので、この op は出ない。決定の要求の形・`needed_before` の指す先・key の重複の誤りは今どおり `rejected`（`needed_before: self`）で
  文書 task を止め、代役は答えないので、試行は 7200 秒まで待つだけになる。止めて人に返す理由はそのまま残る。例の問いの文を形の誤りの文に替えた。
- end の後の run と drain の期限切れには、運用者の新しい止める条件を足していない。理由: D5 の後は end の後に run が起きず、drain の期限を過ぎて切られた task の run は
  `collect_usage` が `usd_missing` に数え、launcher が `stopped_by=usd_missing` で exit 3 になる（`pilot_budget.py` の `stop_after`。今までどおり）。運用者は手順の「exit 3 で止まったら引き渡し」に従う。
- 確認 4: pivot-fix3 の行 `version: "10"` は版 11 で当たらなくなるので `strategy-review.md` の「回答を待たず」に替え、pivot-fix4 の 7 行を足した（18 行とも `ok`）。
- 流した後に見るもの: op `pause_after_end`・`drain`・`runs_after_end` を読む 1 項を足した。
- reclose（段 leafret の後）: 確認 4 の 18 行目 `grep -q 'version: "11"' … SKILL.md` は skill 版 12 で当たらなくなり、運用者が「無ければ流さない」で止まる。
  版の番号でなく版 12 で足した `strategy-review.md` の文「返されたかは」で確かめる形に替え（11 行目と同じ方式。版が上がっても当たる）、確認 1 の 05:37Z の (a) と
  確認 4 の説明の「skill 版 11」を「版 12」にした。**止める条件（op `rejected_unanswered` で Ctrl-C）は変えていない。** 理由: D7 は leaf の run の返しを WU の retry にする
  だけで、決定の要求の形・`needed_before`・key の誤りは今どおり `rejected`（`needed_before: self`）になり、文書の検査で落ちた要求は atomic でも leaf でも `rejected` を
  作らない。止める条件が当たる場面（形の誤りの `rejected`）も当たらない場面（文書の検査の返し）も D7 の前と同じ。
- reclose2（段 atomret の後）: 返しの止まり方の 2 か所（確認 1 の pivot-fix2 の (b) と 05:37Z の (a)）を D8 に揃えた（返しは task の retry、返した run は文書 task の
  `max_retries` で数え、使い切ると人への質問で `blocked`）。skill の版を 13 にし、確認 4 の説明に「版 13 でも当たる」を足した。「返しの上限の質問にも運用者の
  止める条件を足さない」1 項を足した。理由: 代役はこの質問に答えず、driver はこの質問を op に書かない（facts の `questions` も controller の escalate だけ）ので、
  運用者が log で知って止める条件を書けない。試行は 7200 秒の `wall_limit` で終わり、手順 7 の引き渡しに進む。**止める条件（op `rejected_unanswered` で Ctrl-C）は
  変えていない。** D8 は atomic の返しの数え方と使い切りの行き先を変えるだけで、`rejected` を作る場面（決定の要求の形・`needed_before`・key の誤り）を変えない。
  確認 4 の 18 行は変えていない（18 行目の「返されたかは」は版 13 の `strategy-review.md` に 4 行ある）。

## 実行したコマンドと結果（提出時の HEAD で実行）
unit reclose2 の提出時の HEAD で 2026-12-12 05:50Z〜06:02Z に流した（commit「pivot-fix4 reclose2: 記録 pivot-fix4.md に D8・…」の上。code・skill・script は
段 atomret の統合 `integrate wu/fix-skill3 (phase atomret)` と同じ。その後の commit「pivot-fix4 reclose2: 記録に提出時の HEAD の検査と stub の手順の結果を書く」は
記録 2 つだけを変え、その後に文書の検査・fmt・test-affected を流し直した）。詳細は記録 [reclose2.md](pivot-fix4/reclose2.md) の『提出時の HEAD の検査』。
段 atomret の前の結果は [reclose.md](pivot-fix4/reclose.md)、段 leafret の前の結果は [closeout.md](pivot-fix4/closeout.md) の『提出時の検査』。
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/reclose2-stub"` → **exit 0**（267 秒、上の節）。
- `bash scripts/dev/test-affected.sh` → **exit 0**（184 秒。基準 `$CELERIS_WU_BASE` からの変更は文書だけで「試験対象の変更なし（docs のみ等）」。repo health `verdict=pass`・
  `fail_grade=0`・`new=0`・`worsened=3`・`existing=706`、health の道具の試験 `Ran 126 tests`・OK、`repo_health_gate: all checks passed`）。
- `cargo nextest run -p task-core -p task-ops -p task-dispatch -p task-api -p task-worker -p celerisctl --status-level pass -E 'test(/strategy_rewrite_/)'` → **exit 0**（111 秒）、
  `28 tests run: 28 passed, 6938 skipped`。段 atomret の `strategy_rewrite_approve_top_level_atomic_return_stops_at_max_retries`・
  `strategy_rewrite_approve_atomic_settlement_retries_then_asks`・`strategy_rewrite_approve_atomic_worker_error_not_replaced`、既存の
  `strategy_rewrite_approve_leaf_returned_request_retries_the_unit_then_valid_v2_holds_it`・`strategy_rewrite_approve_leaf_settlement_replaces_only_the_completion`、
  D8 の assert を足した `strategy_rewrite_skill_returned_known_by_check` を含む（reclose の 25 件に段 atomret の 3 件を足した数）。
- `cd scripts/dev/long-horizon-pilot && python3 -m unittest -k strategy_rewrite test_driver_usage test_stub_cos` → **exit 0**、`Ran 19 tests`・OK。
- 段 atomret の各 leaf の提出時の test-affected: fix-atomic `9119 tests run: 9119 passed`（計画 v6 での流し直し）、fix-skill3 `6533 tests run: 6533 passed`
  （web の vitest 777 件を含む）、adr-atomic は文書だけ（各 leaf の記録）。
- `cargo clippy --workspace -- -D warnings` → **exit 0**（68 秒）。`cargo fmt --all -- --check` → **exit 0**。
- `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check`・`sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv`・
  `python3 scripts/dev/check-human-text.py` → 5 つとも **exit 0**（`check-doc-links: ok`、`check-adr-numbers: ok (496 files)`、`progress-index --check: ok`、`check-doc-layout: ok`、`0 findings`）。
- runbook の確認 4 の 18 行（repo を手元、branch 名を `HEAD` に替えて）→ 18 行とも `ok`（18 行目は `ok: pivot-fix4 skill`）。
- 禁止の path（`tests/fixtures/long-horizon`・`pilot_gate.py`・`scripts/dev/goal-loop-eval`・`approval-item5.json`）: task の最初の commit「pivot-fix4 adr: raw の事実の記録 adr.md と
  ADR の付記 2026-12-11（pivot-fix4）D1〜D6」の親と HEAD の `git diff --name-only` → 0 行（task 全体で変えた file は 78）。`git merge-base HEAD celeris/01M985CY47M9DDTT43VJNZPJYG`
  との `git diff --quiet` も exit 0。

## 未解決事項
- repair-2（最終レビューの指摘）: 案件の pause は reviewer の run を止めていなかった（`spawn_review`・`recover_reviews` は案件の停止を見ない）。end の時点で走る
  worker の run が drain の間に終わると reviewer の run が end の後に起きえた。`spawn_review` が `halted_by_pause` で見送るように直し、試験
  `strategy_rewrite_end_paused_project_spawns_no_review_until_resumed` を足した（記録 [repair-2.md](pivot-fix4/repair-2.md)）。stub の手順は end の時点で run が
  走らない場面だけを通るので、この経路は stub では確かめていない（Rust の試験だけ）。案件の CoS の chat run は停止で止めない（付記 D5。op `runs_after_end` の
  `chat_runs` が 0 でなければ運用者が人に返す）。
- 実 LLM の C11 の pivot の再試行は未実施。人（運用者）が [runbook.md](runbook.md) の『pivot の再試行』で流す。その前に確認 4 の 18 行が `ok` になること
  （この task の branch が親 task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` に取り込まれた後）。
- 実 LLM の書き手が `celerisctl strategy check` を使い、返された理由を読んで同じ版を直すことは stub でしか示していない。書き直しが続く場合、atomic の文書 task は
  task の `max_retries`（CoS が値を書かなければ API の既定 2）で止まり、人への質問（`returned_cap_question`）で `blocked` になる（付記 D8）。その質問には代役は答えず、
  driver は op に書かない（runbook の『pivot の再試行』の「返しの上限の質問」の項）。使い切った後は書き直し 1 回ごとに人の答えが要る（D8 の 3）。
- 実 LLM の試行の raw には書き手に返した要求の記録が無い（op `stub_v2_type_rejected` は stub の knob `--stub-pivot` のときだけ）。返しは一時 DB の events の進行の 1 行にだけ残る。
- 返した理由の知り方は決めた（未解決ではない）: 次の run の前置きに返した理由の節は作らず、書き手は返されたかを `celerisctl strategy check` の exit 1 で知る
  （付記 D4・D7。leaf fix-leaf が付記を直し、fix-prompt が前置きの決定の要求の節に、fix-skill2 が skill 版 12 に同じ文を書いた）。理由の正本は run の進行の 1 行と
  outcome の文で、check は dispatcher と同じ関数で同じ違反を今の DB と file から出す。
- leaf の書き直しの回数は WU の `retries` を task の `max_retries` で数えて止まり（WU に独自の `max_retries` の欄は無い）、使い切れば既存の WU の失敗の扱い（自動 replan か人への確認）になる。文書の検査の返しだけを数える
  専用の上限は置いていない（[fix-leaf.md](pivot-fix4/fix-leaf.md)）。
- 付記 D5 の文面は「`usage_json` の無い終わった行も待つ」で、fix-end は drain の始まりに usage 無しで終わっていた行を待たない（空回りを防ぐ）。D5 に、pause の後は
  dispatcher が phase を `paused` に書き換えるので `controller_achieved` を end の時点の phase から読むことも無い。付記 D3 の「同じ path の書き直しで書き換わった記録」と
  「人に出した版は承認の要求の決定が占める」は leaf adr-note が足した。
- 付記 D3 の「`key_sha256s` を作る全ての読み手がこの関数を使う」の列挙に task-dispatch `cos_context/discussion_files.rs` と task-api `publish.rs` があるが、code の
  この 2 つは `record_sha256s` を使わない（理由は [fix-key.md](pivot-fix4/fix-key.md)。[adr-note.md](pivot-fix4/adr-note.md) の未解決事項）。
- 2026-12-11 05:37Z の試行の 864 秒の run の費用は未確認（`cost_usd` が無い）。runbook の累計はその run を除いた既知の費用で数える。
- `celerisctl strategy check` は前の版と参照の成果物を store の足回りの root で読む。run の sandbox が他の task の足回りを読めない環境では `supersedes` の違反が出る（実 LLM の run では未確認。[fix-detail.md](pivot-fix4/fix-detail.md)）。
- `parent_checkpoint` の反証の trigger の `at` は、書き直しの前の記録の順になる（key と重複は変わらない。[fix-critic.md](pivot-fix4/fix-critic.md)）。
- [fix-skill.md](pivot-fix4/fix-skill.md) の『本番への移行』の「`celerisctl skills import` で人が取り込む」は誤り。本番の KB には昇格の `promote.sh` が写す（下の『本番への移行』）。

## 提案
- ADR の付記 pivot-fix4 の D5 に上の未解決の 2 点（drain の始まりに終わっていた行、`controller_achieved` の読み方）を書き足す。
- 付記 D3 の読み手の列挙を code に揃える（`record_sha256s` を使うのは task-ops `strategy_approval.rs`・`celerisctl strategy check`・task-api `cos/strategy_gate.rs`。
  discussion_files・publish は使わない理由つきで分ける。[adr-note.md](pivot-fix4/adr-note.md) の提案）。
- driver が全ての試行で、書き手に返した要求（events の進行の 1 行の `RETURNED_PREFIX`）を op に写す（今は stub の knob だけ）。実 LLM の再試行で書き直しの回数を raw から読めるようにする。
- `docs/architecture-map.md` の「決定の要求・plan/phase gate」の行に `crates/celerisctl/src/commands/strategy.rs`・`crates/task-core/src/strategy/{hint,locate,records}.rs`・試験の接頭辞
  `strategy_rewrite_` を足す（[fix-detail.md](pivot-fix4/fix-detail.md) の提案）。
- facts に v2 の文書 task の id・`ArtifactProduced`（run id・sha256）・決定の閉じ方（answer か withdraw、主体）を写す（[adr.md](pivot-fix4/adr.md) の提案）。
- driver が、文書 task の返しの上限の質問（`question: ` で始まり `max_retries` を含む worker の質問）を op に写す。今は op も facts の `questions` にも残らず、
  運用者は試行の `wall_limit` まで気づけない。

## 本番への移行
- **release の手順と昇格は人が行う。** 本番に効く変更は release の binary と skill に入る: task-core（D2 の拒否の文、D3 の `counts_record`・`record_sha256s`、`critic_subjects`、
  D4 の `returned_outcome`・`RETURNED_PREFIX`）、task-ops（`strategy_document_violations`）、task-api（`strategy_gate.rs` の key と Critic の対象）、task-dispatch（`tree_units.rs` の
  `worker_decisions`・`worker_finish.rs` の返し、`review/critic.rs`、D8 の `run_settlement/task_run.rs` の `settle_task_run_decisions` と `execution_scheduler.rs` の
  `returned_cap_question`）、celerisctl（`strategy check`）。人が `scripts/selfdeploy/release.sh` と `verify.sh` を流し、GUI の「リリース」画面（または `promote.sh`）で昇格する。
  この task は本番の daemon・DB・config・release に触れていない。
- **leaf の返しと前置きの文も release の binary に入る（段 leafret）。** task-dispatch の leaf の返し（`tree_units.rs` の `worker_decisions` の戻り値、`worker_finish.rs` の
  leaf の経路、`run_settlement/work_unit.rs` の `return_to_writer`、`execution_scheduler.rs` の `failed`）、task-core の `returned_outcome`、task-worker の前置きの
  決定の要求の節（`preamble.rs`）。どれも上と同じ release の昇格で本番に効き、別の手順は要らない。
- **atomic の返しの上限も release の binary に入る（段 atomret、付記 D8）。** 消した task-core の `return_to_writer` と `tree_units.rs` の `hold_or_return` は binary から
  無くなり、`settle_task_run_decisions` が替わる。上と同じ release の昇格で本番に効き、別の手順は要らない。
- **CoS の skill の版 13。** 昇格の `promote.sh` が、昇格の記録の後に release の `skills/cos-operator/` を KB の `skills/cos-operator/` に写し、KB の git に
  `selfdeploy: sync CoS skills from release <sha12>` で commit する（[ADR 2026-11-11-cos-skill-sync](../../adr/2026-11-11-cos-skill-sync.md) D2）。写しが失敗すると `promote.sh` は exit 4 で、
  CoS の run は KB が合うまで止まる（同 D3）。そのときは昇格の直後に
  `bash <state>/releases/<sha12>/scripts/sync-skills.sh <state>/releases/<sha12> <knowledge root>` を手で 1 回実行する（[docs/ops/selfdeploy.md](../../../docs/ops/selfdeploy.md)）。
  `<state>` は `$CELERIS_STATE_DIR`（既定 `~/.local/celeris`）、`<knowledge root>` は本番 config の `[knowledge] root`（無ければ `~/.local/share/celeris/knowledge`）。
- **本番の config・DB の書き換えは無い。** config の欄・DB の migration・本番の config の書き換えは無い（段 leafret・段 atomret も同じ。新しい状態・event の種類・config 欄は無い。
  D8 の上限は既存の task の `max_retries` を読むだけで、新しい config 欄を足していない）。
  既に記録された events と、本番 DB に開いている `rejected` の決定は書き換えない（読むときの判定だけが変わる）。
- **確認の command**（昇格の後、人が実行する。どれも読むだけ）:
  ```
  sha12=$(basename "$(readlink "${CELERIS_STATE_DIR:-$HOME/.local/celeris}/current")")
  rel="${CELERIS_STATE_DIR:-$HOME/.local/celeris}/releases/$sha12"
  "$rel/bin/celerisctl" strategy check --help >/dev/null && echo "ok: strategy check"   # exit 0
  grep -m1 -n 'version:' <knowledge root>/skills/cos-operator/SKILL.md                  # version: "13"
  git -C <knowledge root> log -1 --format=%s -- skills/cos-operator                     # selfdeploy: sync CoS skills from release <sha12>
  ```
  task-core・task-dispatch・task-worker の変更は binary の中にあり file では確かめられない。release の元の commit（`$rel/script-bundle/manifest.json` の `source_commit`）が
  pivot-fix4 の段 atomret までを含むことを次の 4 行で確かめる（4 行とも `ok`）:
  ```
  git -C ~/workspace/agent-platform grep -q RETURNED_PREFIX <source_commit> -- crates/task-core/src/decision.rs && echo ok
  git -C ~/workspace/agent-platform grep -q 'fn return_to_writer' <source_commit> -- crates/task-dispatch/src/run_settlement/work_unit.rs && echo ok
  git -C ~/workspace/agent-platform grep -q 'celerisctl strategy check' <source_commit> -- crates/task-worker/src/preamble.rs && echo ok
  git -C ~/workspace/agent-platform grep -q 'fn settle_task_run_decisions' <source_commit> -- crates/task-dispatch/src/run_settlement/task_run.rs && echo ok
  ```
- **昇格の後の挙動の変化。**
  - worker が出した `strategy-approve-v<n>` の文書が検査に落ちると、人の受信箱に `rejected` の決定は出ず、書き手の task の次の run に返る（理由は run の進行の 1 行と outcome）。
    atomic の task は task の retry（`attempts` +1）で戻り、返した run は task の `max_retries` で数えられ、使い切ると人の受信箱に worker の質問
    （`question: ` で始まり、`max_retries` の値・retry の回数・返した理由・出す前の `celerisctl strategy check` を書く）が出て task は `blocked` になる（付記 D8。
    木の節点でない top-level の task も同じ）。worker が出した `retryable: false` の失敗は今どおり `failed`。leaf（WU）の run は check が通っても WU が done にならず WU の retry（`retries` +1）になり、`max_retries` を使い切れば既存の WU の
    失敗の扱い（自動 replan か人への確認）になる。形・指す先・key の誤りの要求は今どおり `rejected` で人に出る。
  - 決定を受け付ける worker の run の前置きの決定の要求の節が長くなる（返った承認の要求の扱い、`celerisctl strategy check` の exit 1 で知ること、出す前の検査）。
  - 拒否の理由の文が長くなる（欄の path・期待する型・例）。
  - 同じ path を書き直した戦略の文書 task は、`strategy_idempotency_conflict` と final review の `strategy_critic` の衝突で落ちなくなる。型に合わない戦略の文書しか作らなかった
    task には `strategy_critic` の条件が付かない。
  - CoS（版 13）は文書 task の objective に出す前の検査・同じ版の書き直し・返された要求の知り方（check の exit 1）と返しの上限（task の `max_retries`、使い切れば人への質問）を写し、
    開いた `rejected` の決定に答えない。
- pilot の driver・`pilot_drain.py`・stub harness・stub の手順・runbook の変更は一時 daemon・一時 DB だけで使うもので、本番の移行は要らない。
