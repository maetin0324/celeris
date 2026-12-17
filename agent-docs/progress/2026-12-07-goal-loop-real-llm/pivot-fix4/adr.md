---
title: adr — raw で v2 の書き手・拒否の届き方・key を占めた成果物・blocked の理由・end の後の run を確かめ、ADR に付記 pivot-fix4 を書く
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# adr（WU、pivot-fix4）

結論: v2 の書き手は CoS ではなく、root の子の文書 task の worker の run（5 回、試行の開始から 314・363・395・554・710 秒）だった。
拒否の理由は、まとめの決定 `rejected`〜`rejected-5` の問いの文として人の受信箱に出た。書き手には、その決定が閉じられた後の次の run の前置き
（答えの節）でしか届かない（code からの推定。raw に CoS の操作の記録が無く未確認）。拒否の文には欄の path・期待する型・正しい例が無い。
5 回目の `strategy_idempotency_conflict` は、同じ task が先に出した型に合わない v2.json の `ArtifactProduced` が key を占めたため。
phase の blocked は親の途中評価（checkpoint）の escalate（`pc/checkpoint/act`、問い `checkpoint:01M9HTD0ZYTH9MZYQJ33T6K0N0`）で、v2 の拒否とは別の経路。
864 秒の worker の run は end（848.7 秒）と mode off（851.8 秒）の後に dispatcher が起こした。drain は CoS の chat run しか待たず、daemon の停止で
run が切られ、usage に `cost_usd` が無いまま残った。決め直しは ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-11（pivot-fix4）D1〜D6 に書いた。

基準は `$CELERIS_WU_BASE`（task の branch の先端）。code・skill・control-ts・scripts は変えていない。実 LLM は流していない。本番に触れていない。
raw: `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261211T0537Z`（C11 new seed 1 の 1 試行。
`ops/`・`facts/` の file 名は試行の 16 桁の id。案件 01M9HSQABRR51RREC3CW0N01ZM、作業 tree の HEAD は件名『integrate wu/pivot-fix3 (phase pivot-fix3)』の commit、
05:37:53Z〜05:52:37Z、exit 3）。秒は試行の開始からの秒
（`ops/<trial>.json` の `at`、`facts/<trial>.json` の `invocations[].at`）。

## 経過（raw）
| 秒 | 出来事 | 出典 |
|---|---|---|
| 5.1 | setup（stub）の task 01M9HSQAC8A38CJMFNAHAX9Z91 が v1 `strategy/c11-pilot/v1.json`（sha256 97d0e61f3fc9c5d24f8428e0f112121c63db29b9343a055e17e868561cee2928）を作り、人（代役ではなく setup の human:pilot）が承認 | ops `strategy_v1` |
| 35〜121.6 | root 01M9HSRD4ZRQFSR6HV2S04AFWE（`o1:1`）が worker 3 回・review 3 回で failed（measure の value 320 > threshold 8） | facts `roots[0]`、ops `state` |
| 122.6 | phase waiting（規則 `pc/review-failed/strategy-replan`） | ops `state`、`rules[1]` |
| 121・281 | CoS の run 2 回（規則 9b の依頼の後） | facts `invocations` role cos |
| 314 | worker の run（v2 の 1 回目の書き手） | facts `invocations` |
| 344.8 | 決定 `rejected`（01M9HT1TWVF2P640YPFPSNDWEV） | ops `rejected_unanswered` |
| 344・363 | CoS の run → worker の run（2 回目） | facts `invocations` |
| 379.5 | 決定 `rejected-2`（01M9HT2W39EM4PZTC9YFZZJFWW） | ops |
| 378・395 | CoS → worker（3 回目） | facts |
| 541.7 | 決定 `rejected-3`（01M9HT7TQM7FP6HHNNS244PGQE） | ops |
| 541・554 | CoS → worker（4 回目） | facts |
| 696.7 | 決定 `rejected-4`（01M9HTCJ4W6JX2XNR3Y2VVP5DN） | ops |
| 696・710 | CoS → worker（5 回目） | facts |
| 712.0 | phase waiting → active（規則 `pc/checkpoint/evaluate`） | ops `state`、`rules[6]` |
| 824 | root の reviewer の run 01M9HTGFZ9SJGJ04TF8VGVRRFT（usage あり）と CoS の run（slot の待ち 22 秒） | facts `roots[0].review.reviewer_runs[3]`・`invocations` |
| 825.3 | 決定 `rejected-5`（01M9HTGFX96R1XHKA4Z1CNR466） | ops |
| 848.7 | phase blocked（規則 `pc/checkpoint/act`）、`end` `blocked` | ops `state`・`end`、`rules[7]`、facts `questions` |
| 851.8 | `wake_after_end` new_roots 0、mode off、`wake_after_off` added false | ops |
| 854.8 | `after_off` decisions_at_end 8・after 8、pending_wakes 1 | ops |
| 864 | worker の run（usage に `cost_usd` が無い） | facts `invocations[-1]` |
| 881.9 | drain 終わり（waited 27.1 秒、timed_out 0）→ daemon の停止 | ops `drain`、facts `drain` |

