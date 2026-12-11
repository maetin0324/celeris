---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: unify-read
status: done
completed: 2026-12-11
---
# WU unify-read: 解放の材料の読みを judge_node と 1 つに寄せ、writer の doc と ADR に呼び出し元の一覧を書く

ADR-0079 付記（2026-12-10）1. の残りを閉じた。(1) 解放 `SqliteStore::decision_resolve_apply_tx_at`（fix-release）の材料の読み
（節点の決定の行・events・unit の行）を、`work_units_judge_node_tx` と同じ store の中の 1 つの関数 `judge_materials_tx` に寄せた。
signature と解放の規則は変えていない。(2) store の中の核 `work_units_apply_judged_tx` を呼ぶ writer の doc に、受けた行を書いてよい
理由を書いた。(3) ADR-0079 付記（2026-12-10）に 12.（消した公開の口、公開の判定つきの書き込みの一覧、呼び出し元と担当 unit）を足した。
基準は `$CELERIS_WU_BASE`。範囲の中で直せたので replan は申告していない。

## 実装前 brief

1. 根本原因: 判定の材料の読みが store の中に 2 つあった。`work_units_apply_judged_tx`（木の root を `get_locked` で引いて決定の行を
   読み、events を読む）と `decision_resolve_apply_tx_at`（決定の行の `root_id` から決定の行を読み、events と unit を読む）。
   `work_units_judge_node_tx` は unit を別に読んでから核を呼んでいた。読み方が分かれると、材料の形（順・絞り込み）が片方だけ変わる
   余地が残る。症状は無い（どちらも同じ transaction の中で読む）。
2. 責務 owner: `crates/task-core/src/store/execution/judged.rs`（判定つきの書き込みと材料の読み）。解放の書き込みは
   `store/execution/decisions.rs` で、読みは judged に寄せる。
3. 既存の再利用先: `decisions_tx`・`events_tx`・`checkpoint_window::select_work_units`（transaction 版の読み）、`JudgeContext`。
   試験は `store/judged_write_tests.rs`、task-ops の `needed_before_hold_*`・decision の試験、task-dispatch の `needed_before_hold_*`。
4. 選択肢: (a) 決定の行と events の読み `judge_context_tx`（核が使う）と、それに unit の読みを足した `judge_materials_tx`
   （`work_units_judge_node_tx` と解放が使う）の 2 段にし、核の書く側を `judge_rows_tx` に分ける → 1 回目の提出の形。核を呼ぶ 4 つの
   writer（採用・replan・recover・repair）で unit を読まずに済むが、store の本体の行が 12 行増え、repo health の
   `size.responsibility-growth` で落ちた（下の「前回の check の不合格」）。(b) 採用: 材料の読みを `judge_materials_tx` 1 つにし、
   核 `work_units_apply_judged_tx` は「読んだ unit を使わず渡された行をそのまま返す組み立て関数」で `work_units_judge_node_tx` を
   呼ぶ。材料の読みも、1 行ずつ口に通して書く処理も 1 か所になる。代わりに核を呼ぶ 4 つの writer で、使わない節点の unit の SELECT
   が書き込みの transaction の中で 1 回増える（節点の unit は `task_id` で絞った数行〜数十行）。行の clone（渡された行の 1 回分）も増える。
5. 新しい状態・分岐・fallback・port: 無し。store の中の関数は `judge_materials_tx`（`pub(in crate::store)`）の 1 つだけ増えた。
   公開 API は変えていない。
6. 撤去対象: `decision_resolve_apply_tx_at` の中の決定の行・events・unit の読み（`decisions_tx`・`events_tx`・`select_work_units` の
   直接の呼び出しと `use`）。`work_units_judge_node_tx` の中の unit の直接の読み。
7. 不変条件: 解放と判定つきの書き込みは同じ材料（節点の決定の行〈`created_at` 昇順、節点のもの〉・events・`seq` 昇順の unit）を書き込みの
   IMMEDIATE transaction の中で読む。解放の戻り先の規則、event の順、`Ok(None)` の条件（決定の状態と節点の一致）は変えない。既存の
   試験（`judged_write_*`、`needed_before_hold_*`、decision の回答・取り下げ・訂正、`cluster_wait_*`）で確かめる。

