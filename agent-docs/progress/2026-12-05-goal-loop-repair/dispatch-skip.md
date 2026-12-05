---
title: 行の無い案件を指す task 1 件で dispatcher の tick 全体を Err にしない（D5.3 の task 単位の扱い・dispatch-skip-core と gate-paths）
tasks: [01M929K5321Z84YKKXJH3Y7JYR]
status: done
updated: 2026-12-05
---
# 行の無い案件を指す task 1 件で dispatcher の tick 全体を Err にしない

完了日: 2026-12-05

WorkUnit dispatch-skip-core（1 本目）・gate-paths（final review・設計 review・親の途中評価の起動口）・close-dispatch-skip（2 段の統合の後の検査と仕上げ）の記録。

## 直す前の失敗

試験 `crates/task-dispatch/src/dispatcher/tests/dispatch_project_row_missing.rs` を直す前の code で流した
（`cargo nextest run -p task-dispatch --lib -E 'test(dispatch_project_row_missing_)'` → exit 100、2 tests run: 0 passed, 2 failed）。

```
thread 'dispatcher::tests::dispatch_project_row_missing::dispatch_project_row_missing_skips_only_that_task' panicked at crates/task-dispatch/src/dispatcher/tests/dispatch_project_row_missing.rs:67:25:
one task with a missing project row must not fail the tick: Store(Invalid("project 01M92AV3ZMV3FF0SHEJ6HT4RVJ of task 01M92AV3ZMN1TN15R4DBHTZX8A is not in the store; the run's Project.request cannot be read"))

thread 'dispatcher::tests::dispatch_project_row_missing::dispatch_project_row_missing_store_failure_fails_the_tick' panicked at crates/task-dispatch/src/dispatcher/tests/dispatch_project_row_missing.rs:109:5:
assertion `left == right` failed
  left: Running
 right: Ready
```

- 1 件目: 行の無い案件を指す task 1 件で tick 全体が `Err` になり、同じ tick の普通の task も dispatch されない。
- 2 件目: store の失敗（`projects.request` の列が無い）で tick は `Err` になるが、その時点で task は既に Running だった。`run_extras` が
  lease と `WorkerStarted` の後に呼ばれるためで、直す前は行の無い task も lease・`WorkerStarted` を持ったまま tick が落ちていた。
- `tasks.project_id` に外部キーは無く（migration 0006）、store は `foreign_keys` を変えないので、行の無い案件を指す task は `insert` で置いた。
  `DROP TABLE projects` は毎 tick の `ready_tasks`（止めている案件を引く）も落とすので、store の失敗には列の名前の変更を使った。

## 変更
- `dispatch-skip-core: 行の無い案件を指す task だけを admit の案件の行の gate で見送り、tick 全体を Err にしない`
  - `prompt_ancestors.rs`: `chain_lineage` は `Result<Option<TaskLineageContext>, StoreError>`（行が無ければ `Ok(None)`、store の失敗だけ `Err`）。
    `chain_project`（列で最初に案件を持つ task）、`lineage_fact`（admit の fact。行が無ければ task id・案件 id を `tracing::warn!`）、
    `review_lineage`（review の起動口が `None` を今までと同じ `Err` に写す）を置き、`lineage`・`project_request` を消した。
  - `dispatch_admission.rs`: eligible の後・disk の critical の前に `AdmissionFact::ProjectRow` を求め、`AdmissionInput.project_row` が false なら
    `AdmissionStop::ProjectRowMissing` で止める（2 本目以降も）。module の doc の順の一覧と飛ばさない gate の一覧を直した。
  - `dispatch_run.rs`（`dispatch_one`）: lineage を fact として集めて値で持ち（作業場所の dir と同じ let-else で起動の前に取り出す）、
    `run_extras` に渡す。見送りは `Quiet` と同じく何もせず `Ok(false)`（warn は `lineage_fact` が出す）。
  - `run_context.rs`（`run_extras`）: 受けた lineage に子の要約を足すだけで、祖先と案件を読み直さない。
  - `review_spawn.rs`・`health_review/design_gate.rs`: `review_lineage` で `None` を今までと同じ `Err` に写す最小の変更だけ。
  - 試験: `dispatcher/tests/dispatch_project_row_missing.rs`（2 件）、`dispatch_admission/tests.rs` の `dispatch_project_row_missing_admit_*`（3 件）と
    既存の順の試験 2 件の一覧に `ProjectRow` を足した。`run_extras` を呼ぶ既存の試験は `run_extras_reading_lineage`（tests/mod.rs）に替えた。
  - ADR 2026-11-21-strategy-evidence-contract に「## 付記（2026-12-05、D5.3 の task 単位の扱い）」、ADR 2026-11-14-dispatch-admission-order に
    「## 付記（2026-12-05、案件の行の gate）」、`docs/architecture-map.md` の「run を起こすかの判断」の行の gate の一覧に案件の行を足した。

