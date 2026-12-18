---
title: 評価 run の用意（git worktree add）が live handoff と重ならないように、試行の dir の用意の印で別の instance の用意を待つ
tasks: [01M9XWG8J7WEV4S24M59CV2T04]
status: done
updated: 2026-12-16
---
# 評価 run の用意（git worktree add）が live handoff と重ならないように、試行の dir の用意の印で別の instance の用意を待つ

完了日: 2026-12-16

起点: [2026-12-15-offtick-rest](2026-12-15-offtick-rest.md) の「提案」3 と、ADR tick-git-nfs-stall §23 の「daemon の再起動（handoff を含む）の
ときの扱い」。人（rmaeda）が 2026-12-15 22:11Z に起票すると決めた。設計は ADR
[2026-12-13-tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md) §26（新しい節。既存の節は書き換えていない）。

## 直す前と後

直す前: 用意の worker（`EvalWorktreeJob::run`）は、作業ツリーの場所が有れば無条件に消して `git worktree add` をやり直した。同じ process の
worker は `OffTickAnswers` が知るが、live handoff で旧い daemon の worker が起こした git の子（§16 の切り離しで process の後も残る）は
知らない。新しい daemon が同じ試行を claim すると、その場所を消して用意を重ね、片方が失敗して試行が `error`（`worktree: …`）になりえた。

直した後: worker は場所に触る前に試行の dir（`<root>/eval/<trial_id>/`）に用意の印 `prepare-owner.json` を排他に作る（`create_new`）。
印には instance id、daemon の `{pid, starttime}`、worker が起こした git の `{pid, starttime}`（`changes::git_reporting_pid` が子を起こした
直後に渡す）、`started_at` を書く。別の印があれば、持ち主（別の instance の daemon と、誰の印でも git の process group）が生きている・
生死不明の間は場所に触らず `Prepared::Waiting` と答え、`start_eval_trial` は試行を `queued` に戻す。持ち主が全て居なければ印を
退けて取り、今までどおり用意し直す。待ちは印の時刻から 900 s で、過ぎたら試行は `error`。

## 変えた行

- `crates/task-ops/src/changes.rs`: `git_reporting_pid`（新。子を起こした直後に pid を 1 回渡す）、`run` の引数 `started`、`git_with_env` の
  command の組み立てを `git_command` に分けた（環境の規則は同じ）。試験の呼び出し（`changes/tests.rs`・`kill_grace_tests.rs`）は `None` を足した。
- `crates/task-dispatch/src/eval_prepare.rs`: `EvalWorktreeJob::instance_id`、答え `Prepared::{Ready, Waiting}`、`run` が印を取ってから
  `add_worktree`（前の作業ツリーの削除・`worktree prune`・`worktree add`。git の pid を印に書く）、git が全て返ったら印を消す（打ち切った
  git があれば残す）。答えを起動の判断に畳む `settle`（`queued` に戻すのはここ）。
- `crates/task-dispatch/src/eval_prepare/owner_mark.rs`（新）: 印の形、読み（`read`）、判定（`judge`。純粋）、取得・git の記録・解放
  （`Held`）、生死（`daemon_liveness`・`group_liveness`）。`WAIT_LIMIT` = 900 s。
- `crates/task-dispatch/src/dispatcher/eval_trials.rs`: `start_eval_trial` に自分の instance id を渡し、答えを `eval_prepare::settle` で畳む
  （dispatcher module の本体の行は base より 1 行減った: repo-health の `size.responsibility-growth` が 31505 → 31504）。
- `crates/task-dispatch/Cargo.toml`: `nix` の feature に `signal`（`killpg(pgid, 0)`）。Cargo.lock は変わらない。
- 試験: `dispatcher/tests/eval_trial_dispatch/prep_handoff.rs`（新、4 件）、`eval_prepare/owner_mark/tests.rs`（新、10 件）、
  `task-ops` `changes::tests::git_reporting_pid_reports_the_child_before_it_is_reaped`。`tick_git_stall_cleanup.rs` の `GitGate::disarm`（試験 helper）。
- 文書: ADR tick-git-nfs-stall §26、`docs/architecture-map.md` の評価 run の試行の行（`eval_prepare.rs`・試験・ADR §23・§26）。

commit（件名）: 『eval-prep-mark adr: …』『eval-prep-mark repro: …』『eval-prep-mark fix: …』『eval-prep-mark record: …』。

## 証拠（提出時の HEAD で実行。基準は `git merge-base HEAD main`）

提出時の HEAD は commit『eval-prep-mark record: …』（この file を足した commit）。`git merge-base HEAD main` は main の先頭の commit
『reviewer-supply-limit record: 提出時の HEAD の検査の結果を進捗に書く』。作業の始めに main を fast-forward で取り込み、提出の直前に 2 回
main の上に rebase した（1 回目は『reviewer-not-judged-no-worker-rerun fix: web/api/generated/schema.json を再生成する…』とその record、
2 回目は reviewer-supply-limit の 3 件。重なる file は `docs/architecture-map.md` だけで、別の行なので衝突は無かった）。

