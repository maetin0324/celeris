# 2026-12-16 提案ゼロを正常とし、目的ごとに CoS が採否・継続・終了を判断し、採否と実行認可を分ける

状態: 採用（task 01M9YC2H3QCA38P82CNKFFED7C、unit adr。実装は同じ task の unit proposal-path・objective-ledger・authz-split・
question-digest・skills-v15 が行う。設計の review の advisory 5 件（2026-12-16T03:14Z の CoS のコメント）への答えは「advisory への答え」の節）

関係: [ADR-0128](0128-docs-layout.md) D3（進捗の「提案」節）、[ADR-0009](0009-proposal-adoption-and-phase-closure.md)（提案の採否）、
[ADR 2026-10-15-root-done-cos-summary](2026-10-15-root-done-cos-summary.md)（root の完了のまとめ）、[ADR-0038](0038-milestone-review-dialogue.md)
（途中目標レビューの「次の提案」）、[ADR-0040](0040-self-improvement-deploy.md)・[ADR-0041](0041-self-improvement-loop-hardening.md)（自己改善）、
[ADR 2026-11-04-project-controller](2026-11-04-project-controller.md) D5・D8・D12・I13、[ADR 2026-12-06-goal-loop-controller-holder](2026-12-06-goal-loop-controller-holder.md)、
[ADR 2026-11-11-cos-standing-context](2026-11-11-cos-standing-context.md)（authority grant）、[ADR 2026-10-27-api-principals](2026-10-27-api-principals.md)、
[ADR 2026-11-12-cos-triage-scope](2026-11-12-cos-triage-scope.md) D2（`to = operator`）、[ADR 2026-11-12-discord-person-or-operator](2026-11-12-discord-person-or-operator.md)、
[ADR 2026-11-11-cos-fallback-timing](2026-11-11-cos-fallback-timing.md) D1、[ADR 2026-11-11-cos-skill-sync](2026-11-11-cos-skill-sync.md) D3、
[ADR 2026-10-27-task-idempotency-keys](2026-10-27-task-idempotency-keys.md)、[ADR 2026-11-21-strategy-evidence-contract](2026-11-21-strategy-evidence-contract.md)、
[ADR 2026-11-22-strategy-review-critic](2026-11-22-strategy-review-critic.md)、[ADR 2026-10-11-breaking-changes-by-default](2026-10-11-breaking-changes-by-default.md)。

## 背景

2026-12-13〜15 に、NFS 上の git の停止と reviewer の基盤の失敗から、進捗の「提案」→ root の完了のまとめ →「起票するか」の問い →
人の「起票」→ 新しい root の「提案」… という連鎖が続いた。先行 unit の記録（`agent-docs/progress/2026-12-16-objective-decision-loop/path-table.md`・
`timeline.md`、fixture `crates/task-api/tests/fixtures/decision_loop/timeline-2026-12-13-15.json`）から分かった事実:

- 提案が「起票するか」の問いに変わる最初の場所は root の完了のまとめの指示文 `COS_INSTRUCTION`
  （`crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs`）で、「人が次にやること（…提案・follow-up）」を書かせ、同じ run での task の
  変更を禁じる。CoS は採否を決められず、人の作業として書くしかない。この文は triage を通らず Discord に即時に送られる。
- 人が「起票する」と答えると CoS は `task.create` を `instructed_by` で通す。起票 API は採否・目的・予算を検査しない（`task.create` は
  `goal_guard::action_class_of` に無く、`authority_gate` を素通りする。controller が `enabled` の案件の root だけ断る）。
- 提案ゼロは例外になっている（12/13〜16 の進捗 28 file すべてに「提案」の中身がある）。完了のまとめは未達を落とす（書式 guide の見出し
  `## 未解決` と code が探す `## 未解決事項` が一致しない。28 file 中 18 file が落ちる）。
- 12-13 04:44Z〜12-16 02:49Z に、人の決定の取り次ぎ 14 通（うち 12 通が起票）で 28 task が起票された。明示の問いは 11 件以上。
  同じ root の完了の知らせが 2 回届いた task が 6 件、同じ問いが 2 回出た task が 2 件。費用は list price 換算で 2 連鎖 379 USD。
- `followups.json` → `draft` の root → 受信箱の `InboxKind::DraftAccept`（「下書きの受け入れ」）は、提案を人の TODO に変える同じ経路。
  `report.kind = proposal` は直接は変えない（通知にも受信箱にも出ない）。途中目標レビューの「次の提案」（ADR-0038）は起動の経路が無い。
- `to = operator` の件は経路の行だけで誰にも送られないが、元の待ちは `GET /api/v1/inbox` に出続け、外部の運用者の台本が 60 秒ごとに
  全ての件を拾う。CoS が判断中の件・CoS が答える件・Discord に送った件が運用者からも人に届きうる。

人の依頼（2026-12-16 chat seq 5680）は、通知の抑制だけでは達成としない。CoS が目的ごとに採否・継続・終了を判断し、人には必要な質問だけが
必要な欄を揃えて届き、人限定の操作は CoS の credential で通らないこと。追加課金・本番の変更・他 task の取り消し・grant の追加と拡張はしない。

## 決定

各 D に「owner」「再利用」「撤去」「試験の接頭辞」を書く。試験は直す前の code で落ちる回帰試験を各 unit が足す。

### D1 提案ゼロを正常とし、root の完了に達成条件・証拠・未達点を残す（unit proposal-path）

- 進捗の「提案」節は、CoS の判断（D2）の材料であって、人の TODO・後続 root・「起票するか」の問いにしない。「提案」は無ければ
  `なし` と書く（`CLAUDE.md` の「提案」欄と `agent-docs/guides/progress-files.md` にその文を足す）。提案を書くときは、どの目的
  （D2 の `objective_key`。無ければ元の障害か受け入れ条件の番号）に対するものかを 1 行目に書く。
- 完了のまとめの事実（`task_ops::root_done` の facts、`root_done.rs:308-378`）は、受け入れ条件ごとに「番号・条件の文・合否・証拠
  （check の種類と出力の要点、reviewer の verdict の 1 行目）」を出し、未達点として「不合格の条件」と「未解決事項の節の中身」を出す。
  「提案: あり/なし」の 1 行は、提案の本文（番号と 1 行目）に替える。書式 guide の見出しは `## 未解決` を `## 未解決事項` に直し
  （code が探す見出しに合わせる。ADR-0128 D3 の見出しと同じ）、code は 1 つの見出しだけを探す（2 つを探す互換の分岐を置かない）。
