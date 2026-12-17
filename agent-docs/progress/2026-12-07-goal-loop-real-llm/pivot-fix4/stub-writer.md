---
title: stub-writer — stub の v2 の書き手が型に合わない v2 を出し、返された run で検査して同じ版を書き直す
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# stub-writer（WU、pivot-fix4）

結論: `--pivot` の stub の次の版の書き手（`stub_harness.write_strategy_next`）は、最初の run で `rejected_by` が文字列の v2 を出し、
付記 D4 で返された次の run で `celerisctl strategy check` を流して exit 1 と違反を残し、同じ版・同じ idempotency_key の正しい v2 に
書き直して exit 0 を確かめてから `strategy-approve-v2` を出す。driver は記録を ops の `stub_v2_type_rejected`・`stub_v2_check` に写す。
pilot の Python の試験は全部通る（219 件）。stub の手順を 1 回流し、本物の dispatcher と CLI で 1 → 0 の書き直しと承認・achieved を確かめた。
**未解決 1 件（範囲の外）**: 書き直した文書 task は final review の暗黙の条件 `strategy_critic` で落ちて `failed` になる（下の「未解決事項」）。
この件は計画の次の leaf fix-critic が Rust で直す。この WU では直さず、plan_issue も返さない（計画の改訂の後の指示）。
実 LLM は流していない。本番に触れていない。基準は `$CELERIS_WU_BASE`。

## 実装前 brief
1. 根本原因（この WU が扱う分）: stub の書き手は正しい v2 を 1 回書くだけで、型に合わない版・出す前の検査・書き直しの経路を通らなかった。
2. 責務 owner: 書き手の振る舞いは `stub_harness.py`（write_strategy_next）、ops への写しは `driver.py`（Trial）。
3. 再利用: v2 の組み立て（next_strategy_doc に出した）、CLI `celerisctl strategy check`（fix-detail。dispatcher と同じ関数）、
   driver の stub-run.jsonl の読み方（stub_cos_records と同じ形）、ops の 1 回だけの写し（standin_ops）。
4. 選択肢: 書き直しの run の見分け方を (a) 検査の exit で決める、(b) 前の run が書いた型に合わない版の sha256 を stub-run.jsonl から読む、
   で (b) を採った。(a) は承認の後の継続の run で `actor.id` が記録の run と違う違反（exit 1）になり、承認済みの版を書き換えてしまう。
   celerisctl は launcher が build しない（範囲の外）ので、`--stub-pivot` のとき driver が同じ repo から build する（`--celerisctl` で上書き可）。
5. 新しい状態・分岐・fallback・port: stub の引数 `--strategy-check`（JSON の配列）と driver の引数 `--celerisctl`。どちらも試験の knob
   `--stub-pivot` だけで使う。fallback は無い（`--pivot` で `--strategy-check` が無ければ stub は止まる）。
6. 撤去対象: 無し（置き換えた仕組みは無い）。
7. 不変条件と試験: 下の「試験」。代役の答える決定の key は変えない（serve_strategy_v2・note_rejected は触っていない）。

## 変えたもの
- `scripts/dev/long-horizon-pilot/stub_harness.py`: `next_strategy_doc`（`rejected_by_string` で 1 か所だけ変える）・`write_document`・
  `ask_approval`・`strategy_check`（`<cmd> <file> --json` を流し exit・sha256・violations を返す）・`bad_versions` を足し、`write_strategy_next`
  に knob を入れた。検査の exit が 1 → 0 でなければ決定を出さず、記録に `error` を書いて run を失敗にする。
- `scripts/dev/long-horizon-pilot/driver.py`: `--celerisctl`、`build_celerisctl`（`cargo build -p celerisctl --message-format=json` の
  `executable`）、`strategy_check_cmd`（`celerisctl --db <一時 DB> strategy check --workspace-root <home>/ws --root <home>/knowledge`）、
  `stub_v2_writer_records`・`returned_facts`・`RETURNED_MARK`（Rust の `RETURNED_PREFIX` の一部）、`Trial.note_stub_v2_writer`。
  待ちの loop と試行の終わり（drain の後、`final=True`）で呼ぶ。`collect_usage` は変えていない。

