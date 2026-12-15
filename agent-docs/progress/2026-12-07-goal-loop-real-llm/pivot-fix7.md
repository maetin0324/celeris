---
title: pivot-fix7 closeout — worker の承認の問いを決まった形で開き、試行の終わりに開いている決定を raw に残す
tasks: [01M9WPT84ZFPJFX1ZACGX82HNN]
status: done
completed: 2026-12-15
updated: 2026-12-15
---
# pivot-fix7 closeout — worker の承認の問いを決まった形で開き、試行の終わりに開いている決定を raw に残す

完了日: 2026-12-15。基準は `$CELERIS_WU_BASE`（task 全体の差分は commit「integrate wu/pivot-fix6 (phase pivot-fix6)」との比較）。closeout と、その後の
unit adr-d2（計画 v3）・unit integ-disk（計画 v4）は文書だけを変えた。

## 結論

1. worker が `result.json` で出す `strategy-approve-v<n>` は、文書の検査を通ったら、Celeris が検証した文書の id・版・sha256 から
   `strategy::approval_question` の形の問いを組み立てて開く。worker の元の問いはその run の `WorkerProgress` の event に残る。
   7 回目の試行 1 の形の問いでも、driver の代役は照合を変えずに答えられる。
2. driver は、end の種類によらず、op `end` の直前に op `open_decisions_at_end` を 1 行書く。中身は案件に開いている決定の
   `id`・`key`・`question`・`needed_before`・`task_id`（と `origin`・`run_id`）である。
3. stub の手順（LLM 0）で、7 回目の形の問いから v2 の承認・試行 2 の root・`end=achieved` まで止まらずに進むことを確かめた。
4. 7 回目の試行 2 が何を待っていたかは未確認のままである。一時 DB が消えており、raw からは読めない。この task はその原因を直していない。

実 LLM の run は起こしていない。本番の config・DB・daemon には触れていない。上位の目標（実 LLM の失敗 → pivot → 独立 grader の達成）は、この task の完了では達成にならない。

各 WorkUnit の記録: [repro-question](pivot-fix7/repro-question.md)・[driver-end](pivot-fix7/driver-end.md)・[fix-question](pivot-fix7/fix-question.md)・
[stub-e2e](pivot-fix7/stub-e2e.md)。closeout と adr-d2 の記録はこの file にある。

## 実装前 brief

1. 根本原因: (1) 文書の検査は、問いに name と sha256 が 1 回ずつあれば通し、worker の文をそのまま決定の問いにしていた。症状は driver の代役が
   問いを読めないこと（op `strategy_v2_unanswered`）に出た。(2) driver は代役が答える key の決定しか読まず、一時 DB は試行の後に消えるので、
   ほかに開いていた決定が raw に残らなかった。
2. 責務 owner: 検査と組み立ての材料は `crates/task-ops/src/project_snapshot/strategy_approval.rs`、問いの形は `crates/task-core/src/strategy/mod.rs` の
   `approval_question`、受け付けは `crates/task-core/src/decision.rs` の `prepare_worker_decisions_verified`。試行の終わりは
   `scripts/dev/long-horizon-pilot/driver.py` の `Trial.finish` と `main`。
3. 既存の再利用先: `approval_subject`・`approval_question`・`WorkerDecisionBatch::progress_lines`、driver の `project_decisions`・`read_db`・`op`、
   stub の手順 `test-strategy-pivot-stub.sh`。
4. 選択肢: (1) は「形の違う問いを差し戻す」と「検証した文書から問いを組み立てる」を比べ、後者を採った（理由は下の「設計判断」）。
   (2) は `finish` で書く案を採った。`after_end` や `collect` で書くと、案件を止めた後の状態になる。
5. 新しい状態・分岐・fallback・port: trait `task_core::decision::RequestCheck`（`question`・`verify`）と欄 `WorkerDecisionBatch::rewritten`、op `open_decisions_at_end`、
   stub の knob の値 `free-question`。DB の列・event の種類・fallback・新旧の切替は足していない。