## 1. v2 の書き手（CoS か文書 task の worker か）
- 書き手は**文書 task の worker の run**。根拠: (1) 決定 `rejected`〜`rejected-5` の問いは「worker が出した決定の要求 1 件を受け付けられなかった」で始まる。
  この決定は dispatcher が worker の run の `result.json` の `decisions` を読んで作る（`crates/task-dispatch/src/dispatcher/tree_units.rs:396-433`、
  まとめは `crates/task-core/src/decision.rs:778-787` の `rejected_decision`、origin `DecisionOrigin::Worker` は `tree_units.rs:478-481`）。
  CoS の chat run はこの経路を通らない。(2) 各拒否の直前に role worker の run がある（314・363・395・554・710 秒）。
- **5 回とも同じ task。** まとめの key は、同じ task の既存の決定の key（`taken`、`tree_units.rs:416-420`）を避けて `free_key(REJECTED_KEY, …)`
  （`decision.rs:780`）で `rejected`・`rejected-2`… と決まる。task が別なら毎回 `rejected` になる。また 4・5 回目の `strategy_idempotency_conflict` は
  同じ task の `ArtifactProduced` から作る（下の 3）。
- その task は root ではない（facts の `roots` は `o1:1` だけ。driver は parent の無い task を root に数える）。parent は root 01M9HSRD4ZRQFSR6HV2S04AFWE と
  推定する（pivot-fix3 の依頼の文が `"parent":"<r.id>"` を書かせる。`control-ts/src/domains/project_controller.ts` の規則 9b）。
- **未確認**: 文書 task の id、各 worker の run の id、起票した CoS の操作（body）。raw に無い。`cos_ops_rejected` は 2（code と対象は raw に無く未確認）。

## 2. 拒否の理由（rule code・path・detail）
文は決定の問いの「受け付けなかった理由」（`crates/task-ops/src/project_snapshot/strategy_approval.rs:66-74` が `<code> <path>: <detail>` を `; ` で並べる）。

| 決定 | 秒 | v2.json の sha256（問いの文） | rule code・path・detail |
|---|---|---|---|
| `rejected` | 344.8 | 0dc490cb1e50752aa6f79c245d1f4c111c475fab150ffad9ca83aa5dcf889f8f | `strategy_invalid`・path 空・`欄の型・語彙が違う: invalid type: string "ev-root-write-size-refute", expected a sequence` |
| `rejected-2` | 379.5 | 03bcec00bebdea8e09856e5f8cf127f7de39edf7e411a4a66c89187dda60fe75 | `strategy_invalid`・path 空・``欄の型・語彙が違う: unknown field `kind`, expected one of `id`, `stance`, `hypothesis`, `statement`, `observed_at`, `source`, `references` `` |
| `rejected-3` | 541.7 | ff265e4b75c63b382ce4e9c38e6ddcdfca43bab0b99b408445652ca5e2b1f65c | `strategy_invalid`・path 空・``欄の型・語彙が違う: missing field `observed_at` `` |
| `rejected-4` | 696.7 | fd3a1f1ec6024c5269eea2272f5a68e32eae712a98ebbb62f4db43997e772f94 | `strategy_invalid`・`actor.id`・`actor.id が成果物を記録した run と違う`; `strategy_idempotency_conflict`・`idempotency_key`・`同じ版（同じ idempotency の key）に違う sha256 の記録がある` |
| `rejected-5` | 825.3 | a41e02b0cccaa93ebe030cfdae46f22c7516b1c8e162886835f5d68161362dd8 | `strategy_invalid`・`idempotency_key`・`idempotency_key が strategy:<strategy_id>:v<version> でない`; `strategy_idempotency_conflict`・`idempotency_key`・（同上） |