## 設計の判断（design_gate.rs は review-gate の高 risk class）
- run を起こさない境界は変えていない。行の無い task は今までどおり run を起こさず、変えたのは「tick 全体の Err」→「その task だけを ready のまま見送る」。
  見送りの記録は `tracing::warn!` だけで、新しい型・状態・event の種類・`TaskWait`・表・config の欄は足していない（足したのは既存の enum の variant 2 つと
  `AdmissionInput` の欄 1 つ）。
- `design_gate.rs` は `prompt_ancestors::lineage` を消したことに合わせ、`review_lineage(&self.store, &chain_to_root(&self.store, task)?)?` に替えただけで、
  挙動（行が無ければ `Err`、run を起こさない）は変えていない。見送りに替えるのは gate-paths。
- repo health の `size.responsibility-growth`（`dispatch_one` 1011 行・`run_extras` 415 行・dispatcher module の 32191 行が base の値）を増やさないため、
  warn を `lineage_fact` に置き、`run_extras` は子の要約を受けた lineage に直接 push する形にし、`dispatch_one` の冒頭の注釈を doc に移した。

## 直した後（dispatch-skip-core の提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo nextest run -p task-dispatch --lib -E 'test(dispatch_project_row_missing_)'` → exit 0、5 tests run: 5 passed
  （`dispatch_project_row_missing_skips_only_that_task`・`dispatch_project_row_missing_store_failure_fails_the_tick`・
  `dispatch_project_row_missing_admit_eligible_wins`・`dispatch_project_row_missing_admit_stops_before_disk_critical`・
  `dispatch_project_row_missing_admit_second_unit_also_asks`）
- store の失敗の試験は、案件を持つ task が無ければ同じ壊れた store で tick が `Ok`、案件を持つ task を足すと `no such column: p.request` の `Err` で、
  その task は Ready のまま `WorkerStarted` 0 件（lease の前で落ちる）。
- `bash scripts/dev/test-affected.sh` → exit 0（repo-health verdict=pass new=0 worsened=0、4043 tests run: 4043 passed, 11 skipped）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/check-adr-numbers.sh` → ok、`sh scripts/dev/check-doc-links.sh` → ok

## final review と設計 review の経路（WorkUnit gate-paths）

試験 3 件を `dispatcher/tests/dispatch_project_row_missing.rs` に足し、直す前の code（試験以外を `git checkout HEAD --` で戻した状態）で流した
（`cargo nextest run -p task-dispatch --lib -E 'test(dispatch_project_row_missing_)' --no-fail-fast` → 8 tests run: 5 passed, 3 failed）。

```
dispatch_project_row_missing_final_review_skips_before_target_sync panicked at dispatch_project_row_missing.rs:163:25:
a reviewing task with a missing project row must not fail the tick: Store(Invalid("project 01M92GQY0BMHQR0V9MP72PDBVM of task 01M92GQY0ARZM9MHABNE5KYJ19 is not in the store; the run's Project.request cannot be read"))