- `COS_INSTRUCTION` の (4)「人が次にやること（本番への移行・未解決事項・提案・follow-up）」は「達成条件ごとの達成と未達・証拠・未達点。
  提案と未達点は目的ごとの判断（D2 の `objective.decide`）として記録する。人の TODO・『起票するか』の問いを書かない」に替える。
  「task や組織は変更しないこと」は「変更は `objective.decide` と、その記録を `basis` に持つ操作だけ」に替える（D2・D4）。
  同じ run で判断まで済ませ、新しい run・新しい wake の種類は足さない。
- `followups.json`（`task_ops::followup`・`task_dispatch::dispatcher::followups`）は「人が後続の起票を頼んだ場合」の経路に限る（prompt の
  文のとおり）。daemon は、その run の task に `instructed_by` つきの人の依頼（task の `human_request` の comment か、親の `objective`
  の文に「後続を起票」の指示）が無ければ下書きを作らず、提案として D2 の材料に写す（`root_done` の facts の「提案」に `followups.json`
  の件名を足す）。`InboxKind::DraftAccept`（`task_ops::human_inbox`）は人が頼んだ下書きだけに出る。`report.kind = proposal`
  （`task_dispatch::reports`）は変えない（人には届かず、部署のまとめとして CoS の triage に届く経路は D2 の材料として正しい）。
- 途中目標レビューの「次の提案」（ADR-0038、`crates/task-worker/src/preamble.rs:1234-1244`・`crates/task-worker/src/result_report.rs:44`）は
  起動の経路が無い残骸なので、この unit が指示文と読み取りを消す（ADR-0038 に付記）。提案が人の TODO になる経路ではない。
- ADR-0128 D3・ADR 2026-10-15-root-done-cos-summary・ADR-0009 への付記は、この unit が同じ commit で書く（advisory 5）。
- owner: `task_ops::root_done`（facts）、`task_dispatch::dispatcher::cos_chat::root_done`（指示文）、`task_ops::followup`・
  `task_dispatch::dispatcher::followups`（下書き）、`CLAUDE.md`・`agent-docs/guides/progress-files.md`。
- 再利用: `root_done::progress_sections`、`root_done_probe` の進捗の探し方、`followup.rs` の重複の抑止、`InboxKind::DraftAccept`。
- 撤去: `COS_INSTRUCTION` の (4) の文、「提案: あり/なし」の行、書式 guide の `## 未解決`、ADR-0038 の指示文と読み取りの関数、
  `followups.json` の無条件の下書き化。
- 試験の接頭辞: `decision_loop_root_done_`（facts に条件の文と証拠が出る、提案ゼロで facts が「提案: なし」になり問いの文が無い、
  人の依頼の無い `followups.json` が下書きにならない、ADR-0038 の経路が無い）。

### D2 目的ごとの判断の記録（unit objective-ledger）

- 目的の単位は `objective_key`: Roadmap の Outcome に結び付く root なら `outcome:<outcome id>`、障害から始まる件は
  `incident:<署名>`（D2 の指紋の規則）、どちらでもない人の依頼は `goal:<root task id の先頭 12 字>`。形は
  `^(outcome|incident|goal):[A-Za-z0-9-]{1,64}$` で store が検査する。同じ案件の開いている目的（最後の判断が `close`・`reject` でない鍵）
  は完了のまとめの facts に一覧で出し、CoS は既存の鍵を使う。
- 案件 CoS は root の完了のまとめの run で、目的ごとに `objective.decide` を 1 件以上記録する。種類は `integrate`（既存の task に統合。
  `refs` に task id、同じ run で `task.comment` を書く）・`adopt`（起票を認める。D4 の `basis` になる）・`hold`（条件付き保留。
  `reevaluate_when` 必須）・`reject`（棄却。理由必須）・`close`（目的の達成で終了。達成条件と証拠の参照必須）。
  各行に `reason`（理由）と `reevaluate_when`（再評価条件。`{"kind":"fingerprint"|"evidence"|"deadline","value":…}`。`hold` 以外は任意）を持つ。
- 保存先は `project_controller_decisions`（migration 0112）ではなく、新しい追記専用の表 `objective_decisions`（次の migration 番号。
  unit が main の最後の番号の次を取る）。理由: (1) 0112 の行は TS の controller の proposal・validation・effect・`based_on_revision`・
  `snapshot_sha256`・`request_sha256` を必須に持ち、CoS の判断はどれも持たない。(2) `task_ops::project_budget::usage_on_day` は 0112 の行を
  走査して `create_root`・`queue_cos_input` を数え、runaway guard（`max_no_progress_decisions`・`max_same_failure_repeats`・`pc/invalid:*`）は
  判断の連続を数える。CoS の `hold` を同じ表に書くと no-progress に数えられ、`adopt` の効果は controller の起票と二重に数えられる。
  (3) `GET /api/v1/projects/{id}/controller/decisions`（controller view）は controller の判断だけを前提に読む。(4) 状態行が無い・`off`
  の案件（I13）には controller が無いが、目的ごとの判断は要る。共有すると (2)(3) の読み方に「CoS の行を除く」分岐が要り、
  `dual_source_of_truth` と `local_hook_in_shared_interface` になる。`ProjectAction` に種類は足さない。
- 表の列: `id`、`project_id`、`objective_key`、`kind`、`reason`、`reevaluate_when`（JSON か NULL）、`refs`（JSON: task id・提案の指紋・
  root_done の鍵）、`fingerprints`（JSON: この判断が答えた同一事象の指紋）、`decided_by`（認証済みの主体）、`thread_id`、`run_id`、
  `human_epoch`（読んだ値の写し。増やさない）、`created_at`。UPDATE・DELETE は store に無い（`events-append-only` と同じ扱い）。
  読み取りは `task_ops::objective_ledger`（純粋関数: 鍵ごとの最後の判断、開いている目的、指紋の照合）が持つ。
- 統括 CoS（kind `general` の thread）の判断も同じ表に書く。`project_id` は root の案件（完了のまとめの task から決まる。
  `root_done.rs:235-272` が置き先の thread を決めるのと同じ材料）。controller の状態行の有無・mode は読まない。
- `human_epoch` は増やさない（CoS の操作は `task_api::human_epoch` を通らない。人の HTTP の操作だけが増やす）。
- 提案ゼロでも、facts に不合格の条件・未解決事項・障害（`incident`）があれば、CoS は `adopt`（調査か再計画の root。D4 の門を通る）か
  `hold` を記録する。達成（全条件が合格で未解決事項なし）なら `close` を記録し、後続の task も人への問いも作らない。
  新しい wake の種類は足さない。controller が `enabled` の案件は既存の `project_wake` の `RootDone` が controller を起こし、
  controller の判断（`ProjectAction`）が root を起票する（この表には CoS の `objective.decide` が残り、controller の行は 0112 に残る）。
