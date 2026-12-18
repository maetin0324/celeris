---
title: fix-prompt — worker の前置きの決定の要求の節に、文書の検査で返った承認の要求の扱いと出す前の検査を書く
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-prompt（WU、pivot-fix4）

結論: worker の前置きの決定の要求の節（`task_worker::preamble::decision_requests_section`）を付記 pivot-fix4 の D4・D7 に合わせた。
形の誤りの文（まとめの決定で止まる）は残し、続けて次を書いた。戦略の文書の承認の要求（`strategy-approve-v<n>`）が文書の検査だけに落ちたときは
決定にならず、この仕事は done にならずに次の run に戻る。次の run の前置きに理由は載らない。返されたかは `celerisctl strategy check` の exit 1 で知る。
承認の要求を書く前に `celerisctl strategy check <file>` を exit 0 にする。RunContext・worker protocol の欄・docs/protocol の schema は変えていない。
実 LLM の run は起こしていない。本番に触れていない。基準は `$CELERIS_WU_BASE`。

## 実装前 brief
1. 根本原因: 付記 D4・D7 で、文書の検査（`strategy_approval_check` の `verify`）だけに落ちた `strategy-approve-v<n>` はまとめの決定 `rejected` にならず、
   書き手の次の run に返るようになった（atomic は task を ready に、leaf は WU の retry に）。前置きの節は D4 の前の約束（受け付けられない要求は全て
   1 件の決定にまとめて人に出され、答えまで止まる）だけを書いていた。症状: 書き手は承認の要求が返ったことも、出す前に検査できることも前置きから知れない。
2. 責務 owner: 決定を受け付ける run の前置きの節を組む `crates/task-worker/src/preamble.rs` の `decision_requests_section`
   （呼び出しは `claude_code/prompt.rs` の `prompt_header` の `context.decision_requests` の分岐だけ）。
3. 既存の再利用先: 節の文の規則 `human_text::DECISION_TEXT_RULES`（節の末尾で今どおり使う）、出す前の検査 `celerisctl strategy check`（leaf fix-detail。
   exit 0 違反なし・1 違反あり・2 使い方の誤り、違反の行は `<code> <path>: <detail>`）、試験の作りは `claude_code::tests::leaf_prompt_carries_human_decisions_and_the_decision_request_contract`
   と同じ `build_prompt` と `protocol::tests::sample_task`。
4. 選択肢: (a) 次の run の前置きに前の run の返した理由を載せる節を足す — 付記 D4 が退けた案（理由の置き場が 2 つになり、写す経路と RunContext の欄が要る）。
   採らない。(b) 節の文だけを直し、理由は `celerisctl strategy check` で今の DB と file から出させる。採用（D4 のとおり。正本は進行の 1 行と outcome の文、
   check は dispatcher と同じ関数）。
5. 新しい状態・分岐・fallback・port: 無し（文の追加だけ。節を出す条件 `context.decision_requests` は変えない）。
6. 撤去対象: 無し。旧い文は「受け付けられない要求は全て決定になる」とは書いておらず、形の誤り等の文は今も正しいので残した。返った要求の扱いは
   その文の例外として「ただし」で続けた。
7. 不変条件と試験: 決定を受け付ける run の前置きに返った承認の要求の扱いと出す前の検査があり、受け付けない run の前置きには節が無い
   （`strategy_rewrite_prompt_decision_section_tells_how_returned_approval_requests_work`）。既存の前置きの試験（byte 比較を含む）は今どおり通る。

## 変えたもの
- `crates/task-worker/src/preamble.rs`: `decision_requests_section` の形の誤りの文の後に、返った承認の要求の扱い・前置きに理由が載らないこと・
  返されたかの知り方・出す前の `celerisctl strategy check <file>`（`<file>` の path の末尾は `strategy/<id>/v<n>.json`）・型に合わない文書は記録されず
  同じ版で書き直せるが型に合い他の検査に落ちた文書は同じ版の key を占めること（付記 D3）を足した。『返されたかは `celerisctl strategy check` の exit 1 で知る』は
  source の 1 行（57 行目）の中にある。doc comment に付記 D4・D7 を足した。