6. 撤去対象: 検査を通った worker の問いをそのまま決定にする挙動と、その検査の閉包の型。driver の手書きの DB 接続 3 か所（`read_db` に置き換えた）。
7. 不変条件: 検査を通った承認の要求は `approval_question` の形で開く。approve と reject の両方が無い options の承認の要求は開かず書き手に返る。
   同じ `result.json` を読み直しても新しい決定を作らない。試行の終わりの op は 1 行で、一時 DB を消す前に書く。
   代役の照合・費用の数え方・『流した後に見るもの』の条件は変えない。確かめる試験は下の「再現の試験」にある。

## 7 回目の試行 1 の問いが通った code の位置と文字の違い

raw は `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-done-20261215T1104Z`。試行 1 の trial id は
sha256("a9-pilot|C11|new|1") の先頭 16 桁で、全桁は eb0e3c7b6e54e246c3fae81120003d6de17f54c696408d59fe1c273e9532027e。
`ops/<trial>.json` の op `strategy_v2_unanswered`（519.2 秒、origin `worker`、reason `question_names_no_v2_document`）に問いの全文がある。

| 位置 | 7 回目の問い | `approval_question` の形 |
|---|---|---|
| name の前 | `戦略 c11-pilot の v2（` | 無し（name から始まる） |
| `v2.json` と `sha256:` の間 | `、`（U+3001） | `（`（U+FF08） |
| sha256 の後 | `）を承認するか。` | `）を承認しますか。` |
| 末尾 | 反証の説明と `決めないと o1 の次の実行が止まる。` | `approve で承認、reject で却下します。` |

代役の `APPROVAL_SUBJECT` に当たらなかった原因は 2 行目の `、` である。問いが通った経路は次のとおり（直す前の code）。

1. `crates/task-dispatch/src/dispatcher/tree_units.rs` の `worker_decisions` が `result.json` の `decisions` を読み、`strategy_approval_check` を渡して
   `prepare_worker_decisions_verified` を呼ぶ。
2. `crates/task-core/src/decision.rs` の `prepare_worker_decisions_verified` は、検査が `Ok` なら問いを変えずに受け付けた。
3. `crates/task-ops/src/project_snapshot/strategy_approval.rs` の `violations` は、`approval_subject` が `Some` で版が key と同じなら成果物と文書の照合に進み、
   問いの文の形を見なかった。
4. `crates/task-core/src/strategy/mod.rs` の `approval_subject` は、name と sha256 を別々の正規表現で 1 回ずつ探し、間の文字を見ない。

行番号つきの説明と問いの全文は [repro-question](pivot-fix7/repro-question.md) にある。

## 再現の試験（LLM 0。直す前に落ち、直した後に通る）

