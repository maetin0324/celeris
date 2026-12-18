---
title: objective-decision-loop proposal-path — root の完了に達成条件・証拠・未達点を残し、提案を人の TODO にしない
tasks: [01M9ZQHKGB3RZC2ZCRK17XGM0V]
status: done
updated: 2026-12-16
---
# proposal-path: root の完了に達成条件・証拠・未達点を残し、提案を人の TODO にしない

完了日: 2026-12-16。[ADR 2026-12-16-objective-decision-loop](../../adr/2026-12-16-objective-decision-loop.md) D1 の実装。
親 task（自己改善の連鎖起票と細かな認可依頼を止める）の段 impl の子 task で、4 つの WorkUnit（docs・facts・followups・
milestone-remnant）の結果を段の統合の後の HEAD でまとめた。WU ごとの詳細（実装前 brief・選択肢・範囲 check の不合格と直し）は
下の WU の進捗にある。

- [proposal-path/docs.md](proposal-path/docs.md) — CLAUDE.md と書式 guide の提案欄、ADR-0128 D3・ADR-0009 の付記
- [proposal-path/facts.md](proposal-path/facts.md) — root の完了の facts と `COS_INSTRUCTION`、ADR 2026-10-15-root-done-cos-summary の付記
- [proposal-path/followups.md](proposal-path/followups.md) — `followups.json` → 下書き（DraftAccept）の経路、ADR-0098 の付記
- [proposal-path/milestone-remnant.md](proposal-path/milestone-remnant.md) — ADR-0038 の「次の途中目標の提案」の残骸の撤去、ADR-0038 の付記

## 受け入れ条件ごとの証拠

検査は提出時の HEAD（段 impl の統合の後。この進捗の commit を除き code は統合の HEAD と同じ）で実行した。
test-affected の基準は task 全体の差分を見るため `git merge-base HEAD main`（`CELERIS_WU_BASE` を外して実行）。
WU の基準（`$CELERIS_WU_BASE`）でも実行した（この WU の差分はこの文書だけ）。

### 0. `bash scripts/dev/test-affected.sh` が exit 0

- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh --list` → 対象は celeris・celeris-campaign・celeris-mcp・celerisctl・
  llm-proxy・task-api・task-dispatch・task-ops・task-worker と web（typecheck+unit。理由: web の型の元になる crate の変更 task-api・task-ops）。
- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → exit 0（1057 s、完走）。nextest 7468 tests run・7468 passed（15 slow）・33 skipped、doc test ok、
  web の unit 108 file・777 passed、repo-health verdict=pass（new=0・worsened=0・fail_grade=0）。
- `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`）→ exit 0（192 s）。repo_health_gate の自己試験は all checks passed、「試験対象の変更なし（docs のみ等）」。

### 1. clippy と fmt が exit 0

- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（151 s）
- `cargo fmt --all -- --check` → exit 0

### 2. `decision_loop_root_done_` の回帰試験が通り、直す前の code で落ちたこと

提出時の HEAD: `cargo nextest run -p task-ops -p task-dispatch -p task-worker -E 'test(decision_loop_root_done_)'` → exit 0（13 tests run: 13 passed）。下の表の 13 件。

repro の commit（直す前の code）と fix の commit の結果（各 WU の進捗の記録。repro の commit は試験と brief だけを足し、code を変えていない）:

| 試験 | crate | WU | repro の commit | fix の commit |
|---|---|---|---|---|
| `root_done::tests::decision_loop_root_done_facts_show_condition_text_and_evidence` | task-ops | facts | FAIL | PASS |
| `root_done::tests::decision_loop_root_done_zero_proposals_is_normal` | task-ops | facts | FAIL | PASS |
| `root_done::tests::decision_loop_root_done_unmet_points_and_proposal_lines` | task-ops | facts | FAIL | PASS |
| `dispatcher::tests::cos_chat_triage::root_done::decision_loop_root_done_instruction_asks_no_human_todo` | task-dispatch | facts | FAIL（投稿に「人が次にやること」） | PASS |
| `followup::tests::decision_loop_root_done_followups_without_a_human_request_become_proposals` | task-ops | followups | FAIL（2 件とも下書き） | PASS |
| `followup::tests::decision_loop_root_done_followups_of_a_tree_child_reach_the_root_facts` | task-ops | followups | FAIL（planner の objective の子でも下書き） | PASS |
| `followup::tests::decision_loop_root_done_followups_asked_in_the_root_objective` | task-ops | followups | FAIL（`instructed_by` の無い CoS の起票の root でも下書き） | PASS |
| `followup::tests::decision_loop_root_done_followups_are_not_drafted_on_other_words` | task-ops | followups | FAIL（依頼でない comment でも下書き） | PASS |
| `dispatcher::tests::followups::decision_loop_root_done_run_followups_without_a_request_stay_proposals` | task-dispatch | followups | FAIL（daemon の run の後に下書き） | PASS |
| `protocol::tests::decision_loop_root_done_protocol_schema_has_no_milestone_review` | task-worker | milestone-remnant | FAIL（schema に `milestone_review`） | PASS |
| `preamble::tests::decision_loop_root_done_preamble_never_asks_for_next_milestone` | task-worker | milestone-remnant | FAIL（前置きに「途中目標の判定をお願いする返事です」と `milestone_proposal`） | PASS |
| `followup::tests::decision_loop_root_done_followups_a_person_asked_for_are_drafted` | task-ops | followups | PASS（守り: 人が頼んだ宣言は下書きになる） | PASS |
| `reports::tests::decision_loop_root_done_proposal_reports_reach_neither_inbox_nor_notices` | task-dispatch | followups | PASS（守り: code を変えていない経路） | PASS |

各 WU の repro の commit での実行:
- facts: `cargo nextest run -p task-ops -E 'test(decision_loop_root_done_)' --no-fail-fast` → exit 100（3 failed）、
  `cargo nextest run -p task-dispatch -E 'test(decision_loop_root_done_)' --no-fail-fast` → exit 100（1 failed）。
- followups: `cargo nextest run -p task-ops -p task-dispatch -E 'test(decision_loop_root_done_) | test(followup)' --no-fail-fast`
  → exit 100（24 run、19 passed、上の FAIL の 5 件が落ちた）。
- milestone-remnant: `cargo nextest run -p task-worker -E 'test(decision_loop_root_done_)'` → exit 100（2 件とも落ちた）。

### 3. root の完了の記録に達成条件・証拠・未達点が残り、提案が人の TODO・後続 root・「起票するか」の問いにならない

| 経路 | 直す前 | 統合の後の HEAD | 試験 |
|---|---|---|---|
| root の完了の facts（`task_ops::root_done::collect`・`facts_block`） | 「受け入れ判定: 0:合格」（番号と合否だけ）、「未解決事項: あり」「提案: あり」の真偽 | 「達成条件（受け入れ条件ごと）」に条件の文・check の種類・合否（記録が無ければ「判定の記録なし」）・証拠（command の exit、reviewer の verdict の 1 行目）。「未達点」に不合格の条件と `## 未解決事項` の行。提案は番号と 1 行目、無ければ「提案: なし」 | facts の 3 件 |
| CoS への指示（`cos_chat/root_done.rs` の `COS_INSTRUCTION`） | (4)「人が次にやること（本番への移行・未解決事項・提案・follow-up）」 | (4)「達成条件ごとの達成と未達・証拠・未達点」。「提案と未達点は目的ごとの判断の材料として扱い、人の TODO にせず、起票の要否を人に問わないこと（提案が無いのは正常）」 | `decision_loop_root_done_instruction_asks_no_human_todo` |
| `followups.json` → 下書き → 受信箱の「下書きの受け入れ」（`task_ops::followup::absorb_followups_file`・`human_inbox` の DraftAccept） | 人の依頼の有無によらず全件を下書きにし、人に受け入れを問う | 人が後続の起票を頼んだ run（run の task から root までの列の人の comment・objective）だけ下書きにする。ほかは task を作らず、件名を root の events に残し、root の完了の facts の「提案」に `followups.json <番号>. <件名>` で出す | followups の 6 件（守り 1 件を含む） |
| 結果の報告 `report.kind = proposal`（`task_dispatch::reports`） | 受信箱にも通知にも出ない | 変えていない（下の根拠） | `decision_loop_root_done_proposal_reports_reach_neither_inbox_nor_notices`（守り） |
| ADR-0038 の「次の途中目標の提案」（worker の前置き・結果ファイルの `milestone_proposal`・`context.milestone_review`） | 起動の経路は無いが指示文と読み取りが残る | 消した（protocol schema を再生成） | milestone-remnant の 2 件 |
| `CLAUDE.md` の提案欄と `agent-docs/guides/progress-files.md` | 「提案」節に書く。guide の見出しは `## 未解決` | 「提案は無くてよい（無ければ `なし`）。CoS が目的ごとに判断する材料で人の TODO ではない」。見出しは `## 未解決事項`（`root_done` が探す見出し）に揃えた | 文書の検査（下） |

