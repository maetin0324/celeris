---
title: worker が答え待ちの決定を key を変えて出し直す — 前置きに答え待ちを出し、同じ決定の出し直しは待ちにする
tasks: [01M9CM3MEDB5TEFJG2PCTNE1HY]
status: done
updated: 2026-12-09
---
# worker が答え待ちの決定を key を変えて出し直す — 前置きに答え待ちを出し、同じ決定の出し直しは待ちにする

完了日: 2026-12-09

task 01M9BPT8T211KHY6G8SGVR54E5 の進捗（`agent-docs/progress/2026-12-08-needed-before-hold.md`）の「提案」2. の実装。

## 結論

- 方式は (b)。WorkUnit の run の前置きに「## 答えを待っている決定（ADR 2026-12-09）」節を出し、その unit が答えを待っている
  未回答の決定の key・問い・選択肢・推奨を 1 行ずつ書く。worker がその決定を key と問いを変えずに `result.json` の `decisions` に
  書くと、新しい決定にはせず、その unit を答えまで止める（受信箱は 1 件のまま）。(a) 受信箱で束ねることはしない。
- 理由と規則は [ADR 2026-12-09-worker-decision-reask](../adr/2026-12-09-worker-decision-reask.md)（D1 方式、D2 規則、D3 前置き、
  D4 受け取り、D5 回答・取り下げ・監査）。2026-11-18 の ADR（rejected-worker-decisions-reach-human）の D3 に例外の付記を足した。
- 「答えを待っている決定」の規則（LLM なし）: 同じ節点が出した open の決定で、`needed_before` がその unit の key か
  `stage:<段階>`、または key がその unit の `needs_decisions` にあるもの（待ちの規則 `held_by_decisions` の open の行の部分）。
  「同じ決定の出し直し」は key と問いの文字列が同じものだけ。key が違えば、問いが似ていても別の決定として記録する。
- 待ちの規則（`task_ops::decision::hold` の `held_by_decisions`・`names_unit`・昇格・止め直し、ADR-0079 付記 2026-12-08）は
  変えていない。`hold` には読むだけの関数 `waiting_decisions`・`waiting_keys` を足した（`names_unit` を使う）。

## 原因（ADR の「原因」と同じ）

1. 前置きの「人の決定」節（`leaf_decision_lines`）は回答済みの決定だけを出し、未回答の待ちを出さない。本件の real-eval の
   worker は待ちを知らずに作業を始め、入力が無いことに気づくまでに約 1.88 USD を使った。
2. worker が既にある決定を待つ手段が無い。既にある key を同じ問いで書くと `prepare_worker_decisions` は読み直しとして捨て、
   unit を止めない。本番の 2 件目（real-eval-pilot-output、本番 DB を読み取り専用で確認）は「決定 real-llm-pilot-run と同じ答えを
   入れてください」「この決定で止まります」と書いており、止まるために key を変えて出し直していた。2 件は `needed_before`
   （`["real-eval"]`）と選択肢の key（ran / stopped / not-run）が同じで、key と問いの文は違った。

## 変更

- `test: 答え待ちの決定の前置きと同じ決定の出し直しの再現（ADR 2026-12-09-worker-decision-reask を足す）` — ADR と再現の試験
  （`crates/task-dispatch/src/dispatcher/tests/tree_decisions/reask.rs`）。直す前の API だけで書いた。
- `fix: 答えを待っている決定を WorkUnit の前置きに出し、同じ決定の出し直しは新しい決定にせず答えを待つ` — 本体。
  - task-core `decision`: `PENDING_DECISIONS_HEADING`、`pending_line`（束ね・拒否のまとめと同じ要約の関数 `summary_line` を共有）、
    `prepare_worker_decisions` の引数 `waiting` と `WorkerDecisionBatch.waits`。
  - task-ops `decision::hold::waiting_decisions`（D2 の規則）。
  - task-worker: `WorkUnitPromptContext.pending_decisions`（`docs/protocol/worker-protocol.schema.json` を `UPDATE_SCHEMA=1` で
    作り直した）、`preamble::pending_decisions_section`、`build_prompt` が「人の決定」節の直後に出す。
  - task-dispatch: 前置きの文脈（`work_unit_prompt_context`）と `Dispatcher::worker_decisions`（`waiting` を渡し、`waits` なら
    `self_hold`）。
  - 文書: `docs/protocol/worker-protocol.md`、`docs/architecture-map.md`（決定の要求の行）。
