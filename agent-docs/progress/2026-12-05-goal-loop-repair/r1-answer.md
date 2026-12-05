---
title: "goal-loop 2 r1-answer: R1 の問いに人が答えたら待ちを解き、同じ問いを繰り返さない。R1 の条件を ADR に付記する"
tasks: [01M929K53MDY503P2V924EMPS1]
status: done
updated: 2026-12-05
completed: 2026-12-05
---
# goal-loop 2 r1-answer: R1 の問いに人が答えたら待ちを解き、同じ問いを繰り返さない。R1 の条件を ADR に付記する

親 01M9297Q5X48W0KRTP7Q02MFMS の子 2「既知の不具合の修復」の対象 (a)・(d) と (e) の R1 の Python の扱い。

完了日: 2026-12-05

## 結論

- (a) 不具合は残っていた（下の「直す前に落ちた試験」）。直した: 人の答えの既存の記録（再開の行 `pc/resume/question`）を snapshot の
  decisions に kind `resume`・root_key = 答えた問いの key で載せ、TS の R1 は答えた key を聞かず待たずに次の規則へ進む。
  子がさらに終端になれば新しい key で 1 回聞く。
- (d) ADR `agent-docs/adr/2026-11-27-r1-stall-shadow.md` の末尾に「## 付記（2026-12-05、R1 の答えの扱いと r1-ts の条件）」を足した。
- (e) R1 の Python（`r1_rule.py`・`r1_bench.py`）を import・実行する経路は、同じ dir の識別実験の道具と手で流す command だけで、
  controller の経路（`crates/`・`control-ts/`・`scripts/`・`web/`・`config/`）には無い。ADR の「撤去」の決定は変えず、付記に結果を書いた。
- 新しい状態・型・レイヤー・event の種類・表・列・config の欄・snapshot の欄は足していない。golden（`control-ts/fixtures/`）は変えていない。
  本番の config・controller の mode・release は変えていない。LLM の評価 run は起動していない。

## 実装前 brief

1. 根本原因: R1 の問いに人が答えると、P1-G の `resume_blocked` が再開の行（validation `pc/resume/question`、schema
   `celeris.project-resume/1`、`basis.question_key`）を書き、phase を `active` に戻す。しかし `project_decider_ts::snapshot_decision` は
   A3 の記録（`celeris.project-decision/1`）だけを snapshot の decisions に載せ、再開の行を捨てていた。TS の `escalateOnce` は同じ key の
   escalate の行だけを見て `pc/r1-stall/waiting`（人の待ち）を返す。R1 の key は終端の子の数で決まるので、子が終端にならない限り待ちが続き、
   R1 は規則 1c（写し・記録・見守り・評価・起票より前）なので、案件の controller は先へ進まなかった。症状は TS の待ち、原因は snapshot に
   答えが無いことと、TS の R1 が答えを見ないこと。
2. 責務 owner: 答えを snapshot に写すのは snapshot の判断の履歴を組む `task_dispatch::project_decider_ts`（`build_snapshot` と
   `snapshot_decision`）。答えた key を聞かない判断は TS の `decide` の規則 1c（`control-ts/src/domains/project_controller.ts`）。
3. 既存の再利用先: 再開の行（`project_resume.rs` が書き、保持の掃除は `pc/resume/%` を消さない）、snapshot の decisions の欄と
   `SnapshotDecision` の型、`escalateOnce`、試験の `project_cos` の fake の script・`grant`・`resumes`、vitest の `strategySnapshot`・`cp`・`stall`・`decision`。
4. 選択肢:
   - (i) snapshot の `authority.grants[].question_key` を TS が読む → 却下（提案の却下 dismiss が載らない。許可が期限切れになると問いが戻る）。
   - (ii) `escalateOnce` を全部の key で「答えがあれば聞かずに進む」にする → 却下（no_progress・root_failed・attempts_exhausted などの
     ほかの問いの挙動が変わる。範囲外）。
   - (iii) 再開の行を snapshot の decisions に載せ、R1 の規則だけが答えた key を飛ばす → 採用。答えの正本は既存の行のまま、TS は
     snapshot だけで判断できる。
   - 窓: 判断の履歴は新しい 64 件で、見守りの `continue` が 1 時間ごとに積もると約 3 日で答えの行が窓から外れ、同じ key を聞き直して
     Rust の `pc/authority-answered` の待ちに戻る。そこで窓より古い答えの行も末尾に載せる。