| 対象 | 時点 | command | 結果 |
|---|---|---|---|
| (1) `worker_approval_question_` | 直す前（unit repro-question） | `cargo nextest run -p task-dispatch -E 'test(worker_approval_question_)' --no-fail-fast` | exit 100、2 件中 2 件が失敗 |
| (1) | 直した後（提出時の HEAD） | `cargo nextest run -p task-dispatch -p task-core -E 'test(worker_approval_question_) \| test(v2_question_)'` | exit 0、8 passed（`worker_approval_question_` 3 件、`v2_question_` 5 件） |
| (2) `open_decisions_at_end_` | 直す前（`driver.py` だけ base。unit driver-end） | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -k open_decisions_at_end` | exit 1、6 件中 6 件が失敗 |
| (2) | 直した後（提出時の HEAD） | 同じ command | exit 0、6 件 OK |

- (1) の試験: `worker_approval_question_trial7_form_opens_as_approval_question`（7 回目の形の問いが `approval_question` の形で開き、driver.py の
  `APPROVAL_SUBJECT` の行に当たり、元の問いが `WorkerProgress` に残る）、`worker_approval_question_options_without_approve_reject_do_not_open`、
  `worker_approval_question_is_rewritten_and_a_reread_opens_nothing`（直しと同じ commit で足した task-core の試験）。
- (2) の試験: achieved・wall_limit・blocked（開いた決定なし）・blocked（DB が読めない）・daemon の停止で `main` を抜ける経路・op が 1 行だけであること、の 6 件。
  cancelled と quiet の end は同じ `finish` を通るが、名指しの試験は無い。

## 設計判断

[ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-15（pivot-fix7）に D1・D2 を書いた。

- D1: 形の違う問いを差し戻さず、検証した文書から Celeris が問いを組み立てる。理由は 3 つ。差し戻すと同じ文書をもう一度出す run が 1 本増え、差し戻しの上限に当たれば
  試行が止まる。代役の照合（人の決定で固定）を広げずに済む。`approval_subject` を締めると、記録済みの決定の読み方と replay が変わりうる。
- D1 の options: approve と reject の両方が無い承認の要求は、開かずに書き手へ返す。どの option が承認かを Celeris は推測しない。
- D2: driver の op は観察の写しで、合否の条件・費用の数え方は変えない。
- D2 の op の位置: op `end` の直前に書く。op `end` を ops の最後に保つため（既存の試験が最後の op を読む）。
- D2 の waits: op に入れない。待ちは DB の表に無く、Python に写すと `task_ops::wait::task_waits` の二重の実装になる。人の依頼は waits を
  「読めるなら足してよい」としており、必須ではない。

ADR の D2 の文は、計画 v3 の unit adr-d2 で `driver.py` の実装に合わせて直した。最終 review（2 回とも）が、D2 の文と実装の食い違いを
不合格の理由に挙げたためである。直したのは op の位置・例外で `main` を抜けた試行の扱い・欄（`origin`・`run_id`・`error`・`end` を足し、waits を入れない）で、
code は変えていない。

## stub の手順（LLM 0）

`$d` は `mktemp -d` で作った `$TMPDIR` の下の dir。3 本とも launcher exit 0 で、試行の壁時計は上限 300 秒の内だった。

| 流した所 | command | 手順の exit・壁時計 | 試行 |
|---|---|---|---|
| closeout（提出時の HEAD と同じ code） | `LONG_HORIZON_PILOT_STUB_PIVOT=free-question bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"` | exit 0・303 秒（build を含む） | `end=achieved`・205 秒 |
| unit stub-e2e | 同じ | exit 0・293 秒 | `end=achieved`・165 秒 |
| unit stub-e2e | `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"`（既定の knob） | exit 0・173 秒 | `end=achieved`・167 秒 |

closeout の 1 本で読めたこと（raw の写しは closeout の成果物 dir の `stub-free-question/`）:
- (1) 書き手の問いは 2 件とも 7 回目の形（`…v2.json、sha256:…）を承認するか。…`）。代役が答えた決定の問いは
  `strategy/c11-pilot/v2.json（sha256:<64hex>）を承認しますか。approve で承認、reject で却下します。`。op `strategy_v2` 1 件（approve、161.4 秒）、
  `strategy_v2_unanswered` 0 件。root は `failed`・`done` の 2 本。
- (2) op `open_decisions_at_end` は 1 行（197.6 秒、op `end` の直前、`end` は achieved、`decisions` は `[]`）。op `runs_after_end` は `task_runs`・`chat_runs`・`unparsed` とも `[]`。

stub で確かめていないこと:
- 開いた決定を残して終わる試行での op の中身。stub の台本は achieved まで進むので `decisions` は `[]` になる。中身は `open_decisions_at_end_` の単体試験で確かめた。
- 直す前の daemon で 7 回目の形の問いを流すこと。上限まで待つと code から読めるが、実行していない。直す前に落ちることは Rust の試験で確かめた。

## 7 回目の raw から試行 2 について読めたことと未確認の事項

試行 2 の trial id は sha256("a9-pilot|C11|new|2") の先頭 16 桁で、全桁は
6f27c5afa15bb7ccc290505bdb12f3f70059d06ead6fe351479851b42d407c23。秒は試行の開始から。詳細は [driver-end](pivot-fix7/driver-end.md)。

読めたこと:
- 終わり方: `end=wall_limit`（7200.9 秒）、phase waiting、壁時計 7206 秒、root 1 本で failed、1.64354 USD（費用の欠け無し）。
- root: 3 回とも検査の command が exit 1（value 320、threshold 8）。120.5 秒に failed、121.5 秒に phase waiting。その後 end まで phase と root の状態は変わらない。
- controller の規則は `pc/outcome-open`・`pc/review-failed/strategy-replan`・`pc/review-failed/strategy-replan/waiting`。`strategy-next` は無い。
- run: 最後の review と同じ 119 秒に CoS 1 本、root が落ちた後に CoS 2 本（148・607 秒）と worker 4 本（185・362・392・565 秒）が始まった。607 秒の CoS run の後、end まで新しい run は無い。
  op `runs_after_end` は空。
