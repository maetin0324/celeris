---
title: replay --apply は events から作れない行がある task を書き直さず、差だけを報告する
tasks: [01M9MYR72RHTQ1G7PB47G7BBNR]
status: done
updated: 2026-12-12
---
# replay --apply は events から作れない行がある task を書き直さず、差だけを報告する

完了日: 2026-12-12

依頼は task 01M9KX271JWQ2J70GVM3FYBFHW の進捗 [2026-12-12-replay-daemon-repair-rows](2026-12-12-replay-daemon-repair-rows.md) の
「提案」 1（同じ進捗の「未解決」の 1 つ目）。規則と理由は [ADR-0072](../adr/0072-task-execution-decomposition.md) の
「付記（2026-12-12）: `replay --apply` は events から作れない行を持つ task を書き直さない」（以下「付記」）。基準は `git merge-base HEAD main`。

## 結論

- `task_ops::replay::check_and_apply_execution` は、`apply` のとき、task の差に events から作れない行（`presence` の差で replayed が
  `<missing>`。再構築に無く DB にある行）が `work_units`・`runs`・`execution_plans` のどれかにあれば、その task の 3 つの表を書き直さない。
  その task の差はすべて mismatch に残し、戻り値の 4 つ目 `ReplayApplyOutcome` の `held` に task と行（`work_units:<key>`・`runs:<run_id>`・
  `execution_plans:v<version>`）を挙げる。作れない行の無い task は今までどおり 3 表とも書き直す（`ReplayApplyOutcome.rewritten`）。
- `celerisctl replay --apply` は書き直さなかった単位ごとに `APPLY_HELD task=<id> reason=rows_not_in_events rows=<行>,…` を出す。差が残るので
  exit 1。
- 決定の分（`check_and_apply_decisions`）にも同じ消え方があった（下の「## 決定の分を確かめた結果」）。同じ規則にした
  （`APPLY_HELD table=decisions …`）。
- 判定は `task_ops::replay` の `not_in_events`（`field == "presence"` かつ replayed が `MISSING`）の 1 か所。行の作り方（rebuild）・
  `--check` の出力の既存の項目・events は変えていない。

## 実装前 brief

1. 根本原因: `check_and_apply_execution` の書き直しは置き換え（`execution_plans_replace`・`work_units_replace`・`runs_replace` は task の行を
   `DELETE` してから再構築の行を入れる）で、差の種類を見ずに書き直していた。再構築に無く DB にある行（例: `RepairScheduled.unit` を足す前の
   repair の行）は消える。症状は `replay --apply` の後に行が無くなること（`--check` では `presence` の差、replayed `<missing>`）。
2. 責務 owner: `task_ops::replay::check_and_apply_execution`（書き直すかを決める所）と `check_and_apply_decisions`。出力は
   `celerisctl::commands::replay::run`。
3. 既存の再利用先: `diff_execution`・`diff_execution_plans`・`diff_decisions` の `presence` の差（作れない行はそのまま差に出ている）。
   既存の試験の helper（`sample_task`・`wu_spec`・`run_row`・`wu_transitioned`・`decision_request`）。
4. 選択肢: (a) 作れない行のある task は 3 表とも書き直さない（採用。依頼どおり。3 表は `plan_id`・`work_unit_id`・`depends_on` で参照し合う
   ので、一部だけ書き直さない E4b の理由が残る）。(b) 作れない行を残して他を書き直す（合成）: 残した行が書き直した版・行を正しく指すかを
   replay は確かめられない。(c) 作れない行を events から作る: 材料の event が無い（events は書き換えない）。戻り値は 4 つ目の `usize` を
   `ReplayApplyOutcome { rewritten, held }` に変えた（呼び出しの多くは `_` で受けるので、変えたのは件数を読む試験の 19 か所と celerisctl だけ）。
5. 新しい状態・分岐・fallback・port: 分岐 1 つ（作れない行があれば書き直さない）と型 `ReplayApplyOutcome`・`ReplayApplyHeld`。fallback・切替の flag は無い。
6. 撤去対象: 戻り値の `applied_task_count`（`usize`）と `check_and_apply_decisions` の `bool`（`ReplayApplyOutcome` に置き換え）。ADR-0074 付記 4. の
   「`replay --apply` はその task の行を消すので … `--apply` を使わない」には、付記で解いたことの注記を足した（本文は残す）。
