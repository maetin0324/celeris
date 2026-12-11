---
title: adr — 試行 2 の v2 の文書 task が harness doc で振り分け不能になった理由の確認（計画の (b) では直らないので plan_issue）
tasks: [01M9GYPX19NPZQDVTP1KNT8RF6]
status: done
completed: 2026-12-10
updated: 2026-12-10
---
# adr（WU、pivot-fix3）

結論: 試行 2（seed 2、raw の `facts/<trial>.json` と `ops/<trial>.json` のうち seed 2 の file）の v2 の文書 task が振り分けられなかった原因は、task の genre（＝ matching の harness）が `doc` で、
pilot の組織に `doc` を受けるノードが無いことだった。matching は parent・project_id・repos を読まない。したがって同じ body に
`"parent":"<root>"` を足しても harness は `doc` のままで、振り分け先は無い（unroutable）。計画の (b)（422 `project_cos_task_needs_project`）と
(c)（project_id・repos の編集での振り分け直し）では試行 2 の止まり方は直らない。このため ADR の付記 pivot-fix3 は書かず、plan_issue を返した。

計画 v2 の D2(ii)・D3 で直す。leaf adr-b が ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-10（pivot-fix3）に決め直した: 案件の CoS の task.create は、作る task を dispatcher と同じ `task_ops::matching` に掛けて `Unroutable` なら 422 `project_cos_task_unroutable` で書いた run に返す（D2(ii)。parent も project_id も無い要求は D2(i) の 422 `project_cos_task_needs_project`）。unroutable で blocked の task は、どの欄の編集でも編集後の task で matching を引き直し、`Unroutable` でなければ ready に戻す（D3）。この記録の下の事実の節は leaf adr が書いたままにした。

基準は `$CELERIS_WU_BASE`（task の branch の先端）。code・skill・control-ts・scripts は変えていない。実 LLM は流していない。本番に触れていない。

## raw から読めた事実（/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261210T1738Z）
- seed 2 の `facts/<trial>.json` の roots: daemon が作った `o1:1`（review 3 回で failed）と、CoS が作った logical_id `None:1`（created_at 281 秒、
  statuses `ready → blocked`）。後者が文書 task 01M9GQPR2MNY5XFCY1M33A3PD1。parent を持たないので root として数えられている。
- seed 2 の `ops/<trial>.json` の `reviews` に root 01M9GQPR2MNY5XFCY1M33A3PD1（verdict 0 件）。CoS の操作の拒否は 1 件（cos_ops_rejected 1）。
- 未確認: CoS の task.create の body の全文（genre・role・parent・project_id の値）、拒否 1 件の code、unroutable の質問の本文、
  試行の `--llm-config` の TOML の中身（`[[harnesses]]`・`[[genres]]` を含むか）。raw に無い。
- 比べた試行（pivot-fix2 の前、`real-llm-pivot-stopped-20261210T0557Z`、seed 1 の 1 試行）: roots は `o1:1` だけで、op
  `strategy_v2_unanswered`（at 371.6 秒、decision 01M9F8TAQWG39TTHRN0Z2JRFVX）がある。v2 の文書 task は root の子として作られ、
  走って決定 `strategy-approve-v2` を出した。その task の genre は raw に無い（未確認）。

## harness が doc に決まった理由（code）
1. dispatcher は ready の task ごとに `task_ops::matching::decide` を呼ぶ（`crates/task-dispatch/src/dispatcher/dispatch_run.rs:1488`）。
   `Assignment::Unroutable` なら質問を立てて `Trigger::Unroutable` で blocked にする（同 `:1530`）。reason `"unroutable"` を作るのはここだけ。
2. `decide`（`crates/task-ops/src/matching.rs:73`）が読む task の欄は `assignee`・`genre`・`skills`・`workspace` だけ。
   harness は `matching_harness`（同 `:83` → `crates/task-core/src/matching_candidates.rs:15-21`）で、`task.genre` そのもの。
   `task.harness_id`・`project_id`・`repos`・`parent_id` は読まない。
3. 候補は `accepts`（`matching_candidates.rs:38-66`）→ `EffectiveProfile::allows_harness`（`crates/task-core/src/profile.rs:295-297`、
   `harnesses_allowed` に harness があるか）。候補が無ければ `Unroutable`（`matching.rs:127`）。
4. pilot の組織は `secretary`（根、候補にしない: `matching_candidates.rs` の `is_root`）と profile の無い `pilot-delivery` だけ
   （`scripts/dev/long-horizon-pilot/driver.py:928-930`）。`harnesses_allowed` が空なので、組み込みでない genre を持つ task はどれも振り分けられない。
