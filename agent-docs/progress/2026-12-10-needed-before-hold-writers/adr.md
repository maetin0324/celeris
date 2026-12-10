---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: adr
status: done
completed: 2026-12-10
---
# WU adr: ADR-0079 の付記（2026-12-10）— 判定を書き込みの transaction の中で行う形と、全経路の競合の表

task 01M9E8CT4T25MBRKH0XPH7MZWT の設計の unit。ADR-0079 の末尾に「## 付記（2026-12-10）: 書き込みの transaction の中で待ちの規則を当て、
dispatch の前の止め直しを撤去する」を足し、ADR 2026-11-21-cluster-job-wait-worker-decisions の D2・D3 に置き換えの注記を足した。
コード（`crates/`・`web/`・`scripts/`）は変えていない。基準は `$CELERIS_WU_BASE`。

## 書いたこと（付記の番号）

- 契機: 付記（2026-12-09）10. の止め直しの欠点（commit から dispatch まで待ちのある unit が見える、止めの経路が 2 つ）と、「書く時点で止める」
  経路も判定の読みが transaction の外にあること。結果は止めの取りこぼし・起こしの取りこぼし・古い行の書き戻し（`update_work_unit_tx` は id
  だけで行全体を書く）の 3 つ。
- 1. 原則: unit を `ready`・`needs_continuation` に書く側、決定を出す側、解放する側のどれも、判定に使う決定の行・events・unit の行を自分の
  書き込みの IMMEDIATE transaction の中で読む。規則の意味は変えない。
- 2. 口: store の writer は `task_ops::decision::hold` が渡す `&dyn Fn`（`instance_register_if` の `admit` と同じ形）を transaction の中で呼ぶ。
  渡すのは同じ transaction で読んだ unit・決定の行・events、返るのは止めの行と遷移（解放は戻す行と遷移）。store は決定を解釈しない。口の中で
  `SqliteStore` の関数を呼ばない（`SqliteStore::lock` の `Mutex` を writer が持つ）。口は省けない引数にする。
- 3. 競合の表: 18 行（5 つの writer、解放、`promote_newly_ready`・`finish_phase_integration` の昇格、`after_answer`、`settle_external`、`tree_adopt`、
  クラスタ job の終了、子の done の写し、run の終わり、決定を出す側〈`worker_decisions`〉、採用・replan〈`plan_hold_writes`〉、子 task の作成、
  leaf の dispatch）× 決定を出す経路 2 つ（(W) `worker_decisions`、(P) 採用・replan）。各行に thread（tick・API・credential）、基準の commit の
  判定の読み、(W)・(P) との競合、直す unit か直さなくてよい理由を書いた。
  - 直す unit: 1 fix-port、2 fix-credential、3〜5 fix-repair、6 fix-release、7〜10 fix-tick、11・16 fix-adopt、12 fold、13〜15 fix-decide。
  - 直さなくてよい行: 17 子 task の作成（`tree_child_create` が同じ transaction で `ready` かつ子が無いことを確かめる）、18 leaf の dispatch
    （`acquire_work_unit_lease` が同じ transaction で状態を確かめる。lease の class）。
- 4. 選択肢: A（口。採用）、B（書き込みを task-ops に移す）、C（規則を store に写す）、D（止め直しを残す）、E（楽観的な確認）、F（process の lock）、
  G（A と止め直しの併用）。採否の理由は付記の表。
- 5. 高 risk の class: store・credential・worker-finish を変える。lease は変えず、`recover_work_unit` の CAS を保ち、口は CAS の後・commit の前に呼ぶ。
  events・event-apply（`task_ops::replay`）は変えない。
- 6. `waited_units` を畳む: クラスタ job の終了は通常の遷移 → `needs_continuation` の後に止めの遷移。v1 の上限は `blocked(question)` を保ち、回答の
  後に `after_answer` が止める。付記（2026-12-09）5. の (a)・(b)。(b) は運用者が昇格の前に読み取り専用の SQL で 0 行を確かめ、行があれば
  昇格しない（SQL の本文は closeout が進捗の「本番への移行」に書く）。