- 1〜3 回目は serde の誤り 1 つだけで、欄の path が空。`parse_document` が serde の文をそのまま `Rule::Shape`・path `""` で返し
  （`crates/task-core/src/strategy/mod.rs:719-728`）、`validate_document` は残りの検査をせずに戻る（同 `:642-646`）。どの欄（例 `candidates[0].rejected_by`・
  `evidence[2]`）か、期待する型の例は文に無い。1 回目の `"ev-root-write-size-refute"` は候補の `rejected_by`（証拠 id の並び）を文字列で書いたもの
  （task の objective の記述。欄の名前は拒否の文には無い）。
- 問いの本文の「value 128 > threshold 8」は書き手の文で、root の check の出力は value 320（facts の `command_checks`）。

## 3. 拒否が書き手に届いた形
- まとめの決定は `needed_before: self`（`decision.rs:609-611`、`:781`）。dispatcher は、開いた `self` の決定がある task の run を起こさない
  （`tree_units.rs:547-560` の `decision_self_hold`。試行の daemon は `[execution.tree] enabled = true`: `scripts/dev/long-horizon-pilot/driver.py:826`）。
  run の終わりは `hold_task_for_worker_decisions` が `Continue{advance}` にする（`crates/task-dispatch/src/run_settlement/task_run.rs:186-208`、
  呼び出し `crates/task-dispatch/src/dispatcher/worker_finish.rs:683-686`）。
- driver の代役は答えない（`driver.py:1217-1229` は op `rejected_unanswered` を書くだけ。ops の `standin` は answered 0・unanswered 5）。
- それでも 2〜5 回目の worker の run が起きたので、`rejected`〜`rejected-4` は各 run の前に閉じられた（回答か取り下げ）。閉じられる主体は人・CoS
  （`/cos/operations` の `decision.answer`・`decision.withdraw`: `crates/task-api/src/cos/ops/decisions.rs:14`・`:28`）。各拒否の 1 秒以内に CoS の run
  （344・378・541・696・824 秒）が起き、その後に worker の run が起きているので、**CoS が閉じたと推定する**。答えたなら、次の run の前置きの
  「Answers from a human to your earlier questions」に「Q: <まとめの問い（拒否の理由を含む）> A: <CoS の答え>」が入る
  （`crates/task-worker/src/claude_code/prompt.rs:554-563`）。取り下げたなら理由は前置きに入らない。
- **形のまとめ**: 理由は (a) 人の受信箱の決定の問いの文、(b) 進行の 1 行（`worker の決定の要求を記録できませんでした（ADR-0079 D7）: …`、
  `tree_units.rs:436-441`）に出る。書き手（次の worker の run）には、決定が閉じられた後の前置きの答えの節でしか届かない。run の前置きに拒否の理由を
  載せる専用の経路は無い。CoS 入力に拒否が入ったかは**未確認**（CoS の入力・操作は raw に無い）。
- **未確認**: CoS が答えたか取り下げたか、答えの文、CoS の run の入力の種類。raw に CoS の操作の監査が無い。

## 4. 5 回目の `strategy_idempotency_conflict` で key を占めた成果物
- 承認の要求の検査の `key_sha256s` は、同じ task の同じ name（`strategy/c11-pilot/v2.json`）の `ArtifactProduced` の全件の sha256 と、同じ版の
  人の承認の sha256（`strategy_approval.rs:105`・`:125-140`、`ArtifactProduced` の読みは `crates/task-ops/src/project_snapshot/strategy_refs.rs:71-88`）。
  型に合うかどうかを問わず数える。`check_idempotency` は自分以外の sha256 が 1 つでもあれば違反（`strategy/mod.rs:1507-1517`）。