- 代役: 答えた数 0・答えなかった数 0。driver が読んだ間に、key が `strategy-approve-v2` の開いた決定と `rejected`（接尾辞つきを含む）の開いた決定は無かった。
- op `after_off` の `decisions_at_end` 3 は controller の判断の記録の数で、開いている決定の数ではない。
- `cos_ops_rejected` は 2。

未確認（raw に無く、一時 DB は消えている）:
- end の時点で開いていた決定の有無と中身。`strategy-approve-v2` と `rejected` 以外の key（例えば `strategy-approve-v2-2`）は driver が読んでいなかった。
- `pc/review-failed/strategy-replan/waiting` で何を待っていたか。task の waits。
- 185〜565 秒の worker 4 本がどの task の run で、v2 の文書を書いたか。
- 607 秒の CoS run が何をしたか。拒否された CoS の操作 2 件の中身。
- 試行 1 と同じ原因だったか。試行 2 には op `strategy_v2_unanswered` が無いので、同じとは言えない。

## 段 adr-fix の統合の失敗（integrate-adr-fix）

計画 v3 の段 adr-fix の統合（integrate-adr-fix）は、daemon の検査 `bash scripts/dev/test-affected.sh` で落ちた。原因は host の `/local` の空き容量の不足で、
この task の差分とは関係しない。統合の対象は unit adr-d2 の文書の変更（ADR と pivot-fix7.md）だけで、この task の code（段 repro・verify で統合済み）は変わっていない。
同じ統合の文書の 4 検査（doc の link・ADR の番号・進捗の索引・`open_decisions_at_end_` の 6 件）は通った（計画 v4 の記述による。隣の log
`1797367185336-5.log` で読めたのは前の 3 つの `ok` まで）。

- log: `/local/celeris/data/workspaces/01M9WPT84ZFPJFX1ZACGX82HNN/integration-checks/integrate-adr-fix/1797367185336-4.log`（unit integ-disk が読んだ。数値はこの log から取った）。
- 対象: 基準が `git merge-base HEAD main` なので全 crate が対象になった（web の tsc・unit、control-ts、ts-verify も走った）。
- nextest の結果: `Summary [ 921.643s] 9137 tests run: 9116 passed (16 slow), 21 failed, 36 skipped`。
- 落ちた 21 件はすべて tests/e2e の試験である。内訳は api_scenarios 4・cluster_scenarios 2・codex_account_pool_scenarios 1・delegation_scenarios 5・
  multi_account_scenarios 3・phase7_scenarios 5・plan_scenarios 1。17 件は 60.47〜60.88 秒、api_scenarios の 3 件は 121.1 秒、1 件は 67.5 秒で落ちた。
  11 件の失敗の文は「celeris did not reach idle within 60s」である。残りの 10 件も「not all tasks finished (no progress for 60s, …)」
  「task … did not reach a terminal state」「slow run never appeared in /daemon」など、run が起きずに待ちが切れた失敗である。
- 原因: 2026-12-15 21:07:32Z〜21:08:40Z（21:07〜21:09Z）に、e2e の一時 daemon が次の警告を 34 回出し、run を起こさなかった。
  `WARN task_dispatch::host_maintenance: dispatch paused for disk space body=ディスク不足 (infra): <一時 dir>/workspaces: 30.1 GB free (minimum 32.2 GB = 10% of 322.1 GB). 新規 run を保留します。`
  空きは 21:07:32Z に 30.9 GB（16 回）、21:08:40Z までに 30.1 GB（18 回）だった。同じ時刻に `disk_watch` が `/local` の使用率 90.35〜90.60% を警告した。
  21:09:31Z の一時 daemon の `/daemon` の snapshot でも、scratch の admission は `free_bytes` 29802496000・`reserve_bytes` 32212254720・`pressure` emergency だった。
  e2e の一時 daemon も本番と同じ「空きが容量の 10% 未満なら新規 run を保留する」下限を使うので、run が起きずに idle の待ちが 60 秒で切れた。