7. 不変条件と試験: `--apply` は events から作れない行を消さない（`replay::tests::apply_held` の 3 件、celerisctl の
   `run_apply_keeps_a_task_with_a_row_not_in_events_and_fails`）。作れない行の無い task は書き直す（同じ試験の 2 つ目の task と、既存の
   `check_and_apply_execution_fixes_a_corrupted_index` など。書き直した試験は `ReplayApplyOutcome { rewritten: 1, held: [] }` を見る）。

## 変更（commit の件名）

- `replay-apply-hold: 直す前に落ちる試験（events から作れない行を持つ task と決定の表への replay --apply）` — 試験だけ（本体は変えない）。
- `replay-apply-hold: events から作れない行を持つ task と決定の表を replay --apply で書き直さず、APPLY_HELD と差を出す` — 本体・CLI・
  呼び出し元の試験・ADR-0072 付記・ADR-0074 付記 4. の注記・`docs/architecture-map.md` の replay の行。
- `replay-apply-hold: 進捗` — この file。
- `replay-apply-hold: 型の名を ReplayApplyOutcome・ReplayApplyHeld にする（task-ops の別の ApplyOutcome と分ける）` — 1 回目の test-affected の
  repo health が `dup.contract` の worsened 1 件（rust の型 `ApplyOutcome` が `knowledge.rs`・`knowledge_curation.rs`・`replay.rs` の 3 file に
  ある。base は 2 file）を出した（verdict は pass、exit 0）。意味の違う型なので名前を分けた。直した後は `worsened=0`。
- `replay-apply-hold: 進捗に提出時の検査を書く` — この file だけ。

変えた file: `crates/task-ops/src/replay.rs`、`crates/celerisctl/src/commands/replay.rs`、試験 `crates/task-ops/src/replay/tests.rs`
（子 module の宣言と `ReplayApplyOutcome` の assert）・`crates/task-ops/src/replay/tests/apply_held.rs`（新規）・
`crates/task-ops/src/execution/tests.rs`・`crates/task-dispatch/src/dispatcher/tests/tree.rs`（件数を `.rewritten` で読む）。

## 試験

| 試験 | 守る不変条件 | 既存の試験で検出できなかった理由 |
|---|---|---|
| `replay::tests::apply_held::apply_keeps_a_task_whose_work_unit_rows_events_cannot_rebuild`（task-ops、新規） | 欄の無い `RepairScheduled` の repair の行（`RepairScheduled.unit` を足す前の形）を持つ task は `--apply` で 3 表とも書き直されず（repair-1 も、壊した a の `status` も残る）、差（repair-1 の `presence`、a の `status`・`blocked_reason`）が返り、`held` に `work_units:repair-1` が出る。同じ呼び出しで、作れない行の無い task は書き直される（`rewritten` 1） | 既存の `--apply` の試験は索引の値を壊すか events にある行を消すだけで、DB にだけある行を `--apply` に当てていない |
| `replay::tests::apply_held::apply_keeps_a_task_whose_run_or_plan_rows_events_cannot_rebuild`（task-ops、新規） | `WorkerStarted` の無い run の行と `ExecutionPlanned` の無い版の行も同じ（`held` に `runs:r-orphan`・`execution_plans:v2`） | 同上 |
| `replay::tests::apply_held::apply_keeps_the_decisions_table_with_a_row_events_cannot_rebuild`（task-ops、新規） | `DecisionRequested` の無い決定の行があれば `decisions` の表を書き直さない（壊した dec-h1 の `status` も残る）。`held` は `task_id: None`・`decisions:dec-stray` | `replay_rebuilds_decisions_and_child_links` は表を空にして戻すだけ |
| `commands::replay::tests::held_line_names_the_task_or_the_decisions_table_and_the_rows`（celerisctl、新規） | `APPLY_HELD` の行の形（task / `table=decisions`、`reason=rows_not_in_events`、`rows=`） | 出力の行が新しい |
| `commands::replay::tests::run_apply_keeps_a_task_with_a_row_not_in_events_and_fails`（celerisctl、新規） | `celerisctl replay --apply` は作れない行（run の行）を消さず exit 1 | CLI の `--apply` の試験が無かった |

