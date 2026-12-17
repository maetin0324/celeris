---
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN, 01M9T1CGCHWKGSQB93PNDQ4NAR, 01M9TK04JT56WR2PND2M4VR6ZX]
---
# ADR 2026-12-13: tick の thread は登録 repo に git を起こさない — 配送の pass と worktree の base の解決を tick の外へ、打ち切りは「不明」として Merging の前で止める

- 日付: 2026-12-13
- 状態: Accepted。D2〜D5 は child task 01M9RN5S1F6MTQVJC0ST06BZV8 で実装済み（§10）。§15（dagbench の drive と repo facts の読み）は 2026-12-14 に実装した。§17（片付けの git を tick の外の worker へ）と §18（review の起動の前の target 同期の git を tick の外の worker へ）は 2026-12-14 に実装した。§19（`git_within` と `changes::run` の上限つき起動の統合）は 2026-12-14 に実装した。D3 の 1 時間後の notice と `is_dirty` の不明化は未実装で §7 の後続に回した
- 関係: [ADR-0040](0040-self-improvement-deploy.md) D4（ライブ引き継ぎ・draining・heartbeat）、
  [ADR 2026-11-11-scratch-lock-tick-stall](2026-11-11-scratch-lock-tick-stall.md)（tick から待ちを除く先例。handoff の要求元の確認）、
  [ADR 2026-11-05-drain-waits-for-release-prepare](2026-11-05-drain-waits-for-release-prepare.md)（drain と `prepares_in_flight`）、
  [ADR 2026-10-03-ownerless-running-runs](2026-10-03-ownerless-running-runs.md)（`lease-single-holder`）、
  [ADR-0041](0041-self-improvement-loop-hardening.md) D1（worktree の base の規則）、[ADR-0051](0051-supervised-delivery.md)（配送）、[ADR-0118](0118-review-target-sync-and-merge-candidate.md) D4（merge 直前の照合）、
  [ADR 2026-10-23-required-checks-bound-to-candidate](2026-10-23-required-checks-bound-to-candidate.md)、
  [agent-docs/guides/testing.md](../guides/testing.md)（時間依存の決定的な再現）
- task: 01M9R6N4KZH4GBNCC9F5RAY3WN。原因の記録は `agent-docs/progress/2026-12-13-tick-git-nfs-stall/trace.md`（以下「trace」）。
  行番号はこの task の base（`$CELERIS_WU_BASE`）のもの

## 1. 事象と原因

2026-12-13 04:43〜04:49Z、本番の active daemon（release 730cd9e54cbd）の heartbeat が 2 回（3 分 25 秒、2 分弱）止まり、
promote.sh の handoff が 2 回 60 秒で諦めた。同時刻に daemon の子 `git merge-base --is-ancestor <main の HEAD> <current release>` が
NFS の待ち（state D、`rpc_wait_bit_killable`）で 1 分 56 秒経っていた。

trace が確かめた原因:

- tick loop（`crates/celeris/src/daemon/tick_loop.rs`）の 1 周は `Supervisor::step`（heartbeat と handoff の応答）→ 裏方（`delivery::tick` を含む）→
  `Dispatcher::tick` → sleep の直列で、どれかが戻らなければ次の `step` は来ない。
- 止まった時間の大半は `Dispatcher::tick` → `dispatch_ready` → `dispatch_one` → `task_workspaces_for` → `worktree_base` →
  `task_worker::resolve_base`（`crates/task-worker/src/local_worktree.rs:388-415`）の git で、時間の上限が無い（本番の log で
  `dispatch_ready.workspaces.worktree_base` が 176.0 s と 126.0 s）。
- `delivery::tick` の git（`crates/celeris/src/delivery.rs`）は 20 s / 600 s / 120 s の上限を持つが、tick の thread で同期に走り、打ち切りを
  「merge-base の不成立」と同じ `Err` にする（`git_text_within`）。打ち切りが起きれば `[merge-base]` の Blocked と局所修復（`RepairClass::MergeBase`）、
  `is_dirty` の `None` は「未コミットの変更」の Blocked になる。今回は起きていないが、同じ NFS の遅さで起きる。
- 上限の実装（`task_ops::changes::run`）は SIGKILL の後の `rx.recv()` と pipe の `join` に上限が無い。D state の git が SIGKILL で終わるかは未確認（trace (c)）。
  つまり上限は「名目」で、tick の thread で待つ限り止まりうる。
- tick の中で登録 repo に同期で git を呼ぶ箇所は trace (d) の表のとおり 30 件以上ある。

一言で言えば、原因は「tick の thread が NFS 上の登録 repo に対して git を起こし、その戻りを待つ」ことである。上限の長短や個々の呼び出しの
直しでは、この構造が残る限り heartbeat・handoff・dispatch は止まる。

## 2. 実装前 brief

1. 根本原因: tick の thread が登録 repo（NFS）への git を同期で呼び、戻りを待つ。症状は heartbeat の停止・handoff の 60 秒超・dispatch の停止。
   直接の経路は `resolve_base`（上限なし）。配送の pass は上限つきだが同じ thread で待ち、打ち切りを不成立と区別しない。
2. 責務 owner: tick の構造は `celeris::daemon::tick_loop`、handoff の判断は `celeris::instance::Supervisor::step`、配送の状態機械は `celeris::delivery`、
   worktree の base の解決は `task_dispatch::dispatcher::workspaces`（`task_workspaces_for`・`worktree_base`）と `task_worker::local_worktree::resolve_base`。
3. 既存の再利用先: `celeris::daemon::stranded_sweep::SingleFlight`（try_begin と guard。unblocks_sweep・script_guard が再利用済み）、
   `tokio::task::spawn_blocking`（stranded_sweep・phase_integration の `integrate`・worker_task）、`task_ops::changes::run` の `CmdOutput.timed_out`（打ち切りの区別）、
   `store.delivery_save(Some(old), &d)` の CAS、`instance_set_role_if` の transaction 内判定、`task_ops::workspace::read_marker`（worktree の branch・base の記録）、
   `delivery::prepares_in_flight`（process 内の数を drain に足す先例）、`tests/instance_handoff.rs` の handoff の試験、`dagbench_process.rs` の
   「試験専用の git を PATH の先頭に置き、印で止める」shim（D5 で止める git が消えたので §14 で撤去した。同じ形の fake git は `tick_git_stall` の試験が持つ）。
4. 選択肢: §3。採用は「tick の thread は登録 repo に git を起こさない」を原則にし、配送の pass を tick の外の SingleFlight の blocking worker へ、worktree の
   base の解決を repo ごとの probe（blocking worker）へ移し、tick は結果を読むだけにする。打ち切りは「不明」として行を書かない。
5. 新しい状態・分岐・fallback・port:
   - process 内の **書き込みの門**（§4 D4。開・閉と「書き込み中」の 2 bit。`Mutex` 1 つ）。task の状態ではない。配送の正本は `deliveries` の行のまま。
   - process 内の **repo の事実の cache**（§4 D5。repo ごとに最後の probe の答えと観測時刻）。git から導いた値で、正本は git。worktree を切った後の
     base の正本は従来どおり workspace の marker と WU の行。
   - 配送の読みの結果の第 3 の値 **不明**（§4 D3）。既存の 0・1 の判定の分岐は変えない。
   - fallback・新旧切替の flag・port は無し。
6. 撤去対象: tick loop から `delivery::tick` を同期で呼ぶ経路、`validate_candidate` の Merging の後の読み（`merge-base`・`rev-parse` ×2・2 回目の `merge-base`）、
   `rereview_before_merge` の「ref を読めない失敗は merge_reviewed に任せる」分岐、`is_dirty` の `None` を Blocked にする分岐、既存の worktree に対して
   `task_workspaces_for` が毎回 `is_git_repo`・`resolve_base` を呼び直す経路、打ち切りを `[merge-base]` の Blocked にする試験（あれば。§7）。
7. 不変条件: `lease-single-holder`（active は 1 つ。Merging の行は中断だけを意味する）、`task-state-in-sqlite`（配送・task の状態は DB。門と cache は導出値）、
   `events-append-only`、`no-llm-in-dispatcher`、「git の 0・1 の結果による on_main・差し戻し・blocked の判定は変えない」、「tick の thread は登録 repo に
   git を起こさない（この task の範囲は §9）」。確かめる試験は §6。

## 3. 比べた案

| 案 | 内容 | 退けた理由（採用は最後の行） |
|---|---|---|
| 持ち主の列 | `deliveries` に持ち主（instance_id）の列を足し、Merging の行を持ち主の生死で解釈する | 止まるのは tick の thread そのもので、行の持ち主を記録しても heartbeat は戻らない。新 active が「持ち主が生きている Merging」を待つ分岐と、列・migration・画面を増やす。中断の意味（§4 D4）は門だけで保てる |
| draining の instance を見る | 新 active が旧 instance の `draining` を見て配送を待つ | 同上。旧 process が tick で止まっている間は draining にすらならない（本番で `handoff_requested_at` が立ったまま進まなかった）。見る側を直しても止まる側は止まる |
| 上限の短縮 | `resolve_base` に上限を足し、配送の 20 s / 600 s を短くする | 上限の実装は SIGKILL の後に上限なく待つので「名目」（trace (c)）。短くしても tick の thread で待つ限り止まる。NFS の遅さは分単位で、短い上限は正常時の誤った打ち切り（誤った差し戻し・blocked）を増やす。ただし打ち切りを「不明」に分ける考えは D3 で採る |
| 非同期 git（起こして忘れる） | git を別 thread で起こし、tick は結果を待たず次へ進む | 結果を使う場所（Merging の CAS の後の merge、worktree を切る base）で待たざるを得ない。待たずに進むには「結果が無いときの振る舞い」の決定（見送り・次の pass）が要り、それが本 ADR の D3・D5 である。「忘れる」のではなく、pass・probe の単位で結果を持ち、tick は読むだけにする |
| **採用**: tick の外の SingleFlight の worker + 不明の判定 + 書き込みの門 + repo の事実の probe | §4 | tick の thread は DB の読み書きと結果の読みだけになり、NFS の git が分単位で返らなくても heartbeat・handoff・dispatch は進む。先例（ADR 2026-11-11 の try-lock・spawn_blocking、stranded_sweep の SingleFlight）と同じ形で、新しい列・migration・画面は要らない |

## 4. 決定

### D1. 原則: tick の thread は登録 repo に git を起こさない

tick loop の thread（`Supervisor::step` から `Dispatcher::tick` まで）は、登録 repo の path とその `.git` を共有する worktree に対して git を起こさず、
戻りを待たない。git は blocking worker（`spawn_blocking`）で走らせ、tick はその**結果**（DB の行、process 内の答え）だけを読む。結果が無ければ
その仕事を**見送り**、次の tick・次の pass に回す。見送りは失敗でも完了でもない（ADR 2026-11-11 の Busy と同じ）。

この task で当てる経路は 2 つ: (a) 配送の pass（D2〜D4）、(b) worktree の base の解決（D5）。trace (d) の残りは §7 に列挙し、同じ原則で後続の task が当てる。

### D2. 配送の pass は tick の外の SingleFlight の blocking worker

- `delivery::tick` を tick loop から同期で呼ぶ経路を消し、tick loop は `delivery::spawn_pass(store, config, flight, writes, repo_facts)` を呼ぶ
  （`writes` は D4 の門、`repo_facts` は D5 の答えの世代を merge の後に進めるため）。`spawn_pass` は `single_flight::SingleFlight::try_begin`
  （`stranded_sweep` から daemon と配送が一方向に使う module へ移した同じ実装）で枠を取り、取れたら `spawn_blocking` で 1 回の pass を走らせ、
  その `JoinHandle` を返す。枠が取れなければ `None`。tick loop は handle を待たない（試験だけが await する）。
- 枠が取れない（前の pass が走っている）間は新しい pass を起こさない。tick は経過秒数を debug で、`[delivery]` の MERGE_TIMEOUT（600 s）を超えたら warn で
  1 行出す（`delivery pass still running`、`running_secs`）。
- pass を起こすのは役割が `active` の tick だけ（今と同じ）。`draining` の tick は起こさない。
- `bundled_checker()` の読みは今と同じく pass の先頭で 1 回。
- 配送の pass は dispatcher の `in_flight` に数えない（D4 で、draining の後の pass は何も書かないため、drain が待つ必要が無い）。

### D3. 読む git を Merging の取得より前に集め、結果を 0 成立／1 不成立／不明に分ける

**集める読み。** MergeQueued の行に対して pass が行う git の読みを、`State::Merging` を保存する CAS（`delivery.rs:664-665`）より前に 1 か所（`claim` の
材料 `Claim`）へ集める。対象は今の pass が Merging の前後に散らして読んでいるもの:

| 読み | 今の位置 | 今の失敗の扱い |
|---|---|---|
| `is_dirty`（`status --porcelain`、worktree ごと） | 前（`delivery.rs:639`） | `None` も Blocked「未コミットの変更」 |
| `rev-parse refs/heads/<default_branch>`・`refs/heads/<branch>`（`check_candidate`） | 前（`:249-250`） | `Err` → `rereview_before_merge` が `None` → merge_reviewed の失敗 |
| `merge-base --is-ancestor <target> <head>`（候補の無い行。`:272`） | 前 | `is_err()` → Fresh → merge_reviewed で再び読んで `[merge-base]` |
| 必須検査の照合（`ls-tree`・`show`・`rev-parse ^{tree}`。`check_required_evidence`） | 前（`:306-324`） | `Err` → 再 review の理由 |
| `merge-base --is-ancestor <base> <head>`（`validate_candidate`。`:441`・`:465`） | **後** | `Err` → Blocked `[merge-base]` → 局所修復 |
| `rev-parse refs/heads/<branch>`・`refs/heads/<default_branch>`（`:456-457`） | **後** | 同上 |
| `current_branch`（`merge_reviewed`、`:477`） | **後** | `Err` → Blocked `[merge-base]` |

Merging の後に残す git は、**状態を変える**もの（`merge --ff-only`）と、その直後の照合（`rev-parse HEAD`）、`push`（`has_remote` の `remote` を含む）だけ。

**分ける。** `task_ops::changes::run` の `CmdOutput` を次の 3 値に写す。

| 値 | 条件 | 意味 |
|---|---|---|
| 0 成立 | `timed_out == false` かつ `code == Some(0)` | 問いの答えが「はい」（ancestor である、ref がある、tree が読めた、作業ツリーが clean） |
| 1 不成立 | `merge-base --is-ancestor` だけ: `timed_out == false` かつ `code == Some(1)` | 答えが「いいえ」（ancestor でない）。git がこの意味で定義する exit |
| 不明 | `timed_out == true`、起動失敗（`None`）、上の 2 つ以外の exit（128 ほか） | 答えが得られていない。NFS の I/O error（`fatal: unable to read …`）も 128 で出るので、128 を不成立に数えない |

`status --porcelain`・`rev-parse`・`ls-tree`・`show` は「1 不成立」を持たない（0 以外は全て不明）。ref が無いことを示す `rev-parse` の 128 も不明にする。
これは今日「ref を読めない → `[merge-base]` の Blocked → 局所修復」になっていたものを変える契約の変更で、理由は 128 だけでは「ref が無い」と「NFS が
読めない」を分けられないこと。ref が本当に無い行は D3 の見える化（下）で人に届く。

**不明の扱い。** `Claim` の読みのどれかが不明なら、その行は**書かない**。`MergeQueued` のまま次の pass に回し、Merging の行を残さない。pass は
`task_id`・読みの引数・区別（timed_out／spawn／exit code）を warn に 1 行出す。行の `updated_at` から 1 時間を超えて不明が続く行は、受信箱に notice を 1 件
（source_key は `delivery-unknown:<task_id>`。重複は source_key で止まる）出す。notice は DB への書き込みなので D4 の門の中で行う。
**実装の注（2026-12-14）**: この notice は実装していない。`Delivery` に `updated_at` が無く、足すと DB の変更になり、この task の「DB・config の変更なし」の
範囲を超えるため。不明の行は warn の log だけで MergeQueued のまま残る。`is_dirty` の `None` も今は Blocked「未コミットの変更」のまま（不明に統一していない）。
どちらも §7 の後続に回した。

**0 と 1 の判定は今のまま。** `Claim` の材料に 不明 が無ければ、今と同じ順で判定する: 作業ツリーが dirty → Blocked「未コミットの変更」。
`check_candidate` が Stale → 再 review。必須検査の証跡が合わない → 再 review。候補の無い行で target が head の ancestor でない（exit 1）→ 今と同じく Fresh
のまま進み、`validate_candidate` 相当の照合で `[merge-base]` の Blocked → 局所修復（`RepairClass::MergeBase`）。`base`→`head` が ancestor でない（exit 1）・
branch の HEAD が `head` と違う・target が `base` と違う・既定ブランチが checkout されていない → `[merge-base]` の Blocked。全て成立なら Merging の CAS へ進む。
`on_main`（`releases.rs`）・差し戻し・blocked の判定の意味は変えない。

**Merging の後の git が打ち切られたとき。** `merge --ff-only` が打ち切り（`timed_out`）または起動失敗なら、行を Blocked にし、detail の接頭辞を
`[merge-timeout] ` にする。`classify_delivery_failure` は `[merge-base] ` と `cargo-fmt-check` だけを局所修復に回すので、`[merge-timeout]` は局所修復に
**回らない**。repair の WU が rebase をしても merge の打ち切りは直らないからである。取り込み後の照合（`rev-parse HEAD`）が打ち切られたときも同じ接頭辞で
Blocked にし、detail に「merge は返ったが照合できていない。`git -C <repo> rev-parse HEAD` が `<head>` なら人が再レビューを起こす」と書く。merge が exit 0 以外で
返った（ff できない・index.lock）ときは今と同じく `[merge-base]` の Blocked（局所修復の対象）。`push` の打ち切りは今と同じ（`push_error` に記録し `maybe_retry_push`
が 1 回だけ再試行する）。Blocked の受信箱の通知は今の経路のまま。

### D4. 書き込みの段と handoff の応答の排他（書き込みの門）

process 内に**書き込みの門**を 1 つ置く（`crates/celeris/src/` の直下の小さな module。依存は std だけ。`instance.rs` と `delivery.rs` の両方が一方向に使う。
`delivery.rs` が `instance::pid_alive` を使っているので、`instance` → `delivery` の依存は作らない）。門は `開 | 閉` と `書き込み中` を持つ。

- 配送の pass は、**行を書く直前**に `try_enter` で門を通る（`delivery_save`・`append_event`・`integration_put`・notice・`start_prepare` の全て）。
  MergeQueued → Merging の CAS から最後の保存（Preparing／Ready／Blocked）までの**書き込みの段**は 1 つの guard で持ち続け、その中で `merge --ff-only`・
  照合・push・`start_prepare` を行う。読み（D3 の `Claim`）は門の外で行う。門が閉じていれば pass は以降の行を書かず、merge も push もせずに終わる。
- `Supervisor::step` は `TickDecision::Drain` のとき、draining を書く前に門を `close_unless_writing` で閉じる。
  - 書き込みの段が持たれていれば閉じられない。この tick は draining を書かず、heartbeat だけ打って `Step::Stay` を返す。log に
    `handoff deferred: delivery write stage held`（`request_age_secs`・`held_secs`）を warn で出す。
  - 持たれていなければ門を閉じ、その後で `instance_set_role_if` の transaction で draining を書く（要求元の確認は ADR 2026-11-11 のまま）。transaction が
    draining を書かなかった（要求元が消えた）ときは門を開け直す。
- 門を閉じた後に走っている pass（読みの途中のもの）は、D4 の 1 項目目のとおり行を書かず merge・push もしない。SingleFlight の guard が外れれば pass は終わる。
  `draining` の tick は新しい pass を起こさない（D2）。
- これで、新 active が見る `Merging` の行は今と同じく**中断**（旧 process が書き込みの段の途中で死んだ）だけを意味する（`delivery.rs:753` の
  Blocked「取り込み処理が中断しました」は変えない）。handoff の経路で Merging の行が残ることは無い。`lease-single-holder`（active は 1 つ）は、draining を書く
  順序を「門を閉じる → draining」に固定することで保つ。
- **handoff の遅れ（名目の値と、上限が無くなる条件）。** 書き込みの段の長さの名目の値は `MERGE_TIMEOUT`（600 s）+ 照合の 20 s + `PUSH_TIMEOUT`（120 s）+
  `start_prepare` の起動で、およそ 740 s。この間 handoff の要求は応えられず、promote.sh（60 s で諦める）は失敗する。本番の運用はこれを前提に「配送の merge が
  走っている間は promote を待つか、やり直す」とする（`agent-docs/progress/2026-12-13-tick-git-nfs-stall.md` の「本番への移行」に書いた）。heartbeat は
  この間も毎 tick 進むので、promote.sh の `poll …/health` は旧 release の `role=active` を見続け、「heartbeat が止まった」とは区別できる。
  2026-12-14 に §16 で `changes::run` の SIGKILL の後の待ちに上限（`KILL_GRACE` 5 s）を足し、返らない子を切り離すようにした。書き込みの段の git が
  NFS の D state で SIGKILL でも回収できなくても、書き込みの段はおよそ 780 s（`git remote` の 20 s と、4 本の git の grace を含む）と `start_prepare` の
  起動で終わり、その後の最初の step で draining になる（§16）。

### D5. worktree の base の解決を tick の外へ（repo の事実の probe）

- **既存の worktree の base は marker が正本。** `task_workspaces_for` は、task の worktree の marker（`task_ops::workspace::read_marker` の `repos[].branch`・
  `base`）が読めるならそこから `LocalWorktree.base` を作り、`is_git_repo`・`resolve_base` を呼ばない。review・統合・完了処理からの 30 件以上の呼び出し
  （trace (b)）は worktree が既にあるので、git を呼ばなくなる。base を切った後に再解決した値は使われていないので、挙動は変わらない。
- **初回の dispatch の base は probe の答え。** marker が無い（まだ worktree を切っていない）task の dispatch で要る問いは、repo ごとの
  `is_git_repo`（`rev-parse --git-dir`）、`refs/heads/main` の sha、current release の sha の `^{commit}` と `main` との ancestor 関係（ADR-0041 D1 の規則。
  `resolve_base` の中身）、木の子なら `tree.base_commit` が repo にあるか（`integration::commit_in`）と `refs/heads/celeris/<parent_id>` の sha（ADR-0079 D6）。
  これらを repo ごとの **probe**（`spawn_blocking` の blocking worker、repo の path ごとに SingleFlight）が答え、dispatcher は process 内に repo ごとの
  最後の答えと観測時刻を持つ。
- **tick は答えを読むだけ。** `dispatch_one` は答えがあればそれで base を決めて worktree を切りに進む（`ensure_blocking` は従来どおり run の future の
  `spawn_blocking`）。答えが無い・問いが足りない（新しい子 task の base_commit）なら、その task をこの tick は**見送り**、probe に問いを足して起こす
  （走っていれば次の完了後）。見送りの理由は `dispatch_ready` の既存の skip の log と同じ形で `repo_facts_pending` と出す。`report.idle` には数えない
  （見送りは仕事が残っている状態）。
- **鮮度。** 答えは「最後に観測した main」であり、main が進んだ直後の dispatch は 1 回の probe の分だけ古い base を使いうる。これは許容する: base が main より
  数 commit 古くても、review 前の同期（`sync_onto_target`）と統合が target へ合わせる。自分の process が main を進める配送の merge（D3・D4 の書き込みの段）は
  その repo の答えを捨て、次の dispatch で probe を起こす。probe は、tick が問いを持っている repo について、前の probe が終わってから次の tick で起こす
  （需要が無い repo には起こさない。今日の「dispatch のたびに 2〜3 本」より少ない）。
- 答えが「git repo でない」なら従来どおり共有の workspace に倒す（`task_workspaces_for` の `None` の分岐は変えない）。probe の git が打ち切られた・返らない間は
  答えが無いだけで、`None`（共有に倒す）にも `HEAD` への fallback（`local_worktree.rs:390-395`）にもしない。誤った base から worktree を切らない。
- `resolve_base` の規則（ADR-0041 D1）と `worktree_base_for` の子の規則（ADR-0079 D6）は probe の中にそのまま移す。判定は変えない。
- probe の git は上限つきで起動する（上限なしの `Command::output()` は消す）。打ち切りは「答え無し」。**実装（2026-12-14）**: crate が互いに依存しないので
  `task_ops::changes::run` ではなく task-worker の `local_worktree::git_within` を使う（probe の読み `probe_read` は 30 s、worktree の作成などの `git()` は 300 s）。
  二つの上限つき起動は §19 で `changes::run` の 1 つにした（`local_worktree` の git は `changes::git_with_env` を通る）。不在は git が不在と証明したときだけ（§13）。pending を欠落・非 git に畳まない規則は回収と Cargo の
  checkout の選択にも当てた（§12）。`resolve_base` は本番の呼び出し元が無いまま残っている（§7）。

### D6. dispatcher の `task_ops::delivery::begin` と、変えないもの

- trace は `review_spawn.rs:722` → `task_ops::delivery::begin`（`crates/task-ops/src/delivery.rs:353-368`。`resolve_default_branch`・`rev-parse` ×2・
  `merge-base --is-ancestor <head> <base>`、各 10 s）が review の完了処理（drain_completions）から tick の thread で同期に走ることを確かめた。この task では
  **変えない**。理由: 行を作る前の読みで Merging を残さず、上限は 10 s × 4 本で短い。ただし打ち切りを `RefsUnresolvable`・`NoCommits` の skip（配送を
  始めない報告）にしているのは D3 の「不明」の規則に反するので、§7 の後続に挙げる。
- `task-api`（`handlers/tasks.rs` の `release_contains`）と `task-ops/src/stranded.rs` の `release_contains` は spawn_blocking の上で走り tick を塞がない。
  変えない（設計 review への申し送りのとおり）。
- `releases.rs` の `on_main` と release の判定、`delivery.rs:1047-1051` の `close_promoted_prepare_failure` の判定は変えない。後者の git の読みは D3 の分類を
  使い、不明なら何も書かない。

### D7. 試験の方針

時間依存は [testing.md](../guides/testing.md) の方法 2（出来事待ち）と方法 4（試験専用の遅延フック）で決定的に作る。実時間の sleep に頼らない。

- **返らない git の fake。** `dagbench_process.rs` と同じく、試験専用の `git` の台本を `PATH` の先頭に置く。台本は引数に `merge-base`（または試験が指定する
  副命令）を含むときだけ、試験が作る FIFO か印の file が現れるまで `read` で止まり、それ以外は本物の git（`PATH` の次）に委ねる。止まる・開けるは試験が決める
  （gate）。これで「NFS で返らない git」を CPU を使わず、時間に依らず作る。
- **接頭辞 `tick_git_stall_`**（`crates/celeris/tests/instance_handoff.rs` か同じ dir の新しい file。daemon を本物の tick loop で動かす）:
  - `tick_git_stall_heartbeat_and_handoff_progress_while_worktree_base_git_blocks`: 登録 repo を持つ ready な task を置き、fake git で `merge-base` を止めた
    まま旧 release の daemon を動かす。新 release の daemon が handoff を要求する。出来事待ちで (a) 旧 instance の `heartbeat_at` が tick 間隔の中で進み続ける、
    (b) 旧が `draining`、新が `active` になる、ことを確かめる。直す前の code では旧 daemon の tick が `resolve_base` で止まり heartbeat が進まないので、
    上限つきの待ちで**決定的に落ちる**（repro の unit は、この落ちる commit と exit code を進捗に記録する）。終わりに gate を開けて片付ける。
  - `tick_git_stall_dispatch_sees_other_repo_while_one_repo_git_blocks`: 2 つの repo のうち 1 つの git だけを止め、もう 1 つの repo の task が dispatch されること。
  - `tick_git_stall_handoff_waits_for_the_write_stage_then_drains`: 配送の書き込みの段（fake git で `merge --ff-only` を止める）を持つ間は handoff の要求に
    draining を書かず heartbeat が進むこと、gate を開けると merge が終わって draining になること。
  - `tick_git_stall_pass_after_close_writes_nothing`: 門を閉じた後の pass が `deliveries` の行を書かない（行の `updated_at` と state が変わらない）こと。
  - 門の単体試験（`crates/celeris/src/<門の module>/tests.rs`）: 書き込み中は閉じられない、閉じた後は入れない、guard の drop で閉じられる、
    draining を書けなかったときの開け直し。
- **接頭辞 `delivery_git_unknown_`**（`crates/celeris/src/delivery/tests.rs` か同じ dir の新しい file。`tick_with` を直接呼ぶ）:
  - `delivery_git_unknown_timeout_keeps_merge_queued_and_writes_no_merging_row`: fake git が `merge-base` で止まる。`tick_with` に試験用の短い上限を
    注入（引数。`OnceLock` や env は使わない）して打ち切りを作り、行が `MergeQueued` のまま・`updated_at` が変わらない・`Merging` の行が一度も書かれない
    （`delivery_save` の呼び出しを数える、または行の履歴）ことを確かめる。
  - `delivery_git_unknown_exit_128_is_unknown_not_not_ancestor`: fake git が `merge-base` で exit 128 を返す。行は書かれない。
  - `delivery_git_unknown_exit_1_still_blocks_with_merge_base`: fake git が exit 1 を返す。今と同じ `[merge-base]` の Blocked と `RepairClass::MergeBase`。
  - `delivery_git_unknown_merge_timeout_blocks_without_local_repair`: `merge --ff-only` で止めて打ち切る。Blocked の detail が `[merge-timeout]` で始まり、
    `classify_delivery_failure` が `None`（repair の WU が作られない）。
  - `delivery_git_unknown_persisting_unknown_raises_one_notice`: `now` を注入して 1 時間後の pass で notice が 1 件、さらに次の pass でも 1 件のまま。
- **既存の試験**: 0・1 の判定の試験（`delivery/tests.rs`・`health_*_tests.rs`・`prepare_failure_inbox_tests.rs`）は変えずに通す。「ref を読めない → `[merge-base]`」を
  固定している試験があれば、D3 の契約の変更（128 は不明）として書き換え、理由をこの ADR で示す。
- **実装の注（2026-12-14）**: 上の `tick_git_stall_pass_after_close_writes_nothing` は `tick_git_stall_handoff_closed_pass_preserves_delivery_and_git` と
  `tick_git_stall_handoff_reading_pass_cannot_write_after_draining` の名で入れた。`delivery_git_unknown_persisting_unknown_raises_one_notice` は D3 の notice が
  未実装なので無い。実際の試験と不変条件の対応は §6。
- **既存の試験が検出できない理由**: 既存の試験はどれも速い local の git を使い、tick の中の git を止めない。handoff の試験（`instance_handoff.rs`）は repo を
  持たない task で handoff を確かめる。

## 5. git が返らない間と結果が出た後の挙動

| 経路 | git が返らない間（分単位） | 結果が出た後 |
|---|---|---|
| heartbeat（`Supervisor::step`） | 毎 tick 進む（tick の thread は git を待たない） | 変わらない |
| handoff の要求 | 書き込みの段が無ければ同じ tick で draining。段があれば段が終わるまで遅れ（名目およそ 740 s。段の git が D state で SIGKILL でも回収できなくても、およそ 780 s で切り離して段を終える。D4・§16）、理由を warn | 段が終わった次の tick で draining |
| dispatch（`dispatch_ready`） | base の答えが無い repo の task は見送り（`repo_facts_pending`）。他の repo・repo を持たない task は進む | 答えが届いた次の tick で dispatch |
| 配送の pass | 走っている pass は返るまで続く。新しい pass は起こさない。行は書かれない（Merging を残さない） | 不明なら行を書かず次の pass。0・1 なら今と同じ判定 |
| 配送の merge（書き込みの段） | 600 s で打ち切り → `[merge-timeout]` の Blocked（局所修復に回さない）。その間 handoff は遅れる | ff 成功なら Preparing／Ready、exit 0 以外なら `[merge-base]` の Blocked |
| release の判定（`on_main`・差し戻し・blocked） | 変えない | 変えない |

## 6. 不変条件と確かめ方

| 不変条件 | 確かめる試験 |
|---|---|
| tick の thread は配送と base の解決で登録 repo に git を起こさない | `tick_git_stall_heartbeat_and_handoff_progress_while_worktree_base_git_blocks`、`tick_git_stall_dispatch_sees_other_repo_while_one_repo_git_blocks`、`tick_git_stall_delivery_read_allows_heartbeat_handoff_and_dispatch`（repro の 3 件。FIFO で git を止める） |
| 打ち切り・起動失敗・その他の exit は行を書かず Merging を残さない | `delivery_git_unknown_timeout_keeps_merge_queued_and_writes_no_merging_row`、`delivery_git_unknown_exit_128_is_unknown_not_not_ancestor` |
| 0・1 の判定（on_main・差し戻し・blocked・`[merge-base]` の局所修復）は変わらない | `delivery_git_unknown_exit_1_still_blocks_with_merge_base` と既存の delivery の試験 |
| Merging の後の打ち切りは局所修復に回らない | `delivery_git_unknown_merge_timeout_blocks_without_local_repair` |
| draining の後の旧 process は配送の行を書かず merge・push もしない（`lease-single-holder`） | `tick_git_stall_handoff_closed_pass_preserves_delivery_and_git`、`tick_git_stall_handoff_reading_pass_cannot_write_after_draining`、門の単体試験 `tick_git_stall_handoff_gate_excludes_writes_and_can_reopen` |
| 配送の pass は同時に 1 本で、pass が返れば枠を返す（D2） | `tick_git_stall_spawn_pass_admits_one_pass_per_flight_while_git_blocks` |
| probe の答えが無い・不明な task は誤った base で dispatch しない（D5） | `tick_git_stall_base_probe_unknown_main_never_falls_back_to_head`、`tick_git_stall_base_probe_unreadable_ref_is_unknown_not_absent`、`tick_git_stall_repo_invalidation_rejects_an_inflight_answer`、`tick_git_stall_probe_plan_uses_the_root_selected_when_dispatch_pins` |
| 書き込みの段を持つ間は draining を書かず heartbeat だけ打つ | `tick_git_stall_handoff_waits_for_the_write_stage_then_drains`、`tick_git_stall_handoff_write_stage_keeps_heartbeat_then_closes_writes` |
| dispatcher が repo facts の答えを待つ間、dagbench の drive は静止と数えず、制御 process を落とさない（§15） | `dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read`（FIFO で probe の git を止める）、`tick_git_stall_repo_pending_reads_are_unanswered_running_flights`、`tick_git_stall_repo_pending_reads_wait_wakes_on_completion` |
| 配送・task の状態の正本は DB（門と cache は導出値） | 門・cache を失っても（process 再起動）行から再開できる: 既存の `Merging → Blocked（中断）` の試験 |

## 7. 範囲外・後続（同じ原則で後続の task が当てる）

- trace (d) の残り（2026-12-14、§17 で中止・終端の作業場所の片付けと評価 run の試行の worktree の片付けを、§18 で review の起動の前の target 同期を移した。残りの表は
  `agent-docs/progress/2026-12-14-tick-git-offtick-units.md`）: `ensure_blocking`（worktree add/prune）、`dispatcher/workspaces.rs:325,502,504`、`dep_integration.rs:171`・`stranded.rs:575`・
  `changes.rs:439-471`（`integration_wait`）、`wu_base.rs`、`task-dispatch/src/integration.rs`（`rev_parse`・`merge-base`・commit。上限なし）、
  `worker_finish.rs` の `repair_git`、`review_spawn.rs` の `sync_onto_target` ほか、`stale_priority.rs`、`root_done_probe.rs`、`eval_trials.rs`、
  `health_review/policy.rs`、`host_maintenance.rs` の `cleanup_cancelled_worktrees`、`doc_gardener.rs`。どれも tick の thread で登録 repo か worktree の git を
  待つ。D1 の原則で、結果を使う単位（review の完了処理、段の統合、片付け）ごとに blocking worker へ移す。
- `task_ops::delivery::begin` の打ち切り → `RefsUnresolvable`・`NoCommits` の skip。不明を skip にせず、review の完了を「配送の開始待ち」で止めて次の tick で
  やり直す形が要る（D6）。
- `task_ops::changes::run` の SIGKILL の後の待ち（`rx.recv()`・pipe の `join`）: 2026-12-14 に §16 で上限を足し、返らない子を切り離して
  pid と command を log に残すようにした。trace (c) の「NFS で D の git が SIGKILL で終わるか」は今も未確認（§16 はどちらでも上限が付く）。
- `releases.rs:251-280` の `git_status` の `kill` の後の `wait()`（tick の外）。
- repo の置き場（NFS）と host の設定はこの task の範囲外（task の目的のとおり。進捗の「提案」に書く）。
- 同時刻に D だった別の `git merge-base`（cwd 不明）の呼び出し元は未確認。
- D3 の残り（2026-12-14 の closeout で確認）: 不明が 1 時間を超えて続く行の notice（`Delivery` に `updated_at` が要り DB の変更になる）と、`is_dirty` の `None`
  を不明に統一すること（今は Blocked）。
- D5 の残り: `resolve_base`（本番の呼び出し元が無く、不明を `None` に畳む）の撤去、`RepoFacts::base_for` の `is_dir()` の stat 失敗を不明にすること、
  読めない `.git` と中身の空の `.git` を分ける規則（§13 の未解決）、merge の後の世代破棄を配送の pass から
  dispatcher の答えまで通して見る integration 試験（配線はコードで確認済み）。

## 8. 撤去するもの

- tick loop から `delivery::tick` を同期で呼ぶ経路（D2 の `spawn_pass` に置き換える）。
- `validate_candidate` の Merging の後の読み（D3 で前に集める。同じ問いを 2 回読む `check_candidate:272` と `validate_candidate:441/465` の重複も 1 つにする）。
- `rereview_before_merge` の「ref を読めない失敗は merge_reviewed に任せる（`None`）」分岐と、`is_dirty` の `None` を Blocked にする分岐（不明に統一）。
  前者は撤去した。後者は未撤去（D3 の実装の注、§7）。
