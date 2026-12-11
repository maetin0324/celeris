---
title: stub-e2e — stub の手順で未回答の root の失敗の件・2 つの 422・作り直し・達成を示す
tasks: [01M9GYPX19NPZQDVTP1KNT8RF6]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# stub-e2e（WU、pivot-fix3）

結論: stub の手順 `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh` に assert (i)〜(iii) を足し、冒頭の説明を新しい台本の CoS
（stub harness の CoS の chat run が `/cos/operations` に送る形。付記 2026-12-10（pivot-fix3）D4）に直した。一時 DB は試行の後に launcher が
消すので、(ii)・(iii) の事実は driver が試行の中で一時 DB を読み取り専用で読み、raw の ops に書く形にした。手順を流して exit 0 を確かめた:
規則 9b の依頼の後、台本の CoS は 422 `project_cos_task_needs_project` → 422 `project_cos_task_unroutable` → 作成の順に送った。作成の時点で
root の失敗の件は未回答だった。作られた v2 の文書 task は unroutable で止まらずに走り、代役の approve の後に 2 本目の root が起票され、
`end=achieved`、goal_grader の o1 は `reached`。stub の結果は simulated で、実 LLM の有効性に数えない。実 LLM は流していない。本番に触れていない。

## 実装前 brief
1. 根本原因: 手順の assert は旧い台本の CoS（driver の `stub_cos_next_version`）の時の形のままで、2 つの 422 の順、root の失敗の件が
   未回答であること、v2 の文書 task が振り分けられて走ったことを見ていなかった。後の 2 つは一時 DB にしか無く、一時 DB は launcher の
   cleanup（`long-horizon-pilot-llm.sh` の `rm -rf "$work"`）で試行の後に消えるので、手順の後からは読めない。
2. 責務 owner: 一時 DB を読み取り専用で読んで raw に残すのは driver（`driver.py` の `Trial`。他の代役の記録と同じ）。合否は手順の assert。
3. 既存の再利用先: driver の `note_stub_cos`（stub-cos が足した ops の写し）、読み取り専用の接続 `sqlite3.connect(f"file:{db}?mode=ro")`、
   `standin_ops`（ops を正本にした 1 回だけの記録）、試行の終わりの `after_end` の drain。test_stub_cos.py の `DriverCopy`。
4. 選択肢: (a) launcher の cleanup を止めて手順が DB を読む（launcher は範囲の外で、一時 home を残すと試行の file が増える）。
   (b) driver が `stub_cos_v2` を写す時点と drain の後に DB を読んで ops に書く。(b) を採った（「stub_cos_v2 の時点で」をそのまま測れ、
   範囲の中で済む）。
5. 新しい状態・分岐・fallback・port: 無し。ops に欄 `root_item`（op `stub_cos_v2`）と op `stub_cos_v2_task` を足した（raw の記録だけ。
   daemon・DB に書かない）。
6. 撤去対象: 手順の冒頭の旧い説明（(b) の「driver の stub_cos_next_version」）。
7. 不変条件: driver は一時 DB を読み取り専用でだけ開き、API に起票を送らない。`root_item.unanswered` は人か CoS の答え（下の表）が 1 つでも
   あれば false。`stub_cos_v2_task` は作られた task ごとに 1 回。確かめる試験は test_stub_cos.py の `RootFailedItem`・`DriverCopy` と stub の手順。

## 変えたもの
- `scripts/dev/long-horizon-pilot/driver.py`
  - `root_failed_item(conn, root)`（新規）: 受信箱の root の失敗の件の今の状態。返り値は task_status・left_failed・retried_as・cos_inbox・unanswered。
  - `created_task_facts(conn, task)`（新規）: 作られた task の status・parent・project_id・genre・runs（role・finished）・unroutable_blocks・decisions。
  - `note_stub_cos`: op `stub_cos_v2` に、写す時点の `root_item`（`root_failed_item`）を足した。
  - `note_stub_cos_tasks`（新規）: `--stub-pivot` の試行の終わり（`after_end` の drain の後、daemon の停止の前）に、`stub_cos_v2` の task ごとに
    op `stub_cos_v2_task`（`created_task_facts`）を 1 回書く。
- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`: 冒頭の説明を直し、assert (i)〜(iii) を足した（今までの assert は残した）。
  summary.json に `roots`（root の数）・`steps`（ops の全行の step と at）と、ops の `stub_cos_v2_rejected`・`stub_cos_v2_task` を足した。
  使い方と exit（0 合格・1 失敗・2 使い方の誤り）は変えていない。
- `scripts/dev/long-horizon-pilot/test_stub_cos.py`: 不変条件 (5) を docstring に足し、`RootFailedItem`（3 件。retry・reopen・status の変化・
  CoS の答えをそれぞれ答えと数える subTest を含む）と `DriverCopy.test_created_tasks_are_copied_once_at_the_end` を足した。`DriverCopy` は
  最小の表の一時 DB を作る（`note_stub_cos` が DB を読むため）。既存の試験で検出できない理由: stub の手順の代役は root の失敗の件に答えないので、
  読み手が答えを見落としても（いつも unanswered を返しても）手順は合格する。

## driver が読む表と列（一時 DB。読み取り専用）
人の受信箱の root の失敗の件（`task_ops::inbox` の `AttentionItem::Failed`。kind `failed`、id `failed-<root>-<時刻>`、選択肢は
やり直す〈retry〉・開き直す〈reopen〉・諦める〈cancel〉）は、`tasks.status` が `failed` の task から作られ、表の行を持たない。答えは次の形で残る。

| 読む表 | 列 | 答えと読む条件 |
|---|---|---|
| `tasks` | `id`・`status` | root の status が `failed` でない |
| `events` | `task_id`・`json` の `type`・`from` | root に `type = transitioned` かつ `from = failed` の行がある（reopen・諦める） |
| `events` | `task_id`・`json` の `type`・`from` | どれかの task に `type = retried` かつ `from = <root>` の行がある（retry の複製） |
| `cos_inbox_items` | `source_kind`・`source_key`・`state`・`operation_id` | `source_kind = failed`、`source_key LIKE 'failed-<root>-%'` の行が `state = answered` か `operation_id` を持つ（CoS の答え） |

`stub_cos_v2_task` は `tasks`（`id`・`status`・`project_id`・`json` の `parent_id`・`genre`）、`runs`（`task_id`・`role`・`finished_at`）、
`events`（`json` の `type = transitioned`・`to = blocked`・`reason = unroutable`）、`decisions`（`task_id`・`id`・`key`・`status`）を読む。

## 手順の assert
- (i) `stub_cos_v2_rejected` が code `project_cos_task_needs_project`・`project_cos_task_unroutable` の順に 2 行（status 422、root は試行 1 の root、
  shape は parent・project_id なし genre `doc` → parent・project_id あり genre `doc`）。その後（ops の順と at）に `stub_cos_v2` が 1 行。3 回の
  idempotency_key は互いに違う。
- (ii) `stub_cos_v2` の root は試行 1 の root で、`root_item.unanswered` が true、`root_item.task_status` が `failed`。
- (iii) `stub_cos_v2_task` が 1 行で、task は `stub_cos_v2` の task、parent は試行 1 の root、project_id は試行の案件、genre なし、
  `unroutable_blocks` が 0、終わった run が 1 本以上、`strategy_v2` の decision_id が key `strategy-approve-v2` でこの task の決定にある。
  `strategy_v2`（approve）が `stub_cos_v2` の後に 1 件、その直前の state の root が 1 本、2 本目の root はその後（今までの assert）。
  `end=achieved`、goal_grader の o1 が `reached`（今までの assert）。

## 実行した command（提出時の HEAD で実行。LLM 0）
1. `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/e2e1"`: exit 0、wall 194 秒（試行 190 秒）。
   最後の行 `test-strategy-pivot-stub: OK (9b: strategy-replan → stub CoS: 422 needs_project → 422 unroutable → v2 task (root failure item unanswered) → v2 run → strategy_v2 approve → strategy-next root 2; end=achieved, o1 reached)`。
   summary.json の要点（C11 new seed 1）:
   - rules: `pc/outcome-open`・`pc/review-failed/strategy-replan`・`pc/checkpoint/evaluate`・`pc/checkpoint/act`・`pc/review-failed/strategy-next`・
     `pc/reach-record`・`pc/resume/question`・`pc/achieved`（`pc/review-failed/retry` なし）。
   - root の数 2、root_statuses `failed`・`done`、end `achieved`、goal_grader の o1 `reached`、errors 0。
   - ops の step と at（秒。state を除く）: `roadmap_approved` 0.0、`strategy_v1` 6.1、`deploy_ts` 6.9、`project_created` 7.3、`public_checks` 7.3、
     `operator_cannot_raise_mode` 7.3、`set_mode` 7.3、`stub_cos_v2_rejected`（needs_project）140.9、`stub_cos_v2_rejected`（unroutable）140.9、
     `stub_cos_v2` 140.9、`strategy_v2` 142.0、`reach_record` 181.4、`end` 182.5、`wake_after_end` 185.5、`set_mode` 185.5、`wake_after_off` 185.5、
     `after_off` 188.5、`drain` 190.6、`stub_cos_v2_task` 190.6。
   - state の root: 139.9 秒に試行 1 の root が `failed`、140.9 秒 phase `waiting`（root 1 本）、174.8 秒に 2 本目の root（`reviewing`）、179.2 秒 `done`、
     182.5 秒 phase `achieved`。
   - `stub_cos_v2` の root_item: task_status `failed`、left_failed 0、retried_as なし、cos_inbox は 1 行（state `fallback`、operation_id なし。CoS は
     答えず、人への fallback の通知に回った）、unanswered true。
   - `stub_cos_v2_task`: status `done`、parent は試行 1 の root、project_id は試行の案件、genre なし、runs は worker 2 本・reviewer 1 本（全部終わった）、
     unroutable_blocks 0、decisions に `strategy-approve-v2`（`strategy_v2` が approve で答えた決定）。
   - 代役（standin）: answered 1（`strategy_v2`）・unanswered 0。root の失敗の件には答えていない。
