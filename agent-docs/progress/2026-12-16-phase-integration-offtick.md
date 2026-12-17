---
title: 段の統合の開始・完了・修理と木の子の基点・commit の git を tick の外の worker へ（ADR tick-git-nfs-stall §29）
tasks: [01M9XWG8JX5A033Y8METYJ7ZCV]
status: done
updated: 2026-12-16
---
# 段の統合の開始・完了・修理と木の子の基点・commit の git を tick の外の worker へ（ADR tick-git-nfs-stall §29）

完了日: 2026-12-16（提出。完了の判定は reviewer）

起点: [2026-12-15-offtick-rest](2026-12-15-offtick-rest.md) の「提案」1。人（rmaeda）が 2026-12-15 22:11Z に起票すると決め、CoS が (f)・(g)・(h) に
分けた。この task は (g)（段の統合）。(f)（01MA060EJFAG、表の #16・#18）の完了の後に走った。設計は ADR
[2026-12-13-tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md) §29（末尾に足した新しい節。既存の節の本文は書き換えていない）。

## 結論

- 段の統合の開始の Task の worktree の用意（`ensure_blocking`）、衝突の差分の要約（`diff_stat`）、停止点の段の途中報告の差分の要約
  （旧 `Dispatcher::phase_diff_stat`）は、統合の非同期 task（merge と検査を走らせていた blocking の thread）で merge の前後に走る。開始・修理・完了の
  tick は git を起こさない。結果は `IntegrationRun` の欄で完了の tick に渡り、判断は今までと同じ。
- 統合の完了を書いた後の WU と取り込んだ子の worktree の削除は、§17 の片付けの worker の待ちの列に積む。
- 木の子の基点（`tree.base_commit`）と done の子の commit は `crate::tree_child_git` の仕事（§23 の `OffTickAnswers`、鍵は unit の id）。答えが無ければ
  その unit を見送り、揃った後の tick が今までと同じ書き込みをする。仕事に計画の id・統合 WU の HEAD・子の `updated_at` を入れ、古い答えでは書かない。
- `integration.rs` の git を上限つきの起動（`task_ops::changes::git_with_env`、上限 `GIT_WRITE_TIMEOUT`、上限に達したら `Err`）にした。
- DB の schema・events は変えていない（migration なし）。

## 表（§20 の進捗の #5b・#5c・#7b。位置は基準 `git merge-base HEAD main` の版の行）

| # | 今の main の位置 | git | 扱い | 理由・移した先 |
|---|---|---|---|---|
| 5b | `dispatcher/phase_integration.rs:667`（`start_integration` の `ensure_blocking`） | worktree prune・add | **移した** | 統合の非同期 task の blocking の thread で merge の前に走らせる。失敗は今までと同じ文の `Err` で、完了の tick の `on_integration_finished` が `integration_gives_up` にする。統合 WU は今までも用意の前に `running` にしていたので、2 段（用意を待つ・始める）に分けずに済んだ（ADR §29 の選択肢） |
| 5c | `phase_integration.rs:417`（`child_base_commit` の `ensure_blocking`）、`:425`（`dependency_base`）、`:432`（`rev_parse`） ← `tree_units.rs:1010` | worktree add、rev-parse、merge-base | **移した** | `tree_child_git::ChildBaseJob`（`OffTickAnswers`）。答えが無ければ unit は `ready` のまま子を作らない |
| 7b | `phase_integration.rs:453`・`:460`（`commit_child_branch` の `commit_child_worktree`・`rev_parse`） ← `tree_units.rs:915`、同じ流れの `tree_units.rs:913`（`worktree_heads`） | add、commit、rev-parse | **移した** | `tree_child_git::ChildCommitJob`。commit の前の HEAD の読みも同じ仕事に入れた。答えが無ければ unit は `running` のまま写さない |
| 7b | `phase_integration.rs:511`（`remove_integrated_child_worktrees` の `remove_wu_worktree`）、`:1540`（`finish_phase_integration` の `remove_wu_worktree`） | worktree remove・prune | **移した** | §17 の片付けの worker（`WorkspaceCleanupJob::RemoveIntegrated`）。同じ key の終端でない WU があれば WU の worktree を残す（superseded・cancelled・done だけなら消す） |
| 7b | `phase_integration.rs:923`（`schedule_merge_repair` の `diff_stat`） | diff | **移した** | 統合の blocking の thread が衝突の直後に読み、`IntegrationRun.conflict_diff_stat` で渡す |
| （表に無い） | `phase_integration.rs:1777`（`phase_diff_stat`。上限の無い `Command::new("git")`） ← `finish_phase_integration` の途中報告 | diff | **移した** | 段の統合の完了の tick の git。統合の blocking の thread が merge の直後に読み、`IntegrationRun.phase_diff_stat` で渡す。関数は消した |
| （残した） | `tree_units.rs:922`（`uncommit_since`。写しを止めたときの取り消し） | rev-parse、reset | 残した | 表の #7c（WU の完了処理）の行で、(h) の範囲。止めたときだけ走る |