既存の試験の変更: `--apply` の件数を読む assert を `applied.rewritten` にした（意味は同じ）。`--apply` で書き直す試験 4 か所
（`check_and_apply_execution_fixes_a_corrupted_index`・`check_and_apply_execution_rebuilds_the_replanned_execution_plans_history`・
`replay_rebuilds_decisions_and_child_links` の 2 か所）は `ReplayApplyOutcome { rewritten: 1, held: Vec::new() }` と比べ、作れない行の無い task が
今までどおり書き直されることを確かめる。弱めた・消した試験は無い。

## 直す前の失敗と直した後の通過

```
cargo nextest run -p task-ops --no-fail-fast -E 'test(/replay::tests::apply_held::/)'
```

1. 直す前の commit（`replay-apply-hold: 直す前に落ちる試験…`。試験は旧い戻り値〈`usize`・`bool`〉で書いた）で実行: exit 100、
   `3 tests run: 0 passed, 3 failed`。要点:
   - `apply_keeps_a_task_whose_work_unit_rows_events_cannot_rebuild`: `--apply が events から作れない行を消した`、`left: ["a"]`、
     `right: ["a", "repair-1"]`（その前の `--check` の assert〈repair-1 の `presence`、replayed `<missing>`〉は通った）。
   - `apply_keeps_a_task_whose_run_or_plan_rows_events_cannot_rebuild`: `--apply が events から作れない run の行を消した`。
   - `apply_keeps_the_decisions_table_with_a_row_events_cannot_rebuild`: `--apply が events から作れない決定の行を消した`。
2. 提出時の HEAD で実行（試験は `held` の assert を足した版）: 下の「## 証拠」。

## 決定の分を確かめた結果

- 消え方: 同じものがある。`check_and_apply_decisions` は差があると `decisions_replace`（`DELETE FROM decisions` の後に再構築の行を入れる）を
  呼ぶので、`DecisionRequested` の無い行は消える。上の試験 3 件目が直す前の commit で落ちて示した。
- 製品の中でその行ができる経路: 見つからなかった。`decisions` に行を入れるのは `insert_decision_tx` だけで、呼び出しは
  `apply_tree_event_tx`（`DecisionRequested` を積む書き込みの中）と `decisions_replace`（replay 自身）の 2 か所
  （`grep -rn insert_decision_tx crates/task-core/src`）。読めない event は `read_event_rows` が error を返して replay を止める（黙って
  飛ばさない）。`tasks` の行を消す writer は無い（`grep -rn "DELETE FROM tasks" crates/task-core/src` が 0 件）。当たるのは手で入れた行と
  壊れた DB だけ。
- 対応: execution と同じ規則にした（付記 4.）。表は全 task の決定を 1 度に書き直すので、止める単位は表（`ReplayApplyHeld.task_id = None`）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

commit `replay-apply-hold: 型の名を ReplayApplyOutcome・ReplayApplyHeld にする…` の HEAD で実行した。その後の commit はこの進捗 file だけを変える。

- 受け入れ 0: `cargo nextest run --status-level pass -p task-ops -p celerisctl --no-fail-fast -E 'test(/replay::tests::apply_held::/) |
  (package(celerisctl) & test(/commands::replay::/))'` → exit 0、`7 tests run: 7 passed`（新規 5 件と celerisctl の既存 2 件）。
  直す前の失敗は上の「## 直す前の失敗と直した後の通過」の 1.（exit 100、`3 tests run: 0 passed, 3 failed`）。
- 受け入れ 1・2: `bash scripts/dev/test-affected.sh` → exit 0（約 17 分）。repo health `verdict=pass exit=0 … fail_grade=0 new=0 worsened=0`、
  web の型検査（`tsc -b`）と unit 試験 `Test Files 108 passed (108)`・`Tests 777 passed (777)`、nextest（celeris・celeris-campaign・
  celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・task-ops・task-worker）`7323 tests run: 7323 passed (15 slow), 33 skipped`。
- 受け入れ 2: `cargo clippy --workspace -- -D warnings` → exit 0。
- 受け入れ 2: `cargo fmt --all -- --check` → exit 0。
- `python3 scripts/dev/check-architecture-map.py` → `OK: 1167 件のパスを確認した`。`sh scripts/dev/progress-index.sh --check` → ok。

## release の差し戻し（2026-12-12、2 回目の提出）

release の差し戻しは、この task の範囲の外の不安定な試験による。コードは変えていない。