- 7. 撤去するもの: `hold::rehold_ready`・`hold::ready_holds`・`dispatcher/work_units.rs` の呼び出し・`hold::promotions` の `ready` の部分・`hold.rs` の
  止め直しの説明、transaction の外の読みで書き込みを判定する呼び出し、`decision::waited_units` と `release_rows` の `waited` の分岐、
  `job_end_target` の直接の `blocked(decision)`。付記（2026-12-09）の 10. と 5. の `waited_units` の項を置き換えた（本文は残し、両方の項に
  置き換えの注記を 1 項ずつ足した）。
- 8. 足さないもの: 状態・`blocked_reason`・DB の列・表・migration・event の種類・設定の欄・新旧の切替・fallback・lock・thread・dispatch の直前の照合。
  ADR 2026-12-09-worker-decision-reask の D3・D4 は変えない。

## 調べたこと（表の thread と読みの根拠）

- tick: `Dispatcher::tick` の `drain_completions`（worker・reviewer の完了 → `finish_worker_result_with` → `worker_decisions`）、
  `apply_cluster_job_notice`（`&mut self`）、`crates/celeris/src/daemon/tick_loop.rs` の `delivery::tick`。
- credential: `Dispatcher::tick_credential_waits` が `std::thread::spawn` で `CredentialResumer::process` を起こす。
- API: `crates/task-api/src/execution.rs`（`prepare_human_plan_adoption` → `execution_plan_adopt_tree_tx`、`put_plan_audited`、
  `prepare_adopt` → `tree_adopt_apply`）、決定の回答（`task_ops::decision::plan_answer` → `plan_effect` が外で読み、
  `decision_resolve_apply_tx` は決定の状態だけを確かめる）。
- 外で読む判定: `hold::held_unit_ids`（`store.decisions_list`・`store.events_for`）、`decision::holds_unit`、`plan_effect`。
  `recover_work_unit` は決定を読まない（CAS と checkpoint の導出だけが transaction の中）。`credential_resume::requeue_work_unit` は
  `work_units_for` で読み `work_unit_transition` で書く。`tree_child_create` と `acquire_work_unit_lease` は同じ transaction で unit の状態を確かめる。

## 受け入れ条件（WU）との対応

0. 付記に原則（1.）・口の形（2.）・競合の表（3.）・選択肢と理由（4.）・高 risk の class（5.）・撤去するもの（7.）・足さないもの（8.）がある。
1. 競合の表の 18 行すべてに、直す unit の key（fix-port・fix-credential・fix-repair・fix-release・fix-tick・fix-adopt・fold・fix-decide）か、
   直さなくてよい理由（17・18）がある。
2. 付記の 7. に「付記（2026-12-09）の 10. と 5. の `waited_units` の項を置き換えた」とあり、付記（2026-12-09）の両方の項にも注記を足した。
   ADR 2026-11-21-cluster-job-wait-worker-decisions の D2・D3 に置き換えの注記がある。
3. 差分は 2 つの ADR とこの file だけ（下の「検査」の範囲）。

## 検査（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`。提出時の HEAD は件名「adr: ADR-0079 付記（2026-12-10）— 判定を書き込みの transaction の中で行う形と全経路の競合の表、
cluster job の ADR の D2・D3 に置き換えの注記」の commit（この後の commit はこの節の記録だけ）。

- `bash scripts/dev/test-affected.sh` → exit 0（約 18 秒）。「試験対象の変更なし（docs のみ等）」。`repo-health: verdict=pass exit=0`
  （new 0、worsened 0）。`doc.links`・`adr.numbers`・`progress.index`・`human-text` は pass、`source-size` は doc_only で not_applicable。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0（出力なし）。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変えた path は `agent-docs/adr/0079-recursive-task-decomposition.md`・
  `agent-docs/adr/2026-11-21-cluster-job-wait-worker-decisions.md`・この file の 3 つ。

## 未解決・引き継ぎ

- 口の型の名前と、口に渡す行の束ね方（構造体の欄）は fix-port が決める。付記 2. は形（`&dyn Fn`、渡す行と返す行、store を呼ばない）だけを決めた。
- 6. (b) の SQL の本文と期待値・行があったときの手順は closeout が進捗の「本番への移行」に書く。
- 3. の表の 12（クラスタ job の終了）は fold が、止めの形の置き換えと同じ変更で判定を transaction の中に移す。fold の範囲 check が
  `crates/task-dispatch/src/dispatcher/cluster_job_wait.rs` とクラスタ job の終了を書く store の関数を許すかは未確認。