- 既存の worktree に対して `task_workspaces_for` が毎回 `is_git_repo`・`resolve_base` を呼ぶ経路（marker が正本。D5）。
- `local_worktree.rs` の上限なしの `git()`（`Command::output()`）。probe の git は `changes::run` と同じ上限つきにする。
- 打ち切り・128 を `[merge-base]` の Blocked として固定している試験（あれば）。

## 9. 段取り（この task の計画との対応）

- `claim`（D3）: 読みを Merging の前に集め、3 値に分け、不明は行を書かずに次の pass へ。`[merge-timeout]`。不明の warn と 1 時間後の notice（notice は未実装。D3 の実装の注・§7）。
  試験 `delivery_git_unknown_*`。
- `repro`（D7）: 直す前の commit で落ちる `tick_git_stall_heartbeat_and_handoff_progress_while_worktree_base_git_blocks` を置き、commit の件名と exit code を
  進捗に記録する。fake git の gate は repro が作り、offtick が再利用する。
- `offtick`（D2・D4・D5）: 配送の pass を SingleFlight の blocking worker へ、書き込みの門、repo の事実の probe と marker を正本にする `task_workspaces_for`。
  repro の試験と `tick_git_stall_*` の残りを通す。
- D5 の範囲: child task `01M9RN5S1F6MTQVJC0ST06BZV8` の計画が、D5 の実装に要る次の 6 path を expected_write_paths に明記して承認し、子の計画の
  scope check にも含めた。旧leaf の scope check が拒んだのはこの 6 path で、D5 の owner（`repo_facts`・`local_worktree`）とその配線・計時の撤去・試験である。
  実装は別の owner に移していない。旧 §9 の「D5 を足す replan は人に回す」は、人の決定 replan-both とこの承認で解決し、人の決定を待つ項目は残っていない。
  - `crates/task-dispatch/src/dispatcher.rs`
  - `crates/task-dispatch/src/lib.rs`
  - `crates/task-dispatch/src/phase_timing.rs`
  - `crates/task-dispatch/src/repo_facts.rs`
  - `crates/task-worker/src/local_worktree.rs`
  - `crates/task-worker/src/local_worktree/tests.rs`
- `closeout`（2026-12-14 に実施）: 「本番への移行」に、DB・config の変更が無いこと、昇格後に確かめること（`slow tick` の `dispatch_ready.workspaces.worktree_base` が消えること、
  `delivery pass still running` と `handoff deferred` の warn の出方、heartbeat の遅れ、`repo_facts_pending` の見送りの log）、配送の merge 中の promote の
  扱い（D4 の名目の値と、上限が無くなる条件）を書く。task 01M9SF7CEZETH07YRME1Q881YS の unit `record` が、人が実行する確認のコマンドと確認方法、
  740 s が保証でないこと（D4）を進捗の「本番への移行」に書いた。

## 10. 実装状況

2026-12-13、offtick の実装を旧leafから新child taskへ引き継いだ。
- 配送は `delivery::spawn_pass`、書き込みの排他は `delivery_writes::DeliveryWrites`。`SingleFlight` は daemon と配送が一方向に使う module へ移した。
- D5 の cache は `task_dispatch::repo_facts::RepoFacts`。repo ごとに 1 本の blocking probe を持ち、問いと観測時刻を記録する。
  `local_worktree::probe_base` が従来の base 選択を担い、起動失敗・timeout・未定義の exit を不明にする。読みの上限は 30 秒。
  kill 後に子が返らない間も probe の枠を保持し、同じ repo に新たな probe を増やさない（§19 で、起動は §16 の切り離しに揃え、この性質は
  切り離した git が残る repo に `RepoFacts` が probe を起こさない形で保つ）。
- `dispatch_one` は通常の worker と統合・最終 review の分岐に入る前に probe の完了を確認する。不明を「worktree なし」として統合を完了させないため。
  既存 worktree の marker は source と dir が現在の設定に合うものを採用する。承認済み docs reconciliation の branch も marker を正本とし、
  付属の plan file を消しても branch を再計算しない（D5 の既存 worktree の契約）。
- 配送の ff の終了時に該当 repo の cache 世代を更新する。以前の世代で開始した probe の答えも捨てる。
- 2026-12-14 の closeout で確認した最終の状態（基準 `git merge-base HEAD main`）:
  - 撤去した経路: tick loop の同期の `delivery::tick`、既存 worktree の base の毎回の git 再解決（marker が正本）、`local_worktree` の上限なしの `git()`、
    fixture の 2 ms の sleep poll（`wait_for_repo_facts`・`handoff_pass_tests`）、continuation の 1 tick 即時起動の仮定、campaign の git shim と `git_probe` の role。
  - 旧 offtick の一括試験の失敗（task-dispatch 244 件・campaign 1 件）と途中で増えた 11 件は、owner 別の unit（§11〜§14）で直した。
    closeout の `test-affected.sh` は 6591 件全て成功・失敗 0 で、旧 256 件は全て今の試験一覧にあり ignored でない。件数・分類・owner は
    [offtick 記録](../progress/2026-12-13-tick-git-nfs-stall/offtick.md) に集約した。
  - 未実装の残り（D3 の notice・`is_dirty`、D5 の `resolve_base` ほか）は §7。

## 11. probe-events: 完了の出来事待ち（2026-12-13）

実装前 brief:
1. 原因: 非同期 probe 後の fixture が sleep poll し、完了と次の query の準備の関係を表せていない。旧244件の全原因は未分類。
2. owner: `repo_facts::Flight` が publish と drop を管理し、`dispatcher/tests/hooks` が試験の準備を管理する。
3. 再利用: `try_task_workspaces_for` と `base_for` の既存 query/世代照合を再実行する。新たな base 選択は実装しない。
4. 採用: RepoFacts に完了の連番と Condvar を持ち、Flight の drop が枠を解放した後に通知する。待機側は読みの前に連番を取得し、読みと待機の間の通知も取り逃さない。同期 fixture は既存の blocking probe を待つだけで、同期 git は実行しない。
5. 追加: process 内の完了連番と通知。task 状態ではなく、答えの正本にもならない。fallback・port・切替は無し。試験用の待機関数は既存 tests/hooks に置く。
6. 撤去: `wait_for_repo_facts` の2ms sleep poll。既存の30秒上限は失敗時の診断だけに使い、延長しない。
7. 不変条件: publish 前は不明、世代破棄で枠を解放しない、drop 後に query と世代を再確認する。完了通知は結果の成功を意味しない。既存の世代試験に加え、読みと待機の間の完了、複数待機者、異なるquery・世代の再確認を決定的に試験する。既存試験は通知を持たず、この競合を検出できない。

## 12. dispatch-fixtures: 回復と Cargo 入力の pending（2026-12-13）

D5 の「不明は欠落でも非 git でもない」を、結果の回収と Cargo target の checkout 選択にも当てる。

実装前 brief:
1. 原因: 再起動直後の `task_workspaces_for` は probe の pending を `None` へ畳む。lease・WU の回収が誤った plain path から `result.json` を探し、保存済みの結果を欠落とみなして requeue する。祖先の checkout を探す Cargo target の選択も、祖先の pending を「checkout が無い」とみなす。
2. owner: `dispatcher::leases::reclaim_expired_leases`、`dispatcher::work_units::reconcile_parallel_tasks` と `take_over_handed_off_checks`、`dispatcher::workspaces::cargo_target_fallback` と `dispatch_run::dispatch_one`（architecture-map の dispatcher と作業場所の行）。
3. 再利用: `try_task_workspaces_for` の pending／`Ok(None)`／worktree の区別、SQLite の lease・WU・run の行、既存の結果 file と祖先の探索。
4. 選択: pending ならその task の回収・dispatch をこの tick は見送り、次の tick で同じ query を読み直す。同期の git・sleep・timeout の延長、fixture の事前準備だけで製品の欠陥を隠す案は採らない。
5. 追加: 既存の `cargo_target_fallback` の戻り値を `CargoTargetInput`（`Result<Option<CargoTargetFallback>, ()>`）にする。永続の状態・fallback・port・config は足さない。
6. 撤去: 回収の候補と祖先の checkout の pending を欠落として進む経路。dispatch_one の中の「Remote でなく先頭が git でない」の判定（`cargo_target_fallback` の `Ok(None)` に移した）。0/1 の base の選択と非 git の `Ok(None)` の意味は変えない。
7. 不変条件: lease-single-holder、SQLite が正本、events は追記専用、保存済みの結果を回収して run を重ねないこと、祖先の Rust checkout への target の結び付け。生きている run・検査・統合の lease の延長は従来の判断を先にし、回収の書き込みの前で probe を確かめる。既存の回収と target_env の試験が不具合を検出する。probe pending の間に何も変えないことは、既存の回収の試験に「初回の query は必ず pending を返す」性質で決定的に加えた。

決定:
- dispatch と回収はどちらも「task の repo と、要るなら祖先の Rust checkout の repo の事実がそろっている」を要求する。この条件の正本は `Dispatcher::cargo_target_fallback` 1 つにする。`Err(())` が pending、`Ok(None)` が Remote か先頭が git の repo（その worktree に target を結び付けるので代わりは要らない）、`Ok(Some(_))` が代わりの checkout（`SharedPath`・`Ancestor`・`Missing`・`NotRust`）。`cargo_target_repo` も同じ答えから作る。
- 呼び出し側は成否だけを見る: `dispatch_one` の入口（`repo_facts_pending` の debug log）、root を固定した後・lease を取る前の読み（`Ok` の値をそのまま run の `cargo_target_fallback` に渡す。lease を取った後に読み直して pending を `None` に畳む経路を残さない）、`reclaim_expired_leases`・`reconcile_parallel_tasks`・`take_over_handed_off_checks` の既存の見送り条件。
- 共通の判定を Dispatcher の新しい method や別の free 関数にしない（Dispatcher の method 数と dispatcher module の本体の行は repo health の既存の超過で、増やすと worsened になる）。既存の method の戻り値を広げ、別の判定の写しを消す。共通 interface に呼び出し元だけの hook を足さない。
- D6 の `task_ops::delivery::begin`、task-api、`task-ops/src/stranded.rs`、DB・config は変えない。本番の操作は無い。

## 13. base-contract: probe の「不在」は git が不在と証明したときだけ（2026-12-14）

D5 の「不明は `None`（共有）にも `HEAD` への fallback にもしない」を、本物の git の終了コードに合わせる。

実装前 brief:
1. 原因: 本物の git の `rev-parse --verify --quiet <ref>` は、ref が無いときも、loose ref が読めない（EACCES・EIO）・中身が壊れているときも exit 1 を返す（git 2.48.1 で確かめた。packed-refs が読めないときだけ 128）。`probe_base` は exit 1 を「不在」とみなしていたので、読めない `refs/heads/main` を「main が無い」として `HEAD` に倒し、HEAD も同じ ref を指せば `Ok(None)`（共有の workspace）に倒していた。既存の試験 `tick_git_stall_base_probe_unknown_main_never_falls_back_to_head` は fake の git が 128 を返す場合だけを見ており、本物の git のこの経路を検出できなかった。
2. owner: `task_worker::local_worktree::probe_base`（architecture-map の「tick 外の repo base 解決」）。
3. 再利用: 既存の `probe_read`（30 秒の上限つき）・`probe_revision`・規則の順序（ADR-0041 D1・ADR-0079 D6）。dispatcher 側の `repo_facts` の Err の扱い（答え無し → 見送り）はそのまま使う。
4. 採用: ref の不在は `git show-ref --exists <ref>` の exit 2 で確かめる（0 = ある、2 = 無い、1 = 引けない）。`rev-parse` が 1 を返したときだけ追加で 1 回起こし、main がある通常の経路の git の本数は変えない。HEAD は `symbolic-ref --quiet HEAD` で指す ref を得て同じ確かめ方をする（detached なら HEAD 自身）。stderr の文言で IO 失敗を見分ける案は、git の版と locale に依るので採らない。
5. 追加の状態・分岐・fallback・port・config: 無し。3 値（答え・不在・不明）の判定を正しくしただけ。
6. 撤去: `refs/heads/main`・親の branch・HEAD の exit 1 をそのまま「不在」とする扱い。
7. 不変条件: 不在と証明できない ref は不明（Err）になり、dispatcher は見送る。不在と証明できたときの答え（main・current・HEAD・Parent・未 commit の `Ok(None)`・plain の `Ok(None)`）は変えない。試験は `local_worktree::tests::tick_git_stall_base_probe_*`。

決定と制約:
- `show-ref --exists` は git 2.43 以降にある。古い git では exit 129 になり、main が無い repo の base は不明として見送られる（warn の log が出る）。本番 host の git は 2.48.1。
- 残る制約: commit の peel（`<sha>^{commit}`。木の子の `base_commit` と本番の current）は exit 1 を「この repo に無い」とする規則のまま。git に object の 3 値の問い合わせが無いため。object が読めないときは親の branch・main に倒れうる（以前から同じ）。
- 残る制約: 読めない `.git`（chmod 000）も git は plain の dir と同じ「not a git repository」と報告し、`Ok(None)`（共有）になる。「`.git` があれば不明」とする案を試したが、中身の空の `.git` の dir（git が repo と認めない。この host の `/tmp/.git`）も不明になり、`/tmp` を workspace に使う dispatcher の fixture が 30 秒待って落ちた。IO の失敗と不正な `.git` を分ける規則は別に決める（進捗の提案）。
- 範囲外で残すもの（進捗の提案に書く）: `repo_facts::RepoFacts::base_for` の `repo.is_dir()` の前置きは stat の失敗も `Ok(None)` にする。`resolve_base` は本番の呼び出し元が無く、不明を `None` に畳む（`lib.rs` の再 export と `task_repos/tests.rs` が使う）。`git_within` は `task_ops::changes::run` と同じ上限つき起動を別に持つ（crate が互いに依存しない）。

## 14. campaign-boundary: 待ちの run の終わりの停止点を SQLite の更新から取る（2026-12-14）

`crates/campaign/tests/dagbench_process.rs` の `recovery_notice_after_wait_stall_repro`（[ADR 2026-12-12-dagbench-notice-after-wait-stall](2026-12-12-dagbench-notice-after-wait-stall.md)
の再現）は、待ちの run の終わりの tx 1（`write_run_end`。WU の `blocked(cluster_jobs)` と wait 行）と tx 2（`run_index_finish`。`runs` の行を `waiting` で閉じる）の
間で control 1 を殺す。停止点は、その間に dispatcher の thread が `task_workspaces_for` から起こしていた `git rev-parse --git-dir` を捕まえる試験専用の
git（`PATH` の先頭の shim と `git_probe` role）だった。

実装前 brief:
1. 原因: D5 で既存の worktree は marker が正本になり、tx 1 と tx 2 の間の同期 git が消えた。間に残るのは store の読み書き・marker と台帳の file の読みだけで、
   campaign の code（stub の adapter・poller・ext の backend）も外部の process も呼ばれない。shim は発火せず、control 1 は最後まで走って exit 0 になる
   （`the git shim did not fire …; control 1 exited … 0`、nextest exit 100）。
2. owner: tx 1・tx 2 の順序は `task_dispatch::dispatcher::worker_finish`（高 risk class `worker-finish`）、その狭い試験境界は `TestHooks::halt_after_wu_transition`
   （`cluster_job_wait::wait_lost_run_end_continuation_carries_the_job_results_without_a_checkpoint` が同じ境界の回復を単体で固定する）。process を越えた再現
   （control の kill・通知の引き継ぎ・Tripwire の `lost_result_probe`）は campaign の試験 file が持つ。
3. 再利用: 旧 `git_probe` の SQL の条件（exp-uring の wait 行が `waiting`、その run の `runs` の行が `running`）、Tripwire の `park`（出来事を stdout に出して
   observer の SIGKILL まで進まない）、`Insurance::line`、`OwnedProc::kill`、SQLite の update hook と自動拡張（rusqlite の `auto_extension` と `ffi`）。
4. 比べた案:
   - 別の git の呼び出しを shim で捕まえる: tx 1 と tx 2 の間に git は残っていない。`rev-parse --git-dir` を戻すのは D1・D5 に反する。
   - `halt_after_wu_transition` を campaign から使う: `#[cfg(test)]` の `TestHooks` を cargo feature か公開の setter で `Dispatcher` と `CelerisSide` に出すことになり、
     共通 interface に 1 つの試験のための口と切替を足す。採らない。
   - 別 process から SQLite の lock・WAL の inotify・行の poll で間を捕まえる: tx 1 と tx 2 の間は約 15 ms で、捕まえるかは時刻と負荷で決まる。決定的でない。
   - marker を FIFO に替えて読みで止める: 製品の正本の file を試験が書き換え、tx 1 より前の読みでも止まる。採らない。
   - **採用**: control 1 の process の中だけで、SQLite の自動拡張（`sqlite3_auto_extension`）が開く全ての接続に update hook を置く。hook は `runs` の行の
     UPDATE のたびに、別の読み取り専用の接続で commit 済みの状態を読み、更新された行が「exp-uring の `waiting` の wait 行の run で、まだ `running`」の行なら
     `CONTROL_RUN_END_HALTED wu=… wait=… run=…` を stdout に出し、その thread を止める。試験はその行を読んでから control 1 を SIGKILL する。
5. 新しい状態・分岐・fallback・port: 製品には無し。試験の control の設定（`DAGBENCH_TEST_CTL` の JSON）に止める WU の key（`halt_run_end`）を足す。
   hook は control の role の process の中で、その key があるときだけ登録する。
6. 撤去: `write_git_shim`、`git_probe_role` と role `git_probe`、`DAGBENCH_GIT_PROBE_DB`、control 1 の `PATH` の書き換え、shim を停止点とする説明と assert の文。
7. 不変条件: kill の時点で tx 1 は commit 済み（WU は `blocked(cluster_jobs)`、wait 行は `waiting`）、`runs` の行は `running`、tx 2 は commit されていない。
   control 2 の continuation は job の結果を受け取り、同じ論理 job に新しい wait を開かない（Tripwire の `lost_result_probe`）。全ての通知が ack される。

決定と理由:
- 停止点は「tx 1 の commit の後に、対象の run の `runs` の行を変える最初の文」。update hook は dispatcher の thread の `sqlite3_step` の中で、文が終わる前・
  commit の前に同期で呼ばれる。hook が戻らない限り tx 2 は commit されない。hook が読むのは別の接続の commit 済みの状態なので、tx 1 の中の UPDATE では
  wait 行がまだ見えず止まらない。判定は行と状態だけで決まり、時刻・負荷に依らない。
- 旧 shim は tx 1 の後の最初の `rev-parse --git-dir`（`kb_use` の前）で止めた。新しい停止点は同じ区間の終わり（`run_index_finish` の UPDATE）にある。どちらも
  kill の後の DB は「wait 行は `waiting`、`runs` の行は `running`、`WorkerFinished`・`CheckpointSaved` が無い」で同じ。区間の中の他の書き込み（write-set・
  決定の要求）はこの scenario では無い。
- 止める run は出来事の行が名指しし、試験は kill の後に DB の wait 行と run の行がその id と一致することを確かめる。
- 検出力: tx 1 と tx 2 が 1 つの transaction になる（dagbench-notice ADR §2 の A）と、commit 済みの状態に「wait 行は `waiting`、run は `running`」が現れず
  hook は止めない。control 1 は最後まで走り、試験は「境界に届かずに終わった」で落ちる（旧 shim の「発火しなかった」と同じ）。そのときは停止点が無くなったことを
  試験の契約として書き直す。
- 自動拡張は process 全体に効く。control の role は試験 binary を role ごとに起こし直した専用の process なので、他の試験と observer の接続には置かれない。
- D6 の `task_ops::delivery::begin`、task-api、`task-ops/src/stranded.rs`、DB・config、製品の code は変えない。

## 15. gate-fix: dagbench の drive と repo facts の読み（2026-12-14）

release gate（配送 prepare の cargo-test）で `celeris-campaign::dagbench_fault runner_stop_is_distinguished_from_control_stop` が `restarts: 2`（期待は 1）で
落ちた。原因と再現は `agent-docs/progress/2026-12-13-tick-git-nfs-stall/gate-flake.md`（gate-repro）に書いた。要点: D5 で初回の dispatch の base は
repo facts の読み（blocking worker の git）の答えになり、答えがそろうまで `dispatch_one` は `repo_facts_pending` で見送る。dagbench の drive
（`crates/campaign/src/dagbench/celeris_side.rs` の `quiescent`）はこの読みを数えないので、読みが tick 3 回分（`QUIESCENT_TICKS = 3`、間隔
`TICK_GAP = 10 ms`）より遅いと静止とみなし、次の出来事が無いので `check_stall` が `stuck: …` の Err を返す。制御 process は非 0 で終わり、runner が
再起動して `restarts` が 1 つ増える。gate は 12 並列で git の起動が遅れたときだけ落ちた。

実装前 brief:
1. 原因: drive の静止判定が、dispatcher が答えを待っている repo facts の読みを知らない。症状は dagbench の制御 process の余分な再起動に出る。
2. owner: 静止の判定は `CelerisSide::quiescent`・`drive`（campaign）。読みが答えを待っているかの事実は `task_dispatch::repo_facts::RepoFacts` が持つ。
3. 再利用: `Dispatcher::repo_facts()`（既存の公開の口）、`RepoFacts` の `Entry.running`・`answers`、完了の連番と Condvar（`completed`、§11）、
   gate-repro の再現の試験。
4. 選択: `RepoFacts` に読み取り専用の口を 1 つ足し、drive はそれが「読みが走っている」と答える間は静止と数えず、tick の間隔の待ちを読みの完了の通知で起きる待ちにする（下の決定）。
   退けた案は下に書く。
5. 新しい状態・分岐・fallback・port: 製品の状態は無し。`RepoFacts::pending_reads`（スナップショット `PendingReads` を返す）と
   `PendingReads::is_pending`・`PendingReads::wait` を足す。どれも既存の field を読むだけで、flight を起こさず、cache・世代・枠を変えない。drive は
   静止の判定に `is_pending` を 1 つ足し、tick の間の sleep を `wait` に替える。
6. 撤去: 無し（置き換える旧い仕組みが無い）。gate-repro が一時に試した `Dispatcher::in_flight` への加算は commit していない。
7. 不変条件: dispatcher が答えを待つ読みが走っている間、drive は `stuck`・`stalled` を返さず、答えがそろえば同じ制御 process が完走する。本当に止まった状態
   （答えを待つ読みも、`waiting` の wait も、次の出来事も無い）では今までどおり `stuck`・`stalled` を返す。dispatch の判定・base の解決・cache・
   `QUIESCENT_TICKS`・`TICK_GAP` は変えない。

決定:
- **「答えを待つ読み」の定義。** `RepoFacts::pending_reads` のスナップショットは、ある repo の flight が走っていて（`Entry.running`）、その repo に観測の無い
  query（`answers` の値が `None`）があるとき `is_pending` が真になる。これは dispatcher が見送る条件（`get` が `None` を返す）のうち、走っている読みが答えを変えうる場合に当たる。
  - 観測のある query の再読み（`get` は tick ごとに flight を起こし直す）は数えない。dispatcher は cache の答えで進むので、待っていない。数えると、答えを
    持ったまま別の理由（admission の Wait など）で見送られる task がある間、drive は静止しなくなり、論理時計が進まず壁時計の上限まで回る。
  - 不明の観測（probe の `Err`）も観測として数える。git が答えを出せない repo は見送りが続くが、走っている読みが無ければ本当に止まった状態として `stuck` で落とす。
  - flight が走っていない間に積まれた query（`requested`）は数えない。読みは次の `get` で始まる。その task が容量で照合されない（`dispatch_ready` の
    容量の判定は `dispatch_one` より前）間に数えると、同じく論理時計が止まる。
- **drive。** 1 周ごとに `Dispatcher::repo_facts().pending_reads()` を 1 回読み、`is_pending` なら `quiescent` は静止の数え（`stable`）を 0 に戻す。tick の間の
  待ちは `PendingReads::wait(TICK_GAP).await`。`wait` は、読みが走っていれば完了の連番の Condvar を `spawn_blocking` で待ち（読みの完了の通知で先に起き、上限は今までと
  同じ `TICK_GAP`）、走っていなければ今までと同じ `tokio::time::sleep(TICK_GAP)` だけをする。待ち方は owner の `RepoFacts` 側に置き、drive は 1 行で呼ぶ。通知主導（`notices` がある）では、今までどおり受信の有界の待ち（`pump_notices`、上限 `MAX_RECEIVE_WAIT_MS`）が間隔を兼ね、
  読みの完了では起きない（完了は次の周回で見える）。
- `PendingReads` は `pending_reads` の中で、entries を読む**前**に完了の連番を控える。確かめた後・待つ前に flight が終わっても、`wait` はすぐ返る（§11 と同じ
  「読む前に購読する」）。`wait` が返っても答えがそろったとは限らないので、drive は次の周回で `pending_reads` を読み直す。
- 本番の daemon は `pending_reads` を呼ばない。tick・dispatch・heartbeat・handoff の挙動、DB・config は変わらない。

退けた案:
- **時間の閾値の引き上げ**（`QUIESCENT_TICKS`・`TICK_GAP` を大きくする、読みの上限を短くする）: どの値でも、負荷で git の起動がそれより遅れれば同じく落ちる。
  境界を動かすだけで、全ての静止の判定（本当に止まった状態の検出）も遅くなる。
- **dagbench の task から repo を外す**（git でない workspace にする）: dagbench は Celeris の本物の dispatch の経路を測る。D5 の見送りの経路を測定と試験から
  外すことになり、試験を弱める。
- **drive の側で base を先に読む**（tick の前に probe を同期に済ませる、cache を温める）: dispatcher の base の解決（ADR-0041 D1・ADR-0079 D6 の規則）を drive に
  写すことになり、同じ仕様を二重に持つ。drive の thread で git を待つことにもなる。
- **`Dispatcher::in_flight` に repo facts の flight を足す**（gate-repro が一時に試した形）: `in_flight` は draining の instance が手元の仕事を数える正本
  （`tick_loop` の `report.in_flight`）で、加えると本番の drain と handoff の挙動が変わる。観測の無い query の有無も区別しない（再読みも数える）。
- **読みの完了まで drive を止めて待つ**（上限なしの `wait`）: その間、他の campaign の到着・通知の受信・他の run の完了の処理が止まる。読みが返らないと drive は
  壁時計の上限まで何もしない。
- **「答えの無い query がある、または flight が走っている」をそのまま未完了とする**: 上の定義の 2 つの除外の理由で、論理時計が止まる場合がある。

試験:
- `dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read`（gate-repro。`crates/campaign/tests/dagbench_fault.rs`）: 直す前は exit 100（`stuck`）、直した後は
  exit 0。直した後に `quiescent` の `reads_pending` を無視する変異を当てると、同じ `stuck` で exit 100 に戻る。
- `tick_git_stall_repo_pending_reads_are_unanswered_running_flights`: 観測の無い query の flight だけが `is_pending` で、口が状態を変えないこと、確かめた後の完了で
  `wait` が返ること、不明の観測・観測のある query の再読み・flight の無い間の `requested` は `is_pending` でないこと、読みの無いスナップショットの `wait` は timer の
  sleep だけで完了を見ないこと（`start_paused` の時計で上限 30 秒が即座に過ぎ、`false`）。
- `tick_git_stall_repo_pending_reads_wait_wakes_on_completion`: 上限 30 秒の `wait` が、別 thread の flight の完了の通知で起きること（時間で起きない）。
- 本当に止まった状態の Err は、既存の `dagbench_notice_celeris_side_stall_names_the_waits_no_notice_can_reach`（`stalled:`、壁時計の上限ではない）が引き続き確かめる。

付記（gate-fix の attempt 2、2026-12-14）: 最初の形（`pending_reads` が `Option<PendingReads>` を返し、drive が `match` で `spawn_blocking` と sleep を分ける）は、
repo health の `size.responsibility-growth`（`module_lines:crates/campaign/src/dagbench`、base 13180 → head 13188、閾値 8000 を超えた module の悪化）で fail
になった。dagbench の module は base で既に閾値を超えているので、1 行でも増やすと worsened になる。待ち方の分岐を owner の `PendingReads::wait`（async）へ移し、
`quiescent` の「読みが走っている」を既存の `if` の条件に入れ、`drive` の `let pushed = self.pump_notices()?; if pushed > 0 {` を
`if self.pump_notices()? > 0 {` にまとめた（同じ関数の中の書き換えで、挙動は同じ）。dagbench の module の行は base と同じ 13180 になり、finding は existing に戻った。

## 16. kill-grace: SIGKILL の後の待ちに上限を足し、返らない子を切り離す（2026-12-14）

task 01M9T1CGC94MFMEJ5EN01Y1N3Q（進捗 `agent-docs/progress/2026-12-14-changes-run-kill-grace.md`）。§7 の 3 項目目と D4 の「740 s は保証ではない」を扱う。

実装前 brief:
1. 原因: `task_ops::changes::run` は名目の上限（`timeout`）を過ぎると process group と子の pid に SIGKILL を送り、その後は子の終了（`rx.recv()`）と
   stdout・stderr の読み切り（`join`）を上限なく待つ。NFS の D state の git は、D の待ちが killable でなければ SIGKILL を受けても終わらず、`waitpid` も
   pipe の EOF も来ない。`setsid` などで group を抜けた孫が pipe を握ったときも、子が死んだ後の読み切りが返らない。症状は呼び出し元に出る: 配送の
   書き込みの段（`merge --ff-only`・照合・`git remote`・push）が返らず、D4 の書き込みの門が開かないので handoff の要求に draining を書けない。
2. owner: `task_ops::changes::run`（`git`・`git_with_env`・`gh`・`run_with_timeout` の上限つき起動の唯一の実装）。
3. 再利用: 既存の process group への kill（`kill_group`・`kill_pid`）、終了待ちの専用 thread と pipe の読み切りの thread。試験は配送の試験の
   `FakeGit`（`PATH` の先頭の台本と FIFO の gate）を使う。
4. 比べた案:
   - **採用**: SIGKILL の後にもう 1 つの上限 `KILL_GRACE`（5 s）を置き、過ぎたら終了待ちと読み切りの thread を切り離して「打ち切り」で返す。
   - 呼び出し元（配送の書き込みの段・handoff）ごとに別 thread と上限を置く: 同じ上限を呼び出し元ごとに二重に実装し、owner を直さない。採らない。
   - SIGKILL を送ったら待たずに返す: 普通の子は数 ms で終わるのに、終わる前に返すと、呼び出し元が直後に起こす同じ repo の git が
     まだ生きている子と重なる（`index.lock`）。普通の場合は今と同じく回収してから返したいので、短い grace だけ待つ。採らない。
   - 非同期の process（tokio）に置き換える: task-ops は同期の crate で、呼び出し元は 40 か所を超える。この task の範囲を超える。採らない。
5. 新しい状態・分岐・fallback・port: 定数 `KILL_GRACE`。1 回の `run` の中だけで使う子の印（走っている・切り離した・回収した。3 値の atomic）と、
   log の 2 行（切り離した warn・切り離した子を後で回収した info）。どれも process 内の一時の値で、task の状態の正本ではない。fallback・port・config・
   切替の flag は無し。
6. 撤去: SIGKILL の後の上限なしの `rx.recv()`・`wait_thread.join()`・pipe の `join()`。D4 の「740 s は保証ではない」と §5 の「上限なし」の記述
   （本節を指す記述に書き換えた）。§7 の該当の項目。
7. 不変条件と試験:
   - `run` は `timeout + KILL_GRACE`（と `kill(1)` の起動）を超えて待たない。SIGKILL が効かない子は切り離し、pid と command を warn に出す。
     試験 `kill_grace_unkillable_child_is_detached_with_pid_and_command`（`PATH` の先頭の何もしない `kill` で「SIGKILL が効かない子」を作る）。
   - 子が終わった後も SIGKILL の効かない孫が pipe を握るときも同じ上限で返る（`exited=true`）。試験 `kill_grace_pipe_held_after_the_child_exits_is_detached`。
     SIGKILL が効けば、子の終了の後に pipe を握る同じ group の孫も上限で殺し、切り離さずに返る。試験 `kill_grace_group_kill_ends_a_grandchild_holding_the_pipes`。
   - 切り離した子は、終わったときに wait の thread が回収する（zombie を残さない）。`kill_grace_unkillable_child_is_detached_with_pid_and_command` が、
     gate を開けた後に回収の info の行が出て、子の pid が消えること（`/proc/<pid>` が無くなる）を確かめる。
   - handoff の待ちに上限が付く。試験 `tick_git_stall_handoff_bounded_when_killed_merge_never_returns`（書き込みの段の `merge --ff-only` が SIGKILL で
     終わらない。上限と grace の後に `[merge-timeout]` の Blocked になり、次の step で draining になる）。
   - 普通に終わる子・SIGKILL で終わる子の結果（exit code・出力・`timed_out`）は今と同じ。既存の `run_wait_tests` と delivery の試験が確かめる。
   - 既存の試験はどれも SIGKILL で終わる子（FIFO の `read` で止まる fake git）しか使わないので、SIGKILL の後の待ちが返らない場合を検出できない。

決定:
- **上限は終了と 2 本の pipe の EOF の全てにかかる。** `run` は終了待ちの thread と 2 本の読み切りの thread の結果を 1 つの channel で受け、
  名目の上限 `timeout` までに 3 つがそろえば今と同じ結果を返す。今までは `timeout` が終了にだけかかり、終了の後の読み切りは上限なしだった。
  `timeout` を過ぎたら `timed_out` にし、子がまだ回収されていなければ group と pid に SIGKILL を送る。子が回収済みで pipe だけが残るときは group にだけ送る
  （回収した pid には送らない。pgid の番号は group に生きた member がいる間は再利用されない）。その後 `KILL_GRACE` まで待ち、そろえばそれを返す。
- **grace を過ぎたら切り離す。** 3 つがそろわなければ、`run` は thread を join せずに（切り離して）`timed_out = true`・`ok = false` で返す。届いていない
  出力は空、終了の status が届いていなければ `code = None`。warn の log に `pid`（子の pid。group の id でもある）・`command`（program と引数。環境変数は
  出さない）・`exited`（子が回収済みで pipe だけが残っているか）・`timeout_secs`・`grace_secs` を出す。文言は
  `process did not finish within the grace after SIGKILL; detached`。
- **切り離した子の扱い。**
  - 回収: 終了待ちの thread は `child.wait()` を続け、子が終われば `waitpid` で回収する。zombie は残らない。そのとき info の
    `detached child exited and was reaped`（`pid`・`command`・`status`）を出す。D state のままの子は zombie ではなく生きた process で、終わるまで残る。
  - 資源: 切り離した 1 件につき、終了待ちと読み切りの thread が最大 3 本と pipe の読み側の fd が最大 2 本残る。どれも子（または pipe を握る孫）が
    終われば閉じる。process の終了（handoff の後の旧 process の exit）では thread は消え、残った子は systemd の user manager（subreaper）が回収する。
    unit の cgroup に D state の子が残る間、旧 unit は `deactivating` のまま残りうるが、新 active の lease と配送は DB で決まるので影響しない。
  - 件数の上限は置かない。打ち切りの後の呼び出しは次の tick・次の pass で起こり、NFS が止まり続けると D state の git が呼び出しの周期で増えうる。
    これは切り離す前（呼び出し元が止まり、新しい git を起こさない）と違う。件数は warn の行の数と `ps -eo pid,stat,args | grep '[g]it '` の `D` で
    運用者が見る。tick の外への移動（§7 の 1 項目目）で呼び出しの周期は SingleFlight の pass ごとに 1 本に絞られる。上限（新しい起動を拒む）は
    起動の失敗を「git が無い」と区別できない呼び出し元があるので、この task では置かない。
  - 切り離した git の副作用: 切り離した `merge --ff-only` が後で終わると既定ブランチが進みうる。これは打ち切りの SIGKILL の時点で書き込みが途中まで
    進んでいた今の場合と同じで、行は `[merge-timeout]` の Blocked のまま（人が `git -C <repo> rev-parse HEAD` を見て判断する。D3）。
- **handoff の待ちの上限。** 書き込みの段の git は `merge --ff-only`（600 s）・照合の `rev-parse`（20 s）・`git remote`（20 s）・push（120 s）の 4 本で、
  それぞれに `KILL_GRACE` が足される。書き込みの段の長さはおよそ 600 + 20 + 20 + 120 + 4 × 5 = 780 s と `start_prepare` の起動で上から抑えられ、
  その後の最初の step で draining になる（D4）。`start_prepare` の `spawn`（`prepare.sh` の exec）は `changes::run` を通らず、この上限の外にある。
- **範囲外で残すもの**: `releases.rs:251-280` の `git_status` の `kill` の後の `wait()`、`local_worktree::git_within`（task-worker の別の上限つき起動。
  §19 で `changes::run` に統合した）、`start_prepare` の `spawn`。tick の thread に残る同期の git（§7 の 1 項目目）は後続 task が blocking worker へ移す。

## 17. offtick-units: 片付けの git を tick の外の worker へ、残りの単位の扱い（2026-12-14）

task 01M9T1CGCHWKGSQB93PNDQ4NAR（進捗 `agent-docs/progress/2026-12-14-tick-git-offtick-units.md`）。task 01M9R6N4KZH4 の進捗の「提案」1（§7 の 1 項目目）を扱う。
trace (d) の「残り」を今の main で確かめ直した表（移したもの・残したものと理由）は進捗に置く。この節は移した単位の設計と、残した単位に共通する扱いを書く。

実装前 brief:
1. 原因: `Dispatcher::tick` の段 `scratch_and_build_caches` の `cleanup_cancelled_worktrees`（`host_maintenance.rs`）は、中止した task の
   `git worktree remove`・`git worktree prune`・`git branch -D` と、終端の task の `git status --porcelain` を tick の thread で同期に走らせる。評価 run の
   試行の終端の片付け（`eval_trials.rs` の `remove_eval_trial_files`）も `git worktree remove --force` を上限なし（`Command::output()`）で走らせる。
   どちらも登録 repo の `.git` を読み書きするので、NFS で返らなければ tick が返らず、次の `Supervisor::step`（heartbeat・handoff の応答）が来ない（D1 違反）。
