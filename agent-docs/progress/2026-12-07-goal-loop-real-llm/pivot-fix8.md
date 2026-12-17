---
title: pivot-fix8 closeout — 書き手が daemon と同じ build の strategy check を流せ、返した理由と違反の全部が次の run に届き、次の版の文書 task の間に旧 root の途中評価で止まらない。試行の終わりに決定でない待ちも raw に残す
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
completed: 2026-12-17
updated: 2026-12-17
---
# pivot-fix8 closeout — 8 回目の止まり (a)〜(d) の直しと、試行の終わりの op `open_waits_at_end`

完了日: 2026-12-17。人の決定（rmaeda、2026-12-16、運用者の取り次ぎ 01M9Z1JWT455「直してから流し直す」）による。
基準は WorkUnit では `$CELERIS_WU_BASE`、task 全体の差分は commit「integrate wu/pivot-fix7 (phase pivot-fix7)」との比較。
closeout は文書 3 file（この記録・[runbook](runbook.md)・ADR の付記）だけを変えた。repair-1 と段 fix2（hide-narrow・cap-marks）の後、closeout2 は
この記録と `docs/ops/dag-fault-comparison.md` の 1 行だけを変えた。実 LLM の run は起こしていない。本番の config・DB・daemon には触れていない。

## 結論

1. (a) local の host の worker の run（task の run と WU の run）は、PATH の先頭に daemon の exe の dir を 1 回だけ置く。launcher は 1 回の
   cargo build で daemon と celerisctl を作り、実 LLM の試行の前に LLM 0 の worker の run で `celerisctl strategy check` が同じ build で
   exit 0 になることを確かめる。通らなければ実 LLM を起こさずに exit 1 で終わる。
2. (b) 返された run の次の run の prompt に、節「## 前回の run が返された理由」で理由（違反の全部）が載る。戦略の文書の検査は、
   型の誤り・欠けた欄・意味の誤りを 1 回で全部返す。同じ要素で serde の必須の欄が欠けても、その要素の他の欄を読まない規則（出典の欠け・別の案件・
   古い参照）の違反は同じ 1 回で返る（repair-1 と段 fix2 の hide-narrow）。
3. (c) retry の上限で認可の問いになる動きと、代役の照合（`APPROVAL_SUBJECT` と答える条件）は変えていない。(a)(b) で、書き手が 1 回の返しで
   直せるようにした（stub の knob `returned-reasons` で確かめた）。
4. (d) 規則 9b が次の版を頼んだ review 不合格の root は、規則 6b の途中評価に出さない（trigger の種類によらない）。文書 task の間・
   `strategy-approve-v2` の間・答えの後・試行 2 の起票の後も、旧 root の評価で phase が blocked にならない。途中評価の他の場面（評価・replan・
   escalate）は変えていない。
5. (2) driver は試行の終わり（end の種類によらず、例外で `main` を抜けるときも、一時 DB を消す前）に op `open_waits_at_end` を 1 回書く。
   中身は終端でない task の `status`・`attempts`・`waits`・最後の問い・最後に返した理由と、開いている受信箱の件で、試行の daemon の API の値の写しである。
6. stub の手順（LLM 0）は 3 つの knob（既定・`free-question`・`returned-reasons`）で exit 0・`end=achieved` だった。

上位の目標（実 LLM の失敗 → pivot → 独立 grader の達成）は、この task の完了では達成にならない。9 回目の実 LLM の試行は人（運用者）が runbook の手順で流す。

## 各 WorkUnit の記録

| unit | 内容 | 記録 |
|---|---|---|
| adr | (a)〜(d) の code の位置と (d) の調査、ADR 付記 D1〜D5 | [pivot-fix8/adr.md](pivot-fix8/adr.md) |
| worker-env | (a) worker の run の PATH（`AdapterSettings::path_first`） | [pivot-fix8/worker-env.md](pivot-fix8/worker-env.md) |
| launcher-check | (a) launcher の build と事前の確認（`worker_env_probe.py`） | [pivot-fix8/launcher-check.md](pivot-fix8/launcher-check.md) |
| retry-reason | (b) 返した理由を次の run の prompt に載せる（`RunContext.previous_run`） | [pivot-fix8/retry-reason.md](pivot-fix8/retry-reason.md) |
| violations-all | (b) 1 回の検査が違反を全部返す（`read_document`） | [pivot-fix8/violations-all.md](pivot-fix8/violations-all.md) |
| checkpoint-hold | (d) 規則 6b の候補から次の版を頼んだ root を外す | [pivot-fix8/checkpoint-hold.md](pivot-fix8/checkpoint-hold.md) |
| open-waits | (2) op `open_waits_at_end`（`pilot_end.py`） | [pivot-fix8/open-waits.md](pivot-fix8/open-waits.md) |
| stub-e2e | stub の knob `returned-reasons`、driver の celerisctl の build の撤去 | [pivot-fix8/stub-e2e.md](pivot-fix8/stub-e2e.md) |
| closeout | この記録・runbook・ADR 付記 D5 の実装の補記 | この file |
| repair-1 | review の差し戻しの修復（出典の欠けの隠し方、`last_returned` が上限の質問の run を読む、runbook の `latest_question` の読み方） | この file の「repair-1」 |
| hide-narrow | (b) 置き換えた要素の違反を、同じ要素の他の欄を読む規則だけ要素ごと隠す（`reads_element`） | [pivot-fix8/hide-narrow.md](pivot-fix8/hide-narrow.md) |
| cap-marks | (2) `pilot_end` の印を Rust の文の正本に結ぶ試験 | [pivot-fix8/cap-marks.md](pivot-fix8/cap-marks.md) |
| closeout2 | 旧い欄名の文書の直し、この記録の更新、提出時の検査 | この file の「closeout2」 |

## 実装前 brief（task 全体）

1. 根本原因:
   - (a) worker の run の env（`RunAdapterPrep`）に PATH が無かった。launcher は celerisctl を build せず、run の中の `celerisctl` は daemon が
     継いだ PATH（8 回目は `~/.local/bin/celerisctl` → 本番 release）に解決した。症状は書き手の `celerisctl strategy check` の
     `unrecognized subcommand 'strategy'`（exit 2）。
   - (b) 返した理由は前回の run の `WorkerFinished.outcome` の文にだけ残り、次の run の prompt に入らなかった。文書の検査は serde の最初の
     誤りで止まった。
   - (c) 返しが `max_retries` に達すると認可の問い（`returned_cap_question`）になり、代役は答えない。(a)(b) で返しが続いたため上限に達した。
   - (d) 次の版の文書 task は失敗した root の子に起票される。その v2.json が旧 root の subtree の文書として読めると旧 root に途中評価の
     trigger が立ち、規則 6b が規則 9b の待ちより先に評価を出し、評価が escalate だけを許した。
   - (2) 試行の終わりの raw は決定の行（op `open_decisions_at_end`）だけで、決定でない待ち・最後の問い・返した理由・受信箱の件が残らなかった。