5. 新しい状態・分岐・fallback・port: 状態・表・列・event・config の欄・snapshot の欄は無し。snapshot の decisions の kind に値 `resume` を
   使う（既存の再開の行を表す値。`SnapshotDecision` の型は変えない）。分岐は Rust の `snapshot_decision` の 1 つ（再開の行の読み方）と、
   TS の R1 の 1 つ（答えた key を飛ばす）。fallback・port は無し。
6. 撤去対象: `dispatcher/project_resume.rs` の定数 `RESUME_RECORD_SCHEMA`・`QUESTION_RESUME_RULE` を `task_dispatch::project_controller` に
   移した（書く側と読む側が 1 つの定数を使う。dispatcher への逆向きの依存を作らない）。旧い経路・設定・API は無い。
7. 不変条件と試験:
   - 答えた key の R1 は待たずに次の規則へ進み、同じ key を聞き直さない（escalate の行が窓の外に出ても）。前の key の答えは今の key を
     黙らせない。子がさらに終端になれば新しい key で聞く。別の stall の root は聞く → vitest の `project_controller_r1_stall_answer_*` 3 件。
   - 答えの行は no-progress の連続に数えず、連続も切らない → vitest の `…_is_not_counted_as_a_no_progress_decision` と、Rust の
     progress_epoch の検査。
   - 答えは既存の判断の記録（再開の行）に残り、次の snapshot に載り、64 件の窓を超えても残る → Rust の
     `project_recovery_r1_stall_answer_reaches_the_snapshot_decisions`。
   - 既存の判断は変えない → golden の比較（15/15）と既存の vitest・Rust の試験。
   - 既存の試験で検出できない理由: vitest の `second_time_waits_…` は答えの無い 2 回目しか置かない。Rust の K34・K35 は判断の行と問いの数
     だけを見て snapshot の中身を見ない。どちらも答えの後の TS の判断を試していなかった。

## 変更

- `control-ts/src/domains/project_controller.ts`: 規則 1c で、kind `resume`・root_key = key の判断がある stall の root を飛ばす
  （`stallKey`・`answered`）。`SnapshotDecision.kind` の説明を足した。
- `control-ts/src/domains/project_controller.test.ts`: describe「project_controller r1 stall answer」の 3 件
  - `project_controller_r1_stall_answer_clears_the_wait_and_does_not_ask_again`
  - `project_controller_r1_stall_answer_is_per_key_and_a_new_terminal_child_asks_again`
  - `project_controller_r1_stall_answer_is_not_counted_as_a_no_progress_decision`
- `crates/task-dispatch/src/dispatcher/project_decider_ts.rs`: `decision_history`（新しい 64 件＋窓より古い答えの行。答えの行は 1 つ古い
  判断の progress_epoch を写す）、`snapshot_decision` が `pc/resume/question` の行を `answer_decision` で kind `resume` にする。
- `crates/task-dispatch/src/project_controller.rs`: 定数 `RESUME_RECORD_SCHEMA`・`QUESTION_RESUME_RULE`（`project_resume.rs` から移した）。
- `crates/task-dispatch/src/dispatcher/project_resume.rs`: 移した定数を `crate::project_controller` から使う。
- `crates/task-dispatch/src/dispatcher/tests/project_recovery.rs`: `project_recovery_r1_stall_answer_reaches_the_snapshot_decisions`。
- `agent-docs/adr/2026-11-27-r1-stall-shadow.md`: 付記（r1-ts の条件・答えの扱い・Python の確認）。

commit（件名）:

- goal-loop 2 r1-answer: R1 の問いへの人の答えを snapshot の decisions に載せ、答えた key の R1 は待たずに進む。ADR に付記する

## 直す前に落ちた試験（修正の前の作業ツリーで実行。基準は git merge-base HEAD main）

試験を先に足し、`project_controller.ts`・`project_decider_ts.rs` を直す前に流した。

- `corepack pnpm@12.6.0 -C control-ts exec vitest run src/domains/project_controller.test.ts -t "r1 stall answer"` → exit 1（2 failed・1 passed）
  ```
   FAIL  … > project_controller_r1_stall_answer_clears_the_wait_and_does_not_ask_again
  AssertionError: expected 'pc/r1-stall/waiting' to be 'pc/root-in-flight' // Object.is equality
   FAIL  … > project_controller_r1_stall_answer_is_per_key_and_a_new_terminal_child_asks_again
  AssertionError: expected false to be 'r1_stall:B:4' // Object.is equality
        Tests  2 failed | 1 passed | 38 skipped (41)
  ```
  通った 1 件（`…_is_not_counted_as_a_no_progress_decision`）は、答えの行が連続の数え方を変えないことの回帰の試験で、base でも通る。
