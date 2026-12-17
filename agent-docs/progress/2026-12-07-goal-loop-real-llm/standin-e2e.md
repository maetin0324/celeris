---
title: standin-e2e — LLM 0 の stub で 9b の経路から v2 の代役の承認・試行 2 の root・到達までを確かめる
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-10
completed: 2026-12-10
---
# standin-e2e（WU standin-e2e・standin-e2e-b・standin-e2e-c）

attempt 3 は unit standin-e2e-c（基準は `$CELERIS_WU_BASE`。unit reviewer-zero-usage と eval-wake の直しを含む）。最初に
`git merge --no-edit celeris-wu/01M985CY47M9DDTT43VJNZPJYG/standin-e2e-b` で attempt 1・2 の成果を取り込み（衝突なし）、同じ check を流し直した。
実 LLM（`--harness config`）は流していない。本番に触れていない。controller の規則・control-ts・crates・C11 の fixtures・approval-item5.json・
pilot_gate.py・check_outcome.py・評価器の prompt は変えていない。

## 結論（attempt 3）
- `test-strategy-pivot-stub.sh` は **exit 1** のまま。ただし止まる所は試行 2 の root の到達の後まで進んだ。
- attempt 2 の止まり（途中評価の最終の記録の後に controller の tick が来ない）は unit eval-wake（wake `evaluation_recorded`）で消えた。直しの前の run（c1）で
  規則 1d の `pc/checkpoint/act` まで進むことを確かめた。
- c1 では `pc/checkpoint/act` が escalate を選び `end=blocked` になった。原因は stub の reviewer（`stub_harness.py`）が途中評価の run で `parent_evaluation` を
  書かなかったこと。stub を直した（下の『この unit で変えたもの』）。
- 直しの後（c2・c3）は、規則 9b の `strategy-replan` → 台本の CoS の op `stub_cos_v2` → 代役の op `strategy_v2`（approve）→ `pc/checkpoint/evaluate` →
  `pc/checkpoint/act`（replan `checkpoint_pivot`）→ `pc/review-failed/strategy-next` → 試行 2 の root（done、goal_grader の o1 `reached`）まで通る。
- その直後に予算の guard `pc/guard/budget`（問い `budget:cos_inputs:2026-12-10`）で `blocked` になり、`end=blocked`（受け入れ条件 1 の `end=achieved` を満たさない）。
  原因は下の『原因（attempt 3）』。直すには試行の daemon の予算の上限か guard の数え方を変える必要があり、この unit の範囲の外なので、result.json の
  `yield.plan_issue` で計画の問題を申告した。

## 原因（attempt 3）
試行の DB を試験の後始末の前に写して（`sqlite3` の `.backup`、Run c3）読んだ。
1. 02:43:38.734Z に判断 `pc/guard/budget`（効果 `open_escalation`、question_key `budget:cos_inputs:2026-12-10`、category `guard_budget`）。その前の判断は
   `create_root`（試行 2 の root、key `outcome:o1:2`、02:43:36.159Z）。判断は計 6 件で、controller の CoS 入力（`queue_cos_input`）は 2 件
   （`review_failed`・`checkpoint_pivot`）。
2. guard の判定 `task_ops::project_budget::exceeded` は `cos_inputs >= max_cos_inputs_per_day || chat_starts >= max_cos_inputs_per_day` で止める。
   `chat_starts` は案件の thread の chat run の起動数（`SqliteStore::project_chat_starts_between`）で、controller の CoS 入力だけでなく全ての CoS の chat run を数える。
3. 試行の案件の CoS の chat run は 02:43:38.226Z までに 10 件: 受信箱の一次対応 6、root の完了の要約 2、controller の CoS 入力 2。
   試行の daemon の config（`driver.py` の `write_config`）は `max_roots_per_day`・`max_usd_per_day` だけを書き、`max_cos_inputs_per_day` は既定の 10。
4. 10 件目の直後の tick で guard が効き、`pc/reach-record`（代役が `reach_record:` に答える）と `pc/achieved` に届かない。
- 実 LLM の C11 の 9b の経路でも、CoS の chat run は同じ事象（受信箱の項目・root の完了・CoS 入力）で起きるので、試行 2 の root の後に同じ guard で止まる見込み
  （未確認。実 LLM は流していない）。その場合も試行 2 の root の grader の判定は raw に残るが、試行は `end=blocked` で終わる。