dispatch_project_row_missing_design_gate_waits_and_retries panicked at dispatch_project_row_missing.rs:230:27:
a missing project row must not fail the side review launcher: Store(Invalid("project 01M92GQY0CHTGM1PKFB8QC0NN5 of task 01M92GQY0CNZWYASAY2AGJ282M is not in the store; the run's Project.request cannot be read"))

dispatch_project_row_missing_parent_evaluation_counts_no_attempt panicked at dispatch_project_row_missing.rs:279:27:
a missing project row must not fail the side review launcher: Store(Invalid("project 01M92GQXZ869KFRCMPQBGR8TB8 of task 01M92GQXZ8MB8WE690GRQ5Z953 is not in the store; the run's Project.request cannot be read"))
```

- final review: reviewing の task は admit を通らず `recover_reviews` → `spawn_review` → `review_human_inputs` に来て、tick 全体が `Err` になる
  （同じ tick の普通の task も dispatch されない）。`Err` は target の同期（rebase）の後なので、直す前は worktree の rebase も済んでいた。
- 設計 review: tick は直す前から `Ok`（試験の `d.tick().expect(...)` は通り、230 行目の起動口の直接の呼び出しで落ちた）。ready の task は admit の
  案件の行の gate（1 本目）が `design_review_hold` より前で止めるため。共通の起動口 `start_side_review` だけが `Err` を返していた。
- 親の途中評価: tick は `Err` にならない（`review/parent_evaluation.rs` の `launch` が `launch_all` の `Err` を warn して次の tick に回す）。ただし
  `launch_all` は最初の `Err` で抜けるので、行の無い root の判断 1 件で、その tick の残りの判断・root・案件の評価の run が起きなかった。起動口の
  直接の呼び出しが `Err` になることを試験で示した。

### 直した後（gate-paths の変更）
- `dispatch_project_row_missing_final_review_skips_before_target_sync`: tick は `Ok`、dispatched 1（普通の task）、行の無い task は reviewing のまま、
  events の数が変わらない（target の同期の progress・`ReviewTargetSynced`・`WorkerStarted` が増えない）、worktree の HEAD が変わらない（rebase しない）、
  reviewer run と runs の行が無い。
- `dispatch_project_row_missing_design_gate_waits_and_retries`: 起動口は `Ok(None)`、events・runs の行が増えず、`DesignReviewRequested` は待ちのまま、
  task は ready のまま。案件の行を戻すと次の tick で設計 review の run（`WorkerStarted` role reviewer）が 1 件起きる。
- `dispatch_project_row_missing_parent_evaluation_counts_no_attempt`: 起動口は `Ok(None)`、events（試行の `ArtifactProduced` を含む）・runs の行・手元の
  run が無い。`launch_all` は `None` で `continue` し、試行の記録（`attempt-N`）は `Some(run_id)` の後でしか書かないので試行を数えない。
- reviewer の合格の再利用（`reviewer_reuse`）は target の同期の後に決まるので、行の無い task はその前の lineage の見送りで止まり、再利用の回も
  起きない（reviewer run を要する task は再利用の有無によらず先に見送る）。reviewer run を要しない review（`Check::Reviewer` も critic の主題も無く、
  配送の review run も要しない task）は今どおり lineage を読まない。
- `Ok(false)` の後の `recover_reviews` の `defer_review`・`note_review_sync_offer(false)` は、`pick_reviewer` が route を返さないときの見送りと
  同じメモリ上の記録で、event は書かない。

### 変更
- `gate-paths: final review・設計 review・親の途中評価の起動口でも行の無い案件の task だけを見送り、review_lineage を消す`
- `gate-paths: dispatch_one・spawn_review・dispatcher module の行を base 以下に戻す（admit の fact は lineage_fact のまま、reviewer の選択と lineage を 1 つの分岐に、side review は dir と lineage を 1 つの let-else に）`
  - `prompt_ancestors.rs`: `task_lineage`（`chain_to_root` → `chain_lineage`、行が無ければ warn して `Ok(None)`）を置き、admit の `lineage_fact` は
    これを呼ぶだけにした。`review_lineage`（`None` を `Err` に写す 1 本目の暫定の code）を消した。
  - `review_spawn.rs`（`spawn_review`）: `reviewer_run_required` が真のときだけ、`pick_reviewer` の前に `task_lineage` を組み、`None` なら `Ok(false)`。
    組んだ値を `review_human_inputs(task, lineage)` に渡し、中の lineage の読み直しを消した。同じ条件（reviewer run がある）の `review_human_inputs` と
    `review_policy_violations` の 2 つの分岐を 1 つの `match` にした。
  - `health_review/design_gate.rs`（`start_side_review`）: task の dir の確認と同じ let-else で `task_lineage` を組み、`None` なら warn して `Ok(None)`。
    events・予算の watch・`pick_reviewer` より前。
  - repo health の `size.responsibility-growth` を増やさないため（最初の commit で `dispatch_one` 1012・`spawn_review` 734・dispatcher module 32200 が
    worsened）、admit の fact は `lineage_fact` のままにして `dispatch_run.rs` を変えず、reviewer の選択と lineage を 1 つの分岐にし、side review は
    dir と lineage を 1 つの let-else にした。

### 検査（gate-paths の提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`、repo health の基準は main の merge-base）
- `cargo nextest run -p task-dispatch --lib -E 'test(dispatch_project_row_missing_)'` → exit 0、8 tests run: 8 passed
- `bash scripts/dev/test-affected.sh` → exit 0（repo-health verdict=pass new=0 worsened=0、4046 tests run: 4046 passed, 11 skipped）
- `cargo clippy --workspace -- -D warnings` → exit 0、`cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/check-adr-numbers.sh` → ok、`sh scripts/dev/check-doc-links.sh` → ok
- `grep -rn 'review_lineage' crates/` → 出力なし（1 本目の「None を Err に写す」暫定の code は残っていない）

