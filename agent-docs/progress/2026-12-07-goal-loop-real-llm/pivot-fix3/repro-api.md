---
title: repro-api — 再現の試験 strategy_next_create_・strategy_next_reroute_・strategy_next_skill_（task-api）
tasks: [01M9GYPX19NPZQDVTP1KNT8RF6]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# repro-api（WU、pivot-fix3）

結論: `crates/task-api/tests/strategy_next.rs`（新規）に、ADR [2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-10（pivot-fix3）D2・D3・D1 の再現の試験を 9 件置いた。3 組（`strategy_next_create_`・`strategy_next_reroute_`・`strategy_next_skill_`）は
どれも今の code で assert で落ちる（nextest exit 100）。本体（handlers・task-ops・skill）は直していない。LLM 0、本番に触れていない。

## 置いた試験と守る不変条件

組織は pilot と同じ形（根 `secretary` と profile の無い部署 `pilot-delivery`。`scripts/dev/long-horizon-pilot/driver.py` の `start`）。
案件の CoS の run は既存の共通 helper `common::cos_ops`（`cos_run_bearer`・`op_body`・`post_op`）で作る。`project_cos_guard.rs` の `project_cos()`・`Cos` は
その試験 file の中の private な helper で別の試験 binary から使えないので、同じ形（`project_cos_thread` の案件の thread、run の bearer、
`project_controller_set_mode`、`cos_operations` の `rejected` の行数）を共通 helper の上に組んだ。

dispatcher の tick は task-api の試験から呼べない（task-api は task-dispatch に依存しない。dev-dependency を足すのはこの WU の範囲外）。
試験の `tick` は `Dispatcher::assign_if_needed`（`crates/task-dispatch/src/dispatcher/dispatch_run.rs`）の matching の段と同じことをする:
`task_ops::matching::assign`（dispatcher と同じ純粋関数 `decide`）を引き、`Unroutable` なら approvals に 1 件と `Trigger::Unroutable` +
`QuestionRaised { run_id: "matching-<id>" }`、`Assigned` なら担当を書く。

| 試験 | 守る不変条件 | 既存の試験で検出できない理由 | 今の code |
|---|---|---|---|
| `strategy_next_create_trial2_shape_is_refused_as_needs_project` | D2(i): controller が enabled の案件の thread の CoS が、試行 2 の形（parent・project_id・repos なし、genre `doc`、決定 `strategy-approve-v2` を求める文書 task）を送ると 422 `project_cos_task_needs_project`、task 0 件、`rejected` の監査 +1 | 既存の CoS の起票の試験は parent も project_id も無い body を受け付ける形しか見ない。`repository_required` は repo の字句の無い文書 task に当たらない | 落ちる（200、`state: applied`、task が作られる） |
| `strategy_next_create_doc_genre_under_root_is_refused_as_unroutable` | D2(ii): `parent`（failed の root `o1:1`）と `project_id` を足し genre `doc` のまま → 422 `project_cos_task_unroutable`、detail は matching の質問（`担当が見つからない: harness doc`）、task 0 件、監査 +1 | 既存の試験は組織に受け手の無い genre を CoS の起票で送らない | 落ちる（200、task が作られる） |
| `strategy_next_create_without_genre_under_root_is_created_and_routable` | 正しい形（parent・project_id、genre なし）は作られ、tick で `NotApplicable`、ready のまま | 直した後もこの形が通ることを守る | 通る |
| `strategy_next_create_human_and_general_cos_still_create` | (a)(b) の body を人の `POST /tasks` と統括 CoS の `/cos/operations` で送ると今までどおり作られる（拒否は案件の thread の CoS だけ） | 直した後に拒否の範囲が広がらないことを守る | 通る |
| `strategy_next_reroute_edit_after_org_gains_receiver_returns_to_ready` | D3: genre `doc` の task が tick で unroutable の blocked になった後、組織に `doc` を受けるノード（`doc-writer`）を足し、試行 2 の CoS と同じ編集（PATCH `project_id` と `repos`）をすると ready に戻り、`Answered`（「解決済み」）が残り、質問の approval が閉じ、次の tick で `doc-writer` に振り分けられる | 既存の `a_blocked_unroutable_task_returns_to_ready_when_the_workspace_resolves_it`（task-ops）は assignee のある task の workspace の編集だけを見る | 落ちる（Blocked のまま） |
| `strategy_next_reroute_edit_without_receiver_stays_blocked` | D3: 振り分け先が無いままの編集（labels、workspace、project_id・repos）では blocked のままで `Answered` を書かない | 既存の試験は振り分け先が無いままの workspace の編集を見ない（今の code は matching を見ずに ready に戻す） | 落ちる（workspace の編集で Ready） |
| `strategy_next_reroute_worker_question_block_is_not_reopened` | worker の質問（`Trigger::WorkerQuestion`）の blocked は、受け手のある組織で欄を編集しても戻らない | 直した後に振り分け直しの範囲が広がらないことを守る | 通る |
| `strategy_next_skill_next_version_section_does_not_wait_for_the_failure_item` | D1: skill `config/skills/cos-operator/strategy-review.md` の『案件の controller から戦略の次の版の依頼』の節に『回答を待たず』『strategy-approve-v』『genre を書かない』がある | skill の文を読む試験が無い（skill の文で API の挙動は変わらないので、CoS への指示の欠けは他の試験では検出できない） | 落ちる（『回答を待たず』が無い） |
| `strategy_next_skill_refusal_table_has_the_two_create_codes` | D2: 同じ skill の『拒否の code ごとの次の手』の表に `project_cos_task_needs_project` と `project_cos_task_unroutable` の行がある | 表の行を読む試験が無い | 落ちる（`project_cos_task_needs_project` の行が無い） |

## 直す前の失敗の出力（提出時の HEAD で実行）

出力の全文は成果物 `artifacts/repro-api/strategy_next_*.log`（run の成果物ディレクトリ）にもある。

1. `cargo nextest run -p task-api --test strategy_next --no-fail-fast -E 'test(/^strategy_next_create_/)'`: exit 100。`4 tests run: 2 passed, 2 failed`。
   - `strategy_next_create_trial2_shape_is_refused_as_needs_project`: `panicked at crates/task-api/tests/strategy_next.rs:214:5`、
     `assertion left == right failed: unexpected status; body: {"operation":{"action":"task.create","actor":"cos",…,"idempotency_key":"strategy-next-a",…,"result":{"attachment_ids":[],"task_id":"…"},…,"state":"applied",…}}`、`left: 200`、`right: 422`。
   - `strategy_next_create_doc_genre_under_root_is_refused_as_unroutable`: `panicked at crates/task-api/tests/strategy_next.rs:232:19`、
     同じく `"idempotency_key":"strategy-next-b"` の操作が `"state":"applied"` で task を作った。`left: 200`、`right: 422`。
   - 通った 2 件: `…_without_genre_under_root_is_created_and_routable`、`…_human_and_general_cos_still_create`。
2. `cargo nextest run -p task-api --test strategy_next --no-fail-fast -E 'test(/^strategy_next_reroute_/)'`: exit 100。`3 tests run: 1 passed, 2 failed`。
   - `strategy_next_reroute_edit_after_org_gains_receiver_returns_to_ready`: `panicked at crates/task-api/tests/strategy_next.rs:406:5`、
     `振り分け先ができたので ready に戻る`、`left: Blocked`、`right: Ready`（project_id・repos の編集では振り分け直さない）。
   - `strategy_next_reroute_edit_without_receiver_stays_blocked`: `panicked at crates/task-api/tests/strategy_next.rs:447:9`、
     `{"workspace":{"kind":"local","path":"…/elsewhere"}}: 振り分け先が無いので blocked のまま`、`left: Ready`、`right: Blocked`
     （labels の編集では blocked のまま。workspace の編集で matching を見ずに ready に戻る）。
   - 通った 1 件: `…_worker_question_block_is_not_reopened`。
3. `cargo nextest run -p task-api --test strategy_next --no-fail-fast -E 'test(/^strategy_next_skill_/)'`: exit 100。`2 tests run: 0 passed, 2 failed`。
   - `strategy_next_skill_next_version_section_does_not_wait_for_the_failure_item`: `panicked at crates/task-api/tests/strategy_next.rs:526:9`、
     `次の版の依頼の節に『回答を待たず』が無い`。
   - `strategy_next_skill_refusal_table_has_the_two_create_codes`: `panicked at crates/task-api/tests/strategy_next.rs:543:9`、
     ``拒否の code の表に `project_cos_task_needs_project` の行が無い``。

## 実行した command（提出時の HEAD で実行）
- 上の 3 組の `cargo nextest run`: どれも exit 100（assert で落ちる。build の失敗ではない）。
- `cargo fmt --all -- --check`: exit 0（初回は新しい試験 file の改行で exit 1。`cargo fmt --all` で直した）。
- `cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo clippy -p task-api --test strategy_next -- -D warnings`: exit 0。
- `bash scripts/dev/test-affected.sh --list`: exit 0。対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker と web の
  typecheck+unit。全体は流していない: 再現の試験 6 件（create 2・reroute 2・skill 2）が設計どおり落ちるので exit は 0 にならない（直す leaf fix-create・fix-reroute・fix-skill と
  同じ段の統合 integrate-fix で通す）。
- `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）。`bash scripts/dev/check-doc-links.sh`: exit 0（`check-doc-links: ok`）。
  `python3 scripts/dev/check-human-text.py`: exit 0（0 findings）。
- 範囲の確認 `sh "$CELERIS_WU_SCOPE_PATHS"`: 変えた path は `crates/task-api/tests/strategy_next.rs` とこの記録だけ。

## 直す leaf への引き継ぎ
- fix-create: `strategy_next_create_` の 2 件は code を文字列で見る（`project_cos_task_needs_project`・`project_cos_task_unroutable`）。(b) は
  detail に `担当が見つからない: harness doc` を求める（matching の質問の文そのもの）。監査は `cos_operations` の `state = 'rejected'` の行数で見る。
- fix-reroute: 答えの文は「解決済み」を含めば通る。approval は `approval_list(Some(true), …)` に task の行が残らないことを見る。
- fix-skill: 節の切り出しは見出し `## 案件の controller から戦略の次の版の依頼` と `## 拒否の code ごとの次の手` の前方一致で、表の行は
  `` | `<code>` | `` の形で探す。見出しの文を変えるならこの試験も直す。

## 未解決事項
- 無し（直すのは同じ段の fix-create・fix-reroute・fix-skill）。

## 提案
- 無し。