2. owner: 作業場所の片付けの状態は `HostMaintenance`（ADR 2026-11-11 dispatcher-state-ownership D1）。評価 run の試行の後始末の判断（試行の root の
   下にあるか）は `Dispatcher` の `eval_trials`、git と削除は片付けの owner に渡す。
3. 再利用: `HostMaintenance` の別 thread の先例（`removing_build_caches` の削除 thread、`prune_one_workspace` の刈り取り thread、`InventoryRuns` の
   `JoinHandle`）、片付けの判断の純粋関数 `plan_workspace_cleanup`、`task_worker::TaskWorkspaces::remove_for_cancel`・`status_is_clean`、
   target の錠（`try_lock_target`）、上限つきの起動 `task_ops::changes::git`（`GIT_WRITE_TIMEOUT` 300 s。SIGKILL の後は §16 の `KILL_GRACE`）。試験の偽の git は
   D7 と同じ形（`PATH` の先頭の台本と FIFO の gate）。
4. 選択肢:
   - **採用**: 片付けを「tick が決める部分」と「git を走らせる部分」に分け、後者を `HostMaintenance` の片付けの worker（std の thread、同時に 1 本）に渡す。
     tick は store を読んで片付ける task を決め、`task_workspaces` の記録を手放し、worker を起こして返る。評価 run の試行の worktree の片付けは
     同じ worker の待ちに積み、次の片付けの段で起こす。
   - celeris の `single_flight::SingleFlight` を使う: task-dispatch は celeris に依存しないので使えない。task-dispatch へ移すと配送・stranded の import を
     変える別の整理になる。この節の worker は `HostMaintenance` の中の `JoinHandle` と開始時刻だけで足りるので採らない。
   - 片付けごとに thread を起こす（`prune_one_workspace` の形）: 返らない git が続くと thread が溜まる。同時に 1 本の方が上限が明らかなので採らない。
   - `Dispatcher::in_flight` に worker を数える: draining の instance の drain が片付けの git を待つことになり、git が返らなければ handoff が遅れる（D4 で
     避けた形）。片付けは失っても作業場所が残るだけ（下の再起動の扱い）なので数えない。
5. 新しい状態・分岐・fallback・port: process 内の `WorkspaceCleanupFlight`（走っている worker の `JoinHandle` と開始時刻、待ちの片付けの列）。
   task の状態ではなく、正本は store（task の状態・events）と git。fallback・port は無し。評価 run の git は上限なしの `Command::output()` から
   上限つきの `task_ops::changes::git` に変えた（worker が返らない git に永く握られないため）。
6. 撤去: tick の thread の `remove_for_cancel`・`status_is_clean` の同期の呼び出しと、`remove_eval_trial_files` の上限なしの `git worktree remove`
   と `remove_dir_all`（worker に移した）。
7. 不変条件: tick の thread は片付けの git を待たない（`tick_git_stall_cancel_cleanup_tick_returns_while_worktree_remove_blocks`、
   `tick_git_stall_eval_cleanup_tick_returns_while_worktree_remove_blocks`）。走っている run・review の作業場所は消さない（`plan_workspace_cleanup` は
   変えない。`a_cancelled_task_keeps_its_worktree_while_its_run_is_in_flight`）。中止は worktree とブランチを消し、終端は残して未コミットの行を 1 回だけ
   積む（`cancelling_a_task_removes_its_worktree_and_branch`、`a_dirty_worktree_is_kept_and_a_progress_line_is_appended`。worker の終わりを待つ形に
   した）。評価 run の試行の root の外は消さない（`eval_cleanup_refuses_paths_outside_roots`。判断は tick に残した）。

決定:
- **worker は同時に 1 本。** tick の片付けの段は、前の worker が走っていれば何も決めず（`task_workspaces` の記録を手放さず、待ちの列も触らない）に返る。
  終わっていれば回収し（panic は warn）、待ちの列と今の tick が決めた片付けをまとめて新しい worker に渡す。片付けが無ければ worker を起こさない。
- **target の錠は worker が持つ。** 中止の片付けは target の錠（`try_lock_target`）を tick が取り、git が終わるまで worker が持つ。錠を取れなければ
  今までどおりその task を今回は見送る（記録は手放さない）。作業場所の刈り取り（`prune_one_workspace`）と重ならない。
- **評価 run の試行。** 試行の root の下かの判断（`eval_path_within`）は tick に残し、root の下の実 path だけを worker の待ちに積む。scratch の target の
  削除と lease の解放（`remove_eval_target`）は git を使わないので tick に残した。

**結果を待つ間の状態の見せ方:**
- 片付けの worker が走っている間、tick ごとに `workspace cleanup still running`（`running_secs`）を出す。600 s 未満は debug、600 s 以上は warn
  （配送の pass の `delivery pass still running` と同じ閾値）。中止した task の作業場所は git が返るまで残り（GUI のファイル閲覧で見える）、task の状態は
  `cancelled` のまま変わらない。終端の task の「未コミットの変更が残っています」の行は worker が `git status` を終えたときに積まれる。
- worker が終わると、今までと同じ行（`cancelled: the worktree and its branch are gone`・`could not remove the worktree; leaving it for a human`・
  `eval trials: could not remove the work tree`）が出る。git が返らない間は tick の `slow tick` の段 `scratch_and_build_caches` にその時間が入らない。

**daemon の再起動（handoff を含む）のときの扱い:**
- worker と待ちの列は process 内だけにある。片付けの途中で process が終わると、worker が持っていた作業場所の記録は失われ、残った worktree・ブランチは
  そのまま残る。これは今までの `task_workspaces` の再起動の扱い（「再起動では失われる。残った worktree は人が `git worktree remove` する」）と同じで、
  DB には何も書いていないので task の状態・events は変わらない。`git worktree remove` が途中で切れた場合の `.git/worktrees/<name>` の残りは
  `git worktree prune` で消える（次に同じ repo で worktree を切るとき `ensure_blocking` が prune する）。
- 評価 run の試行は、終端の行（`eval_trials` の status）を tick が書いた後に worktree の片付けを積むので、再起動で片付けが失われても試行の結果は残る。
  残った `<workspace_root>/eval/<trial_id>/` は、次の instance の回復（`recover_eval_trial_as_error`。`running`・`scoring` の試行だけ）の対象にならず、
  `task_worker::workspace_prune` も評価 run の dir を見ない。人が消すまで残る（今までも、tick が `git worktree remove` の途中で process が終わったときは同じ）。
  終端の試行の作業ツリーを起動時に掃く仕組みは足していない。
- draining の instance も片付けの段を回すが、worker は `in_flight` に数えないので drain の終わりを延ばさない。

**残した単位（同じ D1 の原則で、結果を使う単位ごとに後続で移す）:** 進捗の表のとおり。共通の理由は、結果をその tick の状態遷移に使う
（review の起動・差し戻し・統合の結果・WU の起動）ので、移すには「git の結果を待つ」を DB か process 内の状態として持ち、待つ間の見送りと
再起動の後のやり直しの規則を決める必要があること。D5（repo facts）・D2（配送の pass）と同じ形で 1 単位ずつ設計 review を通して移す。
`worker_finish.rs` の `repair_git` は高 risk の path class `worker-finish` で、単独の設計 review が要る。

試験:
- `tick_git_stall_cancel_cleanup_tick_returns_while_worktree_remove_blocks`（`dispatcher/tests/tick_git_stall_cleanup.rs`）: 中止した task の
  `worktree remove` を FIFO で止め、`Dispatcher::tick` が返ること、worker が走っている間の 2 回目の tick も返り 2 本目を起こさないこと、gate を開けると
  worktree とブランチが消えることを確かめる。直す前の code では tick が git で止まり、観測の上限（5 s）で見張りが gate を開けて落ちる（exit 100）。
- `tick_git_stall_eval_cleanup_tick_returns_while_worktree_remove_blocks`（`dispatcher/tests/eval_trial_dispatch.rs`）: 評価 run の試行の終端の
  `worktree remove` を止め、試行が終わるまでの全ての tick が返ること、片付けの後の tick も返り worktree は git が返るまで残ること、gate を開けると消える
  ことを確かめる。直す前の code では試行を採点した tick が git で止まって落ちる（exit 100）。
- 既存の片付けの試験（`git_workspace.rs` の 3 件、`eval_trial_dispatch.rs` の 4 件）は、tick の後に片付けの worker の終わりを待つ（`join_workspace_cleanup`・
  `settle_workspace_cleanup`。出来事待ち）形にした。判定の assert は変えていない。

## 18. offtick-review-sync: review の起動の前の target 同期の git を tick の外の worker へ（2026-12-14）

task 01M9T1CGCHWKGSQB93PNDQ4NAR の attempt 2（進捗 `agent-docs/progress/2026-12-14-tick-git-offtick-units.md`）。attempt 1 の review が「依頼の名指しの
単位（`sync_onto_target` ほか）が残っている」と指摘したので、進捗の表の #10 の中心（review の起動の前の同期）を §17 と同じ原則で移す。

実装前 brief:
1. 原因: review の入口 `Dispatcher::spawn_review`（`review_spawn.rs`。tick の段 `drain_completions` と `recover_reviews` から呼ぶ）は、review の錠を取った後、
   木の子の残りの変更の commit（`commit_child_branch`、ADR-0079 D6）、repo ごとの fallback の判定（`rev-parse`・`merge-base --is-ancestor`、ADR-0120 付記）、
   behind の測定 2 回（`observe_behind_target`、ADR-0130 D4）、`task_ops::changes::sync_onto_target`（`rebase`・`merge`。`GIT_WRITE_TIMEOUT` 300 s）、
   同期の後の `rev-parse` と、既定 branch の名前が設定されていない repo の `resolve_default_branch` を tick の thread で同期に走らせる。NFS で返らなければ
   tick が返らない（D1 違反）。
2. owner: review の起動の判断は `Dispatcher` の review の入口（`review_spawn.rs`）、review 前 sync の待ちの状態は `ExecutionCoordination`
   （ADR 2026-11-11 dispatcher-state-ownership D1。ADR-0130 D5 の待ち行列と同じ owner）。git の読みと書きは新しい module `crate::pre_review_sync`
   （`dispatcher` を使わない。`dispatcher` → ここ の一方向）。
3. 再利用: `task_ops::changes::sync_onto_target`・`task_ops::behind_target::measure_behind_target`（記録は新しい `record_behind_measure` に分けた）・
   `crate::integration::{rev_parse, is_ancestor, commit_all}`、review の錠（`.review-<task>.lock` の flock）、`recover_reviews` が reviewing の task ごとに
   毎 tick 入口を呼ぶ既存の見送りの経路（`Ok(false)`）、§17 の偽の git（`GitGate`・`tick_waited_for_git`）。
4. 選択肢:
   - **採用**: 入口を「store と marker から同期の仕事（`ReviewSyncJob`）を決める部分」と「git を走らせる部分」に分け、後者を task ごとの worker（std の
     thread。task ごとに高々 1 本）で走らせる。入口は worker を起こして `Ok(false)` で返り、読み（`RepoSyncReading`）が揃った後の入口が、今までと同じ順で
     events・behind・delivery を書いて review を起こす。
   - 同期の結果を DB に持つ（「同期を待つ」review の状態を足す）: 再起動を跨いで読みを残せるが、task-core の型・migration・画面の変更になる。読みは
     git の状態（worktree の HEAD と target）から作り直せるので、process 内に持つ。
   - 片付けの worker（§17）と同じ 1 本の worker に積む: 返らない片付けの git が review を止める・逆も同じ。review は task ごとに錠で排他済みなので
     task ごとの worker にした。数の上限は reviewing の task の数（review の錠で task ごとに 1 本）。
   - 入口の後半（`reviewer_reuse` の `git diff`、必須検査の `candidate_required_checks` の `git show`、`delivery::begin`）も同じ worker に移す: 後半は
     同期の結果と store を交互に読むので、この節では同期の部分だけを移した（下の「残したもの」）。
5. 新しい状態・分岐・fallback・port: process 内の `ReviewSyncRuns`（`ExecutionCoordination` の欄 `review_sync_runs`。task ごとの仕事・開始時刻・
   `JoinHandle`・読み）。試験用の切替 `TestHooks::review_sync_off_tick`（既定 `false` は、入口が起こした worker の終わりをその場で待って読みを使う。
   本番には無い。既存の試験の tick の数を同期を tick の中で走らせていた時と揃えるため。worker の経路と読みの判断は同じ code を通る）。fallback は無し。
6. 撤去: 入口の中の同期の git の呼び出し（`commit_child_branch`・`rev_parse`・`is_ancestor`・`observe_behind_target`・`sync_onto_target` の tick の
   thread での呼び出し）。`dispatcher/behind_target.rs` の `review_target` は worker が使うので `crate::pre_review_sync::review_target` に移した（写しは
   残さない）。`commit_child_branch` の commit の部分は `crate::integration::commit_child_worktree` に分け、段の統合と worker が同じ関数を使う。
   仕事を作る関数（`pre_review_sync::job`）・target の材料（`target_spec`。`review_target_ref` も使う）・fallback の HEAD（`fallback_head`。
   `review_spawn.rs` から移した）・behind の記録（`record_behind`）は `pre_review_sync` に置いた（`Dispatcher` の method と dispatcher module の行を
   増やさない。repo health の `size.responsibility-growth`）。
7. 不変条件: tick の thread は review の同期の git を待たない（`tick_git_stall_review_sync_tick_returns_while_rebase_blocks`）。git が返った後の入口は
   今までと同じ snapshot（`ReviewTargetSynced` の target・before・reviewed）で review を起こす（同じ試験と `target_sync.rs` の既存の 30 件余り。読みの判断の
   code は今までの loop と同じ分岐）。同期の途中の再起動の後は、前の worker が錠を手放すまで同期を始めず、やり直す（`…_restart_resyncs_after_the_old_worker`）。

決定:
- **worker は task ごとに高々 1 本、review の錠を持つ。** 入口は錠を取った後に仕事を作り、`ReviewSyncRuns::poll` で同じ仕事の読みがあれば使い、
  無ければ worker を起こす。worker は入口の錠（同じ open file）の写しを持ち、git が終わるまで放さない。走っている間の入口は錠で見送る（今までの
  「別の daemon が錠を持つ」と同じ `Ok(false)`）。仕事（run・repo・worktree・target の材料・fallback の HEAD・木の子の commit）が変われば読みを捨てて
  やり直す。
- **worker は入口が止まりうる repo で止まる。** 今までの loop は、衝突（統合の修理を起こす）・abort の失敗・同期の間の target の進みで `return` し、
  後の repo を同期しなかった。worker も読みをそこで止める。入口が衝突の repo を未同期のまま進めた（修理を使い切った）ときは、残りの repo を次の入口の
  worker が同期する（入口は `Ok(false)`。次の入口ではその repo は fallback の HEAD のままなので同期を省く）。
- **behind の記録は入口が書く。** worker が同期の前と後に測った値を、入口が読みを使うときに `record_behind_measure` で記録する（時刻は入口の時計）。
- **待ちの列の外になった task の worker は捨てる。** `recover_reviews` の候補（reviewing で review が走っていない task）から外れた task の読みと
  `JoinHandle` は `enter_review_sync_queue` が捨てる（走っている worker は切り離し、錠は git の後に放す）。

**結果を待つ間の状態の見せ方:**
- task は `reviewing` のままで、review の run は起きない（GUI は今までの review 前の待ちと同じ表示）。worker が走っている間、入口は錠で見送り、
  tick ごとに `review target sync still running`（`task_id`・`running_secs`。600 s 未満は debug、以上は warn。§17 と同じ閾値）を出す。git が返らない間も tick は返り、`slow tick` の段 `drain_completions`・`recover_reviews` にその時間は入らない。
- git が返った後の入口が、今までと同じ行（`ReviewTargetSynced`、`review target sync skipped for …`、`integration repair halted for …`、
  `IntegrationRepairScheduled` など）を書く。同期を始めてから review を起こすまでに少なくとも 1 tick の遅れが入る。
- 走っている worker は `Dispatcher::in_flight` に数える。worker は worktree を rebase で書き換えるので、draining の instance（新しい同期は始めない）は
  走っている同期の終わりを待ってから drain を終える。待ちの上限は今までの handoff の上限（§16）のまま。

**daemon の再起動（handoff を含む）のときの扱い:**
- 仕事と読みは process 内だけにある。同期の途中で process が終わると読みは失われ、DB には何も書いていない（events・behind・delivery は入口が読みを
  使うときに書く）。次の daemon の入口は、錠が空いた後に同期をやり直す。rebase が済んでいれば `UpToDate` になり、`ReviewTargetSynced` の `before_sha` は
  rebase 後の HEAD になる（同期の前の HEAD に束縛された reviewer の合格は再利用されず、reviewer をやり直す側に倒れる）。今までの code で同期と events の
  書き込みの間に process が終わったときと同じ。
- live handoff では旧い daemon の worker が錠を持つ間、新しい daemon の入口は錠で見送る（今までも同じ錠で排他していた）。rebase が途中で切れて
  `rebase-merge` が残ったときは、`sync_onto_target` の前提の検査が `Failed` を返し、今までどおり abort の失敗として review を止めて記録する。
- 見つけた既存の挙動（変えていない）: 再起動の直後、repo facts（D5）が揃う前の入口は作業場所を読めず（`task_workspaces_for` が `None`）、同期を省いて
  review を起こす。今までの code でも同じ。進捗の「未解決」に書いた。

**残したもの（入口の中）:** `reviewer_reuse` の `git diff`（同期の前の HEAD に束縛された reviewer の合格があるときだけ）、必須検査の
`candidate_required_checks` の `git show`（review の check の組み立て）、`delivery::begin`（提案 2 の範囲。人の決定で起票しない）、stale 優先の
behind の測定（`stale_priority.rs`。候補が 2 件以上の tick。ADR-0130 D4 は順番を「同期の直前に測った値」で決める）。どれも同期の読みと store を
交互に使う。後続で入口の後半ごと worker に移すか、読みを worker に足す。

試験:
- `tick_git_stall_review_sync_tick_returns_while_rebase_blocks`（`dispatcher/tests/tick_git_stall_review_sync.rs`）: target より遅れた reviewing の task の
  `git rebase` を FIFO で止め、tick が返ること、worker が走っている間の 2 回目の tick も返り review を起こさないこと（task は reviewing、snapshot 無し、
  worktree の HEAD はそのまま、`in_flight` に数える）、gate を開けた後の入口が rebase 後の sha で `ReviewTargetSynced` を残し、task が `done` になることを
  確かめる。直す前の code では tick が rebase で止まり、観測の上限（5 s）で見張りが gate を開けて落ちる（exit 100）。
- `tick_git_stall_review_sync_restart_resyncs_after_the_old_worker`（同じ file）: 同期の途中で dispatcher を捨てて作り直し、前の worker が錠を持つ間は
  同期を始めないこと、錠が空いた後（錠そのもので待つ）の入口が同期をやり直して `UpToDate` の snapshot を残し、task が `done` になることを確かめる。
- 既存の同期・review の試験は変えていない（既定の `review_sync_off_tick = false` で、入口が worker の終わりをその場で待つ）。

## 19. git-launch-unify: worktree の git を `changes::run` の上限つき起動に 1 つにし、返らない子は切り離す（2026-12-14）

task 01M9TK04JT56WR2PND2M4VR6ZX（進捗 `agent-docs/progress/2026-12-14-git-launch-unify.md`）。§7 の D5 の残り「`git_within` と `changes::run` の
上限つき起動の統合」と、task 01M9T1CGC94MFMEJ5EN01Y1N3Q の進捗の「提案」2 を扱う。

実装前 brief:
1. 原因: 上限つきで git を起こす実装が 2 つあった。`task_worker::local_worktree::git_within`（repo facts の probe の読み 30 s、worktree の作成・片付け・
   submodule の 300 s）は、名目の上限で `killpg`・`kill` を送った後、`rx.recv()` で子の回収と pipe の EOF を上限なく待つ（§10 の設計）。
   `task_ops::changes::run` は §16 で `KILL_GRACE` の後に切り離す。SIGKILL でも終わらない git（NFS の D state、別の session で pipe を握る孫）が来ると、
   前者の呼び出し元は返らない。`ensure_blocking` は `worktree add` の間 `.celeris-worktree.lock` の flock を持つので、同じ root の全 task の
   worktree の作成が止まる。片付けの worker（§17）も止まる。
2. owner: 上限つきの子の起動は `task_ops::changes::run`（§16 の owner）。probe の枠（repo ごとの single-flight）は `task_dispatch::repo_facts::RepoFacts`。
3. 再利用: `changes::git_with_env`（環境変数の上乗せ・起動の数え方 `git_spawns_in`）、§16 の `KILL_GRACE` と切り離し・回収の thread、`CmdOutput`。
   試験の偽の git は §16・§17 と同じ形（`PATH` の先頭の台本と FIFO の gate、何もしない `kill`）。
4. 選択肢:
   - **採用**: task-worker が task-ops に依存し（repo health の層の規則で runtime → services は許可）、`local_worktree` の git は全て
     `changes::git_with_env` を通す。返らない子の扱いは §16（切り離し）に決める。§10 の性質は `RepoFacts` が保つ（下の決定）。
   - 起動を task-core に移す: task-core は model と store の層で、子の起動も tracing も持たない。task-ops の §16 の実装と試験を移す差分が大きい。採らない。
   - §10（回収まで待つ）に揃える: `changes::run` の呼び出し元（配送の書き込みの段・handoff、§17・§18 の worker が持つ錠）がまた上限なく止まる。§16 を
     覆すことになる。採らない。
   - 呼び出し元ごとに扱いを選ぶ引数（待つ・切り離す）: 新旧切替の分岐を増やす。返らない子の扱いを 1 つにする目的に反する。採らない。
5. 新しい状態・分岐・fallback・port: process 内の「切り離した後にまだ回収していない git の数」（`git -C <dir>` の dir ごと。`changes::detached_in`）。
   正本は OS の process で、切り離した終了待ちの thread が回収したときに減らす導出値。`RepoFacts::get` の分岐 1 つ（その repo の数が 0 でなければ probe を
   起こさない）。fallback・port・config・切替の flag は無し。
6. 撤去: `local_worktree` の `git_within` の起動の本体（`Command` の組み立て・`process_group`・`nix` の `killpg`・`kill`・上限なしの `rx.recv()`）と
   `GitOutput`。§10 の「kill 後に子が返らない間も probe の枠を保持し」の記述（本節を指す）。§7 の該当の項目。
7. 不変条件と試験:
   - `local_worktree` の git は SIGKILL でも終わらなくても名目の上限 + `KILL_GRACE` で返る。試験 `git_within_returns_after_the_grace_when_git_survives_sigkill`
     （`local_worktree/unkillable_git_tests.rs`。直す前の code では `LIMIT` 30 s まで返らずに落ちた）。
   - 呼び出し元は打ち切りと git の失敗を区別できる。試験 `git_within_tells_a_timeout_from_a_git_failure`（打ち切りは `timed_out`、probe は「答え無し
     (timed out)」。git の失敗は exit 128 と stderr で、probe は答えとして読む）。
   - 切り離した git が残る repo には probe を起こさない。回収の後の tick は probe を起こして答えを得る。試験
     `tick_git_stall_repo_detached_git_holds_new_probes_until_reaped`（`repo_facts/detached_git_tests.rs`）。
   - `changes::run` の他の呼び出し元の結果（exit code・出力・`timed_out`・切り離し）は変えない。既存の `kill_grace_tests`・`run_wait_tests`・配送の試験。

決定:
- **上限つきの git の起動は `task_ops::changes::run` の 1 つ。** `local_worktree::git`（300 s、`changes::GIT_WRITE_TIMEOUT`）と probe の読み（30 s、
  `changes::GIT_TIMEOUT`）は `changes::git_with_env` を通す。上限の値は今と同じ。環境変数は `changes::git` の組（`-c core.quotePath=false`・
  `GIT_TERMINAL_PROMPT=0`・`GIT_OPTIONAL_LOCKS=0`・`GIT_PAGER=cat`・`GIT_CONFIG_NOSYSTEM=1`）に、`local_worktree` だけ `LC_ALL=C` を足す（probe が
  `not a git repository` の英語の文言を読むため）。配送・同期など同じ登録 repo の git は既に `changes::git` の組で動いている。
- **返らない子は §16 のとおり切り離す（§10 は取らない）。** 理由: 待ち続けると、呼び出し元が持つもの（`ensure_blocking` の flock、§17 の片付けの
  worker、run の future の blocking thread）が子と一緒に止まり、同じ root の他の repo の worktree の作成まで止まる。§16 が handoff と配送のために
  決めた「呼び出し元を `timeout + KILL_GRACE` を超えて止めない」を、上限つきの起動の全ての呼び出し元に揃える。
- **§10 の性質（同じ repo の probe の git を増やさない）は `RepoFacts` が保つ。** `changes::run` は `git -C <dir>` の子を回収する前に切り離したら、
  回収するまでその dir の数に数える（`changes::detached_in`）。`RepoFacts::get` は、probe を起こす条件がそろっても、その repo の数が 0 でなければ
  probe を起こさない（debug `repo facts probe held: a detached git still runs in the repo`）。打ち切った probe の答えは今の killable な打ち切りと
  同じく「答え無し」（`Err`）として残り、その repo の task は `repo_facts_pending` で見送られる。切り離した git が回収された後の最初の `get` が
  probe を起こす。§10 との違い: §10 では返らない probe が前の答えを残したまま枠を握り、既に答えのある問いは古い答えで dispatch を続けた。今は打ち切りの後に
  答えが「無し」になるので、git が残る間その repo の dispatch は見送る（D5 の「打ち切りは答え無し」と、killable な打ち切りの今の扱いに揃う）。
  数は dir の path を渡されたまま比べる。同じ repo を別の path で指す呼び出し元（配送の登録 path と task の workspace の path が違う書き方）の
  切り離しは数が分かれ、probe を止めない。
- **tick と handoff を止めないこと（§16 の性質）は変えない。** `RepoFacts::get` は数を読むだけで待たない。数の錠は数を足す・減らす・読む間だけ持つ。
- **他の呼び出し元は数を見ない。** `ensure_blocking`・`remove_with_branch`・`status_is_clean`・配送などは、切り離した git が残る repo でも次の git を
  起こす（§16 の「件数の上限は置かない」のまま）。新しい起動を拒む件数の上限は人の決定で範囲の外（task 01M9T1CGC94MFMEJ5EN01Y1N3Q の進捗の
  「提案」3）。打ち切りの後に呼び出しが増える周期は、`ensure_blocking` は run の起動ごと（flock で root ごとに直列）、片付けは §17 の worker が同時に 1 本。
- **打ち切りの見え方。** `ensure_blocking` の `worktree add` の打ち切りは `git timed out after 300 s` の文言で返す（今までは signal で殺された場合と
  同じ `exit None`）。probe の答え無しは `no answer (timed out)` と `no answer (no exit code)` に分けた。他の呼び出し元（`remove_with_branch`・
  `status_is_clean`・`is_git_repo`・`branch_exists`・submodule）は、打ち切りを今までどおり失敗・不明と同じ値にする（進捗の一覧）。

**範囲外で残すもの**: `local_worktree::git_admin_dirs` の上限なしの `Command::output()`（codex の run の準備で worktree の管理領域を読む。tick と handoff の
外。`GIT_DIR` などを消す環境が要る）、`releases.rs` の `git_status`、`eval_trials.rs` の検査と版の読み、`routing-eval` の `recheck` の `try_wait` の
起動、task-dispatch の `integration.rs` などの上限なしの git（§7）。どれも 2 つの上限つき起動の統合の外で、別の後続で扱う。

## 20. wu-prepare-offtick: WU の起動の用意（worktree と範囲の基点）の git を tick の外の worker へ（2026-12-14）

task 01M9TKRZ0PH8VW6176H4X0EGS8（進捗 `agent-docs/progress/2026-12-14-wu-prepare-offtick.md`）。task 01M9T1CGCHWKGSQB93PNDQ4NAR の進捗の「提案」1 の
(b)（WU の起動と段の統合）を扱う。trace (d) の表の #5・#6・#7・#9・#18 を今の main で確かめ直した表（移した・残した理由）は進捗に置く。

実装前 brief:
1. 原因: dispatch の入口 `Dispatcher::dispatch_one`（tick の段 `dispatch_ready`）は、WU の run の admission の fact `WorkUnitFact::Workspace`・`ScopeEnv`
   を集めるときに、Task と WU の worktree の `git worktree prune`・`add`（`LocalWorktree::ensure_blocking`・`integration::ensure_wu_worktree`）、
   replan の後の WU ブランチの退避（`integration::archive_wu_branch`）、基点の解決（`integration::rev_parse`・`dependency_base`）、範囲の基点の
   snapshot（`dispatcher/wu_base.rs` の `scope_env`。上限なしの `rev-parse`・`read-tree`・`add`・`write-tree`・`commit-tree`・`ls-files`・
   `update-ref`）を tick の thread で同期に走らせる。NFS で返らなければ tick が返らない（D1 違反）。
2. owner: WU の起動の判断（admission の順と止め方）は `Dispatcher::dispatch_one` と `dispatch_admission::admit`（変えない）。用意の失敗の
   backoff と、用意の worker と答えの状態は `ExecutionCoordination`（既に `wu_prepare_failures` を持つ。ADR 2026-11-11 dispatcher-state-ownership D1）。
   git を走らせる部分は新しい module `crate::wu_prepare`（`dispatcher` を使わない。`dispatcher` → ここ の一方向。`wu_base.rs` は
   `wu_prepare/scope.rs` に移した）。
3. 再利用: §18 の `ReviewSyncRuns`（task ごとの std の thread・`JoinHandle`・`still running` の log・試験用の切替）と同じ形、D5 の「答えが無ければ
   見送り、揃った後の tick が今までと同じ判断で進める」、`integration` の関数（変えない）、`scope_env`（中身は変えない）、§17 の偽の git
   （`GitGate`・`tick_waited_for_git`）。
4. 選択肢:
   - **採用**: 2 つの fact を「store から仕事（`WorkspaceJob`・`ScopeJob`）を決める部分」と「git を走らせる部分」に分け、後者を WU と仕事の種類ごとの
     worker（std の thread）で走らせる。答えが無ければ入口はその WU を見送り（`Ok(false)`、`wu_prepare_pending`）、答えが揃った後の入口が今までと
     同じ admission の順（`Workspace` → disk → `ScopeEnv`）で進める。
   - 2 つの fact を 1 つの worker の仕事にまとめる: tick は 1 つ減るが、範囲の基点の snapshot を disk の判定より前に取ることになり、admission の順
     （ADR 2026-11-14 dispatch-admission-order）が変わる。採らない。
   - 用意の答えを DB に持つ（「worktree の用意を待つ」WU の状態を足す）: 再起動を跨げるが、task-core の型・migration・画面の変更になる。用意は冪等で
     git の状態から作り直せるので process 内に持つ。
5. 新しい状態・分岐・fallback・port: process 内の `WuPrepareRuns`（`ExecutionCoordination` の欄 `wu_prepare_runs`。WU と種類ごとの仕事・開始時刻・
   `JoinHandle`・答え）。試験用の切替は §18 の `TestHooks::review_sync_off_tick` を `git_off_tick` に改名して 1 つにした（既定 `false` は、入口が
   起こした worker の終わりをその場で待つ。本番には無い）。fallback・port は無し。
6. 撤去: `dispatch_one` の `ScopeEnv` の中の `ensure_blocking` と `scope_env` の同期の呼び出し、`prepare_work_unit_workspace` の中の git の呼び出し
   （worker の `prepare_workspace` に移した。写しは残さない）、`dispatcher/wu_base.rs`（`wu_prepare/scope.rs` へ移した）、`dispatcher.rs` の
   `WorkUnitWorkspace`・`WuPrepareError` の定義（`wu_prepare` へ移した）、試験用の切替の名前 `review_sync_off_tick`。
7. 不変条件: tick の thread は WU の起動の用意の git を待たない（`tick_git_stall_wu_prepare_tick_returns_while_worktree_add_and_scope_block`）。用意が
   揃うまで WU の run は起きず、揃った後の入口が同じ worktree・範囲の基点で run を起こす（同じ試験と、既存の並列 WU・replan の試験。`replan_rebase.rs`
   の 3 件・`work_units.rs` の並列の試験は判定を変えていない）。

決定:
- **worker は WU と種類ごとに高々 1 本。** `WorkUnitFact::Workspace` は `WuPrepareRuns::workspace`、`ScopeEnv` は `WuPrepareRuns::scope` に仕事を渡す。
  同じ仕事の答えがあれば使い、走っていれば見送り、無ければ worker を起こして見送る。仕事（Task の作業場所・WU の key・`rebase_pending`・
  `base_commit`・同じ工程の依存先の行・ブランチの接頭辞）が変われば答えを捨ててやり直す。
- **worktree の答えは範囲の基点を使うまで残す。** 入口は tick ごとに admission の fact を集め直すので、`Workspace` の成功の答えは `ScopeEnv` の答えを
  使うときまで残す（disk の待ちの間も残る）。`ScopeEnv` の答えを使ったら、その WU の答えを両方捨てる（この後で admission が route などで止まれば、
  次の入口は用意をやり直す。用意は冪等）。失敗の答えは使った時に捨て、今までどおり `retry_wu_prepare` の backoff（`MAX_WU_PREPARE_ATTEMPTS`）に渡す。
  使われない答えは 600 s で捨てる（作業場所が変わった古い答えを使い続けない）。`ScopeJob` の worker は worktree を `ensure_blocking` で確かめ直してから
  snapshot を取る（今までと同じ）。
- **`in_flight` に数えない。** draining の instance は新しい WU を起こさない（worker も起こさない）。走っている worker を待つと、上限の無い `scope` の
  git（`wu_prepare/scope.rs` は今までどおり `Command::output()`）が handoff を止めうる。途中で process が終わったときの扱いは下の再起動の節。

**結果を待つ間の状態の見せ方:**
- WU は `pending`・`ready` のまま（`running` にならない）、task の状態も変わらない（並列 WU の 1 本目なら task は ready、2 本目以降は running）。WU の run は起きず、GUI は
  今までの dispatch 前の待ちと同じ表示。入口は `wu_prepare_pending; started off the tick`（debug）を出し、worker が走っている間は tick ごとに
  `work unit prepare still running`（`work_unit_id`・`kind`・`running_secs`。600 s 未満は debug、以上は warn。§17・§18 と同じ閾値）を出す。
  `TaskWait` は足していない（見送りは D5 の `repo_facts_pending` と同じ扱いで、`report.idle` にも数えない。task は ready か running なので idle にならない）。
- git が返らない間も tick は返り、`slow tick` の段 `dispatch_ready` にその時間は入らない。git が返った後の入口が、今までと同じ処理（用意の失敗は
  `on_work_unit_prepare_failed` の記録と backoff、成功なら WU の run の起動）に進む。WU の起動は、用意を始めてから少なくとも 2 tick（worktree・範囲の
  基点）遅れる。

**daemon の再起動（handoff を含む）のときの扱い:**
- worker と答えは process 内だけにある。用意の途中で process が終わると答えは失われ、DB には何も書いていない（WU の行・events は入口が答えを
  使うときと run の起動のときに書く）。次の daemon の入口は用意を最初からやり直す。`ensure_blocking`・`ensure_wu_worktree` は既にある worktree を
  使い回し、登録だけ残った worktree は `git worktree prune` で掃く。範囲の基点は `snapshot.json` を rename で置くので、途中で切れたら作り直し、
  置けていれば読むだけ（WU id ごと。今までと同じ）。`rebase_pending` の WU で退避が済んでいれば、次の `archive_wu_branch` は退避するブランチが
  無く、新しい起点から作り直す。今までの code で tick の途中で process が終わったときと同じ。
- live handoff では、旧い daemon の worker の git の子が process の後も残りうる。新しい daemon の用意と同じ worktree に重なると、git の錠で片方が
  失敗し、一時的な失敗として backoff の後にやり直す（今までの「同じ repo に複数の task が worktree を作る」ときと同じ扱い）。

**残したもの（同じ D1 の原則で後続が移す。理由は進捗の表）:** 段の統合（`start_integration` の `ensure_blocking`・`finish_phase_integration` の
`remove_wu_worktree`・`schedule_merge_repair` の `diff_stat`・木の子の `child_base_commit`・`remove_integrated_child_worktrees`）、WU の完了処理
（`commit_work_unit` の `commit_all`・`worker_finish.rs` の `uncommit`・`tree_units.rs` の `uncommit_since`・WU の検査の前の `scope_env`（作らない読み））、
run の開始 HEAD と write-set（`write_set_record.rs`）、run の文脈の `repo_doc_items`。どれも結果をその tick の状態遷移・起動の引数に使う。

試験:
- `tick_git_stall_wu_prepare_tick_returns_while_worktree_add_and_scope_block`（`dispatcher/tests/tick_git_stall_wu_prepare.rs`）: phase のある WU の
  `git worktree add -b celeris-wu/<task>/<key>` と範囲の基点の `git ls-files --others --exclude-standard` を FIFO で止め、tick が返ること、worker が走って
  いる間の tick も返り WU の run を起こさないこと、gate を開けた後に WU の worktree と `refs/celeris/wu-base/<wu_id>` ができ、その後の tick が WU の run を
  1 回起こして task が `done` になることを確かめる。直す前の code では tick が 2 本の git で止まり、観測の上限（5 s）ごとに見張りが gate を開けて落ちる
  （exit 100、10.3 s）。見張り（`tick_waited_for_git`）は tick が返るまで 5 s ごとに 1 本開けるようにした（同じ tick が 2 本以上の git で止まっても試験が終わる）。