文書の確認（提出時の HEAD）:
- `grep -c '提案は無くてよい' CLAUDE.md agent-docs/guides/progress-files.md` → CLAUDE.md:2、guide:1
- `grep -n '提案」節' CLAUDE.md agent-docs/guides/progress-files.md` → 当たりなし（旧い文は残っていない）
- `sh scripts/dev/check-doc-links.sh` → exit 0（ok）、`sh scripts/dev/check-adr-numbers.sh` → exit 0（504 files）、
  `sh scripts/dev/progress-index.sh --check` → exit 0

## 変更（commit は件名で挙げる。基準は `git merge-base HEAD main`）

- 段 design: `objective-decision-loop adr: 提案ゼロを正常とし、目的ごとに CoS が採否・継続・終了を判断し、採否と実行認可を分ける ADR（D1〜D8、advisory 5 件への答え）と進捗を書く`
- docs: `proposal-path docs: CLAUDE.md と書式 guide の提案欄を「提案は無くてよい・人の TODO ではない」に置き換え、見出しを ## 未解決事項 に揃え、ADR-0128 D3 と ADR-0009 に付記する`
- facts:
  - `objective-decision-loop facts repro: root の完了の facts に条件の文・証拠・未達点が無く、指示文が人の TODO を求めることを示す試験と実装前 brief`
  - `objective-decision-loop facts fix: root の完了の facts に達成条件・証拠・未達点と提案の本文を出し、CoS の指示文から人の TODO を消す`
  - `objective-decision-loop facts scope fix: check の種類名を Check の serde の tag から読み、範囲の外の project_snapshot.rs を戻す`
- followups:
  - `objective-decision-loop followups repro: 人の依頼の無い followups.json が下書きと「下書きの受け入れ」になり、件名が root の完了の提案に出ないことを示す試験と実装前 brief`
  - `objective-decision-loop followups fix: 人が後続の起票を頼んだ run の followups.json だけを下書きにし、ほかは件名を root の完了の提案に残す`
  - `objective-decision-loop followups record: followups.json の取り込みの repro・fix の結果、report.kind = proposal を変えない根拠、範囲の外に残る文を進捗に書く`
- milestone-remnant:
  - `milestone-remnant repro: 生成した protocol schema と対話 run の前置きに milestone_review・milestone_proposal が残ることを示す試験を足す（直す前は落ちる）と実装前 brief`
  - `milestone-remnant fix: ADR-0038 の次の途中目標の提案の指示文・milestone_proposal の読み取り・context.milestone_review を消し、protocol schema を再生成し、ADR-0038 に付記を書く`
  - `milestone-remnant fix: protocol schema の試験の探す語から MilestoneProposal を外す（base の schema にも載っておらず、範囲の grep の check に当たる）`
  - record の commit 3 件（`milestone-remnant record: …`）
- 段 impl の統合: `integrate wu/docs (phase impl)`・`integrate wu/followups (phase impl)`・`integrate wu/milestone-remnant (phase impl)`
- close: `proposal-path close: …`（この文書）。code は変えていない。統合の後の検査で直す点は無かった。