- 同一事象の指紋は既存の鍵を使う: task は冪等キー（ADR 2026-10-27-task-idempotency-keys）、失敗は
  `task_ops::project_budget::failure_signature(kind, reason)`、健全性は `task_ops::health_debt` の fingerprint、root の完了の再送は
  `root_done::summary_key` の task id の部分（`root_done:<task id>`。seq を含めない）、進捗の提案は `proposal:<task id の先頭 12 字>:p<番号>`
  （fixture と同じ規則。`task_ops::objective_ledger::fingerprint_of` が組み立てる）。新しい鍵の仕組みは作らない。
- 同じ指紋の再送（root の reopen 後の再完了、同じ提案の再掲、同じ失敗の署名）は、最後の判断が `close`・`reject`・`hold` なら
  再起票も再質問もしない: 完了のまとめの facts に「判断済み: <鍵> <種類> <理由>」を出し、受信箱の件は `task_ops::triage_match` に候補
  `objective_decided`（`DraftAccept`・決定・失敗の件に付く）を足して CoS が同じ理由で閉じる。`hold` の `reevaluate_when` に当たる出来事
  （`fingerprint` の一致、`evidence` の新しい証拠（違う指紋の失敗・新しい障害）、`deadline` の到来）だけが再評価を起こし、
  CoS は `adopt` か `reject` を記録する。人に問い直さない。
- owner: `task_core::store::objective_decisions`（表と書き込み）、`task_ops::objective_ledger`（読み取りと指紋）、
  `task_api::cos::ops::projects`（操作 `objective.decide`。監査は既存の `cos_operations` と同じ transaction）。
- 再利用: `project_wake`（wake は既存の種類）、`failure_signature`、`health_debt` の fingerprint、`root_done::summary_key`、
  `triage_match` の候補、`task.comment`。
- 撤去: 無し（置き換える旧い仕組みは無い。完了のまとめの「提案: あり」の行は D1 が消す）。
- 試験の接頭辞: `decision_loop_objective_`（5 種類の記録と必須欄、追記専用、`human_epoch` 不変、提案ゼロ + 未達で `adopt`/`hold` が
  要る・達成で `close` の後に起票も問いも無い、同じ指紋の再送で再起票も再質問も無い、`hold` の再評価条件に当たる新しい証拠で再評価、
  0112 の行数と `project_budget::usage_on_day` の数が変わらない）。

### D3 自己改善の累計費用・試行数・同時実行枠（unit objective-ledger）

- 「予算の内か」の述語の唯一の owner は `task_ops::project_budget`。新しい関数 `self_improvement_within(store, limits, project_id, now)`
  が、案件の累計（日で切らない。root を替えても戻らない）を数えて `Within` か `Exceeded(kind)` を返す。数えるもの: 累計費用は案件の
  全 run の `usage_json` の換算（`budget_cost` と同じ。費用不明の run が 1 件でもあれば `UsdUnknown` で止める。`budget-unknown-cost-stops`）、
  試行数は `objective_decisions` の `adopt` の行数、同時実行枠は案件の終端でない root のうち `basis` が `adopt` の判断を指すものの数。
- 上限の値の正本は config の 1 か所: `[project_controller.budget]` に `self_improvement_max_usd_total`・`self_improvement_max_attempts`・
  `self_improvement_max_concurrent` を足し、`BudgetLimits` に写す（既存の `max_usd_per_day_micros` と同じ経路）。Outcome は目的の状態で
  予算ではないので使わない。grant の回数の予算（`AuthorityGrant.budget`・`consumed`）は「その許可を何回使えるか」で、累計の上限とは別の
  軸: grant が生きていても D3 の述語が `Exceeded` なら起票は通らず、述語が `Within` でも grant か `instructed_by` が無ければ通らない（D4）。
  欄が無い（未設定）ときの述語は `Exceeded(CapUnset)`（人が値を書くまで CoS の自己改善の起票は通らない。`instructed_by` の起票は通る）。
- 上限の値は人が決める（この ADR では決めない）。案: (a) 累計 150 USD・30 試行・同時 2（12/13〜15 の 3 日間で 2 連鎖が list price 換算
  379 USD・25 task を使った実績の半分）、(b) 累計 300 USD・60 試行・同時 3（実績と同程度）、(c) 費用の上限を置かず試行数と同時実行枠だけ。
  人が config に書く手順は D8。「空き枠を埋める仕事を作らない」: 述語は判定だけで、`Within` のときに wake・起票・提案の生成を起こす経路は
  無い（起票は D2 の `adopt` の判断が先にあるときだけ）。
- 研究を遅らせる影響と改善の価値の比べ方: 統括 CoS が `adopt` を記録するときの `reason` に、(1) 止まっている研究の task（案件の
  `blocked`・`waiting` の root の数と、この改善が解く待ちの id）、(2) 改善が解く障害の指紋と再発の回数、(3) 見込みの費用（同種の task の
  `usage_json` の中央値）を書く。facts がこの 3 つを出す（D1 の facts に「案件の待ち」と「同じ署名の失敗の回数」を足す）。判定の規則は skill
  （D6）に書き、code は材料を出すだけにする（dispatcher に LLM の判断を入れない）。
- owner: `task_ops::project_budget`（述語）、`crates/celeris/src/config/project_controller.rs`（欄）。
- 再利用: `budget_cost`・`project_run_usage_between`・`BudgetLimits`・`AuthorityGrant.budget`。
- 撤去: 無し。
- 試験の接頭辞: `decision_loop_budget_`（累計が root をまたいで減らない、`UsdUnknown` で止まる、未設定で `CapUnset`、`Within` でも
  wake・起票が起きない、同時実行枠の数え方）。

### D4 採否と実行認可の分離（unit authz-split）

- 門は `task_api::cos::goal_guard` の 1 か所。`check` の `"task.create" if !present(parent)` の分岐を延ばし、`instructed_by` の無い起票は
  (1) `basis` が同じ案件の `adopt` の `objective_decisions` の行を指すこと（D2 の記録を `task_ops::objective_ledger` で読む）、
  (2) `task_ops::project_budget::self_improvement_within` が `Within` であること、を要る。goal_guard は予算を数えず、述語と記録を呼ぶだけ。
  `PROJECT_CONTROLLER_OWNS_LAUNCH`（controller が `enabled`）はそのまま。`task.accept`（下書きを始める）も同じ分岐に入れる。