- 既存の WU・replan の試験は判定を変えていない（既定の `git_off_tick = false` で入口が worker の終わりを待つ。`replan_rebase.rs` の fixture は
  `prepare_work_unit_workspace` に `wait_here = true` を渡す）。
- dagbench の drive（`crates/campaign/src/dagbench/celeris_side.rs`）は本番と同じ経路（試験用の切替は無い）で dispatcher を回すので、用意の worker の
  答えを待つ tick を「静止」と数えて論理時計を進め、`stuck` で落ちた（直した後の最初の test-affected で dagbench 42 件）。repo facts の読み（§15）と同じく、
  `TickReport::wu_prepare_pending`（worker が走っている、または終わったが未回収の答えを初めて報告する tick）の間は静止と数えない。未回収の答えを
  pending と報告するのは 1 回だけ: admission がこの fact より前（slot の待ちなど）で止まり続ける WU の答えは読まれないので、ずっと pending にすると
  drive が論理時計を進めず、`dagbench_overhead` の `ofat_camp_4`・`ofat_load_lo` が 600 s の上限で止まった。本番の判断には使わない。

## 21. dep-wait-offtick: 依存の待ち（依存先の取り込みの読み）の git を tick の外の worker へ（2026-12-14）

task 01M9TKRZ2W0HAVXA635A04YJJK（進捗 `agent-docs/progress/2026-12-14-dep-wait-offtick.md`）。task 01M9T1CGCHWKGSQB93PNDQ4NAR の進捗の「提案」1 の
(c)（依存の待ち。trace (d) の表の #12）を扱う。3 つの呼び出し元を今の main で確かめ直した表は進捗に置く。

実装前 brief:
1. 原因: `task_ops::dep_integration::dependency_state`（依存先の branch `celeris/<id>` が repo の既定 branch に入ったかの `rev-parse`・
   `symbolic-ref`〈`changes::resolve_default_branch`〉・`merge-base --is-ancestor`〈`stranded::ancestor`〉）を、tick の段 `dispatch_ready` の
   `integration_wait`（root 同士の `depends_on`、ADR 2026-10-17）、`settle_and_tree_units` の `settle_external`（計画の unit の `task:` 依存、
   ADR 2026-11-11 D2）、木の生存確認の `node_liveness_facts`（同 D3・D5）が tick の thread で同期に呼ぶ。同じ段 `check_liveness_and_stagnation`
   の停滞の判定（`check_stagnation` → `task_ops::stagnation::gather` → `task_ops::wait::task_waits` → `plan_waits_of` → `resolve_pending_units`。
   ADR 2026-10-27-project-stagnation-inbox D3）も、`task_unscheduled_secs`（既定 1800 s）を過ぎた ready の task の待ちの理由を組むときに同じ git を
   その場で読む（初回の review が見つけた 4 つ目の読み手）。NFS で返らなければ tick が返らない（D1 違反）。
   4 か所は同じ答え（依存先ごとに「既定 branch に入ったか」）を毎 tick 別々に読んでいた（取り込み済みの記憶 `integrated_deps` だけ共有）。
2. owner: 取り込みの判定（待ちの理由の組み立て）は `task_ops::dep_integration`（変えない）。読みの答えの持ち場は `ExecutionCoordination`
   （`integrated_deps` の owner。ADR 2026-11-11 dispatcher-state-ownership D1）。git を走らせる部分は新しい module
   `task_ops::dep_integration::reads`（task-ops に置くのは、API の一覧・詳細（`task_ops::wait::task_waits`）と task-ops の試験が同じ関数で
   その場の読みをするため。dispatcher は `ExecutionCoordination` の欄から読む）。
3. 再利用: §20 の `WuPrepareRuns` の形（仕事ごとの std の thread・`JoinHandle`・`still running` の log・`wait_here`・`pending`）、
   ADR 2026-10-17 D2 の「取り込み済みは覚える（既定 branch は前にしか進まない）」、`TaskWait::DependsOnIntegration` と
   `TaskWait::TaskDependency`（理由の型と画面）、§17 の偽の git（`GitGate`・`tick_waited_for_git`）、既存の `dep_integration.rs`・
   `unit_task_deps.rs` の判定の試験（判定は変えない）。
4. 選択肢:
   - **採用**: `dependency_state` を「git で読む部分（`reads::read_git`）」と「store と読みの答えから待ちの理由を組む部分
     （`dependency_wait`）」に分け、前者を依存先ごとの worker（std の thread、依存先ごとに高々 1 本）で走らせる。答えは
     `DepIntegrationReads`（`ExecutionCoordination` の欄 `dep_reads`）が持ち、3 つの読み手は `DepReader`（この tick の読み手の手元）で同じ答えを
     読む。答えが無い間は `IntegrationWaitCause::Reading`（root の `depends_on`）・`TaskDependencyCause::Reading`（unit の `task:` 依存）
     として待つ。停滞の判定は `task_waits` に渡す `MemoryWaits`（dispatcher のメモリの待ちの材料）に同じ読み手を載せる。
   - 答えが無い間を「待ち無し」として黙って見送る（D5 の `repo_facts_pending` と同じ）: root の依存元は `ready` のまま理由が無く、
     `is_idle` が「進む物が無い」と数え、GUI の待ちの理由が消える。人に見えないので採らない。
   - 答えを DB に持つ: 再起動を跨げるが、読みは git の状態から作り直せる（冪等）。process 内に持つ（§18・§20 と同じ）。
   - 読むたびに答えを捨てる（次の読み手は pending）: 同じ tick の 3 つの読み手のうち最初の 1 つだけが答えを使い、残りが pending になって
     判定が tick ごとに揺れる。採らない。「最後に読めた答え」を残す。
5. 新しい状態・分岐・fallback・port: process 内の `DepIntegrationReads`（依存先ごとの仕事〈Local repo の一覧〉・開始時刻・`JoinHandle`・
   最後に読めた答え・最後に読んだ tick、取り込み済みの集合）。task-core の `IntegrationWaitCause::Reading` と `TaskDependencyCause::Reading`
   （API の schema と GUI の `wait-reason.tsx` の文言に及ぶ。人の操作待ちではない）。`TickReport::wu_prepare_pending` は `offtick_pending`
   に改名し、依存先の読みの pending も含める（dagbench の drive が静止と数えないため。§15・§20 と同じ）。`task_ops::wait::MemoryWaits` の欄
   `dep_reader`（`with_dep_reader`。渡さない呼び元はその場で読む）。fallback・port は無し。
6. 撤去: `ExecutionCoordination::integrated_deps`（`BTreeSet`）とその accessor、`integration_wait`・`dependency_integration`・
   `resolve_pending_units`・`settle_external` の `integrated: &mut BTreeSet<TaskId>` の引数、`dependency_state` の同期の git、
   `TickReport::wu_prepare_pending` の名前。
7. 不変条件: tick の thread は依存先の取り込みの git を待たない（`tick_git_stall_dep_integration_tick_returns_while_merge_base_blocks`・
   `tick_git_stall_unit_task_dependency_tick_returns_while_merge_base_blocks`・
   `tick_git_stall_stagnation_unit_task_dependency_tick_returns_while_merge_base_blocks`）。答えが無い間、依存元は起きず unit は上がらない。答えが
   揃った後の判定は今までと同じ（`dep_integration.rs`・`unit_task_deps.rs`・`task_waits.rs`・`needed_before_hold.rs` の既存の試験。
   判定の assert は変えていない）。

決定:
- **worker は依存先ごとに高々 1 本。** 読み手（`DepReader::state`）は、取り込み済みの依存先なら git も store も読まずに「取り込み済み」、
  答えが無ければ worker を起こして `None`（`dep_integration_pending; started off the tick`）、走っている間は tick ごとに
  `dependency integration read still running`（`running_secs`。600 s 未満は debug、以上は warn。§17〜§20 と同じ閾値）を出す。
- **答えは「最後に読めた答え」として残す。** 取り込み済みの答えは取り込み済みの集合に移して残す（ADR 2026-10-17 D2）。未取り込みの答えは
  残し、前の tick に読んだ答えを別の tick の読み手が読んだとき次の読みを起こす（読みの回数は今までと同じ tick ごとに 1 回。答えは 1 tick
  遅れる）。同じ tick の 3 つの読み手は同じ答えを読む。仕事（依存先の Local repo の一覧）が変われば答えを捨てて読み直す。600 s 読まれない
  答えは捨てる（依存元が終わった・依存を外した後に worker を起こし続けない）。worker の panic は答え無しとし、次の読み手が読み直す。
- **待ちの理由は `reading`。** root の `depends_on` は `TaskWait::DependsOnIntegration { cause: reading }`、unit の `task:` 依存は
  `TaskDependencyCause::Reading`（`is_ended` は `false`。木の生存確認では名指しの待ち `task_dependency` で、停滞ではない）。
  `is_idle` は `reading` の待ちを idle に数えない（次の tick で進みうる）。
- **`task_waits` の読み手は呼び元が決める。** dispatcher の停滞の判定（`check_stagnation`）は `MemoryWaits::with_dep_reader(coord.dep_reader())`
  で worker の答えを渡す（同じ tick の他の読み手と同じ答え。答えが無ければ `reading` の待ち）。読み手を渡さない呼び元（API の一覧・詳細・木、
  `celerisctl`、受信箱）は `DepReader::inline`（worker を起こさずその場で git を読む。今までと同じ）で読み、1 回の呼び出しの中で取り込み済みの
  答えを共有する。task-ops の試験も同じ。受信箱は tick loop（notify の triage・知識整理・CoS chat の triage）からも呼ばれるが、`task_waits` に
  渡すのは draft だけで、draft の root は計画を採用しない（計画は run の終わりに採用し、draft は走らない）ので pending の unit が無く、木の子は
  `dependency_integration` の手前で返る。どちらも git を読まない。
- **`in_flight` に数えない。** draining の instance は新しい task を起こさないので読みの答えを待たない。走っている worker の git の子は
  process の終わりで切り離される（下の再起動の節）。

**結果を待つ間の状態の見せ方:**
- root の依存元: task は `ready` のまま。一覧・詳細の待ちの理由（snapshot の `task_waits` → GUI）に「依存先 <id> の取り込みを確かめている」
  （`depends_on_integration` / `reading`）が出る。答えが出ると今までの `unmerged`・`delivery_skipped`・`held`・`discarded` か、待ち無し（起動）に
  変わる。
- 計画の unit の `task:` 依存: unit は `pending` のまま、task の状態も変わらない。dispatcher の生存確認は `task_dependency`（`reading`）の
  名指しの待ちで、`StallDetected` を出さない。API の一覧・詳細はその場で読むので `unmerged` などの今までの理由を出す（dispatcher の答えが
  遅れている間も GUI の理由は git の今の状態）。
- 停滞の判定: `reading` も待ちの理由に数え（`ReadyTaskFact::waiting`）、`task_unscheduled` を出さない。
- git が返らない間も tick は返り、`slow tick` の段 `dispatch_ready`・`settle_and_tree_units`・`liveness` にその時間は入らない。読みが
  返った後の tick（答えを読んだ tick の次）が今までと同じ判定で進む。依存元の起動は、依存先が既定 branch に入ってから 2 tick（読み直し
  の起動・答えの読み）遅れる。

**daemon の再起動（handoff を含む）のときの扱い:**
- worker と答えは process 内だけにある。読みの途中で process が終わると答えは失われ、DB には何も書いていない（待ちの理由は snapshot
  の観測値、unit の昇格は答えを読んだ tick が書く）。次の daemon の最初の読み手が worker を起こし直し、答えが揃うまで `reading` で待つ
  （今までの `integrated_deps` が再起動で失われるのと同じ）。
- live handoff では、旧い daemon の worker の git の子（読むだけ。`merge-base`・`rev-parse`）が process の後も残りうるが、repo を書かない
  ので新しい daemon の読みと干渉しない。

試験:
- `tick_git_stall_dep_integration_tick_returns_while_merge_base_blocks`（`dispatcher/tests/tick_git_stall_dep_integration.rs`）: root の
  依存先の `merge-base --is-ancestor <head>` を FIFO で止め、tick が返り依存元が `reading` で待つこと、worker が走っている間の tick も返る
  こと、gate を開けた後の tick が `unmerged` を出すこと、main に merge した後は最後に読めた答えのまま 1 tick 待ち、読み直しの答えで
  起きること（取り込み済みの集合に入る）を確かめる。直す前の code では tick が git で止まり、観測の上限（5 s）で見張りが gate を開けて落ちる
  （exit 100、5.3 s）。
- `tick_git_stall_unit_task_dependency_tick_returns_while_merge_base_blocks`（同じ file）: 計画の unit の `task:` 依存先の同じ git を止め、
  tick が返り unit が `pending` のままであること、gate を開けた後も `unmerged` で待つこと、merge の後の読み直しで `task_dependency_met` で
  上がること、`StallDetected` が出ないことを確かめる。直す前の code では `settle_external` と生存確認の 2 本の git で止まり、見張りが
  2 回 gate を開けて落ちる（exit 100、10.4 s）。
- `tick_git_stall_stagnation_unit_task_dependency_tick_returns_while_merge_base_blocks`（同じ file）: 停滞の判定を有効にし
  （`task_unscheduled_secs` 1800 s、注入した時計を 1 h 先に置く）、計画の unit の `task:` 依存先の同じ git を止める。停滞の判定が走る 2 回目の
  tick も返り、owner が `task_unscheduled` にならないこと、gate を開けた後の `unmerged` の待ちでも停滞にならないことを確かめる。直す前の
  code（`task_waits` がその場で読む）では 2 回目の tick が停滞の判定の git で止まり、見張りが 2 回 gate を開けて落ちる（exit 100、10.3 s）。
- 既存の `dep_integration.rs`・`unit_task_deps.rs`・`task_waits.rs`・`needed_before_hold.rs`・`cron_jobs.rs` の試験は判定を変えていない
  （既定の `git_off_tick = false` で読み手がその場で git を読む）。

## 22. repair-finish-offtick: 統合の repair の WU の run の完了処理の作業ツリーの読みを tick の外の worker へ（2026-12-14）

task 01M9TKRZ53Q50CC1CQ03FV1N1Q（進捗 `agent-docs/progress/2026-12-14-repair-finish-offtick.md`）。task 01M9T1CGCHWKGSQB93PNDQ4NAR の進捗の「提案」1 の
(d)（trace (d) の表の #8、`dispatcher/worker_finish.rs` の `repair_git`）を扱う。#8 を今の main で確かめ直した表（移した・残した理由）は進捗に置く。
`worker_finish.rs` は高 risk の path class `worker-finish`（不変条件 `completion-not-self-reported`・`lease-single-holder`・`budget-unknown-cost-stops`）に当たる。

実装前 brief（設計 brief）:
1. 原因: 統合の repair の WU（`integration-repair-N`）の run の完了処理（tick の段 `drain_completions` の `on_worker_finished` と、WU の検査の後の
   `on_work_unit_checks_finished`）は、結果を信じてよいか（`integration_repair_result_trusted`: `status`・`symbolic-ref`・`rev-parse --git-path`・
   `merge-base --is-ancestor` ×2）と打ち切りの fallback（`integration_repair_exhaustion`: `rev-parse HEAD`・`symbolic-ref`・`rev-parse --git-path`・
   `status`）を、上限の無い `git`（`repair_git`）で tick の thread から読んでいた。NFS で返らなければ tick が返らない（D1 違反）。
2. owner: run の終わりの判定と書き込み（`finish_worker_result_with`・`run_settlement::settle_work_unit`・`write_run_end`）は変えない。git を読む部分は
   新しい module `crate::repair_finish`（`dispatcher` を使わない。`dispatcher` → ここ の一方向）。worker と答えは `ExecutionCoordination` の下位 owner
   `ProcessTable` の欄 `repair_finish`（WU の検査の `checking` と同じく「run の完了を手元に持つ」process の表。ADR 2026-11-11 dispatcher-state-ownership D1）。
3. 再利用: §18・§20 の形（std の thread・答え・`still running` の log・600 s の閾値・試験用の切替 `TestHooks::git_off_tick`）、WU の検査の
   「完了を tick の外で処理してから `Completion` で戻す」経路（`spawn_work_unit_checks` → `Completion::WorkUnitChecks`）、`drain_completions`
   （変えない）、§17 の偽の git（`GitGate`・`tick_waited_for_git`）。
4. 選択肢:
   - **採用**: 完了処理を「読みの段」と「確定の段」に分ける。入口（`on_worker_finished`・`on_work_unit_checks_finished`）は store から仕事
     （`RepairJob`: worktree・branch・repair の前と取り込む先の commit）を決め、答えが無ければ worker を起こして何も書かずに返る。worker は
     事実（`RepairFacts`）を読んで答えを置いた後に、受けた完了（`Completion::Worker`・`Completion::WorkUnitChecks`）をそのまま送り直す。送り直された
     完了の入口が答えを使い、今までと同じ判定（`RepairFacts::trusted`・`RepairFacts::exhaustion`）で確定する。
   - 打ち切りの巻き戻し（`rebase --abort`・`reset --hard`）も読みの段で走らせる: 打ち切りは run の終わりの書き込みの transaction の中で決まる
     （他の unit の決定の止め `hold_for_other_decisions` が打ち切りを消す）ので、書く前に巻き戻すと止めた WU の作業ツリーを戻してしまう。さらに、
     巻き戻した後・確定の前に daemon が入れ替わると、次の daemon の孤児の回収（`result.json` が done なら確定する）が巻き戻した作業ツリーを読み、
     repair の前の commit を含む clean な tree を「信じてよい結果」と判定してしまう。採らない。
   - 巻き戻しを確定の後の worker で走らせる: 打ち切りの記録（`IntegrationRepairExhausted.fallback`・`rollback_to_sha`）と task の遷移（review か人の
     確認か）が巻き戻しの結果に依る。確定の後に回すと、記録と遷移を巻き戻しの後まで延ばす新しい状態が要り、途中で daemon が入れ替わると巻き戻しを
     やり直す仕組みも要る。この task の範囲を超えるので採らない（「提案」に書く）。
   - 答えを DB に持つ: 読みは冪等で作業ツリーから作り直せるので process 内に持つ（§20 と同じ）。
5. 新しい状態・分岐・fallback・port: process 内の `RepairFinishRuns`（run ごとに高々 1 本の worker と答え。段 `RunEnd`・`AfterChecks`）。`ProcessTable` の欄
   `repair_finish`。`ExecutionCoordination::offtick_pending`（§20・§21・§22 の pending の和。`TickReport::offtick_pending` の正本）。試験の既定の
   その場の読みは `RepairFinishRuns` の `wait_here`（`set_git_wait_here` が写す。本番は常に `false`）。run の単位の「手元にあるか」に読みを足す
   `ProcessTable::holds_run`（WU の検査 `checking` と `repair_finish` の和。`ownerless_runs::holds_run_or_check`・`Dispatcher::holds_run_in_hand` が
   `is_checking` の代わりに使う。`is_checking` は試験だけに残した）。`ProcessTable::in_flight` に読みの run の数（`RepairFinishRuns::in_flight`）を
   足した（drain の待ち）。fallback・port は無し。
6. 撤去: `worker_finish.rs` の `repair_git`・`rollback_integration_repair`（`repair_finish` へ移した。写しは残さない）、
   `Dispatcher::integration_repair_result_trusted`（`RepairFacts::trusted` と入口の `repair_wait` に置き換えた）、`integration_repair_exhaustion` の
   worktree の探索と git の読み（引数の答えを使う）、`ExecutionCoordination::dep_reads` の本番の呼び元（`offtick_pending` に寄せ、試験だけが使う）。
7. 不変条件: tick の thread は repair の完了処理の読みの git を待たない（`tick_git_stall_repair_finish_*` の 3 件）。読みが揃うまで run の終わりは確定せず
   （WU は running、`WorkerFinished`・`IntegrationRepairExhausted` を書かない）、揃った後の確定は今までと同じ判定（`target_sync.rs` の
   `integration_repair_exhausted_*` の 3 件・`needed_before_hold_settle_race.rs` の (6) は判定を変えていない）。完了は今までどおりレビュアーと検査が決め
   （`completion-not-self-reported`）、確定の前に lease を照らす（`lease-single-holder`）。quota の返却は確定のときに 1 回（`budget-unknown-cost-stops`）。
   読みの間（検査の entry が外れた検査の後の読みを含む）も run は手元にあり、lease の照合・手渡しの検査の引き継ぎ・`result.json` からの確定が同じ run を
   二重に確定しない（`tick_git_stall_repair_finish_after_checks_read_blocks_without_stalling_tick` の `holds_run_or_check`・`finalise_from_result_json`
   の assert）。確定が取り出さなかった答えは手元に残り続けない（`repair_finish::tests::untaken_answer_is_dropped_after_the_resend_was_drained`）。

**結果を待つ間の状態の見せ方:**
- run の終わり（`RunEnd`）: 入口は run を `RunSupervisor` の run の表から外さない（`take_running_by_run_id` は答えが揃った後）。run は手元にあり
  （`holds_task_in_hand`）、並列度（`in_flight`）に数え、GUI と API では task・WU とも `running` のまま見える（run の process は終わっている）。
  lease は延ばさない。`WorkerFinished`・WU の遷移・`IntegrationRepairExhausted` は書かない。
- WU の検査の後（`AfterChecks`）: 検査の entry（`checking`）は `drain_completions` が外す。読みの worker を `ProcessTable` の `repair_finish` に持つので、
  `ExecutionCoordination::holds_task` が真のまま（孤児の回収の対象にならない）。並列度（`in_flight`）にも `ProcessTable::in_flight` が数える
  （attempt 3 で足した。run の表に残した `RunEnd` の run は 2 重に数えるが、使い手は drain の 0 の判定・dagbench の静止・log だけ）。
  lease は検査が延ばした期限のまま。run の単位でも
  `ProcessTable::holds_run` が真なので（読みが走っている間と、答えを置いて送り直した完了がまだ処理されていない間）、毎 tick の手渡しの検査の引き継ぎ
  （`take_over_handed_off_checks`）・工程の lease の照合（`reconcile_parallel_tasks`）・`finalise_from_result_json` はこの run を手元に無いものとして
  `result.json` から確定し直さない（検査の entry を持つ間と同じ扱い）。`result.json` からの確定（手渡しの引き継ぎ・lease の期限）が起こした `RunEnd` の
  読みも同じで、run は run の表に無いが `holds_run` が真になる。
- worker が走っている間は tick ごとに `integration repair finish read still running`（`task_id`・`run_id`・`running_secs`。600 s 未満は debug、以上は warn）、
  起こしたときに `integration repair finish read started off the tick`（debug）を出す。`TickReport::offtick_pending` は worker が走っている間と、終わったのを
  初めて見た tick で真（dagbench の drive の静止の判定。本番の判断には使わない）。`TaskWait` は足していない（task は running で待ちの理由を出さない）。
- git が返った後: worker は答えを置いて完了を送り直し、次の tick の `drain_completions` が確定する。確定は、読みを始めてから少なくとも 1 tick（検査の
  ある run は検査の前後の 2 回の読みで 2 tick）遅れる。
- 読みの間に lease が切れたら、今までの lease の回収と同じく `ReclaimReason::Expired` で回収する。後で送り直された完了は `run_holds_lease` で古い結果と
  して捨てる（`stale worker result discarded`）。確定が取り出さなかった答え（古い結果として捨てた run・検査へ進んだ run の `RunEnd` の答え・試験の
  その場の読みの残り）は、`TickReport::offtick_pending` を作る `RepairFinishRuns::pending`（各 tick の `drain_completions` の後）が、worker が終わったのを
  見た次の tick に外す（送り直した完了はその間の `drain_completions` で処理済み。`drain_completions` が途中で抜けて未処理のまま外しても、届いた完了は
  答えが無いので読みを起こし直す）。外した後は `holds_task`・`holds_run` に数えない。

**daemon の再起動（handoff を含む）のときの扱い:**
- 読みの段は何も書かない（作業ツリーも DB も変えない）。worker と答えは process 内だけにあり、途中で process が終わると失われる。
- SIGTERM で止まる daemon（`interrupt_runs_on_shutdown`。F5-fix6）は、まず届いた完了を処理する（送り直しが届いていれば答えで確定する）。run の表に
  残した run（`RunEnd` の読みの間）は今までの手元の run と同じ経路を通る: run が error でない終端の `result.json`（done など。終わった repair の run は
  ふつうこれ）を書き終えていれば DB は触らず、次の daemon の孤児の回収が `result.json` から確定する。`result.json` が無い・error なら
  `interrupted: daemon shutdown`（`cancelled`）にして InfraRequeue で戻す（この task で試験は足していない）。`AfterChecks` の読みの間に止まった task は
  lease を持ったまま残り、次の daemon が孤児の回収（`result.json` から確定し、検査をやり直す。2026-10-04 WU 検査の引き継ぎと同じ）か lease の期限で
  扱う。どちらも読みを最初からやり直すので、前の daemon の途中の読みは判定に入らない。
- live handoff の draining の daemon は `in_flight == 0` で exit する。読みの間の run は `in_flight` に数える（`RunEnd` は run の表、`AfterChecks` は
  `ProcessTable::in_flight`）ので、draining の daemon は読みと送り直された完了の確定を待ってから exit する（送り直された完了は今までの完了と同じく
  処理する。新しい仕事を起こさないだけ）。`drain_force_abort` の打ち切り（`abort_all_runs`）は読みの worker（std の thread）を止めず、process の
  終わりで失われる（次の daemon が上と同じく扱う）。旧い daemon の worker の git の子は process の後も残りうるが、読みだけなので作業ツリーは変えない。

**残したもの（理由は進捗の表）:** 打ち切りの巻き戻し（`rollback_integration_repair`: `symbolic-ref`・`status`・`reflog`・`rev-parse --git-path`・
`rebase --abort`・`reset --hard`・`rev-parse HEAD`。上限なし）は確定の段（tick の thread）に残した。読みの答えで作業ツリーが repair の前の commit の
ままなら git を使わずに fallback にするので、tick で走るのは「打ち切りが決まり、作業ツリーが repair の前から動いた」run だけ（結果を信じられない
`ResultUntrusted` は必ずここに当たる）。上の選択肢の理由で、確定の書き込みと巻き戻しの順序を変える設計（記録の延期とやり直し）が要る。

試験（`dispatcher/tests/tick_git_stall_repair_finish.rs`。偽の git は `merge-base --is-ancestor <repair の前の commit> HEAD` だけを止める。`GitGate::blocked`
（止めた git の印）で git が止まったのを出来事として待つ）:
- `tick_git_stall_repair_finish_tick_returns_while_trust_read_blocks`: 失敗で終わった repair の run。読みが返らない間も tick は返り、WU は running、
  `WorkerFinished`・打ち切りは無い。gate を開けた後の tick が巻き戻しなしの fallback（`(true, None)`）を 1 回記録する。
- `tick_git_stall_repair_finish_untrusted_result_rolls_back_after_the_read`: 結果を信じられない run。読みの後の確定が repair の前の commit へ巻き戻す。
- `tick_git_stall_repair_finish_after_checks_read_blocks_without_stalling_tick`: 信じられる結果の run は検査を走らせ、検査の後の読みもまた止まる。
  2 回の読みのどちらの間も tick は返り、2 回目が揃うまで確定しない。
- 直す前の code では 3 件とも tick が git を待ち、観測の上限（5 s）で見張りが gate を開けて「tick は … を待たない」の assert で落ちる（5.7 s・7.6 s・10.7 s）。
- 3 件目は検査の後の読みが止まった間に、run が手元にあること（`holds_run_or_check`・`holds_task_in_hand`）、`in_flight` が 0 でないこと（attempt 3。
  `ProcessTable::in_flight` に数える前の code では「検査の後の読みの間は in_flight に数える」で落ちる）と、`result.json`（done）を置いても
  `finalise_from_result_json` が `false` を返すこと（同じ run を二重に確定しない）も確かめる。`holds_run` を足す前の code では、前者が
  「検査の後の読みの間も run は手元にある」で、前者を外すと後者が「読みの間の run を result.json からもう一度確定しない」で落ちる。
- `repair_finish::tests::untaken_answer_is_dropped_after_the_resend_was_drained`: 送り直した後に誰も取り出さない答えは、終わったのを見た次の `pending` で
  外れ、`holds_run`・`holds_task` が偽になる。

## 23. offtick-rest: root 完了の要約の事実・評価 run の起動・doc gardener の git を tick の外の worker へ、worktree の git の残り（2026-12-15）

task 01M9TKRZ7966JJ4ZQZ1GJFY6M6（進捗 `agent-docs/progress/2026-12-15-offtick-rest.md`）。task 01M9T1CGCHWKGSQB93PNDQ4NAR の進捗の「提案」1 の
(e)（trace (d) の表の #14・#15・#17）と、人の決定（2026-12-15。task 01M9TK04JT56 の進捗 `2026-12-14-git-launch-unify.md` の「提案」1・2）を扱う。
表を今の main で確かめ直した結果（移した・残した理由）は進捗に置く。

実装前 brief:
1. 原因: tick の段 `tick_cos_chat_launch` の root 完了の要約（`CosChatLaunch::root_done_advance`）は、事実を作るときに進捗ファイルを
   `root_done_probe::progress_markdown`（上限なしの `git grep`・`git show`）で読む。段 `tick_eval_trials` の評価 run の起動
   （`Dispatcher::start_eval_trial`）は上限なしの `git worktree add --detach` を走らせる。tick loop は `doc_gardener::tick` を同期に呼び、その
   pass は既定 branch の名前が設定されていない repo で `resolve_default_branch`（`symbolic-ref`・`rev-parse`）、走査が期限に来た repo で
   監査（`docs_maintenance::audit_with_policy` の `ls-tree`・`show`・`log`。上限つき）を読む。NFS で git が返らなければ tick が返らない（D1 違反）。
   `local_worktree::git_admin_dirs`（codex の run の用意）は上限なしの `Command::output()`、`branch_exists` は git の打ち切りを「無い」に畳む。
2. owner: 要約の行の状態遷移（new → queued → notified | fallback）は `CosChatLaunch::root_done_advance`（変えない）。事実を集めるのは
   `crate::root_done_probe`（git を走らせる部分をここに置く）。評価 run の起動の判断（claim・admission・route）は `Dispatcher::tick_eval_trials`・
   `start_eval_trial`（変えない）、worktree の git は新しい module `crate::eval_prepare`（`HostMaintenance` の欄。評価 run の worktree の片付け
   §17 の持ち主と同じ）。doc gardener の pass は `celeris::doc_gardener`。git の上限つきの起動は `task_ops::changes::git_with_env`（§19）。
3. 再利用: §20・§22 の「答えが無ければ見送り、揃った後の tick が今までと同じ判断で進める」、D2 の配送の pass の `SingleFlight` と
   `spawn_blocking`、§17 の偽の git（`GitGate`・`tick_waited_for_git`）、`changes::git`・`git_with_env`、§19 の `unkillable_git_tests` の偽の git。
4. 選択肢:
   - #14 **採用**: 進捗ファイルの読みを root（task）ごとの worker で走らせ、答えが無ければ行を今の状態（new・queued）のまま戻す。答えは process の
     中だけ。他: 行の状態（DB の `root_done_summaries.state`）に「事実を集める」段を足す: 再起動を跨げるが、migration・task-core の型の変更になり、
     答えは git の状態から作り直せる（§20 と同じ理由で採らない）。
   - #15 **採用**: 試行ごとの worker で worktree を用意し、答えが無ければ試行を `queued` に戻して（当時の `eval_trial_unclaim`。attempt 2 で
     `eval_trial_update_unstarted` の `Requeue` に置き換えた。attempts を消費しない）
     その source を同じ tick で飛ばす（起動の見送り）。答えが揃った後の tick が claim・admission・route をやり直して評価 run を起こす。他: claim した
     まま（`running`）待つ: admission と起動が別の tick に分かれ、回復（`reconcile_eval_trials`）に「用意中の running」を足す必要がある。採らない。
   - #17 **採用**: pass ごと blocking worker へ（配送の pass と同じ形。`SingleFlight` で同時に 1 本）。他: `resolve_default_branch` だけを移す:
     監査の git も tick に残る。採らない。
   - worker と答えの表は 2 つの単位（#14・#15）で同じ規則なので、1 つの generic（`crate::offtick_answers::OffTickAnswers<K, J>`、仕事は trait
     `OffTickJob`）にした。§18・§20〜§22 の表（`ReviewSyncRuns` など）は単位ごとの規則（段・錠・送り直し）を持つので、この task では寄せていない。
5. 新しい状態・分岐・fallback・port: process 内の `OffTickAnswers`（`HostMaintenance::eval_worktrees`、`CosTriageState::root_done_progress`）。
   `doc_gardener::spawn_pass` の `SingleFlight`（tick loop の局所変数）。試験用の切替は §20 の `TestHooks::git_off_tick` をそのまま使う（`begin_tick`
   が写す。`OffTickAnswers` の既定は試験だけ「その場で待つ」）。fallback・port は無し。
6. 撤去: `Dispatcher::eval_prepare_worktree`、`root_done_probe` の `Command::new("git")`、tick loop の `doc_gardener::tick` の同期の呼び出し
   （`tick` は private にした）、`git_admin_dirs` の自前の `Command::output()` と `env_remove`、本番の呼び出し元の無い `local_worktree::is_git_repo`
   （と再輸出・試験）。
7. 不変条件と試験: tick は 3 つの単位の git を待たない（`tick_git_stall_root_done_facts_tick_returns_while_progress_grep_blocks`・
   `tick_git_stall_eval_start_tick_returns_while_worktree_add_blocks`・`tick_git_stall_doc_gardener_spawn_pass_returns_while_default_branch_git_blocks`）。
   答えが揃った後は今までと同じ事実・同じ評価 run・同じ task になる（同じ試験の後半と、既存の `cos_chat_root_done.rs`・`eval_trial_dispatch.rs`・
   `doc_gardener/tests.rs` の試験。判定は変えていない）。

決定:
- **#14 root 完了の要約の事実。** `facts_unless_delivery_waits`・`collect_facts` は進捗ファイルの読みの答え（`ProgressReads`。root ごと、仕事は
  delivery の repo・head・task id）を取り、無ければ worker を起こして `None` を返す。`root_done_advance` は `None` で何も書かずに戻る（new の行は
  new のまま、queued の行は queued のまま。queued で安全網を超えて入力を取り下げた後も、次の tick が同じ判断をやり直す）。head が変われば答えを
  捨てて読み直す。worker の git は `changes::git` の読み取りの上限（`GIT_TIMEOUT` 30 s）。打ち切り・失敗は今までどおり「読めない」（事実の
  「本番への移行: 不明」など）。`cos.root_done.facts.progress_us` は tick の thread の時間（答えを取る時間）、`progress_git_calls` は答えを作った
  worker が起こした git の数（今までと同じ 1 + 候補の数）。
- **#15 評価 run の起動。** `start_eval_trial` は route と scratch の判定の後、worktree の答え（`EvalWorktreePreps`。試行 id ごと、仕事は repo・
  base・worktree・artifacts の path）を取る。無ければ worker を起こして試行を `queued` に戻し、`Ok(false)` を返す。`tick_eval_trials` はその source
  を `full_sources` に入れて同じ tick で後ろの試行を飛ばす（source の中の作成順を保つ）。用意の worker が走っている試行は予約枠（`reserved_runs`）
  に数え、枠を超えて worktree を作らない。答えの失敗は今までどおり試行を `error`（`worktree: …`）にする。worker は上限つき（`GIT_WRITE_TIMEOUT`）で
  `git worktree add --detach` を起こし、前の用意が残した worktree（試行はまだ `queued` で評価 run は起きていない）は消して `worktree prune` の後に
  作り直す。
- **#17 doc gardener。** tick loop は `doc_gardener::spawn_pass` を呼ぶ。無効なら何もせず、前の pass が `SingleFlight` を持っていれば起こさない
  （`doc gardener pass still running`。300 s 未満は debug、以上は warn）。pass の中身（期限・task の有無の判定、既定 branch の解決、監査、task の
  作成、`gardener.json` の更新）は変えない。
- **worktree の git の残り（人の決定 2026-12-15）。** `git_admin_dirs` は `changes::git_with_env`（読み取りの上限 30 s）を通り、打ち切りは空
  （何も足さない。warn を出す）。`GIT_DIR`・`GIT_WORK_TREE`・`GIT_COMMON_DIR`・`GIT_INDEX_FILE` の扱いは `git_with_env` に移し、**上限つきの起動は
  どれも呼び出し元の process のこれらを引き継がない**（`extra_env` で明示したものだけ使う）。理由: どの呼び出しも `git -C <dir>` で「dir の repo」を
  指す。引き継ぐと git の hook や別の repo の中から起こされた process（試験を含む）が別の repo を読み書きする。`git_admin_dirs` と
  `required_rules.rs` は既に同じ理由で消していた。`extra_env` で `GIT_INDEX_FILE` を渡す呼び出し元は今は無い（`wu_prepare/scope.rs` は自前の
  `Command`）。`branch_exists` は `Option<bool>` を返し、exit 0 は有る、exit 1 は無い、打ち切り・起動の失敗・それ以外の exit は不明（`None`）。
  上限は読み取りの 30 s（今までは書き込みの 300 s を使っていた）。呼び出し元: worktree の作成（`ensure_tree_blocking`）は不明なら作らずに
  `WorkspaceError::Remote` を返す（WU の用意は §20 の backoff でやり直す）。中止の片付け（`remove_with_branch`）は不明なら `CleanupOutcome::Unknown`
  を返す（今までは「無い」と読んで `AlreadyGone`・`Removed` にし、ブランチを残したまま片付いたと記録しえた）。`is_git_repo` は撤去した。