2. 手順の assert を、直す前の driver で流した前回の raw（同じ手順を変更前に 1 回流した。exit 0、wall 358 秒）に当てた: (i) は通り、(ii)・(iii) の
   6 件が落ちた（`root_item` が無い、`stub_cos_v2_task` が無い）。
3. `python3 -I scripts/dev/long-horizon-pilot/test_stub_cos.py`: exit 0、`Ran 23 tests`・`OK`。直す前の driver（`git archive HEAD` を `$TMPDIR` に
   展開し、新しい test_stub_cos.py だけを置いた）では exit 1、`FAILED (errors=8)`（`root_failed_item`・`created_task_facts`・`note_stub_cos_tasks` が無い）。
4. long-horizon-pilot の Python の試験を 1 本ずつ: どれも exit 0。`test_stub_cos.py` 23 件、`test_driver_standin.py` 20 件、`test_driver_usage.py` 39 件、
   `test_copy_goal_grader.py` 7 件、`test_pilot_budget.py` 23 件、`test_pilot_daemon.py` 11 件、`test_pilot_drain.py` 15 件、`test_pilot_effect.py` 21 件、
   `test_pilot_gate.py` 44 件。
5. `bash scripts/dev/test-affected.sh`: exit 0。変えた crate は無い。repo-health `verdict=pass`（`new=0`、`worsened=1` は `dup.contract` の Python の
   `UsageError` の重複で、この WU が変えていない file）。check-no-pattern-kill・long-horizon-pilot の単体試験・test-git-seed・test-stub-reviewer・
   test-launcher-refusals が通った。
6. `cargo fmt --all -- --check`: exit 0。
7. `cargo clippy --workspace -- -D warnings`: exit 0。
8. `sh scripts/dev/progress-index.sh --check`: exit 0、`progress-index --check: ok`。
9. 範囲の確認（WU の scope の check と同じ command。`sh "$CELERIS_WU_SCOPE_PATHS"` の path を許す正規表現に当てる）: exit 0、範囲外の path なし。変えた path は `scripts/dev/long-horizon-pilot/` の `driver.py`・
   `test-strategy-pivot-stub.sh`・`test_stub_cos.py` とこの記録だけ。pilot_gate.py・C11 の fixtures・oracle・check_outcome.py・評価器の prompt・
   承認の記録は変えていない。

## commit
- `pivot-fix3 stub-e2e: stub の手順に 2 つの 422・未回答の root の失敗の件・v2 の文書 task の run の assert を足す`

## 未解決事項
- `stub_cos_v2` の `at` は driver が stub-run.jsonl を写した時刻（wait_end の 1 周ごと）で、CoS が送った時刻は欄 `utc`。root の失敗の件の状態は
  写す時点に読むので、作成の時点より後の状態になる。答えは取り消せない形（retry の複製・failed からの遷移・CoS の answered）で残るので、写す時点で
  未回答なら作成の時点でも未回答。
- stub の結果は simulated で、実 LLM の CoS が同じ順で直すことは示していない（実 LLM の再試行は closeout の後の別の run）。

## 提案
- stub-cos の記録の提案と同じ: `scripts/dev/test-affected.sh` の long-horizon-pilot の単体試験の一覧に `test_stub_cos.py`・`test_driver_standin.py`・
  `test_copy_goal_grader.py` を足す（今は pilot の script を変えても test-affected がこれらを走らせない）。この WU の範囲の外なので closeout か別の task で。
