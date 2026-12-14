---
title: WU の起動の用意（worktree と範囲の基点）の git を tick の外の worker へ移す（ADR tick-git-nfs-stall §20）
tasks: [01M9TKRZ0PH8VW6176H4X0EGS8]
status: done
updated: 2026-12-14
---
# WU の起動の用意（worktree と範囲の基点）の git を tick の外の worker へ移す（ADR tick-git-nfs-stall §20）

完了日: 2026-12-14

## 結論
- task 01M9T1CGCHWKGSQB93PNDQ4NAR の進捗の「提案」1 の (b)（WU の起動と段の統合）を扱った。trace (d) の表の #5・#6・#7・#9・#18 を今の main
  （基準 `git merge-base HEAD main`）で確かめ直し、下の表に「移した」「残した（理由）」を書いた。
- 移したのは **WU の起動の用意** の単位: `dispatch_one` の admission の fact `WorkUnitFact::Workspace`（`prepare_work_unit_workspace` の Task と WU の
  worktree・WU ブランチの退避・基点の解決）と `WorkUnitFact::ScopeEnv`（worktree の確認と範囲の基点の snapshot `scope_env`）。git は新しい module
  `crate::wu_prepare` の worker（std の thread、WU と種類ごとに高々 1 本）が走らせ、入口は答えが無ければその WU を見送る。答えが揃った後の入口が
  今までと同じ admission の順と判断で WU の run を起こす（ADR §20）。表の #5 の dispatch 側・#6 の作る経路・#7 の用意の中の関数がこの単位。
- 残したのは、段の統合・WU の完了処理・run の開始 HEAD と write-set・run の文脈の文書の一覧。どれも結果をその tick の状態遷移か run の起動の
  引数に使い、移すには単位ごとに待ちの状態と再起動の規則を決める必要がある（表の理由）。
- 01M9R6N4KZH4 の提案 2（`task_ops::delivery::begin` の打ち切り）・提案 4（D3 の notice・`is_dirty`・D5 の残り）・提案 5（登録 repo の置き場・NFS・
  host の設定）には手を入れていない。DB・config・systemd は変えていない。task-ops・task-worker・task-core は変えていない。

## trace (d) の確かめ直し（基準 `git merge-base HEAD main` の行番号。`crates/task-dispatch/src/` を省く）
「単位」は git の結果を使う仕事のまとまり。「tick の段」は `Dispatcher::tick` の `steps.mark` の名前。