- `fix: leaf の決定の 2 つの節を task_ops::decision::leaf_decision_lines にまとめ、dispatcher の行数を増やさない` —
  `leaf_decision_lines` が回答の行と答え待ちの行（`LeafDecisionLines`）を返す。repo health の `size.responsibility-growth`・
  source-size（`dispatcher.rs`・`work_units.rs` は閾値 2000 行を超えていて増やせない）に合わせた。
- `fix: 出し直しの止めと進行の 1 行を WorkerDecisionBatch に、答え待ちの key を hold::waiting_keys に置き、dispatcher の行を増やさない`
  — `WorkerDecisionBatch::holds_self`・`wait_notes` と `hold::waiting_keys`。dispatcher の module の本体の行の合計
  （閾値 8000 を超えている既存の指摘）を base 以下にした。

## 試験

再現の試験は偽のアダプタと一時ディレクトリだけで、実 LLM・外部ネットワーク・sleep・壁時計に頼らない（`run_until_quiet` の
20 ms は既存の helper の待ち合わせの間隔で、判定に使わない）。12-08 の dispatch の経路は直っているので、待ちの経路を通らずに
同じ場面を作った: unit y の run 1 が決定 w1（`needed_before: self`）を出して止まった後、w1 が open のまま y の run を起こしたときの
前置きを dispatcher の関数（`work_unit_prompt_context` → 全 harness が使う `build_prompt`）で組み、y の run の `result.json` を
dispatcher の読み取り（`worker_decisions`、worker の終わりと同じ関数）に通す。

| 試験 | 確かめること | 守る不変条件・既存の試験で検出できない理由 |
|---|---|---|
| `worker_reask_prompt_lists_waiting_decision`（task-dispatch） | w1 が open のまま y の run を起こすと、前置きに見出しと `- w1 question w1（選択肢: org-vault=org vault / manual=manual entry。推奨: org vault）` が入る。w1 に答えると答え待ちの節は消え、答えが「人の決定」節に入り、y が走って root は done | 受け入れ条件 1。既存の試験は止めた unit を答えまで走らせないので、走った run の前置きを見ない |
| `worker_reask_redeclare_waits_without_new_decision`（task-dispatch） | y の run が w1 を key と問いを変えずに書くと、新しい決定は無く（受信箱は w1 の 1 件）、`self_hold`、進行の 1 行が出し直しを残し「already used」の拒否にならない。答えると y が走り答えの行を持つ。答えた後の同じ書き込みは今までどおりの読み直し（止めない） | 受け入れ条件 1 と 2（回答・読み直しの既存の挙動）。既存の試験は答え待ちの決定の出し直しを書かない |
| `worker_reask_other_question_stays_separate`（task-dispatch） | 同じ節点・同じ unit で key の違う決定 w2 は新しい決定として記録され、受信箱に w1・w2 の 2 件。w1 だけ答えても y は w2 を待ち、w2 に答えると y が走って 2 つの答えを持つ。key が同じで問いの違う要求は今までどおり `rejected` のまとめになる | 受け入れ条件 2（別の問いを束ねない）。直す前も直した後も通る |
| `worker_redeclared_waiting_decision_waits`（task-core） | `prepare_worker_decisions`: `waiting` の key を同じ問いで書くと `waits`、問いの違う重複は拒否のまとめ、`waiting` に無い記録済みの key は読み直し、key の違う同じ問いは新しい決定 | 規則の境界。既存の試験は `waiting` を渡さない |
| `pending_line_lists_key_question_options_and_recommendation`（task-core） | 前置きの 1 行が束ね・拒否のまとめと同じ要約 | 書式の共有 |
| `leaf_prompt_lists_pending_decisions_and_how_to_wait`（task-worker） | 前置きの節の見出し・行・指示（出し直さない・key と問いを変えずに書いて終える）と、「人の決定」節の後に置くこと。空なら出ない | 前置きが空のとき 1 バイトも変わらない |

各試験の最後に `assert_replay_is_clean`（events からの replay が DB の行と一致する）を確かめる（task-dispatch の 3 本）。

### 直す前（試験だけの commit「test: 答え待ちの決定の前置きと…」で実行）

`cargo nextest run -p task-dispatch -E 'test(worker_reask_)'` → **exit 100**（全文は run の artifacts の `before-fix.txt`）。