## 直し方と理由

| 場所 | 直し方 |
|---|---|
| `crates/task-core/src/store/execution/judged.rs` | `judge_materials_tx(tx, task_id) -> (JudgeContext, Vec<WorkUnitRow>)`（木の root の決定の行のうち節点のもの、節点の events、`seq` 昇順の unit。`pub(in crate::store)`）を材料の読みの 1 つの関数にした。`work_units_judge_node_tx` は `judge_materials_tx` → `build` → 1 行ずつ `judge` → `apply_rows_tx`。核 `work_units_apply_judged_tx` は渡された行を返す組み立て関数で `work_units_judge_node_tx` を呼ぶ（読みと書きの処理を持たない）。module doc に、核の呼び方、受けた行を書いてよい理由が各 writer の doc にあること、材料の読みが 1 か所であることを書いた |
| `crates/task-core/src/store/execution/decisions.rs` | `decision_resolve_apply_tx_at` は決定の行の状態と節点の確認（`expect`・`task_id`）だけを自分で行い、材料は `judge_materials_tx` で読む。決定の行の `root_id` から読む形をやめ、判定つきの書き込みと同じく節点の task の木の root から読む（決定の行の `root_id` は `tree::root_id_of(task)` で書かれるので同じ木）。`select_work_units`・`events_tx` の `use` を消した |
| `tree.rs` `execution_plan_adopt_tree_tx` | doc: 採用は新しい版の新しい行だけを足す（核の `inserted`。既存の行は書き換えない） |
| `tree.rs` `tree_adopt_apply_tx` | doc: 結ぶ unit の行は同じ transaction の CAS（`expect_unit_status`・子が無い・kind task）で確かめた行、他の行は読み直した今の行 |
| `repair.rs` `execution_plan_replan_tx` | doc: 新しい key の行は新しい行、書き換える既存の行は id で読み直した行に計画の欄・状態・明示の操作（`ReplanUpdate::onto`）だけを当てたもの |
| `repair.rs` `repair_apply` | doc: `work_units` は新しく足す repair の行だけ |
| `work_units.rs` `recover_work_unit` | doc: 口に通す行は `expected` でなく CAS の UPDATE の後に読み直した行。`expected` は CAS の条件にだけ使う |
| `agent-docs/adr/0079-recursive-task-decomposition.md` 付記（2026-12-10）12. | 消した公開の口（`decision_resolve_apply`・`decision_resolve_apply_tx`、`work_units_apply_judged_tx` の公開）、材料の読みの 1 本化、公開の判定つきの書き込みの表（行の出所・呼び出し元・担当 unit）、口の無い書き込みが残る呼び出し元の性質 |

試験は足していない。この unit は読みの場所を 1 つにする変更と doc で、守る不変条件（同じ transaction の中で読む・戻り先の規則）は
既存の試験が検出する（fix-release の `needed_before_hold_race_release_*`、`judged_write_*`、decision の試験）。

## 前回の check の不合格と直し方

1 回目の提出（2 段の読み + `judge_rows_tx`）は、celeris が run の後に走らせた `celeris:repo-health/1` で落ちた。再現の command と出力:

`bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 1、
`FAIL size.responsibility-growth crates/task-core/src/store/authority.rs:1: module の本体の行（空行・注釈・use・mod 宣言を除く）の合計 16871 が閾値 8000 を超えた（単位 crates/task-core/src/store）`、
report の baseline は `value 16859 → head_value 16871`（worsened）。

増えたのは judged.rs の `judge_context_tx`・`judge_rows_tx` の見出しと本体で、decisions.rs の読みを消した分（約 10 行）より多かった。
上の brief 4. の (b) に直し、同じ command が exit 0、`verdict=pass … new=0 worsened=0 existing=742`、store の行は `16859 → 16856`
になった（閾値を下げる・別 module に逃がす直し方は取っていない）。

## 口の無い書き込みが残る呼び出し元（ADR 12. の最後の項の根拠。提出時の HEAD の grep）

`grep -rn "\.work_units_apply(\|\.work_unit_transition(\|\.work_unit_transition_with_events(" crates --include=*.rs` から試験と store を除いた
もの。書く状態は該当の行の周りを読んで確かめた。決定の待ちの判定が要るかは表の 1〜16 の外で未検討。

| 呼び出し元 | 書く状態 |
|---|---|
| `task-dispatch/src/dispatcher/cluster_job_wait.rs` 311・377 | クラスタ job の待ち・終了（fold が直す） |
| `dispatcher/credential_gate.rs` 172 | `blocked(waiting_for_auth)` |
| `dispatcher/phase_integration.rs` 239・1093・1303・1363 | 統合 WU の `pending` への戻し（running から）・`running`（merge 候補の stale）・`blocked(question)`・`failed` |
| `dispatcher/tree_units.rs` 1063・1198・1264 | `failed`（子の作成の失敗）・`blocked(infra)`・`cancelled` |
| `dispatcher/work_units.rs` 660・958・1485 | 段の reopen の `done` → `pending`・`blocked(question)`（worktree の準備の失敗）・`running` |
| `dispatcher/worker_finish.rs` 1301 | `failed` |
| `task-ops/src/decision.rs` 586 | 親の unit の `cancelled`（節点の取り消し） |
| `task-ops/src/decision/hold.rs` 470 | 止め直し `rehold_ready`（remove-rehold で消す） |
| `task-ops/src/integrate_task/phase.rs` 62 | 統合の回答の `pending` |

## 直した後の通過の出力（提出時の HEAD で実行）

`bash scripts/dev/test-affected.sh` の cargo の分（`judged_write_*`・`needed_before_hold_*`・decision の回答・取り下げ・訂正・`cluster_wait_*`
を含む）が `9106 tests run: 9106 passed (12 slow), 35 skipped`。

直す前に落ちる試験は置いていない（この unit の目的は読みの場所の 1 本化と doc で、挙動は変えない）。

## 検査（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`。commit は「unify-read: 解放の材料の読みを judge_materials_tx に寄せ、核を呼ぶ writer の doc に行の出所を書き、
ADR-0079 付記に公開の判定つきの書き込みの一覧を足す」、「unify-read: 進捗の WU file（…）」と、check の直しの
「unify-read: 判定の材料の読みを judge_materials_tx 1 つにし、核は judge_node を通す（repo health の store の行の増加の直し）」。

- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0（deno_core の deprecated の warning は依存 crate のもので、前からある）。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0、`verdict=pass`（new 0・worsened 0・existing 742。store の
  本体の行 16859 → 16856）。
- `bash scripts/dev/test-affected.sh` → exit 0。冒頭の check-health（base は auto）は `verdict=pass`（new 0・worsened 0・existing 742）。
  cargo は `9106 tests run: 9106 passed (12 slow), 35 skipped`（対象 crate は celeris・celeris-campaign・celeris-credentiald・celeris-mcp・
  celeris-script・celerisctl・e2e・llm-proxy・routing-eval・task-api・task-core・task-dispatch・task-ops・task-worker）。web（task-core の
  変更が理由）は typecheck（tsc -b）と unit 試験（vitest 108 files・777 tests passed、node --test 110 pass）が通り、test-ts-verify も
  20 passed。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の path は ADR-0079、`store/execution/{judged,decisions,tree,repair,work_units}.rs` とこの file
  （commit の後に再確認。下の「範囲の check」）。

## 未解決・引き継ぎ

- 口の無い書き込み（上の表）のうち、段の reopen と統合の回答が書く `pending` は、決定の待ちの判定を通らない。表の 1〜16 の外で、
  この task の範囲ではない。`pending` の unit は dispatch gate の昇格（`hold::write_transitions`）で `ready` にする時に判定されるので、
  `ready` で見える競合は無いと見込むが未確認。

## 提案

- 口の無い `pending` の書き込み（段の reopen・統合の回答）が決定の待ちを見るべきかを、remove-rehold の後に別の task で確かめる
  （付記 1. の不変条件は `pending` も挙げている）。
