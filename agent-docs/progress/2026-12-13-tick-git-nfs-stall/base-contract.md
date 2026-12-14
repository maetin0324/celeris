---
title: tick-git-stall base-contract — task-worker の base 選択と不明の契約
tasks: [01M9RN5S1F6MTQVJC0ST06BZV8]
status: done
updated: 2026-12-14
---
# base-contract: probe の base 選択と 0/1/不明

基準は `$CELERIS_WU_BASE`（統合後は `git merge-base HEAD main`）。完了日: 2026-12-14。

結論: 既存の base 選択の規則は保たれていた。ただし本物の git では、読めない・壊れた ref の「不明」が「不在」に化け、main が読めないと HEAD・共有の workspace に倒れていた。owner の `probe_base` で直した。読めない `.git` が plain になる経路は直さず、未解決に残した。設計は [ADR §13](../../adr/2026-12-13-tick-git-nfs-stall.md) に先に書いた。

## 実装前 brief

1. 根本原因: 本物の git の `rev-parse --verify --quiet <ref>` は、ref が無いときも、loose ref が読めない・壊れているときも exit 1 を返す。`probe_base` は exit 1 を不在とみなしていた。症状は dispatcher の誤った base（HEAD）か共有の workspace への fallback。
2. 責務 owner: `task_worker::local_worktree::probe_base`（architecture-map「tick 外の repo base 解決」）。
3. 既存の再利用先: `probe_read`（30 秒の上限）、`probe_revision`、規則の順序。dispatcher の `repo_facts` は Err を「答え無し → 見送り」として既に扱う。
4. 選択肢: (a) stderr の文言で IO 失敗を見分ける → git の版・locale に依るので不採用。(b) `show-ref --exists` の exit 2 で不在を証明する → 採用。`rev-parse` が 1 のときだけ 1 本足すので、main がある通常の経路の git の本数は変わらない。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: ref（main・親の branch・HEAD の指す ref）の exit 1 をそのまま不在とする扱い。
7. 不変条件: 不在と証明できない ref は不明（Err）。証明できたときの答えは従来どおり。試験は下記。

## 点検の結果

- 規則（ADR-0041 D1・ADR-0079 D6）: main の旧 `resolve_base`・`worktree_base_for`（`git merge-base HEAD main` の `dispatcher/workspaces.rs`）と比べた。順序は同じ: 木の子は `base_commit^{commit}` → `refs/heads/<parent>` → 既定の規則。既定は main → current が main の子孫なら current → main が無ければ HEAD。空の `base_commit` は旧 `commit_in` が `None` にしていたが、`rev-parse --verify --quiet '^{commit}'` も exit 1 なので同じ結果になる。dispatcher 側に旧規則の写しは残っていない（`worktree_base_for`・`worktree_base` は消えている）。
- 0/1/不明: 本物の git 2.48.1 で確かめた（一時 dir、`LC_ALL=C`）。
  - `rev-parse --verify --quiet`: 無い ref → 1、loose ref を chmod 000 → 1、`refs/heads` を chmod 000 → 1、中身の壊れた ref → 1、packed-refs が読めない → 128。
  - `show-ref --exists`: ある → 0、無い → 2、chmod 000・壊れた ref → 1。未 commit の repo の `refs/heads/main` → 2。
  - `rev-parse --git-dir`: `.git` を chmod 000 → plain の dir と同じ「not a git repository」で 128。
  - object（`<sha>^{commit}`）: 無い object と読めない object はどちらも rev-parse 1・cat-file 128 で区別できない。
- 上限なしの git: `git()` は `git_within`（300 秒）、probe は 30 秒。上限なしの `Command::output()` は `git_admin_dirs`（codex adapter の起動準備が呼ぶ。tick・probe からは呼ばない）に残る。kill の後の `rx.recv()` に上限が無いのは ADR §10 の意図（D state の子が返るまで probe の枠を持つ）。

## 変更

- `probe_ref`: `rev-parse` が 1 なら `show-ref --exists` を起こし、exit 2 のときだけ不在。0・1・その他は Err。
- `probe_head`: `symbolic-ref --quiet HEAD` が 0 なら指す ref を `probe_ref` で読む（未 commit なら不在 → `Ok(None)`）。1（detached）なら HEAD 自身を `probe_ref`。その他は Err。
- `probe_base`: main・親の branch は `probe_ref`、main が不在のときの HEAD は `probe_head`。`rev-parse --git-dir` の扱いは変えていない。
- `resolve_base` の doc に「不明も `None`。dispatcher は `probe_base` を使う」と書いた。

## 試験（守る不変条件と、既存の試験が検出できない理由）

- `tick_git_stall_base_probe_unreadable_ref_is_unknown_not_absent`: 壊れた `refs/heads/main`（HEAD は別 branch）・壊れた親の branch・main が無いときに HEAD の指す壊れた branch の 3 つで Err。前提として本物の git が壊れた main に exit 1（`Ok(None)`）を返すことも assert する。既存の `..._unknown_main_never_falls_back_to_head` は fake の git の 128 だけを扱い、本物の git の exit 1 を検出できない。
- `tick_git_stall_base_probe_proven_absence_keeps_the_existing_rules`: plain・未 commit は `Ok(None)`、base_commit も親の branch も無い子は Main、親の branch は Parent、base_commit は Parent、main の無い detached HEAD は Head。追加の確かめで既知の答えが変わらないことを守る。
- 故障は壊れた ref の中身で作る（uid に依らず決定的。chmod は root で効かないので試験では使わない。EACCES は上の手元の実験で確かめた）。sleep・timeout の延長は使わない。