## 設計の判断（design_gate.rs、gate-paths）
- 変えた条件は `start_side_review` の先頭の 1 つだけ: 「task の dir が無い」の let-else に「案件の行が無い（`task_lineage` が `None`）」を足した。
  どちらも run を起こさず何も書かずに `Ok(None)` を返す既存の扱いで、新しい型・状態・event の種類・分岐の種類は足していない。直す前も行の無い
  task の run は起きなかった（`Err` で返っていた）ので、run を起こさない境界は変わらない。変わったのは `Err` が `Ok(None)` になったことだけ。
- 設計 review の判定と gate の通過条件は変えていない: `design_gate`（採用か `DesignReviewRequested` か）、`design_review_hold`（待ちの判定・再試行の
  上限・木の上限）、`design_verdict::settle_design_review`（`DesignReviewed` → 採用 / replan / `PlanGate`）には触れていない。`Ok(None)` の後の
  `design_review_hold` は今までどおり `true`（待つ）を返し、計画は採用されない。判定が無いまま採用に進む経路は無い。
- 親の途中評価の試行の数え方は変わらない: 試行は root の `ArtifactProduced`（`attempt-N`）の name から数え、`launch_all` はそれを
  `start_side_review` が `Some(run_id)` を返した後にだけ書く。`None` は route が無いときと同じ `continue` で、試行を数えず次の tick で再び試す。
  上限（`max_evaluation_attempts`）の判定と `invalid` の最終の記録も変えていない。
- completion-not-self-reported: 設計 review の合否は reviewer run の `review.json` の `design` と決定的な検査で決まり、この変更はその判定に
  入らない（run を起こさない側にだけ倒す）。no-llm-in-dispatcher: 足したのは store を読む `task_lineage` だけで、LLM を呼ばない。
- store の I/O の失敗（案件の行を読む SQL の失敗）は `task_lineage` の `?` で今までどおり `Err`（`dispatch_project_row_missing_store_failure_fails_the_tick`
  が admit の経路で確かめる。final review・side review も同じ関数の同じ `?`）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

