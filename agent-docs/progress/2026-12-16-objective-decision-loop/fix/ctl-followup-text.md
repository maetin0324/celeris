---
title: objective-decision-loop fix ctl-followup-text — celerisctl の run の中の add の出力・doc comment・READ_ONLY_HINT を新しい後続の扱いに直す
tasks: [01M9YC2H3QCA38P82CNKFFED7C]
status: done
updated: 2026-12-18
---
# fix / ctl-followup-text: celerisctl の後続の説明を「人が頼んだ run だけ draft、ほかは root の提案」に直す

完了日: 2026-12-18。final review（criterion 9・10）の blocking `removal_missing` への対応。挙動（`task_ops::followup`）は変えていない。

## 結論

- run の中の `celerisctl add` の出力、`queue` の doc comment、`READ_ONLY_HINT` が、旧い無条件の下書き化を書いていた。3 か所とも
  新しい挙動に直した。新しい文の内容: run の終わりに daemon（celeris）が宣言を読む。run の task に人が後続を頼んだときだけ draft の task になる。
  頼んでいなければ件名は root の提案として残り、task にも人の TODO にもならない。
- 出力文は関数 `queued_followup_message` に出し、試験 2 件で文面を固定した。旧い文面に戻すと、この 2 件と既存の試験に足した 1 行の assert の計 3 件が落ちることを確かめた。

## 実装前 brief

1. 根本原因: proposal-path が `task_ops::followup::absorb_followups_file` の挙動を「人が後続を頼んだ run だけ下書き、ほかは root の提案」
   （`person_asked_for_followups`、ADR-0098 付記 2026-12-16、ADR 2026-12-16-objective-decision-loop D1）に置き換えた。そのとき、
   同じ挙動を利用者に説明する celerisctl の文 3 か所を直していなかった。旧い説明が残っていたのは、run の中の `add` の出力・`queue` の doc comment と、
   読み取り専用の DB に書こうとしたときに出す `READ_ONLY_HINT` である。
2. 責務 owner: 挙動の owner は `task_ops::followup`（変えない）。説明文の owner は `crates/celerisctl/src/commands/add.rs` の `queue` と
   `crates/celerisctl/src/error.rs` の `READ_ONLY_HINT`。
3. 既存の再利用先: 判定の条件は `crates/task-ops/src/followup.rs` の `person_asked_for_followups` の doc（人の comment、人の発言を取り次いだ CoS の
   comment、人か人を取り次いだ CoS が作った task の objective）と `PROPOSAL_PREFIX` に合わせた。試験は既存の `add_tests.rs`（`add.rs` の
   `#[cfg(test)]`）と `tests/followups.rs` に足した。
4. 選択肢: (a) 文を直すだけ、(b) 出力文を関数に出して単体試験で固定する、(c) 共通の 1 文を定数にして出力と `READ_ONLY_HINT` で共有する。
   採用は (b)。(c) は `READ_ONLY_HINT` が `&'static str` の const で、別の const を連結できない。共有するには `READ_ONLY_HINT` を関数に変えるか
   macro が要り、説明文 2 つのために interface を変えることになる。2 つの文は同じ assert の helper（`assert_followups_are_conditional`）で
   検査し、文面がずれたら試験が落ちるようにした。
5. 新しい状態・分岐・fallback・port: 無し（純関数 `queued_followup_message` を 1 つ足しただけ）。
6. 撤去対象: 旧い説明の 3 か所（add.rs の doc comment「run の終わりに daemon が … `draft` として作る」、出力の「creates it as a draft in this run's
   project … when the run ends」、error.rs の「created in the run's project when the run ends」）。`--parent` などを断る文の「the follow-up is an
   independent task」も「a follow-up that becomes a task is an independent task」に直した（宣言が常に task になる、とは読めないようにするため）。