| # | 行 → 今の main の位置 | git | 単位（tick の段） | 扱い | 理由 |
|---|---|---|---|---|---|
| 5a | `dispatcher/dispatch_run.rs:329`（`WorkUnitFact::ScopeEnv` の `ensure_blocking`）、`dispatcher/work_units.rs:827`（`prepare_work_unit_workspace` の Task の worktree の `ensure_blocking`）、`integration.rs:252`（`ensure_wu_worktree` ← `prepare_work_unit_workspace`） | worktree prune・add | WU の起動の用意（`dispatch_ready`） | **移した** | `crate::wu_prepare` の worker（`prepare_workspace`・`prepare_scope`）。入口は答えが無ければ見送る（ADR §20） |
| 5b | `dispatcher/phase_integration.rs:595`（`start_integration` の `ensure_blocking`） | worktree prune・add | 段の統合の開始（`dispatch_ready`・`drain_completions`） | 残した | 用意できたかで統合 WU を `integrating` にするか戻すかを同じ tick に決め、統合の本体（`:666` の spawn_blocking）に worktree を渡す。統合の開始を 2 段（用意を待つ・始める）に分ける設計が要る。後続の「段の統合」の単位 |
| 5c | `dispatcher/phase_integration.rs:345`（`child_base_commit` の `ensure_blocking`、`:360` の `rev_parse`） | worktree add、rev-parse | 木の子の基点（子 task の dispatch の前） | 残した | 子 task の `tree.base_commit` を決めて行に書く。木の子の起動の単位（`tree_units.rs`）と一緒に移す |
| 6a | `dispatcher/wu_base.rs:37`（`scope_env(…, true)` ← `dispatch_run.rs:347`） | rev-parse、read-tree、add、write-tree、commit-tree、ls-files、update-ref（上限なし） | WU の起動の用意（`dispatch_ready`） | **移した** | file を `wu_prepare/scope.rs` に移し、作る呼び出しは worker だけが行う。git の上限なしは変えていない（worker が返らない git に握られても tick は返る。下の「提案」2） |
| 6b | `dispatcher/work_units.rs:83`（`scope_env(…, false)` ← WU の検査の前） | rev-parse ×3（上限なし） | WU の完了処理（`drain_completions`） | 残した | 検査の環境に基点を入れて同じ tick に検査の task を起こす。WU の完了処理の単位（下の #7c）と一緒に移す |
| 7a | `integration.rs` の `archive_wu_branch`・`rev_parse`・`dependency_base`（`commit_in`）・`ensure_wu_worktree` ← `prepare_work_unit_workspace`（旧 `work_units.rs:858-902`） | worktree remove・prune、branch -M・-D、rev-parse、merge-base | WU の起動の用意 | **移した** | worker の `prepare_workspace` が呼ぶ（関数は変えていない） |
| 7b | `phase_integration.rs:381,388`（`commit_child_branch`）、`:439`（`remove_integrated_child_worktrees` の `remove_wu_worktree`）、`:890`（`schedule_merge_repair` の `diff_stat`）、`:1516`（`finish_phase_integration` の `remove_wu_worktree`） | commit、rev-parse、worktree remove、diff | 段の統合の完了・修理（`drain_completions`） | 残した | 統合の結果（merge した HEAD・衝突の差分の要約）を同じ tick に WU と統合依頼の行・修理の WU に書く。片付けの部分（`remove_wu_worktree`）は §17 の片付けの worker に積める候補 |
| 7c | `work_units.rs:990`（`commit_work_unit` の `commit_all`）、`worker_finish.rs:639`（`uncommit`）、`tree_units.rs:919`（`uncommit_since`） | add、commit、reset（上限なし） | WU の完了処理（`drain_completions`） | 残した | 作った commit の sha を WU の行（`head_commit`）と events に同じ tick で書き、止めたら取り消す。`worker_finish.rs` は高 risk の path class `worker-finish` で、完了処理を 2 段に分ける設計 review が要る（「提案」1 の (d) と同じ単位） |
| 9a | `dispatcher/write_set_record.rs:66`（`run_write_bases` の `run_start_head` ← `dispatch_run.rs:974`） | rev-parse ほか（30 s 名目） | run の起動（`dispatch_ready`） | 残した | ADR-0130 D2 は開始 HEAD を worker を起こす前に固定する。WU の run だけでなく全ての実装 run の起動に掛かり、答えを run の future から完了の行（`take_run_write_bases`）へ渡す経路が要る。run の起動の単位で移す |
| 9b | `write_set_record.rs:93,143`（`committed_write_set` ← `dispatch_run.rs:1083` `record_run_write_sets`） | diff（30 s 名目） | run の完了処理（`drain_completions`） | 残した | 完了処理で write-set の行を書く。読めなければ `incomplete` と記録する既存の規則がある。#7c と同じ完了処理の単位 |
| 18 | `dispatcher/run_context.rs:844`（`repo_doc_items`。`resolve_default_branch` と `task_ops::docs::list` の `ls-tree`）← `mounted_knowledge` ← `run_extras` ← `dispatch_run.rs:730`（`dispatch_one`） | symbolic-ref、ls-tree（各 30 s 名目） | run の文脈の組み立て（`dispatch_ready`） | 残した（tick の thread と確かめた） | `repo` の知識 mount を持つ task の run の起動だけ。一覧は run の prompt の材料で、起動の引数（`RunExtras`）に同じ tick で入る。上限は 30 s ＋ `KILL_GRACE`。文脈の組み立てを run の future に移す設計が要る（「提案」1 の (e)） |

表は `crates/task-dispatch/src` の `ensure_blocking`・`integration::`・`wu_base::`・`write_set_record::`・`repo_doc_items` の grep と、呼び出し元の
関数（awk で行を囲む関数名を引いた）の追跡で作った。

## 方式（ADR §20）
- `WorkUnitFact::Workspace`: `prepare_work_unit_workspace` は store から並列の判断（`parallel_mode`・`record_serialized`）と同じ工程の依存先を読み、
  git の要らない場合（並列 1・repair WU・作業場所なし）は今までどおり `Ok(None)`。それ以外は `WorkspaceJob` を作り
  `WuPrepareRuns::workspace` に渡す。答えが無ければ `None` で、`dispatch_one` は `Ok(false)`（見送り）を返す。
- `WorkUnitFact::ScopeEnv`: `ScopeJob`（WU の作業場所か Task の作業場所、dir、WU id）を `WuPrepareRuns::scope` に渡す。答えを使ったら
  その WU の答えを両方捨てる。
- 成功の worktree の答えは範囲の基点を使うまで残し、失敗は使った時に捨てて今までの backoff に渡す。使われない答えは 600 s で捨てる。
- worker が走っている間は `work unit prepare still running`（600 s 未満 debug、以上 warn）。`in_flight` には数えない。