- 事実: 1 回目の提出の HEAD（commit『replay-apply-hold: 進捗に提出時の検査を書く』）の release gate は段 `cargo-test` の 1 本だけで落ちた
  （release の準備の log `/local/celeris/state/releases/.deliveries/01M9MYR72RHTQ1G7PB47G7BBNR/<1 回目の提出の HEAD>/prepare.log`、
  `gate failed at step 'cargo-test'`）。落ちた試験は `celeris-campaign::dagbench_process recovery_notice_continuation_celeris_after_wait`
  （360 秒、`crates/campaign/tests/dagbench_process.rs:334` の panic `stage control_2_run_to_completion stalled (child did not exit;
  insurance 240s)`）。nextest は `9177 tests run: 9176 passed (32 slow), 1 failed, 28 skipped`。落ちた 1 件は replay と関係が無い。
- この試験が負荷の下で止まる件は、別の task 01M9MMY3CPBA17GV9VNYGEXJ36（dagbench-stall）が直している。この task では dagbench の試験と
  `crates/campaign` の code を変えていない。
- replay の差分は 1 回目の提出のまま main に入っている（1 回目の提出の HEAD は main の祖先）。2 回目の提出では task の branch を main に
  fast-forward し（main の clippy-tests の 10 commit を取り込んだ）、その後に main に入った replay-implicit-main の 4 commit の上へ
  この節の commit を rebase した。branch の main との差は、この節の追記だけである。
- main の上で確かめた結果（提出時の HEAD で実行。基準の `git merge-base HEAD main` は main そのもの）:
  - `cargo nextest run -p task-ops -p celerisctl -p task-dispatch -E 'test(/replay/)'` → exit 0、`44 tests run: 44 passed, 2975 skipped`
    （replay-implicit-main の試験を含む。取り込む前の main では 39 件）。
  - `cargo nextest run -p task-ops -p celerisctl -E 'test(/apply_held/) | test(/commands::replay/)'` → exit 0、`7 tests run: 7 passed`。
  - `cargo clippy --workspace -- -D warnings` → exit 0。main の検査の入口（`.config/celeris/workspace.toml`・`CLAUDE.md`）の
    `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
  - `cargo fmt --all -- --check` → exit 0。
  - `bash scripts/dev/test-affected.sh` → exit 0。基準が main なので、変えた file はこの進捗 file だけで、走る crate の試験は無い
    （`repo-health: mode=doc-only`、`verdict=pass exit=0 … fail_grade=0 new=0 worsened=0`、`test-affected: 試験対象の変更なし（docs のみ等）`）。
    replay の試験は上で明示して流した。
  - `sh scripts/dev/progress-index.sh --check` → exit 0。

## 本番を変えていないことと、触れていないもの

- 本番の DB・config・release・daemon には触れていない（in-memory の DB の試験だけ）。本番の DB に `replay --apply` を当てていない。本番への
  移行は無い（設定の欄・DB の列・event は足していない）。
- goal-loop の task（01M9297Q5X48W0KRTP7Q02MFMS とその子孫）と、その branch・決定・WU に触れていない。

## 未解決

- 作れない行を持つ task（`RepairScheduled.unit` を足す前の repair の行など）は、`--apply` でも直らず差が残る（行を作る材料が events に無い）。
  直すには行を作る event の欄を足す変更か、人が行の要否を決めて直す（付記 6.）。本番の DB にそういう task が何件あるかは確かめていない
  （本番の DB に触れない制約。`celerisctl replay --check` の `presence` の差で replayed `<missing>` の行を数えれば分かる）。
- 進捗 [2026-12-12-replay-daemon-repair-rows](2026-12-12-replay-daemon-repair-rows.md) の「未解決」2・3（暗黙の unit main、並列 WU の run の行）は
  後続の 2 task の範囲で、この task では変えていない。暗黙の unit main の差は値の差（replayed `ready`、stored `done`）なので、この規則では止めず
  今までどおり `--apply` が events に合わせる。

## 提案

1. 人が本番で `celerisctl replay --check` を流し（読み取りだけ）、`presence` の差で replayed `<missing>` の行を持つ task の数を確かめる。
   その数を見て、その行を差として残し続けるか、人が行ごとに要否を決めて直すかを決める（ADR-0074 付記 4. は events を後から足さないと
   決めている）。
