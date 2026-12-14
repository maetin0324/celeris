---
title: tick-git-stall claim — 読む git を Merging の取得より前に集め、打ち切り・起動失敗・その他の exit を不明として行を書かずに次の pass へ回す
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN]
status: done
updated: 2026-12-14
---
# claim: 配送の照合を Merging の取得の前へ、merge-base の結果を 0／1／不明に分ける

完了日: 2026-12-13。[ADR 2026-12-13-tick-git-nfs-stall](../../adr/2026-12-13-tick-git-nfs-stall.md) D3 と D6 の `close_promoted_prepare_failure` を
`crates/celeris/src/delivery.rs` に実装した。tick の外へ出す変更（D2・D4・D5）は unit `offtick` が行う。この unit では tick loop は変えていない。

## 変えたこと
- **3 値の判定を 1 つにした。** `ancestry(Option<CmdOutput>, args, timeout) -> Result<Ancestry, Unknown>` が `merge-base --is-ancestor` の結果を分ける。
  打ち切られず exit 0 → `Ancestor`、打ち切られず exit 1 → `NotAncestor`、それ以外（`timed_out`、起動失敗の `None`、128 ほか）→ `Unknown`。
  `task_ops::changes::git` の `CmdOutput` の `code`・`timed_out` を使う。呼び出しは `is_ancestor(repo, a, b, timeout)` の 1 本で、
  `check_candidate`（base の 272 行）・`validate_candidate`（441・465 行の 2 か所を 1 つの closure `base_in_head` にまとめた）・
  `close_promoted_prepare_failure`（1049 行）から使う。同じ意味の既存の関数は無かった（`task-dispatch` の `integration::is_ancestor` は bool、
  `health_review::target_base::is_ancestor` は打ち切りを区別しない private 関数）。
- **照合を Merging の取得の前へ移した。** `rereview_before_merge` を `claim`（結論は `Claim::{Merge, Rereview, Block, Unknown}`）に置き換え、
  `check_candidate` → 必須検査の証跡 → `validate_candidate` の順で全て取得の前に読む。`validate_candidate` の ancestor・`refs/heads/<branch>`・
  `refs/heads/<default_branch>` の照合と、`merge_reviewed` にあった既定ブランチの checkout の確認（`rev-parse --abbrev-ref HEAD`）は取得の後に残していない。
  `merge_reviewed` は消し、取得の後は `ff_merge`（`merge --ff-only` と直後の `rev-parse HEAD` だけ）にした。
- **不明は行を書かない。** `Claim::Unknown` は `delivery_save` も events も呼ばず、`tracing::warn!`（task_id・repo・引数と区別）を 1 行出して return する。
  行は MergeQueued のまま次の pass で読み直す。`rev-parse` は「不成立」を持たないので exit 0 以外は全て不明（ADR D3 の契約の変更。128 では「ref が無い」と
  「NFS が読めない」を分けられない）。
- **0・1 の結論は今と同じ。** 取得の前で不成立が決まったら、今の Merging→Blocked と同じ detail（`[merge-base] git merge-base --is-ancestor <base> <head> failed; stderr: …`、
  `検査済みの merge candidate と取り込み対象が一致しません…`、`対象コミットまたは既定ブランチが変わりました…`、`自己リポジトリが既定ブランチをチェックアウトしていません`）
  を MergeQueued→Blocked で書く。候補の無い行で既定ブランチが HEAD の祖先（exit 0）なら今と同じく再 review、exit 1 なら今と同じく `validate_candidate` の
  `[merge-base]` の Blocked（局所修復）。