## ops の step（名前と欄）
- `stub_v2_type_rejected`: task・run・artifact・sha256（型に合わない版）・version・idempotency_key・decision・shape（`rejected_by_string`）と、
  一時 DB を読み取り専用で読む `returned`（events の `worker_progress` で run_id がその run、msg に `RETURNED_MARK`）・`rejected_decisions`
  （decisions の key `rejected`・`rejected-<n>`）・`later_runs`（runs の同じ task の後の run の数）。返しの 1 行が書かれた後に写すため、
  同じ task の後の run が始まるまで待つ（試行の終わりは待たない）。
- `stub_v2_check`: task・run・artifact・rewrote（前の sha256）・sha256（書き直した版）・version・idempotency_key・decision・error・
  checks（`when` before/after ごとの exit・sha256・violations[code, path, detail]）。
- どちらも (task, sha256) ごとに 1 回。driver は API を呼ばない。

## 試験（test_stub_cos.py。守る不変条件と既存の試験で検出できない理由は file の冒頭の (6)）
| 試験 | 守ること |
|---|---|
| `test_strategy_rewrite_first_run_writes_rejected_by_as_a_string_and_asks_without_checking` | 最初の run は rejected_by が文字列の v2 と strategy-approve-v2、検査は流さない |
| `test_strategy_rewrite_returned_run_checks_rewrites_the_same_version_and_asks_again` | 返された run: 検査 exit 1（path `candidates[0].rejected_by`・期待する型）→ 同じ版・同じ key・その run の actor.id で書き直し → exit 0 → 決定 |
| `test_strategy_rewrite_later_runs_keep_the_rewritten_version_and_do_not_check` | 承認の後の run は書き換えず検査も流さない |
| `test_strategy_rewrite_check_not_1_then_0_fails_the_run_without_asking` | 検査が 0→0・2→2 なら決定を出さず run を失敗にする |
| `test_strategy_rewrite_without_the_knob_writes_the_valid_version_once` | knob が無ければ今までどおり |
| `test_strategy_rewrite_pivot_without_the_check_command_is_refused` | `--pivot` で検査の command が無ければ止まる |
| `test_strategy_rewrite_copies_the_returned_request_after_the_next_run_starts_and_the_check` | driver の写しの順・欄・待ち・1 回だけ |
| `test_strategy_rewrite_final_copies_a_request_that_was_not_returned` | 返されなかった要求（D4 の前の挙動）も試行の終わりに残す |
| `test_strategy_rewrite_copy_answers_no_decision` | 写しは API を呼ばず答えの op を書かない（代役の範囲は同じ） |
| `test_strategy_rewrite_check_command_reads_the_trial_db_and_roots`・`..._returned_mark_is_the_rust_prefix` | 検査の command の形、印と Rust の文の drift |

単体の試験の検査の command は celerisctl の `--json` の出力の形を写した代わりの script。本物の CLI は Rust の `strategy_rewrite_detail_cli_*` と下の stub の手順が通す。