7. 不変条件: run の中の `add` の出力と `READ_ONLY_HINT` で `draft` を書く文は、どれも「人が後続を頼んだときだけ」（`only if a person asked`）の
   条件を同じ文に書く。頼んでいなければ件名が root の提案に残ることも書く。下の試験で確かめる。

## 直した file:line（提出時の HEAD）

- `crates/celerisctl/src/commands/add.rs:214-220` — `queue` の doc comment。run の終わりに daemon が読み、人が頼んだときだけ `draft`、
  ほかは root の提案と書いた。判定は `task_ops::followup` が持つことも書いた。
- `crates/celerisctl/src/commands/add.rs:232-235` — `--parent` / `--workspace` / `--cluster` を断る文。
- `crates/celerisctl/src/commands/add.rs:242` — `outln!` は `queued_followup_message` を出す。
- `crates/celerisctl/src/commands/add.rs:246-257` — 新しい関数 `queued_followup_message`（出力の 1 行）。
- `crates/celerisctl/src/error.rs:40-47` — `READ_ONLY_HINT` の後半（run の中の後続の宣言の説明）。

## 試験

- `crates/celerisctl/src/commands/add_tests.rs`
  - `queued_followup_message_says_draft_only_when_a_person_asked` — 出力の 1 行が `queued follow-up #n "<title>" in <file>` で始まり、
    `draft` を含む文はどれも `only if a person asked` を含む。`otherwise its title stays a proposal on the root task`、`when the run ends`、
    `neither a task nor a human TODO` を含む。
  - `read_only_hint_says_followups_are_drafts_only_when_a_person_asked` — `READ_ONLY_HINT` も同じ条件を書く（`not a task or a human TODO` を含む）。
  - doc に書いた理由: 既存の試験は、`tests/followups.rs` が出力の `queued follow-up #n` だけを、`tests/no_migrate.rs` が `READ_ONLY_HINT` の
    前半（`celerisctl cannot write to it`）だけを見る。文の後半が無条件の下書き化を書いていても通るので、この食い違いを検出できなかった。
- `crates/celerisctl/tests/followups.rs` の `add_inside_a_run_queues_a_followup_instead_of_opening_the_db` — 実行した celerisctl の出力が
  `stays a proposal on the root task` を含む、の assert を 1 行足した（`queue` が新しい関数の文を出していることを process の経路で確かめる）。
- 試験の file には旧い句を文字どおり書いていない（下の grep が試験にも当たらない）。

## 証拠（提出時の HEAD で実行。WU の基準は `$CELERIS_WU_BASE`）

- `cargo nextest run -p celerisctl` → exit 0、206 tests run: 206 passed, 0 skipped。
- 旧い文面での確認（code を一時的に旧い文に戻し、確認の後に戻した。commit していない）:
  `cargo nextest run -p celerisctl --no-fail-fast -E 'test(/conditional|says_draft_only|drafts_only_when|add_inside_a_run_queues/)'`
  → 3 tests run: 0 passed, 3 failed（上の 2 件と `add_inside_a_run_queues_a_followup_instead_of_opening_the_db`）。
- `grep -rn "creates it as a draft in this run\|created in the run's project when the run ends" crates/celerisctl/` → 0 件（exit 1）。
- `bash scripts/dev/test-affected.sh` → exit 0（対象 crate: celerisctl。nextest 206 passed、repo-health verdict=pass fail_grade=0）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 変更 path は `crates/celerisctl/` の 4 file と、この進捗ファイル。

## 変更

- `ctl-followup-text: run の中の add の出力・doc comment と READ_ONLY_HINT を、人が頼んだ run だけ draft・ほかは root の提案、の扱いに直す` —
  add.rs・error.rs・add_tests.rs・tests/followups.rs。
- `ctl-followup-text record: 実装前 brief・直した file:line・試験と検査の結果を進捗に書く` — この file。

## 未解決事項

なし（この unit の範囲）。I13 の旧い文が残る skill と運用手順は、並行する unit skill-ops-text が直す。

## 提案

なし
