# 2026-12-15 継続セッションの行は run の起動時に書き、run を終えていない行は resume しない

状態: 採用（task 01M9W8GCN4PY4JAHVB6ENSGPQA）

関係: [ADR-0054](0054-stateful-sessions-and-streaming-chat.md) D1（ノードの継続セッション）と Phase 67b・113 の付記（resume 拒否の検出）、
[ADR 2026-12-13-tick-git-nfs-stall](2026-12-13-tick-git-nfs-stall.md) §18（review の起動の前の target 同期を tick の外へ）、
ADR-0007 D5 2.（決定的な条件が全て合格のときだけ reviewer を起こす）。

## 背景

2026-12-14 23:23Z〜12-15 01:04Z、task 01M9TKRZ53Q50CC1CQ03FV1N1Q の review で reviewer run 12 本がすべて起動直後に落ちた。stderr は
`No conversation found with session ID: …`、stdout の `result` は `subtype: error_during_execution`・`num_turns: 0`・
`startup_failure_reason: resume_target_not_found`。request.json の `context.session` は毎回 `resume: true` で、id はその直前に作られ一度も
使われていない `node_sessions` の行（node operations・kind lead・turns 0）だった。reviewer infra failure が 3 回続き、task は failed になった。

原因: `Dispatcher::pick_reviewer` が `resolve_node_session` を呼び、Fresh の決定でその場で `node_sessions` に行を作っていた。pick の後にも
reviewer を起こさない経路がある。

1. §18 の target 同期の読みが未完（`ReviewSyncRuns::readings` が `None`）で `spawn_review` が `Ok(false)` を返す。次の tick の入口が
   同じ review をやり直す。
2. 決定的な条件が 1 つでも落ちた review は reviewer を起こさない（`review_task`、ADR-0007 D5 2.）。
3. その他の見送り: 同期中の target の前進、delivery の base/head の不一致、同期の abort の失敗、reviewer の合格の再利用（ADR
   2026-10-27-review-resync-halt-visible-and-reviewer-reuse D2）。

次の pick では、`sessions::decide` がその行（turns 0）を Resume と決め、harness に無い会話を `--resume` で起こした。resume の拒否は
検出されていた（claude-code の adapter が `session_resume_failed` を報告し、`ReviewerSink` が行を retire する。incident の run の
usage も `session_resumed: false`）。しかし、やり直しの pick が新しい行を作り、§18 の同期をまた最初から始めて見送るので、次の pick が
その新しい行を resume する、を繰り返した。試験 `lead_session_unused_review_sync_deferral_does_not_resume_an_unused_session` は直す前の
code でこの形（reviewer run 4 本がすべて `resume = true`・毎回別の id）を再現する。

本番の DB（2026-12-15 に読みだけで確認）には、turns 0 のまま retire された lead の行が 556 件ある（2026-12 は operations の 41 件）。
そのうち何件が resume の失敗によるものかは未確認。12-13 23:35Z〜12-14 02:05Z の行は経路 2 か 3 で作られたと見るのが自然だが、未確認。

## 決定

### D1. Fresh の決定では行を書かず、run の process を起こす直前に書く

`resolve_node_session` は読みだけで `crate::sessions::NodeSessionChoice { handle, diff, open }` を返す。`open`
（`crate::sessions::SessionOpen`）が新規の行を持ち、`SessionOpen::apply` が同じ `(node_id, kind, project_id)` の現役の行を retire してから
その行を作る（作成・最終使用の時刻は apply の時刻）。

- reviewer run（部署の Lead、`SessionKind::Lead`）: `ReviewerRun.session` が `NodeSessionChoice` を持つ。final review と設計 review の
  reviewer が adapter を起こすのは `review::run_within_token_budget` だけなので、そこで token 予算が尽きていないことを確かめた後、
  adapter を起こす直前に apply する。apply の失敗は warn にして判定を続ける（行が無ければ次の reviewer run も新規になる）。上の経路
  1〜3 では reviewer を起こさないので行は残らない。