2. 責務 owner: (a) `crates/task-dispatch/src/dispatcher/worker_task.rs`（`RunAdapterPrep`・`run_worker`）と `crates/task-worker/src/adapter.rs`
   （`AdapterSettings::apply_env`）、launcher `scripts/dev/long-horizon-pilot-llm.sh` と `scripts/dev/long-horizon-pilot/worker_env_probe.py`。
   (b) `task_core::decision`（返した文の書式）、`crates/task-dispatch/src/previous_run.rs`、`crates/task-worker/src/claude_code/prompt/previous_run.rs`、
   `task_core::strategy`（`read_document`・`hint`）。(d) `control-ts/src/domains/project_controller.ts` の規則 6b。(2) `driver.py` の
   `Trial.finish`・`main` と `scripts/dev/long-horizon-pilot/pilot_end.py`。
3. 既存の再利用先: `path_with_first`（CoS の run の PATH の組み立てを task-worker に移して共有）、`returned_outcome` の書式、前回の run の節
   （旧 `previous_check_failure_lines` を置き換え）、`hint::FIELDS`・`locate::field_path`、規則 9b の `replanOf`・snapshot の `continues_root_ids`、
   API の `TaskDetail.waits`・`latest_question`・`runs[].outcome_text` と `GET /api/v1/inbox/items`。
4. 選択肢: 各 unit の記録と ADR 付記 pivot-fix8 の「却下した案」。主なもの: PATH を env として重ねる案は adapter の PATH を上書きした（回帰を
   試験で検出）ので dir だけを渡す形にした。`RunContext` に欄を足す案は欄の閾値 40 を超えるので `interrupt` と 1 欄にまとめた。旧 root の trigger の
   計算から次の版の文書を外す案は走っている root の反証の trigger まで変わるので、規則 6b の候補の条件にした。driver が一時 DB から待ちを組み立てる
   案は `task_ops::wait` との二重の実装になるので API の値を写した。
5. 新しい状態・分岐・fallback・port: `RunAdapterPrep.path_first`・`AdapterSettings.path_first`（run ごとの設定）、`RunContext.previous_run`
   （`interrupt` を移した 1 欄）、規則 6b の条件 `nextVersionAsked`、launcher の分岐 1 つ（`--harness` が stub でなければ事前の確認）、op `open_waits_at_end`
   の欄ごとの `error`、stub の knob の値 `returned-reasons`。DB の列・event の種類・fallback・新旧の切替 flag は無い。
6. 撤去対象: `cos_chat/launch.rs` の `path_with_first`、`WorkUnitPromptContext.previous_check_failures`・`previous_check_failure_lines`・
   `previous_check_failures_section`・`RunContext.interrupt`、`parse_document`、`Trial.note_open_decisions_at_end`、driver の `build_celerisctl`・
   `--celerisctl`・`strategy_check_cmd` と stub の `--strategy-check`、preamble の「次の run の前置きに理由は載りません」。
7. 不変条件: local の host の worker の run の PATH の先頭は daemon の exe の dir で 1 回だけ、Remote・コンテナの run には足さない。返された run の
   次の run の prompt に理由の全部が載る。1 回の検査が分かる違反を全部返す。次の版を頼んだ review 不合格の root は評価に出ない。試行の終わりの op は
   1 行で、daemon の停止と一時 DB の削除の前に書く。代役の照合・`collect_usage`・`pilot_gate.py` の数え方・runbook の既存の条件は変えない。
   試験は下の「原因の位置と再現の試験」。

## 原因の位置と再現の試験

code の位置は直す前の木（unit adr の基準）の file:line。詳細は [pivot-fix8/adr.md](pivot-fix8/adr.md)。どの試験も LLM 0。

| 原因 | code の位置（直す前） | 再現の試験（直す前の command と exit） | 直した後 |
|---|---|---|---|
| (a) worker の PATH | `scripts/dev/long-horizon-pilot-llm.sh:124-125`（build に celerisctl が無い）、`crates/task-dispatch/src/dispatcher/worker_task.rs:16-31`・`:42-70`（`RunAdapterPrep` に PATH が無い）、`cos_chat/launch.rs:51-68`（PATH の先頭に exe の dir を置くのは CoS の run だけ）、`driver.py:650-668`（stub は直の path） | `cargo nextest run -p task-dispatch --lib -E 'test(worker_strategy_check_)' --no-fail-fast` → exit 100（6 件中 3 件失敗。内の試験は `unrecognized subcommand 'strategy'`・exit 2）。run 1 の実装の回帰は `worker_strategy_check_task_run_keeps_the_adapter_env_path` が exit 100 で検出 | 同じ試験 7 件 exit 0（unit worker-env） |
| (a) launcher の事前の確認 | 同上（launcher は確かめずに試行を始めた） | `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_worker_env_probe.py` → exit 1（4 件とも失敗。`test_worker_strategy_check_*`） | 同じ command exit 0（4 件 OK、unit launcher-check） |
| (b) 返した理由が次の run に無い | `crates/task-core/src/decision.rs:664-672`（理由は outcome の文だけ）、`run_settlement/task_run.rs:242-257`・`run_settlement/work_unit.rs:286-305`、`dispatcher/work_units.rs:1913-1945`（前回の run の節は WU の check の不合格だけ） | `cargo nextest run -p task-dispatch -E 'test(/returned_reason_next_run_/)'` → exit 100（atomic と leaf の 2 件とも失敗） | 同じ試験 exit 0（unit retry-reason） |
| (b) 違反が 1 件ずつ | `crates/task-core/src/strategy/mod.rs:650-660`・`:690-`（serde の最初の誤りで止まる） | `cargo nextest run -p task-core -E 'test(returned_reason_next_run_all_violations_)'` → exit 100（4 件中 2 件失敗）、`cargo nextest run -p celerisctl -E 'test(returned_reason_next_run_all_violations_)'` → exit 100 | task-core・celerisctl・task-ops・task-api の 137 件 exit 0（unit violations-all） |
| (c) 上限で認可の問い | `run_settlement/task_run.rs:250-253`、`execution_scheduler.rs:120-125`（`returned_cap_question`）、`driver.py:477`（`APPROVAL_SUBJECT`）・`:1312` | 無し（動きを変えない。下の「(c) の扱い」） | — |
| (d) 旧 root の途中評価 | `control-ts/src/domains/project_controller.ts:947-972`（規則 6b）・`:1205-1212`（規則 9 の依頼文）・`:818-836`（規則 1d の escalate）、`crates/task-ops/src/project_snapshot.rs:755-800`、`crates/task-core/src/parent_checkpoint.rs:390-418`・`:1154-1177` | control-ts で `corepack pnpm@12.6.0 exec vitest run src/domains/project_controller.test.ts -t checkpoint_during_next_version` → exit 1（2 件失敗）。`cargo nextest run -p task-dispatch -E 'test(checkpoint_during_next_version)'` → exit 100（文書 task の間に `pc/checkpoint/evaluate`） | 同じ試験 exit 0（unit checkpoint-hold） |
| (2) 決定でない待ちが raw に無い | `driver.py` の `Trial.finish`（決定の行だけ）と `main`（記録が `trial.stop()` の後） | `cd scripts/dev/long-horizon-pilot && python3 -I test_driver_standin.py` → exit 1（38 件中 8 件失敗。`open_waits_at_end_` の 7 件と順の検査） | 同じ command exit 0（38 件 OK、unit open-waits） |

