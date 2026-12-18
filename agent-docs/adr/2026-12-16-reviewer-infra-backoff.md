# 2026-12-16 reviewer の基盤の失敗で延期した review は、待ち（backoff）を置いてから次の reviewer run を起こす

状態: 採用（task 01M9Y6XH2V5QV6AJ92FM85MH0C。人の決定 2026-12-16T01:16:43Z）

関係: [ADR-0054](0054-stateful-sessions-and-streaming-chat.md) Phase 113 D2（`[review] max_reviewer_retries` と延期の数え方）、
[ADR 2026-12-15-reviewer-not-judged-no-worker-rerun](2026-12-15-reviewer-not-judged-no-worker-rerun.md)（D1・D3・D4。この ADR はその進捗の提案 3）、
[ADR 2026-12-15-reviewer-not-judged-failure](2026-12-15-reviewer-not-judged-failure.md)（付記 A1〜A4: 供給側の上限）、
[ADR 2026-10-11-task-wait-reasons](2026-10-11-task-wait-reasons.md)（待ちの理由 `TaskWait`。M5 の `backoff`）、
[ADR-0130](0130-write-set-parallelism-and-behind.md) D5（review 前の同期の待ち行列）、
[ADR 2026-11-07-health-review-integration](2026-11-07-health-review-integration.md) D3.5（設計 review の起こし直し）。

## 背景

reviewer run が自身の基盤の都合で落ちると（供給側と分類できない失敗）、dispatcher は判定せずに task を `reviewing` のまま延期し、次の tick で
reviewer run をまた起こす。延期の数が `[review] max_reviewer_retries`（既定 3）に届くと、reviewer 条件を `reviewer infra failure ×N` の不合格に
する。延期と次の run の間に待ちが無いので、障害が 1 分続くだけで上限 + 1 本を使い切る。

本番の DB（`mode=ro`、2026-12-16）の記録: 延期のあった reviewing は 83 回（73 task）。

- 75 回は延期 1 回で終わった。うち 73 回（83 回の 88%）は次の run が判定し、2 回は人のコメントで worker に戻った。
- 1 回は延期 2 回で判定した。
- 7 回は延期 3 回で上限に達した。延期と延期の間は、記録のある 15 か所のうち 13 か所が 5〜67 秒、2 か所が 141・143 秒。7 回のうち 6 回は、最初の延期から
  上限まで 20〜72 秒で終わった（2026-12-14〜15 の 4 回を含む）。

## 決定

D1（待ちの長さ）: 基盤の失敗で n 回目に延期した後、次の review は `min(base × 2^(n-1), max)` だけ待ってから始める。計算は
`task_ops::derive::retry_backoff`（worker の再試行の待ちと同じ関数）を使う。`base` = 60 秒、`max` = 600 秒。

- 既定の上限 3 回では 60・120・240 秒で、待ちの合計は 7 分。rereview の 1 回も同じだけ待つので、rereview を含めて最大 8 本の run は
  2 分前後でなく 14 分以上に広がり、数分の障害の中で使い切らない。
- 1 回目を 60 秒にするのは、延期のあった review の 88% が次の 1 本で直るため。待ちのために遅れるのはそのたびに 1 分。30 秒では、上限に達した
  実例の長さ（多くが 1 分前後）に対して最初の 2 本が同じ障害に当たる見込みが高い。
- 上限の 600 秒は、`max_reviewer_retries` を 5 以上に上げたときにだけ効く。人が基盤を直した後、次の run まで待つ時間を長くても 10 分に抑える。
- 設定は `[review] reviewer_backoff_base_secs`（既定 60）と `[review] reviewer_backoff_max_secs`（既定 600）。既定値で動くので本番の config は
  変えない。base は 1 以上、max は base 以上でなければ読み込みエラーにする（0 を「待ちなし」の切替にしない）。`[review]` の他の欄と同じく
  reload の次の tick から効く。
- 上限の数え方（`consecutive_reviewer_infra_failures`）・`max_reviewer_retries`・上限に達したときの不合格の文は変えない。