## 変えたもの

- `crates/task-dispatch/src/dispatcher/phase_integration.rs`: `start_integration`（用意と差分の要約を blocking の thread へ）、`IntegrationRun` の 2 欄、
  `phase_report_base`、`schedule_merge_repair`（差分の要約を引数で受ける）、`finish_phase_integration`（片付けを積む）、`integrated_child_worktrees`、
  `child_base_commit`・`commit_child_branch`（答えを取る入口）。`phase_diff_stat` を消した。
- `crates/task-dispatch/src/tree_child_git.rs`（新規）: `ChildBaseJob`・`ChildCommitJob`・`TreeChildGit`。
- `crates/task-dispatch/src/dispatcher/tree_units.rs`: 答えが無ければ unit を見送る。
- `crates/task-dispatch/src/integration.rs`: `git` を上限つきの起動に、`phase_diff_stat` を足した。
- `crates/task-dispatch/src/host_maintenance.rs`: `RemoveIntegrated`・`IntegratedWorktree`・`queue_integrated_worktree_removal`。
- `crates/task-dispatch/src/execution_coordination.rs`: `ProcessTable` の欄 `tree_child_git`、`offtick_pending` に含めた。構造の試験の欄の一覧に足した。
- repo health の size（`size.responsibility-growth`）を base より悪くしないため、木の子の仕事の組み立てと答えの扱いを `tree_child_git.rs`
  （`ChildBaseJob::of`・`TreeChildGit::base`・`commit`）に置き、`ExecutionCoordination` には method を足さず（60 の閾値）、`reconcile_tree_units` の
  行は base の 247 のまま（子の commit の入口が子の基点も添えて返す）にした。
- 試験: `dispatcher/tests/tick_git_stall_phase_integration.rs`（新規 7 件）、`tick_git_stall_cleanup.rs` の `GitGate`（印の file に引数を残す・
  `blocked_args`）、`tree_branches.rs` の fixture を `pub(super)` にした。
- 文書: ADR §29、`docs/architecture-map.md` の木の子 task と工程統合の行。

## 試験が守るもの（ADR §29 の「試験」）

- 受け入れ 3（git が返らない間も tick が返り、返った後の tick が同じ結果）: `tick_git_stall_phase_integration_tree_git_runs_off_the_tick`（開始・基点・
  子の commit・完了の片付け）、`tick_git_stall_phase_integration_merge_repair_diff_stat_runs_off_the_tick`（修理）。既存の試験は速い local の git を使い、
  git を止めないので検出できない。
- 受け入れ 4: `..._cancel_while_child_base_waits_creates_no_child`（取り消し）、`..._child_base_answer_is_dropped_when_the_parent_advances`（親の
  branch の前進・計画の差し替え）、`..._child_commit_survives_a_lost_answer`（commit の後・記録の前の daemon の入れ替え）。統合の merge の後・記録の前の
  入れ替えは経路を変えていない（照合 D1.7 と `integrate` の既に入った branch の飛ばし。ADR §29 の再起動の節）。
- 直す前の形での失敗（提出前に実行。実験の差分は commit していない）:
  - 開始の `ensure_blocking` と `schedule_merge_repair` の `diff_stat` を tick に戻し、`child_base_commit`・`commit_child_branch` の `wait_here` を `true` に
    した形: `cargo nextest run -p task-dispatch -E 'test(tick_git_stall_phase_integration)'` → 5 件中 3 件 fail（tree: round 20 で
    `worktree add …/tree celeris/<root>` を tick が待った、merge repair: round 24 で `diff --stat HEAD...celeris-wu/<task>/b`、cancel: round 9）。
    残り 2 件は worker の仕事の単体の試験で、tick を通らない。
  - 子の基点の入口だけ `wait_here = true`: tree の試験が round 30 で `rev-parse --verify --quiet refs/heads/celeris/<root>` を待って fail。
  - 子の commit の入口だけ `wait_here = true`: tree の試験が round 45 で fail。
  - 直した形: 5 passed。

## 差し戻しの後（attempt 2）