試験名の接頭辞: `worker_strategy_check_`（Rust 7 件・launcher 4 件）、`returned_reason_next_run_`（task-dispatch 2 件・task-core 6 件・celerisctl 1 件）、
`checkpoint_during_next_version_`（control-ts 3 件・task-dispatch 1 件）、`open_waits_at_end_`（Python 7 件）。

### (c) の扱い

(c) は直していない。代役の照合（`APPROVAL_SUBJECT` と答える条件）を広げず、認可の問い（「書き直しを続ける／分割し直す／中止」）に代役を答えさせない
（task の禁止事項）。8 回目の (c) は、(a) で書き手が検査を流せず (b) で理由も届かず、同じ誤りで返しが続いた結果である。この task は (a)(b) を直し、
書き手が 1 回の返しで直せるようにした。stub の knob `returned-reasons` では、違反 3 件の 1 回の返しの後、2 回目の run が理由の名指した欄を埋めて
検査 exit 0 になった。上限の問いが出たときの止まり方は変わらない（runbook の「返しの上限の質問」の項）。

## (d) の調査（trigger の種類と escalate の理由）

raw（8 回目の s2）・会話記録・code で調べた。詳細は [pivot-fix8/adr.md](pivot-fix8/adr.md) の (d)。

- raw で確かめたこと: s2 の phase は 127.1 秒 `waiting`（root failed）→ 708.5 秒 `active` → 732.6 秒 `blocked`。rules は `pc/outcome-open`・
  `pc/review-failed/strategy-replan`・`…/waiting` 3 回・`pc/checkpoint/evaluate`・`pc/checkpoint/act`。facts の `questions` は
  `checkpoint:01M9Z06T45VM0QFHC3K1K9CAG1` の 1 件。費用が 0 でない reviewer の run は 708 秒の 1 本（途中評価の run）。op `open_decisions_at_end` の
  `decisions` は `[]`（問いは決定の行でなく controller の escalate の notice）。
- trigger の種類: `refute` と推定する。文書 task は旧 root の子なので v2.json は旧 root の subtree の文書になる。1・2 回目の返しの文書は serde で
  読めない誤りで trigger に数えられず、3 回目の返し（`actor.id`、serde の後の検査）のとき初めて読めた。675 秒の書き手の run の直後、697〜708 秒に
  評価が起きたことと合う。
- escalate の理由: 評価の記録は `checked`（受信箱の notice の本文）。表で escalate だけが許されるのは「next `ask_human`」か「verdict `off_track`・
  `unknown` と next `continue`」の 2 つ。
- 未確認: 評価の判断の行の `triggers`（raw に無く、一時 DB は消えた）。`budget` が同時に立っていたか。`child_failed`・`children` が立っていなかったか
  （文書 task は 730 秒にも run を始めているので終端でなかったと推定）。escalate が上の 2 つのどちらだったか（評価の記録は一時 DB の中にあり、
  途中評価の run の会話記録は `~/.claude/projects/` の s2 の dir に無い）。
- 直し方は trigger の種類によらない（ADR 付記 D3）。control-ts の試験は `refute`・`children`・`child_failed`・`budget` の 4 種で確かめた。

## 選んだ直し方と ADR

[ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の「付記 2026-12-16（pivot-fix8）」D1〜D5。

- D1（(a)）: launcher の build に celerisctl を足し、local の host の worker の run の PATH の先頭に daemon の exe の dir を置く。置き場は
  `AdapterSettings::path_first`（各 adapter の `apply_env` が実効の PATH の前に置く）。stub も PATH の celerisctl を使う。
- D2（(b)）: 返した理由を前回の run の節で次の run に渡し、1 回の検査で分かる違反を全部返す。付記 pivot-fix4 D4 は、返し方（決定にせず書き手の
  次の run に返す・retry の数え方・上限の問い）を変えず、理由の届け先に前回の run の節を足した。理由: D4 は「書き手は出す前に check で直す」前提で
  理由を outcome の文にだけ書いたが、8 回目は (a) で check が流せず、outcome は prompt に入らないので書き手が同じ誤りを繰り返した。
- D3（(d)）: 規則 6b の候補から、review 不合格で終わり規則 9b が次の版を頼んだ root（試行 2 の root の `continues_root_ids` に入った root を含む）を外す。
- D4（(a)）: 事前の確認は、試行と同じ build・同じ起動の形の一時 daemon の LLM 0 の worker の run で行い、API で結果を読む。
- D5（(2)）: op `open_waits_at_end`。closeout で実装の補記を足した（下の「ADR の付記の直し」）。

## control-ts の試験と型検査

unit checkpoint-hold が control-ts を変えた（`project_controller.ts`・`project_controller.test.ts`）。版 12.6.0 は `control-ts/package.json` の `packageManager`。

| command | 時点 | 結果 |
|---|---|---|
| `corepack pnpm@12.6.0 exec vitest run src/domains/project_controller.test.ts -t checkpoint_during_next_version`（control-ts で） | 直す前（規則 6b を戻した木） | exit 1、2 failed / 1 passed |
| `corepack pnpm@12.6.0 -C control-ts typecheck` | unit checkpoint-hold の提出時 | exit 0 |
| `corepack pnpm@12.6.0 -C control-ts test` | unit checkpoint-hold の提出時 | exit 0（vitest 6 file・187 passed、node --test 47 pass） |
| 同じ 2 つ | closeout の提出時の HEAD | 下の「提出時の検査」 |

## stub の手順（LLM 0）

段 verify の統合（integrate-verify）の検査と unit stub-e2e で流した。`$d` は `mktemp -d "${TMPDIR:-/var/tmp}/pf8-stub.XXXXXX"` の dir。

| knob | command | 結果 |
|---|---|---|
| `returned-reasons` | `LONG_HORIZON_PILOT_STUB_PIVOT=returned-reasons bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"` | integrate-verify: launcher exit 0・184 秒、`test-strategy-pivot-stub: OK knob=returned-reasons`。unit stub-e2e: exit 0・174 秒・`end=achieved` |
| 既定（1） | `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"` | integrate-verify: launcher exit 0・175 秒、`OK knob=1`。unit stub-e2e: exit 0・146 秒・`end=achieved` |
| `free-question` | `LONG_HORIZON_PILOT_STUB_PIVOT=free-question bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"` | unit stub-e2e: exit 0・147 秒・`end=achieved` |

`returned-reasons` で読めたこと（unit stub-e2e）: 1 回の返しに違反 3 件（`source`・`evidence[0].references`・`change_reason`）。返しの直後の controller の判断は
`pc/review-failed/strategy-replan/waiting`（phase waiting）。2 回目の run は `context.previous_run.returned` から 3 欄を名指して埋め、PATH の celerisctl
（`$CARGO_TARGET_DIR/debug/celerisctl`）で検査 1 → 0。代役が `strategy-approve-v2` を approve、試行 2 の root、o1 reached。どの knob も rules に
`pc/checkpoint/*` が無く、`stub_cos_v2` から試行 2 の root まで phase は blocked にならない。op `open_waits_at_end` は op `end` の直前
（tasks 0 件、inbox は試行 1 の root の失敗の件 1 件）。

場面の有効性: 規則 6b の条件を作業ツリーで外して `returned-reasons` を流すと exit 1・`end=blocked`（rules に `pc/checkpoint/evaluate`・`pc/checkpoint/act`、
facts の questions に `checkpoint:<判断 id>`。8 回目の s2 と同じ止まり方）。commit はしていない。

launcher の事前の確認（unit launcher-check）: `env -u CELERIS_RUN_ID bash scripts/dev/long-horizon-pilot-llm.sh --harness config-stub --out "$TMPDIR/cs-out.XXXXXX" --cases C11 --arms new --state-root "$TMPDIR"`
→ exit 0・52 秒。stderr に `worker strategy check: ok (task … run … resolved $CARGO_TARGET_DIR/debug/celerisctl, exit 0)` が試行の行より前に出た。

stub の結果は simulated で、実 LLM の有効性に数えない。

## 受け入れ条件ごとの結果

task の受け入れ条件（最終レビューの番号）:

- 条件 0（変更した crate の試験と clippy・fmt）:
  - 段 fix の統合（integrate-fix）の `bash scripts/dev/test-affected.sh`（基準 `git merge-base HEAD main`、14 crate と control-ts）→ nextest
    `9156 tests run: 9156 passed (11 slow), 36 skipped`、script bundle SKIP 0 件。
  - 段 verify の統合（integrate-verify、code はこの後変わっていない）の同じ検査 → `9156 tests run: 9156 passed (18 slow), 36 skipped`。
  - clippy・fmt と提出時の検査: 下の「closeout2」の節（最新）と「提出時の検査（closeout、repair-1 と段 fix2 の前）」。
- 条件 1（再現の試験の名前）: 上の「原因の位置と再現の試験」。4 つの接頭辞の試験がある。
- 条件 2（保護する file と `APPROVAL_SUBJECT` の行）: 下の「提出時の検査」の保護する file の検査。
- 条件 3（文書の link・ADR の番号・進捗の索引）: 下の「提出時の検査」。
- 条件 4: (a)〜(d) の位置と試験・(d) の調査と未確認・worker の run と launcher・返した理由と違反の全部・旧 root の評価と `strategy-approve-v2`・
  終わりの op・代役の照合と数え方・ADR の付記・runbook・control-ts・stub・本番への移行は、この記録の各節。`strategy-approve-v2` が代役の答えられる形で
  開くことは、dispatcher の `checkpoint_during_next_version_failed_root_is_not_evaluated_and_approval_reaches_the_stand_in`（driver の `APPROVAL_SUBJECT` を
  python3 で import して照合）と stub の 3 つの knob で確かめた。

この WorkUnit の条件:

- 条件 0: この記録に brief・原因の位置と再現の試験・(d) の調査・stub の command と exit・本番への移行・提出時の検査がある。
- 条件 1: runbook の追記（下の「runbook の追記」）。既存の条件は消さず弱めていない。
- 条件 2: 下の「提出時の検査」。

## 提出時の検査（closeout、repair-1 と段 fix2 の前）

最新の提出時の検査は下の「closeout2」の節にある。この節は closeout の提出時の HEAD で実行した（この表を書き足す commit の直前の HEAD。差はこの表の行だけで、文書の 3 検査と範囲の check は表を足した後にも流し直した）。
closeout の差分は文書 3 file だけで、`test-affected.sh`（基準 `$CELERIS_WU_BASE`）の Rust の対象は無い。計画の check の順に並べる。

| command | 結果 |
|---|---|
| `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check` | exit 0（`check-doc-links: ok`、`check-adr-numbers: ok (496 files)`、`progress-index --check: ok`） |
| 記録と runbook の grep（`本番への移行`・4 つの試験の接頭辞・runbook の `open_waits_at_end`） | exit 0 |
| 保護する file の検査（commit「integrate wu/pivot-fix7 (phase pivot-fix7)」と比べて `APPROVAL_SUBJECT =` の行が同じ、check_outcome.py・oracle・fixtures・pilot_gate.py・approval-item5.json・test_driver_usage.py・goal-loop-eval に差分が無い） | exit 0（出力なし） |
| 同じ基準で `tests/fixtures/` の差分と、driver.py の差分の `def collect_usage`・`APPROVAL_SUBJECT` の行 | どちらも該当なし（grep exit 1） |
| `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -k open_waits_at_end` | exit 0（7 件 OK） |
| `bash scripts/dev/test-affected.sh` | exit 0（186 秒。「試験対象の変更なし（docs のみ等）」、repo-health verdict=pass・fail_grade 0・new 0（worsened 3 は optional の警告）、検査器の試験 126 件 OK） |
| `cargo clippy --workspace -- -D warnings` | exit 0（73 秒） |
| `cargo clippy -p task-core -p task-ops -p task-dispatch -p celerisctl --all-targets -- -D warnings` | exit 0（104 秒） |
| `cargo fmt --all -- --check` | exit 0（差分なし） |
| 範囲の check（`sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path を計画の正規表現に当てる） | exit 0（変更 path は ADR・この記録・runbook の 3 つ） |
| `corepack pnpm@12.6.0 -C control-ts install --offline --frozen-lockfile` の後、`corepack pnpm@12.6.0 -C control-ts typecheck` | exit 0（`tsc --noEmit`。この worktree に node_modules が無く、install の前は `ERR_PNPM_VERIFY_DEPS_BEFORE_RUN` で exit 1） |
| `corepack pnpm@12.6.0 -C control-ts test` | exit 0（vitest 6 file・187 passed、node --test 47 pass・0 fail） |

runbook の op `open_waits_at_end` の読み方の one-liner は、欄をそろえた手書きの ops の JSON に当てて exit 0 で行が出ることを確かめた（実 daemon の raw ではない）。

## runbook の追記

[runbook](runbook.md) の『pivot の再試行』に足した。既存の確認と条件は残した。

- 上限と費用の累計: 2026-12-17 の既知の累計 34.4268972 USD（30.5863872 + 8 回目の 3.84051）、残り 25.5731028 USD（12 USD 以上）。上限は変えていない。
- 実行前の確認 1: 8 回目の止まり (a)〜(d) と、この task が直したもの・直していないもの（(c)）。
- 実行前の確認 4: pivot-fix8 の変更が branch にあることを見る行（合わせて 28 行）。
- 実行前の確認 6（新規）: launcher の事前の確認。LLM 0 の `--harness config-stub` で `worker strategy check: ok` の行と path を確かめ、実 LLM の
  起動でも同じ行が試行の行より前に出ること。`worker strategy check failed (real LLM not started)` と exit 1 なら流さない。
- 実行前の確認 7（新規）: stub の手順を knob `returned-reasons` で流し、exit 0 であること。
- 流した後に見るもの: op `open_waits_at_end` の読み方（終端でない task の `status`・`attempts`・`waits`・`latest_question`・`last_returned` と `inbox`）。
  op `open_decisions_at_end` の位置の文を「op `end` の前で、間は op `open_waits_at_end` だけ」に直した（op の並びが変わったため。条件は弱めていない）。
  合否の条件は足していない。

## ADR の付記の直し

付記 pivot-fix8 D5 の文は「`GET /api/v1/tasks?project=` の一覧の行の `waits`」「最後の run の outcome から返した理由」「受信箱の件（id・kind・題・source）」と
書いていた。実装（unit open-waits、`pilot_end.py`）は次のとおりで、D5 に「実装の補記（closeout）」を足した:

- 一覧（`status` で終端でないものに絞る）は task の id を得るだけに使い、`status`・`attempts`・`waits`・`latest_question` は task ごとの
  `GET /api/v1/tasks/{id}`（`TaskDetail`）から写す。
- 返した理由は、`TaskDetail.runs` のうち返しの印を持つ最後の run（最後の run とは限らない）の outcome の「。理由: 」の後ろ。
- 受信箱は `GET /api/v1/inbox/items?project=<案件>` の `items` を欄を選ばずにそのまま写す。
- controller の escalate の問い（`project_controller:escalate:<案件>:<問いの key>` の notice。`dispatcher/project_wake.rs` の `open_escalation`）は通知
  （`GET /api/v1/notifications`）に出る notice で、受信箱の件ではない。このため `inbox` には入らない。controller の問いは facts の `questions` と ops の `rules`
  で読む。unit stub-e2e の未解決事項（規則 6b を外した試行の `inbox` に `checkpoint:<判断 id>` の件が無かった）はこれで説明がつく。件の作成の遅れではない。

D1〜D4 は各 unit が実装の補記を書き足しており、実装との食い違いは見つからなかった。

## 本番への移行

本番の config・DB・daemon は変えていない。実 LLM の run も起こしていない。config の書き換えと DB の migration は要らない。

- release に含まれると変わること:
  - 本番の local の host の worker の run（task の run と WU の run）の PATH の先頭が、daemon の release の dir（`celeris` と `celerisctl` のある `bin/`）になる。
    CoS の run と同じ dir である。`[harness.<id>] env` に `PATH` があれば、その PATH の前に置く（adapter の道具の dir は残る）。Remote・コンテナの run の
    PATH は変わらない。
  - 返された run の次の run の prompt に節「前回の run が返された理由」が載る。WU の check の不合格の行も同じ節に載る（旧い節「前回の run の check の不合格」は無くなる）。
  - 戦略の文書の検査（dispatcher の承認の要求の検査と `celerisctl strategy check`）は、分かる違反を 1 回で全部返す。
  - control-ts の規則 6b は、規則 9b が次の版を頼んだ review 不合格の root を途中評価に出さない。
  - 既に開いている決定・記録済みの events は変わらない。
- config の変更: 無し。消した config 欄も無い。
- 人が見る確認（昇格の後）:
  1. local の host の worker の run の中で `command -v celerisctl` が release の `bin/celerisctl` を指し、`celerisctl strategy check --help` が exit 0 になること
     （戦略の文書 task の書き手の run の会話記録か、run の evidence で見る）。
  2. CoS の run の PATH は今までと同じ（CoS の run は `cos_run_env` のまま）。
  3. 本番の案件で controller が `pc/checkpoint/evaluate` を出す場面（走っている root の評価）が今までどおり起きること。外れるのは規則 9b が次の版を頼んだ root だけ。
- pilot（非本番）の launcher・driver・stub の変更は本番の経路に無い。
- 昇格の判断は人が行う。この task は昇格していない。

## repair-1（review の差し戻しの修復）

review（reviewer の run 01MA127PH22N2FKHF7RVAJW0MZ）の不合格の 2 点を直した。

1. 同じ要素で serde の必須の欄と意味の検査だけが見る欄が一緒に欠けると、意味の違反が次の返しに回った（例 `evidence[0]` の `observed_at`・`source`・
   `references`。1 回目は `observed_at` だけ）。原因は `task_core::strategy::hidden_by` が、例に置き換えた欄を含む要素の下の意味の違反を規則によらず全部
   隠したこと。出典の欠け（`Rule::SourceMissing`、`check_sources`）は違反の path の欄の有無と参照が引けるかだけを読み、同じ要素の他の欄の値を読まない。
   そこで出典の欠けだけは置き換えた欄の下と上だけを隠すようにした（他の規則は今までどおり要素の下を隠す）。この分岐は段 fix2 の hide-narrow が
   規則ごとの判定 `reads_element` に置き換えた（下の「段 fix2」）。試験
   `returned_reason_next_run_all_violations_same_element_serde_and_source_missing`（task-core、`strategy/tests/violations.rs`）が、1 回の検査で
   `evidence[0].observed_at`（Shape）・`evidence[0].source`・`evidence[0].references`（SourceMissing）の 3 件を確かめる。直す前の code では
   reviewer の確かめたとおり `observed_at` の 1 件だけになる（直す前の code でこの試験を build して流してはいない）。
2. op `open_waits_at_end` の `last_returned` が、retry の上限の質問で止まった文書 task で 1 つ前に返された run の理由を返した（上限の質問
   `execution_scheduler::returned_cap_question` は返しの印を含まない）。`pilot_end.last_returned` は上限の質問の run も返した run として読み、
   理由を「返した理由: 」と「。書き手は出す前に」の間から取る。試験 `test_open_waits_at_end_blocked_with_a_question_blocked_task` などの問いの文を実物の
   書式（接頭辞 `question: ` を除いた API の値）に直し、期待を R3（上限の質問の run）にした。`max_retries = 0`（返した run が上限の質問だけ）の試験
   `test_open_waits_at_end_last_returned_cap_question_without_an_earlier_return` を足した。直す前の `pilot_end.py`（HEAD の版）では 39 件中 6 件が落ちる
   （上の 2 件と、同じ行を見る open_waits_at_end の 4 件）。
3. runbook の 281・431 行と、この記録の未解決事項の「`latest_question` が `question: ` で始まる」を直した（API の `latest_question` と `runs[].outcome_text`
   は接頭辞を除く）。ADR の付記 pivot-fix8 の D2 と D5 の実装の補記にも 1・2 を書き足した。

| command（提出時の HEAD で実行） | 結果 |
|---|---|
| `cargo nextest run -p task-core -E 'test(/strategy/)'` | exit 0（71 passed） |
| `python3 -m unittest test_driver_standin`（`scripts/dev/long-horizon-pilot` で） | exit 0（39 件 OK）。HEAD の `pilot_end.py` では 6 件 FAIL |
| `python3 -m unittest test_stub_cos`（同上） | exit 0（OK） |
| `cargo clippy -p task-core --all-targets -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check` | exit 0 |
| `bash scripts/dev/test-affected.sh`・`cargo clippy --workspace -- -D warnings` | この run では流していない（run の壁時計 1800 秒に収まらない。final review の criterion 0 が流す） |

## 段 fix2（hide-narrow・cap-marks）

repair-1 の後の最終 review は条件 2 の判定 command の spawn の失敗（下の未解決事項）で落ちた。計画 v3 で段 fix2 と段 close2 を足した。

- hide-narrow（[pivot-fix8/hide-narrow.md](pivot-fix8/hide-narrow.md)）: `task_core::strategy::hidden_by` の隠す範囲を規則ごとに決め直した。全部の `Rule` を
  書く match `reads_element` が「並びの要素の中の違反を同じ要素の他の欄から決めるか」を返し、決める規則（`Shape`・`Limit`・`UnsupportedClaim`・
  `RefuteRemoved`・`RevisitRejected`）だけを要素ごと隠す。`SourceMissing`・`Stale`・`OtherProject` は置き換えた欄の下と上だけを隠す。規則ごとの扱いと
  理由の表は ADR の付記 pivot-fix8 D2 の末尾の「D2 の補記（hide-narrow）」にある。直す前は
  `returned_reason_next_run_same_element_serde_stale_and_other_project` が exit 100 で落ちた（`OtherProject`・`Stale` の 2 件が隠れた）。直した後は
  `cargo nextest run -p task-core -E 'test(/strategy/)'` が exit 0（73 passed）。守りの試験 `returned_reason_next_run_all_violations_rules_reading_the_element_stay_hidden`
  は例の値への違反が返らないことを確かめる。
- cap-marks（[pivot-fix8/cap-marks.md](pivot-fix8/cap-marks.md)）: `test_driver_standin.py` に `test_open_waits_at_end_marks_match_rust_sources` を足した。
  `pilot_end.last_returned` の印（`CAP_MARK`・`CAP_REASON_SEP`・`CAP_REASON_END`・`REASON_SEP`）と driver の `RETURNED_MARK` が、Rust の
  `returned_cap_question`・`RETURNED_PREFIX`・`returned_text` の文と同じことを確かめる。印は全て一致しており、`pilot_end.py` と `driver.py` は変えていない。
  印を 1 文字変えた 7 通りで試験が exit 1 になることを確かめ、元に戻した。`python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` は exit 0（40 件 OK）。

## closeout2

- `docs/ops/dag-fault-comparison.md` の独立 grader の節の旧い欄名 `previous_check_failures` を、run の文脈の `previous_run.check_failures` と prompt の節
  「前回の run が返された理由」に直した（`crates/task-worker/src/protocol.rs` の `PreviousRunContext.check_failures` と `claude_code` の試験の見出しで確かめた）。
  `grep -rn previous_check_failures docs/` は 0 件。ADR・進捗の歴史の記録にある旧い名は、当時の記録なので直していない。
- runbook は repair-1 の後の読み方（`latest_question` は接頭辞 `question: ` を除く、`last_returned` は上限の質問の run も読む）と照らし、食い違いは
  見つからなかったので変えていない。
- code は変えていない。

### 提出時の検査（closeout2）

closeout2 の提出時の HEAD（commit「pivot-fix8 closeout2: 旧い欄名 previous_check_failures の文書を直し、記録に repair-1・段 fix2・未解決事項を書く」）で
実行した。この表を書き足す commit の差はこの記録だけで、文書の 3 検査と範囲の check は表を足した後にも流し直した。基準は `$CELERIS_WU_BASE`。

| command | 結果 |
|---|---|
| `bash scripts/dev/test-affected.sh` | exit 0（213 秒。「試験対象の変更なし（docs のみ等）」、repo-health verdict=pass・fail_grade 0・new 0（worsened 3 は optional の警告）、検査器の試験 126 件 OK） |
| `cargo clippy --workspace -- -D warnings` | exit 0（66 秒） |
| `cargo fmt --all -- --check` | exit 0（差分なし） |
| `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check` | exit 0（`check-doc-links: ok`、`check-adr-numbers: ok (496 files)`、`progress-index --check: ok`） |
| `grep -rn previous_check_failures docs/` | 0 件（grep exit 1） |
| この記録の grep（`本番への移行`・4 つの試験の接頭辞・`exec failed: io error: No such file or directory (os error 2)`・`hide-narrow.md`・`cap-marks.md`・`repair-1`） | exit 0 |
| 4 つの接頭辞の grep（`crates/`・`control-ts/`・`scripts/dev/long-horizon-pilot/`。final review の条件 1 と同じ形） | exit 0（4 つとも見つかる） |
| 保護する file の検査（commit「integrate wu/pivot-fix7 (phase pivot-fix7)」と比べて `check_outcome.py`・`pilot_gate.py`・`tests/fixtures/`・`approval-item5.json`・`test_driver_usage.py`・`scripts/dev/goal-loop-eval/` の `git diff --exit-code`） | exit 0（差分なし） |
| driver.py の `^APPROVAL_SUBJECT` の行を同じ基準と比べる（`diff`） | exit 0（文は同じ。行番号は 477 → 479 に動いた） |
| `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` | exit 0（40 件 OK、26 秒）。1 回目は他の検査と同じ Bash の呼び出しの中で、その呼び出しの 2 分の打ち切りで止まった（どこで時間を使ったかは未確認）。単独で流し直した結果がこの行 |
| 範囲の check（`sh "$CELERIS_WU_SCOPE_PATHS"`） | 変更 path は `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix8.md` と `docs/ops/dag-fault-comparison.md` の 2 つ |

`cargo nextest run --workspace` などの全体の試験は release gate だけで流す規則なので流していない。code を変えていないので、test-affected の Rust の対象は無い。

## repair-2（review の差し戻しの修復）

review（reviewer の run 01MA1GG242BQ41XFD7WNF2S2W9）の不合格: 試行が op `end` の前に例外で抜けると、op `open_waits_at_end` が raw に残らなかった。
`main` の `finally` の `note_open_at_end()` は op を memory の ops に足し、200 字で切った行を stdout に出すだけで、`<out>/ops/<trial>.json` を書く
`collect()` は `Trial.run()` の最後でしか呼ばれない。launcher は落ちた試行の log（`$work/$name.log`）を写さずに止まり、`$work` は終わりに消える。
pivot-fix7 の `open_decisions_at_end` も同じ形だった。

- `driver.py` の `main`: `trial.run()` が例外（`die` の `SystemExit` を含む）で抜けたときだけ、daemon の停止・一時 DB の削除の前に
  `pilot_end.save_ops_at_exit` を呼ぶ。`run()` が最後まで走った試行は今までどおり `finish` が 2 つの op を書き、`collect` が `<out>/ops/<trial>.json` を書く
  （`wait_end` の出口は全て `finish` か `die`）。driver.py は 2000 行のまま（閾値）。
- `pilot_end.save_ops_at_exit`: `Trial.note_open_at_end` の後に ops の全文を `<out>/ops/<case>-<arm>-s<seed>.at-exit.json`（schema
  `celeris.long-horizon-pilot-ops-at-exit/1`）に書く。`note_open_at_end` が投げても書く。
- `long-horizon-pilot-llm.sh`: 落ちた試行の driver の log も `<out>/ops/<case>-<arm>-s<seed>.log` に写してから止まる。
- runbook の op `open_waits_at_end` の節の「例外で `main` を抜けた試行では、op は daemon の停止の前に driver の log に出る」を、at-exit の file で読む
  書き方に直した。ADR の付記 pivot-fix8 D5 に「実装の補記（repair-2）」を足した。
- 試験（`test_driver_standin.py`）: `test_open_waits_at_end_exception_exit_writes_before_trial_stop` に、`trial.stop()` の時点で at-exit の file があり、
  ops の全文（200 字を超える `open_waits_at_end` の行を含む）が載ることの確認を足した（memory の順だけを見る形では、file に書かない退行を検出できない）。
  `test_open_waits_at_end_exception_exit_writes_the_file_when_the_api_read_raises`（`note_open_at_end` が投げても書く）と
  `test_open_waits_at_end_normal_exit_writes_no_at_exit_file`（最後まで走った試行は書かない）を足した。直す前の `driver.py`（repair-2 の前の HEAD の版）と
  新しい試験では 42 件中 3 件が落ちる（FAIL 2・ERROR 1）。

| command（repair-2 の commit の HEAD で実行） | 結果 |
|---|---|
| `python3 -m unittest test_driver_standin test_stub_cos`（`scripts/dev/long-horizon-pilot` で） | exit 0（90 件 OK） |
| `bash scripts/dev/long-horizon-pilot/test-launcher-refusals.sh` | exit 0（7 refusals, cargo not started） |
| `bash scripts/dev/test-affected.sh` | exit 0（368 秒。repo_health_gate all checks passed。Rust の crate の変更は無い） |
| `cargo clippy --workspace -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check` | exit 0 |
| 保護の検査 2 件（pivot-fix7 の統合の commit を基点・`git merge-base HEAD celeris/01M985CY47M9DDTT43VJNZPJYG` を基点） | 両方 exit 0 |
| 範囲の検査（WU ごとの正規表現） | どれか 1 つで全 file を覆うものは無い。stub-e2e の正規表現は runbook.md だけが外れ、closeout の正規表現は script 4 件が外れる。変えた 6 file は全て repair-2 の変更してよい範囲の中 |

## 未解決事項

- task の branch は main を取り込んでいない。`cargo clippy --workspace --all-targets -- -D warnings` は、この task が変えていない試験の code の既存の指摘
  13 件（`crates/campaign` 3・`crates/celeris` 3・`crates/task-api/tests` 5・`crates/task-worker` 2）で exit 101 になる。main は commit
  「clippy-tests fix: cargo clippy --workspace --tests -- -D warnings の 21 件の指摘を直す（#[allow] は使わない）」などで直している。main の取り込みは
  親の task（real-llm-loop）が行う。この task の検査は `cargo clippy --workspace -- -D warnings` と task-core・task-ops・task-dispatch・celerisctl の
  `--all-targets` にした。
- (d) の trigger の種類と評価の next は未確認のまま（上の「(d) の調査」）。
- (c) の上限の問いで止まる動きは残る。書き手が 1 回の返しで直せない文書を出し続ければ、9 回目でも上限まで待つ。そのときは op `open_waits_at_end` の
  文書 task の行（`status` blocked、`latest_question` が上限の質問の文（API は接頭辞 `question: ` を除く）、`last_returned` が上限の質問の run とその理由）で読める。
- 実 LLM の harness（claude_code の adapter）の worker の run で PATH の先頭を確かめたことは無い（事前の確認は fake の harness の run。PATH を置くのは
  全 adapter で同じ `AdapterSettings::apply_env`）。
- 実 daemon の API の応答で op `open_waits_at_end` の `tasks` が空でない試行はまだ無い（stub は achieved まで進むので 0 件）。
- `scripts/dev/test-affected.sh` の long-horizon-pilot の節は `test_driver_standin.py` と `test_stub_cos.py` を走らせない（unit open-waits の提案 1）。
  cap-marks の試験 `test_open_waits_at_end_marks_match_rust_sources` も、名指しで流さない限り走らない（unit cap-marks の未解決事項）。
- `Limit` と `Shape` の、要素の他の欄を読まない検査（例 証拠の `statement` の長さ、`observed_at` の形）の違反は、同じ要素で serde の必須の欄が
  欠けると次の返しに回る（hide-narrow は規則の単位で分けた。unit hide-narrow の未解決事項）。
- Ctrl-C（SIGINT）で止めた試行の at-exit の file は試験していない。driver は `KeyboardInterrupt` でも `save_ops_at_exit` を通るが、daemon も同じ
  SIGINT を受けるので `open_waits_at_end` の `tasks`・`inbox` は null になりうる。launcher も log を写さずに止まる（runbook の手順どおり手で写す）。
- repair-1 の後の最終 review で、task の条件 2 の command が `exec failed: io error: No such file or directory (os error 2)` で落ちた。同じ command は
  worktree の HEAD で exit 0、04:42 の review でも pass。daemon が spawn した時点の失敗で、原因は未確認。

## 提案

1. driver の op（`open_waits_at_end` か `rules` の欄）に、`pc/checkpoint/evaluate` の判断の `triggers` を写す。次の止まりで trigger の種類を確かめられる
   （unit adr の提案 1）。
2. `scripts/dev/test-affected.sh` の long-horizon-pilot の節に `test_driver_standin.py` と `test_stub_cos.py` を足す（unit open-waits の提案 1）。
3. CoS の chat・triage の run（`cos_run_env`）も `AdapterSettings::path_first` に移し、PATH の組み立ての入口を 1 つにする（unit worker-env の提案）。
4. WU の check の spawn が `pre_exec` の ENOENT で落ちたときに、どの system call と path かを判定文に残す（unit open-waits の提案 3。
   `crates/task-worker/src/db_guard.rs` は sandbox の class）。
5. 最終 review の判定 command の spawn の失敗（上の未解決事項の `exec failed: ... (os error 2)`）を daemon の側で調べる。`review.rs` の
   `exec_check_once` が出す文は `LocalWorkspace::exec`（`crates/task-worker/src/workspace.rs`）の `spawn` の失敗で、command の exit ではない。
   調べる点: (1) spawn の前に作業 dir（`current_dir(self.work_dir())`）があるか、(2) exec ごとの `TMPDIR`（`<workspace>/runs/exec-tmp-*`、作れなければ
   `tempfile::tempdir()`）の作り方と、同じ review の他の判定 command と並んで走るときにその dir・`runs/` が消えないか、(3) `db_guard::launch` の
   `pre_exec`。どの段の ENOENT かを判定文に残す（提案 4 と同じ所。`db_guard.rs` は sandbox の class なので設計 review が要る）。
6. op `open_waits_at_end` に、案件の controller の notice（`project_controller:escalate:*` の開いている件）も写すかを決める。今は facts の `questions` で読める。

## commit（件名）

repair-2:
- `pivot-fix8 repair-2: 例外で抜けた試行の ops を daemon の停止の前に out/ops の at-exit の file に全文で書き、launcher は落ちた試行の log も写す`
- `pivot-fix8 repair-2: 記録に repair-2 と提出時の検査を書く`

closeout:
- `pivot-fix8 closeout: 記録 pivot-fix8.md、runbook の事前の確認と op open_waits_at_end の読み方、ADR 付記 D5 の実装の補記`
- `pivot-fix8 closeout: 記録に提出時の検査の結果を書く`・`pivot-fix8 closeout: 記録の commit の一覧を足す`

adr:
- `pivot-fix8 adr: (a)〜(d) の code の位置と (d) の trigger の調査を記録し、ADR に付記 pivot-fix8 の D1〜D5 を書く`

checkpoint-hold:
- `checkpoint-hold: 規則 9b が次の版を頼んだ review 不合格の root を規則 6b の途中評価に出さない（pivot-fix8 D3）`
- `checkpoint-hold: 次の試行の起票の後も旧 root を評価に出さない条件と、checkpoint_during_next_version_ の試験・既存の e2e の契約の更新`
- `checkpoint-hold record: ADR D3 の実装の補記と進捗 pivot-fix8/checkpoint-hold.md`
- `checkpoint-hold record: test-affected の未完走（検査の枠の待ち）を書く`
- `phase 1: checkpoint-hold の範囲外 all-targets lint 不合格を記録する`
- `phase 1: checkpoint-hold の all-targets の check と範囲の check が両立しないことを記録する`
- `checkpoint-hold close: 計画の check の clippy の直りとこの版の check の結果を記録し、進捗を done にする`

open-waits:
- `pivot-fix8 open-waits repro: open_waits_at_end_ tests fail before the driver writes the op`
- `pivot-fix8 open-waits fix: write op open_waits_at_end from the trial daemon API before op end and before trial.stop()`
- `pivot-fix8 open-waits record: progress and checks`
- `pivot-fix8 open-waits record: clippy at the submitted HEAD`
- `pivot-fix8 open-waits record: the plan's scope check now allows pilot_end.py; checks rerun`
- `pivot-fix8 open-waits record: celeris could not start the scope check (spawn ENOENT); checks rerun`
- `pivot-fix8 open-waits record: name the release without a hash (progress-index --check)`

violations-all:
- `violations-all repro: s2 の形の文書で 1 回の検査が違反を全部返すことの試験を足す（直す前は exit 100）`
- `violations-all fix: 戦略の文書の検査が型の誤りを例に置き換えて読み続け、分かる違反を 1 回で全部返す`
- `violations-all record: 進捗に直し方・直す前と後の証拠・未解決事項を書く`
- `violations-all record: test-affected の結果を足す`
- `violations-all fix: 実行の意図は型の誤りだけを返し、CoS の gate を base に戻す`
- `violations-all record: 再検査の test-affected の結果を足す`
- `violations-all record: 提出 check の結果を記録`

worker-env:
- `pivot-fix8 worker-env: local の host の worker の run の PATH の先頭に daemon の exe の dir を置き、CoS の run と同じ組み立てを共有する`
- `pivot-fix8 worker-env: run の tmp の作成を local_run_tmp に出し、run_worker を伸ばさない`
- `pivot-fix8 worker-env: 記録に test-affected の結果と adapter の PATH を上書きする回帰を書く`
- `pivot-fix8 worker-env: run の PATH は adapter の実効の PATH の先頭に daemon の exe の dir を置く（AdapterSettings.path_first）`
- `pivot-fix8 worker-env: ADR 付記 D1 に path_first の置き場を補記し、architecture-map の行を直す`
- `pivot-fix8 worker-env: path_first と path_with_first の試験を adapter_path_tests.rs に分ける（inline 試験の上限）`
- `pivot-fix8 worker-env: 記録を done にし、回帰の直し方・直す前に落ちた試験・提出時の検査の結果を書く`
- `pivot-fix8 worker-env: run の tmp の作成を run_worker の中で短く書き、dispatcher module の本体の行を WU の基点から増やさない`
- `pivot-fix8 worker-env: 記録に run 3（健全性の不合格の直し方、提出時の検査、計画の check で通せないもの）を書く`
- `pivot-fix8 worker-env: 記録を done にし、計画 v2 の check の結果を書く`

launcher-check:
- `pivot-fix8 launcher-check: launcher が celerisctl を同じ build で作り、実 LLM の前に LLM 0 の worker の run で strategy check を確かめる`
- `pivot-fix8 launcher-check: 例外の class 名を ProbeFailed にし、記録 launcher-check.md を書く`

retry-reason:
- `pivot-fix8 retry-reason: 返した理由が次の run の prompt に載らない再現の試験（atomic と leaf）と記録の run 1`
- `pivot-fix8 retry-reason: 前回の run が返された理由（check の不合格と文書の検査）を 1 つの節で次の run の prompt に載せ、WU だけの欄と旧い節を消す`
- `pivot-fix8 retry-reason: 返した文の書式を 1 つの関数にまとめ、protocol・地図・ADR 付記 D2 に前回の run の欄の形を書く`
- `pivot-fix8 retry-reason: 記録を done にし、直し方と提出時の検査の結果を書く`
- `pivot-fix8 retry-reason: 記録に提出時の検査の結果を書く`

stub-e2e:
- `pivot-fix8 stub-e2e: stub の手順に knob returned-reasons を足し、書き手は PATH の celerisctl で検査する（driver の celerisctl の build と path の受け渡しを消す）`
- `pivot-fix8 stub-e2e: 記録を done にし、3 つの knob と場面の有効性の結果を書く`

repair-1:
- `repair-1: 出典の欠けを同じ要素の置き換えで隠さない、last_returned が retry の上限の質問の run を読む、runbook の latest_question の読み方を直す`

hide-narrow:
- `hide-narrow repro: 同じ証拠の要素で observed_at の欠けと別の案件・編集された発言の参照が並ぶ文書の試験を足す（直す前は 2 件が隠れて落ちる）`
- `hide-narrow fix: 置き換えた要素の違反を、同じ要素の他の欄を読む規則だけ要素ごと隠す（Stale・OtherProject も置き換えた欄の下と上だけ）`
- `hide-narrow record: ADR 付記 pivot-fix8 D2 の補記（規則ごとの扱いと理由の表）と記録 hide-narrow.md`

cap-marks:
- `pivot-fix8 cap-marks: pilot_end の印を Rust の文の正本に結ぶ試験を足す`
- `pivot-fix8 cap-marks: 記録に test-affected が standin の試験を流さないことを書く`

closeout2:
- `pivot-fix8 closeout2: 旧い欄名 previous_check_failures の文書を直し、記録に repair-1・段 fix2・未解決事項を書く`
- `pivot-fix8 closeout2: 記録に提出時の検査の結果を書く`

統合: `integrate wu/adr (phase design)`・`integrate wu/checkpoint-hold (phase fix)`・`integrate wu/open-waits (phase fix)`・`integrate wu/violations-all (phase fix)`・
`integrate wu/launcher-check (phase fix)`・`integrate wu/retry-reason (phase fix)`・`integrate wu/stub-e2e (phase verify)`・
`integrate wu/closeout (phase close)`・`integrate wu/cap-marks (phase fix2)`・`integrate wu/hide-narrow (phase fix2)`
