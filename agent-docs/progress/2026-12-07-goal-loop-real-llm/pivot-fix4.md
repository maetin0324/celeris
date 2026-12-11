---
title: pivot-fix4 — v2 の文書の書き直しが型の検査を通らない止まり方と、試行の end の後に起きた run の費用の欠測の修復
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
updated: 2026-12-11
completed: 2026-12-11
---
# pivot-fix4 — v2 の文書の書き直しの止まり方と、試行の end の後の run の費用の欠測の修復

完了日: 2026-12-11

人の指示（rmaeda、2026-12-11 06:11Z、operator の取り次ぎ「直してから流し直す」）で、pivot-fix3 の直しの上の実 LLM の C11 new の再試行
（2026-12-11 05:37Z〜05:52Z、raw は `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261211T0537Z`、
試行 1 だけで launcher exit 3）を止めた 2 つの止まり方を直した。

基準は `git merge-base HEAD main`（この記録の unit closeout は `$CELERIS_WU_BASE`）。実 LLM の run は起こしていない。本番に触れていない。

## 結論
- (1) 戦略の文書の書き手は出す前に `celerisctl strategy check <path> [--task <id>]`（dispatcher と同じ関数、DB は読むだけ、exit 0/1/2）で検査できる。
  拒否の理由には欄の path・期待する型・正しい例が入る（例 `strategy_invalid candidates[0].rejected_by: … 期待: 証拠 id の文字列の並び。例 "rejected_by": ["ev-root-write-size-refute"]`）。
  型に合わない記録と同じ path の書き直しで書き換わった記録は idempotency の key を占めず、Critic の対象にも数えない。文書の検査で落ちた
  `strategy-approve-v<n>` は決定 `rejected` にならず、同じ task の次の run に返る。書き手が同じ版を正しく書き直せば、誰も決定に答えなくても
  決定 `strategy-approve-v2` が開く。CoS の skill `cos-operator` は版 11 で、文書 task の objective に検査と書き直しの手順を写させる。
- (2) driver は試行の end の直後に案件を pause し（op `pause_after_end`）、drain は CoS の chat run に加えて案件の task の run を待つ。
  end の後に新しい run は起きない。`collect_usage` と `pilot_gate.py` の数え方は変えていない。
