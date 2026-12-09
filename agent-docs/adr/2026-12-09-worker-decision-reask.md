---
tasks: [01M9CM3MEDB5TEFJG2PCTNE1HY]
---
# ADR 2026-12-09: 答えを待っている決定を worker の前置きに出し、同じ決定の出し直しは新しい決定にせず待ちにする

- 日付: 2026-12-09
- 状態: Accepted
- 関係: [ADR-0079](0079-recursive-task-decomposition.md) D7・§7 R3a（worker の決定）・付記（2026-12-08、待ちの規則
  `task_ops::decision::hold`）、[ADR 2026-11-18-rejected-worker-decisions-reach-human](2026-11-18-rejected-worker-decisions-reach-human.md)
  D3（同じ key・同じ問いは読み直し）。待ちの規則（何が unit を止めるか）は変えない。
- task: 01M9CM3MEDB5TEFJG2PCTNE1HY（task 01M9BPT8T211KHY6G8SGVR54E5 の進捗
  `agent-docs/progress/2026-12-08-needed-before-hold.md` の「提案」2.）

## 事象

task 01M985CY47M9DDTT43VJNZPJYG の WorkUnit real-eval の run が 2026-12-08T12:21:55Z に決定 real-llm-pilot-run
（`needed_before: ["real-eval"]`、選択肢 ran / stopped / not-run）を出して止まった。待ちが落ちて（01M9BPT8T211 で直した経路）
13:56:48Z に real-eval がもう一度走り、worker は入力が無いことに気づくまでに約 1.88 USD を使い、14:01:37Z に key の違う決定
real-eval-pilot-output（同じ `needed_before`、同じ選択肢の key）を出した。その問いは「決定 real-llm-pilot-run と同じ答えを入れて
ください」「この決定で止まります」と書いていた。worker は前の決定を知ったうえで、自分を止める手段が「新しい決定を
`needed_before: self` で出す」しか無かったので出し直した。受信箱には同じ問いが 2 件の未解決として並び、人は 2 件とも答えた。

## 原因

1. WorkUnit の run の前置きには、その unit が待っている未回答の決定が出ない。前置きの「人の決定」節
   （`task_ops::decision::leaf_decision_lines`）は回答済みの決定だけを出す。worker は待ちを知らずに作業を始めた。
2. worker が「既にある決定の答えを待つ」と daemon に伝える手段が無い。`result.json` の `decisions` に既にある key を同じ問いで
   書くと、`prepare_worker_decisions` は古い `result.json` の読み直しとして黙って捨て（2026-11-18 D3）、unit を止めない。
   止めるには新しい key の決定を出すしかなかった。

## 決定

### D1. 方式: (b) worker の前置きに答え待ちを出す。(a) 受信箱で束ねることはしない

- (b) を選ぶ。WorkUnit の run の前置きに「この WorkUnit は次の決定の答えを待っている」節を出し、各決定の key・問い・選択肢・推奨を
  書く（D3）。あわせて、worker がその決定を key と問いを変えずに `decisions` に書いたら、新しい決定にせずにその答えを待つ（D4）。
  worker は作業の初めに待ちを知り、止まる必要があれば既にある決定を指して止まれるので、別の key で出し直す理由が無くなる。
- (a) を採らない理由:
  1. 「同じ問い」を決定的に判定できない。本件の 2 件は key も問いの文も違い、同じなのは節点・`needed_before`・選択肢の key だけ
     だった。同じ節点・同じ unit・同じ選択肢で別の問い（例: 入力の場所と評価の範囲）も出うるので、これらで束ねると別の問いを
     誤って束ねる。文の意味で比べるには LLM が要り、daemon の判定に LLM を入れない（CLAUDE.md の禁止）。
  2. 束ねた件の答えの意味が決まらない。選択肢の集合が違う 2 件に 1 つの答えを当てる規則が無く、どちらかの選択肢を他方に
     写すと、人が選んでいない答えを記録することになる。
  3. 受信箱・通知・CoS・GUI の決定の 1 件の形（`DecisionInboxItem`）と回答の API が「1 件 = 1 決定」を前提にしている。束ねると
     それらを変える必要があり、得るものは上の 2 つの危険に見合わない。
- worker が知ったうえで別の key で出した決定は、別の問いとして今までどおり記録する（daemon は束ねない。D2・D4）。

### D2. 「答えを待っている決定」の規則（LLM を使わない）

WorkUnit `U`（節点 `N` の unit）について、次をすべて満たす決定の行を「`U` が答えを待っている決定」とする。

1. 決定を出した節点が `N`（`decisions.task_id = N`）。
2. `status = open`。
3. `needed_before` が `U` の key か `stage:<U の段階>` を含む（`task_ops::decision::hold::names_unit`）、または key が `U` の
   `needs_decisions` にある。