- 2 回目の rebase の後（提出時の HEAD）に実行: `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace --all-targets -- -D warnings`
  → exit 0（85 s）。`cargo nextest run -p task-dispatch -p task-ops --lib -E 'test(eval) | test(offtick) | test(owner_mark) | test(tick_git_stall) | test(git_reporting_pid) | test(kill_grace) | test(reviewer_not_judged)'`
  → 122 passed。test-affected の web の段と同じ command（`web/` で `tsc -b` と `vitest run && node --test server/*.test.mjs`）→ どちらも
  exit 0（vitest 108 files / 777 passed）。`sh scripts/dev/progress-index.sh --check` → ok。
- `bash scripts/dev/test-affected.sh` は rebase の前の HEAD（この task の 4 commit の file は同じ）で実行した（下）。rebase の後には
  走らせていない（1 回 2795 s で、run の壁時計に残りが無かった）。release gate と review の再実行で確かめる。
- 直す前の code で落ちること: `eval_prepare.rs`・`dispatcher/eval_trials.rs` を main の版に戻し（試験と task-ops の追加は残す）、
  `cargo nextest run -p task-dispatch --lib --no-fail-fast -E 'test(prep_handoff)'` → 4 run / 0 passed / 4 failed。
  `eval_trial_waits_for_the_worktree_add_the_old_daemon_left` は待つ tick の assert（prep_handoff.rs:103、試行が `queued` でない・作業ツリーが消えた）、
  `eval_trial_waits_for_another_instance_preparing_the_same_trial` は新しい instance が待つ assert（:161）、他 2 件は印の扱いの assert で落ちた。
  直した後は同じ command で 4 passed。
- `cargo nextest run -p task-dispatch --lib -E 'test(eval) | test(offtick) | test(owner_mark) | test(tick_git_stall)'` → 107 passed
  （§23 付記の `prep_terminal.rs` 3 件・`eval_trial_*_after_its_worktree_was_prepared_is_cleaned_up`・
  `tick_git_stall_eval_start_tick_returns_while_worktree_add_blocks`・`offtick_answers::tests` を含み、変えずに通る）。
- `cargo nextest run -p task-ops --lib -E 'test(git_reporting_pid) | test(kill_grace) | test(a_command_that_never_finishes)'` → 5 passed。
- `bash scripts/dev/test-affected.sh`（rebase の前の HEAD）→ exit 0（2795 s。対象 celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・
  task-dispatch・task-ops・task-worker と web の型検査・unit。nextest 7467 passed・33 skipped、web vitest 108 files / 777 passed、
  repo-health verdict=pass（new 0・worsened 0））。1 回目は repo-health の `size.responsibility-growth`（dispatcher module 31505 → 31517）で
  落ちたので、答えの畳み方を `eval_prepare::settle` に移して直した。
- rebase の前の HEAD でも `cargo clippy --workspace --all-targets -- -D warnings`・`cargo clippy --workspace -- -D warnings`・`cargo fmt --all -- --check` → exit 0。

## 本番への移行

config・DB の schema・API は変えない。昇格の後に運用者が読むだけで確かめる手順:
1. 評価 run の試行がある間に、試行の dir に印ができ、用意の後に消えることを見る:
   `ls <workspace_root>/eval/*/prepare-owner.json 2>/dev/null`（用意中の試行だけに有る。中身は `cat` で instance id と pid が読める）。
2. live handoff の後の log（新しい daemon）に、待った試行があれば debug `eval trial: waiting for its work tree`（`why` に
   `preparation by instance … still running: git pid … alive`）、持ち主の居ない印を退けたら info
   `eval trials: removed a preparation mark whose owner is gone` が出る:
   `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep -E 'preparation mark|waiting for its work tree'`。
3. 試行が `worktree: preparation …` の `error` になっていないこと:
   `sqlite3 -readonly /local/celeris/data/db/celeris.sqlite3 "SELECT trial_id, error FROM eval_trials WHERE error LIKE 'worktree: preparation%'"` が 0 行。
   1 行でもあれば、その文の `git pid` の process（`ps -o pid,stat,lstart,cmd -g <pid>`）が返らない git か確かめる。

## 未解決事項

- 別の instance の用意が生きている間に試行が終端になった（API の取り消し・後の tick の起動の失敗）・実効の root が変わった場合の片付け
  （`remove_eval_trial_files` → §17 の片付けの worker）は印を見ない（ADR §26 の「範囲外・未解決」）。
- 待つ間は 2 tick に 1 本の worker が印と `/proc` を読む（backoff は置いていない）。
- zombie の長だけが残る group は、回収されるまで（親の daemon か subreaper が回収する短い間）生きているとみなす。
- 実機の live handoff での確認はしていない（試験は 1 process の中の 2 つの dispatcher と、FIFO で止めた git で再現した）。

## 提案

1. 片付けの worker（§17 の `RemoveEvalWorktree`）が印を見て、別の instance の用意が生きている間は消さないようにする。そのために行の場所を
   消す（`ForgetWorktree`）時点を、片付けの worker の答えの後に移す（今は tick が片付けを回した時点で消す）。
2. 待つ間の印の読み直しに backoff（§20 の WU の用意と同じ形）を置くか決める。今は tick ごとに約 2 tick に 1 回。