reviewer の指摘: 片付けの worker（`host_maintenance.rs` の `remove_integrated_worktrees`）は、同じ key の WU が `done` 以外なら worktree を
「使用中」として残していた。replan で外れた `superseded` の WU（終端）も使用中になり、その worktree が task の終わりまで残った。base の
`finish_phase_integration` は段の branch を持つ WU の worktree を status を見ずに消していたので、統合の結果が変わる退行だった。
- 直し方: 使用中の判定を `!u.status.is_terminal()`（done・superseded・cancelled を除く）にした。ADR §29 の「完了の片付け」の文も同じに直した。
- 試験（`tick_git_stall_phase_integration.rs` に 2 件）:
  - `..._cleanup_removes_a_superseded_unit_worktree`: 段 build の x が `plan_issue` で止まり、差分の replan が x を外して y を足す。task が done
    になり片付けを回した後、a・y・x の worktree がどれも無いことを確かめる。直す前の code では `x's worktree is removed after the stage integration`
    で fail、直した後は pass（どちらも `cargo nextest run -p task-dispatch --lib -E 'test(cleanup_removes_a_superseded_unit_worktree)'`）。
  - `..._cleanup_keeps_a_worktree_a_live_unit_uses`: 同じ key の `ready` の WU があれば worktree を残し、同じ key の WU が無ければ消す（残す側の分岐）。
- advisory の doc の食い違いを直した: `lib.rs` の §20 の doc を `wu_prepare` に戻し、`tree_child_git` に §29 の doc を付けた。`integration.rs` の
  `commit_child_worktree`・`worktree_heads` の doc を `tree_child_git` の `ChildCommitJob` に直した。`offtick_answers.rs` の使い手に
  `run_prepare`（§28）と `tree_child_git`（§29）を足した。

## 本番への移行（昇格の後に運用者が読むだけで確かめる手順）

config・DB の変更は無い。昇格の後に次を読む（書き込みはしない）。
1. 段の統合を含む task（計画に段が 2 つ以上）が 1 件終わった後、`sqlite3 -readonly <db> "select key,status,integrated_commit from work_units where task_id='<id>' and kind='integrate'"`
   で統合 WU が `done` で `integrated_commit` があること。
2. daemon の log（journal）の warn に `slow tick phases` が段 `drain_completions`・`settle_and_tree_units`・`dispatch_ready` で長く出ていないこと（統合・木の子の git の
   時間が tick に入らない）。`off-tick git still running`（`what = tree child base`・`tree child commit`）の warn が 600 s 以上続いていないこと。
3. `GET /api/v1/daemon` の `snapshot.last_tick_at` が統合の間も進むこと。
4. 木の子を持つ task では、子の `tree.base_commit`（`GET /api/v1/tasks/<child>` の `tree`）が親の統合 WU の `integrated_commit`（前の段）か親の
   ブランチの HEAD と一致すること、統合の後に `<workspace_root>/<task>/wu/` の下の統合済みの WU の dir が消えていること（片付けの worker の後）。

## 未解決事項

- `tree_units.rs` の `uncommit_since`（写しを止めたときの取り消し）は tick に残した。表の #7c（WU の完了処理）の行で、(h) が扱う。
- 統合の後の片付けは process の中の待ちの列だけにあり、完了を書いた後・片付けの前に daemon が入れ替わると統合済みの worktree が残る
  （§17 と同じ扱い。起動時に掃く仕組みは足していない）。
- 片付けの worker の「同じ key の終端でない WU があれば残す」は、store を読んだ後・`worktree remove` の前に同じ key の WU が用意される窓を
  閉じていない（replan の後に同じ key の WU が、片付けが止まっている間に用意されたときだけ。試験はしていない）。
- 途中報告の差分の要約は停止点でない段でも統合の thread で読む（git が 1 本増える）。
- 統合の merge の後・記録の前の daemon の入れ替えは経路を変えていないので、新しい試験は足していない（既存の照合と `integrate` の冪等性に頼る）。

## 提案

1. (h)（WU の完了処理: #6b・#7c・#9b、`uncommit_since` を含む）を同じ原則で移す（起票済みの予定）。
2. 統合の後の片付けの待ちを、起動時に `task_workspaces` の無い統合済みの WU の dir を掃く仕組みにする（再起動で残る worktree を人が消さずに済む）。

## 提出時の HEAD の検査
基準は `git merge-base HEAD main`（main は作業の間に動かず、取り込みは無い。`git log HEAD..main` が空）。attempt 2 の code の commit
『phase-integration-offtick: 統合の後の片付けは同じ key の終端でない WU だけを使用中とし、replan で外れた WU の worktree を消す』の HEAD で実行。
その後の commit は進捗の文だけ。
- `bash scripts/dev/test-affected.sh` → exit 0（1120 s）。対象 crate: celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。nextest 4351 passed
  （12 slow）・11 skipped。script bundle の SKIP 0 件。中の `check-health` は `repo-health: verdict=pass … new=0 worsened=0`。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。
- 新しい片付けの試験 2 件: `cargo nextest run -p task-dispatch --lib -E 'test(tick_git_stall_phase_integration_cleanup)'` → 2 passed。
