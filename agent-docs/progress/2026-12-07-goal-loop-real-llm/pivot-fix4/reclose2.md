---
title: reclose2 — 記録 pivot-fix4.md に D8・atomic の返しの上限・skill 版 13 を足し、stub の手順と検査を提出時の HEAD で取り直す
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# reclose2（WU、pivot-fix4）

結論: task の記録 [pivot-fix4.md](../pivot-fix4.md) に段 atomret の 3 つの leaf（adr-atomic・fix-atomic・fix-skill3）を足した。返しの判断は
`run_settlement::task_run` の `settle_task_run_decisions` にあり、返した run は task の `max_retries` で数え、使い切れば人に質問する。`WorkerError` は置き換えない。
CoS の skill `cos-operator` は版 13。[runbook.md](../runbook.md) の『pivot の再試行』の返しの止まり方の 2 か所を付記 D8 に揃え、止める条件（op `rejected_unanswered` で Ctrl-C）は
変えていない。`docs/architecture-map.md` の「run の終わりの判断」の行に `settle_task_run_decisions` を足した（fix-atomic.md の提案）。code・skill・試験・script は
変えていない。実 LLM の run は起こしていない。本番に触れていない。基準は `$CELERIS_WU_BASE`。

## 変えたもの
- `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix4.md`:
  - front matter と完了日を 2026-12-12 にした。
  - 結論: atomic の返しを D8（task の retry、`max_retries` で数え、使い切ると `WorkerQuestion`）に直し、skill を版 13 にし、2 回目の final review の設計の判定
    （path class `lease`・`budget`）と段 atomret の 1 項を足した。
  - 直した owner: 付記を D1〜D8 にし、D8（adr-atomic）・D8（fix-atomic）・D6 版 13（fix-skill3）の 3 行を足した。D4・adr-note・fix-skill2 の行の atomic の文は
    「当時は」と D8 で直したことを書いた（履歴なので消していない）。
  - 再現の試験: `strategy_rewrite_approve_top_level_atomic_return_stops_at_max_retries`（直す前 `left: 6`・`right: 3`）、skill の D8 の assert（直す前
    `strategy_next.rs:640:13`）、直しと一緒に足した `strategy_rewrite_approve_atomic_` 2 件と、直す前の失敗の出典（fix-atomic.md・fix-skill3.md）。
  - stub の手順: reclose2 の結果と、stub の CoS の次の版の文書 task の `max_retries` を 0 から 2 にした理由（0 の対照は exit 1）。
  - 変更: 段 close2・atomret と reclose2 の commit の件名。leaf の記録の一覧に 4 つを足した。
  - runbook の節・実行したコマンドと結果・未解決事項・提案・本番への移行（下の 3 項）。
- `agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md`『pivot の再試行』:
  - 確認 1 の pivot-fix2 の (b) と 05:37Z の (a) の返しの文に、task の retry・文書 task の `max_retries`（CoS が値を書かなければ API の既定 2）・使い切ると人への質問を足した。
    (a) の skill を版 13 にした。
  - 「返しの上限の質問（付記 D8）にも、運用者の止める条件を足さない」1 項を足した（下の理由）。
  - 確認 4 の説明の 18 行目に「版 13 でも当たる」、12〜18 行目の説明を「skill 版 12 以降」にした。18 行のコマンドは変えていない。
- `docs/architecture-map.md`: 「run の終わりの判断」の行の `settle_task_run` の説明の後に「`settle_task_run_decisions` が atomic task の run の worker の決定の要求による保留と、
  文書の検査で返した承認の要求の retry（task の `max_retries` で数え、使い切れば質問。付記 pivot-fix4 D8）」を足した（1 行の説明の追記だけ）。
- この記録（新規）。

## runbook の止める条件を変えない理由と、足した 1 項
- 止める条件（op `rejected_unanswered` で Ctrl-C）を変えない理由: D8 は atomic の返しの数え方（task の `max_retries`）と使い切りの行き先（`WorkerQuestion`）を
  変えるだけで、`rejected` を作る場面（決定の要求の形・`needed_before` の指す先・key の重複の誤り）を変えない。文書の検査で落ちた要求は今どおり `rejected` を作らない。
- 足した 1 項（返しの上限の質問に止める条件を足さない）の理由: 代役の規則（`serve_strategy_v2`・`note_rejected`・`serve_no_progress`・`serve_reach_records`）は
  worker の質問に答えない。driver はこの質問を op に書かず、facts の `questions` は `feed_sources` の `project_controller:escalate:<project>:…` だけを写す
  （`driver.py` の `collect`）。運用者は driver の log でこの止まりを知れないので、止める条件を書けない。試行は 7200 秒の `wall_limit` で終わり、手順 7 の引き渡しに進む。
  driver に op を足すのは code の変更で、この WU の範囲の外（pivot-fix4.md の『提案』に書いた）。
- 18 行の確認を変えない理由: 18 行目の `grep -q '返されたかは' … strategy-review.md` は版 13 でも当たる（`grep -c` で 4 行）。D8 の code は task の branch に
  pivot-fix4 の他の直しと一緒に入るので、別の行は足していない。

## 記録から外した提案
- 「trigger の置き換えの正本を run_settlement に寄せる」（fix-key.md の提案）: atomic の返しは D8 で `run_settlement::task_run` の `settle_task_run_decisions` に、
  leaf の返しは D7 で `run_settlement::work_unit` の `return_to_writer` にある。task-core と `tree_units.rs` の atomic の返しの関数は fix-atomic が消した。
- 「owner 地図に `settle_task_run_decisions` を足す」（fix-atomic.md の提案）: この WU で足した。