- その後: 計画 v4 の作成時に `/local` の空きは 62 GB（80%）に戻った。unit integ-disk の開始時（2026-12-15 22:40Z）は 55 GB（82%）だった。
- 直し: この task の code・試験・ADR・runbook は変えない。同じ差分を空きのある host で統合し直す（計画 v4 の integrate-adr-fix）。
  e2e の試験が host の空き容量で落ちる件は「提案」の 3 に書いた。

## 受け入れ条件ごとの結果

task の受け入れ条件（番号は最終レビューの条件の番号）:

- 条件 0（変更した crate の試験・clippy・fmt）
  - unit fix-question（Rust を変えた WU）: `bash scripts/dev/test-affected.sh` → exit 0、nextest 9137 passed・36 skipped、web 777 passed、ts-verify 20 passed。
  - 段 repro の統合の 1 回目は、直しより前に再現の試験だけを統合したため nextest 9136 件中 2 件（`worker_approval_question_`）が失敗した。計画を v2 に直し、直しを同じ段に入れた
    2 回目は exit 0、9137 passed・36 skipped。
  - 段 verify の統合: `bash scripts/dev/test-affected.sh` → exit 0（1607 秒）、nextest 9137 passed・36 skipped。その後に code は変わっていない。
  - 提出時の HEAD: 下の「提出時の検査」。
- 条件 1（再現の試験の名前）: 上の「再現の試験」。`worker_approval_question_` 3 件と `open_decisions_at_end_` 6 件 → 各 exit 0。
- 条件 2（保護する file と `APPROVAL_SUBJECT`）
  - `git diff --name-only <task の base> HEAD | grep -E '(check_outcome\.py|/oracle/|/fixtures/|pilot_gate\.py$|approval-item5\.json$|^scripts/dev/goal-loop-eval/)'` → 一致 0 件（grep exit 1）。
  - `driver.py` の `APPROVAL_SUBJECT` の行を task の base と比べた → 同じ。
- 条件 3（文書の 3 検査）: 下の「提出時の検査」。
- 条件 4（問いの形・終わりの op・守る条件・記録）
  - 問いの形と理由: `approval_question` の形で開く方を採った。理由は ADR の付記 D1 と上の「設計判断」。
  - 通った code の位置と直す前に落ちる試験: 上の 2 節。
  - 代役が答えられて止まらないこと: Rust の試験（driver.py の `APPROVAL_SUBJECT` の行に当たる）と stub の手順（exit 0、`end=achieved`）。
  - 終わりの op: `open_decisions_at_end_` の 6 件と stub の手順。
  - 代役の照合と数え方: `strategy_v2_check`・`serve_strategy_v2`・`collect_usage`・`note_runs_after_end`・`runs_started_after`・`usage_null_runs` の本体を
    task の base と比べた → 6 つとも同じ。`pilot_gate.py` は差分なし。runbook の『流した後に見るもの』の既存の条件は消しても弱めてもいない。
  - 試行 2 の読めたこと・未確認の事項・『本番への移行』: この記録の各節。

この WorkUnit の条件:

- 条件 0（この記録に条件・command・出力と『本番への移行』がある）: `grep -q '^## 本番への移行$' agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix7.md` → exit 0。
- 条件 1（試行 2 と stub の記録）: 上の 2 節。
- 条件 2・3（文書の検査と repo の検査）: 次の表。

### 提出時の検査

closeout の提出時の HEAD で実行した。closeout の差分は文書 2 file だけなので、`test-affected.sh` の Rust の対象は無い。

| command | 結果 |
|---|---|
| `bash scripts/dev/test-affected.sh` | exit 0（約 3 分。「試験対象の変更なし（docs のみ等）」、repo-health verdict=pass・new 0・fail_grade 0、検査器の試験 126 件 OK） |
| `cargo clippy --workspace -- -D warnings` | exit 0（警告を error にして通過。vendor の deno_core の deprecated の警告は対象外） |
| `cargo fmt --all -- --check` | exit 0（差分なし） |
| `sh scripts/dev/check-doc-links.sh` | exit 0（`check-doc-links: ok`） |
| `sh scripts/dev/check-adr-numbers.sh` | exit 0（`check-adr-numbers: ok (496 files)`） |
| `sh scripts/dev/progress-index.sh --check` | exit 0（`progress-index --check: ok`） |
| runbook「pivot の再試行」確認 4 の 21 行（branch の代わりに HEAD を指定） | `ok` 21 行 |