**結果を待つ間の状態の見せ方:**
- #14: `root_done_summaries` の行は new（または queued）のまま。通知・CoS の入力は作らない。GUI と API の見え方は今までの「delivery の待ち」と同じ
  （行の状態は変わらない）。log は `started off the tick`（debug）と、worker が走っている間の tick ごとの `off-tick git still running`（`what =
  root-done-progress`・`key`・`running_secs`。600 s 未満は debug、以上は warn）。使われないまま 600 s を過ぎた答えは `off-tick answer unused;
  dropped`（info）で捨てる。
- #15: 試行は `queued` のまま（`GET` の一覧・GUI は今までの「予約枠・account を待つ試行」と同じ）。評価 run・`runs` の行・route の記録は作らない。
  log は #14 と同じ形（`what = eval-worktree`）。用意が終わった後の tick で `started an evaluation run` が出る。起動は用意を始めてから少なくとも
  1 tick 遅れる。
- #17: 新しい task は pass の終わりに作る（今までと同じ行・events）。走っている間は tick ごとに `doc gardener pass still running`。
- どれも git が返らない間も tick は返り、`slow tick` の段（`tick_cos_chat_launch`・`tick_eval_trials`）にその時間は入らない。heartbeat
  （`Supervisor::step`）は次の tick で打たれる。

**daemon の再起動（handoff を含む）のときの扱い:**
- worker と答えは process の中だけにある（DB に書くのは #15 の作業ツリーの場所だけ。下の付記）。#14: 行は new・queued のまま残り、次の daemon が
  同じ状態から読み直す。#15: 試行は `queued` のまま残る（claim は用意の答えを使う tick にだけ持つ）。次の daemon の claim が同じ場所
  （行の `worktree_path`）で用意をやり直し、worker は前の process が残した worktree の dir を消して作り直す。draining の daemon は評価 run を起こさない（`tick_eval_trials` を呼ばない）ので、用意の途中の答えは
  捨てられる。#17: pass の途中で終わると、`gardener.json` を書く前なら次の daemon の pass が同じ走査をやり直す（task を作った後・書く前に
  終わった場合は、作った task が active なので次の pass は新しい task を作らない。今までと同じ）。
- live handoff では旧い daemon の worker の git の子が process の後も残りうる（§16 の切り離し）。新しい daemon の評価 run の用意と同じ worktree に
  重なると git の錠か dir の消去で片方が失敗し、試行は `error`（`worktree: …`）になりうる。用意は数秒で、handoff と重なる窓は今までの「tick の途中で
  process が終わる」場合と同じ程度に短いので、追加の排他は置かない（後続の提案）。

**範囲外:** 01M9R6N4KZH4 の提案 2（`task_ops::delivery::begin` の打ち切り）・提案 4（D3 の notice・`is_dirty`・D5 の残り）・提案 5（登録 repo の置き場・
NFS・host の設定）には手を入れていない。表の #16・#18 と、§20 が残した段の統合・WU の完了処理の git は残る（進捗の表）。

試験:
- `tick_git_stall_root_done_facts_tick_returns_while_progress_grep_blocks`（`dispatcher/tests/cos_chat_root_done.rs`）: delivery が Ready の root の行の
  `git grep` を FIFO で止め、tick が返ること、worker が走っている間の tick も返り行が new のままで通知が無いこと、gate を開けて worker を待った後の
  tick が fallback に進み本文に「本番への移行: あり」が載ることを確かめる。
- `tick_git_stall_eval_start_tick_returns_while_worktree_add_blocks`（`dispatcher/tests/eval_trial_dispatch.rs`）: `git worktree add` を止め、tick が
  返ること、試行が `queued` のままで評価 run が起きず、2 本目の worker を起こさないこと、gate を開けた後に評価 run が 1 回だけ起きて試行が
  `passed` になることを確かめる。
- `tick_git_stall_doc_gardener_spawn_pass_returns_while_default_branch_git_blocks`（`celeris/src/doc_gardener/tests.rs`）: 既定 branch の名前の無い
  repo の `symbolic-ref` を止め、`spawn_pass` が返ること、2 回目の呼び出しが pass を起こさないこと、gate を開けた後に review の task が 1 件でき、
  次の pass は間隔の間は作らないことを確かめる。
- 3 件とも直す前の code では tick（`spawn_pass`）が git で止まり、観測の上限（5 s）で見張りが gate を開けて落ちる（commit『offtick-rest repro: …』の
  時点。進捗に結果）。
- `git_admin_dirs_is_cut_off_when_git_does_not_return`・`git_admin_dirs_ignores_the_callers_git_dir`・
  `branch_exists_is_unknown_when_git_is_cut_off_or_gives_no_answer`（`task-worker/src/local_worktree/unkillable_git_tests.rs`）: SIGKILL でも終わらない
  偽の git（§19）で、上限 300 ms と grace の後に打ち切りで返り、`git_admin_dirs` は空、`branch_exists` は `None` になることと、`GIT_DIR` を別の repo に
  向けた process でも `git_admin_dirs` が `-C <dir>` の repo を返すことを確かめる。

### 付記 2026-12-15（attempt 2）: 用意の後に終端になった試行の作業ツリーの片付けと、worker を起こせないときの待ち

2 本目の review（条件 8）の指摘: #15 で作業ツリーを tick の外で用意し試行を `queued` に戻した後、評価 run を起こす前に試行が終端になると
（API の `cancel`、後の tick の `eval_admit`・route・root・cargo target の失敗）、作業ツリーの dir と試行の repo の `.git/worktrees` の登録が残る。
行の `worktree_path` は `eval_trial_mark_started` でしか書かれず、`remove_eval_trial_files` は行の場所を見て消すので、消す経路が無かった
（ADR 2026-10-14-eval-verify-isolation D2 に反する）。1 本目の review の指摘: worker の thread を起こせないとき `OffTickAnswers::take_or_start` が
`join_all` で他の鍵の worker（git）を待つ（D1 違反。`wait_here` も同じ）。

実装前 brief:
1. 原因: 作業ツリーの場所を process（`OffTickAnswers` の仕事）と file system だけが知り、SQLite の行は run を起こすまで知らなかった。終端の経路
   （取り消し・起動の失敗）は行だけを見る。
2. owner: 場所を行に書くのは `Dispatcher::start_eval_trial`（用意を始める tick）、消すのは `remove_eval_trial_files`（終端の後始末の持ち主）、
   取り消しの安全網は `reconcile_eval_trials`（再起動の後の回復の走査と同じ場所）。store は `eval_trials` の既存の列 `worktree_path`。
3. 再利用: §17 の片付けの worker（`queue_eval_worktree_removal`）、`eval_path_within` の root の検査、`fail_and_cleanup_eval_trial`。
4. 選択肢:
   - **採用**: claim した tick で worker を起こし、試行を `queued` に戻す更新（`SqliteStore::eval_trial_update_unstarted` の
     `EvalUnstartedUpdate::Requeue { prepared_worktree }`。claim 済み・run 未記録の行だけ）と同じ UPDATE で場所を書く。run を起こさないまま
     終端になった試行の作業ツリーは、起動の失敗（`fail_eval_trial`）と回復の走査（`cancelled`・`error` で `run_id` が無く場所がある行）が
     片付け、片付けを回した印に同じ method の `ForgetWorktree`（run 未記録の行だけ）で場所を消す。
   - 他 1: 印を process の中（片付けた試行 id の集合）に持つ: 再起動のたびに取り消し済みの試行の数だけ `git worktree remove` が走り、dir が無いので
     root の検査が warn を出し続ける。採らない。
   - 他 2: 「片付けた」列を足す（migration）: 列を足すほどの情報ではない。run を起こさないまま終わった試行の場所は `<root>/eval/<trial_id>/repo`
     （`EVAL_WORKTREE_DIR`）から導け、結果（`status`・`error`・`finished_at`・`check_exit`）はそのまま残る。採らない。
   - 他 3: 用意の答えを捨てるとき（600 s）に worker が消す: 取り消しから 600 s 残り、daemon の入れ替えで知識が消える。採らない。
   - worker を起こせないとき: その鍵の答え（`Err`）だけをその場で返し、他の鍵の worker を待たない。`wait_here` もその鍵の worker だけ待つ。
5. 新しい状態・分岐・fallback・port: 行の `worktree_path` が「用意中（`queued` の間も）」から入る。回復の走査の 1 つの腕。試験用の
   `fail_next_spawn`（`#[cfg(test)]`）。fallback・port は無し。
6. 撤去: `fail_and_cleanup_eval_trial`（`fail_eval_trial` に 1 つにした。起動・run・採点・回復のどの失敗も作業ツリーと target を消す）。
   `SqliteStore::eval_trial_unclaim`（`eval_trial_update_unstarted` の `Requeue` に置き換え）と store の `transition_error`（条件つき UPDATE の
   helper `update_or_transition_error` に統合）。`take_or_start` の `join_all`（試験用に残す）。`score_eval_trial` の `wall_secs` 引数（2 つの呼び出し元が
   同じ計算をしていたので、採点が自分で `started_at` から計算する）。
7. 不変条件: 終端の試行の作業ツリーと `.git/worktrees` の登録を残さない（`eval_trial_cancelled_after_its_worktree_was_prepared_is_cleaned_up`・
   `eval_trial_failing_to_start_after_its_worktree_was_prepared_is_cleaned_up`）。run を記録した行の場所は消えない（store の
   `prepared_worktree_is_recorded_while_queued_and_forgotten_once_removed`）。tick は別の鍵の worker を待たない
   （`spawn_failure_answers_its_own_key_without_waiting_for_other_workers`・`wait_here_joins_only_the_started_key`）。

決定:
- `start_eval_trial` は route・root・scratch の判定の後、行の `worktree_path` が今回の場所（実効の root の `eval/<trial_id>/repo`）と違えば
  前の場所を先に片付け（root が変わった試行）、今回の場所を試行の値として持って答えを取る。答えが無ければ `Requeue { prepared_worktree }` で
  `queued` に戻す（同じ UPDATE で場所が行に入る）。答えが失敗なら `fail_eval_trial` が今回の場所で片付ける（本番では前の tick の見送りで行にも
  入っている）。GUI・API（`GET /routing-eval/trials`）には `queued` のまま `worktree_path` が入って見える。
- `fail_eval_trial`（起動の失敗・run の失敗・採点の失敗・回復）は `error` にして `remove_eval_trial_files` を呼ぶ。`remove_eval_trial_files` は
  片付けを worker に回した後、`run_id` の無い試行の場所を `ForgetWorktree` で消す（root の外で消さなかった場所は残す）。
- `reconcile_eval_trials` は `cancelled`・`error` で `run_id` が無く `worktree_path` がある行を片付ける（API の取り消し、前の daemon が片付ける前に
  終わった失敗）。場所を消すので同じ行を 2 度片付けない。
- store（高 risk の class）: 既存の列への条件つき UPDATE を 1 つの method `eval_trial_update_unstarted(trial_id, EvalUnstartedUpdate)` に置き、
  今までの `eval_trial_unclaim` を置き換える（`SqliteStore` の method の数は増えない）。migration は無い。`Requeue` は claim 済み（`running`）かつ
  run 未記録の行、`ForgetWorktree` は run 未記録の行だけに効き、run を起こした試行の場所（採点・GUI が読む）は変えない。消すのは run を
  起こさないまま終わった試行の、導ける場所だけ（`no-data-loss` の結果の行は触らない）。
- daemon の再起動: 用意の途中で終わった試行は `queued` で場所つきで残り、次の daemon の claim が同じ場所で用意をやり直す（worker が前の dir を消して
  作り直す）。用意が終わった後に取り消された試行は次の daemon の最初の回復の走査が片付ける（用意の worker が走っている間の取り消しは下の
  attempt 3 の付記）。`--mode verify` の dispatcher（instance id 無し）は
  `remove_eval_trial_files` が何もしないので DB にも書かない（eval-verify-isolation D1）。
- `OffTickAnswers::take_or_start`: thread を起こせなかった鍵は `Err` の答えをその場で返す（`warn` `could not start the off-tick worker`。#15 は試行が
  `worktree: eval-worktree worker: …` の `error`、#14 は「読めない」）。`wait_here` はその鍵の worker だけ待つ。

### 付記 2026-12-15（attempt 3）: 用意の worker が走っている間の終端・場所の変更

3 本目の review（条件 8）の指摘: attempt 2 が直したのは用意（`git worktree add`）が終わった後の終端だけで、用意の worker が走っている間に試行が
終端になると作業ツリーと `.git/worktrees` の登録が残る。(1) 取り消しの直後の回復の走査が `remove_eval_trial_files` を呼ぶと、まだ作られていない
場所でも `eval_path_within` は親の実 path で `Ok` を返し、片付けの worker は空振りする。(2) 同じ呼び出しの `ForgetWorktree` が行の場所を消すので、
後で git が作った作業ツリーをどの経路も片付けない。同じ形: 後の tick の起動の失敗（route・root・scratch。予約枠が 2 以上なら用意の間の tick が同じ
試行をもう一度 claim する）、実効の root の変更（`OffTickAnswers::take_or_start` が仕事の変わった走っている worker を捨て、前の場所をすぐ片付けた）。

実装前 brief:
1. 原因: 片付け（`remove_eval_trial_files`）と場所の付け替え（`start_eval_trial`）が、その場所をまだ作っている git（用意の worker）の終わりを
   見ていなかった。`take_or_start` は仕事が変わると走っている worker を表から外し（thread は git を待ち続ける）、同じ鍵の 2 本目を起こした。
2. owner: 走っている worker を知るのは `crate::offtick_answers::OffTickAnswers`（鍵ごとの flight）。片付けの持ち主は `remove_eval_trial_files`、
   場所の付け替えは `start_eval_trial`。
3. 再利用: attempt 2 の行の場所（`Requeue`・`ForgetWorktree`）と回復の走査の腕、§17 の片付けの worker、`GitGate`（`worktree add` を止める）。
4. 選択肢:
   - **採用**: 用意の worker が走っている間は、その試行の場所を片付けない・行の場所を消さない・場所を変えない。worker が終わった後の tick の回復の
     走査（終端の行）か起動（`queued` の行。root が変わっていれば前の場所を片付けてから用意し直す）が片付ける。`take_or_start` は仕事が変わっても
     同じ鍵の worker が走っている間は起こさない（鍵ごとに worker は高々 1 本。§23 の module の注釈どおり）。
   - 他 1: worker に取り消しの印を渡し、git が返った後に worker 自身が消す: 片付けの経路（§17 の worker・root の検査）が 2 つになる。採らない。
   - 他 2: 取り消し・起動の失敗の後に作業ツリーが現れるまで片付けを繰り返す: いつ現れるかを決める出来事が無い（git の終わりを見る以外に無い）。採らない。
5. 新しい状態・分岐・fallback・port: `OffTickAnswers::is_running`（鍵ごとの問い合わせ）と `HostMaintenance::eval_worktree_preparing`。
   `remove_eval_trial_files`・`start_eval_trial` の「用意中なら見送る」分岐。状態・fallback・port は無し。
6. 撤去: `take_or_start` の「仕事が変われば走っている worker も捨てる」挙動。`Requeue` の更新と warn の 3 か所の写しは `eval_prepare::requeue` に
   1 つにした。
7. 不変条件と試験（`dispatcher/tests/eval_trial_dispatch/prep_terminal.rs`。どれも `GitGate("worktree add")` で git を止め、`gate.blocked()` を
   待ってから終端・変更を起こし、gate を開けて worker を join した後に片付けを確かめる）:
   `eval_trial_cancelled_while_its_worktree_add_runs_is_cleaned_up`（取り消し）・
   `eval_trial_failing_to_start_while_its_worktree_add_runs_is_cleaned_up`（scratch の無効化による起動の失敗。予約枠 2）・
   `eval_trial_root_changed_while_its_worktree_add_runs_cleans_the_old_place`（実効の root の変更。前の場所が消え、評価 run は新しい root で 1 回）。
   `offtick_answers::tests::job_change_waits_for_the_running_worker_of_the_same_key`（同じ鍵の worker は高々 1 本）。4 件とも直す前の code では落ちる
   （commit『offtick-rest repro: 評価 run の用意（git worktree add）が走っている間に…』の時点）。

決定:
- `remove_eval_trial_files` は試行の用意の worker が走っていれば作業ツリーの片付けと `ForgetWorktree` を見送る（debug log `the work tree is still
  being prepared`）。行の場所は残り、worker が終わった後の tick の `reconcile_eval_trials`（`cancelled`・`error` で `run_id` が無く場所がある行）が
  片付けて場所を消す。scratch の target の片付けはそのまま（用意は target を作らない）。
- `start_eval_trial` は route・root・scratch の判定の後、用意の worker が走っていれば行の場所を変えずに `queued` に戻して `Ok(false)` を返す。
  worker が終わった後の tick で、場所が変わっていれば前の場所を片付けてから新しい場所の用意を起こす。
- `OffTickAnswers::take_or_start` は、仕事が変わっても同じ鍵の worker が走っている間は `None`（見送り）を返し、終わった後に前の答えを捨てて新しい
  仕事の worker を起こす。#14（root 完了の要約の進捗ファイルの読み）も同じ規則になる（head が変わった読みは前の読みの終わり、最長で読み取りの上限
  30 s を待つ）。
- 結果を待つ間の見え方: 終端になった試行は `cancelled`・`error` のまま `worktree_path` が入って見え（GUI・`GET /routing-eval/trials`）、用意の
  git が返った後の tick で場所が消える。root が変わった試行は前の場所で `queued` のまま見え、git が返った後の tick で新しい場所に変わる。
- daemon の再起動: worker は process とともに消える。終端の行は場所が残っているので、次の daemon の最初の回復の走査が片付ける（前の process の
  git の子が後で作り終えた場合は、§16 の切り離しの後の残りで、上の「live handoff」の項と同じ扱い）。

## 24. offtick-switch-unify: 試験用の git の待ち方の切替を `TestHooks::git_off_tick` の 1 つにまとめる（2026-12-15）

task 01M9X57WC6NWJZ969649Y7BNWP（§22 の進捗 `2026-12-14-repair-finish-offtick.md` の「提案」3。§21 の提案と同じ内容）。
進捗: `agent-docs/progress/2026-12-15-offtick-switch-unify.md`。

### 背景（直す前）

tick の外の worker を起こす入口は 5 つあり、試験で「起こした worker の終わりをその場で待つ」切替の持ち方が 2 通りに分かれていた。
- §18（review の同期 `ReviewSyncRuns::readings`）・§20（WU の用意 `WuPrepareRuns::workspace`/`scope`）: 呼び元（`review_spawn.rs`・
  `dispatch_run.rs`）が `#[cfg(test)] let wait_here = !self.test_hooks.git_off_tick; #[cfg(not(test))] let wait_here = false;` の対で
  読んで引数に渡していた（同じ対が 2 か所）。
- §21（`ExecutionCoordination::git_wait_here` → `DepReader`）・§22（`RepairFinishRuns::wait_here`）・§23（`OffTickAnswers::wait_here`:
  評価 run の worktree と root 完了の進捗ファイルの読み）: owner の struct が `wait_here: bool` の欄（既定 `cfg!(test)`）を持ち、tick の
  始め（`Dispatcher::begin_tick` の `copy_git_off_tick`、`#[cfg(test)]`）が `TestHooks::git_off_tick` を `ExecutionCoordination::set_git_wait_here`
  → `RepairFinishRuns::set_wait_here`、`EvalWorktreePreps::set_wait_here`、`ProgressReads::set_wait_here` に写していた。

欠点: 正本（hook）と写し（4 つの欄）があり、tick を通らずに入口を直接呼ぶ試験（`tick_eval_trials`）は hook でなく写し
（`eval_worktrees().set_wait_here(false)`）を変える必要があった。本番の struct に試験のためだけの欄が 4 つあった
（ADR 2026-11-11 dispatcher-state-ownership D6「owner は試験の欄を持たず、`TestHooks` から読んで渡す」に反する形。`#[cfg(test)]` の
欄ではないので `structure_guard` は見逃した）。

### 実装前 brief

1. 原因: 切替の読み口が入口ごとに別々で、§21〜§23 は owner の欄に写す形を選んだ。症状は写しの経路（`set_git_wait_here` →
   `set_wait_here`）と cfg の対の重複、試験が写しを直接触ること。
2. owner: 切替の正本は `TestHooks::git_off_tick`。読む責務は `Dispatcher`（hook を持つ唯一の型）。owner の struct（`OffTickAnswers`・
   `RepairFinishRuns`・`ExecutionCoordination`）は待ち方を知らず、入口の引数で受ける。
3. 再利用: §18・§20 の「入口の引数 `wait_here: bool`」の形と、task-ops の `DepReader::new(reads, tick, wait_here)`（API の読み手も同じ
   引数で `true` を渡す）。`dispatcher/clock.rs` の `now_utc`（`#[cfg(test)] if let … { return … }` の後に本番の値）の形。
4. 選択肢:
   - **採用**: 読み口を `dispatcher::clock::git_wait_here(&Dispatcher) -> bool` の 1 つにし（本番は常に `false`、試験は
     `!test_hooks.git_off_tick`）、全部の入口が引数で渡す。
   - 共有の handle（`Arc<AtomicBool>`）を owner に配る: 配線が写しと同じ形で残り、本番の struct に試験のための欄が残る。採らない。
   - `#[cfg(test)]` の thread-local / static: 正本が `Dispatcher` の外に出て D6 に反し、同じ process で複数の dispatcher を持つ試験の
     分離が切替の置き方に依存する。採らない。
5. 新しい状態・分岐・fallback・port: 無し（`git_wait_here` は関数 1 つ。`Dispatcher` の method を増やさない。owner の欄と写しの
   `set_*` を消す）。
6. 撤去: `OffTickAnswers::wait_here`・`set_wait_here`、`RepairFinishRuns::wait_here`・`set_wait_here`、`ExecutionCoordination::git_wait_here`・
   `set_git_wait_here`、`Dispatcher::copy_git_off_tick`（`begin_tick` の `#[cfg(test)]` の呼び出し）、`review_spawn.rs`・`dispatch_run.rs` の
   cfg の対、`execution_coordination` の structure guard の欄の一覧の `git_wait_here`、試験の `eval_worktrees().set_wait_here(false)`。
7. 不変条件と試験:
   - 本番の build は tick の中で git を待たない: `git_wait_here` が `false` 固定で、owner に待つ状態が無い。
   - 切替の正本は 1 つ（`TestHooks::git_off_tick`）で、owner の struct に写しが無い（`structure_guard` の D6 の検査と
     `execution_coordination::tests` の欄の一覧）。
   - 切替を使う既存の試験は同じ 2 つの mode を確かめ続ける: `git_off_tick = true` の試験
     （`tick_git_stall_{review_sync,wu_prepare,dep_integration,repair_finish}`、`cos_chat_root_done::tick_git_stall_root_done_facts_…`、
     `eval_trial_dispatch` の tick の外の試験と `prep_terminal`、`lead_session_unused`）は見送りの mode、既定の試験（`replan_rebase` など）は
     その場で待つ mode。`offtick_answers::tests::wait_here_joins_only_the_started_key` は同じ表で両方の引数を使う。
   - 新規: `dispatcher::tests::hooks::git_wait_here_reads_the_single_test_hook_without_a_tick`（hook を変えた直後に、tick を経ずに読み口が
     追従する。写しが残っていれば tick の始めまで古い値のままになる）。

### 決定

- 読み口は `crates/task-dispatch/src/dispatcher/clock.rs` の `git_wait_here(dispatcher: &Dispatcher) -> bool` の 1 つ。`clock.rs` は
  `TestHooks`（時計の差し替え）を読む file で、`TestHooks` を読む口はここに集める。本番: `false`。試験: `!dispatcher.test_hooks.git_off_tick`。
- 入口の引数: `ReviewSyncRuns::readings(.., wait_here)`（§18、不変）、`WuPrepareRuns::workspace`/`scope(.., wait_here)`（§20、不変）、
  `ExecutionCoordination::dep_reader(wait_here)`・`integration_wait(store, task, wait_here)`（§21）、`RepairFinishRuns::needs_wait(.., wait_here)`
  （§22）、`OffTickAnswers::take_or_start(key, job, wait_here)`（§23。評価 run の worktree は `start_eval_trial`、root 完了の進捗ファイルは
  `CosChatLaunch::root_done_tick` → `root_done_advance_all` → `root_done_advance` → `facts_unless_delivery_waits`/`collect_facts` に引数を通す）。
- `begin_tick` は切替を写さない。hook を変えた直後の入口がその値を見る。
- 後続の task（§22 の提案 2・1: 巻き戻しの tick の外への移動など）が新しい入口を足すときは、`git_wait_here(self)` を引数で渡し、
  owner に欄を置かない。
- 行数: repo-health（dispatcher module の本体の行・`Dispatcher` の method の数・`dispatcher.rs` の行）を base から増やさない形にした
  （`git_wait_here` は free function。呼び元は既存の `let` と組にして行を足さない）。

### 本番の挙動

変わらない。本番の build では `git_wait_here` が `false` を返し、各入口は直す前の `wait_here: false`（§18・§20）・欄の `false`（§21〜§23）と
同じ経路を通る。`cfg(test)` で分かれるのは `git_wait_here` の 1 か所だけ。

### 残り

- §22 の本文（「結果を待つ間の状態」）は `set_git_wait_here` の名前で写しを説明している。§22 は書き換えず、この節が現状。

## 25. repair-finish-git-limit: 統合の repair の完了処理の git を上限つきの起動に揃え、確定の tick に残る巻き戻しの止まりに上限を付ける（2026-12-16）

task 01M9X57WCH344JV18FQ006PXA2（§22 の進捗 `2026-12-14-repair-finish-offtick.md` の「提案」2）。進捗: `agent-docs/progress/2026-12-16-repair-finish-git-limit.md`。
巻き戻しを tick の外へ移すこと（同じ進捗の「提案」1）はこの節の範囲の外で、ここでは巻き戻しの git に上限を付ける所までを扱う。§22 の本文の
「上限なし」の記述は書き換えず、この節が現状を書く。

### 実装前 brief

1. 原因: `crate::repair_finish::repair_git` は `std::process::Command::output()` で git を上限なく起こしていた。§22 で読みは worker に移ったが、
   (a) 確定の段に残した打ち切りの巻き戻し（`rollback_integration_repair`。§22 の進捗の表の 8e）は tick の thread（`drain_completions`）で走り、
   `reset --hard` などが NFS で返らなければ tick が返らない（heartbeat・handoff の応答が止まる。D1 の違反が残る）。(b) worker の読みが返らなければ、
   worker と答え（`RepairFinishRuns` の flight）を抱え続け、run は lease の期限まで手元に残る。
2. owner: `crate::repair_finish`（`repair_git`・`rollback_integration_repair`・`RepairFacts::read`）。上限つきの子の起動は §16・§19 の
   `task_ops::changes::run`（入口は `changes::git`）。
3. 再利用: `changes::git`（上限・process group への SIGKILL・`KILL_GRACE` 5 s の後の切り離し・`changes::detached_in` の数え方）、§19 の上限の値
   `changes::GIT_TIMEOUT`・`changes::GIT_WRITE_TIMEOUT`、今の失敗の経路（`rollback_integration_repair` が `false` →
   `IntegrationRepairExhausted { fallback: false, rollback_to_sha: None }` → `question: integration repair <key> needs manual inspection`）と、
   作業ツリーが無いときの答え（結果を信じない・打ち切りは `(false, None)`）。試験は §22 の `GitGate`、§24 の `TestHooks` と `dispatcher/clock.rs` の読み口。
4. 選択肢:
   - **採用**: `repair_git` を `changes::git` に置き換え、上限は読み 30 s・書き込み 300 s（§19 の値）。上限に達した git（と起動の失敗）は「答え無し」とし、
     その後の git は起こさない。巻き戻しは失敗（`false`）、読みは「作業ツリーが読めない」答え（作業ツリーが無いときと同じ）。
   - 上限に達した読みを「結果を信じない」だけにして、確定の段で巻き戻しへ進める: 読めなかった作業ツリーに tick の thread からまた git（最大 9 本）を
     起こす。NFS が止まったままなら tick がもう一度上限まで止まり、NFS が戻っていれば信じてよかった repair の結果を `reset --hard` で捨てうる。採らない。
   - 上限に達した読みを次の tick でやり直す（配送の D3 の「不明」と同じ扱い）: task は worker が上限の内に失敗の答えを返すことを求める。やり直しは
     返らない git ごとに切り離した git を 1 本ずつ増やす（§16 の「件数の上限は置かない」）。採らない。
   - 巻き戻し全体に 1 つの期限を置く: `changes::run` の 1 本ずつの上限と別の時計が要り、上限の付け方の写しになる。採らない（下の「tick が止まりうる
     時間」に 1 本ずつの上限の和を書く）。
   - 巻き戻しの書き込みの上限を短くする（30 s）: NFS が遅いだけの `reset --hard` を打ち切ると `index.lock` と途中の作業ツリーが残り、人の確認になる。
     §19 の書き込みの値（worktree の作成・片付けと同じ 300 s）のままにする。上限の値は変えない。
5. 新しい状態・分岐・fallback・port: `repair_finish::GitLimits`（読み・書き込みの上限の組）と本番の値 `GIT_LIMITS`、`RepairJob::limits`（入口の
   `Dispatcher::repair_wait` が `clock::repair_git_limits` から決めて job に入れる引数。owner の欄ではない）、`TestHooks::repair_git_limits`（試験だけ）。
   答え無しの印 `NoAnswer`（module の中だけ）。`RepairFacts` の作業ツリーの事実を `Option<TreeFacts>` にした（`present: bool` と読めないときの既定値の
   組を置き換えた。`None` は作業ツリーが無いか読めない）。fallback・切替の flag・config は無し。
6. 撤去: `repair_git` の上限なしの `Command::output()`、`RepairFacts::present` と読めない作業ツリーの既定値の組、`repair_finish.rs` の doc の「上限なし」。
7. 不変条件と試験: 下の「試験」。

### 決定

- **上限つきの起動。** `repair_git(dir, args, limit)` は `changes::git` を通す。§19 の組の環境（`-c core.quotePath=false`・`GIT_TERMINAL_PROMPT=0`・
  `GIT_OPTIONAL_LOCKS=0`・`GIT_PAGER=cat`・`GIT_CONFIG_NOSYSTEM=1`、呼び出し元の `GIT_DIR` などを消す、stdin は null）も同じになる。答えた git の
  読み方（成功の標準出力の trim、失敗の exit は「無い」）は変えない。
- **上限の値（§19 のまま）。** 読み（`symbolic-ref`・`rev-parse`・`status`・`reflog`・`merge-base --is-ancestor`）は `changes::GIT_TIMEOUT` 30 s、
  巻き戻しの書き込み（`rebase --abort`・`reset --hard`）は `changes::GIT_WRITE_TIMEOUT` 300 s。
- **答え無し。** `changes::git` が起動できなかった（`None`）か打ち切った（`timed_out`）git は答え無しとし、warn
  `integration repair git gave no answer within its limit; treated as a failure`（`dir`・`command`・`limit_secs`・`started`）を出す。SIGKILL で
  終わらなかった git は §16 の warn `process did not finish within the grace after SIGKILL; detached` も出る。答え無しの後は同じ作業ツリーに git を起こさない。
- **上限に達した巻き戻しは失敗。** 巻き戻しのどの git が答えなくても `rollback_integration_repair` は `false` を返し、今の失敗の経路に乗る
  （`IntegrationRepairExhausted { fallback: false, rollback_to_sha: None }`、task は人の確認）。`rev-parse --git-path` が答えなければ「rebase の途中でない」と
  読まず、`rebase --abort`・`reset --hard` へ進まない。`reset --hard` が成功した後の確かめ（`rev-parse HEAD`・`status`）が答えなければ、作業ツリーが
  戻っていても失敗として記録する（今の「確かめが合わない」と同じ）。
- **上限に達した読みは「作業ツリーが読めない」答え。** 読みのどの git が答えなくても、worker は残りの git を起こさずに答えを置き、完了を送り直す。
  確定は作業ツリーが無いときと同じ扱い: 結果を信じない（run が done でも `ResultUntrusted` の打ち切り）、打ち切りは git を起こさずに `(false, None)`
  （巻き戻さず人の確認）。答えを置いた worker は §22 のとおり次の `pending` で外れ、run と task を手元に持ち続けない。
- **tick が止まりうる時間。** 確定の tick で走る git は巻き戻しの最大 9 本（読み 7 本・書き込み 2 本）。1 本の git は上限 + `KILL_GRACE` 5 s を超えて
  止めず、答え無しの後は起こさないので、返らない git があるときの止まりは「それより前の git の時間 + その git の上限 + 5 s」。上から
  7 × 30 + 2 × 300 + 5 = 815 s で抑えられる（全部が上限の直前に答える最悪の場合）。返らない git が巻き戻しの 1 本目なら 35 s、`reset --hard` なら前の読みの
  時間 + 305 s。§16 の配送の書き込みの段（約 780 s）と同じ程度で、巻き戻しを tick の外へ移す task（§22 の進捗の提案 1）までの上限。
- **worker の読みの時間。** 最大 7 本 × 30 s + 5 s。返らない git が 1 本なら、それより前の読みの時間 + 35 s で答えを置く。
- **上限の外に残るもの。** `in_rebase` の `Path::exists`（`rebase-merge`・`rebase-apply` の stat。確定の tick の巻き戻しと worker の読み）と worker の
  `is_dir`。git の後の同じ作業ツリーの stat で、NFS が止まれば返らない（git の上限は効かない）。巻き戻しが tick の外へ出れば tick からは外れる。
- **打ち切った書き込みの残り。** SIGKILL で打ち切った `reset --hard`・`rebase --abort` は、作業ツリーの git dir の `index.lock` や途中まで書いた作業ツリーを
  残しうる（SIGKILL の効かない D state の git は、D state を抜けた時点で SIGKILL で終わり、書き込みを続けない）。打ち切りは人の確認になるので、人は
  作業ツリーの `git status` と `index.lock` を見てから続ける。
- **試験の上限の渡し方。** `TestHooks::repair_git_limits`（`None` は `GIT_LIMITS`）を `dispatcher/clock.rs` の `repair_git_limits(&Dispatcher)`（本番は
  常に `GIT_LIMITS`）が読み、`Dispatcher::repair_wait` が `RepairJob::new(.., repair_git_limits(self))` で job に入れる。§24 の「`TestHooks` を読む口は
  `clock.rs`」「owner に欄を置かない」に従い、`git_off_tick` の写しは増やしていない。

### 本番の挙動

- git が答える間は変わらない（同じ git を同じ順で起こし、同じ判定）。違いは上の環境の組と stdin。
- 返らない git: 巻き戻しは上限の後に失敗として人の確認、読みは上限の後に「作業ツリーが読めない」として人の確認。どちらも warn が出る。

### 試験（`crates/task-dispatch/src/dispatcher/tests/tick_git_stall_repair_finish/limits.rs`）

偽の git は §22 の `GitGate`（FIFO の gate で止め、止めた git の印 `blocked.<pid>` を置く）。`GitGate::ignore_kill` は `PATH` の先頭に何もしない `kill` を置き、
SIGKILL の効かない git（NFS の D state）を作る。`GitGate` の gate は試験が開けないので、上限で打ち切られることと結果は時刻に依らない。
`tick_waited_longer_than`（`tick_waited_for_git` の観測の上限を引数にした形）は 30 s の観測で「tick が返らない」を失敗として報告する。

- `tick_git_stall_repair_finish_rollback_that_never_returns_is_cut_off_as_a_failure`: 結果を信じられない run の確定の巻き戻しの `reset --hard` を
  SIGKILL の効かない偽の git で止める（書き込みの上限 0.5 s、読みは本番の 30 s）。止めた git の印が出た tick が観測の内に返り、同じ tick が
  `(false, None)` を記録する。task は blocked、HEAD は動かない。次の tick は巻き戻しをやり直さない。
- `tick_git_stall_repair_finish_read_that_never_returns_is_cut_off_as_a_failure`: run の終わりの読みの最初の git（`symbolic-ref --quiet --short HEAD`）を
  SIGKILL の効かない偽の git で止める（読みの上限 0.5 s）。止めた git の印を待ち、その後の tick が `(false, None)` を記録する。作業ツリーは動かず
  （巻き戻さない）、`holds_run_or_check`・`holds_task_in_hand` は偽、`in_flight` は 0。
- `rollback_git_that_never_answers_is_a_failure_at_every_step`: 巻き戻しの 6 本の git（`symbolic-ref`・`status`・`reflog`・`rev-parse --git-path` ×2・
  `reset --hard`）のどれを止めても `false` で返り、HEAD は動かない。
- `read_git_that_never_answers_is_an_unreadable_tree_at_every_step`: 読みの 7 本の git のどれを止めても、結果を信じず、打ち切りは `(false, None)` で
  `reset --hard` を起こさない。
- 表の 2 件は、打ち切りが無ければ巻き戻す・結果を信じることも同じ repo で確かめる（本番の上限）。
- 直す前の code では tick の 2 件が落ちる（巻き戻し: 見張りが gate を開けるまで tick が返らず「返らない git でも tick は git の上限の内に返る」、読み: 答えが
  出ず「the condition never held」）。`repair_git` の上限を効かなくした変異で 4 件とも落ち、`rev-parse --git-path` の答え無しを「rebase の途中でない」に
  畳む変異で表の 2 件が落ちる（進捗）。
- 既存の §22 の 3 件・`repair_finish::tests::untaken_answer_is_dropped_after_the_resend_was_drained`・`target_sync.rs` の `integration_repair_exhausted_*`
  （巻き戻しの成功を含む）・`needed_before_hold_settle_race.rs` は変えずに通る。

### 付記 2026-12-16: release gate の差し戻し（試験の上限と、§20 の用意の worker の 2 本目）

release 901214270ceb の gate（cargo-test）で `tick_git_stall_repair_finish_untrusted_result_rolls_back_after_the_read`（§22 の試験）が
83.7 s で「the integration repair finish read never reached git」で落ちた。単独では 0.7 s で通り、load 60 の下で 120 回続けて走らせても再現しない。
`PATH` の先頭に置いた偽の git で 1 本ずつ 35 s 遅らせて調べ、2 つの原因を分けた。