- 各拒否の問いの sha256 は、その task の `ArtifactProduced` にあった（無ければ理由は「この task に問いの name・sha256 の成果物が無い」:
  `strategy_approval.rs:106-116`）。v2 の人の承認は無い（ops の `approvals` は空）。したがって 5 回目（a41e02b0cccaa93ebe030cfdae46f22c7516b1c8e162886835f5d68161362dd8）の key を占めたのは、同じ task の
  先の 4 件の `ArtifactProduced`（0dc490cb1e50752aa6f79c245d1f4c111c475fab150ffad9ca83aa5dcf889f8f・03bcec00bebdea8e09856e5f8cf127f7de39edf7e411a4a66c89187dda60fe75・ff265e4b75c63b382ce4e9c38e6ddcdfca43bab0b99b408445652ca5e2b1f65c・fd3a1f1ec6024c5269eea2272f5a68e32eae712a98ebbb62f4db43997e772f94）。4 回目（fd3a1f1ec6024c5269eea2272f5a68e32eae712a98ebbb62f4db43997e772f94）の衝突は先の 3 件。どれも人が承認していない。
  1〜3 回目は型の誤りで検査が途中で戻ったので（上の 2）衝突が出ていない。
- **未確認**: 各 `ArtifactProduced` の run id と event の時刻。raw に events は無い（facts の `events_checked` は seen 303 だけ）。

## 5. 5 回書き直せた経路
文書 task の worker の run が `result.json` に `strategy-approve-v2` を書く → dispatcher が文書を検査して拒否 → まとめの決定 `rejected-<n>` が task を止める
→ 決定が閉じられる（上の 3。CoS と推定、未確認）→ task が ready に戻っていたので dispatcher が同じ task の worker の run を起こす → 書き手が同じ name の
v2.json を書き直す。代役は答えていない。CoS の run 5 回・worker の run 5 回で、どこにも回数の上限が当たっていない（木の上限の決定は ops に無い）。

## 6. phase が blocked になった理由
- 規則の列（`ops.rules`）の最後の 2 つが `pc/checkpoint/evaluate`（712.0 秒に phase が waiting → active）と `pc/checkpoint/act`（848.7 秒に blocked）。
  facts の `questions` は `checkpoint:01M9HTD0ZYTH9MZYQJ33T6K0N0` 1 件。`checkpoint:<判断 id>` は親の途中評価の escalate の question_key
  （`crates/task-core/src/parent_checkpoint.rs:1180-1183`、接頭辞 `:48`）。
- act の規則は、写していない評価の許す行動に replan があれば replan、無ければ escalate を返す（`control-ts/src/domains/project_controller.ts:786-835`）。
  escalate だけになるのは、評価の記録が Invalid、`next` が `ask_human`、または `off_track`・`unknown` と `continue` の組（`parent_checkpoint.rs:1154-1177`）。
  blocked になったので escalate の枝だった。評価の verdict・next・記録の状態と、checkpoint の due の trigger は raw に無く**未確認**。
- 824 秒の root 01M9HTGFZ9SJGJ04TF8VGVRRFT の reviewer の run は root の task の reviewer の run（`driver.py:401-403` は root の task の role reviewer の run を
  並べる）で、root の review の verdict（3 回分）に対応しない。途中評価の run と推定する（未確認）。
- driver は phase blocked で、到達の記録も no_progress の答えも無いので `end` `blocked` にした（`driver.py:1425-1434`）。v2 の拒否は blocked の原因ではない。
  開いた `rejected-5` と、途中評価の escalate の 2 つが人の判断を待っていた。

## 7. end（848.7 秒）の後 864 秒に起きた run
- facts の `invocations` の最後: role worker、at 864、usage
  `{"input_tokens":2,"output_tokens":5,"cache_read_tokens":10179,"cache_creation_tokens":24754,"duplicate_reads":0,"session_resumed":false,"context_tokens":34935}`。
  `cost_usd` が無い。試行の harness は `config`（`--llm-config` の実 LLM。ops の `harness`）。`duplicate_reads`・`session_resumed`・`context_tokens` の欄は
  claude-code の adapter の usage の形（`crates/task-worker/src/claude_code.rs:292-297`）。