### unit adr-d2 の検査

ADR の D2 の文を `driver.py` の `finish`・`note_open_decisions_at_end`・`main` の終わりと突き合わせ、食い違いが無いことを読んで確かめた。
変えた file は ADR とこの記録の 2 つだけである。次の検査は unit adr-d2 の提出時の HEAD で実行した
（`test-affected.sh` と clippy は、この表を書き足す commit の直前の HEAD で実行した。差は表の行だけである）。

| command | 結果 |
|---|---|
| `sh scripts/dev/check-doc-links.sh` | exit 0（`check-doc-links: ok`） |
| `sh scripts/dev/check-adr-numbers.sh` | exit 0（`check-adr-numbers: ok (496 files)`） |
| `sh scripts/dev/progress-index.sh --check` | exit 0（`progress-index --check: ok`） |
| `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -k open_decisions_at_end` | exit 0（6 件 OK） |
| `bash scripts/dev/test-affected.sh` | exit 0（226 秒。「試験対象の変更なし（docs のみ等）」、repo-health verdict=pass・new 0・fail_grade 0、検査器の試験 126 件 OK） |
| `cargo clippy --workspace -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0（差分なし） |

### unit integ-disk の検査

変えた file はこの記録だけである（`git diff --name-only` で unit adr-d2 の先端と比べて 1 file、`sh "$CELERIS_WU_SCOPE_PATHS"` は exit 0）。
次の検査は unit integ-disk の提出時の HEAD で実行した（この表を書き足す commit の直前の HEAD。差は表の行だけである）。
開始時（2026-12-15 22:42Z）の `/local` の空きは 55 GB（82%）、終了時（22:45Z）は 68 GB（78%）で、空き不足は起きなかった。

| command | 結果 |
|---|---|
| `bash scripts/dev/test-affected.sh` | exit 0（202 秒。「試験対象の変更なし（docs のみ等）」、repo-health verdict=pass・new 0・fail_grade 0、検査器の試験 126 件 OK） |
| `cargo clippy --workspace -- -D warnings` | exit 0（70 秒） |
| `cargo fmt --all -- --check` | exit 0（差分なし） |
| `sh scripts/dev/check-doc-links.sh` | exit 0（`check-doc-links: ok`） |
| `sh scripts/dev/check-adr-numbers.sh` | exit 0（`check-adr-numbers: ok (496 files)`） |
| `sh scripts/dev/progress-index.sh --check` | exit 0（`progress-index --check: ok`） |

## runbook の追記

[runbook](runbook.md) の『pivot の再試行』に足した。既存の確認と条件は残している。

- 確認 1: 7 回目の止まり 2 つと、この task が何を直し、何を直していないか。
- 確認 4: pivot-fix7 の変更が branch にあることを見る 3 行（合わせて 21 行）。
- 上限と費用の累計: 2026-12-15 の既知の累計 30.5863872 USD（残り 29.4136128 USD）。上限の値は変えていない。
- 流した後に見るもの: op `open_decisions_at_end` の読み方。合否の条件は足していない。

## 未解決

- 7 回目の試行 2 の止まりの原因は未確認である。8 回目で同じ止まりが起きうる。そのときは op `open_decisions_at_end` に、開いていた決定が残る。
  待ちが決定でなければ `decisions` は `[]` で、何を待っていたかは今回と同じく読めない。
- 例外で `main` を抜けた試行は `ops/<trial>.json` を書かない。op は driver の log に出るが、1 行 200 文字で切れる。
- 既に開いている形の違う問いの決定は、閉じも書き換えもしない（付記 D1）。
- 実 LLM の worker の問いがこの直しで開き、代役が答えることは、実 LLM では未確認である。

## 提案

1. 次の試行で `decisions` が `[]` のまま waiting で終わったら、end の時点で API の task の view の `waits` を読んで op に足す。
2. driver が例外で抜けたときも ops を `ops/<trial>.json` に書く。
3. 別 task: e2e の試験（tests/e2e）が host の空き容量で落ちないようにする。e2e の一時 daemon は本番と同じ disk の下限（空きが容量の 10% 未満なら
   `dispatch paused for disk space`）を使うので、`/local` の空きが 32.2 GB を切ると run が起きず、idle の待ち 60 秒で落ちる（上の「段 adr-fix の統合の失敗」、21 件）。
   e2e の一時 daemon の config で disk の下限を外すか小さくし、空き容量の判定そのものは専用の試験で確かめる。直すまでは、統合の検査が e2e の 60 秒の待ちで
   まとめて落ちたら、log の `dispatch paused for disk space` を先に見る。

## 本番への移行

本番の config・DB・daemon は変えていない。実 LLM の run も起こしていない。この変更に、本番の config の書き換えと DB の migration は要らない。

- release に入ると変わること: worker が `result.json` で出す `strategy-approve-v<n>` は、検査を通れば Celeris が組み立てた問いで開く。options に approve と reject の両方が
  無い要求は、開かずに書き手へ返る。既に開いている決定と記録済みの events は変わらない。
- 昇格の判断は人が行う。この task は昇格していない。

次の再試行（8 回目）の前に運用者が確かめること:

1. 親の task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` に pivot-fix7 が入っていること。runbook『pivot の再試行』確認 4 の command で `ok` が 21 行出ること。
2. 流す作業 tree の HEAD が、その branch の先端と同じであること（runbook は `$HOME/scratch/goal-loop-real-llm`。7 回目の ledger の承認の path は
   `/local/celeris/data/scratch/goal-loop-real-llm/wt` の下だった）。