- `cargo nextest run -p task-dispatch -E 'test(project_recovery_r1_stall_answer)'` → exit 100（1 failed）
  ```
  thread '…::recovery::project_recovery_r1_stall_answer_reaches_the_snapshot_decisions' panicked at
  crates/task-dispatch/src/dispatcher/tests/project_recovery.rs:731:10:
  the answer is in the snapshot decisions
       Summary [   0.386s] 1 test run: 0 passed, 1 failed, 2008 skipped
  ```

## 直した後に通った試験

- 同じ vitest → exit 0（`Tests  3 passed | 38 skipped (41)`）
- 同じ nextest → exit 0（`1 test run: 1 passed, 2008 skipped`）

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

- 受け入れ 0: `corepack pnpm@12.6.0 -C control-ts typecheck && corepack pnpm@12.6.0 -C control-ts test` → exit 0
  （vitest `Test Files 6 passed (6)`・`Tests 154 passed (154)`、scripts の node --test も通過）
- 受け入れ 1: `corepack pnpm@12.6.0 -C control-ts compare project_controller` → exit 0（`project_controller: 15/15 matched`）。golden は変えていない
- 受け入れ 2: `grep -q 'project_controller_r1_stall_answer_' control-ts/src/domains/project_controller.test.ts` → exit 0
- 受け入れ 3: `grep -qE '^## 付記.*2026-12-05' agent-docs/adr/2026-11-27-r1-stall-shadow.md && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/check-doc-links.sh`
  → exit 0（`check-adr-numbers: ok (488 files)`・`check-doc-links: ok`）
- 受け入れ 4:
  - `cargo fmt --all -- --check` → exit 0
  - `cargo clippy --workspace -- -D warnings` → exit 0
  - `bash scripts/dev/test-affected.sh` → exit 0（対象 celeris・celeris-campaign・celeris-script・celerisctl・llm-proxy・task-dispatch と
    control-ts。nextest `4119 tests run: 4119 passed (9 slow), 11 skipped`、bundle を読む試験の SKIP 0 件、repo-health
    `verdict=pass new=0 worsened=0`、control-ts の typecheck・test・ts-verify --grade 通過）
- `sh scripts/dev/progress-index.sh --check` → exit 0
- `bash scripts/dev/check-health.sh` → exit 0（`verdict pass`、findings の new 0・worsened 0。deps.cycle の新しい組なし）

## LoC と重複（基準は git merge-base HEAD main。起票時の main の head と同じ）

測定: base の commit から `git show <base>:scripts/dev/source-size-report.py`・`…/source-size-report.toml` を取り出し、
`--exclusive-classes --rev <base|HEAD> --format json` で両方を数えた。

| 区分 | base → HEAD の差 |
|---|---|
| production（全言語） | +75 |
| production Rust | +66 |
| production TypeScript | +9 |
| 試験（external_test） | +183（Rust +97・TypeScript +86） |
| own_total_with_tests | +258 |
| docs（ADR の付記・この進捗） | +178 |

- 増えた理由（production）: Rust の `decision_history`（窓＋窓より古い答え、progress_epoch の写し）と `answer_decision`（再開の行の読み方）、
  定数 2 個の移動（`project_resume.rs` −3 行・`project_controller.rs` +6 行）。TS は規則 1c の答えの判定と型の説明。
- 重複: 増やしていない。再開の規則名と schema は書く側と読む側で 1 つの定数を使う（移す前は書く側だけにあった）。答えの判定の正本は
  既存の再開の行で、TS は snapshot だけを読み、数え直さない。repo health の重複の規則も new 0。

## 未解決

- `crates/task-core/src/project_proposal.rs` の `SnapshotDecision.kind` の doc comment は「`ProjectAction` の `kind`」のままで、kind
  `resume` の行を書いていない（task-core を変えると test-affected の範囲が workspace のほぼ全部に広がるので、この task では触らなかった）。
  説明は TS の `SnapshotDecision.kind` と Rust の `ANSWER_DECISION_KIND`・`decision_history` の doc にある。次に task-core のその file を
  変える task で 1 行足す。
- ほかの問いの key（`no_progress:`・`root_failed:`・`attempts_exhausted:` など）も、コードを読んだ範囲では、人が答えた後に TS の
  `escalateOnce` が同じ key の escalate の行を見て待ちを返す。R1 と同じ形の待ちが実際に残るかは、この task の範囲外で試験していない（未確認）。

## 提案

- 上の「ほかの問いの key」の答えの扱いを、key ごとに「答えた後に何をするか」を決めてから同じ答えの行（kind `resume`）で直す task を
  起こすか、親の子 1 の監査の結果で決める。