## 変更（commit は件名で挙げる。基準は `git merge-base HEAD main`）
- `wu-prepare-offtick repro: WU の worktree の add と範囲の基点の git を FIFO で止めると Dispatcher::tick が返らないことを再現する`（試験だけ。試験用の切替の改名と見張りの変更を含む）
- `wu-prepare-offtick fix: WU の起動の用意（Task と WU の worktree・範囲の基点）の git を tick の外の worker（crate::wu_prepare）で走らせ、答えが無ければ WU を見送る`
- `wu-prepare-offtick record: ADR §20 と進捗に、表の確かめ直し・待つ間の見せ方・再起動の扱い・本番への移行を書く`（この file）
- `wu-prepare-offtick record: architecture-map の WorkUnit の行を wu_prepare の path に合わせる`（repo health の `arch-map.wrong_path`）
- `wu-prepare-offtick fix: dagbench の drive は WU の起動の用意の答えが未読の間（TickReport::wu_prepare_pending）を静止と数えない`
- `wu-prepare-offtick record: 最終の HEAD の検査の結果を進捗に書く`

## 変えた行
- `crates/task-dispatch/src/wu_prepare.rs`（新規）: `WorkUnitWorkspace`・`WuPrepareError`（`dispatcher.rs` から移した）、`WorkspaceJob`・`ScopeJob`、
  `WuPrepareRuns`（`workspace`・`scope`・試験用の `join`・`is_running`）、worker の本体 `prepare_workspace`（旧 `prepare_work_unit_workspace` の git の部分）・
  `prepare_scope`（旧 `dispatch_one` の `ScopeEnv` の closure）。
- `crates/task-dispatch/src/wu_prepare/scope.rs`: `dispatcher/wu_base.rs` を移した（`scope_env` を `pub(crate)` にした。中身は変えていない）。
- `crates/task-dispatch/src/dispatcher/dispatch_run.rs`: `WorkUnitFact::Workspace`・`ScopeEnv` は worker の答えを読み、無ければ `Ok(false)`。
- `crates/task-dispatch/src/dispatcher/work_units.rs`: `prepare_work_unit_workspace` は仕事を作って worker に渡す（`&mut self`、`wait_here`、戻りは
  `Option<Result<…>>`）。WU の検査の前の `scope_env` の path を `crate::wu_prepare::scope_env` にした。
- `crates/task-dispatch/src/execution_coordination.rs`: 欄 `wu_prepare_runs` と `wu_prepare_runs()`。`structure_guard_execution_coordination` の欄の一覧に
  足した（欄は private、`Dispatcher` を受けない不変条件は変えていない）。
- `crates/task-dispatch/src/dispatcher.rs`: `mod wu_base` と 2 つの型の定義を消し、`crate::wu_prepare` から import。`lib.rs` に `mod wu_prepare`。
- `crates/task-dispatch/src/dispatcher/review_spawn.rs`・`pre_review_sync.rs`・`dispatcher/tests/hooks.rs`: 試験用の切替 `review_sync_off_tick` を
  `git_off_tick` に改名（§18 と §20 の両方に効く）。
- 試験: `dispatcher/tests/tick_git_stall_wu_prepare.rs`（新規）、`tick_git_stall_cleanup.rs` の `tick_waited_for_git`（tick が返るまで 5 s ごとに開ける）、
  `tick_git_stall_review_sync.rs`（切替の名前）、`replan_rebase.rs`（fixture の `Dispatcher` を `RefCell` にし `wait_here = true`）、
  `scope_checks.rs`（`scope_env` の path）。
- `crates/task-dispatch/src/dispatcher.rs` の `TickReport` に欄 `wu_prepare_pending`（`WuPrepareRuns::pending`。走っている worker か、終わったが未回収の
  答えを初めて報告する tick で `true`）。`crates/campaign/src/dagbench/celeris_side.rs` の `drive` はこの間を静止と数えない（repo facts の読みと同じ。
  dagbench の module の本体の行は増やしていない: 隣の 2 つの `let` を 1 つにした）。
- `docs/architecture-map.md`: WorkUnit の行の `dispatcher/wu_base.rs` を `wu_prepare.rs`・`wu_prepare/scope.rs` にした。
- `Dispatcher` の method の数は変えていない（`prepare_work_unit_workspace` の形を変えただけ）。helper は `crate::wu_prepare` に置いた。