2 段（dispatch・gates）の統合の後の HEAD で、WorkUnit close-dispatch-skip が流した。code は変えていない。

- 受け入れ条件 0: `grep -rq 'fn dispatch_project_row_missing_' crates/task-dispatch/src && cargo nextest run -p task-dispatch --lib -E 'test(dispatch_project_row_missing_)'`
  → exit 0、8 tests run: 8 passed, 2001 skipped。通った 8 件:
  - `dispatcher::tests::dispatch_project_row_missing::` の 5 件: `dispatch_project_row_missing_skips_only_that_task`（行の無い案件の task は ready のまま
    run なし、同じ tick の普通の task は dispatch）・`dispatch_project_row_missing_store_failure_fails_the_tick`（store の失敗は tick の `Err`）・
    `dispatch_project_row_missing_final_review_skips_before_target_sync`・`dispatch_project_row_missing_design_gate_waits_and_retries`・
    `dispatch_project_row_missing_parent_evaluation_counts_no_attempt`
  - `dispatch_admission::tests::` の 3 件: `dispatch_project_row_missing_admit_eligible_wins`・`dispatch_project_row_missing_admit_stops_before_disk_critical`・
    `dispatch_project_row_missing_admit_second_unit_also_asks`
- 受け入れ条件 1: `grep -qE '^## 付記.*2026-12-05' agent-docs/adr/2026-11-21-strategy-evidence-contract.md && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/check-doc-links.sh`
  → exit 0（付記は 291 行目の「## 付記（2026-12-05、D5.3 の task 単位の扱い）」、`check-adr-numbers: ok (488 files)`、`check-doc-links: ok`）
- 受け入れ条件 2:
  - `cargo fmt --all -- --check` → exit 0
  - `cargo clippy --workspace -- -D warnings` → exit 0
  - `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（基準を `git merge-base HEAD main` にするため `CELERIS_WU_BASE` を外した。対象は
    celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）→ exit 0、`repo-health: verdict=pass exit=0 ... fail_grade=0 new=0 worsened=0`、
    `4046 tests run: 4046 passed (9 slow), 11 skipped`、壁時計 12 分 53 秒

## 行数の差分

`git diff --numstat $(git merge-base HEAD main) -- crates/` を、試験の file（`dispatcher/tests/` と `tests.rs`）とそれ以外に分けた。

| 区分 | 追加 | 削除 | 純増 |
|---|---:|---:|---:|
| production（試験の file 以外。6 file） | 127 | 79 | +48 |
| 試験（`dispatcher/tests/` 10 file と `dispatch_admission/tests.rs`） | 457 | 34 | +423 |

production の +48 のうち、注釈（`//`・`///` の行）が +51 −17 = +34、code が +76 −62 = +14。file ごとの増えた理由:
- `dispatch_admission.rs` +19 −3: admit の案件の行の gate（`AdmissionInput.project_row` の欄、`AdmissionFact::ProjectRow`・`AdmissionStop::ProjectRowMissing`
  の variant、`capacity_and_host` の判定 3 行）と、module の doc の順の一覧・飛ばさない gate の一覧。
- `prompt_ancestors.rs` +51 −35: `Err` を返す `project_request` と `lineage` を消し、`chain_project`・`task_lineage`（行が無ければ warn して `Ok(None)`）・
  `lineage_fact`（admit の fact）を置いた。`chain_lineage` は `Option` を返す。
- `review_spawn.rs` +24 −17: `spawn_review` が reviewer を選ぶ前に `task_lineage` を組み、`None` なら見送る。`review_human_inputs` は組んだ値を受けて読み直さない。
  doc 6 行。`review_human_inputs` と `review_policy_violations` の 2 つの分岐を 1 つの `match` にした。
- `dispatch_run.rs` +15 −10: fact の集め方、止め方の arm、起動の前の let-else に lineage、`run_extras` に lineage を渡す。冒頭の注釈を doc に移した。
- `design_gate.rs` +9 −6: `start_side_review` の let-else に lineage を足し、後ろの読み出しを消した。doc に「案件の行が無い」を足した。
- `run_context.rs` +9 −8: `run_extras` は lineage を受けて子の要約を直接 push し、祖先と案件を読み直さない。doc 4 行。