- **原因 1（この節の変更が崩した試験の前提）。** §22 の試験は本番の上限（読み 30 s）で走る。止める `merge-base --is-ancestor <before> HEAD` より前の
  読み 5 本（`symbolic-ref`・`rev-parse HEAD`・`rev-parse --git-path` ×2・`status`）のどれかが 30 s を超えると、読みは「作業ツリーが読めない」と
  確定し、止める git は起きない。5 本のどれを遅らせても、81〜82 s で gate と同じ message で落ちた。gate の log には git ごとの時間が無いので、どの git が
  30 s を超えたか（起動の失敗も同じ形になる）は未確認。
- **原因 2（§20 の既存の競合）。** `WuPrepareRuns::answer` は仕事（`WorkspaceJob`・`ScopeJob`）が変わると、走っている worker を表から外して 2 本目を
  起こしていた。登録 repo の main が進むと `BaseRef.sha` が変わるので、用意の途中で仕事が変わる（試験では fixture の main への commit）。範囲の基点の
  2 本は同じ一時 index（`<git dir>/celeris-wu-bases/<wu id>/index`）を使うので `index.lock` を取り合って片方が失敗し、失敗が続くと WU は
  `prepare_failed` で止まる（同じ試験の実行で 1 回観測した。WU の run が起きず、gate と同じ「git に届かない」形になる）。2 本目の `write-tree` が
  空の tree を返し、範囲の基点の full が空の tree になった実例も、偽の git の log にある。

決定:

- **試験の上限。** 完了処理の git が最後に返る試験（gate を試験が開ける §22 の 3 件、速い local の git の `target_sync.rs` の
  `integration_repair_exhausted_*`・`needed_before_hold_settle_race.rs`）は、共通の `exhausted_fixture` が `TestHooks::repair_git_limits` に
  `REPAIR_GIT_NEVER_CUT`（読み・書き込みとも 3600 s。nextest は 1 件を 600 s で止める）を渡す。上限を確かめるこの節の試験は、確かめる段だけを短い
  上限にし、他の段は切れない上限にする。本番の上限（§19 の値）は変えない。
- **試験の待ち。** §22・§25 の tick の待ちは 1 つ（`tick_until`）にし、「tick が gate を待った」の観測を 120 s にした（tick は止めない本物の git も
  走らせるので、host の停滞で遅れただけの tick を「git を待った」と読まない）。回数の上限は 24000 回（約 5 分）で、切れたら task・repair の WU・
  最後の events を添えて落とす。止める git に届く前に打ち切りが記録されたら、待たずにその場で落とす。
- **用意の worker は WU と種類ごとに高々 1 本。** 仕事が変わっても、同じ WU と種類の worker が走っている間は入口を見送る（`None`）。その worker が
  終わった後の入口が、今の仕事で用意をやり直す（古い仕事の答えは今までどおり使わない）。範囲の基点の snapshot は WU id ごとなので、やり直しは
  1 本目が作った snapshot を読む（今までの「retries load the same WU-id snapshot」と同じ）。

本番の挙動: 用意の途中で仕事が変わると、新しい仕事の用意は走っている worker が終わるまで遅れる（NFS で止まれば §19 の上限の間）。2 本の worker が
同じ一時 index・同じ WU の worktree に同時に書くことは無くなる。完了処理の git の上限と失敗の扱いは変わらない。

試験: `tick_git_stall_wu_prepare.rs` の `tick_git_stall_wu_prepare_job_change_waits_for_the_running_worker`（範囲の基点の最初の git を止めた
worker が走っている間に仕事を変え、入口が見送ること、表の仕事が走っている worker のものであること、終わった後に今の仕事でやり直すことを確かめる。
直す前の code では表の仕事が変わった後の仕事になって落ちる）。

残り: 本番でも、host の負荷で読みの git が 30 s を超えると、信じてよい repair の結果を捨てて人の確認になる（gate はその負荷を示した）。読みは tick の
外の worker なので、読みの上限を書き込みと同じ 300 s にするか、答え無しの読みを 1 回だけ読み直すかを、進捗の提案に書いた。

## 26. eval-prep-mark: 評価 run の用意の印で、別の instance の用意（と残った git）が生きている間は待つ（2026-12-16）

task 01M9XWG8J7WEV4S24M59CV2T04（§23 の進捗 `2026-12-15-offtick-rest.md` の「提案」3 と、§23 の「daemon の再起動（handoff を含む）のときの扱い」の
「追加の排他は置かない（後続の提案）」の項。人（rmaeda）が 2026-12-15 22:11Z に起票を決めた）。進捗: `agent-docs/progress/2026-12-16-eval-prep-mark.md`。
§23 の本文と付記は書き換えない。§23 の「live handoff」の項の「追加の排他は置かない」は、この節の決定で置き換わる。

### 実装前 brief

1. 原因: §23 の用意の worker（`EvalWorktreeJob::run`）は「前の用意が残した作業ツリーは消して作り直す」。同じ process の中では
   `OffTickAnswers` が走っている worker を知る（§23 付記 attempt 3）が、process の外は知らない。live handoff では旧い daemon の worker が
   起こした `git worktree add` の子が process の後も残りうる（§16 の切り離し。systemd の停止でも NFS の D state の git は残る）。新しい
   daemon が同じ試行を claim すると、その場所を消して `worktree add` をやり直し、git の錠か dir の消去が重なって片方が失敗し、試行は
   `error`（`worktree: …`）になりうる。症状は新しい daemon の用意の答え（`start_eval_trial` の `fail_eval_trial`）に出る。
2. owner: 用意の場所に触る前の判断は用意の worker（`crate::eval_prepare` の `EvalWorktreeJob::run`）。git の pid を知るのは子を起こす
   `task_ops::changes::run` だけ。
3. 再利用: §19 の上限つきの起動（`changes::run`。process group・打ち切り・切り離し）、`task_worker::browser_runtime` の
   `process_starttime`・`same_process_alive`（ADR-0105 D4 の starttime の照合）、§23 の答えの表（`OffTickAnswers`）と見送り
   （`eval_prepare::requeue`）、§23 の偽の git（`GitGate`）。
4. 選択肢:
   - **採用**: 試行の dir（`<root>/eval/<trial_id>/`）に用意の印 `prepare-owner.json` を置く。worker が場所に触る前に排他に作り
     （`create_new`）、印の持ち主（daemon と git の process group）が生きている間は「待つ」と答える。
   - 他 1: daemon の pid と instance id だけを印に書く（または `eval_trials.instance_id` と `daemon_instances` で判断する）: daemon が終わった
     後に残る git を見落とす（この task の欠陥そのもの）。採らない。
   - 他 2: 印の file を `flock` し、その fd を git の子に継がせる（git が生きている間は錠が残る）: pid の再利用を考えずに済むが、
     `changes::run` の `Command` に fd を継がせる口（`pre_exec`）が要り、`flock` は NFS で返らないことがある。採らない。
   - 他 3: `/proc/*/environ` に印の env を探す: process の数だけ読み、D state の process の `environ` の読みは止まりうる。採らない。
   - 他 4: DB に用意の持ち主の列を足す（migration）: git の pid は worker の thread（DB に書かない）だけが知り、行の更新は tick に戻る
     まで遅れる。印はそれが守る場所と同じ file system にあり、どの instance からも読める。採らない。
5. 新しい状態・分岐・fallback・port: 試行の dir の印 file（状態の正本は OS の process。印はその pid と starttime を指すだけ）。
   `changes::git_reporting_pid`（子を起こした直後に pid を呼び出し元に渡す起動。`run` の引数 `started`）。用意の答え
   `eval_prepare::Prepared::{Ready, Waiting}`。`EvalWorktreeJob::instance_id`。fallback・切替 flag は無し。
6. 撤去: `EvalWorktreeJob::run` の「`worktree` が有れば無条件に消す」（印を取った後だけ消す）。答えの型 `Result<(), String>`
   （`Result<Prepared, String>` に置き換え）。
7. 不変条件と試験: 下の「試験」。

### 決定

- **印の中身**（JSON）: `instance_id`（用意を始めた daemon）、`daemon`（その daemon の `{pid, starttime}`）、`git`（worker が最後に起こした
  git の `{pid, starttime}`。起こす前は `null`）、`started_at`（用意を始めた UNIX 秒）。starttime は `/proc/<pid>/stat` の field 22。
- **何の pid を見るか**: git は process group として見る。`changes::run` は子を `process_group(0)` で起こすので、git の pid は group の番号でも
  あり、`git worktree add` が起こす `git` の子（checkout）や hook も同じ group に入る。生死は (1) 長が pid と starttime の一致で生きて
  いて zombie でなければ生きている、(2) その pid に starttime の違う process が居れば死んでいる（Linux は group の番号を、member が
  1 つでも居る間は pid に再利用しない）、(3) 長が居ない・zombie なら group に signal 0（`killpg(pgid, 0)`）を送り、`ESRCH` なら死んで
  いる、成功なら member が残っている、それ以外の失敗は生死不明。daemon は pid と starttime の一致（zombie は死んでいる）だけを見る
  （git を起こす前の段、前の作業ツリーの削除を守る）。
- **判定**（`owner_mark::judge`、純粋関数）: 印が無い → 用意する。自分の instance の印は daemon を見ない（同じ process の worker の生死は
  `OffTickAnswers` が知り、走っていればこの判定まで来ない）。git は誰の印でも見る（打ち切りで切り離した自分の git も残りうる）。見る
  持ち主のどれかが生きている・生死不明 → 待つ。全て死んでいる → 印を退けて（rename。1 者だけが成功する）自分の印を `create_new` で作り、
  今までどおり前の作業ツリーを消して用意し直す。
- **pid の再利用**: starttime で見分ける（上の (2)）。daemon の pid が別の process に再利用されていれば daemon は死んでいる。
- **印が壊れている・読めない**: JSON の形が違う・pid が 0 か 1・読みが `NotFound` 以外で失敗 → 持ち主が分からないので待ち、待ちの起点は
  file の mtime。mtime も読めなければ待たずに試行を `error`（`worktree: preparation mark unreadable and its age unknown: …`）。
  印を作れない（`create_new` が `AlreadyExists` 以外で失敗）・自分の starttime を読めないときも `error`（今までの「成果物の dir を作れない」
  と同じ扱い）。
- **待ちの上限** `owner_mark::WAIT_LIMIT` = 900 s。起点は印の `started_at`（読めない印は mtime）。持ち主の worker は git を高々 2 本
  （`worktree prune` と `worktree add`、それぞれ `GIT_WRITE_TIMEOUT` 300 s と打ち切りの grace 5 s）起こすので、持ち主が生きていれば用意は約
  610 s で終わる。上限を過ぎても生きている印は返らない git（NFS の D state）か持ち主の居ない git とみなし、試行を `error`
  （`worktree: preparation by instance <id> still running: git pid <n> alive; gave up after <s> s (limit 900 s, …)`）にする。持ち主の
  daemon が自分の git を打ち切ったときの `error`（§23）と同じ扱いで、作業ツリーの片付け（`fail_eval_trial` → `remove_eval_trial_files`）も
  今までどおり。上限を過ぎた git の印は壊さない（その git がまだ書く場所に新しい用意を重ねない）。
- **待つ間**: worker は場所（作業ツリー・`.git/worktrees`）に触らず、git を起こさずに `Prepared::Waiting(理由)` を答える。`start_eval_trial`
  は答えが無いときと同じく、行の場所を書いて試行を `queued` に戻す（attempts を消費しない、`full_sources` に入れて同じ source の後ろを
  飛ばす）。後の tick が claim し直し、新しい worker が印を読み直す（`OffTickAnswers` は答えを使うと捨てるので、待つ間は 2 tick に 1 本の
  worker が印と `/proc` を読む。印の読みと生死の確認は worker の thread だけで行い、tick は印の file・`/proc`・git を待たない）。
- **印を書く時点と消す時点**: 書くのは worker が場所に触る前（成果物の dir を作った直後、`create_new`）と、git を起こした直後
  （`git_reporting_pid` の `started`。子の終了待ちの thread を起こす前なので子はまだ回収されておらず、starttime を読める。tmp に書いて
  rename）。消すのは worker の git が全て返った後（成功・失敗とも）。git を打ち切った（`timed_out`。切り離した git が残りうる）ときは
  消さない（後の判定が git の生死を見る）。途中で process が落ちて印だけが残った場合は、持ち主が全て死んでいれば次の用意が退けて
  作り直す（片付けの専用の経路は置かない）。印は試行の dir に残っても害が無い（作業ツリーの片付けは `repo` の dir だけを消す）。
- **`eval_trials.instance_id`（migration 0078）との重なり**: 行の `instance_id` は試行を claim した instance で、claim のたびに書き換わる
  （待つ間の新しい instance の claim でも変わる）。評価 run の回復（`reconcile_eval_trials` の `running` の持ち主の生死）に使う。印の
  `instance_id` は用意を始めた instance で、自分の印を見分けることと log・試行の `error` の文に使うだけ。生死は印の pid と starttime で
  決め、行の `instance_id` からは導けない（git は instance より長く生きる）ので、二重の正本ではない。schema は変えない。
- **同じ process の中の規則（§23 付記 attempt 2・3）は変えない**: 用意の worker が走っている試行の片付けと場所の変更の見送り
  （`eval_worktree_preparing`）、`OffTickAnswers` の鍵ごとに worker 1 本、行の場所の `Requeue`・`ForgetWorktree` はそのまま。印は worker の
  中の判断だけに使う。
- **tick**: 印の確認・待ちは worker の thread の中だけで、tick は答えを取って `queued` に戻すだけ（§23 と同じ）。

**範囲外・未解決**（進捗の提案に置く）: 別の instance の用意が生きている間に試行が終端になった（取り消し・後の tick の起動の失敗）・
実効の root が変わった場合の片付け（`remove_eval_trial_files` → §17 の片付けの worker）は印を見ない。片付けの worker が印を見て見送るには、
行の場所を消す（`ForgetWorktree`）時点を片付けの答えの後に移す必要がある。

### 結果を待つ間の見え方

- 試行は `queued` のまま、行の `worktree_path` に待っている場所が入る（GUI・`GET /routing-eval/trials` は今までの「用意中」と同じ）。
- log: 待つ tick ごとに debug `eval trial: waiting for its work tree`（`why` に `preparation by instance <id> still running: git pid <n>
  alive` など）。持ち主の居ない印を退けたら info `eval trials: removed a preparation mark whose owner is gone`、打ち切った git の印を残すと
  info `eval trials: keeping the preparation mark of a git that was cut off`。上限を過ぎたら試行の `error` に上の文。

### 試験

- `dispatcher/tests/eval_trial_dispatch/prep_handoff.rs`（どれも `GitGate` の FIFO で止めた本物の git の shim を「旧い daemon が残した git」に
  使い、実時間の sleep に頼らない）:
  - `eval_trial_waits_for_the_worktree_add_the_old_daemon_left`: 旧い daemon は居ない（starttime の違う pid）が、その `git worktree add`
    （自分の group の長）が生きている印。新しい instance は 2 tick とも途中まで作られた作業ツリー（sentinel）を消さず、repo に git を
    起こさず（`git_spawns_in`）、試行は `queued`、評価 run は起きない。git を通して回収した後の tick で用意し直し、評価 run は 1 回、
    印は消える。
  - `eval_trial_waits_for_another_instance_preparing_the_same_trial`: 2 つの dispatcher（旧い instance と新しい instance）。旧い worker が
    書いた印の instance id と git の pid・starttime（止まっている `worktree add`）を確かめ、新しい instance は場所に git を重ねずに待つ。
    旧い git が返り旧い worker が印を消した後に、新しい instance が評価 run を 1 回だけ起こし、旧い instance は起こさない。
  - `eval_trial_prepares_at_once_when_the_mark_owner_is_gone`: daemon も git も死んだ印だけが残る。新しい instance は待たずに用意し、印を
    取り替えてから消す。
  - `eval_trial_gives_up_on_a_live_or_unreadable_mark_after_the_limit`: `started_at` が 900 s 前で git が生きている印は試行を `error` に
    する。壊れた印は待ち、mtime を 900 s 前にすると `error` になる。
  - 4 件とも直す前の code（`eval_prepare.rs`・`eval_trials.rs` を main に戻した状態）では落ちる（進捗に結果）。
- `eval_prepare/owner_mark/tests.rs`: 判定（git だけが残る・git の前の段・持ち主が全て居ない・自分の印・生死不明・上限・壊れた印の
  mtime）、file の読み、印の取得・git の記録・退け・解放、OS の生死（長が終わっても group の member が残れば生きている、回収した子と
  starttime の違う pid は死んでいる。member は FIFO で止める）。
- `task-ops` `changes::tests::git_reporting_pid_reports_the_child_before_it_is_reaped`: pid は子を回収する前に 1 回渡り、子は自分の group の長。
- §23 付記 attempt 2・3 の試験（`prep_terminal.rs`・`eval_trial_*_after_its_worktree_was_prepared_is_cleaned_up`・
  `tick_git_stall_eval_start_tick_returns_while_worktree_add_blocks`・`offtick_answers::tests`）は変えずに通る。

## 27. repair-rollback-offtick: 統合の repair の打ち切りの巻き戻しを tick の外の worker へ移し、巻き戻し待ちを DB に置く（2026-12-16）

task 01M9X57WCTJP45GXBEXFT73AYB（§22 の進捗 `2026-12-14-repair-finish-offtick.md` の「提案」1。§22 の選択肢の 3 つ目）。
進捗: `agent-docs/progress/2026-12-16-repair-rollback-offtick.md`。§22・§25 の本文の「巻き戻しは確定の段（tick の thread）に残す」は書き換えず、
この節が現状を書く。高 risk の path class `worker-finish`（`dispatcher/worker_finish.rs`）と `events`（`task-core/src/model/events.rs`）を変える。

### 実装前 brief

1. 原因: 打ち切りの巻き戻し（`repair_finish::rollback_integration_repair`。§22 の進捗の表の 8e）は、確定の段（`drain_completions` →
   `finish_worker_result_with` → 打ち切りの記録）で tick の thread から git（読み 7 本・`rebase --abort`・`reset --hard`）を起こしていた。
   §25 で上限（最悪 815 s）は付いたが、NFS が止まれば確定の tick はその間返らない（D1 の違反が残る）。
2. owner: 巻き戻しと答えの持ち方は `crate::repair_finish`（`RepairFinishRuns`。dispatcher の外）。確定の判定と書き込みは今までどおり
   `finish_worker_result_with` と `task_ops::decision::hold::write_run_end`（止めの判定の正本）。待ちの印は events（追記専用）。
3. 再利用: §22 の「答えを置いて完了を送り直す」worker（`RepairFinishRuns::launch`。§22 の読みと同じ表・`holds_run`・`in_flight`・
   `pending`）、§25 の上限つきの巻き戻し（`rollback_integration_repair`、`RepairJob::limits`）、§24 の `git_wait_here`、run の終わりの
   書き込みの 2 つの形（`RunEndForms`。止めない形にだけ積む event）、孤児の回収（`finalise_from_result_json` → `on_worker_finished`）。
4. 選択肢:
   - **採用**: 確定の段は WU を遷移させずに「巻き戻し待ちの印」だけを run の終わりの書き込みの transaction（止めの判定と同じ）に書いて返り、
     巻き戻しは worker で走らせ、答えの後に同じ入力で確定をやり直す。印があるときの確定は止めの判定をしない。
   - WU の遷移を印と一緒に書き、task の遷移と記録だけを後に回す: 打ち切りの後の task の遷移・`WorkerFinished` の文・質問・quota の記録は
     fallback に依り、これを後で書くには run の終わりの入力（usage・quota・checkpoint・検査の不合格など）を全部 DB に持つ必要がある。
     daemon の入れ替えの後に作り直せない（WU が `running` でないので `result.json` からの確定も通らない）。採らない。
   - 書く前（止めの判定の前）に巻き戻す: 止めた WU の作業ツリーを戻す（§22 の理由）。採らない。
   - 新しい WU の状態（`blocked(rollback)` など）や表に待ちを置く: store の schema と replay の変更が要り、印 1 件の event で足りる。採らない。
5. 新しい状態・分岐・fallback・port: event `Event::IntegrationRepairRollbackPending { work_unit_id, run_id, reason }`（追記だけ。DB の
   schema は変えない。migration なし）。`repair_finish::Stage::Rollback`・`Reading::{RolledBack, Pending}`（答えの種類）。
   `Completion::RepairRollback(FinishedRun)`（巻き戻しの答えの後の送り直し）と `run_settlement::FinishedRun`（`finish_worker_result_with` の
   run の終わりの入力の組。7 つの引数を置き換えた）。作業ツリーの lock の file（`<task_dir>/.repair-rollback-<作業ツリーの dir の名>.lock`、
   `RepairJob::lock`。下の「巻き戻しの持ち主」）。fallback・切替の flag・config は無し。
6. 撤去: 確定の段で巻き戻しを走らせる経路（`RepairFacts::exhaustion` の中の `rollback_integration_repair` の呼び出し）、
   `Dispatcher::integration_repair_exhaustion`（`repair_finish::exhaustion_record` に移した。写しは残さない）、`repair_wait` の予定の event の
   探索の写し（`repair_finish::scheduled`）。§25 の試験のうち「確定の tick が巻き戻しの失敗を記録する」前提の文と表の最後の確かめは、
   「worker の巻き戻しの答えの後に記録する」「読めた作業ツリーは巻き戻しを待つ」に直した。
7. 不変条件と試験: 下の「試験」。

### 決定

- **待ちの置き場（DB）。** 打ち切りが決まり（`settled.integration_repair_exhaust`）、読みの答えで作業ツリーが repair の前の commit から
  動いている（`RepairFacts::rollback_needed`）run の確定は、`repair_finish::rollback_forms` が run の終わりの書き込みの止めない形を
  「WU の行は変えず（`running` のまま）、印 `IntegrationRepairRollbackPending` だけ」に替え、止める形はそのまま `write_run_end` に渡す。
  止めの判定（他の unit の決定の待ち）は同じ IMMEDIATE transaction の中なので、印は「止めなかった」ときだけ残る。止めたときは止める形が
  書かれ（今までと同じ。打ち切りは消え、巻き戻さない）、それ以降は今までの止めた run の確定と同じに進む。
- **待ちの導き方。** 待ちは「この run の印があり、WU が `running` で `last_run_id` が印の `run_id`」（`repair_finish::pending_rollback`。呼び元が
  WU を確かめる）。答えの後の確定が WU を遷移させたら待ちは終わる（印は残るが、WU が `running` でないので待ちと読まない）。
- **待つ間。** task は `running`、lease は延ばさない、WU は `running`、`WorkerFinished`・`IntegrationRepairExhausted`・task の遷移・memory の追記・
  quota の精算は書かない。run は `RepairFinishRuns` の段 `Rollback` の flight として手元にあり（`holds_run`・`holds_task`・`in_flight` に数える。
  §22 と同じ）、draining の daemon は答えの確定を待って exit する。run の表（`RunSupervisor`）からは確定の段の前に外れている。
- **巻き戻しと答え。** worker（std の thread、`repair-finish-<task>`）は `rollback_integration_repair`（§25 の上限つき）を走らせ、答え
  （`Reading::RolledBack(成功したか)` と、確定の段が組んだ checkpoint）を置いてから `Completion::RepairRollback(FinishedRun)` を送り直す。
  試験の既定（`git_wait_here` が真）はその場で巻き戻して送り直す（同じ `drain_completions` の loop が受ける）。
- **やり直しの規則（同じ daemon）。** `worker_finish::finish_after_rollback` が lease と WU（`WorkUnitRow::running`）を確かめ、外れていれば古い結果
  として捨てて答えを外し quota を返す（`on_worker_finished` と同じ）。合えば `finish_worker_result_with` を印を残した確定と同じ入力
  （`FinishedRun`: 結果・account・dispatch の時刻・provider・検査の不合格）で呼ぶ。答えが巻き戻しなので結果は信じず（`trusted` が偽。打ち切りが
  決まった run は信じても信じなくても同じ判定になる: `failed` は信頼に依らず、`completed` の打ち切りは信じない run だけ）、checkpoint は待つ前に
  組んだもの（`saved_checkpoint_or`。巻き戻した作業ツリーから組み直すと進捗の判定と記録が変わる）、書き込みは止める形を外す（止めの判定は印の
  transaction で済んだ。決定が印の後に来ても、run の終わりを先に書いたときと同じ扱い）。打ち切りの記録は `exhaustion_record` が答えから作る:
  成功なら `(fallback = true, rollback_to_sha = before)`、失敗なら `(false, None)`。今までの確定の段の巻き戻しと同じ中身。
- **入れ替えの時の扱い（daemon の再起動・handoff）。** 印は DB にあり、worker と答えは process 内だけにある。次の daemon の孤児の回収（手渡しの
  検査の引き継ぎ・lease の照合・期限の回収が呼ぶ `finalise_from_result_json` → `on_worker_finished`）は、`repair_wait` が印を見て作業ツリーを
  読まずに答え `Reading::Pending(理由)` を置き（`RepairFinishRuns::mark_pending`）、検査も起こさない（信じない答えなので検査の門を通らない）。
  確定は `rollback_forms` が「印は DB にある」ので何も書かずに巻き戻しの worker を起こし、上と同じ規則で確定する。巻き戻しの前に入れ替わった
  なら最初の巻き戻し、巻き戻した後・答えを書く前に入れ替わったならもう一度の巻き戻し（作業ツリーは既に `before` で clean なので `reset --hard`
  は同じ commit へ戻して成功する。§25 の `reflog` の確かめも通る）になり、どちらも巻き戻した tree を「信じてよい結果」と読まない。
  `result.json` は done なので、WU の検査の後の不合格で決まった打ち切り（印の理由が `work_unit_failed`）は検査の不合格と同じ形
  （`Terminal::Error{retryable: true}`）にすり替えて確定する（`repair_finish::restarted_result`。検査は巻き戻したかもしれない作業ツリーでは
  やり直さない）。前の daemon の巻き戻しの worker や git がまだ生きていても、次の daemon の巻き戻しは重ならない（次の「巻き戻しの持ち主」）。
- **巻き戻しの持ち主（作業ツリーの lock と DB の待ち）。** 「この run を確定するのは誰か」の正本は今までどおり DB（lease と、WU が `running` で
  `last_run_id` がこの run であること）。「作業ツリーに今書いてよいのは誰か」は作業ツリーの lock（`RepairJob::lock` の排他 `flock`。作業ツリーの外の
  task dir に置き、`status` を汚さない）の持ち主 1 本だけにする（`repair_finish::rollback_integration_repair`）。巻き戻しの worker は (1) lock を
  持てるまで待ち（tick の外の thread。前の持ち主の git は §25 の上限つきなので、上限と §16 の `KILL_GRACE` の内に必ず手放す）、(2) 持った後に DB の
  待ちを読み直し（`repair_finish::wait_reader`: WU が `running` で `last_run_id` がこの run か。読めなければ今までどおり進む）、待ちが既に終わって
  いれば（もう一方の daemon が巻き戻して確定した）git を起こさず「巻き戻していない」答えを置く（確定は WU が遷移した古い結果として捨てる）、
  (3) 待ちが立っていれば §25 の巻き戻しを走らせる。lock を開けない・持てない（`EINTR` など）ときは書かずに失敗（人の確認）。
  lock は `flock` なので、持つ process が終われば外れる。そのとき process の git の子は同じ unit の control group にあり、process と一緒に
  止められる（`celeris@.service` は既定の `KillMode=control-group`。ADR-0070）。SIGKILL を受けて返らない（D state の）git は userspace に戻らずに
  終わる。残った `index.lock` は次の巻き戻しの `reset --hard` を失敗させ、打ち切りは人の確認になる（作業ツリーを 2 本で書かない側に倒す）。
  入れ替えの前後で 2 本の巻き戻しが続けて走るとき（巻き戻しの前の入れ替え）、後の 1 本は前の 1 本が `before` へ戻した clean な tree を §25 の
  確かめ（branch・clean・`reflog`）の後に同じ commit へ戻し、成功する。記録は今までと同じ `(true, Some(before))`。DB の印に持ち主を書く案は採らない:
  持ち主の process が死んでも印は残り、生きている git の有無を DB からは判定できない（`flock` は持ち主の寿命そのもの）。
- **入れ替えの後に変わりうるもの（残り）。** 入れ替えの後のやり直しは、待つ前の checkpoint・検査の不合格の記録（`WorkUnitChecksFailed` 相当の
  event と usage）・account を持たない（process 内だけにあった）。checkpoint は作業ツリーから組み直すので、予算切れ（`budget_exhausted`）で
  打ち切った run の機械的な欄は巻き戻した tree のものになりうる。`result.json` を書かずに終わった run（adapter が作った終端）は孤児の回収が
  拾わず、今までどおり lease の回収で requeue になる（印は残るが WU が遷移した後は待ちと読まない）。
- **理由を印に持つ。** 印の `reason` は打ち切りの理由（記録の `reason` と同じ値）。入れ替えの後のすり替えの規則にだけ使う。
- **行数。** repo health（dispatcher module の本体の行・`finish_worker_result_with` の関数の行・`dispatcher.rs` の file の行・`Dispatcher` の method の数）を
  base から増やさない形にした: 判定の部品は `repair_finish` の free function、run の終わりの入力は `FinishedRun` の 1 引数、D15 の完了の要約は
  free function `plan_complete_summary`、`Completion` は `dispatcher/completion.rs` に移した（同じ module の中の file の移動）。

### 本番の挙動

- 打ち切りが決まり作業ツリーが動いた run（結果を信じられない run など）は、確定が「印を書いた tick」と「巻き戻しの答えの後の tick」の 2 回に分かれ、
  記録と遷移は巻き戻しの時間だけ遅れる。log: `integration repair exhausted; rolling the worktree back off the tick before recording it`（info）、
  走っている間は §22 の `integration repair finish read still running`。tick は巻き戻しの git を待たない。
- 作業ツリーが repair の前の commit のまま・読めない run、止めた run は今までどおり 1 回の確定（git を起こさない）。
- migration は無い（events の行の json に新しい `type` が増えるだけ）。この版より前の版へ rollback すると、印を持つ task の events を旧い版は読めない
  （未知の `type`）。運用者は rollback の前に印の数を読むだけで確かめる（進捗の「本番への移行」）。

### 試験（`crates/task-dispatch/src/dispatcher/tests/tick_git_stall_repair_finish/rollback.rs` と `repair_finish::tests`）

- `tick_git_stall_repair_finish_rollback_runs_off_the_tick_and_records_after_the_answer`: 巻き戻しの `reset --hard` を偽の git で止める。確定の tick は
  git を待たず、印が 1 件、WU と task は `running`、記録・`WorkerFinished` は無く、run は手元にある。gate を開けた後の確定が
  `(true, Some(before))`・`result_untrusted` を 1 回記録し、HEAD は `before`、WU と task は遷移する。
- `tick_git_stall_repair_finish_rollback_wait_survives_a_replacement_before_the_rollback`: 巻き戻しが止まった所で daemon を入れ替え、新しい dispatcher の
  `finalise_from_result_json` が印から巻き戻しをやり直す。前の daemon の worker が作業ツリーの lock を持つ間（20 tick）、新しい daemon の巻き戻しは
  git を起こさない（`gate.blocked()` が 1 のまま）。前の git を返した後に新しい daemon の `reset --hard` が走り、記録は `(true, Some(before))` で 1 回、
  印は増えない。
- `tick_git_stall_repair_finish::limits::rollback_reads_its_wait_after_holding_the_worktree_lock`: 試験が lock を持つ間、巻き戻しは終わらない。lock を
  持ったまま待ちを終わらせて（`waiting` を偽に）lock を放すと、巻き戻しは git を起こさず作業ツリーを動かさない。待ちが立っていれば `before` へ戻す。
- `tick_git_stall_repair_finish_rollback_wait_survives_a_replacement_after_the_rollback`: 前の daemon の巻き戻しが答えを置いた後（送り直しは処理しない）に
  入れ替え、新しい daemon が巻き戻した tree（`before` の clean な tree）を読まずに打ち切りを `(true, Some(before))`・`result_untrusted` で記録し、
  `IntegrationRepairResolved` を書かない。
- `repair_finish::tests::restarted_result_rebuilds_a_check_failure_only_from_its_marker`: すり替えの規則。
- 止めで打ち切りが消える場合: 既存の `tree_decisions/needed_before_hold_settle_race.rs` の (6)（`needed_before_hold_race_run_end_repair_untrusted`）が、
  印の transaction（止めない形が印、止める形が `blocked(decision)`）を通って、止めた WU の作業ツリーを巻き戻さず記録も書かないことを確かめる
  （replay も一致）。
- 記録の中身と遷移先が変わらないこと: 既存の `target_sync.rs` の `integration_repair_exhausted_*`（plan_issue・result_untrusted の巻き戻し・dirty
  failed）は試験の既定（その場で巻き戻して送り直す）で印と送り直しを通り、変えずに通る。§22・§25 の tick の試験も通る（§25 の 2 件は上の 6. の
  とおり直した）。
- 直す前の code で落ちること: 巻き戻しを tick の thread で走らせる変異（`rollback_later` の `wait_here` を真に固定）で上の tick の 3 件が「tick は
  git を待たない」で落ち、印を読まない変異（`repair_wait` の `pending_rollback` を無視）で入れ替えの 2 件が落ちる（進捗）。


### 付記 2026-12-16: 入れ替えの前の巻き戻しが 2 本重なった（設計 review の差し戻し）

設計 review（review run 01M9Z3DQ4JXRQK4AK2A920250P）が、巻き戻しを今だれが走らせているかが各 daemon の process 内の flight にしか無く、次の
daemon が印だけを見て 2 本目の巻き戻しを起こすと指摘した。入れ替えの前の試験は 30 回中 11 回、新しい daemon の巻き戻しを `(false, None)` と記録して
落ちていた（前の daemon の worker と新しい daemon の worker の `reset --hard` を同時に解放し、片方が `index.lock` で落ちる）。上の「入れ替えの時の扱い」の
「同じ commit への `reset --hard` なので結果は同じ」は同時実行の排他を含まない誤りだったので、その文を消し、「巻き戻しの持ち主」の決定を足した。
試験はその決定を確かめる形に直し、新しい試験を 1 件足した（上の「試験」）。直した後は rollback.rs の 3 件と lock の試験を 30 回ずつ回して全て通った。
lock を外した変異（`hold_worktree` を呼ばず `waiting` を読まない）では、lock の試験と入れ替えの前の試験の 2 件が落ちる（進捗）。

## 28. run-input-offtick: run の文書一覧と開始 HEAD（2026-12-16）

task: 01M9XWG8JJZ4YST6MR6MB9K6BM。表の #18・#9a。

実装前 brief:
1. 原因: `run_extras` の repo mount の一覧と `run_write_bases` が tick で git を待つ。
2. owner: run 起動前の入力収集。新しい `run_prepare` は git・ファイルの読みだけを担当する。
3. 再利用: `OffTickAnswers`・`changes::run_start_head`・`docs::list`・`GitGate`。
4. 採用: lease 取得前に入力を worker に渡し、答えが無ければ見送る。run の非同期本体で読む案は、開始記録を先に作るので採らない。
5. 追加: `ExecutionCoordination` に起動前の読みの表。鍵は task と WU、入力の変更は既存の `OffTickAnswers` が破棄する。永続状態・fallback・port・切替は増やさない。
6. 撤去: `run_extras` の同期の知識一覧生成と `dispatch_one` 終盤の同期の開始 HEAD 採取。
7. 不変条件: mount の順序・索引の内容・失敗時の空一覧、開始 HEAD を worker 起動前に固定する規則を維持する。停止した git の印で待つ試験で、未起動・lease 未取得と解除後の起動を確かめる。

決定:
- worker に渡すのは DB から導いた入力の写しだけ。task の更新時刻・worktree・mount・repo 設定が変われば前の答えを使わない。
- 答えは起動前の tick が一度だけ消費する。失敗した thread は警告を出して起動を見送り、次の tick で読み直す。git の失敗の意味は既存の読み取り関数のまま。
- 待つ間は lease・WorkerStarted・run の行を作らない。再起動・handoff では表を捨て、SQLite から同じ候補を選んで読み直す。読み取りだけなので前の worker の答えは適用しない。
- 試験用の同期実行は `git_wait_here(self)` を入口に渡す。表に切替の写しは持たない。
- #16（review の判定の材料）の決定は下の付記「survey16」に記す。
- 起動前の読みは `TickReport::offtick_pending` に含める。`OffTickAnswers::pending` は実行中を報告し、未消費の完了は一度だけ報告する。別の admission gate で待つ候補の答えを永続的な進行扱いにしない。
- KB の `ensure_index` は索引を書き直す場合があるので tick 側で直列に実行し、その一覧を worker の入力にする。既存の KB 自体の git log は今回の repo 文書一覧（#18）の対象外で、その実行場所は変えない。repo mount の resolve_default_branch・ls-tree と開始 HEAD だけを tick 外で読む。dir・memory の読みは書き込みを伴わない。
- Git の開始 HEAD の採取場所が空で repo mount も無い入力は、worker を起こさず同じ tick で文脈を組む（従来と同じファイルの読みだけ）。新旧を切り替える flag や失敗時の fallback ではなく、今回移す git があるかの区分。Git を使わない run に追加の tick 待ちを入れないことは、既存の `long_run_soak`・`script_compare_lane_rules`・`routing_budget_suite::tick_scale_baseline` が検証する。

### 付記 2026-12-16（survey16）: #16 review の判定の材料の決定