D2（起点と回数は events から導く）: 待ちはどこにも保存しない。review の入口（`spawn_review`）で毎回、task の events から求める。

- 回数 n: 最後の `Transitioned` より後の、延期の `WorkerProgress`（`reviewer run infra failure: …`）の数。上限と同じ 1 つの数え方を使う。
- 起点: そのうち最後の延期の event の `ts`（events 表の時刻）。終わりは `ts + D1 の長さ`。
- 判定は review の per-task file lock を取った後に events を読み直して行う。入れ替えの間に旧 daemon が延期を書いて lock を放した直後に新 daemon が
  lock を取っても、新 daemon はその延期を読むので待ちを飛ばさない。lock は今までどおり 1 task に 1 本の review だけを許すので、二重に起きない。
- daemon の再起動・入れ替えで失われるものは無い。新しい daemon は同じ events から同じ終わりの時刻を出す。

D3（待つ間の review の扱い）: 待つ間は review 全体を始めない（対象の同期・決定的な check・reviewer run のどれもしない）。reviewer run だけを
待たせて同期と check を先に走らせると、待ちが明けたときに対象が進んでいて、check をもう一度走らせることになるため。task 木の token 予算の判定は
待ちより前に置き、予算を使い切った task は今までどおりすぐ failed にする。待ちの見送りは、人の承認待ちと同じく、review 前の同期の待ち行列の
救済（ADR-0130 D5 の「続けて選ばれなかった回数」）に数えない。

D4（見え方）: task は `reviewing` のまま。待ちの理由は既存の `TaskWait::Backoff { until, cause }` に `cause: reviewer_infra` を足して出す。
dispatcher が待ちの判定の結果をそのまま snapshot の `task_waits` に載せるので、`GET /api/v1/tasks/{id}` と一覧の `waits` で理由（`cause`）と次に起こす
時刻（`until`、RFC 3339）を読める。画面の待ちの理由は「reviewer の基盤の失敗の後の再試行待ち（次は <時刻>）」。

- 新しい kind にしないのは、意味が M5（再試行の待ち。終わりの時刻を持つ）と同じで、違うのは原因だけのため。`infra`（worker run の基盤の失敗）と
  同じ値にしないのは、どちらの run を待っているかを読めるようにするため。
- 受信箱の `task_unscheduled` は `ready` の task だけを見るので、`reviewing` の待ちでは出ない。`StallDetected` も `reviewing` の節点を「走っている」に
  分けるので出ない。どちらの判定も変えず、出ないことを試験で固定する。

D5（供給側の失敗）: 変えない。供給側と分類できた失敗（throttled・exhausted・auth_failed）は、その account（account を持たない source は source）を
cooldown にし、`pick_reviewer` は cooldown 中の経路を選ばない。使える別の account があればすぐ起こし、無ければ run を起こさず（`max_requeues` の数も
進まず）cooldown の終わりまで待つ。待ちはすでにあり、別の account での早いやり直しは残したい。この ADR の待ちの回数にも起点にも供給側の延期は
入れない（2 つの数を混ぜない。ADR-0011 P-38）。

D6（設計 review）: 入れない。設計 review（計画の採用前。`design_review_hold`）は同じ `max_reviewer_retries` で起こし直すが、次の理由で今は変えない。

- 実害の記録が無い。本番の設計 review の依頼 141 回（43 task）のうち、判定を書かずに終わった run があったのは 6 回で、どれも 1 本だけ。すぐ起こした次の
  run が判定した。上限に達した例は無い。
- 数えているものが違う。設計 review の数は「判定を書かずに終わった run」の全部で、質問・予算切れ・daemon の入れ替えでの中断も入る。基盤の失敗
  だけを待たせるには、run の終わり方を分ける新しい規則が要る。
- 上限に達したときの結果が違う。task は failed にならず、planner の作り直しになる。この ADR が防ぐ「rereview の 1 回を障害の中で使う」は起きない。

D7（人・CoS の操作と、対象が進んだとき）