## 提出時の HEAD の検査
2026-12-12 05:50Z〜06:02Z に、commit「pivot-fix4 reclose2: 記録 pivot-fix4.md に D8・atomic の返しの上限・skill 版 13 を足し、runbook の返しの止まり方を D8 に揃え、
owner 地図に settle_task_run_decisions を足す」の HEAD で流した（code は段 atomret の統合と同じ）。その後の commit「pivot-fix4 reclose2: 記録に提出時の HEAD の検査と
stub の手順の結果を書く」は pivot-fix4.md とこの記録だけを変え、その後に文書の検査・fmt・test-affected を流し直した（下の「結果の commit の後」）。
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/reclose2-stub"` → **exit 0**（05:50:10Z〜05:54:37Z、267 秒、launcher `exit=0 wall=267s`）。
  - 試行（C11 new seed 1）: `end=achieved`・phase `achieved`・root `failed`,`done`・wall 176 秒・goal_grader の o1 `reached`。
  - op `stub_v2_type_rejected`（131.6 秒）: shape `rejected_by_string`、version 2、key `strategy:c11-pilot:v2`、返しの 1 行は path `candidates[0].rejected_by`・期待・例を含む、
    `rejected_decisions` `[]`、`later_runs` 1（文書 task の `max_retries` 2 で返しが retry になった）。op `rejected_unanswered` 0 行。
  - op `stub_v2_check`: 検査 exit 1（path `candidates[0].rejected_by`）→ exit 0、同じ version・key、sha256 は書き直した別の値。op `strategy_v2`（132.7 秒）: 代役の approve 1 件。
  - op `stub_cos_v2_task`: status done、worker の run 3 本・reviewer 1 本、criterion 2 は `strategy_critic: ok (1 subject(s))`。
  - op `pause_after_end` status 200、op `drain` waited 2.0 秒・timed_out `[]`、op `runs_after_end` は `task_runs=0/13 chat_runs=0/10`、pilot-gate の gaps は `usd_missing` 0 を含め全て 0、
    `pilot-budget.json` の `stopped_by` null。出力の全文は run の成果物 `reclose2-stub.log`。
- `bash scripts/dev/test-affected.sh` → **exit 0**（184 秒）。「試験対象の変更なし（docs のみ等）」。repo health `verdict=pass`・`fail_grade=0`・`new=0`・`worsened=3`・`existing=706`、
  health の道具の試験 `Ran 126 tests`・OK、`repo_health_gate: all checks passed`。
- `cargo nextest run -p task-core -p task-ops -p task-dispatch -p task-api -p task-worker -p celerisctl --status-level pass -E 'test(/strategy_rewrite_/)'` → **exit 0**（111 秒）、
  `28 tests run: 28 passed, 6938 skipped`。`strategy_rewrite_approve_top_level_atomic_return_stops_at_max_retries`（1.083 秒）・`strategy_rewrite_approve_atomic_settlement_retries_then_asks`・
  `strategy_rewrite_approve_atomic_worker_error_not_replaced`・`strategy_rewrite_approve_leaf_returned_request_retries_the_unit_then_valid_v2_holds_it`（2.409 秒）・
  `strategy_rewrite_approve_leaf_settlement_replaces_only_the_completion`・`strategy_rewrite_skill_returned_known_by_check` を含む。
- `cd scripts/dev/long-horizon-pilot && python3 -m unittest -k strategy_rewrite test_driver_usage test_stub_cos` → **exit 0**、`Ran 19 tests`・OK。
- `cargo clippy --workspace -- -D warnings` → **exit 0**（68 秒）。`cargo fmt --all -- --check` → **exit 0**。
- 文書の検査 5 つ（`check-doc-links.sh`・`check-adr-numbers.sh`・`progress-index.sh --check`・`check-doc-layout.sh scripts/dev/docs-layout.tsv`・`check-human-text.py`）→ 5 つとも **exit 0**。
- runbook の確認 4 の 18 行（repo を手元、branch 名を `HEAD` に替えて）→ 18 行とも `ok`。
- 禁止の path: task の最初の commit の親と HEAD の `git diff --name-only` → 0 行。`git merge-base HEAD celeris/01M985CY47M9DDTT43VJNZPJYG` との `git diff --quiet` → exit 0。
- 範囲 `sh "$CELERIS_WU_SCOPE_PATHS"` → `docs/architecture-map.md`・`pivot-fix4.md`・`pivot-fix4/reclose2.md`・`runbook.md` の 4 つだけ。

### 結果の commit の後
commit「pivot-fix4 reclose2: 記録に提出時の HEAD の検査と stub の手順の結果を書く」の後に、文書の検査 5 つ・`cargo fmt --all -- --check`・
`bash scripts/dev/test-affected.sh`・範囲 `sh "$CELERIS_WU_SCOPE_PATHS"` を流し直し、上と同じ結果（全て exit 0、範囲は同じ 4 path）だった。code は変えていないので、
stub の手順・nextest・Python の試験・clippy は流し直していない。

## commit
- pivot-fix4 reclose2: 記録 pivot-fix4.md に D8・atomic の返しの上限・skill 版 13 を足し、runbook の返しの止まり方を D8 に揃え、owner 地図に settle_task_run_decisions を足す
- pivot-fix4 reclose2: 記録に提出時の HEAD の検査と stub の手順の結果を書く

## 未解決事項
- [pivot-fix4.md](../pivot-fix4.md) の『未解決事項』のとおり。

## 提案
- [pivot-fix4.md](../pivot-fix4.md) の『提案』のとおり。