- 人限定の操作の判定は main の 3 か所（`cos/ops/admin.rs` の `EXCLUDED`（path ごと。CoS は呼べない）、`goal_guard::authority_gate`
  （`ActionClass` ごと。人の発言の引用か grant で通る）、`handlers/authority.rs` の `AUTHORITY_HUMAN_ONLY`（grant の発行・却下・精算は人の
  token の主体だけ））のうち、延ばすのは `authority_gate` だけ。`action_class_of` に `task.create`（root。`parent` なし）と `task.accept`
  を `ActionClass::LaunchRoot` で足す。4 か所目は作らない。人の依頼の「人限定の操作・権限と予算の拡張・本番設定・昇格・外部公開・重要な
  方針変更」は、`EXCLUDED` の `human_only`（config の書き戻し、routing の enforce、Roadmap の版、Outcome の記録、grant の発行、script の
  承認）と `authority_gate` の `Production`・`ExternalPublish`・`ApiAuthorization`・`Destructive` の分類で既に断られる。この unit は
  それらを表にした 1 本の試験（`decision_loop_authz_human_only_table`）で、各操作が CoS の主体で 403/422 になることを確かめる。
  表に無い操作が見つかれば、`EXCLUDED` か `action_class_of` のどちらか（path 固定なら前者、案件の中の操作なら後者）に足す。
- I13 の変更: `authority_gate` の対象の案件は、thread の種類と controller の mode ではなく、操作の対象から決める（`task.create` は body の
  `project_id`、task の操作は task の案件、案件の操作は path の id、どれも無ければ thread の案件）。`autonomous_project` を
  `target_project` に替え、controller の mode を読まない。これで統括 CoS の thread からの起票と、状態行が無い・`off` の案件の起票も
  同じ門を通る。対象の案件が決まらない操作（組織の操作など）は今までどおり門の外。ADR 2026-11-04-project-controller の I13 は
  「状態行が無い・`off` の案件と統括 CoS は従来の gate のまま」から「対象の案件が決まる操作は mode によらず門を通る」に付記で改める
  （試験 `project_cos_refuses_production` は対象の案件の決め方に合わせて直す。弱めない）。
- 拒否は認証済み token の主体で決める（`api-principal-from-token`）: CoS の主体（`cos:<thread>`）は上の規則、人の token の主体は
  `/api/v1/tasks` の起票をそのまま通す（今までどおり）。「過去の推奨クリックを委任と推定しない」: `authority_use` が読むのは
  authority ledger の生きている grant だけで、受信箱の答え（推奨の選択を含む）・`DraftAccept` の「受け入れて始める」は grant にならない。
  `instructed_by` は同じ thread の人の発言 1 件を指し、別の件の答えを引けない（既存の確かめのまま）。
- owner: `task_api::cos::goal_guard`（`check`・`action_class_of`・`target_project`）。`task_api::cos::operations` の検査の順
  （`EXCLUDED` → `human_only` → `goal_guard::check` → `authority_gate` → 実行）は変えない。
- 再利用: `ActionClass::LaunchRoot`（既存。controller の起票と mode の昇格が使う）、`authority_use`・`authority_audit_record`、`basis` の
  欄（`cos/inbox.rs` の `answers_wait` と同じ形）。
- 撤去: `autonomous_project`（controller の mode で門の内外を決める関数）、I13 の文。
- 試験の接頭辞: `decision_loop_authz_`（`basis` 無しの起票が 422、`adopt` の `basis` + `Within` で通る、`Exceeded` で 422、
  統括 thread からの起票も門を通る、人の token は通る、受信箱の推奨の答えを `instructed_by` に引けない、人限定の表）。

### D5 人への質問の必須欄・日次の集約と即時・二重転送の防止（unit question-digest）

- `EscalationPacket`（`task_api::cos::inbox`）を延ばす: `to = human` のとき `background`（経緯と根拠）・`on_answer`（答えた後の動き）を
  必須にし、`objective_key`（目的。D2 の鍵）・`decide_now_reason`（今人が決める理由）・`consequence`（選択で変わる結果。`options[]` ごと）・
  `deadline_at`（期限）・`on_no_answer`（無回答時: `hold` | `recommended` | `close` のどれか）・`urgency`（`daily` | `immediate`）を足す。
  検査は `inbox.rs:374-450` の既存の検査に足す。`to = operator` は今までどおり経路の行だけ。
- `urgency = immediate` は、障害（`incident` の指紋を持つ件。CoS の停止の知らせ `cos:skill-hold`、disk の `critical`、lease・DB の不整合）と
  `deadline_at` が 24 時間以内の件だけ。それ以外は `daily`。`immediate` の理由は `decide_now_reason` に要る。
- 日次の集約: 送信の対象の行（`notifications` の outbox。`CosEscalation`・`CosFallback`・`RootDoneSummary`）を `urgency` で分け、`daily` の
  行は次の集約の時刻に 1 通にまとめて送る。次の集約の時刻の正本は `task_core::cron` の job 1 件（`cos_digest`。既存の cron の表 0046。
  `next_run_at` が次の時刻。config は `[notify] digest_schedule`（cron 式、既定は 00:00Z）の 1 欄）。未送信の件の正本は outbox の
  `sent_at IS NULL` の行。別の状態の表は作らない。集約の 1 通は目的（`objective_key`）ごとに並べ、各件に必須欄を出す。
- 同じ件が fallback の即時と日次で 2 回届かない: `cos_notification_routes` の `UNIQUE(source_kind, source_key, source_revision)` が 1 件に
  1 経路を保証しているので、fallback（`CosFallback`）が経路を取った件は escalation の行を作らず、escalation が先なら fallback は作らない
  （既存の規則）。足すのは fallback の行にも `urgency` を付けることだけ: CoS の停止の知らせは `immediate`、それ以外の fallback は `daily`。
  `fallback_after_secs`（ADR 2026-11-11-cos-fallback-timing D1）は「CoS が答えないと判定するまでの時間」のままで、集約の時刻とは別の意味
  なので残す。送信の直前の確認（`notify/triage.rs` の `source_unresolved`・`withdraw_if_resolved`）は集約の各件に当てる。
- `[cos.triage]` を変える commit は C の後の main の上で作る（C は main と本番に入っている。D6）。
- 外部の運用者への二重転送: Celeris の側は `GET /api/v1/inbox` の各件に `route`（`cos_notification_routes` の `escalation` | `fallback` |
  `operator` | 未判定）と `urgency`・`digest_at`（次の集約の時刻）を出す。運用者の台本（本番 host の `inbox_watch_6h.sh`・`inbox_diff.py`。
  Celeris の外）は、`route = operator` の件と、未判定のまま `fallback_after_secs` を過ぎた件だけを拾う手順に変える（D8 の運用者の作業）。
  `to = operator` の件の「運用者の作業」は、CoS の返事の文ではなく `operator` の経路の行から読む。
- owner: `task_api::cos::inbox`（packet と検査）、`celeris::notify`（集約の選択）、`task_core::cos_fallback`・`task_dispatch::dispatcher::cos_chat::fallback`
  （fallback の urgency）、`task_core::cron`（集約の時刻）、`task_api::handlers`（inbox の `route`）。