| 出来事 | 扱い | 理由 |
|---|---|---|
| 人・CoS の rereview（failed・done から） | 待たずにすぐ始める。回数も 0 から | 遷移 `rereview` が最後の `Transitioned` になり、それより前の延期は数えない（上限の数え方と同じ）。人は基盤が直ったと見て押すので、待たせない |
| 人・CoS の reopen、reviewing 中のコメント（割り込み） | worker run の後の新しい review をすぐ始める。回数も 0 から | 同上（`reopen`・`comment` の遷移）。判定する成果物も変わる |
| 木の子の自動の rereview（ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D4） | 人の rereview と同じ | 遷移が同じで、区別する記録を足さない。1 本目はすぐ起きるが、その後の 3 本は D1 の待ちを挟む |
| 対象が進んだ（main の更新、取り込み先の commit） | 残りを待つ | reviewer の基盤の障害は対象と関係が無い。待ちの後の review は入口で今の対象に同期するので、古い対象は見ない |
| 対象が進んで捨てた判定（stale） | 待ちを作らない。すでにある待ちの終わりも変えない | 延期の記録ではないので数えない（今の数え方と同じ） |
| cancel | 待ちは消える | `reviewing` でなくなる |

待ちの間（`reviewing`）の rereview は、今までどおり断る（再同期の停止のときだけ受ける）。待ちは既定で最長 4 分（設定の上限でも 10 分）なので、
「今すぐ始める」操作は足さない。

## 採らなかった案

- (a) 延期の event に次の時刻を書く（新しい event か欄）: 正本が延期の記録と 2 つになり、設定を変えても古い時刻のまま残る。`ts` と回数で足りる。
- (b) dispatcher のメモリに終わりの時刻を持つ（worker の infra の再試行の待ちと同じ形）: 入れ替え・再起動で消え、新しい daemon がすぐ起こす。
- (c) `project_wake::backoff_secs` を使う: 同じ式の関数が `task_ops::derive::retry_backoff` にあり、task の再試行はそちらを使っている。
- (d) `retry_backoff_base_secs`・`retry_backoff_max_secs`（worker の再試行。10 秒・300 秒）を流用する: worker の成果物の不合格の後の待ちで、意味も適した
  長さも違う。片方だけを変えられなくなる。
- (e) 待ちの間に `failed` か `blocked` にする: 状態・通知・後続への影響が変わる。範囲の外。
- (f) 待ちの間の判定を `recover_reviews` の候補の絞り込みに置く: lock を取る前の events で決めることになり、D2 の入れ替えの競合が残る。

## 試験

`crates/task-dispatch/src/dispatcher/tests/reviewer_backoff.rs`（`reviewer_backoff_`）。時刻は注入した時計（`test_hooks.now`）を延期の event の `ts` から
進める。実時間の眠りに頼らない。

- 待ちが明ける 1 秒前の tick では reviewer run が増えず、明けた時刻の tick で 1 本だけ増える。待ちは 60・120・240 秒と伸び、上限で止まる。
  上限に達したときの延期の数と不合格の文は今までと同じ。直す前の commit では待たずに起きて落ちる。
- 待ちの間に新しい dispatcher（メモリは空）に入れ替えても、同じ時刻まで起きず、明けた後に 1 本だけ起きる。旧と新の 2 つの dispatcher が同時に動いても 1 本。
- 待ちの間、`waits` に `backoff`（`reviewer_infra`・終わりの時刻）が出て、`task_unscheduled`・`StallDetected` は出ない。
- rereview・reopen の後はすぐ起き、対象が進んだ記録があっても残りを待つ。

`crates/task-ops/src/derive/tests.rs`（起点と回数）、`crates/celeris/src/config/tests.rs`（既定値と検証）、
`crates/task-dispatch/src/execution_coordination.rs`（待ちの見送りを救済に数えない）、`web/features/tasks/wait-reason.test.ts`（画面の文）。

## 本番への移行

config・DB・systemd の変更は無い。migration も新しい event の種類も無い。`waits[].cause` の値が 1 つ増える（追加）。昇格のときに延期の後で待っている
task は、延期の event の `ts` から数えた待ちになる。確かめ方は進捗 `agent-docs/progress/2026-12-16-reviewer-infra-backoff.md`。