これは待ちの規則（`task_ops::decision::hold::held_by_decisions`）のうち open の行の部分そのもので、同じ module の 1 つの関数
（`task_ops::decision::hold::waiting_decisions`）に置く。`replan` と答えて次の計画の採用を待つ行は含めない（人に問うことが
残っていない）。

「同じ決定の出し直し」は、`U` の run の `result.json` の `decisions` の 1 件が、run の終わりに `U` が答えを待っている決定の
1 つと **key が同じで問いの文字列が同じ**ものだけとする（D4）。key が違えば、問いが似ていても別の決定として記録する。

### D3. 前置きの節

- WorkUnit の run の前置き（`WorkUnitPromptContext.pending_decisions`。`build_prompt` が「人の決定」節の直後に出す）に、
  見出し「## 答えを待っている決定（ADR 2026-12-09）」と、D2 の決定を作成の順に 1 行ずつ出す。行の書式は束ね・拒否のまとめの
  問いと同じ `- <key> <問い>（選択肢: <key>=<label> / …。推奨: <label>）`（`task_core::decision::pending_line`。要約の関数を
  共有する）。決定が無ければ節を出さない（前置きは 1 バイトも変わらない）。
- 節の指示: 答えに依らない作業だけを進めること、同じ問いを別の key で出し直さないこと、答えが無いと進めないならその決定を
  key と問いを変えずに `decisions` に書いて終えること（新しい決定にはならず、この WorkUnit は答えが出るまで止まる）、前置きに
  無い別の問いは今までどおり新しい key で出せること。
- atomic の run（WorkUnit の無い節点）には出さない。節点の `self` の未回答の決定がある間は `decision_self_hold` が run を
  起こさない。

### D4. 出し直しの受け取り

`Dispatcher::worker_decisions` は WorkUnit の run の終わりに D2 の決定の key を `prepare_worker_decisions` に渡す。

- key と問いが D2 の決定と同じ要求: 新しい決定を記録しない。`WorkerDecisionBatch.waits` に入れ、`needed_before: self` の決定と
  同じく run の unit を `blocked(decision)` にする（`self_hold`。既存の `run_settlement::hold_for_worker_decisions`）。
  受け付けなかった要求のまとめ（`rejected`）には入れない。
- key が同じで問いが違う要求: 今までどおり受け付けなかった要求として人に出す（2026-11-18 D3）。
- key が節点の既にある決定で、D2 に当たらない（回答済み・取り下げ・この unit を止めていない）要求: 今までどおり読み直しとして
  捨てる（進行の 1 行「the key is already used on this node」）。
- key が新しい要求: 今までどおり新しい決定として記録する。前置きに答え待ちの決定があっても束ねない。

### D5. 回答・取り下げ・待ちと監査の記録

- 新しい状態・event の種類・表の欄は足さない。待つのは既にある決定の行で、回答・取り下げ・revise はその行に今までどおり当たる。
  `U` の止めは `blocked(decision)` で、回答による解放（`task_ops::decision::release_rows` → `held_by_decisions`）は待っていた
  決定が閉じると `U` を戻す（D2 の決定は `U` を名指しするか `needs_decisions` にあるので、解放の規則が同じ行を見る）。
- 監査: 出し直しを受け取った run には進行の 1 行（`WorkerProgress`。「worker が答えを待っている決定 <key> を出し直したので、
  新しい決定は記録せず、WorkUnit <U> をその答えまで止めます」）を残し、`U` の止めは既存の `WorkUnitTransitioned{reason:
  "decision"}` と run の outcome（「decision: WorkUnit <U> は人の決定を待ちます（決定の要求 <n> 件。ADR-0079 D7）」。<n> は新しく記録した決定と出し直しで待つ決定の和）に残る。
- 決定の待ちの規則（`task_ops::decision::hold` と ADR-0079 付記 2026-12-08）は変えない。

## 範囲の外（残ること）

- 決定が出た時点で既に走っていた run は、前置きを組んだ後にできた決定を知らない。その run が同じ問いを別の key で出すと、
  受信箱に 2 件並びうる。D1 の理由で daemon は束ねない。走っていた unit を答えまで止めるかは、同じ依頼で起票した別の task
  （進捗の「提案」1・3）が扱う。
- 待ちの経路がすべて直ると、答え待ちの決定がある unit の run は起きない。そのとき D3 の節は出ない。D3・D4 は、待ちが落ちる
  経路が残る間と今後の経路の誤りに対する備えで、規則の正本は待ちの規則のまま。

## 代替案

- 受信箱で束ねる（(a)）: D1 の理由で採らない。
- 前置きに出すだけで、出し直しの受け取り（D4）を足さない: worker が止まる手段は新しい決定しか無いままで、本件の出し直しの
  理由（自分を止めるため）が残るので採らない。
- `result.json` に新しい欄（例 `waits_for: [<key>]`）を足す: 決定の書き方を 2 通りにし、worker protocol の schema と検証を
  増やす。既にある key を同じ問いで書く形は、今の読み直しの規則（2026-11-18 D3）の延長で決定的に判定できるので採らない。