- 再利用: `EscalationPacket.to`（`Addressee`）、`cos_notification_routes`、`background`、`on_answer`、`reserved_options`、cron の表、
  outbox の `sent_at`、ADR 2026-11-12-discord-person-or-operator D1 の送信前の確認。
- 撤去: 即時の送信経路 `celeris::notify::select_routes_batch`（1 件ずつ即時に送る選択。`notify.rs:119-134`）とその試験、`RootDoneSummary`
  を 1 root ごとに即時に送る分岐（`notify/triage.rs:24-29` の文面の固定はそのまま）。config の欄で消すものは無い（`fallback_after_secs` は
  意味が違うので残す）。`[notify] digest_schedule` を 1 欄足す。
- 試験の接頭辞: `decision_loop_question_`（必須欄の無い `to = human` が 422、`immediate` の条件、`daily` が集約まで送られず 1 通になる、
  同じ件が fallback と escalation で 2 行にならない、inbox API の `route`、CoS の停止の知らせは即時のまま）。

### D6 skill・policy 版（unit skills-v15）

- C（01M9XHZM6FSF）は main と本番（policy_version 14、KB の `cos-inbox-triage` 14）に入っている（path-table）。版の順は C の次:
  `cos-inbox-triage` は 15、`[cos.triage] policy_version` は `"15"`、`config/celeris.example.toml` も 15。C の §3 の文（reviewer 未判定の
  failed の件の答え方、policy 14）は消さず、新しい節（目的ごとの判断の規則、`objective_decided` の候補の答え方、必須欄、`urgency` の規則、
  D3 の比べ方）を足す。`cos-operator` は 9 → 14（10〜13 は 01M985CY47M9 の branch が使っているので飛ばす）。
- 切替を C と 1 回にまとめることはできない（C の 14 は 2026-12-16 11:50Z の昇格で本番に入っている）。15 への切替は昇格の後に人が
  config を書き換えて reload する 1 回が要る（ADR 2026-11-11-cos-skill-sync D3。D8）。
- skill の規則: 提案は採否の材料、「起票するか」を人に問わない、`hold` には再評価条件、達成したら `close` して止まる、人への質問は必須欄が
  揃うものだけ、`to = operator` は Celeris の外の操作だけ。`standing.rs:114` の「生きている grant は無い。任された範囲の件も人に確かめる」は
  「目的・委任・予算の内の起票は `objective.decide` と `basis` で判断する。人限定の件だけ人に回す」に替える。
- owner: `config/skills/cos-inbox-triage`・`config/skills/cos-operator`、`crates/celeris/src/config/cos.rs`（既定の版）、
  `crates/task-worker/src/cos_chat/standing.rs`。
- 再利用: ADR 2026-10-28-cos-routine-delegated-answers 付記 A5 の版の同期、`cos_skill_gate`。
- 撤去: `standing.rs:114` の文、`explaining.md:10-14`・`production.md:26` の「運用者の作業があれば運用者向け task を起票」の文
  （`to = operator` の経路に替える）。
- 試験の接頭辞: `decision_loop_question_`（skill の版と config の既定の一致。既存の `cos_skill_gate` の試験の形）。

### D7 goal-loop 01M9297Q5X48 との境界

- goal-loop の親 01M9297Q5X48 が持つもの: Outcome・戦略・反証条件（`task_core::project_proposal`、`strategy_gate`、`ProjectAction`、Roadmap、
  evidence contract、controller の holder）。この task はそれらを変えず、読むだけ（`objective_key` の `outcome:<id>`、facts の Outcome の
  参照）。重なる部分の扱い: 目的の「達成」の判定は goal-loop の Outcome の記録（人が記録、Rust が evidence を確かめる）が正本で、
  この ADR の `close` は「この目的に対する CoS の作業の終了」であり Outcome の状態を変えない。controller が `enabled` の案件の起票は
  controller（goal-loop）が持ち、この ADR の `adopt` + `basis` の門は controller が `off`・状態行なし・`dry_run`・`shadow` の案件と統括
  CoS の起票に効く。
- 衝突の見込み（path-table の `git merge-tree`）: 01M985CY47M9 の branch（goal-loop の子）は `goal_guard.rs` の冒頭・`project_wake.rs`・
  `cos-operator` の版を変えている。この task は `goal_guard.rs` の `action_class_of` の表と `autonomous_project` を変えるので、取り込みの
  順で衝突する。先に main に入った方に合わせて後の方が rebase する（この ADR の決定は変えない）。migration の番号も同じ理由でずれうる。
- owner: 境界の記録はこの ADR。code の owner は上の各 D。
- 試験の接頭辞: 無し（境界の確認は review の材料。`decision_loop_objective_` の試験が `ProjectAction`・0112 の行を変えないことを示す）。

### D8 移行と切り戻し（unit report が手順を納品）

- 運用者の作業（Celeris の外、本番 host）: (1) release の昇格の前に、外部の台本（`inbox_watch_6h.sh`・`inbox_diff.py`）を D5 の
  `route`・`urgency` を読む版に替える（Celeris の release には入らない。手順と検証の command を report に書く）。(2) 昇格の後に
  `GET /api/v1/health` で `schema_version` と `cos_policy_version` を確かめる。
- 人の作業（本番の config と判断。人の決定が要る所はまとめて 1 か所に示す）: (1) `[project_controller.budget]` の D3 の 3 欄に値を書く
  （案 (a)(b)(c)）。書くまで CoS の自己改善の起票は `CapUnset` で通らない。(2) `[cos.triage] policy_version = "15"` に書き換えて reload
  （書くまで CoS run は止まる。ADR 2026-11-11-cos-skill-sync D3）。(3) `[notify] digest_schedule` を既定（00:00Z）から変えるなら書く。
  (4) 生きている authority grant は変えない（追加も拡張もしない。D4 の門は grant があっても `basis` と D3 を要る）。
- 切り戻し: release の rollback（`scripts/selfdeploy/promote.sh` の前の release へ）で code は戻る。`objective_decisions` の表は残す
  （追記専用。読む側が無いだけ）。config の 3 欄と `digest_schedule` は、戻した release が知らない欄なので消す（消した欄は読み込みエラーに
  なる規則のとおり、戻す前に消す）。policy_version は 14 に戻す。外部の台本は旧版に戻す。
- 同じ件の 2 回の配送・問いの取りこぼしの確認: 昇格の後 24 時間の outbox と `cos_notification_routes` を `GET /api/v1/notify` で読み、
  1 件 1 経路・集約 1 通を確かめる（report の手順）。
- owner: `agent-docs/progress/2026-12-16-objective-decision-loop.md`（本番への移行・切り戻しの節）と task の成果物。
- 試験の接頭辞: 無し（手順）。

## 不変条件