## 実行した command（提出時の HEAD で実行）
- `python3 -I scripts/dev/long-horizon-pilot/test_stub_cos.py`: exit 0、34 tests OK。
- `python3 -m unittest discover -s scripts/dev/long-horizon-pilot -p 'test_*.py'`（WU の check）: exit 0、219 tests OK（80.4 秒）。
- 範囲の check（計画の command）: 範囲の外の path 0。変えた path は driver.py・stub_harness.py・test_stub_cos.py・この記録。
- pilot_gate.py・fixtures の差分なしと `collect_usage` の同一（計画の check）: exit 0。
- `build_celerisctl()`（driver の関数を直接）: exit 0、69 秒、`<CARGO_TARGET_DIR>/debug/celerisctl`。
- `celerisctl --db <無い DB> strategy check --workspace-root … --root … <file> --json`: exit 2、文は「DB … を開けない」（clap の引数の誤りでない = 引数の並びが通る）。
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <tmp>`（stub-e2e の手順。この WU では assert を足していない）: exit 0、
  launcher exit 0、wall 153 秒、end=achieved、goal_grader o1 reached。raw の ops:
  - `stub_v2_type_rejected`: shape `rejected_by_string`、returned 1 行（「…決定にせず書き手の次の run に返しました…理由: … strategy_invalid
    candidates[0].rejected_by: 欄の型・語彙が違う: invalid type: string …, expected a sequence。期待: 証拠 id の文字列の並び。例 …」）、
    rejected_decisions `[]`、later_runs 1。
  - `stub_v2_check`: checks before exit 1（path `candidates[0].rejected_by`）、after exit 0（violations なし）、version 2、key `strategy:c11-pilot:v2`、error null。
  - `strategy_v2`（代役の approve）の sha256 が `stub_v2_check` の sha256 と同じ。`pause_after_end` status 200、drain timed_out `[]`。
  - `stub_cos_v2_task`: status **failed**、run は worker 3・reviewer 1、決定 strategy-approve-v2 answered。

## 再実行（計画の改訂の後の run。提出時の HEAD で実行）
前の run は strategy_critic の件で plan_issue を返した。計画の改訂で leaf fix-critic が足され、この unit は branch の確認と checks の再実行で終える。
コードの変更は無い（branch は上の commit 2 件のまま。件名は「pivot-fix4 stub-writer: stub の次の版の書き手が型に合わない v2 を出し…」と
「pivot-fix4 stub-writer: 記録 stub-writer.md…」）。
- branch の確認: `git diff --name-only $CELERIS_WU_BASE HEAD` は driver.py・stub_harness.py・test_stub_cos.py・この記録の 4 つ。
  `sh "$CELERIS_WU_SCOPE_PATHS"` も同じ 4 つで、範囲の外の path は 0。
- `python3 -m unittest discover -s scripts/dev/long-horizon-pilot -p 'test_*.py'`（WU の check）: exit 0、219 tests OK（66.3 秒）。
- `python3 -I scripts/dev/long-horizon-pilot/test_stub_cos.py`: exit 0、34 tests OK。
- `python3 -m unittest test_stub_cos -k strategy_rewrite`（`scripts/dev/long-horizon-pilot` で）: exit 0、11 tests OK。
- `git diff --quiet $CELERIS_WU_BASE HEAD -- scripts/dev/long-horizon-pilot/pilot_gate.py scripts/dev/goal-loop-eval scripts/dev/long-horizon-pilot/check_outcome.py`:
  exit 0（差分なし）。fixtures・approval-item5.json も差分なし。
- `sh scripts/dev/progress-index.sh --check`: exit 0（ok）。
- stub の手順（test-strategy-pivot-stub.sh）はこの run では流していない。上の結果（前の run）のままで、fix-critic の後に stub-e2e が流す。

## 未解決事項
- **書き直した文書 task が final review で落ちる（範囲の外の Rust）。** `task_core::strategy_critic::critic_subjects`
  （`crates/task-core/src/strategy_critic.rs:60-92`）は同じ版の `ArtifactProduced` の sha256 が 2 つあると `conflict` を立て、
  `crates/task-dispatch/src/review/critic.rs:93` が暗黙の条件 `strategy_critic` を「has two sha256 (conflict)」で落とす。
  書き直しは型に合わない版（run 1）と正しい版（run 2）の 2 つの記録を残すので、承認済みの v2 の文書 task が `failed` になる
  （pivot-fix3 の stub の手順では同じ task は `done`、worker 2・reviewer 1）。付記 D3 の「記録」の判定（`record_sha256s`）を使っていない
  5 つ目の読み手。今回の stub の試行は v2 の承認で試行 2 の root が起きるので achieved になったが、受信箱に失敗の件が出る。
  上の「failed」の理由は code からの推定（試行の一時 DB は消えていて review の verdict の文は未確認）。
- 直す場所は `strategy_critic.rs`（D3 の判定を同じ関数で掛ける）で、この WU の範囲（stub_harness.py・driver.py・test_*.py）の外。
  前の run が plan_issue で計画に返し、計画の改訂で leaf **fix-critic**（Critic の対象 `critic_subjects` も型に合わない記録と
  書き換わった記録を数えない）が足された。**この件は fix-critic が直す**。この unit では直さない。

## 提案
- （計画に入った）fix-critic: `critic_subjects` が型に合わない記録・書き換わった記録を数えない（`record_sha256s` と同じ判定）。試験は
  `strategy_rewrite_key_` の接頭辞で、型に合わない v2 の後の正しい v2 の task の final review が `strategy_critic` で落ちないこと。
- stub-e2e は `stub_cos_v2_task` の status が `done` であることを assert に足す（fix-critic の前は落ちる）。
- 付記 pivot-fix4 D3 の読み手の一覧に `strategy_critic::critic_subjects` を足す（closeout）。

## 本番への移行
無し。変えたのは試験の knob（`--stub-pivot`）の stub と driver だけで、daemon・DB・config・skill に触れない。