対象は main の `81c85ab1`（survey の時点）の行。path は `crates/task-dispatch/src/` 相対。各行の全呼び出し元・上限・tick の thread かは進捗
`agent-docs/progress/2026-12-16-review-run-input-offtick.md` の表に書いた。要点:
- `health_review/policy.rs` の git（`with_base_checker` の :219 rev-parse・:260 archive、`git_stdout` :289）の呼び出し元は 4 系統。tick の外:
  `worker_profile.rs:54`（run の起動の非同期部分の spawn_blocking）、`gate.rs:758`（`with_checker` ← `run_health_check` ← `health_gate`。呼び出し元は
  `check_item.rs:221` `evaluate_at`〈`run_item` :447 の spawn_blocking〉と `review_item.rs:126`〈`HealthInputJob::attach`。review の非同期 task〉）と
  `gate.rs` の `git_stdout`（:690・:895・:1065・:1100。同じ経路）。tick: `design_gate.rs:139` `base_review_policy` ← `plan_review_policies` ←
  `design_brief_gate` ← `planner_flow.rs:121` `on_planner_finished` ← `worker_finish.rs:231` ← `drain_completions`、`input.rs:930`・:968 ←
  `requested_policy` ← `design_gate.rs:257` `design_review_hold` ← `dispatch_run.rs:191`（`dispatch_one` の admission）。上限: `load_review_policy`
  は `REVIEW_POLICY_TIMEOUT` 20 s（rev-parse・archive・tar・python の合計。各 git は残り時間）、`requested_policy` の `show_at` はもう 20 s。tick の
  2 経路は `repo_review_base` → `review_target_ref` も通り、repo の行に `default_branch` が無く木の子でないときだけ `resolve_default_branch`
  （`changes::git` 30 s）を起こす。
- `check_item.rs:533` `head_commit`（`Command::output`、上限なし）← `phase_target` ← `phase_health` ← `phase_integration.rs:645` `start_integration`
  （tick）。同じ `phase_health` と `work_units.rs:96` `work_unit_health` の `health_review_target` → `review_target_ref`（上の条件で git 30 s）。
  `HealthTarget` を使うのは統合の非同期 task（:726 `at_head` → `run_integration_checks` → `run_item` の spawn_blocking）と WU の検査の非同期 task
  （`work_units.rs:124`）だけ。
- `target_base.rs:40` `git`（`Command::output`、上限なし。merge-base・merge-tree --write-tree・show・commit-tree）← `health_base` ← `check_item.rs:195`
  `evaluate` ← `run_item` :447 の spawn_blocking。呼び出し元はこの 1 つで、どちらの経路（統合・WU の検査）も tick の外。
- `checkpoint.rs:43` `resolve_default_branch`・:48 `changes`（`changes::git`、各 30 s）← `gather_repo_facts` ← `review_verdict.rs:598`
  `try_review_repair` ← `on_review_finished` :442 ← `drain_completions`（`dispatcher.rs:1725`、tick）。
- 同じ `gather_repo_facts` ← `phase_integration.rs:1171` `schedule_integration_check_repair` ← `on_integration_finished` :822 ← `drain_completions`（tick）。

移し方の候補の比較。(a) 既に tick の外で走る task（review の非同期 task・統合の非同期 task・run の非同期部分）で読み、完了の便
（`Completion::Review`・`Completion::Integration`）か run の入力に載せる。表を増やさず、便が届くまで判定は適用されない。(b) `OffTickAnswers` で答えを
持ち、副作用の前で見送る。review と統合の完了処理は `WorkerFinished`・quota の精算・supervisor の取り外しの後に材料を読むので、(b) には完了を保留して
送り直す入口が要る（§22 の `RepairFinishRuns` と同じ仕組み）。

決定:
1. **review の修復の材料（`try_review_repair` の diff_stat）: (a)。** review の非同期 task（`review_spawn.rs` の `review_task` の戻りの後、ADR-0118 の
   snapshot の照合の前）で、判定に不合格が 1 つでもあるときだけ `gather_repo_facts` を読み、`ReviewOutcome` の新しい欄に載せる。`on_review_finished`
   はその欄を使い、tick では git を起こさない。読む cwd・branch は tick が spawn の前に DB と path から決める（git なし）。読めない・打ち切りは今まで
   どおり `None`（objective に diff_stat を載せない）。
2. **段の統合の health の head と target（`phase_health`）、WU の検査の target: (a)。** tick は DB だけで決まる入力（段の基点 `phase_base_commit`、
   target の spec = 木の子の親 branch か repo の行の `default_branch`、source の path）を `HealthTarget` に入れ、git による解決（merge の前の HEAD の
   rev-parse、`resolve_default_branch`）は統合の非同期 task の spawn_blocking の先頭（`integrate` の前。「merge の前の HEAD」の意味を保つ）と WU の
   検査の `evaluate`（spawn_blocking）で行う。解決できなければ今までと同じ理由の文で Unavailable（health は Error。合格にしない）。
3. **`target_base` の git: 場所は変えず（既に spawn_blocking）、`changes::git` の上限つき起動に替える。** 読み（merge-base・rev-parse・show）は
   `GIT_TIMEOUT` 30 s、object を書く merge-tree --write-tree・commit-tree は `GIT_WRITE_TIMEOUT` 300 s。打ち切りは `Err`（理由）で、今までの
   「読めない」と同じ扱い（Unavailable・Error）。
4. **統合後の検査の失敗の repair の材料（diff_stat）: (a)。** 統合の非同期 task が `run_integration_checks` の後、不合格が 1 つでもあれば
   `gather_repo_facts` を読み、`IntegrationRun` の新しい欄に載せる。`on_integration_finished` はその欄を使う。branch は tick が spawn の前に決めて渡す。
5. **planner の完了の review 方針（`design_brief_gate`）: (b)。** 計画が書く repo は完了の tick で plan の file から決まる（git なし）ので、run の
   非同期部分では先読みできない。§22 の完了の送り直し（`RepairFinishRuns` の `RunEnd` の段。run を supervisor の表に残し、`WorkerFinished`・quota の
   精算を書かない）に、方針の読み（repo ごとの review target の解決と `base_review_policy`）を job の種類として足す。答えが無ければ worker を起こして
   完了処理から返り、worker が答えを置いて `Completion::Worker` を送り直す。次の tick の `on_planner_finished` は答えを取り、今までと同じ判定（brief
   の要否・risk・`DesignReviewRequested`）をする。表は増やさない（同じ「完了を答えの後に送り直す」仕組みを 2 つ持たない）。
6. **設計 review の起動の方針（`design_review_hold` → `requested_policy`）: (a)。** tick は DB だけで決まる入力（repo の path・target の spec・計画の
   write path・`policy_sha256`・risk の理由・brief・plan_summary）を side review の run に渡し、`run_side_reviewer` の非同期部分（adapter を起こす前。
   `worker_profile` の `RunWorkspace::into_context` と同じ場所）が target の解決・`base_review_policy`・owner 地図の `git show` を読んで
   `DesignReviewRequest` を組む。読めなければ今までと同じ（policy は `None`、owner_rows は空）。
7. **残す。** `gate` からの呼び出しは既に tick の外（場所も上限も変えない）。`worker_profile` の読み（`load_review_policy`）も tick の外だが、
   読む target は tick が決めていた（下の訂正）。`review_target_ref` の `review_sync_targets`・`target_commit_time` からの呼び出しは #10b・#11
   （review の起動の同期）の行で、この task の対象外。
   - 訂正（付記 launch-policy）: 最初の版はここに `review_policy_target` からの呼び出しも #10b・#11 として書いたが、誤り。呼び出し元は review の
     起動ではなく run の起動の tick（`dispatch_one` → `run_context.rs` `run_extras` → `worker_profile.rs` `run_workspace` → `policy.rs`
     `review_policy_target` → `review_target_ref`）で、repo の行に `default_branch` が無く木の子でない task では `resolve_default_branch` の git
     （各 30 s）を lease を取った後の tick で起こしていた。#16 policy の 4 つ目の tick の経路として付記 launch-policy で移した。

対象が進んだときの規則:
- review: 非同期 task が読んだ材料は、同じ task の ADR-0118 の snapshot の照合（HEAD・branch・target の sha）を通った判定にだけ付いて届く。照合に
  落ちれば `target_stale` で判定ごと捨て（attempts を消費しない）、材料も使わない。捨てた判定の指摘の引き継ぎ（01M9X8KD9G8T）と reviewer が判定でき
  なかったときの扱い（01M9X7EFYWNA・01M9XHZM5SNR）は `on_review_finished` の順序を変えないので今までどおり。
- 統合: 統合の非同期 task は `ProcessTable` の Integration の entry を持ち、task の作業ツリーは統合が持つ。届いた結果は task・WU が running でなければ
  捨てる（`stale integration result discarded`。既存）。材料は結果と同じ便で届くので、古い材料だけが使われることはない。
- planner: 答えは run id が鍵で、送り直した完了が一度だけ取る。答えを読んでから判定するまでに base が進む窓は、今までの tick の読みと同じ。判定に使った
  方針の sha は `DesignReviewRequested` に残り、設計 review の起動（6）は起動時に読み直して sha が合わなければ policy を渡さない（既存の
  `requested_policy` の照合）。
- 設計 review の起動: 起動時に読むので、起動の直前の tick で読む今と同じ時点。

daemon の再起動と handoff:
- 1〜4: 読みは非同期 task の中だけにあり、何も書かない。SIGTERM・handoff の draining で task が中断されれば、review は reviewing のまま次の daemon が
  review を起こし直し（今までの review の中断と同じ）、統合は `reconcile_integration` が起こし直す。前の daemon の材料は便ごと失われ、古い材料で判定しない。
- 5: §22 と同じ。読みの間の run は run の表にあり `in_flight` に数える（draining の daemon は送り直しの確定を待ってから exit）。process が途中で終われば
  答えは失われ、次の daemon の孤児の回収が `result.json` から確定し直すとき、同じ入口で読みをやり直す。
- 6: side review の run が起きる前に読むので、起きていない run には何も残らない。`design_review_hold` が次の dispatch で起こし直す。

試験の接頭辞: `review_input_offtick_`（1）、`phase_input_offtick_`（2〜4）、`policy_input_offtick_`（5・6）。どれも `GitGate` の止めた git の印で待ち、
tick が返ること・判定や起動をしないこと・開けた後の tick で今までと同じ結果になることを確かめる。review は snapshot が進んだときに `target_stale`
で捨てることも確かめる。

### 付記 2026-12-16（review-repair）: review の修復の材料を review の非同期 task で読む（survey16 の決定 1 の実装）

task: 01M9XWG8JJZ4YST6MR6MB9K6BM の WorkUnit review-repair。表の #16 checkpoint / review。

決定（survey16 の決定 1 を実装の形にしたもの）:
- `ReviewOutcome` に `repair_diff_stat: Option<String>` を足す。review の非同期 task（`review_spawn.rs` の `spawn_review` の `tokio::spawn`）が
  `review_task` の戻りの後に `ReviewOutcome::settle` を呼び、その中で ADR-0118 の snapshot の照合の前に `checkpoint::RepairFactsSite::read` で
  読む。snapshot の照合の loop は `spawn_review` の非同期部分から `settle` へ中身を変えずに移した（巨大関数の `spawn_review` の行を増やさない
  ため。読みと照合の順序を 1 か所で守る）。読みは `spawn_blocking` の thread で、
  git は今までどおり `gather_repo_facts`（`task_ops::changes` の上限つき起動、各 30 s）。読めない・打ち切りは `None` で、objective に diff_stat を
  載せない（今までと同じ）。
- 読む作業ツリーと branch（`RepairFactsSite`）は tick の `spawn_review` が `task_workspaces_for` から決める。以前の `try_review_repair` と同じ選び方
  （先頭の repo の作業ツリーと branch）で、git は起こさない（`task_workspaces_for` は `spawn_review` が既に同じ tick で呼んでいる）。
- 読むのは判定の適用が修復を試みうる review だけ（`ReviewOutcome::may_need_repair`）: 修復できる種類の task（`review_decision::repairable_kind`。
  `review_repair_class` と同じ判定を共有する）で、不合格の判定があるか、reviewer が判定できなかった（`provider_failure`。延期の上限に達すると
  適用側が reviewer の条件を不合格にする）。policy の承認の門（`policy_review_gate`）は合格の review にだけ不合格を足し、その不合格は修復できない
  種類（`SUBSTANTIVE_SCOPE`）なので数えない。合格の review は今までどおり材料を読まない。
- `try_review_repair` は `&ReviewOutcome` を受け、`repair_diff_stat` を使い、git を起こさない。tick の側の `gather_repo_facts` と
  `task_workspaces_for` の呼び出しは消した。
- 新しい表・状態・切替・fallback は無い（材料は判定と同じ便で届く）。試験用の切替も使わない（review は元から非同期 task）。

対象が進んだとき: 材料は snapshot の照合の前に読むので、読む間（git が止まっている間を含む）に HEAD・branch の head・target が動けば、照合が
`target_stale` を立て、`on_review_finished` は判定ごと捨てる（`defer_stale_verdict` が指摘を `ReviewTargetAdvanced` に残し、attempts を使わず
reviewing のまま）。材料は判定と同じ `ReviewOutcome` にしか無いので、古い材料だけが後の判定に使われることはない。やり直した review が読み直す。

daemon の再起動と handoff: survey16 の 1〜4 のとおり。読みは非同期 task の中だけで何も書かない。task が中断されれば review は reviewing のまま次の
daemon が起こし直し、前の daemon の材料は便ごと失われる。

試験（`crates/task-dispatch/src/dispatcher/tests/review_input_offtick.rs`）: `review_input_offtick_tick_returns_while_facts_read_blocks`、
`review_input_offtick_target_advance_discards_verdict_and_facts`、`review_input_offtick_head_advance_discards_verdict_and_facts`。どれも
`GitGate` で `git diff --numstat --no-renames <分岐点>`（修復の材料の読みだけ）を止め、止まった印で待つ。直す前の code では 3 件とも判定の適用の
tick が材料の git を待ち、`the tick waited for the review repair facts git` の assert で落ちる。

### 付記 2026-12-16（phase-health）: 段の統合の health の入力と統合の修復の材料を統合の非同期 task で読み、target_base の git に上限を付ける（survey16 の決定 2・3・4 の実装）

task: 01M9XWG8JJZ4YST6MR6MB9K6BM の WorkUnit phase-health。表の #16 check_item・target_base・checkpoint / integration。

決定（survey16 の決定 2〜4 を実装の形にしたもの）:
- health の review target は、tick では DB だけで決まる入力 `check_item::TargetSpec`（`pre_review_sync::target_spec` の親 branch・repo の行の
  既定 branch と、source の path）にして `HealthTarget.target` に持つ。解決（`pre_review_sync::review_target`。親 branch も既定 branch の設定も
  無いときだけ `resolve_default_branch` の git）は `check_item::evaluate`（`run_item` の spawn_blocking）が行う。WU の検査（`work_unit_health`）と
  段の統合（`phase_health`）の両方が同じ形になる。survey16 の決定 2 は段の統合の解決を merge の前に置いていたが、解決するのは branch の名前で
  merge に依らないので、WU の検査と同じ評価の thread で解決する。解決できないときの文（`repo <name> の review target を解決できない`）、store を
  読めないときの文（`repo <name> の review target を読めない: <e>`）、Unavailable → Error（合格にしない）は今までと同じ。
- 段の統合の取り込みが無いときの base は、tick では `check_item::PhaseHealth`（段の基点。無ければ merge の前の HEAD を読む印）にする。統合の
  非同期 task の spawn_blocking の先頭で `PhaseHealth::before_merge` が `integrate` の前に HEAD を読む（「merge の前の HEAD」の意味は変えない）。
  `head_commit` は `task_ops::changes::git`（`GIT_TIMEOUT` 30 s）にした。merge の loop は `start_integration` から free function `merge_phase` へ
  中身を変えずに移した（巨大関数の行を増やさない）。
- 統合後の検査に不合格があれば、統合の非同期 task が `checkpoint::RepairFactsSite::read` で diff_stat を読み、`IntegrationRun::repair_diff_stat`
  で届ける。読む作業ツリーと branch は `RepairFactsSite::of_first_git_repo`（以前の `schedule_integration_check_repair` と同じ、先頭の git の
  repo の作業ツリーと branch）で、統合の開始の tick が決める（git なし）。`schedule_integration_check_repair` はその欄を使い、git を起こさない。
  `IntegrationRun` は統合の owner の `phase_integration.rs` へ移した（dispatcher.rs の本体の行の上限のため）。
- `target_base` の git は `task_ops::changes::git_with_env`（上限つき）にした。読み（rev-parse・merge-base・show）は `GIT_TIMEOUT` 30 s、object を
  書く merge-tree --write-tree・commit-tree は `GIT_WRITE_TIMEOUT` 300 s。exit code の区別（呼び出しごとに許す code の集合）は同じで、起動の
  失敗・打ち切り・許さない code は `Err`（Unavailable → Error。合格にしない）。`changes::git` は `core.quotePath=false` を付けるので、merge-tree の
  衝突の path は引用されない形で返る（検査器の file の照合は引用の無い path で行う）。
- 新しい表・状態・切替・fallback は無い（入力と材料は統合・WU の検査の結果と同じ便で届く）。試験用の切替も使わない（統合と WU の検査は元から
  非同期 task）。

対象が進んだとき: merge の前の HEAD は merge と同じ thread で直前に読むので、tick で読んでから merge するまでの窓が無くなった。修復の材料は検査の
後に読むので、待つ間に統合の HEAD が進めば、読んだ時点の HEAD の diff_stat が objective に載る（検査の時点の古い値は使わない）。届いた結果は
task・統合 WU が running でなければ捨てる（既存の `stale integration result discarded`）。review target は評価の時点で解決し、その ref の sha は
`health_base` が評価の時点で読む。

daemon の再起動と handoff: survey16 の 1〜4 のとおり。読みは統合・WU の検査の非同期 task の中だけで、何も書かない。中断された統合は
`reconcile_integration` が起こし直して読み直し、WU の検査は今までの検査の中断と同じ扱いになる。前の daemon の入力と材料は便ごと失われる。

試験（`crates/task-dispatch/src/dispatcher/tests/phase_input_offtick.rs`）: `phase_input_offtick_integration_start_tick_returns_while_target_read_blocks`
（`symbolic-ref --quiet --short refs/remotes/origin/HEAD` を止める）、`phase_input_offtick_check_repair_tick_returns_while_facts_read_blocks`・
`phase_input_offtick_head_advance_while_facts_read_blocks_uses_the_new_head`（`diff --numstat --no-renames <分岐点>` を止める）。gate は
`before_integration_start` の hook で入れ（葉の WU の git は止めない）、止まった印で待つ。直す前の code では 3 件とも、統合の開始か完了の tick が
git を待って `the tick waited for …` の assert で落ちる。merge の前の HEAD の読み（段の基点が無い段だけで走る）を止める試験と、target_base の
打ち切りの試験はこの unit では足していない（前者は段の基点の無い段を作る土台が無い。後者は本番の上限 30 s を実時間で待つことになる）。前者は付記
launch-policy で足した。exit code の
区別と Unavailable の扱いは既存の `target_base_tests.rs`（評価と assert は変えず、入力の組み立てだけを `TargetSpec`・`before_merge` に合わせた）が
確かめる。

### 付記 2026-12-16（design-policy）: planner の完了と設計 review の起動の review 方針を tick の外で読む（survey16 の決定 5・6 の実装）

task: 01M9XWG8JJZ4YST6MR6MB9K6BM の WorkUnit design-policy。表の #16 policy の tick の 2 行（`design_brief_gate` → `plan_review_policies`、
`design_review_hold` → `requested_policy`）。path は `crates/task-dispatch/src/` 相対。

決定（survey16 の決定 5・6 を実装の形にしたもの）:
- 方針を読む base は、tick では DB と作業場所だけで決める `health_review::policy::PolicyBase`（repo の dir と target の入力。案件の repo の無い
  作業場所は worktree の base の commit、ほかは `pre_review_sync::target_spec` の親 branch と repo の行の既定 branch）にした。target の解決
  （`pre_review_sync::review_target`。親 branch も既定 branch の設定も無いときだけ `resolve_default_branch` の git 30 s）と方針の読み
  （`base_review_policy`。`REVIEW_POLICY_TIMEOUT` 20 s）は `PolicyBase::read`（blocking）が行う。`repo_review_base` は design_gate.rs から方針の
  owner の policy.rs へ移した（dispatcher の module の本体の行の上限のため。違いは git を読まないことだけ）。理由の文（`repo <name> の target
  branch を解決できない`・`… を読めない: <e>`・remote・Absent）は同じ。
- planner の完了（決定 5）: §22 の完了の送り直し `repair_finish::RepairFinishRuns` に、仕事の種類 `FinishJob::Policies`（読みの閉包）と答え（repo
  ごとの方針）を足した。表は増やさない。閉包にしたのは、repair_finish から health_review を使うと既存の循環（dispatcher ↔ health_review::policy）
  に入るため。`on_worker_finished` の入口（run を supervisor の表から外す前・何も書く前）で、計画の無い task の planner の run が計画の検証に回る
  終わり方（`plan_file_checked`）なら、`Dispatcher::planner_policy_wait` が task の先頭の repo と作業場所の全ての repo のうち base が決まる repo
  を仕事にする。答えが無ければ worker を起こして返る（`WorkerFinished`・quota の精算・runs の索引・計画の採用と却下・planner の試行を書かない）。
  worker は読み終えて答えを置き、`Completion::Worker` を送り直す。次の tick の `design_brief_gate` が答えを取り出し、計画が書く repo の分だけを
  今までと同じ判定（brief の要否・risk・`DesignReviewRequested`）に使う。
  - 読む repo を計画の repo に絞らない理由: 計画の file の検証は run を手元から外した後の `on_planner_finished` にあり、入口では計画の repo が
    決まらない。計画が書きうる repo（作業場所の repo）を全部読み、判定は計画の repo だけを使うので、判定は同じ。読みの数は作業場所の repo の数
    まで増える（tick の外）。
  - 答えに無い repo: base が git なしで決まらない repo（remote・git の repo が無い）は今までと同じ状態。base が決まるのに答えが無い repo は
    入口が全部読むので本番では起きないが、起きたら `Unavailable`（risk unknown。合格にしない）。
  - 試験の既定（`TestHooks::git_off_tick` が偽）はその場で読む（§24）。
- 設計 review の起動（決定 6）: side review の共通の起動口 `start_side_review` の文脈を閉包（`FnOnce() -> ReviewRequest`）にし、
  `run_side_reviewer` が adapter を起こす前に spawn_blocking で組む。設計 review の閉包は tick が決めた base（DB だけ）と計画の write path・
  `policy_sha256`・risk・brief・計画の要約を持ち、`requested_policy`（方針の sha の照合と owner 地図の `git show`。各 20 s）を呼ぶ。親の途中評価は
  組み済みの文脈を返す閉包を渡す（中身は変えない）。読めなければ今までどおり方針は `None`、owner 地図の行は空。reviewer の run は今までどおり
  tick で起きる（`WorkerStarted`・runs の索引・quota の開始）。止まっている間は adapter に文脈が渡らず、`DesignReviewed` も書かれない。
- 変えないこと: 方針を読めないときの扱い（Unavailable → risk unknown → 設計 review）、`REVIEW_POLICY_TIMEOUT`、検査器の選び方
  （`gate::with_applicable_checker`）、`DesignReviewRequested` の中身、`requested_policy` の sha の照合、LLM を呼ばないこと。

対象が進んだとき:
- planner: worker は読みの時点で target を解決する。git が止まっている間に target が進めば、進んだ版の方針で判定する（試験 3）。答えを置いて
  から送り直した完了を処理するまで（次の tick の drain）の窓は残る（今までの tick の読みと判定の間より最大 1 tick 長い）。判定に使った方針の sha は
  `DesignReviewRequested.policy_sha256` に残り、設計 review の起動が読み直して照合する。
- 設計 review の起動: 起動の run の中で target を解決して読むので、`DesignReviewRequested` の後に target が進んで方針の sha が変われば、reviewer に
  方針を渡さず owner 地図の行も渡さない（既存の照合。試験 4）。

daemon の再起動と handoff:
- planner: §22 と同じ。読みの間の run は `RepairFinishRuns` にあり、`in_flight`・`holds_run` に数える（draining の daemon は送り直しの確定を
  待ってから exit する。lease の照合と `finalise_from_result_json` は同じ run を二重に確定しない）。process が途中で終われば答えは失われ、次の
  daemon の孤児の回収が `result.json` から確定し直すとき、同じ入口で読み直す。
- 設計 review の起動: run は tick で起きている（`WorkerStarted`）ので、文脈を組む途中で daemon が終われば、今までの reviewer run の中断と同じ扱い
  になる（孤児の回収が閉じ、`design_review_hold` が判定の無い run として `max_reviewer_retries` まで起こし直す）。前の daemon の読みは残らない。

log: 完了の送り直しの log（`integration repair finish read started off the tick`・`… still running`）に `kind`（`integration-repair` か
`planner-policy`）を足した。文は変えない。どちらも debug の行（still running は 600 s 以上だけ warn）で、本番の既定の info では出ない。

試験（`dispatcher/tests/policy_input_offtick.rs`。task の repo `code` を持つ compound task。target は `refs/heads/main`）:
`policy_input_offtick_planner_finish_waits_for_the_policy_read`・`policy_input_offtick_planner_target_advance_uses_the_new_policy`・
`policy_input_offtick_design_review_target_advance_drops_the_old_policy`（`rev-parse --verify --quiet refs/heads/main^{commit}` を planner の run の
後に止める）、`policy_input_offtick_design_review_reads_policy_in_the_run`（設計 review の起動だけが読む `show refs/heads/main:OWNERS.md` を止める）。
止まった印で待つ。直す前の code では 4 件とも、完了か起動の tick が git を待って `the tick waited for the review policy git` の assert で落ちる。

### 付記 2026-12-16（close-out）: main の §26・§27 との取り込みで決めたこと

- 節の番号: main が §26（eval-prep-mark）と §27（repair-rollback-offtick）を先に使っていたので、この task の節を §28 にした。
- 完了の送り直しの表 `repair_finish::RepairFinishRuns` は 1 つのまま、§27 の仕事（巻き戻し待ちの印の答え・巻き戻しの worker）と付記 design-policy
  の仕事（planner の review 方針の読み）の両方を載せる。worker を起こす口は §27 の `launch` の 1 つで、答えの型は `FinishFacts`（作業ツリーの事実・
  巻き戻しの結果か、repo ごとの方針）。入口の判断は、巻き戻し待ちの印を見る `needs_wait`（統合の repair の WU の run だけ）と、印の無い仕事の
  `needs_read`（planner の方針の読み。`needs_wait` の残りもここを通る）に分けた。planner の run に巻き戻し待ちの印は付かないので、§27 の判断は
  変わらない。巻き戻しの log の `kind` は `integration-repair-rollback`。

### 付記 2026-12-16（launch-policy）: run の起動の review 方針の target を tick の外で解決する（survey16 の決定 7 の訂正）

task: 01M9XWG8JJZ4YST6MR6MB9K6BM の WorkUnit launch-policy。final review が、run の起動の tick に `review_policy_target` の git が残ることを見つけた
（決定 7 の訂正）。path は `crates/task-dispatch/src/` 相対。

原因: 先頭の repo の review target を決める規則が 2 つあった。`repo_review_base`（DB と作業場所だけ。付記 design-policy）と `review_policy_target`
（target を `review_target_ref` で解決する。git あり）。design-policy は planner の完了と設計 review の起動を前者に移し、run の起動（`run_extras` →
`run_workspace`）だけが後者を使い続けた。`run_extras` は lease・`WorkerStarted`・run の行の後に走るので、git が返らないと tick は lease を持ったまま
返らない。#18 の worker（文書一覧）は同じ `resolve_default_branch` を lease の前に読むが、方針の target は別に tick で読み直していた。

比較した形: (a) tick は `repo_review_base` で `PolicyBase` を決めて `RunWorkspace` に持たせ、run の起動の非同期部分（`RunWorkspace::into_context` の
spawn_blocking）が `PolicyBase::read`（target の解決と方針の読み）を呼ぶ。(b) #18 の worker の答え（`run_prepare::PreparedRun`）に target を足す。

決定:
1. **(a)。** 方針の読み（rev-parse・archive・python）は元から run の非同期部分にあり、target の解決を同じ場所へ足すだけで済む。表・状態・切替・
   fallback は増えない。設計 review の起動（付記 design-policy）と同じ形になる。(b) は答えの欄と照合の条件が増え、`review_policy_target` の規則も
   残る。
2. **`review_policy_target` を消し、規則を `repo_review_base` の 1 つにする。** run の起動は `repo_review_base(task, "")`（`""` は作業場所の先頭の
   repo = worker の cwd）を呼ぶ。消した関数と同じ結果にするため、`repo_review_base` は target を見つけた作業場所の repo の名前で引く（以前は引数の名前
   で引いていた）。名前を渡す経路（design_gate）は引数と作業場所の repo の名前が同じなので結果は変わらない。task を作った後に repo の行の名前が
   変わり、task の参照に当たらない repo は、消した関数と同じく worktree の base を target にする。
3. **変えないこと:** prompt の中身（方針の節）、方針を入れる run の範囲（対話 run には入れない）、`Absent` と `Unavailable` の区別と理由の文
   （remote は `remote workspace`、作業場所を解決できない、`repo <name> の target branch を解決できない`・`… を読めない: <e>`）、
   `review policy unavailable` の warn、`REVIEW_POLICY_TIMEOUT`（20 s。target の解決はその前の `resolve_default_branch` で各 30 s）、検査器の選び方。

待つ間: run の行・lease・`WorkerStarted` がある間に、run の非同期部分が target の解決の git を待つ。これは元からある方針の読み（同じ場所・上限つき）
と同じ扱いで、adapter はまだ起きていない。git の上限（`resolve_default_branch` の 2 回の各 30 s と方針の読みの 20 s）を超えれば `Unavailable` に
なり、方針の節を出さずに run を続ける（今までの「読めない」と同じ）。run の壁時計（lease の期限）はこの待ちを含む。tick は返り、heartbeat と
handoff は止まらない。

対象が進んだとき: target は run の非同期部分で解決するので、tick が run を起こしてから解決するまでに既定 branch や親 branch が進めば、解決の時点の
値を使う（以前は tick の時点の値。差は同じ run の起動の中の数 tick）。worker の prompt に入る方針は解決の時点の base の版で、これは run を起こす
時点の方針として今までと同じ意味を持つ（判定に使う方針は、planner の完了と final review がそれぞれの時点で読み直す）。

daemon の再起動と handoff: 解決と読みは run の起動の非同期部分（`run_worker`）の中だけで、何も書かない。途中で daemon が終われば、今までの run の
起動の中断と同じ扱い（lease の切れた run は孤児の回収が閉じ、task は今までの規則で次の run を起こす）。前の daemon の解決は残らず、次の run は
起動の時点で読み直す。draining の daemon は run を `in_flight` に数えるので、handoff は今までどおり run の終わりを待つ。

監査（同じ取りこぼしを残さないため）: 計測の patch（commit しない。`task_ops::changes` の git の起動と `Command::new("git")` の全ての場所で、
`Dispatcher::tick`・`dispatch_one` の中なら backtrace を記録する）を当てて、task-dispatch の dispatcher と health_review の試験 1695 件を走らせた。
`dispatch_one` の中で起きた git は 3 種類だけで、#16・#18・#9a に当たるものは無い: `candidate_required_checks` の `git show`・`cat-file`・
`ls-tree`（#10b。`start_final_review_from_ready` → `spawn_review`）、`LocalWorktree::ensure_blocking`（#5。`start_integration_from_ready` →
`start_integration`。段の統合の task (g)）、`DepIntegrationReads::read_now`（§21。試験の既定のその場の読みだけで、本番は tick の外）。
`Command::new("git")` を直接呼ぶ関数の静的な列挙でも、試験が通らない経路で `dispatch_one` から届く #16・#18・#9a の git は無かった（進捗の
「launch-policy」の節に一覧）。

試験: `dispatcher/tests/run_prepare.rs` の `run_prepare_default_branch_waits_off_tick_at_both_reads`（`default_branch` の無い repo で
`symbolic-ref --quiet --short refs/remotes/origin/HEAD` を止める。1 回目の止まり〈#18 の worker〉では task は ready で run の行が無く、2 回目の
止まり〈run の非同期部分の方針の target〉では run の行があって adapter が起きない。どちらの間も tick は返り、開けた後は同じ文書索引と方針が
worker に届いて task は done）、`dispatcher/tests/phase_input_offtick.rs` の `phase_input_offtick_merge_start_head_tick_returns_while_head_read_blocks`
（段の基点の無い段で merge の前の HEAD の読み `rev-parse --verify HEAD^{commit}` を止める。tick は返り、統合の検査を始めず、開けた後の health の
base は段の始まりの commit）、`dispatcher/tests/health_review_policy.rs` の `health_review_worker_profile_base_follows_the_first_repo_of_the_workspace`
（run の起動の base の決まり方。repo の行の名前が変わった後も worktree の base）。直す前の形（前者は `policy.rs`・`worker_profile.rs` を修正の
commit の親の版に戻した形、後者は `head_commit` を `start_integration` の tick で読む形）では、2 件とも `the tick waited for …` の assert で落ちる。

## 29. phase-integration-offtick: 段の統合の開始・完了・修理と木の子の基点・commit の git を tick の外へ（2026-12-16）

task 01M9XWG8JX5A033Y8METYJ7ZCV（進捗 `agent-docs/progress/2026-12-16-phase-integration-offtick.md`）。task 01M9TKRZ7966 の進捗の「提案」1 のうち
段の統合（CoS が分けた (g)）を扱う。§20 の進捗の表の #5b・#5c・#7b を今の main で確かめ直した表（位置・移した理由）は進捗に置く。

実装前 brief:
1. 原因: 段の統合の開始（`start_integration` の Task の worktree の `ensure_blocking`）、修理（`schedule_merge_repair` の `diff_stat`）、完了
   （`finish_phase_integration` の WU と取り込んだ子の worktree の `remove_wu_worktree`、停止点の段の途中報告の `phase_diff_stat`）と、木の子の
   生成（`child_base_commit` の `ensure_blocking`・`rev_parse`・`dependency_base`）・子の done の写し（`worktree_heads` と `commit_child_branch`）が
   登録 repo の git を tick の thread で同期に走らせる。`integration.rs` の git は上限の無い `Command::output()` だった。NFS で返らなければ tick が
   返らない（D1 違反）。
2. owner: 統合の判断（衝突・照合・検査・完了の書き込み）は `Dispatcher::on_integration_finished` 以下（変えない）。統合の git の実行は統合の
   非同期 task（`start_integration` が spawn する `IntegrationEntry`。既に merge と検査を走らせる）。片付けの git は `HostMaintenance` の片付けの
   worker（§17）。木の子の判断は `Dispatcher::reconcile_tree_units`（変えない）、その git は新しい module `crate::tree_child_git`（`dispatcher` を使わない。
   `dispatcher` → ここ の一方向）。
3. 再利用: 統合の非同期 task の blocking の thread（§28 付記 phase-health と同じく、git をその thread に寄せる）、§17 の片付けの worker の待ちの列、
   §23 の `OffTickAnswers`（鍵ごとの worker・答え・捨てる時刻）、§24 の `git_wait_here`、`integration` の関数（中身は変えない）、§19 の上限つきの起動
   `task_ops::changes::git_with_env`、試験の `GitGate`（印の file に引数を残すようにした）。
4. 選択肢:
   - **採用（開始・修理・途中報告）**: 用意の git と差分の要約を、統合の非同期 task の blocking の thread で merge の前後に走らせる。用意の失敗は
     今までと同じ文の `Err` になり、完了の tick の `on_integration_finished` が今までと同じ判断（`integration_gives_up`）をする。統合 WU は今までも
     用意の前に `running` にしていた（`try_start_work_unit_integration` が先）ので、WU と task の状態の並びは変わらない。差分の要約は
     `IntegrationRun` の欄（`conflict_diff_stat`・`phase_diff_stat`）で完了の tick に渡す。
   - 開始を「用意を待つ」「始める」の 2 段に分け、用意の答えを `OffTickAnswers` に持つ（§20 の進捗が想定した形）: 用意の失敗で統合 WU を
     `running` にしない形になり、今の結果（`running` の後の `integration_gives_up`）が変わる。統合の非同期 task は既に `in_flight`・再起動の照合
     （D1.7）・取り消しの扱いを持つので、それに載せる方が新しい状態が要らない。採らない。
   - **採用（完了の片付け）**: 統合の完了を書いた後の worktree の削除を §17 の片付けの worker の待ちの列に積む（次の片付けの段で起こす）。
   - 片付けも統合の非同期 task で完了の前に走らせる: 完了を書けなかった（Task の遷移が通らない）ときにも消えてしまい、「完了を書いた後の副作用」
     の順が変わる。採らない。
   - **採用（木の子）**: 子の基点と子の commit を `OffTickAnswers` の仕事（`ChildBaseJob`・`ChildCommitJob`、鍵は unit の id）にし、答えが無ければ
     その unit を見送る。
5. 新しい状態・分岐・fallback・port: process 内の `TreeChildGit`（`ExecutionCoordination` の下位 owner `ProcessTable` の欄 `tree_child_git`。
   基点と commit の `OffTickAnswers`。仕事の組み立てと答えの扱いも `crate::tree_child_git` に置き、dispatcher には入口だけを残した）、片付けの仕事 `WorkspaceCleanupJob::RemoveIntegrated`、`IntegrationRun` の 2 欄。DB・schema・event は足していない。
   fallback・port は無し。`integration.rs` の git を上限つきの起動（上限 `GIT_WRITE_TIMEOUT`、上限に達したら `Err`）にした。
6. 撤去: `start_integration` の tick の `ensure_blocking`、`schedule_merge_repair` の `diff_stat` の呼び出し、`Dispatcher::phase_diff_stat`（上限の無い
   `Command::new("git")`）、`finish_phase_integration` と `remove_integrated_child_worktrees` の tick の `remove_wu_worktree`（関数は
   `integrated_child_worktrees` に替えた）、`child_base_commit`・`commit_child_branch` の tick の git（git は `tree_child_git` の仕事へ移した。写しは
   残さない）、`tree_units.rs` の tick の `worktree_heads`、`integration.rs` の上限の無い `Command::output()`。
