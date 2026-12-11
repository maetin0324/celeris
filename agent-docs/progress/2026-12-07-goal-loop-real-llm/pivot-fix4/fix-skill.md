---
title: fix-skill — CoS の skill に出す前の検査 celerisctl strategy check と同じ版の書き直しを書き、cos-operator を版 11 に上げる
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-skill（WU、pivot-fix4）

結論: ADR [2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-11（pivot-fix4）D1・D2・D4・D6 を
CoS の skill `cos-operator` に写し、`metadata.version` を 10 から 11 に上げた。足した試験 `strategy_rewrite_skill_` 2 件は直す前の skill の文で落ち、
直した後に通る。code（Rust の本体・TS）は変えていない。LLM 0、本番に触れていない。`celerisctl strategy check` の実装は leaf fix-detail、
型に合わない版が key を占めない直しは leaf fix-key、拒否の理由を次の run に返す直しは fix-key（D4）が担う。この skill はその後の挙動を書く。

## 実装前 brief

1. 根本原因: C11 の試行（raw `real-llm-pivot-stopped-20261211T0537Z`、記録 [adr.md](adr.md) の 1〜5）で、v2 の書き手（文書 task の worker の run）は
   出す前に文書を検査する手段を持たず、skill も文書 task の objective に検査と書き直しの手順を写させていなかった。拒否の表の `strategy_invalid` は
   「次の版を作る」、`strategy_idempotency_conflict` は「版の番号を上げる」だけで、型の誤りを同じ版で書き直す手が無かった。開いた `rejected` の決定は
   CoS が閉じたと推定される（未確認）が、CoS が答えない規則が無かった。
2. 責務 owner: CoS の手順の正本 `config/skills/cos-operator/strategy-review.md`（手順 1・次の版の依頼の節・拒否の表）と `SKILL.md`・`SOURCE.md`。
3. 既存の再利用先: 試験 `crates/task-api/tests/strategy_next.rs` の `skill_text()`・`section()`（pivot-fix3 の `strategy_next_skill_` が使う）。
   skill の文の規則は ADR 付記 pivot-fix4 D1〜D4・D6 をそのまま写した。
4. 選択肢: (a) 次の版の依頼の節だけに書く、(b) 文書 task の objective の正本である手順 1 に書き、次の版の依頼の節と表から同じ 2 行を写す。
   checkpoint の replan と手順 4 も手順 1 の形を使うので (b) を採った。表は、CoS の起票の 422 と書き手の承認の要求の検査で同じ code が出るので、
   前置きで 2 つの文脈を分け、行ごとに「CoS の起票」「書き手」の手を書いた。
5. 新しい状態・分岐・fallback・port: 無し（文書と試験だけ）。
6. 撤去対象: `strategy_invalid` の行の「指摘を直した次の版を作る」だけの文（CoS の起票の手として残し、書き手の手を足した）、
   `strategy_idempotency_conflict` の行の「同じ版に 2 つの sha256 がある」（型に合う別の sha256 の記録があるときだけ出る、に直した）。旧い経路・config 欄は無い。
7. 不変条件: 手順 1 と次の版の依頼の節が `celerisctl strategy check`・exit 0・同じ版・`strategy:<strategy_id>:v<n>`・key を占めないを含み、
   次の版の依頼の節が開いた `rejected` に CoS が答えない規則を含む。表の 2 行が path・期待する型・同じ版・出す前の検査を含む
   （`strategy_rewrite_skill_` 2 件）。pivot-fix3 の `strategy_next_skill_` 2 件と operations.md の登録表の試験は今どおり通る。

## 変えたこと

- `config/skills/cos-operator/strategy-review.md`
  - 手順 1（文書 task の objective）: 「出す前の検査」（`strategy-approve-v<n>` を書く前に `celerisctl strategy check strategy/<strategy_id>/v<n>.json` で exit 0）と
    「書き直し」（理由の欄の path・期待する型・例のとおりに同じ版・同じ name・同じ `idempotency_key` で書き直す。型に合わない版は key を占めない。
    `source.kind` が `celeris_task_run` なら `actor.id` は書き直す run の id）の 2 行。`actor.id` の行は raw の `rejected-4`（`actor.id が成果物を記録した run と違う`、
    `strategy/mod.rs` の `check_actor`）から足した。
  - 「案件の controller から戦略の次の版の依頼」の節: 契約の正本に付記 pivot-fix4 を足した。手順 2 の objective に上の 2 行を写すことと、
    `rejected_by` の文字列 → 並びの例。手順 5 に、開いた `rejected`・`rejected-<k>` に CoS は答えず取り下げないこと（取り下げは cos-inbox-triage で
    目的の変更として escalate に当たる）、正しい版が出ればその決定に誰も答えなくても `strategy-approve-v<n>` が開くこと（D4）。
  - 「拒否の code ごとの次の手」: 前置きに、`strategy_` の code は書き手の承認の要求の検査でも出て、422 でも決定でもなく次の run の前置きに返ること、
    CoS はこの返しに関わらず形の誤りの `rejected` にも答えないこと。`strategy_invalid` の行に path・期待する型・例を読むこと、CoS の起票の手（次の版）と
    書き手の手（型の誤りは同じ版で書き直し、検査が exit 0 になってから出し直す）。`strategy_idempotency_conflict` の行を code に合わせ、
    `key_sha256s`（同じ task の同じ name の型に合う成果物と、人が承認した同じ版の sha256。`strategy_approval.rs`・`strategy_gate.rs`）に別の sha256 があるときだけ
    出ること、型の誤りの書き直しでは出ないこと、出たら版を上げること、型に合うが意味の検査に落ちる版を run の終わりに残さないこと（D3: 記録されると key を占める）。
- `config/skills/cos-operator/SKILL.md`: `metadata.version` 10 → 11、表の strategy-review.md の行に出す前の検査と同じ版の書き直し。
- `config/skills/cos-operator/SOURCE.md`: version 11 の 1 行。
- `crates/task-api/tests/strategy_next.rs`: 試験 2 件（下）。

## 足した試験

| 試験 | 守る不変条件 | 既存の試験で検出できない理由 |
|---|---|---|
| `strategy_rewrite_skill_document_objective_checks_before_submitting` | 手順 1 と次の版の依頼の節が出す前の検査・同じ版の書き直し・key を占めないを書き、次の版の依頼の節が開いた `rejected` に CoS が答えない規則を書く（D1・D4） | `strategy_next_skill_` は pivot-fix3 の語（回答を待たない・genre）だけを見る。skill の文で API の挙動は変わらない |
| `strategy_rewrite_skill_refusal_rows_follow_the_codes` | 表の `strategy_invalid`・`strategy_idempotency_conflict` の行が書き手の次の手を書く（D2・D3・D6） | 表の行の文を読む試験は 2 つの 422 の行（`strategy_next_skill_`）だけ |

直す前に落ちることは、`strategy-review.md` を base の版（`git show HEAD:<path>`）に一時的に戻して確かめた（2 件とも FAIL、
`strategy_invalid` の行に『path』が無い・節『手順』に『celerisctl strategy check』が無い）。戻した後に 2 件とも pass。

## 証拠（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`。結果は下の表。

| # | コマンド | 結果 |
|---|---|---|
| 1 | `cargo nextest run -p task-api --test strategy_next -E 'test(strategy_rewrite_skill_) \| test(strategy_next_skill_)'` | exit 0、4 passed |
| 2 | 同じ試験を base の skill の文で | 2 件 FAIL（直す前に落ちる） |
| 3 | `bash scripts/dev/test-affected.sh` | exit 0。対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker と web。nextest 6522 passed・33 skipped、doc test ok、web unit 108 files・777 tests passed |
| 4 | `cargo clippy --workspace -- -D warnings` | exit 0 |
| 5 | `cargo fmt --all -- --check` | exit 0（試験の 1 行を `cargo fmt --all` で直した後） |
| 6 | `bash scripts/dev/check-doc-links.sh` | exit 0、`check-doc-links: ok` |
| 7 | `sh scripts/dev/progress-index.sh --check` | exit 0、`progress-index --check: ok` |

## 検査

上の表の 3〜7 は commit「pivot-fix4 fix-skill: CoS の skill に出す前の検査 …」の後の HEAD で実行した。`sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は
この記録・`config/skills/cos-operator/{SKILL,SOURCE,strategy-review}.md`・`crates/task-api/tests/strategy_next.rs` の 5 つだけ。
C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・goal-loop-eval・評価器の prompt・rubric・`approval-item5.json` は変えていない。

## 未解決事項

- `celerisctl strategy check` は leaf fix-detail が実装する。この WU の時点の HEAD にはまだ無い。skill の文は ADR D1 の CLI の形
  （`celerisctl strategy check <path> [--task <id>]`、exit 0/1）に合わせた。fix-detail が形を変えたら、integrate-fix で skill の文も直す。
- 「型に合わない版は key を占めない」（D3）と「文書の検査の拒否は決定にならず次の run に返る」（D4）は leaf fix-key の直しの後の挙動。
  統合の前の main の挙動とは違う。
- 型に合うが意味の検査に落ちた版が記録された後の `strategy_idempotency_conflict` の手は「版の番号を上げる」と書いた。その次の版の `supersedes` が
  承認されていない前の版を指すときに他の検査を通るかは試験していない（未確認）。書き手が出す前の検査を使えばこの場面は起きない。

## 本番への移行

本番の DB・config は変えない。release の昇格の後、本番 KB の skill は人が
`celerisctl skills import config/skills --name cos-operator --root <kb_root>` で取り込む（SOURCE.md の既存の手順と同じ）。