- CoS の対話 run（`SessionKind::Conversation`、`run_extras`）: `dispatch_one` は lease と `WorkerStarted` で run を確定した後に
  `run_extras` を呼び、その後に `return Ok(false)` の見送りは無い。そこで `NodeSessionChoice::opened` がその場で apply する（新規の行を
  書く時点は今までと同じ）。run を確定した後、adapter を起こす前に落ちる場合は D2 が扱う。

### D2. run を 1 回も終えていない行（turns 0）は resume しない

`sessions::decide` は、他の条件が resume 可能でも、現役の行の `turns` が 0 なら `Fresh(FreshReason::NeverUsed)` を返す（前セッションの
要約付きの新規）。`turns` は run の終わりに `node_session_touch` が進める（Lead は reviewer run の `WorkerFinished` があるときに結果を
問わず、Conversation は `worker_finish` で毎回）。

理由:

- D1 の後も、run を確定した後で adapter を起こす前に落ちる（CoS の対話 run の worker の用意の失敗・process の起動の失敗）と turns 0 の
  行が残る。その会話が harness に在るとは限らない。
- 本番に旧い版が残した turns 0 の現役の行を、失敗する run を 1 本使わずに置き換えられる（D4）。
- 同じ部署の 2 本の review が重なり、1 本目の reviewer run が終わる前に 2 本目が選ばれると、今までは 2 本目がまだ作られていないかも
  しれない 1 本目の会話を resume した。D2 では 2 本目は別の新規の session で起動する。

代わりに失うもの: run が終わる前に止まった（touch されない）session の文脈は次の run に続かない（要約は渡る）。

D1 だけでは D2 の 3 つの場合が残る。D2 だけでは、見送りのたびに（§18 の同期の間は毎 tick）新規の決定と行の retire・作成が起き、行が
増え続ける。両方を入れる。

### D3. resume の失敗は sink の retire で Fresh に戻す（`decide` の入力にしない）

resume の失敗を検出して Fresh に戻す仕組みは既にある。claude-code（Phase 113 で `error_during_execution` の結果も見る）・codex・acp の
adapter が `EventSink::session_resume_failed` を報告し、`ReviewerSink`・`StoreSink` がその場で現役の行を retire するので、次の決定は
`NoActive` で新規になる。ADR-0054 D1 と `resolve_node_session` の注釈が「明示検出は範囲外（未解決）」と書いていたのは Phase 67 の時点の
記述で、`decide` の `resume_failed` 引数は常に `false` で呼ばれていた。この引数と `FreshReason::ResumeFailed` を消す。

同じ review の試行の中で、resume の失敗を infra failure に数えずに新規の session ですぐやり直す仕組みは今回入れない。理由: D1・D2 の
後に残る resume の失敗は、harness 側の会話の消失（HOME の掃除・account の切替など）に限られる。retire によって次の reviewer の試行は
新規で起きるので、resume の失敗だけで `max_reviewer_retries` を使い切ることは無い（infra failure は 1 回で済む）。

### D4. 本番の `node_sessions` は書き換えない

昇格の後、turns 0 の現役の行は、D2 によって次の run が新規を決め、その run の起動時に D1 の apply が retire する。retire 済みの行は
履歴として残す（消さない）。2026-12-15 の読みでは、lead・conversation の現役の行は engineering（claude-code、turns 1）と research
（codex、turns 1）の 2 件だけで、turns 0 の現役の行は無い。

### D5. 範囲の外

同じ部署の Lead session を 2 本の reviewer run が同時に持つときの `node_session_touch`・`session_established` の宛先（key で現役の行に
書く）は今のまま。D2 で 2 本目は別の session で起動するが、1 本目の終わりの touch は現役の行（2 本目の行）に入る。

## 確かめ

- `dispatcher/tests/lead_session_unused.rs`: 実機の CLI と同じく自分が起動した会話だけを resume できる偽の `claude-code` で、
  (1) §18 の同期の見送りを挟む review、(2) 決定的な条件の不合格で reviewer を起こさなかった review の次の review、がどちらも新規の
  session（`resume = false`）で 1 本だけ起動し、見送った回は行を残さないこと、(3) turns 0 の現役の行を resume しないこと。(1)(2) は直す
  前の code で落ちる。
- `sessions/tests.rs` の `a_session_no_run_has_finished_on_is_fresh`（D2 の純粋な判断）。