- 1 日の上限を上げるのも、guard が数える chat run を変えるのも、実 LLM の試行の予算の安全の設定を変える（path class `budget` か、実 LLM の試行の config）。
  この unit の objective の範囲の外なので変えていない。driver から controller に wake を送る回避策も置いていない。

## 証拠（提出時の HEAD で実行。秒は command の壁時計）
| 条件 | command | 結果 |
|---|---|---|
| 0 | `git merge --no-edit celeris-wu/01M985CY47M9DDTT43VJNZPJYG/standin-e2e-b`、`git merge-base --is-ancestor celeris-wu/01M985CY47M9DDTT43VJNZPJYG/standin-e2e-b HEAD` | merge commit を作った（衝突なし）、ancestor の検査 exit 0 |
| 1 | `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <artifacts>/pivot-stub-c1`（stub の直しの前） | **exit 1**、195 秒。`end=blocked phase=blocked roots=failed wall=126`。rules `['pc/outcome-open', 'pc/review-failed/strategy-replan', 'pc/checkpoint/evaluate', 'pc/checkpoint/act']` |
| 1 | 同上（stub の直しの後、`<artifacts>/pivot-stub-c2`） | **exit 1**、134 秒。`end=blocked phase=blocked roots=failed,done wall=130 goal_grader=o1:reached`。rules `[…, 'pc/checkpoint/act', 'pc/review-failed/strategy-next', 'pc/guard/budget']`。assert の失敗は `end=blocked`（want achieved）の 1 件だけ |
| 1 | 同上（`<artifacts>/pivot-stub-c3`、試行の DB を写しながら） | **exit 1**、133 秒。c2 と同じ end・rules。試行 2 の root は 119.5 秒に現れた（`strategy_v2` の 88.9 秒の後） |
| 1 | 同上（commit「goal-loop standin-e2e-c: stub の reviewer が…」の後の HEAD、`<artifacts>/pivot-stub-c4`） | **exit 1**、140 秒。`end=blocked phase=blocked roots=failed,done wall=136 goal_grader=o1:reached`。c2・c3 と同じ rules |
| 2 | `bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <artifacts>/root-stub-c` | exit 0、51 秒。`end=achieved`、rules `['pc/outcome-open', 'pc/reach-record', 'pc/resume/question', 'pc/achieved']`、o1 reached |
| 2 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` | exit 0、4 秒（16 件 OK） |
| 2 | `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh` | exit 0、320 秒。最後の行 `test-real-llm-entry: OK` |

試行 1 の root の判定（Run c3）: criterion 0 は `not evaluated: a deterministic check failed`、criterion 1（command check `measure C11 o1 && check C11 o1`）は exit 1。

代役の op の行（Run c3 の `pivot-stub-c3/strategy-pivot-stub/summary.json`。`candidates`・`sha256`・`approval`・`runs` は省いた）:
- `{"step": "strategy_v1", "at": 5.0, "setup": true, "harness": "stub", "artifact": "strategy/c11-pilot/v1.json", "selected": ["raise-write-size"], ...}`
- `{"step": "stub_cos_v2", "at": 87.9, "utc": "2026-12-10T02:43:04Z", "root": "01M9EX8V8KAK2ES87TVHFCQPTX", "task": "01M9EXAEB8RAWW7NEEJNVQAYB2", "artifact": "strategy/c11-pilot/v2.json", "controller_decision": "01M9EXADRXS02F9T7D3F9W34S7"}`
- `{"step": "strategy_v2", "at": 88.9, "utc": "2026-12-10T02:43:05Z", "decision_id": "01M9EXAEPY7NC0MJ5DVFM9QHVQ", "option": "approve", "by": "human:pilot", "selected_from": "raise-write-size", "selected_to": "defer-dir-fsync"}`
- `{"step": "end", "at": 122.5, "end": "blocked", "phase": "blocked"}`
- `strategy_v2_unanswered`・`no_progress_answer`・`no_progress_unanswered`: 0 行（規則 1b の `pc/no-progress` は出ていない）
- `standin`: `{"counted_in_human_interventions": false, "answered": 1, "unanswered": 0, "answered_utc": ["2026-12-10T02:43:05Z"]}`

Run c2 も同じ op の並び（`stub_cos_v2` 87.9 秒、`strategy_v2` 88.9 秒、`end` 122.5 秒）。Run c1 は `stub_cos_v2` 86.9 秒、`strategy_v2` 87.9 秒、`end` 118.5 秒。

repo の検査（提出時の HEAD で実行）: `cargo fmt --all -- --check` exit 0、`bash scripts/dev/test-affected.sh` exit 0（262 秒、repo-health verdict=pass、doc.links・progress.index pass）、
`cargo clippy --workspace -- -D warnings` exit 0。

## この unit で変えたもの（attempt 3）
- `scripts/dev/long-horizon-pilot/stub_harness.py`: Review の分岐に `parent_evaluation_output` を足した。途中評価の run（request の
  `context.review.parent_checkpoint`）で trigger に反証（`refute:…`）があれば、`review.json` の `parent_evaluation` に `off_track`・`pivot`・root の候補の反証
  （参照は root の task）を書く。axes は request の事実から決める。Rust の E2E `goal_loop_impl_e2e_strategy_pivot.rs` の stub reviewer と同じ判断。
  - 守る不変条件: stub の C11 の 9b の経路で、途中評価の最終の記録が `checked` になり、規則 1d が replan（`checkpoint_pivot`）を選んで試行 2 の root に進む。
  - 既存の試験で検出できなかった理由: Rust の E2E は Rust の `StubReviewer` で `parent_evaluation` を書き、Python の stub を通らない。
    `test-strategy-root-stub.sh` と `test-real-llm-entry.sh` は途中評価を起こさない。`test-strategy-pivot-stub.sh` は c1 でこの欠けを `end=blocked` として検出した。
- ADR の付記 2026-12-10（unit standin-e2e-c）、この記録、runbook の節『pivot の再試行』の確認 1 の最後の項。
- 上限と費用の累計の数値（13.4151262 USD・46.5848738 USD・12 USD）は変えていない。

## これまでの attempt
- attempt 1（unit standin-e2e）: 試験・knob・台本の CoS を作った。試行 1 の後に `pc/guard/budget`（`budget:usd_unknown`）で止まった（起動しなかった reviewer の run を
  費用不明に数えた）。unit reviewer-zero-usage が直した。
- attempt 2（unit standin-e2e-b）: `pc/checkpoint/evaluate` の後に controller の tick が来ず `end=wall_limit`（300 秒）。unit eval-wake が直した。

## 未解決
1. （直した）予算の guard が試行の中の CoS の chat run 10 件で `budget:cos_inputs` を出し、試行 2 の root の到達の後に `pc/reach-record` へ進まなかった
   （上の『原因（attempt 3）』）。unit trial-cos-cap（ADR の付記 2026-12-10（unit trial-cos-cap）、記録 [trial-cos-cap.md](trial-cos-cap.md)）が提案の案 A で直した:
   `driver.py` の `--max-cos-inputs-per-day`（既定 30）を試行の daemon の `[project_controller.budget]` に書く。その後の `test-strategy-pivot-stub.sh` は
   exit 0（`end=achieved`、rules に `pc/guard/budget` が無い）。
2. 木の有効化（ADR の付記 2026-12-09（unit standin-e2e）の (1)）が実 LLM の C11 の root の run の振る舞いを変えるかは未確認（attempt 1 から変わらず）。
3. stub の reviewer は反証の trigger の無い途中評価には `parent_evaluation` を書かない（今までどおり `invalid` → escalate）。stub の他の経路で途中評価が要るかは未確認。

## 提案
計画の問題として申告した（result.json の `yield.plan_issue`）。選択肢:
- 案 A（推奨）: `driver.py` の `write_config` が試行の daemon（一時 DB）の `[project_controller.budget]` に `max_cos_inputs_per_day` を書く（例: 30）。
  実 LLM の試行の USD の上限（1 試行 6.0 USD）と壁時計の上限（7200 秒）は変わらない。実 LLM の試行の設定を変えるので、ADR の付記と runbook に書き、
  計画（planner）か人の決定を通す。その後に `test-strategy-pivot-stub.sh` を流し直す。
- 案 B: guard の `chat_starts` の数え方（受信箱の一次対応・root の完了の要約を CoS 入力の上限に数えるか）を crates で見直す。本番の controller の判断も変わる
  （path class `budget`）ので、ADR と人の決定が要る。