## `report.kind = proposal` を変えない根拠

- ADR D1 は「`report.kind = proposal`（`task_dispatch::reports`）は変えない（人には届かず、部署のまとめとして CoS の triage に届く経路は
  D2 の材料として正しい）」と決めた。Objective の「ADR がそう決めなかったなら触らず、根拠を進捗に書く」に当たる。
- 経路: `reports::declared_kind` は固定表で `ReportKind::Proposal` に写すだけで、受信箱の待ちを作らない。通知の取り込み
  （`task_ops::notify_feed::sync_reports`）は `Proposal` を飛ばす（path-table の調査）。
- 守りの試験 `reports::tests::decision_loop_root_done_proposal_reports_reach_neither_inbox_nor_notices`（`crates/task-dispatch/src/reports/tests.rs`）
  が、`proposal` の報告は通知の出来事にも受信箱の件にもならず、同じ取り込みで普通の結果の報告は通知になることを示す（取り込みが
  動いていなくても通る試験にはしていない）。`crates/task-dispatch/src/reports.rs` の差分は無い。

## objective-ledger への引き継ぎ（ADR D2・D4）

- `COS_INSTRUCTION`（`crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs`）の末尾の「task や組織は変更しないこと」は、
  `objective.decide` が入る同じ変更で「変更は `objective.decide` と、その記録を `basis` に持つ操作だけ」の文に替える。
  `objective.decide` は main にも親の branch にも無いので、proposal-path では文を残した。
- `followups.json` の件名（facts の「提案」の `followups.json <番号>. <件名>`。root の events の `WorkerProgress` から読む）を D2 の
  目的ごとの判断の材料にする。指紋は進捗の提案の `proposal:<task id の先頭 12 字>:p<番号>` と番号の空間が違う（followups の番号は
  root の events の出現順）ので、`fingerprint_of` で件名をどう鍵にするか（例: 件名そのもの）を決める。
- facts に「案件の待ち」「同じ署名の失敗の回数」「判断済み: <鍵> <種類> <理由>」を足すのも objective-ledger（D2・D3）。
  足すときは `RootDoneFacts` と `facts_block` に足し、別の書き方を作らない。

## 未解決事項

- `crates/celerisctl/src/commands/add.rs:239` の run の中の `celerisctl add` の出力「celeris creates it as a draft in this run's project …」は、
  人の依頼が無い run では事実と違う（件名は root の提案に残る）。followups の範囲 check に celerisctl が無く、close は実装をしない leaf なので
  変えていない。objective-ledger か後の unit で「人が頼んでいれば下書き、頼んでいなければ root の提案に残る」に直す。
- `agent-docs/GOAL_TEMPLATE.md:15` に「変更提案は PROGRESS.md の「提案」節に書く」が残る（凍結した旧 `docs/PROGRESS.md` を前提にした goal の
  雛形。code からは読まれない）。docs の unit の対象 file の外で、close は実装をしない leaf なので変えていない。
- `config/skills/cos-operator/consult.md:26` の「事実ブロックの受け入れ判定（`review_verdict`）」は、facts の見出しが「達成条件（受け入れ条件ごと）」
  に変わった。合否の語（「合格」「判定の記録なし」）は同じなので意味は保たれる。語の揃えは skill と policy の版を変える unit
  （C 01M9XHZM6FSF の次の版）で行う。proposal-path は `config/skills/` を変えていない。
- 人の依頼の判定は決まった語（「後続を起票」など）の照合なので、別の言い方の依頼は読み落とす。読み落とした宣言は消えず root の提案として
  CoS に届く（task を作る側には倒さない）。
- 親も木の親も持たない support task（日次整理など）の run の宣言は、その task 自身が root になり、件名はその task の events と applied file に
  だけ残る（support task は root の完了のまとめの対象外）。
- 本番への移行: DB・config・API の変更は無い。昇格の後、root の完了のまとめの文面と、人の依頼の無い run の `followups.json` の扱いが変わる。
  config の書き換えは要らない。

## 提案

なし