7. 不変条件と試験: 下の「試験」。

決定:
- **統合の開始の用意と差分の要約は、統合の非同期 task が走らせる。** 開始の tick は git を起こさない。`IntegrationRun.conflict_diff_stat` は衝突の
  ときだけ（`diff --stat HEAD...<衝突したブランチ>`。衝突の後の `merge --abort` で HEAD は衝突の前の merge のまま、今までの tick の読みと同じ）、
  `phase_diff_stat` は merge が通ったときだけ（基点は計画で最初の WU の `base_commit`。今までと同じ規則の `phase_report_base`）読む。途中報告は
  停止点の段でだけ使うが、どの段でも読む（停止点かどうかは完了の tick で events から決めるので、開始で同じ判定を二重に持たない）。
- **完了の片付けは §17 の worker に積む。** 消す前に worker が store を読み、同じ key の終端でない WU（replan が同じ key で作り直した WU など。
  同じ path を使う）があれば WU の worktree を残す（store を読めなければ残す）。同じ key の WU が done・superseded・cancelled だけなら消す（replan で
  外れた WU の worktree も、段の branch を持つ WU を status を見ずに消していた今までと同じく消える）。木の子の worktree は子ごとの path なので確かめない。
- **木の子の答えの鮮度。** `ChildBaseJob` は unit の計画の id と、統合 WU の `(id, 状態, 統合の HEAD)` の列を持つ。計画の差し替えと、親の
  ブランチを進める段の統合の記録で仕事が変わり、答えを捨てて読み直す（古い基点で子を作らない）。`ChildCommitJob` は子の `updated_at` を持ち、
  reopen の後にまた done になった子は commit をやり直す。答えを使うのは今までと同じ書き込み（`tree_child_create`・`write_child_mirror`。どちらも
  transaction の中で行を確かめる）だけで、取り消した task・子を作らない unit の答えは使われずに 600 s で捨てる。
- **`in_flight` に数えるもの。** 統合の非同期 task は今までどおり数える（draining の instance は統合の終わりを待つ。用意の git が増えたが、
  上限は `GIT_WRITE_TIMEOUT` ＋ `KILL_GRACE`）。木の子の worker と片付けの worker は数えない（§17・§20 と同じ）。
- **`integration.rs` の git の上限。** merge・commit・rev-parse を含む全ての git が 300 s の上限で打ち切られ、打ち切りは `Err`（merge の打ち切りを
  衝突と読まない）。merge の打ち切りは統合の `Err` として `integration_gives_up`（人に聞く）になる。

**結果を待つ間の状態の見せ方:**
- 統合: 統合 WU は今までどおり開始の tick で `running`、task は `running`。用意・merge・検査が終わるまで完了の tick は来ない。GUI は今までの
  「統合中」と同じ。
- 木の子: 基点を待つ unit は `ready` のまま子を作らず、done の子の写しを待つ unit は `running` のまま（子は done）。入口は `started off the tick`
  （debug）、worker が走っている間は `off-tick git still running`（`what = tree child base`・`tree child commit`。600 s 未満は debug、以上は warn）を出す。
  `TickReport::offtick_pending` に含めた（dagbench の drive が静止と数えない）。`TaskWait` は足していない（§20 と同じ）。
- 片付け: 統合の後の worktree は git が返るまで残る（`workspace cleanup still running` は §17 のまま）。

**daemon の再起動（handoff を含む）のときの扱い:**
- 統合: 開始の用意・merge・検査は今までどおり統合の非同期 task の中だけにある。merge の commit の後・完了の記録の前に process が終わると、
  次の daemon の照合（D1.7）が `running` の統合 WU を pending に戻し、統合をやり直す。`integrate` は既に入った branch を飛ばす
  （`merge-base --is-ancestor`）ので二重に merge せず、入った commit は Task のブランチに残る。用意は既にある worktree を使い回す。
- 木の子: 答えは process の中だけで、DB には何も書いていない。基点の読みは読むだけなので、次の daemon が読み直す。子の commit の後・写しの
  記録の前に process が終わると、次の daemon の入口は commit をやり直すが、残った変更は既に commit 済みなので `commit_all` は commit を作らず
  今の HEAD（前の daemon の commit）を返し、写しがそれを `head_commit` に書く（二重の commit にならず、成果も失わない）。写しが止められた
  ときの `uncommit_since` は、この場合は前の daemon の commit を基点に読むので取り消さない（今までの code で commit と写しの間に process が
  終わったときと同じ）。
- 片付け: 待ちの列と worker は process の中だけ（§17 と同じ）。完了を書いた後・片付けの前に process が終わると、統合の済んだ WU と子の
  worktree は残る（ブランチは残る）。task の状態・events は変わらない。人が `git worktree remove` するまで残る。
- live handoff では、旧い daemon の worker の git が process の後も残りうる（上限の後に切り離される。§16）。新しい daemon の同じ仕事と重なれば
  git の錠で片方が失敗し、子の基点は unit の `failed`（今までの「git が失敗した」と同じ）、commit は warn の後に今の HEAD、統合は `Err` に
  なる。

試験（`crates/task-dispatch/src/dispatcher/tests/tick_git_stall_phase_integration.rs`。どれも止まった git の印で待ち、実時間の sleep に頼らない）:
- `tick_git_stall_phase_integration_tree_git_runs_off_the_tick`: 段階 s1 = 葉 a、s2 = 葉 b ＋ 子 c の木で、統合の開始の `worktree add`（試験用の
  hook で親の worktree を消して用意させる）、子の基点の `rev-parse refs/heads/celeris/<root>`、done の子の commit の仕事の最初の git、統合の後の
  `worktree remove` を止める。各 tick は返り、止まった git は止まったまま 1 回 tick が返った後に通す。終わった後の結果は止めない場合と同じ
  （子の基点 = s1 の統合の HEAD、s2 の merged = b・c、子の commit は 1 つ、統合 WU の HEAD = 親のブランチ、worktree は消える）。
- `tick_git_stall_phase_integration_merge_repair_diff_stat_runs_off_the_tick`: 衝突した統合の `diff --stat HEAD...<branch>` を止め、tick が返り、
  修理の WU の objective に差分の要約が入り、統合が最後まで進むことを確かめる。
- `tick_git_stall_phase_integration_cancel_while_child_base_waits_creates_no_child`: 子の基点の git を待つ間に親を取り消すと、git が返った後の
  tick も子を作らない。
- `tick_git_stall_phase_integration_child_base_answer_is_dropped_when_the_parent_advances`: 答えが揃った後・使う前に親のブランチが進んで統合の
  HEAD が記録されたら、答えを捨てて新しい HEAD を読む。計画の id が変わっても読み直す。
- `tick_git_stall_phase_integration_child_commit_survives_a_lost_answer`: commit の後に答えが失われても（daemon の入れ替え）、次の読みは commit を
  作らず同じ HEAD を返す。
- 直す前の形（開始の `ensure_blocking` と `schedule_merge_repair` の `diff_stat` を tick に戻し、子の基点・commit の入口を `wait_here = true` に
  した形）では、前の 3 件が `the tick waited for a blocked git` の assert で落ちる。基点だけ・commit だけを戻した形でも 1 件目が落ちる。
- 既存の木・統合の試験（`tree_branches.rs`・`work_units.rs` など）は判定を変えていない（既定の `git_off_tick = false` で入口が worker の終わりを
  その場で待つ）。

## 30. wu-finish-offtick: WU の完了処理の commit・取り消し・検査の前の基点・write-set の git を tick の外へ（2026-12-17）

task 01M9XWG8KAMGRJYKKA1124WN9A（進捗 `agent-docs/progress/2026-12-17-wu-finish-offtick.md`）。task 01M9TKRZ7966 の進捗の「提案」1 のうち
WU の完了処理（CoS が分けた (h)。§20 の進捗の表の #6b・#7c・#9b）を扱う。今の main の位置と移した理由の表は進捗に置く。高 risk の path class
`worker-finish`（`dispatcher/worker_finish.rs`）を変える。`events`（`task-core/src/model/events.rs`）は変えていない（event を足さない）。

### 実装前 brief

1. 原因: WU の run の完了処理（tick の段 `drain_completions` の `finish_worker_result_with`）は、done の WU の作業ツリーの commit
   （`commit_work_unit` → `integration::commit_all`: `rev-parse`・`add -A`・`diff --cached`・`commit`）、止めたときの取り消し
   （`integration::uncommit`: `rev-parse`・`reset --mixed`）、run と WU の write-set（`record_run_write_sets` → `changes::committed_write_set`:
   `rev-parse`・`diff`・`status`）を tick の thread で走らせ、WU の検査の起動（`spawn_work_unit_checks`）は範囲の基点（`wu_prepare::scope_env`、
   上限なしの `rev-parse` ×3）を tick で読んでいた。子の done の写しを止めたときの取り消し（`tree_units.rs` の `uncommit_since`）も同じ。
   NFS で返らなければ tick が返らない（D1 違反）。
2. owner: 判定と書き込み（`finish_worker_result_with`・`write_run_end`・`write_child_mirror`）は変えない。commit の待ちは §22・§27 の
   `repair_finish::RepairFinishRuns`（run ごとの worker・答え・送り直し。`holds_run`・`holds_task`・`in_flight`・`pending`）に段
   `Stage::Commit` として載せる。git を走らせる部分は新しい module `crate::wu_finish_git`（`dispatcher` を使わない。`dispatcher` → ここ の
   一方向）。記録の後の worker は `ProcessTable` の欄 `wu_finish_git`（`AfterRecordRuns`）。write-set の記録の組み立て（`write_set_record.rs`）は
   `wu_finish_git/write_set.rs` へ移した（store には触らない。書き込みは worker）。
3. 再利用: §27 の「待つ前の確定の段は何も書かず worker を起こし、答えの後に同じ run の終わり（`FinishedRun`）を送り直す」形と送り直しの
   確定（`Completion::RepairRollback` を `Completion::Resume` に改名して共有。lease と `WorkUnitRow::running` を確かめ、外れていれば古い結果として
   捨てる）、§29 の「commit の前の HEAD を控え、記録が done を書かなければ 1 つ進んだ HEAD だけを戻す」`integration::uncommit_since`、§24 の
   `git_wait_here`、上限つきの `integration` の git（§29）、検査の非同期 task（§29 の統合の blocking の thread と同じ扱い）。
4. 選択肢:
   - **採用（commit）**: 確定の段は WU の done が決まった所（`settled.decision` が `completed`）で commit の答えを探し、無ければ何も書かずに
     commit の worker を起こして返る（`commit_later`）。worker は答えを置いた後に同じ run の終わりを送り直し、送り直しの確定が答えを使う。
   - commit を run の終わりの入口（`on_worker_finished`）で先に走らせる: done にならない run（決定の止め・auto-leaf など）にも commit を作り、
     後で取り消すことになり、git の操作と index が今と変わる。採らない。
   - 待ちを DB に置く（§27 の印）: commit の前は DB に何も書いていないので、入れ替えの後は孤児の回収が `result.json` から同じ確定をやり直せる。
     失うのは commit の前の HEAD だけで、これは task dir の控え（下）で足りる。event も migration も足さない。
   - **採用（取り消し・write-set）**: run の終わりの書き込みの後に 1 本の worker（`AfterRecordJob`）が、止めた commit の取り消し → write-set の
     読みと書き込み → 控えの削除の順に行う（今までの tick と同じ順。止めた run の write-set は取り消しの後の作業ツリーを読む）。
   - **採用（検査の前の基点）**: `scope_env` の読みを検査の非同期 task の `spawn_blocking` に移す（`wu_prepare::check_scope_env`）。検査の entry
     は今までどおり tick で立つので、run は手元にある。`wu_prepare/scope.rs` の git（読みと §20 の作る側の両方）は上限つきの起動
     （`task_ops::changes::git_with_env`、上限 `GIT_WRITE_TIMEOUT`。§29 の `integration` と同じ）に替える（attempt 2。下の「設計 review の結果」）。
5. 新しい状態・分岐・fallback・port: `repair_finish::Stage::Commit` と答え `FinishFacts::Commit`（commit の答えと、待つ前に取り出した repair の
   読みの答え）、`Completion::Resume`（改名）、`wu_finish_git::{CommitJob, CommitAnswer, AfterRecordJob, AfterRecordRuns, record_path}`、
   `ProcessTable::wu_finish_git`、commit の前の HEAD の控え `<task_dir>/.wu-commit-<run_id>.json` と `AfterRecordJob.keep`（commit を採った run か）、
   `WorkUnitCheckRun.results` と
   `Completion::WorkUnitChecks.check_results` の `io::Result`（基点の読みの失敗を運ぶ）。DB・schema・event・config・切替の flag は無し。
6. 撤去: `Dispatcher::commit_work_unit`、`Dispatcher::record_run_write_sets`、`dispatcher/write_set_record.rs`（`wu_finish_git/write_set.rs` へ移した。
   写しは残さない）、確定の段の `integration::uncommit` の呼び出し、`tree_units.rs` の tick の `uncommit_since`、`spawn_work_unit_checks` の
   tick の `scope_env`、`Completion::RepairRollback` と `finish_after_rollback` の名前。（attempt 2）`wu_prepare/scope.rs` の上限なしの
   `Command::new("git")`（上限つきの起動に替えた。写しは残さない）。
7. 不変条件と試験: 下の「試験」。

### 決定

- **commit を待つ間。** WU は `running`、task も今の状態のまま。`WorkerFinished`・WU の遷移・`WorkUnitCommitted`・`head_commit`・write-set の行・
  memory の追記・quota の精算は書かない。lease は延ばさない。run は `repair_finish` の表の段 `Commit` の flight として手元にあり（`holds_run`・
  `holds_task`・`in_flight` に数える）、孤児の回収・lease の照合・手渡しの検査の引き継ぎはこの run を `result.json` から確定し直さない。
  draining の daemon は答えの確定を待って exit する。log は `work unit done; committing its worktree off the tick before recording it`（info）と
  §22 の `integration repair finish read still running`（`kind = work-unit-commit`）。
- **送り直しの確定。** `finish_resumed`（§27 の `finish_after_rollback` を改名して共有）が lease と WU を確かめ、合えば待つ前と同じ入力で
  `finish_worker_result_with` を呼ぶ。判定は今までと同じ規則でやり直す（待つ間に来た決定は `write_run_end` の transaction の中の止めの判定が
  拾う）。repair の WU の読みの答え（§22）は commit の flight が運び、送り直しの確定の `take` に返す。送り直しの確定が done にしなかった run
  （判定が変わった）の commit の答えは、記録の後の worker が取り消す。
- **commit の前の HEAD の控え。** commit の worker は作業ツリーごとの HEAD を `<task_dir>/.wu-commit-<run_id>.json`（rename で置く。task dir は
  作業ツリーの外のローカルの disk）に控えてから commit し、控えが既にあればその HEAD を基点にする（控え直さない）。控えは「この run の commit を
  作ったかもしれず、run の終わりの扱いがまだ決まっていない」印で、run の終わりを記録した後と、古い結果として捨てた後のどちらでも、記録の後の
  worker が消す（`after_record` と `undo_commits` の両方が控えを渡す。attempt 2）。commit を採らない run の取り消しの基点は、控えがあれば控えの
  基点、無ければ答えの基点（`before`。控えを置けなかったとき）。
- **記録の後の worker。** `AfterRecordJob` は (1) 取り消し（`uncommit_since`。commit を採った run〈`keep`。WU を done と記録した〉は何も戻さず、
  止めた run・done にしなかった run・古い結果として捨てた run は控えの基点〈無ければ答えの基点〉まで、写しを止めた子は子の基点まで戻す）、
  (2) write-set の読みと store への書き込み（今までと同じ組み立て・同じ warn）、(3) 控えの削除を順に行う。worker は
  `in_flight` に数え（走っている間だけ）、draining の daemon は待つ。`TickReport::offtick_pending` に含めた（dagbench の drive）。
- **検査の前の基点。** 読みの失敗は今までと同じく完了処理の失敗（`record_finalisation_failure`）にする（検査の完了の入口が lease の照合の後に
  `Err` を返す）。git は上限つきの起動で、上限に達した git も `Err`（「snapshot が無い」と読まない。範囲の check を弱めない）。上限が無いと、
  返らない git は検査の task を `in_flight` に残し、draining の daemon は `[handoff] drain_timeout_secs` まで待つ（§20 の作る側と同じ扱い
  だった）。上限 `GIT_WRITE_TIMEOUT`（300 s）で検査の task は終わり、drain も待ち切れる。基点の untracked の一覧
  （`CELERIS_WU_BASE_UNTRACKED`）は、起動の `core.quotePath=false` を `-c core.quotePath=true` で打ち消し、今までと同じ引用の形で書く。

**結果を待つ間の状態の見せ方:**
- commit: 上の「commit を待つ間」。GUI と API では WU・task とも `running`（run の process は終わっている）。確定は commit を始めてから
  少なくとも 1 tick 遅れる。
- 取り消し・write-set: run の終わりは今までどおり記録され、WU は遷移する。取り消しが返るまで WU のブランチには止めた run の commit が残り、
  write-set の行は git が返った後に書かれる（読み手は routing の特徴量と画面だけで、確定の判断に使わない）。log は
  `work unit after-record git still running`（600 s 未満は debug、以上は warn）。
- 検査の前の基点: 検査の entry が立ち、検査は基点が揃ってから始まる（`WorkUnitCheckStarted` はその後）。

**決定（`needs_decisions`・他の unit の決定の止め）と取り消しの順:** 止めの判定は今までどおり run の終わりの書き込みの transaction の中の 1 回だけ
（`write_run_end`）。commit を待つ間に来た決定は、送り直しの確定の transaction が読み、止める形を書く（`head_commit`・`WorkUnitCommitted` は
書かない）。取り消しはその後の worker が行う。止めた後の作業ツリーは今までと同じ（HEAD は run の前、変更は未 commit）。

**daemon の再起動（handoff を含む）のときの扱い:**
- commit の前・途中に process が終わる: DB には何も書いていない。次の daemon の孤児の回収（`finalise_from_result_json` → `on_worker_finished`）が
  同じ確定をやり直し、commit の worker を起こし直す。控えがあれば前の daemon の HEAD を基点にする。
- commit の後・記録の前に process が終わる: 次の daemon の commit の worker は控えの基点を使い、`commit_all` は既に commit 済みの変更に commit を
  作らずに今の HEAD（前の daemon の commit）を返す。done なら記録はその commit を `head_commit`・`WorkUnitCommitted` に書き（成果を失わない、
  二重の commit にならない）、止めた・done にしなかったなら記録の後の worker が控えの基点まで戻す（取り消すはずの commit を採らない）。どちらも
  控えは消える。
- 入れ替えの間に task が取り消された run: 孤児の回収（`finalise_from_result_json`）は running の task の run だけを確定し直すので、この run は
  確定し直されず、前の daemon の commit と控えが WU のブランチと task dir に残る（`WorkUnitCommitted`・`head_commit` には書かれない）。task を
  開き直して WU が走り直すと、run は同じ変更を含む HEAD から始まる（未 commit の変更が残るときと同じ中身）。未解決事項として進捗に書いた。
- 記録の後・取り消しの前に process が終わる: live handoff の draining の daemon は記録の後の worker を `in_flight` で待つので失わない。SIGKILL・
  停電では取り消しと write-set の行は失われ、止めた WU のブランチに commit が残る（今までの code で記録と取り消しの間に process が終わったとき
  と同じ。WU は `blocked(decision)` で `head_commit` を書いていない。答えの後の run は同じ変更を含む HEAD から始まる）。控えは残る（その run は
  確定し直されないので消えない。次の run は別の run id の控えを使うので読まれない。task dir と一緒に消える）。
- live handoff では、旧い daemon の worker の git が process の後も残りうる（§16 の上限の後に切り離される）。新しい daemon の同じ commit と
  重なれば git の錠で片方が失敗し、commit は warn の後に今の HEAD（§29 の子の commit と同じ）になる。

### 試験（どれも止まった git の印で待ち、実時間の sleep に成否を頼らない）

- `tick_git_stall_wu_finish_commit_and_write_set_run_off_the_tick`（`dispatcher/tests/tick_git_stall_wu_finish.rs`）: `add -A` を止めた間の tick は返り、
  WU は `running`、`WorkUnitCommitted` は無く、run は手元にある。gate を開けた後の確定が今までと同じ `WorkUnitCommitted`・`head_commit` で WU を
  done にし、write-set の `diff` を止めた間も tick は返り、git が返った後に a.txt・`complete` の行が残る。
- `tick_git_stall_wu_finish_commit_survives_a_replacement_before_the_record`: commit の答えの後・送り直しの確定の前に dispatcher を入れ替え、次の
  daemon の孤児の回収が前の daemon の commit を 1 回だけ記録する（daemon の commit は 1 つ、控えは記録の後に消える）。
- `tick_git_stall_wu_finish_cancel_during_the_commit_wait_keeps_no_commit`: commit を待つ間に task を取り消すと、送り直しの確定は古い結果として
  捨て、記録の後の worker（`reset --mixed` を止めた間も tick は返る）が commit を取り消す。変更は作業ツリーに未 commit で残る。
- `tick_git_stall_wu_finish_check_base_read_runs_off_the_tick`: 検査の前の範囲の基点の読みを止めた間も tick は返り、検査は始まらず、git が返った後に
  検査が走って task が done になる。
- `tree_decisions/needed_before_hold_settle_race.rs` の `needed_before_hold_off_tick_commit_is_undone_after_a_decision_during_the_wait`: commit を待つ間に
  x を指す決定が来ると、送り直しの確定は x を `blocked(decision)` にして `WorkUnitCommitted` を書かず、記録の後の worker が commit を取り消す。
  答えた後は x が done になり、replay が一致する。
- （attempt 2）`tick_git_stall_wu_finish_hold_after_a_replacement_undoes_the_earlier_commit`: commit の答えの後に dispatcher を入れ替え、その間に a を
  指す決定を commit する。次の daemon の孤児の回収の確定は a を `blocked(decision)` にし、記録の後の worker が前の daemon の commit を取り消す
  （HEAD は run の前、変更は未 commit、daemon の commit は 0、`WorkUnitCommitted` は無い、控えは消える）。答えると a は done になり、commit は 1 つ。
  3 件目には「古い結果として捨てた run の控えも消える」を足した。
- （attempt 2）unit 試験 `wu_finish_git::tests::after_record_undoes_to_the_record_unless_kept_and_removes_it`（採らない run は答えの基点が控えより
  新しくても控えの基点まで戻し、採った run は戻さず、どちらも控えを消す）と `wu_prepare::scope::tests::wu_base_untracked_list_keeps_quoted_paths`
  （上限つきの起動でも untracked の一覧は引用の形）。
- 直す前の形（commit と記録の後の git をその場で走らせる変異: `commit_step` の待ちを無くし、記録の後の worker を `wait_here = true` に固定）では、
  1 件目・2 件目・3 件目・5 件目が落ちる（1・3・5 件目は「tick は git を待たない」の assert。2 件目も落ちることは attempt 1 の review が確かめた）。
  記録の後の git だけをその場で走らせる形では 1・3・5 件目が落ちる。検査の前の基点は直す前の code が tick で読んでいたので、4 件目が同じ assert で
  落ちる。attempt 2 の 3 つの変異は進捗の「試験の結果」に書いた（控えを読まない → 入れ替えの後の止めの試験、`undo_commits` に控えを渡さない →
  3 件目、控えの基点を使わない → unit 試験が落ちる）。
- 既存の試験（`write_set_record.rs`・`work_units.rs`・`needed_before_hold_settle_race.rs`・`target_sync.rs`・§22〜§29 の tick の試験）は判定を変えていない
  （既定の `git_off_tick = false` で commit と記録の後の worker をその場で走らせる）。§22 の `limits.rs` の 1 件は、記録の後の worker を `in_flight` に
  数えるので、終わりを待ってから `in_flight == 0` を確かめる形にした。

### 設計 review の結果と反映（attempt 2）

高 risk の path class `worker-finish` を変えるので、この節の設計は既定の規則の設計 review を受けた。direct route の task なので計画の段の
review は無く、attempt 1 の final review（reviewer run 01MA0T97H6QP2GQEQYYHFYBNQT。受け入れ条件 4・5・6 が不合格）を設計 review とし、指摘を
次のとおり反映した。

| 指摘 | 反映 |
|---|---|
| 入れ替えの後に run を止める・捨てる場面で、取り消すはずの commit を採らないことを示す試験が無い（控えの読みを外す変異でも全部通る） | 試験 `tick_git_stall_wu_finish_hold_after_a_replacement_undoes_the_earlier_commit` を足した。控えを読まない変異で落ちる |
| 控えの記述が実装と違う: `undo_commits` は控えを渡さず、送り直しで done でなくなった run と古い結果として捨てた run の控えが消えない | 実装を記述に合わせた: `undo_commits` も控えを受け取り、記録の後の worker が消す。採らない run は控えの基点を取り消しの基点にする（`AfterRecordJob.keep`） |
| 設計 review の結果が §30 に無い | この節 |
| 検査の前の基点の `scope_env` が上限なしの `Command::new("git")` のままで、「git は上限つきの起動を使う」と合わない。理由も書かれていない | `wu_prepare/scope.rs` の git を上限つきの起動に替えた（上の「決定」の「検査の前の基点」） |
| §30 の変異の記述の誤差（(a) で 2 件目も落ちる） | 「試験」の記述を直した |

review で問題とされず、そのまま残した決定: 待ちを DB に置かず task dir の控えで足りるとしたこと（event・migration を足さない）、commit を
`repair_finish` の段 `Commit` に載せて送り直すこと、取り消し・write-set を記録の後の 1 本の worker で今までと同じ順に行うこと、検査の前の
基点を検査の非同期 task の blocking の thread で読むこと、止めの判定を `write_run_end` の transaction の中の 1 回だけに保つこと。

## 31. cluster-liveness-offtick: cluster の生存確認を tick の外の worker へ、chat gc の書き込みロックを短く（2026-12-17）

task 01MA10ES0XR2W8V0X16TRZ5X3A（進捗 `agent-docs/progress/2026-12-17-cluster-liveness-chat-gc-lock.md`）。人の決定（2026-12-17T03:20:51Z、
取り次ぎ 01MA108N6SBSQV4ZSXSNZ2WSNC、選択 (a)）による。§30 の番号は走行中の task (h)（01M9XWG8KAMG）の branch が使うので、この節は 31 とした。

実装前 brief:
1. 原因: (1) 12-17 03:11:36Z の tick（30184 ms）の段 `cluster`（14191 ms）と 02:11:28Z の tick（21142 ms、`cluster` 20408 ms）は、tick の
   thread が `refresh_cluster_liveness` の中で `ssh -O check`（`task_worker::control_master_alive_blocking`、上限なし）をクラスタごとに同期で
   待ったもの。master が固まると check は返らない。(2) 同じ tick の段 `approvals_and_credential_waits`（15109 ms）の `database is locked` は、
   0.8 s 後に終わった chat gc の `chat_events_retention` が BEGIN IMMEDIATE の中で chat_events を 2 回全走査（候補の SELECT と DELETE）する間、
   書き込みロックを持ち続けたもの。chat_events の index は `(thread_id,id)` だけ。試験用 DB（100 万行・640 MB）で 2251 ms、300 万行で 7267 ms
   ロックを持った（page cache が温まった状態。本番はこれより遅くなりうる）。
2. owner: 生存確認の判断と記録は `ClusterRuntime::refresh_cluster_liveness`（`cluster_runtime.rs`）。確認の実行は新しい仕事
   `LivenessCheck`（同じ file。§23 の `OffTickAnswers` の仕事）。retention は新しい module `task_core::chat_retention`（`chat` を一方向に使う）。
3. 再利用: §23 の `OffTickAnswers`（鍵ごとの worker・答え・捨てる時刻。鍵はクラスタ id。`holds` を足した）、§24 の切替
   `TestHooks::git_off_tick`（`git_wait_here`）、`read_tx`（読みの接続の transaction）・`writer`・`immediate`、既存の記録の経路
   `set_cluster_connected`。
4. 選択肢（chat gc）:
   - **採用**: 候補（id）を読みの transaction で集め（WAL なので書き込みロックを持たない）、id の昇順に 1 回の書き込み transaction で
     `CHAT_EVENTS_RETENTION_BATCH`（500）行まで消す。各行は書き込みの transaction の中で条件を確かめ直し（run は主キーで引く）、thread ごとの
     watermark を `max(前の値, その batch で消した最大の id)` に上げる。batch の間は 100 ms 空ける（SQLite の busy handler の 1 回の眠りは最長
     100 ms なので、待っている書き手が必ず 1 回は試せる）。途中の commit ごとに「消した行は watermark 以下」が成り立ち、最後の結果（消す行・
     残す行・watermark）は直す前と同じ（試験で直す前の SQL と比べる）。
   - index（`chat_events(run_id,type)`）を足す migration: 候補の読みは run の数に比例して速くなるが、(a) `SCHEMA_VERSION` が上がり、昇格の後の
     rollback が `--restore-db` なしでは拒否される（`docs/ops/selfdeploy.md` §5）、(b) 昇格の時の migration が表全体（本番の行数は未確認）を読んで
     index を作る間、書き込みロックを持つ（直したい症状を昇格の時に起こす）。採らない。読みは今も表全体を走査するが、書き込みロックは持たない。
   - 1 回の transaction の行数の上限だけ（読みは書き込みの transaction の中のまま）: 各 batch が表を全走査し直すので、ロックの時間が batch の数
     倍になる。採らない。
5. 選択肢（cluster）:
   - **採用**: `ssh -O check` を `OffTickAnswers<String, LivenessCheck>`（`ClusterRuntime` の欄 `liveness_checks`）の worker で走らせる。tick は
     間隔（`CLUSTER_LIVENESS_INTERVAL` 5 s）ごとに確認を起こし、毎 tick 終わった確認の答えを拾って、今までと同じ本体（実通信 probe の結果の
     取り込み・`set_cluster_connected` の記録と遷移・cooldown の解除）に渡す。確認が走っているクラスタには新しい確認を起こさない。
   - `ssh -O check` に上限（timeout）を付けて tick の中に残す: 上限の間は tick が止まり、上限を越えた確認を「切れた」と読むかどうかの新しい
     判断が要る（totp のクラスタでは人への通知になる）。採らない。
   - daemon 全体の背景 task にする（chat gc と同じ形）: `cluster_connected` と記録の owner が `ClusterRuntime` から離れ、状態の正本が 2 つになる。
     採らない。
6. 新しい状態・分岐・fallback・port: `ClusterRuntime.liveness_checks`（process の中だけ）、`ClusterInputs` の `start_checks`（新しい仕事を受ける
   instance か）と `wait_here`、`LivenessCheck`。分岐は 2 つ: 生存確認の答えがまだ無いクラスタ（起動の直後）を、dispatch の admission は
   「まだ確かめていない」として待たせ（使えないという記録・cooldown・自動接続をしない）、tunnel の確認は見送る。retention の
   `ChatRetentionReport`（消した数・transaction の数・1 回に触った最大の行数・ロックの最長と合計）。DB・schema・event・config は足していない。
   fallback は無し。
7. 撤去: tick の `run_cluster_hooks_off_async(|| self.refresh_cluster_liveness())`（tick の中の同期の `ssh -O check`）、`Dispatcher::set_cluster_liveness_probe`
   （`ClusterRuntime::set_cluster_liveness_probe` と同じ入口の重複。呼び出し元は `Dispatcher::cluster()` から owner を呼ぶ）、`run_store.rs` の
   `chat_events_retention`（1 回の BEGIN IMMEDIATE で全てを選んで消す形）と `chat` の中の private な `PURGED_PREFIX`（`chat::store` の
   `CHAT_EVENTS_PURGED_PREFIX` に移した）、`chat gc pass` を何か消したときだけ出す条件。

決定:
- **cluster の確認は tick の外。** tick の段 `cluster` に `ssh -O check` の時間は入らない。確認が返らない間、そのクラスタの `connected` は前の答えの
  まま（一度も答えが無ければ `None`）で、tick は返る。答えが返った後の最初の tick が、今までと同じ記録（`cluster_connection_log` の
  `connected`/`lost` と `method`・`cause`）・遷移・報告を作る。確認を起こしてから記録までに少なくとも 1 tick の遅れが入る。
- **答えの無いクラスタ。** daemon の起動の直後、最初の答えが届くまで（普段は次の tick）、そのクラスタを使う remote task は「ssh ControlMaster
  connection not checked yet」で待つ（cooldown・`ClusterUnavailable` の報告・自動接続は起こさない）。次の tick で進みうるので、クラスタの待ち
  （`is_idle` が idle に数える `TaskWait::Cluster`）にはしない（`--until-idle` は最初の答えまで tick を続ける。e2e の
  `missing_control_master_records_cluster_unavailable_and_does_not_block_idle` が守る）。tunnel の確認は答えの
  あるクラスタだけを見る（答えの無いクラスタを「切れた」と読んで鍵認証の再接続や「ログインが要る」を起こさない）。スナップショットの `connected`
  はその間 `false` と表示される（今までの `unwrap_or(false)` のまま）。
- **in_flight に数えない。** 生存確認は読むだけで記録は答えを拾う tick が書くので、draining の instance は確認の終わりを待たない（返らない確認で
  handoff を止めない）。`offtick_pending` にも数えない（dagbench の drive の静止の判定に周期の確認を入れない）。
- **draining の instance。** 新しい確認を起こさない（`start_checks` が偽）。走っていた確認の答えは draining の tick が拾い、今までと同じ記録を書く。

**daemon の再起動（handoff を含む）のときの扱い:**
- 確認の worker と答えは process の中だけにある。live handoff では、旧い daemon が draining になった後は旧い daemon は確認を起こさず、新しい active
  だけが起こす（2 つの daemon が周期の確認を並べて走らせない）。旧い daemon で走っていた確認が draining の間に返れば、旧い daemon が記録する
  （その観測を失わない）。新しい daemon の状態は答えが無い（`None`）から始まるので、旧い daemon が記録した切断を新しい daemon がもう一度
  記録することは無い（`was` が偽のまま偽）。
- 旧い daemon が確認の返る前に終わったときは答えが process とともに消えるが、DB には何も書いていない。新しい daemon の最初の tick が自分の確認を
  起こす（今までの再起動と同じく、状態は新しい daemon の確認から作り直す）。旧い daemon の返らない `ssh -O check` は旧い unit の control group と
  ともに止められる。新しい daemon の最初の確認は旧い daemon の残りの確認と時間が重なりうるが、`ssh -O check` は読むだけで、記録は各 daemon の
  自分の状態の遷移だけなので重ならない。
- 見つけた既存の挙動（変えていない）: 新しい daemon は最初の確認で「接続」（`method = borrowed`）を必ず 1 件記録する（状態が空から始まるため）。

**chat gc のロックの扱い:**
- 書き込みロックを持つのは batch（最大 500 行の主キーでの削除と watermark の更新）の間だけ。試験用 DB で 100 万行のとき 111 ms、300 万行のとき
  40 ms（100 行を消す pass。直す前は 2251 ms・7267 ms）。候補の読み（100 万行で約 0.9 s、300 万行で約 3 s）は書き込みロックを持たない。
- `chat gc pass` の log を pass ごとに出し、`duration_ms`（pass 全体）・`events_transactions`・`events_lock_max_ms` を足した。
- busy_timeout の既定値・本番 config は変えていない。

試験（`crates/task-dispatch/src/dispatcher/tests/tick_cluster_liveness_offtick.rs`、`crates/task-core/src/chat_retention_tests.rs`）:
- `cluster_liveness_check_that_does_not_return_keeps_the_tick_returning`: 止めた確認（`ProbeGate`）の間も tick が返り、間隔が過ぎても 2 本目を起こさない。
  返った後の記録・遷移・報告の数が、その場で待つ確認（直す前と同じ形）と同じ。
- `cluster_liveness_check_running_at_handoff_is_recorded_once_and_not_doubled`: 確認が走っている間に draining になった旧い instance は確認を起こさず、
  返った答えを記録し、新しい instance は確認を 1 本だけ起こして切断を 2 回記録しない。
- `remote_task_waits_without_cooldown_until_the_first_liveness_answer`: 答えの無いクラスタの remote task は cooldown・報告・自動接続なしで待つ。
- 3 件とも、確認をその場で待たせる変異（`ClusterInputs.wait_here` を常に真）で落ちる（保険の上限 60 s まで tick が返らない）。
- `chat_events_retention_caps_rows_per_write_transaction_with_the_old_result`・`chat_events_retention_small_batches_keep_removed_rows_under_the_watermark`:
  書き込み transaction の数と 1 回に触る行数が上限以下で、消す行・残す行・watermark が直す前の SQL（試験に写した）と同じ。直す前の code は
  1 回の transaction で全てを消し、transaction の数を返さない（試験は compile できない）。
- 既存の試験の前提を変えたもの: `cluster_tunnel.rs` の 2 件は tunnel の確認の前に「切れている」答えを置く（tick では直前の生存確認が置く）。
  `dispatch_admission/tests.rs` の接続の試験は「切れている」を `Some(Some(false))` で表し、答えの無い場合の待ちを足した。`crates/celeris/src/lib/tests.rs`
  の 3 件は答えが届く tick まで回す（本番と同じく後の tick が拾う）。

**設計 review の結果:** この節の設計は直行経路（planner なし）の task で決めたため、設計 review の run はまだ受けていない（final review の
設計の判定を待つ）。high-risk の path class では `budget`（`crates/task-dispatch/src/dispatch_admission.rs` の接続の判定の条件 1 か所）に触れた。
`budget-unknown-cost-stops` は、変えた分岐が費用の判定を通らない（クラスタの接続の判定で、待つ側に倒すだけ）ので保たれる。