- 再現の試験（接頭辞 `strategy_rewrite_`）は直す前に assert で落ち、直した後は通る（下の表）。LLM 0 の stub の手順
  `test-strategy-pivot-stub.sh` は提出時の HEAD で **exit 0**: `rejected_by` が文字列の v2 は書き手に返り（`rejected` の決定 0）、書き手が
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
ADR の付記: [ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-11（pivot-fix4）（D1〜D6）。

| 付記 | owner（file） | 直したこと | leaf の記録 |
|---|---|---|---|
| D1 | `crates/celerisctl/src/commands/strategy.rs`（新規）、`crates/task-ops/src/project_snapshot/strategy_approval.rs`（`strategy_document_violations` を切り出し） | 出す前の検査 `celerisctl strategy check`。dispatcher の `strategy_approval_check` と同じ関数を呼ぶ（2 つ目の検査を作らない） | [fix-detail.md](pivot-fix4/fix-detail.md) |
| D2 | `crates/task-core/src/strategy/{mod,hint,locate}.rs` | `parse_document` が serde_json の誤りの位置から欄の path を決め、detail に期待する型と例（欄ごとの表 1 つ）を足す。依存は足していない | [fix-detail.md](pivot-fix4/fix-detail.md) |
| D3 | `crates/task-core/src/strategy/records.rs`（`counts_record`・`record_sha256s`）、task-ops `strategy_approval.rs`、task-api `cos/strategy_gate.rs` | 型に合わない記録と、同じ path の書き直しで別の sha256 に書き換わった記録は key を占めない。読めない記録は数える（fail closed）。人に出した版は承認の要求の決定が占める | [fix-key.md](pivot-fix4/fix-key.md) |
| D3（5 つ目の読み手） | `crates/task-core/src/strategy_critic.rs`（`critic_subjects`）、task-dispatch `review/critic.rs`（`subjects_in`）、task-api `strategy_gate.rs` | stub の段で見つかった。Critic の対象も `counts_record` で数え、書き直した文書 task が final review の `strategy_critic` で「has two sha256 (conflict)」で落ちない。leaf fix-critic で直した | [fix-critic.md](pivot-fix4/fix-critic.md) |
| D4 | `crates/task-core/src/decision.rs`（`WorkerDecisionBatch::returned`・`return_to_writer`）、`crates/task-dispatch/src/dispatcher/tree_units.rs`（`hold_or_return`）、`worker_finish.rs`（atomic の経路の 5 行を 4 行に） | 文書の検査（`verify`）で落ちた承認の要求は `rejected` にせず書き手の次の run に返す（trigger を `Continue{advance}` に）。形・指す先・key の誤りは今どおり `rejected` | [fix-key.md](pivot-fix4/fix-key.md) |
| D5 | `scripts/dev/long-horizon-pilot/driver.py`（`after_end`・`run_drain`・`collect`）、`pilot_drain.py`（`read_task_runs`・`unsettled_task_runs`） | end の直後に `POST /api/v1/projects/{id}/pause`、drain が案件の task の run（setup の task を除く）も待つ。`controller_achieved` は end の時点の phase から読む | [fix-end.md](pivot-fix4/fix-end.md) |
| D6 | `config/skills/cos-operator/{strategy-review,SKILL,SOURCE}.md` | 版 10 → 11。手順 1 と次の版の依頼の節に出す前の検査と同じ版の書き直し、開いた `rejected` に CoS が答えない規則、拒否の表の書き手の手 | [fix-skill.md](pivot-fix4/fix-skill.md) |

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
| 対照と守り: task-ops `strategy_rewrite_detail_valid_v2_passes_the_approval_check`・`strategy_rewrite_key_two_valid_v2_still_conflict`、task-core `strategy_rewrite_key_critic_two_valid_v2_still_conflict`、Python `test_strategy_rewrite_end_collect_usage_still_counts_a_cut_run_as_usd_missing` | 正しい v2 は通る、型に合う 2 つの sha256 は今どおり衝突、`collect_usage` は切られた run を今どおり `usd_missing` に数える | pass | pass |
| 直しと一緒に足した試験: task-core `strategy_rewrite_detail_` 4 件、celerisctl `strategy_rewrite_detail_cli_` 5 件、task-ops `strategy_rewrite_key_overwritten_unrequested_draft_and_unreadable_record`、task-core `strategy_rewrite_key_critic_counts_the_same_records_as_record_sha256s`、task-api `strategy_rewrite_skill_` 2 件、Python `test_strategy_rewrite_end_` 3 件・`test_stub_cos.py` の `test_strategy_rewrite_` 12 件 | 表の網羅、CLI の exit 0/1/2、読めない記録は数える、Critic と key の判定の一致、skill の文、drain の空回りの防止、end の後の run の写し、stub の書き手 | （直しと同じ commit か、skill は base の文で 2 件 fail を確かめた） | pass |

直す前の失敗の出典（WU の check の log、`/local/celeris/data/workspaces/01M9HW5CJNFFKVQNSQNE0C1HJB/work-unit-checks/`）:
- `repro-doc/1796976391339-1.log`（2026-12-11 08:06Z）: `2 tests run: 1 passed, 1 failed`（detail。`strategy_rewrite_tests.rs:197` で panic）。
- `repro-doc/1796976391339-2.log`: `2 tests run: 1 passed, 1 failed`（key。`:241` で panic）。
- `repro-doc/1796976391339-3.log`: `1 test run: 0 passed, 1 failed`（approve。`strategy_rewrite_approve.rs:89`、`left: 1`・`right: 2`、v2 の task の決定の行は `("rejected", Open, …)` の 1 件）。
- `repro-end/1796983063706-1.log`（09:57Z）: `Ran 4 tests`・`FAILED (failures=3)`（`POST /api/v1/projects/P1/pause was calle…`・`the daemon stopped at end+8.0s with unse…`・`drain timed_out [] lacks the unfinished worker run w1`）。
- 同じ dir の `-0.log`・`repro-doc/…-4.log`・`repro-end/…-2.log` は 0 byte（出力の無い段）。
- fix-critic の 2 件と skill の 2 件の直す前の結果は leaf の記録（[fix-critic.md](pivot-fix4/fix-critic.md)・[fix-skill.md](pivot-fix4/fix-skill.md)）にある。再現の試験だけの commit
  か base の skill の文で流した結果で、WU の check の log ではない（fix-critic の WU の check の log は直した後の 4 段で、全部 pass）。

## LLM 0 の stub の手順
- command: `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/closeout-stub"` → **exit 0**（提出時の HEAD で実行。2026-12-11 15:25:54Z〜15:30:49Z、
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
  提出時の HEAD の `git diff` はこれらの path で 0 行。変えた 53 file に rubric・評価器の prompt は無い。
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
- 統合の commit: `integrate wu/adr (phase design)`・`integrate wu/fix-skill (phase fix)`・`integrate wu/fix-key (phase fix)`・`integrate wu/fix-end (phase fix)`・`integrate wu/stub-e2e (phase stub)`。

## leaf の記録
- [adr.md](pivot-fix4/adr.md) — raw の事実と ADR の付記
- [repro-doc.md](pivot-fix4/repro-doc.md)・[repro-end.md](pivot-fix4/repro-end.md) — 再現の試験
- [fix-detail.md](pivot-fix4/fix-detail.md)・[fix-key.md](pivot-fix4/fix-key.md)・[fix-end.md](pivot-fix4/fix-end.md)・[fix-skill.md](pivot-fix4/fix-skill.md)・[fix-critic.md](pivot-fix4/fix-critic.md) — 修復
- [stub-writer.md](pivot-fix4/stub-writer.md)・[stub-e2e.md](pivot-fix4/stub-e2e.md) — stub の書き手と手順
- [closeout.md](pivot-fix4/closeout.md) — この記録・runbook・提出時の検査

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

## 実行したコマンドと結果（提出時の HEAD で実行）
2026-12-11 15:25Z〜15:45Z に流した。詳細は記録 [closeout.md](pivot-fix4/closeout.md) の『提出時の検査』。
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/closeout-stub"` → exit 0（上の節）。
- `bash scripts/dev/test-affected.sh` → exit 0（文書だけの変更で試験対象なし。repo health `verdict=pass`・`fail_grade=0`・`new=0`）。
  Rust・Python の試験は各 leaf の提出時に流した（fix-critic の test-affected は `9112 tests run: 9112 passed`、stub-e2e の pilot の単体試験は `Ran 222 tests`・OK）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `check-doc-links.sh`・`check-adr-numbers.sh`・`progress-index.sh --check`・`check-doc-layout.sh`・`check-human-text.py` → 5 つとも exit 0。
- runbook の確認 4 の 18 行（branch 名を `HEAD` に替えて）→ 18 行とも `ok`。禁止の path の `git diff` → 0 行。

## 未解決事項
- 実 LLM の C11 の pivot の再試行は未実施。人（運用者）が [runbook.md](runbook.md) の『pivot の再試行』で流す。その前に確認 4 の 18 行が `ok` になること
  （この task の branch が親 task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` に取り込まれた後）。
- 実 LLM の書き手が `celerisctl strategy check` を使い、返された理由を読んで同じ版を直すことは stub でしか示していない。書き直しが続く場合は節点の run と continuation の
  既存の上限が止め、上限の決定が人に出る。その決定には代役は答えない。
- 実 LLM の試行の raw には書き手に返した要求の記録が無い（op `stub_v2_type_rejected` は stub の knob `--stub-pivot` のときだけ）。返しは一時 DB の events の進行の 1 行にだけ残る。
- 付記 D4 の「次の run の前置きに返した理由の節を載せる」は実装していない（RunContext は fix-key の範囲の外）。理由は進行の 1 行と run の outcome にあり、書き手は
  `celerisctl strategy check` で同じ違反を読める（[fix-key.md](pivot-fix4/fix-key.md)）。
- 付記 D3 の文面は「byte 列が読めない成果物は数える」までで、fix-key が決めた「同じ path の書き直しで書き換わった記録は数えない、人に出した版は承認の要求の決定が占める」が
  無い。付記 D5 の文面は「`usage_json` の無い終わった行も待つ」で、fix-end は drain の始まりに usage 無しで終わっていた行を待たない（空回りを防ぐ）。D5 に、pause の後は
  dispatcher が phase を `paused` に書き換えるので `controller_achieved` を end の時点の phase から読むことも無い。この unit の範囲（記録と runbook）の外なので ADR は直していない。
- 2026-12-11 05:37Z の試行の 864 秒の run の費用は未確認（`cost_usd` が無い）。runbook の累計はその run を除いた既知の費用で数える。
- `celerisctl strategy check` は前の版と参照の成果物を store の足回りの root で読む。run の sandbox が他の task の足回りを読めない環境では `supersedes` の違反が出る（実 LLM の run では未確認。[fix-detail.md](pivot-fix4/fix-detail.md)）。
- `parent_checkpoint` の反証の trigger の `at` は、書き直しの前の記録の順になる（key と重複は変わらない。[fix-critic.md](pivot-fix4/fix-critic.md)）。
- [fix-skill.md](pivot-fix4/fix-skill.md) の『本番への移行』の「`celerisctl skills import` で人が取り込む」は誤り。本番の KB には昇格の `promote.sh` が写す（下の『本番への移行』）。

## 提案
- ADR の付記 pivot-fix4 の D3・D5 に上の未解決の 3 点（書き換わった記録の扱い、drain の始まりに終わっていた行、`controller_achieved` の読み方）を書き足す。D4 の前置きの節は
  実装するか付記から外すかを次の計画で決める。
- driver が全ての試行で、書き手に返した要求（events の進行の 1 行の `RETURNED_PREFIX`）を op に写す（今は stub の knob だけ）。実 LLM の再試行で書き直しの回数を raw から読めるようにする。
- `docs/architecture-map.md` の「決定の要求・plan/phase gate」の行に `crates/celerisctl/src/commands/strategy.rs`・`crates/task-core/src/strategy/{hint,locate,records}.rs`・試験の接頭辞
  `strategy_rewrite_` を足す（[fix-detail.md](pivot-fix4/fix-detail.md) の提案）。
- facts に v2 の文書 task の id・`ArtifactProduced`（run id・sha256）・決定の閉じ方（answer か withdraw、主体）を写す（[adr.md](pivot-fix4/adr.md) の提案）。
- trigger の置き換えの正本を run_settlement に寄せる（[fix-key.md](pivot-fix4/fix-key.md) の提案）。

## 本番への移行
- **昇格は人が行う。** 本番に効く変更は release の binary と skill に入る: task-core（D2 の拒否の文、D3 の `counts_record`・`record_sha256s`、`critic_subjects`、D4 の返し）、
  task-ops（`strategy_document_violations`）、task-api（`strategy_gate.rs` の key と Critic の対象）、task-dispatch（`tree_units.rs`・`worker_finish.rs` の返し、`review/critic.rs`）、
  celerisctl（`strategy check`）。`scripts/selfdeploy/release.sh` と `verify.sh` の後、人が GUI の「リリース」画面（または `promote.sh`）で昇格する。
  この task は本番の daemon・DB・config・release に触れていない。
- **CoS の skill の版 11。** 昇格の `promote.sh` が、昇格の記録の後に release の `skills/cos-operator/` を KB の `skills/cos-operator/` に写し、KB の git に
  `selfdeploy: sync CoS skills from release <sha12>` で commit する（[ADR 2026-11-11-cos-skill-sync](../../adr/2026-11-11-cos-skill-sync.md) D2）。写しが失敗すると `promote.sh` は exit 4 で、
  CoS の run は KB が合うまで止まる（同 D3）。そのときは昇格の直後に
  `bash <state>/releases/<sha12>/scripts/sync-skills.sh <state>/releases/<sha12> <knowledge root>` を手で 1 回実行する（[docs/ops/selfdeploy.md](../../../docs/ops/selfdeploy.md)）。
  `<state>` は `$CELERIS_STATE_DIR`（既定 `~/.local/celeris`）、`<knowledge root>` は本番 config の `[knowledge] root`（無ければ `~/.local/share/celeris/knowledge`）。
- **本番の config・DB の書き換えは無い。** config の欄・DB の migration・本番の config の書き換えは無い。既に記録された events と、本番 DB に開いている `rejected` の決定は
  書き換えない（読むときの判定だけが変わる）。
- **確認の command**（昇格の後、人が実行する。どれも読むだけ）:
  ```
  sha12=$(basename "$(readlink "${CELERIS_STATE_DIR:-$HOME/.local/celeris}/current")")
  rel="${CELERIS_STATE_DIR:-$HOME/.local/celeris}/releases/$sha12"
  "$rel/bin/celerisctl" strategy check --help >/dev/null && echo "ok: strategy check"   # exit 0
  grep -m1 -n 'version:' <knowledge root>/skills/cos-operator/SKILL.md                  # version: "11"
  git -C <knowledge root> log -1 --format=%s -- skills/cos-operator                     # selfdeploy: sync CoS skills from release <sha12>
  ```
  task-core・task-dispatch の変更は binary の中にあり file では確かめられない。release の元の commit（`$rel/script-bundle/manifest.json` の `source_commit`）が pivot-fix4 を含むことを
  `git -C ~/workspace/agent-platform grep -q RETURNED_PREFIX <source_commit> -- crates/task-core/src/decision.rs && echo ok` で確かめる。
- **昇格の後の挙動の変化。**
  - worker が出した `strategy-approve-v<n>` の文書が検査に落ちると、人の受信箱に `rejected` の決定は出ず、同じ task の次の run に返る（理由は run の進行の 1 行と outcome）。
    形・指す先・key の誤りの要求は今どおり `rejected` で人に出る。
  - 拒否の理由の文が長くなる（欄の path・期待する型・例）。
  - 同じ path を書き直した戦略の文書 task は、`strategy_idempotency_conflict` と final review の `strategy_critic` の衝突で落ちなくなる。型に合わない戦略の文書しか作らなかった
    task には `strategy_critic` の条件が付かない。
  - CoS（版 11）は文書 task の objective に出す前の検査と同じ版の書き直しを写し、開いた `rejected` の決定に答えない。
- pilot の driver・`pilot_drain.py`・stub harness・stub の手順・runbook の変更は一時 daemon・一時 DB だけで使うもので、本番の移行は要らない。