- `crates/task-worker/src/preamble/tests.rs`: 試験 `strategy_rewrite_prompt_decision_section_tells_how_returned_approval_requests_work` を足した。

## 試験
`strategy_rewrite_prompt_decision_section_tells_how_returned_approval_requests_work`（preamble の試験 module）:
- 守る不変条件: 決定を受け付ける run（atomic の節点と leaf の WU の両方の文脈）の前置きに、節の見出し、形の誤りの文、`strategy-approve-v<n>`、
  「決定にならず、この仕事は done にならずに次の run に戻ります」「次の run の前置きに理由は載りません」、`celerisctl strategy check <file>`、`exit 0`、
  『返されたかは `celerisctl strategy check` の exit 1 で知る』がある。決定を受け付けない run の前置きには節の見出しも `celerisctl strategy check` も無い。
  その文字列は `preamble.rs` の 1 行の中にある（検査の grep が source の 1 行を読むため）。
- 既存の試験で検出できない理由: `leaf_prompt_carries_human_decisions_and_the_decision_request_contract` は節の見出しと `decisions` の書き方だけを見て、
  戦略の文書の検査の文に触れない。D4 の前の文のままでも通る。

### 直す前の失敗（試験だけを足した状態で実行）
- `cargo nextest run -p task-worker -E 'test(strategy_rewrite_prompt_)'`: exit 100。
  `Summary [0.016s] 1 test run: 0 passed, 1 failed, 1356 skipped`。
  `panicked at crates/task-worker/src/preamble/tests.rs:1172:13: missing "`strategy-approve-v<n>`" in # Task: t …`（節は D4 の前の文だけを出した）。

### 直した後
- `cargo nextest run -p task-worker`: exit 0。`Summary [26.044s] 1341 tests run: 1341 passed, 16 skipped`（前置きの byte 比較の試験を含む）。
- `cargo nextest run -p task-worker -E 'test(strategy_rewrite_prompt_) | test(/^preamble::tests::/) | test(leaf_prompt_carries_human_decisions)'`: exit 0。
  `28 tests run: 28 passed`。

## 提出時の HEAD の検査
Rust の変更を含む commit（件名『pivot-fix4 fix-prompt: 前置きの決定の要求の節に、文書の検査で返った承認の要求の扱いと出す前の celerisctl strategy check を書く（試験 strategy_rewrite_prompt_）』）
の後に実行した。その後の commit はこの記録だけを足した。
- `bash scripts/dev/test-affected.sh`: exit 0（738 秒）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker。
  `Summary [559.144s] 6532 tests run: 6532 passed (13 slow), 33 skipped`。script bundle SKIP 0 件。
  1 回目は自分で付けた `timeout 1700` が test の途中（4535/6532 件）で止め、SIGTERM で 24 件が落ちた。試験の失敗ではないので、内側の timeout を外して流し直した。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- `git diff --quiet $CELERIS_WU_BASE -- crates/task-worker/src/protocol.rs crates/task-worker/src/protocol docs/protocol`: exit 0（RunContext・worker protocol・
  docs/protocol に差分無し）。
- 範囲（`sh "$CELERIS_WU_SCOPE_PATHS"`）: `crates/task-worker/src/preamble.rs`・`crates/task-worker/src/preamble/tests.rs`・この記録だけ。
  C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・goal-loop-eval・評価器の prompt・rubric・`approval-item5.json` は変えていない。

## 未解決事項
- skill `cos-operator` の版 11 の `strategy-review.md` は「次の run の前置きに返った理由」と書いている（D4 では前置きに理由は載らない）。直すのは
  leaf fix-skill2（版 12）で、この WU の範囲の外。

## 提案
- 無し。