検出力: 修正前の `local_worktree.rs`（HEAD の版を一時的に戻し、試験は新しい版）で `cargo nextest run -p task-worker -E 'test(local_worktree)' --no-fail-fast` → exit 100、14 件中 12 passed・2 failed（unreadable_ref と、後で撤回した `.git` の試験。proven_absence は規則の保存の試験なので修正前も pass）。撤回の後の版で exit 0、13 passed。

## 検査（提出時の HEAD で実行）

最後のコードの commit `base-contract: withdraw the .git rule that made an empty .git unknown` の後に実行。以後のコードの変更・main の取り込み・rebase は無い。

- `cargo nextest run -p task-worker -E 'test(local_worktree)'` → exit 0、13 passed・1341 skipped。
- `cargo nextest run -p task-dispatch -E 'test(tick_feed_sync_is_bounded_and_idle_ticks_do_not_scale_with_events)'` → exit 0、1 passed。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（vendor の deno_core の既存の deprecated warning だけ）。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh --list` → celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker。
- `bash scripts/dev/test-affected.sh` → exit 100。repo-health は pass（基準 `git merge-base HEAD main`、new 0・worsened 0）。nextest は 6590 件中 6589 passed・1 failed・32 skipped（535 秒）。失敗は既知の campaign の `dagbench_process recovery_notice_after_wait_stall_repro`（`dagbench_process.rs:1594`、git shim が発火せず control 1 が exit 0）だけで、`campaign-boundary` の担当。doc test と web の型検査・unit はこの失敗で未到達。この exit 100 は合格ではない。
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base "$CELERIS_WU_BASE" --head HEAD --policy-version 1 --out "$TMPDIR/health-wu"` → exit 0、verdict pass、new 0・worsened 0。
- 範囲 check（計画の cmd をそのまま）→ exit 0。変更は 4 path（`local_worktree.rs`・`local_worktree/tests.rs`・ADR・この記録）。
- `sh scripts/dev/progress-index.sh --check` → exit 0。`git diff --check` → exit 0。

## 失敗の分類

- この unit で見つけた不具合: 製品 2 件。ref の exit 1 の誤分類は owner で直した。`.git` の誤分類は未解決（下記）。
- 1 回目の `test-affected.sh`（`.git` の規則を入れた版）→ exit 100、6591 件中 6589 passed・2 failed・32 skipped（638 秒）。失敗は campaign の既知 1 件と `tick_and_dispatch::tick_feed_sync_is_bounded_and_idle_ticks_do_not_scale_with_events`（`hooks.rs:61` の「repo facts did not finish」）。後者は自分の変更が原因: fixture が workspace に `/tmp` を使い、この host の `/tmp/.git` は中身の空の dir（10-23 から）。git は repo と認めず、`.git` の規則で不明になり、同じ tick の中では probe が再び起きず 30 秒で落ちた。`.git` の規則を撤回し、この試験は単独で exit 0（1 passed）。この結果は合格として扱わない。
- 既知の campaign の `recovery_notice_after_wait_stall_repro`（`dagbench_process.rs:1594`）は `campaign-boundary` unit の担当。この unit では直さず、合格とも扱わない。

## 未解決

- 読めない `.git`（chmod 000 で確かめた）は git が「not a git repository」と報告し、`Ok(None)`（共有）になる。中身の空の `.git` の dir も同じ報告なので、「`.git` があれば不明」とはできない。IO の失敗と不正な `.git` を分ける規則が要る（提案 4）。

- commit の peel（木の子の `base_commit`・本番の current）は、読めない object も「無い」と扱う。git に 3 値の問い合わせが無い。以前から同じ。
- `RepoFacts::base_for`（`crates/task-dispatch/src/repo_facts.rs`）の `repo.is_dir()` の前置きは stat の失敗も `Ok(None)`（共有）にする。この unit の範囲外。
- `git()` の 300 秒の上限は offtick で入った。300 秒を超える submodule の clone は殺され、best-effort の warn になる（以前は上限なし）。挙動は変えていない。
- main の旧 `worktree_base_for` は「base_commit も親の branch も無い」ときに warn を出していたが、`probe_base` は出さない。

## 本番への移行

DB・config の変更は無い。本番の操作もしていない。host の git が 2.43 より古いと、main の無い repo の base は不明として見送られる（本番 host は 2.48.1）。

## 提案

1. `resolve_base` を消す: 本番の呼び出し元が無く、不明を `None` に畳む。`crates/task-worker/src/lib.rs` の再 export と `task_repos/tests.rs` の 1 か所を `probe_base` に替える（この unit の範囲外）。
2. `RepoFacts::base_for` の `is_dir()` を `probe_base` に任せ、stat の失敗を不明にする。
3. `git_within`（task-worker）と `task_ops::changes::run` の上限つき起動を 1 つにする。crate が互いに依存しないので、置き場所（task-core など）を決める必要がある。

## 提案（続き）

4. `.git` の 3 値: `.git` の metadata・read_dir の IO の失敗だけを不明にし、読めて git が拒む `.git`（空の dir・先の無い gitfile）は従来どおり plain とする規則を ADR で決める。試験の fixture が host の `/tmp` を workspace に使う点（`/tmp/.git` の有無で結果が変わる）も直す。

## commit

- `base-contract: keep unreadable refs and dangling .git unknown in the base probe`
- `base-contract: record base probe contract check and ADR §13`
- `base-contract: withdraw the .git rule that made an empty .git unknown`