- `completion-not-self-reported`: `close` は受け入れ条件の合否（check・reviewer・human）の facts を根拠にし、CoS の自己申告では閉じない。
- `no-llm-in-dispatcher`: dispatcher は facts と述語を出すだけ。判断は CoS run（LLM）が記録する。
- `events-append-only` と同じ扱い: `objective_decisions` に UPDATE・DELETE は無い。
- `budget-unknown-cost-stops`: 累計費用に不明の run があれば `Exceeded(UsdUnknown)`。
- `api-principal-from-token`: 門は token の主体で分け、文面や推奨の選択から委任を推定しない。
- `policy-change-needs-human`: skill・policy 版・config の値は人が切り替える。
- `remove-superseded-mechanism`: D1・D4・D5・D6 の撤去を同じ unit の commit で行う。

## advisory への答え（設計 review 2 回目の 5 件）

1. D4: 延ばすのは `goal_guard::authority_gate`（`action_class_of` に `task.create`・`task.accept` → `LaunchRoot`）だけ。`EXCLUDED` と
   `AUTHORITY_HUMAN_ONLY` は変えない。4 か所目は作らない。I13 は「対象の案件が決まる操作は mode によらず門を通る」に改める
   （`autonomous_project` → `target_project`）。
2. D2: wake は既存の `task_core::project_wake` の種類だけ（足さない）。指紋は既存の鍵（task の冪等キー、`project_budget::failure_signature`、
   `health_debt` の fingerprint、`root_done::summary_key` の task 部分）を使い、組み立てを `task_ops::objective_ledger::fingerprint_of` に置く。
3. D5: 次の集約の時刻は cron の job `cos_digest` の `next_run_at`、未送信の件は outbox の `sent_at IS NULL`。`CosFallback` は
   `cos_notification_routes` の UNIQUE で 1 件 1 経路のまま、`urgency` を付けて CoS の停止の知らせだけ即時。`fallback_after_secs` は残す。
   人に聞いた時刻の正本は outbox の行 1 つ（`sent_at`）。`[cos.triage]` の commit は C の後の main の上で作る（C は取り込み済み）。
4. D3: 上限の値の正本は config（`[project_controller.budget]` の 3 欄）。grant の回数の予算は別の軸で、両方が要る。値は人の決定で、
   案 (a)(b)(c) を書き、決まったものとして扱わない（未設定は `CapUnset` で止まる）。
5. D1: ADR-0128 D3・2026-10-15-root-done-cos-summary・ADR-0009・ADR-0038 への付記は unit proposal-path が同じ commit で書く。
   途中目標レビューの「次の提案」は起動の経路が無く、提案が人の TODO になる経路ではない（残骸を消す）。

## 影響

- 人に届く問いは、必須欄の揃った `to = human` の packet と、日次の集約 1 通、障害・期限の即時の件だけになる。root の完了ごとの
  Discord の即時の知らせは無くなる（集約に入る）。
- CoS の自己改善の起票は、config の上限を人が書くまで通らない（`instructed_by` の起票は通る）。
- 本番の切替は、昇格 + config の 2 回の書き換え（上限・policy 15）+ reload + 外部の台本の更新。

## 付記 objective-ledger（2026-12-16）

task 01MA0AD5A8CJNY7HST91Y91X4N（unit objective-ledger、WU adr-addendum）。D2・D3 を実装する前に、結び付き・数える範囲・件の指紋・
同じ失敗の数え方・再評価の経路を決める。D2・D3 の本文と違う所は、この付記が改める（A2・A8）。記録は
`agent-docs/progress/2026-12-16-objective-decision-loop/objective-ledger/adr-addendum.md`。

### A1 adopt と root の結び付き

- `adopt` の判断から作る root は、起票と同じ transaction で `task_core::objective_decisions::bind_adopted_root_tx` が
  `task_idempotency_keys`（migration 0094）に 1 行を書く。鍵は `objective:<project id>:<decision id>`、operation は `objective_adopt`、
  `task_id` は作った root、`request_hash` は起票の本文の hash（`task_api::handlers::idempotency::claim` と同じ `request_hash`）。
  前例は controller の起票（`SqliteStore::project_controller_create_root` が鍵 `pc:<project id>:<root key>`・operation
  `project_controller.create_root` を同じ transaction で書く。`task_core::project_proposal::ROOT_KEY_PREFIX`）。新しい表・列は作らない。
- 書き手はこの関数だけ。呼ぶのは authz-split の `task.create`（`basis` が `adopt` を指す CoS の起票）だけで、ほかの経路は鍵
  `objective:` の行を書かない。
- 同じ transaction の検査: `decision id` の行が `objective_decisions` にあり、`kind = adopt` で、`project_id` が起票する task の
  `project_id` と同じこと。違えば書かずに失敗する（API は 422）。だから `adopt` でない判断・他の案件の判断には結べない。鍵は主キー
  なので 1 つの `adopt` に root は 1 つ。同じ鍵の再送は既存の照合（`SqliteStore::idempotency_lookup_tx`）のとおり、同じ中身なら先の
  root を返し、違う中身なら 409 `idempotency_key_conflict` で、2 つ目の root は作らない。
- API の冪等キーの claim（`task_api::handlers::idempotency::claim`。`POST /tasks`・`POST /tasks/{id}/retry`）は、`objective:` で始まる
  キーを 400 で断る。人・CoS・運用者が鍵を手で名乗って結び付きを作れないようにするため。
- 数え始めは案件の最初の結び付き。結び付きの無い案件の累計（費用・試行数・同時実行枠）は 0 で、この付記より前に起票した root は
  数えない。

### A2 数える基準の正本: adopt 由来の集合

- adopt 由来の集合は `task_core::objective_decisions::adopted_lineage(store, project_id)` の 1 関数が導く。ほかの場所で同じ集合を
  組み立てない。
- 始点は結び付いた root（`task_idempotency_keys` の operation `objective_adopt` の行で、鍵が `objective:<project id>:` で始まるもの
  だけ。`pc:` の行と人の冪等キーの行は入れない）。
- 次の 2 つを、増えなくなるまで（不動点まで）足す: (a) `Task.tree.root_id`（索引の列 `tasks.root_id`）が集合の task である task、
  (b) `Event::Retried { from }` を持つ task のうち、`from` が集合の task であるもの（`Event::Retried` は後継の task に記録される）。
  これで `task.retry` の後継の root（CoS が retry しても人が retry しても）と、その木が集合に入る。retry の store の経路
  （`SqliteStore::retry_task_tx`・`retry_task_claimed_tx`）は変えず、retry のときに新しい行を書かない。