```
        FAIL (1/3) task-dispatch dispatcher::tests::tree_decisions::reask::worker_reask_prompt_lists_waiting_decision
    panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/reask.rs:124:5:
    # Task: browser capability ...（前置きの全文。「答えを待っている決定」の節も「question w1」の文字列も無い）
        FAIL (2/3) task-dispatch dispatcher::tests::tree_decisions::reask::worker_reask_redeclare_waits_without_new_decision
    panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/reask.rs:151:5:
    the re-declared w1 holds y: ["worker の決定の要求を記録できませんでした（ADR-0079 D7）: decision w1: the key is already used on this node"]
     Summary [   3.589s] 3 tests run: 1 passed, 2 failed, 2063 skipped
```

通った 1 本は `worker_reask_other_question_stays_separate`（直す前の挙動を確かめる試験なので、直す前も通る）。

### 直した後（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch -p task-core -p task-worker -E 'test(worker_reask_) | test(worker_redeclared_) | test(pending_line_) | test(leaf_prompt_lists_pending)'`
  → exit 0、6 tests run: 6 passed（全文は run の artifacts の `after-fix.txt`）。
- 決定の既存の挙動（回答・取り下げ・needed_before の待ち・束ね・拒否のまとめ・非木の決定・API の decisions・schema）:
  `cargo nextest run -p task-dispatch -p task-core -p task-ops -p task-api -p task-worker -E 'test(decision) | test(needed_before_hold) | test(worker_reask) | test(worker_redeclared) | test(pending_line) | test(leaf_prompt) | test(withdraw) | test(nontree) | test(tree_decisions) | test(schema)'`
  → exit 0、264 tests run: 264 passed（`withdraw_cancels_the_held_units`・`worker_declared_decisions`・`needed_before_hold_*` 4 本・
  `rejected_worker_decision_reaches_the_inbox_and_holds_the_leaf`・task-api の `decisions` を含む）。

## 検査（提出時の HEAD で実行。基準は git merge-base HEAD main）

- `bash scripts/dev/test-affected.sh` → exit 0。nextest 9033 tests run: 9033 passed（35 skipped）、web の tsc -b と vitest
  108 files・777 tests passed、test-ts-verify 20 passed、repo-health verdict=pass（fail_grade 0、new 0、worsened 0）。
  1 回目は repo-health の source-size と `size.responsibility-growth` で exit 1（`dispatcher.rs` 2075 > 2074、`work_units.rs`
  2061 > 2053、dispatcher の module の合計 32243 > 32228）。上の 2 つの fix の commit で行を移して直した。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。

## 守ったこと（受け入れ条件 4）

- 本番の DB・config・release・daemon は変えていない。本番 DB は事実の確認に `sqlite3 -readonly "file:…?mode=ro"` で 2 件の決定の
  行を読んだだけ。
- goal-loop の task（01M9297Q5X48W0KRTP7Q02MFMS とその子孫）とその branch・決定・WU に触れていない。決定に答えていない。
- 待ちの規則（`held_by_decisions`・`names_unit`・`promotions`・`ready_holds`・`hold_row` と ADR-0079 付記 2026-12-08）は変えていない。
  `git diff $(git merge-base HEAD main) -- crates/task-ops/src/decision/hold.rs` は `waiting_decisions`・`waiting_keys` の追加と
  module の説明の差し替え（消した行は説明の 1 行だけ）。

## 未解決

- 決定が出た時点で既に走っていた run は前置きを組んだ後の決定を知らないので、同じ問いを別の key で出しうる（受信箱に 2 件）。
  ADR D1 の理由で daemon は束ねない。走っていた unit を答えまで止めるかは、同じ依頼で起票された別の task（提案 1・3）の範囲。
- 待ちの経路がすべて直ると、答え待ちの決定がある unit の run は起きず、前置きの節は出ない（ADR の「範囲の外」）。
- 出し直しの受け取りは、worker が key と問いを前置きのまま写すことに依る。問いを書き換えると、今までどおり拒否のまとめとして
  人に出る（2026-11-18 D3）。実 LLM の worker がそのとおり写すかは確かめていない（未確認）。

## 提案

- 提案 1・3 の task が「走っていた unit を答えまで止める」を入れた後、この ADR の D3・D4 が要るかを見直す（要らなければ
  前置きの節と `waits` を消す。残すなら、待ちの経路の誤りへの備えとして残す理由をその task の ADR に書く）。