5. task の genre は作成時に `spec.genre` → `spec.role` から一意に引ける分野 → `assignee` のノードの分野、の順で決まる
   （`crates/task-ops/src/add.rs:617-625`、`:862`）。親からは継がない。`[[genres]]` が空なら知らない genre を検証しない（`add.rs:581`）。
   driver の config（`write_config`）は `[[genres]]`・`[[harnesses]]` を書かない。CoS の起票の経路（`crates/task-api/src/cos/ops/tasks.rs:109-121`）も
   genre を足さない。したがって genre `doc` は CoS の body の `genre`（または `--llm-config` が分野を持つなら role からの導出。未確認）から来た。
6. 案件・repo の検査は genre `doc` の task を止めない: `missing_repository_reason`（`crates/task-ops/src/repo_requirement.rs:43`）は genre `coding` か
   objective・条件の repo の字句のときだけ理由を返す（呼び出しは `crates/task-api/src/handlers/tasks.rs:607`）。

## parent に root を書いた形の harness と振り分け先
- project_id は `spec.project_id` のまま（`add.rs:864`）。親から継がない。repos は project_id があるときだけ親 → primary の順で継ぐ
  （`add.rs:291-326`）。genre は上の 5 のとおり親から継がない。
- よって同じ body に `"parent":"<root>"` を足した形でも、harness は `doc`、振り分け先は無い（`Unroutable`）。`"project_id"` を足しても同じ。
- pivot-fix2 の前の試行で v2 の文書 task が走ったのは parent が root だったからではなく、その task の genre が無いか組み込みだったため、と code からは読める
  （genre の値は raw に無く未確認）。

## 計画の (b)・(c) が試行 2 を直さない理由
- D2（project_id の無い task.create を 422 `project_cos_task_needs_project`）: CoS が parent か project_id を足して送り直しても、genre `doc` が残れば
  同じく unroutable になる。
- D3（project_id・repos・harness の編集で振り分け直す）: matching は project_id・repos・`harness_id` を読まないので、振り分け直しても結果は同じ
  `Unroutable`。genre は編集の API で変えられない（`crates/task-ops/src/edit.rs:363` の注記。`harness` の編集は `task.harness_id` を変える: `edit.rs:306`）。
  試行 2 の CoS の project_id・repos の編集は、振り分け直しがあっても task を動かせなかった。
- 推定（未確認）: 拒否 1 件は `project_controller_owns_launch`（`crates/task-api/src/cos/goal_guard.rs:280-291`、parent が無く project_id がある
  task.create を controller が enabled の案件で断る）で、CoS が project_id を外して送り直した可能性がある。拒否の code は raw に無い。

## 実行した command
- `python3 -I -c '<facts と ops の json を読む>'`（試行 2・0557Z の試行の roots・ops・reviews）: exit 0。上の raw の事実。
- `grep -n` / `sed -n`（`matching.rs`・`matching_candidates.rs`・`profile.rs`・`dispatch_run.rs`・`add.rs`・`edit.rs`・`goal_guard.rs`・
  `handlers/tasks.rs`・`repo_requirement.rs`・`driver.py`）: exit 0。上の file:line。
- `grep -n '\[\[harnesses\]\]\|\[\[genres\]\]\|\[\[roles\]\]' scripts/dev/long-horizon-pilot/driver.py`: 0 件。
- `sh scripts/dev/progress-index.sh --check`（提出時の HEAD で実行）: exit 0（初回は trial の id を hex のまま書いて exit 1。seed の番号に書き直した）。
- repo の検査（test-affected・clippy・fmt）は流していない（code を変えていない）。

## 未解決事項
- 計画の D2・D3 を直す前に、試行 2 の止まり方（組織に受け手の無い genre を CoS が付けた）への直し方を planner が決め直す。返した plan_issue に案を書いた。
- 未確認の事実（CoS の body、拒否の code、`--llm-config` の中身）は raw に無い。

## 提案
- 振り分けの原因の owner は matching（genre と組織）である。案件の CoS の task.create で、作る task の `matching::decide` が `Unroutable` なら
  422（例 code `project_cos_task_unroutable`）で書いた run に返し、task を作らず rejected の監査を残す（作成時に同じ純粋関数で判定する）。
- skill strategy-review の次の版の起票の手順に「genre を書かない（root と同じ扱いにする）」と書く。
- 振り分け直しの条件は matching が読む欄（`assignee`・`workspace`・`skills`。genre を編集できるようにするならそれも）に合わせる。