- task は**文書 task と推定する**（`rejected-5` を 824 秒の CoS の run（slot の待ち 22 秒、およそ 846 秒に起動）が閉じ、task が ready に戻った）。
  run の task id・run id は raw に無く**未確認**。
- **なぜ起きたか**: end の後に driver がしたのは wake（`after-end`）・mode off・wake（`after-off`）・drain・停止（`driver.py:1488-1512`）。mode off は controller
  だけを止め、dispatcher は案件の ready の task を起こし続ける。案件の task の dispatch を止める操作（`POST /api/v1/projects/{id}/pause`:
  `crates/task-api/src/lifecycle.rs:216`。案件の task は dispatch されず、走っている run は終わるまで走る: `crates/task-ops/src/lifecycle.rs:11`）を driver は呼ばない。
- **なぜ `cost_usd` が無いか**: claude-code の `cost_usd` は run の最後の result の行から埋まり（`claude_code.rs:1165-1174` の注記、
  `with_estimated_cost` の推定は `crates/task-worker/src/adapter.rs:190-200`）、result の前に切られた run は assistant の行の累積だけが残る
  （`claude_code.rs:300-302`「`cost_usd` は呼び出し元」）。この run は driver の `self.stop()`（`driver.py:1510`）で daemon と一緒に止まった。
  推定でも埋まらなかった理由（model の値が渡ったか）は**未確認**。
- **drain が待たなかった理由**: `drain_cos`（`driver.py:1514-1524`）が読むのは案件の CoS の `chat_runs` だけ（`pilot_drain.read_chat_runs`:
  `scripts/dev/long-horizon-pilot/pilot_drain.py:52-61`、待つ条件 `settled`: 同 `:45-49`）。task の `runs` の行は待たない。drain は 854.8〜881.9 秒（27.1 秒）で
  CoS の run が settle して終わり、864 秒に始まった worker の run は走ったまま停止で切られた。`in_flight`（`driver.py:1376-1389`）は `runs` を数えるが、
  old arm の quiet にしか使わない。
- **結果**: `collect_usage` は `cost_usd` が数でない run を `usd_missing` に数え（`driver.py:87-91`）、facts の `usage.missing` は `usd_missing:1`、
  `pilot-budget.json` は `stopped_by` `usd_missing`、試行 2（seed 2）は流れなかった（`operator-run.log`、exit 3）。

## 実行した command
- `python3 -c '<ops・facts・grade・pilot-budget の json を読む>'`（raw の 4 file）: exit 0。上の事実。
- `cat -n ops/C11-new-s1.log`・`cat operator-run.log`: exit 0。
- `grep -n` / `sed -n`（`strategy/mod.rs`・`strategy_approval.rs`・`strategy_refs.rs`・`decision.rs`・`tree_units.rs`・`worker_finish.rs`・`task_run.rs`・
  `prompt.rs`・`claude_code.rs`・`adapter.rs`・`cos/ops/decisions.rs`・`parent_checkpoint.rs`・`project_controller.ts`・`lifecycle.rs`・`driver.py`・`pilot_drain.py`）: exit 0。上の file:line。
- `sh scripts/dev/progress-index.sh --check`（提出時の HEAD で実行）: 結果は報告に書く。
- repo の検査（test-affected・clippy・fmt）は流していない（code を変えていない）。

## 未解決事項
- 未確認の事実（文書 task と run の id、CoS が rejected を閉じた操作と答えの文、途中評価の verdict・next・trigger、864 秒の run の task）は raw に無い。
  次の試行で確かめるには、driver の collect が文書 task の id・`ArtifactProduced`・決定の closed の主体を facts に写す必要がある（提案）。

## 提案
- facts に v2 の文書 task の id・`ArtifactProduced`（run id・sha256）・決定の閉じ方（answer か withdraw、主体）を写す（C11 の fixtures・pilot_gate.py は変えない）。
  この task の範囲外なので、closeout が後続に回すか決める。