## 試験（守る不変条件と、既存の試験で検出できない理由）
- `tick_git_stall_wu_prepare_tick_returns_while_worktree_add_and_scope_block`: tick の thread は WU の起動の用意の git を待たない。用意が揃うまで WU の
  run は起きず、揃った後の tick が用意した worktree で run を 1 回起こす。既存の並列 WU の試験は速い local の git を使い、git を止めないので検出できない。
  - 直す前の code（repro の commit）: `cargo nextest run -p task-dispatch --lib -E 'test(tick_git_stall_)'` → 14 件中 1 件 FAIL（この試験、10.3 s。
    `tick は WU の worktree の git worktree add の終わりを待たない` の assert。見張りが 2 回 gate を開けた）、exit 100。他の 13 件（§17・§18 の試験）は pass。
  - 直した後: 同じ試験を含む `cargo nextest run -p task-dispatch --lib -E 'test(tick_git_stall_) | test(scope) | test(wu_base) | test(structure_guard) | test(replan) | test(parallel)'`
    → 155 passed。`cargo nextest run -p task-dispatch` → 2148 passed、exit 0。

## 証拠（提出時の HEAD で実行。基準は `git merge-base HEAD main`。最後の code の commit は `wu-prepare-offtick fix: dagbench の drive は …`）
- `bash scripts/dev/test-affected.sh`（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）→ exit 0、nextest 4208 passed・11 skipped
  （517 s）、repo-health verdict=pass（new 0・worsened 0）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)` → exit 0（verdict=pass、new 0・worsened 0）。
- `sh scripts/dev/progress-index.sh --check` → ok。
- 途中の失敗（直した）: 1 回目の test-affected は exit 100（dagbench 42 件が `stuck`、上の「変えた行」の drive の修正で直した。celeris の
  `instance_handoff` の `tick_git_stall_*` 3 件は負荷の下で偽の git に 15 s で届かず落ち、単独では 3 件 pass、最終の run でも pass）。2 回目は
  repo-health の `size.responsibility-growth`（dagbench の module の行 +1）で exit 1、3 回目は `dagbench_overhead` の 2 件が 600 s で止まり exit 100
  （未回収の答えを 1 回だけ報告するように直した）。

## 本番への移行
- DB・config・systemd の変更は無い。昇格した release の daemon が新しい挙動になる。運用者は次を **読むだけ** で確かめる。
1. slow tick の phases: `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep 'slow tick'` の `report` の `step_us` で、`dispatch_ready` が
   WU の worktree の用意（`git worktree add`）と範囲の基点の git の時間を含まなくなる（phase のある WU を起こす tick でも数 ms〜数百 ms）。
   数十秒以上が出たら、表の「残した」行（段の統合の開始・WU の完了処理・run の開始 HEAD・run の文脈）と照らす。
2. active の heartbeat の遅れ: `sqlite3 -readonly <本番 DB> "select instance_id, role, heartbeat_at from daemon_instances where role='active'"` を 2 回、
   tick の間隔（config の `tick_ms`）より長く空けて読み、`heartbeat_at` が進むこと。WU の用意の最中（下の log が出ている間）も進むこと。
3. 用意の worker の log: `grep 'work unit prepare still running'`（`work_unit_id`・`kind` が `Workspace` か `Scope`・`running_secs`）。600 s 以上で warn。
   warn が続くなら `ps -eo pid,stat,etime,args | grep -E 'git .*(worktree add|write-tree|ls-files|update-ref)'` で D state の git を探す（NFS の待ち）。
   heartbeat は進み続けるのが正しい挙動で、その WU の run は git が返るまで起きない（task の他の WU と他の task は進む）。
4. WU の起動は、用意を始めてから少なくとも 2 tick 遅れる（`wu_prepare_pending; started off the tick` の debug の後に WU の run の起動の行）。
- 用意の途中で daemon が再起動（handoff を含む）しても、次の daemon が用意をやり直す（ADR §20）。worktree が二重に作られたときの git の錠の失敗は
  一時的な失敗として backoff の後にやり直す。

## 未解決
- `wu_prepare/scope.rs` の git は今までどおり上限なし（`Command::output()`）。tick は止めないが、返らない git は その WU の worker を握り続ける。
- 表の「残した」行は tick の thread で git を待つ。

## 提案
1. 残りの単位を同じ原則（ADR §20 の形）で移す: (b) の残り — 段の統合の開始と完了（#5b・#7b、`start_integration`・`finish_phase_integration`・
   `schedule_merge_repair`）、木の子の基点（#5c）、WU の完了処理（#6b・#7c・#9b。`worker_finish.rs` は設計 review が要る）、run の開始 HEAD（#9a）、
   run の文脈（#18）。task 01M9T1CGCHWKGSQB93PNDQ4NAR の下書きの (c)〜(e) と重なる所は、その task の範囲に寄せる。
2. `wu_prepare/scope.rs` の git を上限つき（`task_ops::changes` の起動）にする。`changes::git_with_env` は `core.quotePath=false` を足すので、
   `untracked` の file と `paths.sh` の出力の引用の形が変わらないか（`git diff --name-only` と同じ「Git の通常の引用」）を確かめてから替える。