- 数える量:
  - 費用: 集合の task の runs。換算は `task_core::pricing::budget_cost`（D3 と同じ）。費用不明の run が 1 件でもあれば
    `Exceeded(UsdUnknown)`（`budget-unknown-cost-stops`）。
  - 試行数: 集合の root の数（結び付いた root と retry の後継の root。後継 1 つが 1 試行）。
  - 同時実行枠: 集合の root のうち終端でないものの数。
- D3 の改め: D3 の「試行数は `objective_decisions` の `adopt` の行数」は「集合の root の数」に、「同時実行枠は `basis` が `adopt` を
  指す root の数」は「集合の root のうち終端でないものの数」に改める。理由: `adopt` の行を数えると、root を `task.retry` で替えたとき
  後継が数えられず、上限が戻る（親 task の受け入れ条件 5「root を替えても上限が戻らない」に反する）。また root を作っていない
  `adopt` は仕事をしていないので試行に数えない。

### A3 件の指紋（triage の照合）

- `task_ops::triage_match::MatchInput` に `source_key`（`cos_inbox_items.source_key`、または導出した受信箱の件の id）を足す。
  `match_item` が `task_ops::objective_ledger::item_fingerprints(store, source_kind, source_key, project_id)` で件の指紋を組み立て、
  その指紋に答えた判断（D2）を引く。純粋な `match_with` は引いた結果を引数で受け取り、store を読まない。
- 指紋に答えた最後の判断が `close`・`reject`・再評価の来ていない `hold` なら、候補 `objective_decided` を足す（D2）。A5 の再評価が
  来た `hold` なら候補 `objective_reevaluate` を足す。
- `MatchInput` の作り手は今の 2 か所だけ: `task_dispatch::cos_context::with_triage_match`（daemon が CoS の prompt に付ける）と
  `task_api::cos::inbox::reserved`（resolve の API）。どちらも `source_key` を渡す。3 か所目は作らない。
- `item_fingerprints` が返す鍵は D2 の既存の鍵だけ（task の冪等キー、`project_budget::failure_signature`、`health_debt` の fingerprint、
  `root_done:<task id>`、`proposal:<task id の先頭 12 字>:p<番号>`、A7 の `followup:`）。組み立ては D2 の
  `task_ops::objective_ledger::fingerprint_of` を使い、別の書き方を作らない。

### A4 同じ失敗の数え方

- 同じ失敗の回数を数える関数は `task_ops::project_budget::same_failure_count(store, project_id, signature, since)` の 1 つ。返すのは
  回数と、失敗した root の id。
- 数える元は、案件の root（`task_core::is_root_task`）の `Event::Transitioned { to: Failed, reason }`。種類は `reason == "review_fail"`
  なら `review_failed`、ほかは `root_failed`（`ProjectWakeKind::as_str` と同じ名）。署名は `failure_signature(種類, reason)`。
  `since` より前の event は数えない。
- 呼ぶのは次の 2 か所: (1) `task_dispatch::dispatcher::project_guard` の 2 段目（同じ失敗の繰り返し）。今 `project_wakes_all` を回して
  数えている loop をこの関数に移し、`project_guard` は `same_failure_since` で決めた `since` を渡して止めるかどうかだけを決める。
  (2) root の完了のまとめの facts の「同じ署名の失敗の回数」（D3）。
- 数える元を wake から event に替える理由: wake は controller が `off`・状態行なしの案件に入らない（`project_wake_store_off_project_takes_no_wake`）
  ので、自己改善の案件の失敗を数えられない。ADR 2026-11-04-project-controller A6 の 2 段目は、数える元だけを改める（署名の規則・
  `since`・上限 `max_same_failure_repeats` は同じ）。差: 人の変更も再開も無い案件では、controller が `off` の間の失敗も数える。

### A5 hold の再評価の経路

- 再評価の来た `hold` は `task_ops::objective_ledger::due_reevaluations(store, project_id, now)` が返す。鍵ごとに最後の判断が `hold`
  で、その `reevaluate_when` に当たる出来事が `hold` の行の `created_at` より後にあるもの: `fingerprint` は同じ指紋の新しい出来事、
  `evidence` は A6 の範囲の新しい証拠（違う署名の失敗・新しい障害）、`deadline` は期限が `now` 以前。
- 扱い済みかどうかは、当たりの後に同じ鍵の新しい判断があるかで決める（新しい `hold` でもよい。その後の当たりはまた数える）。
  `cos_chat::review` の `last_reviewed`（前回の見直しの時刻）は使わない。
- CoS に届く経路は 3 つだけ: (1) root の完了のまとめの facts の「再評価: <鍵> <当たり>」、(2) triage の候補 `objective_reevaluate`（A3）、
  (3) 定期の見直し（`cos_review` の入力。`task_dispatch::dispatcher::cos_chat::review::review_text`）の節「再評価の来た保留」。
  期限だけで当たり、ほかの出来事が無い件は (3) で届く。新しい wake の種類は足さない（D2）。

### A6 evidence の範囲

- `reevaluate_when = {"kind":"evidence","value":…}` の `value` は、root の task id か project id のどちらか。root の task id なら
  その root の A2 と同じ閉包（木と retry の後継）の中の新しい証拠、project id なら案件の中の新しい証拠を見る。store は、`value` が
  同じ案件の root の task id か、判断の `project_id` と同じ値であることを検査する。

### A7 followup の指紋

- 人の依頼の無い `followups.json` の件（D1 で root の提案に写すもの）の指紋は `followup:<root id の先頭 12 字>:<件名の sha256 の先頭 12 hex>`。
  root はその run の task の root。組み立ては `task_ops::objective_ledger::fingerprint_of`（`proposal:` と同じ関数）。

### A8 表の読み書きの module

- `objective_decisions` の表の読み書き（`bind_adopted_root_tx`・`adopted_lineage` を含む）は、新しい module `task_core::objective_decisions`
  に置く。D2 の owner `task_core::store::objective_decisions` はこれに改める。理由: `task_core::store` と `task_dispatch::dispatcher` は
  repo health の module の行数の閾値を超えていて、本体の行を増やせない。
- `SqliteStore` に新しい method を足さず、既存の公開の transaction の helper（`SqliteStore::write_tx` など）と読みの接続を使う。
- migration（追加のみ。main の最後の番号の次）は `crates/task-core/migrations/` の高 risk の class `store` に入るので、設計 review を通す。

### A9 authz-split への引き継ぎ

- CoS の `task.retry` で集合の root を替える操作（集合の root を retry する）も、`task.create` と同じ述語の門（`goal_guard::check`
  から `project_budget::self_improvement_within` を呼ぶ）を通す。`Exceeded` なら 422。人の token の retry は今までどおり通すが、
  A2 のとおり後継は集合に入り、数えられる。
- `task.create` で `basis` が `adopt` を指す起票は、A1 の `bind_adopted_root_tx` を起票と同じ transaction で呼ぶ。