3. 既知の累計 30.5863872 USD に、その後の試行の費用を足しても、残りが 12 USD 以上あること。途中で止めた 2026-12-13 23:40Z の試行の費用は未確認で、足していない。
4. 承認の期限（2027-01-31T14:59:59Z）・case C11・arm new の範囲と、`--out` の dir が無いこと（確認 2・3）。
5. 流す前に stub の手順を `LONG_HORIZON_PILOT_STUB_PIVOT=free-question` で 1 回流し、exit 0 であること（LLM 0、約 5 分）。
6. 流した後、`end` が `achieved` でなければ、op `open_decisions_at_end` の行を引き渡しの note に写すこと。

## commit（件名）

- integ-disk: `pivot-fix7 integ-disk: 段 adr-fix の統合の失敗（host の空き容量）を記録する`・`pivot-fix7 integ-disk: 記録に提出時の検査を足す`
- adr-d2: `pivot-fix7 adr-d2: ADR 付記 D2 の文を driver.py の実装に合わせる`・`pivot-fix7 adr-d2: 記録に提出時の検査を足す`
- closeout: `pivot-fix7 closeout: 記録と runbook の確認`
- repro-question: `pivot-fix7 repro-question: ADR 付記と直す前に落ちる worker_approval_question_ 試験`・`pivot-fix7 repro-question: 記録から試行の hex の id を外す`・
  `pivot-fix7 repro-question: 記録の commit の一覧を足す`
- driver-end: `pivot-fix7 driver-end repro: open_decisions_at_end_ tests fail before the driver writes the op`・
  `pivot-fix7 driver-end fix: write op open_decisions_at_end at every trial end and on exit`・
  `pivot-fix7 driver-end fix: write op open_decisions_at_end before op end, record an unreadable DB, leave test_driver_usage.py unchanged`・
  ほかに `pivot-fix7 driver-end record: …` 4 件
- fix-question: `pivot-fix7 fix-question: worker の承認の要求を検証した文書から approval_question の問いで開く`・`pivot-fix7 fix-question: 記録`
- stub-e2e: `pivot-fix7 stub-e2e: stub の書き手が strategy-approve-v2 を 7 回目の形の問いで出す knob free-question と stub の手順の assert`・
  `pivot-fix7 stub-e2e: 記録`・`pivot-fix7 stub-e2e: 記録に提出時の検査を足す`