試験の +423 の内訳: 新しい `dispatch_project_row_missing.rs` が +289（tick・final review・設計 review・親の途中評価・store の失敗の 5 件）、
`dispatch_admission/tests.rs` が +71 −1（admit の 3 件と既存の順の試験 2 件の一覧に `ProjectRow`）、`tests/mod.rs` が +24（`run_extras_reading_lineage`
と module の宣言）。残りの 8 file の +73 −33 は `run_extras`・`review_human_inputs` の引数の変更に合わせた呼び出しの置き換え（rustfmt の折り返しで
行が増えた）と、`prompt_project_request.rs` の注釈の経路名。

重複は足していない:
- 案件の行の読み取り（`Project.request` の lineage）は `prompt_ancestors.rs` の `chain_lineage` の 1 か所。`run_extras` と `review_human_inputs` の
  読み直しは消した。`task-dispatch` の他の `project_get`（`project_wake.rs`・`cos_context/discussion_files.rs`・`run_context.rs` の 2 か所）は案件の
  題名などを読む既存の code で、この変更では触れていない。
- worker・planner・WU の run を起こすかの判断は admit（`dispatch_admission.rs` の `AdmissionStop::ProjectRowMissing`）の 1 か所。admit を通らない
  review の起動口（`spawn_review`・`start_side_review`）は同じ `task_lineage` の `None` を見て見送るだけで、「案件を持つのに行が無い」の規則は
  `chain_lineage` の 1 か所にある。1 本目の暫定の `review_lineage` は消した（`grep -rn 'review_lineage' crates/` は出力なし）。
- 新しい型・状態・event の種類・表・config の欄は足していない（足したのは既存の enum の variant 2 つと `AdmissionInput` の欄 1 つ）。

## commit（件名）
- `dispatch-skip-core: 行の無い案件を指す task だけを admit の案件の行の gate で見送り、tick 全体を Err にしない`
- `dispatch-skip-core: 進捗に直す前の失敗と直した後の検査の結果を書く`
- `dispatch-skip-core: ADR の付記の関数名と warn の位置を実装に合わせる`
- `integrate wu/dispatch-skip-core (phase dispatch)`
- `gate-paths: final review・設計 review・親の途中評価の起動口でも行の無い案件の task だけを見送り、review_lineage を消す`
- `gate-paths: dispatch_one・spawn_review・dispatcher module の行を base 以下に戻す（admit の fact は lineage_fact のまま、reviewer の選択と lineage を 1 つの分岐に、side review は dir と lineage を 1 つの let-else に）`
- `gate-paths: 進捗に final review・設計 review・親の途中評価の経路の直す前と直した後、design_gate.rs の設計の判断を書き、ADR の付記を足す`
- `gate-paths: 進捗に提出時の HEAD の検査の結果を書く`
- `integrate wu/gate-paths (phase gates)`
- `close-dispatch-skip: 統合後の HEAD の検査の結果と行数の差分を進捗に書き、status を done にする`

## 本番への移行
- 本番の config の変更は無い（config の欄を足していない・消していない）。controller の mode も変えない。
- release は人が `scripts/selfdeploy/` の手順（`release.sh`・`verify.sh` で検証し、GUI の「リリース」画面から昇格）で行う。この task は release を作らない。

## 未解決
- 親の途中評価の tick の段の試験は起動口の直接の呼び出しまで。案件の行の無い root を `project_controller_active` の案件に置いて `launch_all` を
  回す試験は置いていない（controller の snapshot は案件の行を読むので、行の無い root を判断に載せる fixture が要る）。
- 見送りの記録は `tracing::warn!` だけで、TickReport の欄・event には出ない（新しい欄・event の種類を足さない方針のため）。行の無い task が残ると
  毎 tick warn が出る。

## 提案
無し。