### A10 実装で決まった細部（WU close の照合、2026-12-17）

WU store・budget・ledger-read・decide-op・facts・review-due の進捗と main の code を照合し、付記 A1〜A9 に無い細部と、署名が付記と
違う所をここに書く（記録は `agent-docs/progress/2026-12-16-objective-decision-loop/objective-ledger.md`）。

- migration は `crates/task-core/migrations/0129_objective_decisions.sql`（main の 0128 の次）。表 `objective_decisions`、UPDATE・DELETE を
  無条件に拒む trigger、events の部分 index `idx_events_retried_from`（`Event::Retried` の `from` を引く）を足すだけで、既存の行は変えない。
  DB の版は 129（`campaign` の `SUPPORTED_SCHEMA_VERSIONS` も 129）。版 128 の release は版 129 の DB を開けない。
- 結び付きの鍵と operation は A1 のとおり: 鍵 `objective:<project id>:<decision id>`（`adopted_root_key`、接頭辞 `ADOPTED_ROOT_KEY_PREFIX`）、
  operation `objective_adopt`（`ADOPT_OPERATION`）。
- 数え上げ: `self_improvement_within` は `task_core::objective_decisions::adopted_totals`（`adopted_lineage` の集合から root の数・終端でない
  root の数・run の usage を 1 回で読む口）を呼ぶ。`cos_operations` の `basis` は読まない（結び付きの行だけが始点）。
- 署名の改め: `self_improvement_within(store, limits, project_id, now, rates)` は D3 に `rates`（`[budget_rates]` の単価。`usage` と同じ換算）を
  足した。`now` は日で切らないので使わない。`item_fingerprints(store, source_kind, source_key)` は A3 の `project_id` を取らない（案件は
  件の仕事の task から決める。統括 CoS の thread には案件が無い）。`due_reevaluations(decisions, occurrences, now)` は A5 の `store` を取らない
  純粋関数で、材料は facts（`task_ops::root_done::objectives`）と定期の見直し（`task_ops::cos_review`）が読んで渡す。
- 失敗の種類の対応（`reason == "review_fail"` なら `review_failed`）と署名は `project_budget::failure_event_signature` の 1 か所。
  `same_failure_count` と `objective_ledger::fingerprint_of` の失敗の腕はこれを呼ぶ。
- `objective.decide` の断る code: 欄の誤りは 422 `validation`、他の案件の案件 CoS は 403 `objective_decision_forbidden`。skill の表
  （`config/skills/cos-operator/operations.md`）に行が入るまで、`cos/operations.rs` の `AWAITING_SKILL_VERSION` に載る（skills-v15 が行を
  足して消す）。
- 3 欄が未設定なら `CapUnset`（D3 のとおり）。D3 の案 (c)「費用の上限を置かない」は欄を省いては表せず、大きな値を書く。

### A11 authz-split で実装で決まった細部（WU close の照合、2026-12-17）

WU gate-class・gate-adopt・human-table の進捗と段 impl の統合後の code を照合し、D4 と付記 A9 に無い細部と、D4 の文を改めた所をここに書く
（記録は `agent-docs/progress/2026-12-16-objective-decision-loop/authz-split.md`）。

- 門は `task_api::cos::goal_guard` の 1 か所のまま。採否は `check`（`launch_adopted`）、実行認可は `authority_gate` が持ち、両方を通らないと
  実行しない。検査の順（`EXCLUDED` → human_only → `check` → strategy → `authority_gate` → 実行）は変えていない。
- 拒否の code を 4 つ足した: `root_launch_requires_human`（`launch_root` の許可も `instructed_by` も無い root の起票・accept。取り消せる操作なので
  `irreversible_requires_human` を使わない）、`root_launch_needs_adopt`（`basis.refs` の `kind = decision` が対象の案件の `adopt` をちょうど 1 つ
  指さない）、`self_improvement_budget_exceeded`（述語が `Exceeded`。detail に上限の名前 `cap_unset`・`attempts` などを書く）、
  `human_decision_required`（`ActionClass::HumanRequired`）。
- `adopt` の参照は既存の `BasisRefKind::Decision`（判断の id）で表す。新しい種類は足していない（docs/api/v1 と web の生成物は変わらない）。
- 採否の門に入る操作（`instructed_by` の無い CoS の要求）: 本文に `project_id` のある root の `task.create`、案件の task の `task.accept`、
  付記 A2 の集合に入る案件の root の `task.retry`（A9）。`task.accept` は結び付きを書かない（A1 の書き手は `task.create` だけ）。
  本文に `project_id` の無い root と案件の無い task の accept は、どの案件の累計にも入らないので採否の門の外にした（`authority_gate` の許可の門は通る）。
- 結び付きは `handlers::tasks::create_task_adopted_op` が root の保存と同じ transaction で `bind_adopted_root_tx` を呼ぶ。同じ判断に先に結ばれた
  root があれば 409 `idempotency_key_conflict` で 2 つ目の root を作らない。`create_task_linked_op` の引数は変えていない（`adopted = None`）。
- `DispatchEnv` に `budget_rates`（`usage` と同じ `[budget_rates]` の単価）と `adopted`（`check` が通した判断の id）を足した。
  `task_ops::objective_ledger::adopted_lineage_contains` は task-core に公開の読みの口が無いので `write_tx` の中で読む。
- D4 の「対象の案件が決まらない操作は今までどおり門の外」と ADR 2026-11-04-project-controller の付記（WU gate-class）の同じ文は、
  人限定の区分について改める: 対象の案件が決まらない操作のうち、分類が `production`（`script_domain.mode_set`・`script_generation.register`・
  `script_generation.retire` を除く。ADR 2026-11-02-ts-control-layer-boundary 付記 S5-1・S5-4）・`api_authorization`・`external_publish`・
  `human_required` のものは global の台帳（`task_core::authority::GLOBAL_LEDGER`）で判定する（`goal_guard::gated_without_project`。分類ごとの
  網羅の `match`）。global の台帳は定型の代答の分類しか許可を持てないので、これらは人の発言の引用（`instructed_by`）だけで通る。
  `destructive`・`opaque_external_effect`・`launch_root`・`job_wait_extend` の組織の操作は門の外のまま。
- `standing_rule.create`（人の「今後ずっと」の決定の記録）を `action_class_of` に `HumanRequired` で足した。案件・統括のどちらの thread の
  CoS も許可では通らず、人の発言の引用だけで通る。
- `basis` は `cos_operations` の要求の hash にも監査の payload にも入らない（待ちに答える要求だけが payload に写す）。判断と root の対応は
  結び付きの行が記録する。
- `handlers/authority.rs` の `AUTHORITY_HUMAN_ONLY` と `task_core::authority` は変えていない（grant の追加・拡張なし）。