- **取得の後の打ち切り（ADR D3）。** `merge --ff-only` が打ち切られた・起動できなかったら `[merge-timeout] `（新しい定数 `MERGE_TIMEOUT_FAILURE`）の Blocked。
  `classify_delivery_failure` は `[merge-base] ` だけを局所修復に回すので、`[merge-timeout]` は回らない。`rev-parse HEAD` が打ち切られた・起動できなかったときも
  `[merge-timeout]` で、detail に「`git -C <repo> rev-parse HEAD` が `<head>` なら人が再レビューを起こしてください」と書く。git が exit 0 以外で返った
  （ff できない・index.lock）・SHA が違うときは今と同じ `[merge-base]`。push は変えていない。
- **待ち時間の注入。** `GitLimits { read, merge }` を `tick_with` と `advance` の引数にした。本番は `PASS_LIMITS`（read 20 s・merge 600 s。今の値と同じ）を
  `tick` が渡す。試験は短い値を渡す（`OnceLock`・env は使わない）。
- 既存の試験は呼び出しの形だけを直した（`tick_with`・`advance` に `PASS_LIMITS`、`check_candidate`・`validate_candidate` に待ち時間）。assert は消していない・
  弱めていない。`validate_candidate(..).is_ok()` は試験内の closure で入れ子の結果を平坦化し、元の assert 行を保持した（内側の不合格も落とす）。`merge_reviewed` を直接
  呼んでいた 8 か所の試験のため、`tests.rs` に `validate_candidate` → `ff_merge` を `advance` と同じ順で通す試験用の `merge_reviewed` を置いた。

## 試験（`crates/celeris/src/delivery/git_unknown_tests.rs`、接頭辞 `delivery_git_unknown_`）
返らない git は試験専用の `git` の台本を `PATH` の先頭に置いて作る。台本はこの試験の repo（dir 名で絞る）への指定の副命令だけを、FIFO を開いて待つ
（書き手が来ないので返らない。CPU を使わない）か偽の exit 128／1 で返し、それ以外は本物の git に `exec` する。打ち切りは `tick_with` に渡す短い待ち時間
（5 s）で起こす。実時間の sleep で順序を作っていない。

| 試験 | 守る不変条件 |
|---|---|
| `delivery_git_unknown_ancestry_splits_exit_0_1_and_the_rest` | 判定の表: 0 → 成立、1 → 不成立、起動失敗・打ち切り（exit 1 が見えても）・128・exit なしは不明 |
| `delivery_git_unknown_timeout_keeps_merge_queued_and_writes_no_merging_row` | 候補のある行で取得の前の `merge-base` が打ち切られると、行（`Delivery` 全体）・events・main が変わらず MergeQueued のまま。次の pass で答えが出れば今と同じく取り込む |
| `delivery_git_unknown_spawn_failure_keeps_merge_queued` | git を起動できない（`PATH` に git が無い）と行・events・main が変わらない |
| `delivery_git_unknown_exit_128_is_unknown_not_not_ancestor` | 候補の無い行で `merge-base` が 128 だと、不成立に数えず行を書かない（旧い経路は Merging を取って `[merge-base]` の Blocked にした） |
| `delivery_git_unknown_exit_1_still_blocks_with_merge_base` | 候補のある行・無い行の両方で exit 1 は今と同じ detail の `[merge-base]` の Blocked、`RepairClass::MergeBase`、events は増えない |
| `delivery_git_unknown_exit_0_without_candidate_still_requests_rereview` | 候補の無い行で既定ブランチが HEAD の祖先なら今と同じく再 review（`ReviewTargetAdvanced`） |
| `delivery_git_unknown_merge_timeout_blocks_without_local_repair` | 取得の後の `merge --ff-only` の打ち切りは `[merge-timeout]` の Blocked で、局所修復に回らない |

既存の試験で検出できない理由: 既存の delivery の試験はどれも速い本物の git を使い、git が返らない・起動できない・128 で終わる場面を作らない。
旧い `git_text` は打ち切りも 128 も同じ `Err` にし、`check_candidate:272` は `is_err()` を「不成立」に、`validate_candidate` は `[merge-base]` の Blocked に
していたが、それを固定・否定する試験は無かった。

変異で確かめた: `ancestry` を旧い意味（exit 0 以外は全て不成立、起動失敗だけ不明）に変えると、上の表の 1・2・4 行目の 3 件が落ちる
（`cargo nextest run -p celeris --lib -E 'test(/delivery_git_unknown_/)' --no-fail-fast` → 7 件中 3 件 FAIL）。戻して 7 件 pass。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo nextest run -p celeris --lib -E 'test(/^delivery::/)'` → exit 0、59 件 pass（新しい 7 件を含む。分割の前に実行）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh` → exit 0。対象 crate は celeris・celerisctl、nextest 995 件 pass・2 件 skip、repo-health は verdict=pass（new=0・worsened=0）。
  1 回目は `size.responsibility-growth`（`delivery::advance` の行が base より増えた）で exit 1 だったので、MergeQueued の段を `advance_merge_queued` に分けた
  （挙動は同じ。match の後は `Ok(())` だけ）。

## 未解決（ADR の範囲で、この unit の Objective に無いもの）
- `is_dirty` の `None`（git が動かない・exit 0 以外）は今も Blocked「未コミットの変更」（ADR D3・§8 は不明に統一するとする）。worktree の dir が消えた行が
  MergeQueued のまま黙って残らないよう、ADR D3 の 1 時間後の notice と一緒に入れるのがよい。
- 不明が 1 時間を超えて続く行の受信箱の notice（source_key `delivery-unknown:<task_id>`、ADR D3）は入れていない。`Delivery` に `updated_at` が無く、
  行の時刻の読み方を決める必要がある。
- `check_required_evidence` の読み（`ls-tree`・`show`・`rev-parse ^{tree}`）の失敗は今も再 review の理由（ADR D3 の表は不明に入れる）。
  試験 `required_definition_absence_is_allowed_but_git_and_parse_failures_are_rejected` が今の挙動を固定している。
- 候補の無い行で `check_candidate` の `(target, head)` と `validate_candidate` の `(base, head)` が同じ問い（base = target）のとき、1 pass で 2 回読む。
- ADR §10（実装状況）への追記は、並行する unit と同じ節を書き換えないよう closeout に任せる。
- 2026-12-14 追記（task 01M9SF7CEZETH07YRME1Q881YS の record）: 冒頭の「tick の外へ出す変更（D2・D4・D5）は unit offtick が行う」と ADR §10 への追記は済んだ（ADR §10、[offtick.md](offtick.md)）。上の `is_dirty`・notice・`check_required_evidence` の 3 項目は今も未解決で、親の進捗の「未解決」に移した。

## 再提出（assert 削除 check の修正）

前回の check は `assert!(validate_candidate(p, &synced).is_ok())` の削除を検出して exit 1 だった。
`assert_eq!(…, Ok(Ok(())))` への置換を戻し、試験内の closure で外側の不明・内側の不合格をともに `Err` に平坦化した。
元の assert 行を保持し、検証の条件を弱めていない。配送の本体は今回変えていない。

commit: `tick-git-stall claim: 元の候補検証 assert を保持して入れ子の結果を平坦化する`。
提出時の HEAD で実行（基準は `$CELERIS_WU_BASE`）:
- 指定の `git diff "$(git merge-base HEAD main)"` と `grep -E '^- *(assert|#\[(tokio::)?test)'` の check → exit 0、削除された assert・test 属性は無し。
- `bash scripts/dev/test-affected.sh` → exit 0、995 passed・2 skipped、repo-health verdict=pass、new=0・worsened=0、script bundle SKIP=0。
  最初の sandbox 内の実行は検査枠の lock が read-only で exit 2。権限付きで同じ command を再実行して成功した。
  成功した実行の終了時に一時 dir 内 `own-eval` の削除権限の警告があった（検査の終了コードは 0）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0、変更 path はこの unit の配送実装・試験・進捗だけ。
