# celeris HTTP API v1 仕様

実行・計画・木・決定の要求のエンドポイントは §3.125 にある。

- 状態: **Accepted**（人間の決定 H1 / H5〜H7。celeris 側の ADR-0013、GUI 側の ADR-GUI-0001）。改訂日 2026-09-14
- 改訂: 2026-12-17（ADR 2026-12-16-objective-decision-loop D5・付記 A12-6）— **追加。v1 のまま**。`GET /inbox/items`・`GET /inbox/items/{id}` の
  各件（API の型 `InboxItem`）に `route`（`escalation`|`fallback`|`operator`|null）・`urgency`（`daily`|`immediate`|null）・`digest_at`（RFC 3339|null）を
  足した（§3.130 の「受信箱の件の経路」）。celeris は `[notify] digest_schedule` を `ApiSettings.notify`（`NotifySettings` の `digest_schedule`）で渡し、
  `ApiState` は `notify: NotifyState` の `digest_schedule`（`CronSchedule`）に読む。
- 改訂: 2026-12-17（ADR 2026-12-16-objective-decision-loop D2・付記 A1）— **追加。v1 のまま**。エンドポイント 77r `POST /objectives/decide`
  （CoS operation `objective.decide` だけ。直接の呼び出しは 403）を足した（§3.129b）。`POST /tasks`・`POST /tasks/{id}/retry` の `idempotency_key` は
  接頭辞 `objective:` を 400 で断る（§3.4）。
- 改訂: 2026-12-16（ADR 2026-12-16-reviewer-infra-backoff）— **追加。v1 のまま**。`TaskWait` の kind `backoff` の `cause` に `reviewer_infra` を
  足した（§3.20 の `task_waits[]`）。
- 改訂: 2026-12-16（ADR 2026-12-16-blocked-infra-unit-retry）— **追加。v1 のまま**。エンドポイント 249
  `POST /tasks/{id}/work-units/{wu_id}/retry`（§3.126.24）と code `work_unit_not_found`（404）を足した。木の子 task の基盤の失敗で
  `blocked(infra)` になった unit を人がやり直す。子 task が直接 rereview・reopen されたときは、unit は次の tick で `running` に戻る
  （`work_unit_transitioned` の `reason` に `child_infra_manual_retry` と `child_resumed` を足した）。
- 改訂: 2026-11-24（ADR 2026-11-23-project-observability-publish）— **追加。v1 のまま**。エンドポイント 246〜248（§3.135）を足した:
  246 `GET /projects/{id}/overview`（`ProjectOverview`。14 項目・印 4 語〈`confirmed`・`estimated`・`needs_decision`・`contradicted`〉・強い警告・
  drill-down の link 7 種 `ProjectOverviewLink`。読むだけ）、247 `POST /chat/threads/{t}/messages/{m}/review`（人の token だけが chat の案を
  `adopt`・`reject`・`comment` する。他の主体は 403 `proposal_verdict_requires_human`、見た版と違えば 409 `proposal_review_stale`）、
  248 `GET /tasks/{id}/publish/{manifest_id}`（`ManifestView`。claims → evidence → 再現条件 → limitations・未解決 → 人の署名。無ければ 404
  `publish_manifest_not_found`）。`ChatMessage` に `proposal`（`ChatMessageProposal`）・`external`（`ChatMessageExternal`）を足した。
  `POST /decisions/{id}/answer`・`revise` は、署名の決定（key `publish-signoff-v<n>`）への人以外の回答を 403 `publication_requires_human`、
  人の `sign` で manifest の検査の違反を 422 `publish_manifest_invalid`、file の今の sha256 が問いと違えば 409 `publish_manifest_stale` で拒む
  （§3.125.13。CoS の operation `decision.answer`・`decision.revise` と MCP の `decision_answer` も同じ owner の主体の拒否を通る）。
- 改訂: 2026-11-10（ADR 2026-11-08-health-enforcement-loop D7.3）— **追加。v1 のまま**。task の event に `dependents_reopened`
  （`restored[]`（`task_id`・`depends_on`）・`kept[]`（`task_id`・`why`（`{reason: retried, successor}` か `{reason: other_dependency, unresolved}`）））
  を足した。追記先は終端から戻った依存先の task で、戻した後続と、依存先の失敗で cancel されたが戻さなかった後続を記録する。
  `Inbox.attention[]` に type `dependents_reopened`（`task`・`pending[]`（`task`・`depends_on`）・`kept[]`・`seq`・`at`）、受信箱の kind
  `dependents_reopened` を足した（選択肢は戻した後続ごとの `cancel:<task id>`。answer は `POST /api/v1/tasks/{id}/cancel` に写し、
  項目が挙げていない id は 400）。
- 改訂: 2026-11-09（ADR 2026-11-08-health-enforcement-loop D4.3）— **追加。v1 のまま**。task の event に `health_findings_repeated`
  （`source_task`・`site`（`{kind: work_unit|phase, key}` か `{kind: review}`）・`fingerprints`（重複を除き辞書順）・`set_sha256`）を足した。追記先は
  木の root。`Inbox.attention[]` に type `health_repeat`（`task`・`set_sha256`・`fingerprints`・`sources[]`（`task`・`site`・`at`）・`at`）、受信箱の
  kind `health_repeat` を足した（受信箱では答えない。answer は 409 `native_action_required`。人は源の task に comment して再開する）。
- 改訂: 2026-11-04（ADR 2026-11-04-lane-rules-exhaustive-evidence D6・D7）— **追加。v1 のまま**。エンドポイント 236・237
  （`POST`・`GET /script/domains/{domain}/exhaustive-runs`。§3.134.6）を足した。昇格の 422 `script_canary_not_ready` の
  `readiness` に欄 `exhaustive`（網羅の証拠の立場）を足し、`lane_rules` の `required` は証拠が `passed` のとき 100 になる。
- 改訂: 2026-11-03（ADR 2026-11-03-ts-intended-behavior-change D2・D4）— **追加。v1 のまま**。エンドポイント 233〜235
  （`GET`・`POST /script/behavior-changes`、`POST /script/behavior-changes/{spec_sha256}/revoke`。§3.134.5）を足した。`CompareOutcome` に
  `explained`、`cos_digest` の比較の記録に `explained_by` を足した。
- 改訂: 2026-11-03（境界 ADR 2026-11-02-ts-control-layer-boundary 付記 S5-8・P1-C）— **追加。v1 のまま**。`POST /script/generations` は
  配備先の無い hash を 409 `script_bundle_not_deployed` で拒み、`invalid` を記録しない（§3.134.3）。`DaemonSnapshot` に
  `script_tick_wait`（`ScriptTickWaitLive`: 直近 1000 tick の TS の同期の待ちの `ticks`・`p50_us`・`p95_us`・`max_us`・`tick_budget`・
  `budget_us`。tick を数える前は省略）を足した（§3.20）。
- 改訂: 2026-11-03（境界 ADR 2026-11-02-ts-control-layer-boundary 付記 S5-7 の受信箱の節）— **追加。v1 のまま**。受信箱の kind に
  `script_control` を足した。actor `system:script-startup`・`system:script-guard` の `script_domain_events`・`script_generation_events`
  （generation の記録は `script_generation_invalidated`・`script_guard_halted` だけ）1 件に項目 1 件（id `script_control-<domain|generation>-<event id>`）。
  本文に領域・generation・reason の code を出す。受信箱では答えない（answer は 409 `native_action_required`）。人がその領域の mode を変える・
  その generation を遷移させる・停止を解く（`POST /script/guard/clear`）と消える。
- 改訂: 2026-10-28（ADR 2026-10-28-cos-review-back-thread D1・D4'・D6）— **追加。v1 のまま**。エンドポイント 227〜228:
  `POST /cos/review-report`（CoS operation `chat.review_report` だけ。直接の呼び出しは 422）と `GET /cos/review-thread`
  （無ければ 404 `chat_not_found`、作らない）を足した（§3.129a）。`ChatThreadKind` に `review`（統括 CoS の裏 thread）を足し、
  `GET /chat/threads` の一覧・検索は `review` を返さない。`GET /chat/threads/{t}`・`…/messages` は直接指定で読める。`review` thread への
  `POST …/messages`・`…/attachments`・`PATCH /chat/threads/{t}`・`…/resume-queue` は 403 `chat_thread_read_only`。
  `ChatMessage.provenance`（`{kind: cos_review_report, review_thread_id, review_message_id, run_id}`）と
  `CronJobView.review_thread_id`（`cos_review` の job だけ。まだ無ければ `null`）を足した。
- 改訂: 2026-10-28（ADR 2026-10-28-cos-integrate-task D1〜D5）— **追加。v1 のまま**。`POST /tasks/{id}/integration-requests/{request}/integrate-task`
  （body `{note?}`、**管理系**。CoS は `/cos/operations` の `integration.integrate_task`）を足した。元の task の未回答の統合の依頼（origin `delivery`）を解く
  root task を起票し、元の task に event `integrate_task_requested`（`request_id`・`integrate_task_id`・`by`）を同じ transaction で追記する。決着は
  daemon の sweep が event `integrate_task_settled`（`request_id`・`integrate_task_id`・`outcome`（`integrated`|`escalated`）・`detail`）で記録する。
  受信箱の `integration_request` に選択肢 `integrate_task` と native を足し、進行中は項目を出さず、`escalated` は人に回す（CoS は answer できない）。
  エラー: 410 `integration_request_gone`、409 `integrate_task_exists` / `integrate_task_escalated`、422 `integrate_task_unsupported_origin` / `repository_required`。
- 改訂: 2026-10-27（ADR 2026-10-27-done-task-auto-reintegrate D4・D6）— **追加。v1 のまま**。task の event に `done_reintegration_started`
  （`repo_id`・`head_sha`・`target_sha`・`class`（`disjoint`|`overlap`）・`attempt`）と `done_reintegration_deferred`（`repo_id`・`head_sha`・
  `target_sha`・`reason`）を足した。受信箱 `unintegrated` の理由に `auto reintegrate: merge conflict in <files>`・
  `auto reintegrate: limit reached after <n> attempts`（actor `auto-reintegrate`）が出る。
- 改訂: 2026-10-27（ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse D1〜D5）— **追加。v1 のまま**。
  `DaemonSnapshot.review_resync_halted[]`（`task_id`・`repo_id`・`reviewed_sha`・`target_sha`・`resyncs`・`at`）、`Inbox.attention[]` に
  type `review_resync_halted`、受信箱の kind `review_resync_halted`（選択肢 `rereview` → `POST /tasks/{id}/rereview`）を足した。
  `POST /tasks/{id}/rereview` は reviewing で再同期が上限で止まっている task も受け付け（reviewer 条件の有無・support task を問わない）、遷移せず event `review_resync_resumed`
  （`reason: human`）を残す（応答の `reason` は `review_resync_resumed`、`from`/`to` は `reviewing`）。task の event に
  `reviewer_passed`・`reviewer_pass_reused`・`review_resync_halted`・`review_resync_resumed` を足した。
- 改訂: 2026-11-17（ADR 2026-11-17-console-deprecated-api-aider-removal D1・D3）— **破壊的。v1 のまま**。エンドポイント 87 `GET /console`・88 `GET /console/stream`・96 `POST /console/instruct`・124 `POST /reports/read`・125 `POST /reports/notified` と型 `ConsolePage`・`ConsoleBlock`・`ConsoleHello`・`InstructBody`・`ConsoleInstructAccepted`・`ReportsReadBody`・`ReportsReadResult`・`ReportsNotifiedResult`、`DaemonSnapshot.reports` の `last_notified_at`・`notify_now` を消した。CoS 操作の `report.read`・`report.notified` と除外の `console_instruction_chain` も消した。既読は `POST /notifications/read-all`・`POST /notifications/{id}/read`。
- 改訂: 2026-10-23（ADR 2026-10-23-stage-order-and-plan-stall D3〜D5）— **追加。v1 のまま**。`TaskWait` に kind `plan_stalled`（`stage`・`unit_keys`・`detail`）、
  `DaemonSnapshot.stalled_tasks[]`（`task_id`・`reason`・`detail`・`since`・`at`）、`Inbox.attention[]` に type `stalled`、受信箱の kind `stalled`
  （選択肢 replan・cancel は人の手を示すだけ。答えると 409 `native_action_required`）を足した。計画の採用（新規・replan）は有効な行に解決できない依存を422 `validation`（文は `work unit <key> depends on <dep>, which has no live work unit row ...`）で拒む。
- 改訂: 2026-10-22（ADR 2026-10-22-cos-fixed-threads D2/D2'）— **破壊的。v1 のまま**。エンドポイント 98 `POST /console/new-conversation`（§3.109）を消した。
  `POST /console/instruct`（CoS 宛）と `POST /org/cos/messages` の入力は scope ごとの legacy thread ではなく統括・案件の固定 CoS スレッドへ入る（応答の形は不変）。
  legacy スレッドへの `POST /chat/threads/{t}/messages` は 409 `chat_conflict`。
- 改訂: 2026-11-11（ADR 2026-11-11-unit-task-dependencies）— **追加。v1 のまま**。/3 の計画の unit の `depends_on` に `task:<task id>`（木の外の同じ案件の task）を書ける（§`PUT /tasks/{id}/execution-plan` の /3 の項）。存在しない task・自分の木の task・別の案件・循環は 422 `validation`。`TaskWait` に kind `task_dependency`（`task_id`・`cause`〈`unfinished`/`unmerged`/`delivery_skipped`/`held`/`discarded`/`failed`/`cancelled`〉・`detail`・`unit_keys`）を足した（人の操作待ちではない。`human_wait_aging` の対象外）。
- 改訂: 2026-11-24（ADR 2026-11-24-paused-children-free-child-slots）— **追加。v1 のまま**。`TaskWait` に kind `child_slot`（`unit_keys`・`task_ids`・`limit`）を足した。現在の段の ready の kind task の unit（`unit_keys`）が同時の子 task の枠（`max_parallel_child_tasks` = `limit`）の空きを待つときに出る。`task_ids` は枠を占める子で、自分で一時停止した子（`paused_at` を持つ子）は入らない（枠に数えない。祖先の一時停止で止まっている子は数える）。`children`（未完の子の完了待ち）とは別の待ち。
- 改訂: 2026-10-17（ADR 2026-10-17-root-dependency-waits-for-integration D3）— **追加。v1 のまま**。`TaskWait` に kind `depends_on_integration`（`task_id`・`cause`〈`unmerged`/`delivery_skipped`/`held`/`discarded`〉・`detail`）を足した。
- 改訂: 2026-10-11（ADR 2026-10-11-task-wait-reasons D4・D6）— **破壊的。v1 のまま**。`DaemonSnapshot.awaiting_human[]`・`awaiting_children[]`・`unroutable[]` を消し、`DaemonSnapshot.task_waits[]` の kind（`review_awaiting_human`・`delegated_children`・`unroutable`）へ寄せた（§3.20）。
- 改訂: 2026-10-08（ADR 2026-10-08-account-concurrency-limits）— **追加と deprecate。v1 のまま**。エンドポイント 216:
  `PATCH /llm/sources/{source_id}/accounts/{account_id}`（アカウントごとの上限 `max_runs`。§3.29a）。`AccountView` に `max_runs` /
  `effective_max_runs` / `max_runs_source` / `implicit` / `models` を追加し、`dir` は暗黙アカウントで `null` になる（2026-10-12 に `adapter` / `id` 欄を `source_id` / `account_id` に改め、`root` を `roots` に統合した）。
  `GET /llm/accounts` はアカウントを持たない行の **LLM source ごとの暗黙アカウント**（`implicit: true`、`source_id` と `account_id` が <llm source id>。
  同じ source を使う行は 1 件を共有する）も返す。`max_runs_per_account` は
  「保存値の無いアカウントの既定」になり、`[accounts]` が無い構成でも組み込みの既定 2 を返す。`DaemonSnapshot.implicit_accounts` を追加。
  provider の concurrency 欄はこの改訂で意味を失い、provider の API・型は 2026-10-11 の provider 廃止で削除した（§3.19）。
  DB の migration 0062（`account_limits`）。
- 改訂: 2026-10-06（ADR 2026-10-06-cos-inbox-triage / 2026-10-05-cos-chat-home D3・D6）— **追加のみ。v1 のまま**。
  エンドポイント 199〜201: `GET /cos/inbox`・`POST /cos/inbox/{i}/resolve`・
  `POST /cos/operations/{o}/override`（§3.130）。`NotificationKind` に `cos_escalation` /
  `cos_fallback` が増えた。DB のマイグレーションは 0053 以降（`cos_inbox_items` ほか。§7）。
- 改訂: LLM source/model の選択は harness ごとの route candidate API で公開する。旧 routing catalog route は削除。
- 改訂: 2026-10-04（ADR 2026-10-04-release-notes）— **追加のみ。v1 のまま**。エンドポイント 175〜176:
  `GET /releases/{sha12}/promotion-preview`・`GET /deliveries`（§3.67a / §3.67b）。`GET /releases` の
  `items[]` に `notes`（そのリリースの説明。`notes.json`）と `promotion`（`current` から昇格したら入るものの
  要約）が増えた（§3.66）。スキーマ・DB マイグレーションの変更は無い。
- 改訂: 2026-09-21 Phase 82（ADR-0056 D3 続き、skills を GUI から見る・作る・mount する）
  — **追加のみ。v1 のまま**。エンドポイント 101〜106: `GET /skills`・`GET /skills/{name}`・
  `PUT /skills/{name}`・`DELETE /skills/{name}`・`POST /org/{id}/skills`・
  `DELETE /org/{id}/skills/{skill}`（§3.112〜3.117）。mount / unmount は celeris-mcp の
  `org_mount_skill`/`org_unmount_skill` と**同じ** `task_ops::knowledge::set_skill_mount` を呼ぶので
  挙動は同一。スキーマ・DB マイグレーションの変更は無い。
- 改訂: 2026-09-21 Phase 78（ADR-0056 D1/D2/D4/D5、外部エージェントが Celeris を操作する MCP サーバー）
  — **追加のみ。v1 のまま**。エンドポイント 99〜100: `GET /mcp/clients` / `GET /mcp/calls?client=`
  （§3.110〜3.111。MCP クライアント表と呼び出しログの観測。トークンの値は出ない）。MCP サーバー本体
  （`POST /mcp`。JSON-RPC 2.0 + MCP Streamable HTTP）は `[mcp] listen` の既定 `127.0.0.1:18200` の
  別ポートで、この `/api/v1` 契約には含まれない（`docs/guides/mcp.md` 参照）。DB のスキーマ版数は **24**
  （migration 0024: `mcp_clients` / `mcp_calls`）。`Message.metadata` に `author`（`mcp:<client_id>`。
  MCP の `console_instruct` が付ける）、`Profile`/`EffectiveProfile` に `skills_mounts`（ADR-0056 D3
  のデータモデルのみ。届け方は Phase 79）が増えた。`GET /console` の `human` ブロックに `author` が
  増えた（§3.98）。
- 改訂: 2026-09-21 Phase 67（ADR-0054 D1、ノードごとの継続セッションと resume）— **追加のみ。v1 のまま**。
  エンドポイント 98: `POST /console/new-conversation`（§3.109。互換 scope の既定 legacy thread を切り替える。**管理系**、
  204、本文なし）。DB のスキーマ版数は **23**（migration 0023: `node_sessions`。ノードごとの継続セッション
  の目印。本文・トークンの値は書かない）。CoS の対話・部門長のレビュー run 自体の挙動（`--resume` 等、
  前置きの差分化）は `GET /console` / `POST /console/instruct`（§3.98 / §3.107）の応答の形を変えない
  （継続かどうかはサーバ内部の判断で、API の応答契約には出ない）。
- 改訂: 2026-09-21 Phase 65（ADR-0053 D1/D4、LLM source のローカル OpenAI 互換プロキシ）— **追加のみ。
  v1 のまま**。エンドポイント 97: `GET /llm/sources`（§3.108。供給元ごとの到達性・アカウントの残量・
  cooldown・直近 1 時間の要求/token 数。読み取りだが認証は必要。`[llm_proxy]` が無効なら 409
  `llm_proxy_unavailable`）。GUI の表示は Phase 66。プロキシ自体（`POST /v1/chat/completions` 等）は
  `127.0.0.1:18100` の別ポートで、この `/api/v1` 契約には含まれない（`docs/guides/llm-source.md` 参照）。
  DB のスキーマ版数は **22**（migration 0022: `llm_proxy_requests`。プロキシの要求記録。本文は書かない）。
- 改訂: 2026-09-21 バグ報告の対応（昇格の成否が画面に出なかった）— **追加のみ。v1 のまま**。
  `GET /releases` の `items[]` に `promote_failed`（`promote_failed.json`。直近の昇格の試みが
  失敗した記録）が増えた。§3.66〜3.67。
- 改訂: 2026-09-20 Phase 59（ADR-0046、組織 = Agent Profile の継承木）— **追加のみ。v1 のまま**。
  (1) 組織のノードが `profile` を持つようになった（`OrgNode.profile`、`GET /org` の `effective_profiles[]`、
  `POST /org` と `PATCH /org/{id}` の `profile`。§3.42〜3.44）。
  (2) タスクに `skills` / `mode` が増え、`harness`（= `Task.genre`）が編集できるようになった
  （`POST /tasks`、`PATCH /tasks/{id}`。§3.74）。
  (3) イベント種別 `assigned`（matching が担当を決めた。`{node, score, reason}`）が増えた。
  DB のスキーマ版数は **16**（migration 0016: `org_nodes.profile_json` / `tasks.skills_json` / `tasks.mode`）。
  設定は `[[genres]]` + `[[roles]]` から `[[harnesses]]` に移った（互換の読み込みは残る。GUI からは
  `GET /config` の `genres[]` がそのままハーネスの一覧として見える）
- 改訂: 2026-09-19 Phase 57（ADR-0044 B3、文書）— **追加のみ。v1 のまま。DB は変わらない**（正本は
  git のファイル）。案件の文書が GUI から読み書きできるようになった: エンドポイント 81〜86
  （`GET /projects/{id}/docs`、`GET|PUT|DELETE /projects/{id}/docs/page`、
  `POST /projects/{id}/docs/init`、`POST /tasks/{id}/artifacts/promote`。§3.92〜3.97）。
  `GET /tasks/{id}/timeline` に `kind = "doc"`（逆リンク）が増えた。エラーコードに
  `docs_unavailable`（409）・`etag_mismatch`（409）・`page_exists`（409）・`page_not_found`（404）が増えた。
  **変更系は管理系**（`token_file` 未設定でも 401）で、**組織の「人」は呼べない**
  （ワーカーは自分の worktree のブランチに文書を書き、人が取り込む）
- 改訂: 2026-09-19 Phase 55（ADR-0044 B2 = D6、中止・一時停止・アーカイブ / §5 Phase 53 追記）—
  **追加 + 認可の破壊的変更**。(1) 案件・途中目標を止められるようになった: エンドポイント 73〜80
  （`POST /projects/{id}/{cancel|pause|resume|archive|unarchive}`、
  `POST /milestones/{id}/{cancel|pause|resume}`。§3.84〜3.91）、`ProjectStatus` に `cancelled`、
  `MilestoneStatus` に `paused` / `cancelled`、`Project.{archived_at, paused_from}`、
  `Milestone.paused_from`、`GET /projects?archived=` と `GET /tasks?archived=`、
  `Event::Transitioned.reason` に `project_cancelled` / `milestone_cancelled`。
  DB のスキーマ版数は **15**（migration 0015: `projects.archived_at` / `projects.paused_from` /
  `milestones.paused_from`）。(2) **変更を伴うエンドポイントを 1 つ残らず管理系に揃えた**
  （§1.3。`POST /tasks`、`approve` / `reject` / `answer` / `cancel` / `retry`、`POST /plans`、
  `POST /replay`、`PATCH /projects/{id}`、`POST /projects/{id}/milestones`、`PATCH /milestones/{id}` が
  トークン必須になった。**v1 の破壊的変更**。GUI は BFF がトークンを持つので画面は変わらない）。
  (3) 走っている run の**止め方が 1 つになった**: `cancel` / 人のコメントによる割り込み /
  タイムアウト / リース喪失 / drain のどれも、ワーカーの**プロセスグループ**へ SIGTERM →
  `kill_grace_secs` → SIGKILL（ハーネスが起こした孫まで消える）
- 改訂: 2026-09-19 Phase 54（ADR-0043 A2、変更の取り込み）— **追加のみ。v1 のまま**。タスクが
  作ったブランチを**人が**見て取り込めるようになった: エンドポイント 68〜72
  （`GET /tasks/{id}/changes`、`GET /tasks/{id}/changes/{repo}/diff`、
  `POST /tasks/{id}/changes/{repo}/integrate`、`POST /tasks/{id}/changes/{repo}/pr/merge`、
  `GET /projects/{id}/integrations`。§3.79〜3.83）。取り込みの記録は `task_integrations`
  （DB のスキーマ版数は **14**。migration 0014）。エラーコードに `default_branch_busy`（409）と
  `pr_unavailable`（409）が増えた。**取り込みの変更系は管理系**（`token_file` 未設定でも 401）で、
  **組織の「人」＝ワーカーからは呼べない**（ワーカープロトコルには出していない）。
  `config.toml` に `[github]`（`gh` / `merge_method`）が増えた
- **マージ（Phase 54）**: Phase 53（ADR-0044 B1）と並行で進んだ枝なので、番号を整えた。
  **ADR-0043 A2 は §3.79〜3.83（エンドポイント 68〜72）**、B1 の §3.74〜3.78（63〜67）はそのまま。
  migration は **0013 = B1（`task_comments`）、0014 = A2（`task_integrations`）**で `SCHEMA_VERSION = 14`。
  `GET /tasks/{id}/timeline`（§3.78）の `integration` は A2 の記録から**実際に出るようになった**
- 改訂: 2026-09-19 Phase 53（ADR-0044 B1、タスク管理）— **追加のみ。v1 のまま**。人がタスクを手で触れる
  ようになった: エンドポイント 63〜67（`PATCH /tasks/{id}`、`GET|POST /tasks/{id}/comments`、
  `POST /tasks/{id}/reopen`、`GET /tasks/{id}/timeline`。§3.74〜3.78）、`Task.labels[]` / `Task.category`、
  `TaskSummary.{labels, category, priority_label, project_id, milestone_id}`、`TaskDetail.priority_label`、
  `GET /tasks` の絞り込み（`labels` / `categories` / `milestone_id` / `tiers` / `priorities` / `q`）、
  イベント種別 `edited`、`Action::{Edit, Reopen}`、`RunOutcomeKind::Interrupted`。
  `POST /tasks` の既定が `ready`（人の経路だけ。`celerisctl add` と計画・委譲は従来どおり `draft`）、
  `priority` の既定が **P2（= 10）**。DB のスキーマ版数は 13（migration 0013: `task_comments` と
  `tasks.labels_json` / `tasks.category`）
- **マージ（Phase 52 + 53）**: 両方の節が同じ番号を取っていたので、**ADR-0043 A1 が §3.68〜3.73
  （エンドポイント 57〜62）、ADR-0044 B1 が §3.74〜3.78（エンドポイント 63〜67）**に整えた。
  `PATCH /tasks/{id}`（§3.74）は ADR-0043 D2 の **`repos`** も受ける
- 改訂: 2026-09-19 Phase 52（ADR-0043 A1、ワークスペース）— **追加のみ。v1 のまま**。案件が「リポジトリ」を
  複数持てるようになった（`project_repos`）: エンドポイント 57〜60（`GET|POST /projects/{id}/repos`、
  `PATCH|DELETE /repos/{id}`）、`ProjectDetail.repos[]`、`POST /tasks` の `repos`（名前の配列）、
  `Task.repos[]`（`{repo_id, name}`）。タスクの作業ツリーが GUI から読めるようになった:
  エンドポイント 61〜62（`GET /tasks/{id}/tree`、`GET /tasks/{id}/tree/file`。読み取り。トークン不要）。
  **`Project.workspace` は primary のリポジトリの `location` の写し**（GUI の後方互換。従来どおり読める）。
  DB のスキーマ版数は 12（migration 0012: `project_repos` と `tasks.repos_json`）。
  worktree のブランチ接頭辞の既定が `celeris/` → **`celeris/`**、`workspace_root` の既定が
  **`~/.local/celeris/workspaces`** に変わった（ADR-0042 D3。どちらも `config.toml` で変えられる）。
  worktree は**終端では消えなくなり**、**中止（`POST /tasks/{id}/cancel`）で worktree とブランチが消える**（ADR-0043 D2）
- 改訂: 2026-09-19 Phase 51（ADR-0041 D5）— **型は変わらない**。`mode = "verify"` のプロセスに限り、
  `GET /config` の `roles[]` / `genres[]` / `harnesses[]` / `llm_sources[]` に組み込みの `smoke`（`kind = "fake"`）が
  1 つずつ増え、`reviewer` が `{adapter: "fake", tier: "standard"}` になる（`Config::apply_verify_smoke`。
  設定ファイルに同じ id があっても上書きする）。`mode = "normal"`（本番）の応答は 1 バイトも変わらない。
  `POST /tasks` はそのプロセスで `{"genre":"smoke","role":"smoke"}` を受け付け、verify の celeris はその
  タスク**だけ**を dispatch する（§3.1、`docs/ops/selfdeploy.md` の検査 6）
- 改訂: 2026-09-19 Phase 50（ADR-0041 D3/D4）— `GET /releases` の `items[]` に `promoted_at` / `on_main` /
  `changes`、`POST /releases/{sha12}/promote` の応答に `script_from` を追加（追加のみ。v1 のまま）。
  昇格に使う `promote.sh` は**いま動いている版のもの**に変わった（§3.67）
- 改訂: 2026-09-18 Phase 38（ADR-0028 追記）— `GET /config` の `genres[].{input_artifacts, output_artifacts}` の
  各要素は `"名前"` に加えて **`"名前: 説明"`** の形も取る（型は `Vec<String>` のまま。追加のみ、v1 のまま）。
  **GUI は `:` の前を成果物の名前として扱い、後ろを説明として出すこと**（`ConfigView` / `GenreConfigView` の
  型は変えていない。値の文字列に説明が付くだけ）。
- 改訂: 2026-09-18 Phase 31（実機の事故: 失敗した仕事をやり直す手段が無かった）— `POST /tasks/{id}/retry`
  （§3.63）、イベント種別 `retried`、`task_ops::actions` に `Action::Retry` を追加（追加のみ。v1 のまま）
- 改訂: 2026-09-17 Phase 27（Phase 24/25 の監査対応、GUI-R3/R4、ADR-0034 D7）— `TaskSummary.assignee` /
  `TaskSummary.conversation`、`ProjectTaskView.conversation`、`Message.task_id` を追加（追加のみ。v1 のまま）。
  **`POST /projects` を管理系に変更**（`token_file` 未設定でも 401。破壊的変更はここだけ）。
  `POST/PATCH /org` の `genre` は `[[genres]]` にあるものだけ（無い id は 422）。
  `GET /approvals?pending=false` が「決定済みだけ」に絞り込むようになった（R5。以前は全件）。
  DB のスキーマ版数は 7（migration 0007: `messages.task_id` の追加と `reports.project_id` の NULL 可）
- 改訂: 2026-09-17 Phase 18（ADR-0028 D1/D4、分野を能力レジストリに）— `GET /config` の
  `genres[].{capabilities, input_artifacts, output_artifacts}` を追加（3 つとも任意、空なら省略。追加のみ。v1 のまま）
- 改訂: 2026-09-17 Phase 16（ADR-0027 D1、分野）— `POST /tasks` の `genre`、`TaskSummary.genre` / `TaskDetail.genre`、
  `GET /tasks` の `genre=` クエリ、`GET /config` の `genres[]` を追加（追加のみ。v1 のまま）
- 改訂: 2026-09-16 実機確認の反映 — エンドポイント 33（`runs/{run_id}/prompt`）、`RunFiles.prompt`、
  `ProviderCheckResponse.detail` / `last_check.detail` を追加（追加のみ。v1 のまま）
- 改訂: 2026-09-16 ADR-0023（run の指示の保存・子待ちの可視化）— エンドポイント 32（`runs/{run_id}/request`）、`RunFiles.request`、
  `DaemonSnapshot.awaiting_children[]` を追加（追加のみ。v1 のまま）
- 改訂: 2026-09-16 ADR-0022（疎通確認の記録）— `GET /providers` の `last_check` を追加（追加のみ。v1 のまま）
- 改訂: 2026-09-16 ADR-0021（委譲した子の失敗）— イベント種別 `question_raised`、`GET /config` の `delegation.on_child_failure` を追加（追加のみ。v1 のまま）
- 改訂: 2026-09-15 Phase 10（ADR-0016 役割と委譲）— `POST /tasks` の `role` / `aggregate`、`TaskDetail.role` / `delegated[]`、`GET /config` の `roles[]` / `delegation`、イベント種別 `delegated` を追加（全て追加のみ。v1 のまま）
- 提供者: **celeris**（crate `task-api`、axum）。celeris のデーモンプロセス内で、`config.toml` に `[api]` 節があるときだけ動く
- 利用者: `web/` の Node gatewayと `curl`。**ブラウザは直接呼ばない**
- 正の型定義: Rust（`task-core` / `task-ops` / `task-api`、`serde` + `schemars`）。JSON Schema を `docs/api/v1/api-v1.schema.json` にコミットし、
  テストで生成一致を検証する（§7）。web はこのファイルから TypeScript の型を生成する
- 実装の順序: celeris の Phase 9a（基盤: task-ops / WAL / events の id / スキーマ版数 / ProviderThrottled / list_page）→ 9b（本仕様）。

本文書は celeris の実装者が**これだけで実装とテストを書ける**ことを目標にする。各エンドポイントの要求・応答の型、ステータスコード、境界条件を書く。
派生値（受信箱、詳細、run の要約、プロバイダの集計）の**計算規則は celeris 側（`task-ops` / `task-api`）にある**。GUI は再計算しない。

---

## 1. 全体

### 1.1 有効化と設定（`config.toml`）

```toml
[api]
listen = "127.0.0.1:7710"      # これを書いたときだけ API が動く（Option<SocketAddr>。無ければ無効）。推奨ポートは 7710（web は 7720）
# allowed_hosts = ["celeris.lab.example"]  # Host 許可リストへの追加（localhost / 127.0.0.1 / [::1] とポート付きの形は常に許可）

# 名前付きの token（ADR 2026-10-27-api-principals）。非 loopback で listen するとき 1 本以上必須。相対パスは設定ファイル基準
[[api.tokens]]
principal = "human:web"                 # web の BFF（CELERIS_WEB_API_TOKEN_FILE）
token_file = "web.api-token"
[[api.tokens]]
principal = "operator:claude-code"      # 外部 operator（celerisctl・selfdeploy の api.token）
token_file = "api.token"
```

- `listen` が無ければ API は動かない（既定は無効。デーモンに暗黙のネットワーク口を開けない）。設定の型は `crates/celeris/src/config/api.rs` の `ApiConfig{listen, tokens, allowed_hosts}`、task-api が受け取るのは `task_api::ApiSettings`（`crates/task-api/src/lib.rs`）。
- `listen` が loopback（`127.0.0.0/8`、`::1`）以外で `[[api.tokens]]` が無い → `ConfigError::Invalid`（`[api] listen = … is not a loopback address; [[api.tokens]] is required`。起動時 exit 2）。
- 各 `token_file` の内容（前後の空白を除いた 1 行）がトークン。ファイルが読めない・空・同じ主体か同じ token の重複・CoS run credential の接頭辞 → 設定エラー。トークンはログにも API にも出さない（task-api は SHA-256 の値だけを持つ）。
- `principal` は `human:<name>` か `operator:<name>`（name は `[a-z0-9][a-z0-9._-]{0,63}`）。`mcp:`・`cos:` は daemon が決める主体で config には書けない。
- 削除した `[api] token_file` は読み込みエラー（未知の欄）。llm-proxy の bearer は `[llm_proxy] token_file`（API の token とは別）。
- 要求の主体（principal）は認証が決め、handler は `by`・`actor` にその文字列を書く: `human:<name>` / `operator:<name>` / `mcp:<client_id>`（daemon が起動ごとに作る MCP 専用 token + `X-Celeris-Mcp-Client`。読み取り専用で変更系は 403）/ `cos:<thread_id>`（CoS run credential）/ token の無い構成は `human:local`。
- celerisctl など CLI が API を呼ぶ token は `$CELERIS_API_PRINCIPAL` の主体、無ければ最初の `operator:`、それも無ければ最初の token。
- SSE の同時接続数の上限は task-api の定数 `MAX_STREAMS = 16`（設定キーにしない）。
- API は**自分専用の `SqliteStore` 接続**を持ち、DB 呼び出しは `spawn_blocking` で行う（ディスパッチャの接続と Mutex を共有しない。ADR-0013 D3）。
- LLM の接続先は `[llm_sources.<id>]`、実行器は `[harnesses.<id>]`、組み合わせの既定候補は `[route_defaults.<harness>]` で宣言する（ADR 2026-10-11 llm-source-harness-selection）。
- `[secrets] dir = "secrets"`（ADR-0030 D1。GUI から API キー等を預かる置き場所）を設定すると、§3.36〜3.38 の
  秘密管理エンドポイントが `dir` 配下に 1 秘密 1 ファイル（0600）で読み書きできるようになる。未設定なら 3 本とも
  409 `secrets_unavailable`。値を環境変数として run に流し込む `env_from_secrets` は `[adapters.<種別>]` と
  `[llm_sources.<id>]` の両方に書ける（§3.36 参照）。

### 1.2 プロトコルと共通規約

| 事項 | 決め |
|---|---|
| ベースパス | `/api/v1`。以下のパスは全てこれに続く |
| 転送 | HTTP/1.1。要求・応答とも `application/json; charset=utf-8`。サーバ → クライアントの通知は SSE（`text/event-stream`）。WebSocket / gRPC / HTTP/2 は使わない |
| CORS | **出さない**。`Access-Control-*` ヘッダは一切付けない。プリフライト（`OPTIONS`）は認証より前に 405 `method_not_allowed`（Host 検査の後） |
| 共通応答ヘッダ | `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`X-Request-Id: <ULID>`（Problem の `instance` と同じ） |
| ID | `TaskId` / `run_id` = ULID 文字列（26 文字、Crockford base32 `^[0-9A-HJKMNP-TV-Z]{26}$`）。イベントの `id` = 64 bit 整数（DB 全体で単調）。`seq` = 64 bit 整数（タスク内で 0 始まり） |
| 時刻 | RFC 3339、UTC、`Z` 終端、秒以下は任意桁（`time::serde::rfc3339` の出力そのまま）。`events.ts` / `created_at` / `updated_at` も同じ |
| 列挙 | `Status` / `TaskKind` / `Tier` は `snake_case` の文字列。`Check` / `Event` / `WorkspaceSpec` は tagged（`type` / `type` / `kind`）。**task-core の serde 表現そのまま**（§6） |
| ページング | keyset。`limit` の既定と最大はエンドポイントごと（`GET /tasks` は既定 100・最大 500、`GET /events` 系は既定 500・最大 5,000）で、最大を超えれば最大に丸め、`0` は 400。不透明な `cursor`（応答の `next_cursor`）。並び順はエンドポイントごとに固定 |
| 要求本文 | `POST` / `PUT` / `PATCH` は本文が空でも `Content-Type: application/json` 必須（無ければ 415。`DELETE` は検査しない）。上限 1 MiB（`MAX_BODY_BYTES`。`Content-Length` が超えれば middleware が、読みながら超えればハンドラが 413）。本文を取らない操作の多くは空の本文を `{}` とみなす。未知のフィールドは 400（`deny_unknown_fields`） |
| 楽観的検査 | 変更系は `expected_status` を受け取れる。現在の `status` と違えば 409 `conflict`（状態は変えない） |
| 冪等性 | task 作成・retry は `idempotency_key` による再送を受ける（§3.4）。その他の状態変更は `expected_status` で競合を検出する |

### 1.3 認証（Bearer）

- `[[api.tokens]]` が 1 本でもあれば全エンドポイント（`GET /health` を除く）で `Authorization: Bearer <token>` を要求する（scheme は大文字小文字を区別しない）。無い・どの token とも違えば 401 `unauthorized`（`WWW-Authenticate: Bearer realm="celeris"`）。比較は SHA-256 の値どうしを全 token に定数時間で行う。
- `[[api.tokens]]` が無い（= loopback のみ）場合は認証しない。**ただし管理系エンドポイントは例外**で、token が無くても常に 401 にする（ADR-0017 D1: loopback でも管理操作にはトークンを要求する）。管理 API を使うには `[[api.tokens]]` の設定が要る。
- **Phase 55（ADR-0044 §5 Phase 53 追記）から、人の変更操作のエンドポイントは管理系**（ハンドラが `middleware::require_admin` を呼ぶ）。読み取り（`GET`）は従来どおりで、`token_file` が無ければ loopback から素通しのまま。
  - 例外: browser の Live View（`/tasks/{id}/browser/live/…`）と制御（`/tasks/{id}/browser/control/…`）は `require_admin` を使わず、middleware の Bearer に加えて GUI 署名の assertion（人の操作）か daemon の bearer（worker）で認可する。`token_file` が無い構成では制御は 403 `browser_control_disabled`、Live View の追記も拒否する（ADR-0099 D3）。
  - この Phase で管理系に揃えたもの（それまでトークン不要だった）: `POST /tasks`、`POST /tasks/{id}/{approve|reject|answer|cancel|retry}`、`POST /plans`、`POST /replay`、`PATCH /projects/{id}`、`POST /projects/{id}/milestones`、`PATCH /milestones/{id}`。**v1 の破壊的変更**（冒頭の変更点一覧）。
  - GUI は BFF が `human:web` のトークンだけを持つ（`CELERIS_WEB_API_TOKEN_FILE`）ので画面は変わらない。`celerisctl` は HTTP API を使わず SQLite を直接開くので影響しない。組織の「人」（ワーカー）はそもそも API を叩かない（SPEC §3.6）。
- `GET /health` は常に無認証（版とスキーマ版数だけを返す。G0 の疎通確認用）。ただし Host 検査は受ける。

### 1.4 Host 検査・Origin・CSRF

- 全要求で `Host` ヘッダと（absolute-form の）URI の authority の両方を許可リスト（`localhost`、`127.0.0.1`、`[::1]`、`listen` のホスト、`allowed_hosts`。ポートは無視、大文字小文字は区別しない）と照合し、外れれば 400 `host_not_allowed`。`Host` が無い・複数ある・ASCII でないときも 400。DNS rebinding 対策。検査の順は Host → `OPTIONS` の 405 → Bearer → Origin / Content-Type / 本文サイズ（`crates/task-api/src/middleware.rs`）。
- 変更系（`POST`/`PUT`/`PATCH`/`DELETE`）に `Origin` ヘッダが付いていれば 403 `origin_forbidden`。ブラウザから直接呼ばれる設計ではないので、`Origin` の存在自体を「想定外の呼び出し」とみなす（`curl` と Node の `fetch` は `Origin` を送らない）。Content-Type / 本文サイズの検査は本文を伴う `POST`/`PUT`/`PATCH` だけ（`DELETE` は本文を取らない）。
- `Content-Type: application/json` の要求（1.2）と合わせて、フォーム送信型の CSRF は成立しない。

### 1.5 エラー

`application/problem+json`（RFC 9457）。本体は `Problem`:

```json
{"type":"urn:celeris:problem:invalid_transition","title":"invalid transition","status":409,
 "detail":"task 01J… (kind=execute, status=done) cannot be approved","code":"invalid_transition",
 "instance":"urn:celeris:request:01J…","task_status":"done","kind":"execute","trigger":"approve"}
```

| `code` | HTTP | 意味と付加フィールド |
|---|---|---|
| `bad_request` | 400 | JSON 構文誤り、未知フィールド、クエリの型誤り、ULID でない id、`cursor` の解読失敗 |
| `host_not_allowed` | 400 | 1.4 |
| `unauthorized` | 401 | 1.3 |
| `origin_forbidden` | 403 | 1.4 |
| `path_forbidden` | 403 | ファイル系: ワークスペース外・symlink 越え・不正な `run_id`（§3.8） |
| `task_not_found` | 404 | タスクが無い |
| `run_not_found` / `artifact_not_found` / `file_not_found` | 404 | run ディレクトリ / 成果物の添字 / ファイルが無い |
| `work_unit_not_found` | 404 | その task に、その id の WorkUnit が無い（§3.126.24） |
| `not_found` | 404 | 未定義のパス |
| `org_node_not_found` / `project_not_found` / `milestone_not_found` | 404 | 組織のノード / 案件 / 途中目標が無い（ADR-0033、§3.42〜3.49。ULID でない案件・途中目標の id もここ） |
| `report_not_found` | 404 | 報告が無い（ADR-0033 D3、§3.50〜3.53。ULID でない id もここ） |
| `approval_not_found` / `standing_rule_not_found` | 404 | 認可 / 永続の認可が無い（ADR-0033 D5、§3.56〜3.60。ULID でない id もここ） |
| `method_not_allowed` | 405 | |
| `conflict` | 409 | `expected_status` 不一致。`expected`, `actual` |
| `invalid_transition` | 409 | 状態機械または task-ops の写像が拒否。`task_status`, `kind`, `trigger`（`InvalidTransition{status, kind, trigger}` の写し。`trigger` は `Trigger::name()`） |
| `org_node_exists` | 409 | `POST /org` の `id` が既にある（更新は `PATCH /org/{id}`） |
| `org_node_in_use` | 409 | 消そうとした組織のノードが未終了のタスクを抱えている、または子を持つ（ADR-0033 D1） |
| `release_not_found` | 404 | ADR-0040 D6: `POST /releases/{sha12}/promote` の sha12 が `[selfdeploy] releases_dir` に無い（sha12 の形でないときも同じ） |
| `release_not_promotable` | 409 | ADR-0040 D6: 昇格を受け付けられない（`verify.json` が無い／`ok` でない、既に `current`、既に昇格中、`scripts/promote.sh` が無い、`[selfdeploy]` が無い）。`detail` に理由の一行 |
| `default_branch_busy` | 409 | ADR-0043 D5（§3.81）: 人のチェックアウトが取り込み先のブランチを出したまま未コミットの変更を持っている。`detail` は `"<default_branch> が編集中"`。**何も触っていない**ので、人が片付けてからもう一度押す |
| `default_branch_unresolvable` | 409 | ADR 2026-10-11-stranded-done-branches F1（§3.80・§3.81、取り込みの表の merge）: 取り込み先の既定 branch を解決できない（`project_repos.default_branch` が空で、`origin/HEAD`・`main`・`master` のどれも無い）。`detail` は `"<repo>: <理由>"`。**git に触る前に止まる**ので記録は残らない。`PATCH /repos/{id}` で既定 branch を入れてから押し直す（`discard` は解決しないので影響が無い） |
| `checkout_busy` | 409 | ADR 2026-10-11-stranded-done-branches（取り込みの表の merge、`POST /tasks/{id}/integrations/{repo}/merge`）: 取り込み先のブランチを人のチェックアウトが出したまま未コミットの変更を持っている。`detail` は理由の一行（`default branch checkout has uncommitted changes`）。git は触らないが、取り込みの記録は残る（`unintegrated` のまま `reason` を書き換え、integration request を 1 件起票する）。片付けてから押し直す |
| `pr_unavailable` | 409 | ADR-0043 D5（§3.81 / §3.82）: PR の経路が使えない（`origin` リモートが無い、`gh` が PATH に無いか認証されていない、merge しようとした PR が開いていない）。`detail` に理由の一行 |
| `docs_unavailable` | 409 | ADR-0044 D7（§3.92〜3.97）: 案件の文書の根が使えない（まだ無い＝`POST /projects/{id}/docs/init` で用意する、primary がリモート、`$HOME` が無い、`git` が動かない、置き場が空でない）。`detail` に理由の一行 |
| `etag_mismatch` | 409 | ADR-0044 D7（§3.95 / §3.96）: 読んでから誰かがそのページを直した（ページがあるのに `etag` を付けなかったときも同じ）。拡張フィールド `etag` にいまの値。再読み込みしてから直す |
| `page_exists` | 409 | ADR-0044 D7（§3.97）: 昇格の宛先にもうページがある。`overwrite: true` なら上書きできる |
| `page_not_found` | 404 | ADR-0044 D7（§3.93 / §3.96）: そのパスのページが default_branch に無い |
| `removed_by_adr_0079` | 410 | ADR-0079 R5a で撤去した入口（§3.125.8）。拡張フィールド `adr`（`"ADR-0079"`）と `instead`（代わりの入口） |
| `payload_too_large` | 413 | 本文 > 1 MiB |
| `unsupported_media_type` | 415 | 変更系で `Content-Type` が JSON でない |
| `range_not_satisfiable` | 416 | ファイル系の `Range` / `offset` がサイズを超える。`Content-Range: bytes */<size>` |
| `validation` | 422 | task-ops の検証失敗。`errors: [{field?, message}]`。`message` は `celerisctl` と同じ文言（§5.6）。`field` は task-api が文言から推定できるときだけ（`acceptance` / `depends_on` / `goal` / `title` / `objective` / `parent`。`problem::validation_field`） |
| `too_many_streams` | 503 | SSE 接続数が 16 を超えた。`Retry-After: 5` |
| `db_busy` | 503 | `SQLITE_BUSY`（busy_timeout 超過）。`Retry-After: 1` |
| `replay_in_progress` | 503 | 別の `POST /replay` が走っている。`Retry-After: 5` |
| `standby` | 503 | ADR-0040 D4: いまこのプロセスは `standby`（または `draining`）なので、ディスパッチャの状態を要する管理系（`POST /reload`、クラスタ接続、アカウントの確認・削除・ログイン中継、`POST /notify/test`）を受けられない。`detail` は `"standby"`、`Retry-After: 2`。窓は 1〜2 tick（昇格の引き継ぎ中）なので、GUI はその間だけ「切り替え中」を出して再送すればよい。読み書きの通常のエンドポイントはそのまま動く |
| `internal` | 500 | その他（`detail` にエラー文。スタックやパスは出さない） |

`task_ops::OpsError` からの写像（Phase 9a の型）:

| `OpsError` | HTTP / `code` | 付加フィールド |
|---|---|---|
| `NotFound(id)` | 404 `task_not_found` | — |
| `InvalidState{id, context, action}` | 409 `invalid_transition` | `detail` = `Display`（`task <id> (<context>) cannot be <action>`）、`task_status` / `kind` は現在のタスクから、`trigger` は操作名（`approve` 等） |
| `Validation(msg)` | 422 `validation` | `errors: [{field?, message: msg}]` |
| `Conflict{expected, actual}` | 409 `conflict` | `expected`, `actual` |
| `ProjectNotFound(id)` / `MilestoneNotFound(id)` | 404 `project_not_found` / `milestone_not_found` | — |
| `InvalidLifecycle{..}` | 409 `invalid_transition` | `trigger` |
| `WorkUnitNotFound{task_id, work_unit_id}` | 404 `work_unit_not_found` | — |
| `WorkUnitNotRetryable{key, reason}` | 409 `invalid_transition` | `detail` に理由（日本語）、`trigger` = `work_unit_retry` |
| `DecisionNotFound(id)` | 404 `decision_not_found` | — |
| `DecisionNotOpen{status, ..}` | 409 `decision_not_open` | `decision_status` |
| `TreeAdopt{conflict, code, ..}` | 409（`conflict`）/ 422 の `adopt_*`（§3.125.4） | — |
| `ProjectPlan*`（案件計画。R5a 以降は入口が 410 なので出ない） | 404 `project_plan_not_found` / 409 `project_plan_already_decided` / `project_plan_in_flight` / `project_plan_stale` | — |
| `Store(InvalidTransition{status, kind, trigger})` | 409 `invalid_transition` | `task_status`, `kind`, `trigger` |
| `Store(Sqlite(busy))` | 503 `db_busy` | — |
| `Store(その他)` | 500 `internal` | — |

`StoreError::InUse` は種類ごとに 409（`repo_in_use`・`execution_plan_in_use`・`project_slug_in_use` など）。`StoreError::SchemaTooNew` は起動時に起きるので API のエラーにはならない（celeris が exit 2）。

上の表は全体に共通のコード。エンドポイント固有のコード（`provider_*`・`account_*`・`secret_*`・`cluster_*`・`knowledge_*`・`skill_*`・`browser_*`・`device_*`・`execution_plan_*`・`adopt_*` など）は §3 の各節にある。正本は `crates/task-api/src/problem.rs` と各ハンドラ。

---

## 2. エンドポイント一覧（210 = 表 180 + browser 制御 6 + chat 18 + CoS operations 3 + CoS triage 3。site policy の 3 端点は §3.132）

`crates/task-api/src` の `.route(…)` の全パス（146 本）をメソッドごとに 1 行で並べる（174 行。パスは `/api/v1` を除いた形）。
番号は追加の順で、§3 の見出しや改訂履歴の「エンドポイント N」はこの番号を指す。#108 以降は 2026-10-02 に router と照らして足した行。
応答型は `docs/api/v1/api-v1.schema.json` の `$defs` の名前（`{…}` は名前の無い JSON の形）。ステータスを書いていない行は 200。
#175〜177 は 2026-10-04 に足した（browser 制御の 6 本が #169〜174）。browser 系（#151〜174）の流れは §3.118〜3.124 と `docs/guides/browser-capability.md`。

| # | メソッド | パス | 目的 | 応答型 | 出所 |
|---|---|---|---|---|---|
| 1 | GET | `/health` | 版、スキーマ版数、DB の journal_mode | `Health` | task-api |
| 2 | GET | `/inbox` | 承認待ち / 質問 / draft / 注意 | `Inbox` | task-ops（+ スナップショット） |
| 3 | GET | `/tasks` | 一覧（フィルタ・keyset ページング） | `TaskList` | store `list_page` + task-ops |
| 3a | GET | `/tasks/counts` | 全タスクの状態別件数 | `TaskStatusCounts` | store `count_by_status` |
| 4 | POST | `/tasks` | `celerisctl add` 相当 | 201 `Task` | task-ops |
| 5 | GET | `/tasks/{id}` | 詳細（`celerisctl show --json` と同一） | `TaskDetail` | task-ops |
| 6 | GET | `/tasks/{id}/events` | そのタスクのイベント（`after_seq`） | `EventsPage` | store `events_for` |
| 7 | GET | `/tasks/{id}/runs` | run の要約一覧 | `RunList` | task-ops + ファイル存在 |
| 8 | GET | `/tasks/{id}/runs/{run_id}/stdout` | `runs/<run_id>/stdout.jsonl` | バイト列 | ファイル |
| 9 | GET | `/tasks/{id}/runs/{run_id}/stderr` | `runs/<run_id>/stderr.log` | バイト列 | ファイル |
| 10 | GET | `/tasks/{id}/runs/{run_id}/result` | `runs/<run_id>/result.json` | `application/json` | ファイル |
| 11 | GET | `/tasks/{id}/artifacts` | `ArtifactProduced` の一覧 + 現在の sha256 | `ArtifactList` | events + ファイル |
| 12 | GET | `/tasks/{id}/artifacts/{idx}` | 成果物本体 | バイト列 | ファイル |
| 13 | POST | `/tasks/{id}/approve` | `celerisctl approve`（draft → Accept / Approval → Approve） | `TransitionResult` | task-ops |
| 14 | POST | `/tasks/{id}/reject` | `celerisctl reject` | `TransitionResult` | task-ops |
| 15 | POST | `/tasks/{id}/answer` | `celerisctl answer` | `TransitionResult` | task-ops |
| 16 | POST | `/tasks/{id}/cancel` | `celerisctl cancel` | `TransitionResult` | task-ops |
| 17 | POST | `/plans` | **ADR-0079 R5a で撤去（410 `removed_by_adr_0079`。§3.125.8）**。旧: `celerisctl plan` 相当（`celerisctl plan` も R6 で撤去） | 410 `Problem`（旧 201 `Task`） | task-ops |
| 18 | POST | `/replay` | `celerisctl replay`（読み取りのみ） | `ReplayReport` | task-ops |
| 19 | GET | `/graph` | DAG（`depends_on` の辺、`parent_id` の入れ子） | `Graph` | task-ops |
| 20 | GET | `/events` | 全タスク横断のイベント（`after_id`。ポーリング / `curl` 用） | `EventsPage` | store `events_since` |
| 21 | GET | `/stream` | SSE（§4） | `text/event-stream` | store `events_since` + スナップショット |
| 23 | GET | `/daemon` | ディスパッチャのメモリ上のスナップショット | `DaemonView` | `tokio::sync::watch` |
| 24 | GET | `/config` | `config.toml` の要約（秘密は出さない） | `ConfigView` | 設定（celeris が起動時に渡す） |
| 25 | GET | `/schema` | `api-v1.schema.json` の内容 | `application/schema+json` | `include_str!` |
| 26 | GET | `/clusters` | `[[clusters]]` の定義 + 接続の有無 + cooldown（ADR-0018、Phase 12） | `Clusters` | 設定 + スナップショット |
| 31 | POST | `/reload` | config を読み直して実行設定を再適用する（**管理系**） | 200 `ReloadResult` | celeris（`Dispatcher` の再構成） |
| 32 | GET | `/tasks/{id}/runs/{run_id}/request` | `runs/<run_id>/request.json`（ワーカーに渡した `RunRequest`。ADR-0023 D2） | `application/json` | ファイル |
| 33 | GET | `/tasks/{id}/runs/{run_id}/prompt` | `runs/<run_id>/prompt.txt`（claude-code / codex に実際に渡した文面。ADR-0023 M1） | `text/plain` | ファイル |
| 34 | GET | `/secrets` | GUI から預かる秘密（API キー等）の一覧。値は含まない（ADR-0030、Phase 20。**管理系**） | `SecretList` | celeris（ファイル読み取りのみ） |
| 35 | PUT | `/secrets/{id}` | 秘密の作成／置き換え（0600）（**管理系**） | 200 `SecretPutResult` | celeris（ファイル書き込みのみ） |
| 36 | DELETE | `/secrets/{id}` | 秘密の削除（**管理系**） | 200 `{}` | celeris（ファイル削除のみ） |
| 37 | POST | `/clusters/{id}/connect` | 接続を開始する（コード不要で張れれば即完了。ADR-0032、Phase 22。**管理系**） | 200 `ClusterConnectStart` | celeris（`ssh -M -N` の起動・借用） |
| 38 | POST | `/clusters/{id}/connect/code` | 進行中の接続に検証コード（TOTP 等）を渡す（**管理系**） | 200 `ClusterConnectResult` | celeris（`SSH_ASKPASS` 経由の中継） |
| 38b | POST | `/clusters/{id}/connect/host-key` | 進行中の接続で、人が host key を信頼したことを ssh に渡す（ADR 2026-11-30 D4。**管理系**） | 200 `ClusterConnectStart` | celeris（`SSH_ASKPASS` 経由の中継） |
| 38a | POST | `/terminals` | web 端末を開く許可と対象（`local` / `cluster:<id>`）の解決、開始の記録（主体 `human:web` だけ。ADR 2026-10-27-web-terminal） | 201 `TerminalOpened` | `terminal_session_events` |
| 38b | POST | `/terminals/{id}/close` | web 端末の終了の記録（主体 `human:web` だけ） | 204 | `terminal_session_events` |
| 39 | DELETE | `/clusters/{id}/connect` | 進行中の接続を取り消す、または張った接続を切る（**管理系**） | 200 `{}` | celeris（子プロセスの終了） |
| 40 | GET | `/org` | 組織（一つ、役割の木）の全ノード（ADR-0033 D1、Phase 23） | `OrgList` | store `org_list` |
| 41 | POST | `/org` | 役職を足す（**管理系**） | 201 `OrgNode`（`Location`） | `org_write` の plan → `SqliteStore::write_tx` の中の `org_write::apply`（store `org_upsert_tx`） |
| 42 | PATCH | `/org/{id}` | 役職を変える・付け替える（**管理系**） | 200 `OrgNode` | `org_write` の plan → `SqliteStore::write_tx` の中の `org_write::apply`（store `org_upsert_tx`） |
| 43 | DELETE | `/org/{id}` | 役職を消す。仕事を抱えていたら 409（**管理系**） | 204 | `org_write` の plan → `SqliteStore::write_tx` の中の `org_write::apply`（store `org_delete_tx`） |
| 44 | GET | `/projects` | 案件の一覧（新しい順。ADR-0033 D2）。各項目に状態の要約・task の状態別件数・最終活動時刻・人待ちの件数と最古の時刻（ADR 2026-10-27-project-brief D4） | `ProjectList` | store `project_list` + `project_briefs` + 受信箱 |
| 45 | POST | `/projects` | 案件を投げる（`status = proposed`。直後に秘書の run が起きるので**管理系**。Phase 27） | 201 `Project`（`Location`） | store `project_create` |
| 46 | GET | `/projects/{id}` | 案件 + 途中目標 + 仕事の木 | `ProjectDetail` | store（`project_id` で絞った `tasks`） |
| 47 | PATCH | `/projects/{id}` | 案件の状態を変える | 200 `Project` | store `project_set_status` |
| 48 | POST | `/projects/{id}/milestones` | **ADR-0079 R5a で撤去（410 `removed_by_adr_0079`。§3.125.8）**。旧: 途中目標を足す（`seq` はストアが採番） | 410 `Problem`（旧 201 `Milestone`（`Location`）） | store `milestone_create` |
| 49 | PATCH | `/milestones/{id}` | **ADR-0079 R5a で撤去（410 `removed_by_adr_0079`。§3.125.8）**。旧: 途中目標の状態を変える（SPEC §7 のアジャイル） | 410 `Problem`（旧 200 `Milestone`） | store `milestone_set_status` |
| 50 | GET | `/org/{id}/messages` | そのノードとのやり取り（古い順。ADR-0033 D4、Phase 24） | `MessageList` | store `message_list` |
| 51 | POST | `/org/{id}/messages` | そのノードに話しかける（**管理系**） | 202 `MessageAccepted` | `task_ops::conversation::start` |
| 52 | GET | `/notify` | Discord への通知の設定と直近の送信（ADR-0037、Phase 39。URL は出さない） | `NotifyView` | 設定 + store `notification_recent` |
| 53 | POST | `/notify/test` | テスト送信を 1 回（**管理系: `token_file` 未設定でも 401**） | 200 `NotifyTestResult` | celeris（`[secrets]` の webhook へ POST） |
| 54 | POST | `/milestones/{id}/decide` | **ADR-0079 R5a で撤去（410 `removed_by_adr_0079`。§3.125.8）**。旧: 途中目標の判定（`ok` / `discuss` / `ng`。ADR-0038 D2、Phase 41）（**管理系**） | 410 `Problem`（旧 202 `MilestoneDecided`） | `task_ops::milestone_review::decide` |
| 55 | GET | `/releases` | リリース一覧・検証状態・`current`/`previous`・引き継ぎの進行（ADR-0040 D6、Phase 48） | `Releases` | `[selfdeploy] releases_dir` のファイル + store `instance_list` |
| 56 | POST | `/releases/{sha12}/promote` | そのリリースへ昇格する（`promote.sh` を起こして 202）（**管理系: `token_file` 未設定でも 401**） | 202 `ReleasePromoteAccepted` | celeris（`<release>/scripts/promote.sh` を detached で起動） |
| 57 | GET | `/projects/{id}/repos` | その案件のリポジトリ（primary が先頭。ADR-0043 D1、Phase 52） | `RepoList` | store `repo_list` |
| 58 | POST | `/projects/{id}/repos` | リポジトリを足す（**管理系: `token_file` 未設定でも 401**） | 201 `ProjectRepo` | store `repo_create` |
| 59 | PATCH | `/repos/{id}` | リポジトリを変える（名前・場所・`run`・primary。**管理系**） | 200 `ProjectRepo` | store `repo_update` |
| 60 | DELETE | `/repos/{id}` | リポジトリを消す。未終端のタスクが使っていたら 409（**管理系**） | 204 | store `repo_delete` |
| 61 | GET | `/tasks/{id}/tree` | タスクの作業ツリーの一覧（ADR-0043 D6） | `TreeView` | `worktree.json` + ファイル |
| 62 | GET | `/tasks/{id}/tree/file` | そのファイルの本文（テキスト 512 KiB まで） | `TreeFileView` | ファイル |
| 63 | PATCH | `/tasks/{id}` | タスクを編集する（題名・目的・受け入れ条件・優先度・ラベル・種類・リポジトリ・担当・役割・tier・アダプタ・途中目標・依存・予算。ADR-0044 D1 + ADR-0043 D2、Phase 53）（**管理系**） | 200 `TaskEditResult` | `task_ops::edit::edit_task` |
| 64 | GET | `/tasks/{id}/comments` | そのタスクのコメント（古い順。ADR-0044 D2） | `CommentList` | store `comments_for` |
| 65 | POST | `/tasks/{id}/comments` | 人のコメント。状態に応じて**割り込み**・回答・記録になる（**管理系**） | 201 `CommentResult` | `task_ops::comment::post_human_comment` |
| 66 | POST | `/tasks/{id}/reopen` | 終端のタスクを同じ worktree のまま再開する（`done`/`failed` → `ready`）（**管理系**） | 200 `TransitionResult` | `task_ops::comment::reopen` |
| 67 | GET | `/tasks/{id}/timeline` | 起きたこと 1 本（イベント・コメント・認可・報告・委譲・リリース・取り込み。ADR-0044 D5） | `Timeline` | store + `[selfdeploy] releases_dir` |
| 68 | GET | `/tasks/{id}/changes` | リポジトリごとの差分の要約と取り込みの記録（ADR-0043 D5、Phase 54） | `ChangesView` | `worktree.json` + `git` + store |
| 69 | GET | `/tasks/{id}/changes/{repo}/diff` | 1 ファイルの unified diff（200 KiB で切る） | `ChangeDiffView` | `git diff` |
| 70 | POST | `/tasks/{id}/changes/{repo}/integrate` | 取り込む（`merge` / `pr` / `discard`）（**管理系: `token_file` 未設定でも 401**） | 200 `IntegrateResult` | `git` / `gh` + store |
| 71 | POST | `/tasks/{id}/changes/{repo}/pr/merge` | その PR を Celeris から merge する（**管理系**） | 200 `IntegrateResult` | `gh pr merge` + store |
| 72 | GET | `/projects/{id}/integrations` | その案件の PR と取り込み（タスク × リポジトリごとに最新の 1 件） | `ProjectIntegrations` | store + `gh pr view` |
| 73 | GET | `/integrations?state=` | 取り込み状態の一覧（state は任意。値は `unintegrated` / `integrated` / `discarded` / `held` / `not_applicable`。`not_applicable` は遠隔 repo など sweep の対象外の行） | `IntegrationList` | store |
| 74 | GET | `/tasks/{id}/integrations` | タスクのリポジトリ別取り込み状態 | `IntegrationList` | store |
| 75 | POST | `/tasks/{id}/integrations/{repo}/merge` | merge 依頼。既に default branch の祖先なら integrated、未到達なら既存 integration request を起票。409: `default_branch_unresolvable`（既定 branch を解決できない・記録なし）、`checkout_busy`（人のチェックアウトが既定 branch を未コミットで出している。`unintegrated` のまま reason を書き換え依頼を起票）、`invalid_transition`（`not_applicable` の行。既定 branch の解決が先に走るので、解決できなければ `default_branch_unresolvable` が先に返る） | `IntegrationActionResult` | store + git |
| 76 | POST | `/tasks/{id}/integrations/{repo}/discard` | 取り込みを破棄（`reason` 必須）。`not_applicable` の行は 409 `invalid_transition`（遷移不可） | `IntegrationActionResult` | store |
| 77 | POST | `/tasks/{id}/integrations/{repo}/hold` | 取り込みを保留（`reason` 必須）。`not_applicable` の行は 409 `invalid_transition`（遷移不可） | `IntegrationActionResult` | store |
| 78 | POST | `/tasks/{id}/integrations/{repo}/reopen` | held/discarded を unintegrated に戻す。`not_applicable` の行は 409 `invalid_transition`（遷移不可） | `IntegrationActionResult` | store |
| 78a | POST | `/tasks/{id}/integration-requests/{request}/integrate-task` | 未回答の統合の依頼（origin `delivery`）の衝突を解く integrate task を起票し、依頼と結ぶ（**管理系**。ADR 2026-10-28-cos-integrate-task）。410 `integration_request_gone`、409 `integrate_task_exists`・`integrate_task_escalated`、422 `integrate_task_unsupported_origin`・`repository_required` | 201 `IntegrateTaskResult` | store |
| 73 | POST | `/projects/{id}/cancel` | 案件を中止し、属する非終端タスクと途中目標を連鎖で `cancelled` にする（ADR-0044 D6、Phase 55。**管理系: `token_file` 未設定でも 401**） | 200 `ProjectLifecycle` | `task_ops::lifecycle` |
| 74 | POST | `/projects/{id}/pause` | 案件を一時停止する（属するタスクは dispatch されない。**管理系**） | 200 `ProjectLifecycle` | `task_ops::lifecycle` |
| 75 | POST | `/projects/{id}/resume` | 一時停止を解く（`paused_from` へ戻す。**管理系**） | 200 `ProjectLifecycle` | `task_ops::lifecycle` |
| 76 | POST | `/projects/{id}/archive` | 終端の案件をアーカイブする（一覧から既定で隠れる。**管理系**） | 200 `ProjectLifecycle` | `task_ops::lifecycle` |
| 77 | POST | `/projects/{id}/unarchive` | アーカイブを解除する（**管理系**） | 200 `ProjectLifecycle` | `task_ops::lifecycle` |
| 77a | PUT | `/projects/{id}/status` | 案件の状態の要約を全置換で書く（ADR 2026-10-27-project-brief。§3.48a。**管理系**。CoS は `project.status_put`） | 200 `ProjectBrief` | store `project_briefs` |
| 77b | GET | `/projects/{id}/controller` | 案件の controller の状態・未処理の wake・最後の判断・今日の使用量・`summary`（未達・達成・待機の理由・承認の範囲・次の wake・guard の上限・最後の判断の追跡。ADR 2026-11-04-project-controller A1・第 3 フェーズ P2-J。§3.48b。行が無ければ mode `off`） | 200 `ProjectControllerView` | store `project_controller_state` |
| 77c | PUT | `/projects/{id}/controller` | controller の mode を変える `{mode, expected_revision, reason}`（§3.48b。**管理系**。上げるのは人だけ、`shadow` 以上は許可リストの案件だけ（403 `project_controller_not_allowed`）、revision 違いは 409。CoS は `project.controller_put` で `off` だけ） | 200 `ProjectControllerView` | store `project_controller_state` |
| 77d | POST | `/projects/{id}/controller/wake` | 外部待ちの解除の wake を積む `{external_ref, note, idempotency_key}`（§3.48b。**管理系**。同じ key は 1 件、mode `off` なら積まない。CoS は `project.controller_wake`） | 200 `{wake_key, added}` | store `project_wakes` |
| 77e | GET | `/projects/{id}/controller/decisions` | controller の判断の記録（新しい順、`?before=<判断 id>&limit=`、既定 50・上限 200） | 200 `{items: [ProjectControllerDecision]}` | store `project_controller_decisions` |
| 77f | GET | `/projects/{id}/roadmap` | 案件の Roadmap（ADR 2026-11-04-project-controller 付記 A5。§3.48c。今の approved の版、`?version=<n>` で過去の版。無ければ 404 `roadmap_not_found`） | 200 `Roadmap` | store `project_roadmap_versions` |
| 77g | GET | `/projects/{id}/roadmap/history` | 版の行と Outcome の記録の全部（§3.48c） | 200 `RoadmapHistory` | store `project_roadmap_versions`・`project_roadmap_outcome_events` |
| 77h | POST | `/projects/{id}/roadmap/proposals` | 版の提案 `{base_version, change_reason, outcomes[]}`（§3.48c。**管理系**。今の版は変えない。土台違いは 409 `roadmap_version_conflict`、approved の id を消すと 422 `roadmap_outcome_id_removed`。CoS は `project.roadmap_propose`） | 201 `RoadmapVersion` | store `project_roadmap_versions` |
| 77i | POST | `/projects/{id}/roadmap/proposals/{version}/decide` | 人の決定 `{decision: approve\|reject, note}`（§3.48c。**人の token だけ**、他は 403 `roadmap_decide_requires_human`。approve で前の版は `superseded`。CoS は EXCLUDED `human_only`） | 200 `RoadmapVersion` | store `project_roadmap_versions` |
| 77j | POST | `/projects/{id}/roadmap/outcomes/{oid}/status` | Outcome の状態の記録 `{status: open\|in_progress\|reached, evidence_refs, reason}`（§3.48c。**人の token だけ**（403 `roadmap_status_requires_human`）。`reached` は evidence の root を Rust が確かめる（422 `roadmap_evidence_*`）。`dropped` は版で付ける（422 `roadmap_drop_needs_version`）。CoS は EXCLUDED `human_only`） | 200 `Roadmap` | store `project_roadmap_outcome_events` |
| 77k | GET | `/projects/{id}/authority` | 人の許可範囲（authority ledger。ADR 2026-11-04-project-controller A7。§3.48d）: 許可（`state` と根拠の抜粋つき）・提案・監査（suggestion・observed outcome・actual actor・human decision）。77k〜77q の `{id}` に `global` を書くと全案件に効く台帳（ADR 2026-11-11-cos-standing-context D4。行の `project_id` は `*`、範囲は `{"kind":"global","ref":"*"}`、分類は `job_wait_extend` だけ、期限は 3660 日まで） | 200 `AuthorityView` | store `authority_grants`・`authority_proposals`・`authority_audit` |
| 77l | POST | `/projects/{id}/authority/grants` | 許可を作る `{scope, action_class, source, expires_at, budget, note, question_key?, proposal_id?}`（§3.48d。**人の token だけ**。根拠は人の発言・人の決定・人の承認・永続の認可。それ以外・`human_required`・期限や範囲の不正は 422） | 201 `AuthorityGrantView` | store `authority_grants` |
| 77m | POST | `/projects/{id}/authority/grants/{g}/revoke` | 許可を取り消す（**管理系**。誰でも。CoS は `authority.grant_revoke`） | 200 `AuthorityGrantView` | store `authority_grants` |
| 77n | POST | `/projects/{id}/authority/check` | 読み取りの判定 `{action_class, scope, question_key?}` → `{allow, grant_id, reason, source, source_excerpt, answered}`（**管理系**。不明な分類・範囲・根拠・前の結果は 200 の拒否。CoS は `authority.check`） | 200 `AuthorityCheckResult` | store（読み取り） |
| 77o | POST | `/projects/{id}/authority/proposals` | 人の発言を引いた許可の提案（**管理系**。CoS は `authority.grant_propose`。同じ `question_key` は 1 回だけ通知し、答えの後・既に許可がある時は 409） | 200 `ProposalResult` | store `authority_proposals`・notice |
| 77p | POST | `/projects/{id}/authority/proposals/{p}/dismiss` | 提案を断る（**人の token だけ**。以後同じ問いは 409） | 200 `AuthorityProposal` | store `authority_proposals` |
| 77q | POST | `/projects/{id}/authority/audit/{a}/outcome` | 結果が不明な使用を人が確かめて閉じる `{state: applied\|failed, note}`（**人の token だけ**。`failed` は予算を戻す） | 200 `{audit_id, state}` | store `authority_audit` |
| 77r | POST | `/objectives/decide` | 目的ごとの CoS の判断（統合・採用・保留・棄却・終了）を 1 行追記する（CoS operation `objective.decide` だけ。§3.129b） | 200 `OperationView` | store `objective_decisions` |
| 78 | POST | `/milestones/{id}/cancel` | **ADR-0079 R5a で撤去（410 `removed_by_adr_0079`。§3.125.8）**。旧: 途中目標を中止し、属する非終端タスクを連鎖で `cancelled` にする（**管理系**） | 410 `Problem`（旧 200 `MilestoneLifecycle`） | `task_ops::lifecycle` |
| 79 | POST | `/milestones/{id}/pause` | **ADR-0079 R5a で撤去（410 `removed_by_adr_0079`。§3.125.8）**。旧: 途中目標を一時停止する（**管理系**） | 410 `Problem`（旧 200 `MilestoneLifecycle`） | `task_ops::lifecycle` |
| 80 | POST | `/milestones/{id}/resume` | **ADR-0079 R5a で撤去（410 `removed_by_adr_0079`。§3.125.8）**。旧: 一時停止を解く（**管理系**） | 410 `Problem`（旧 200 `MilestoneLifecycle`） | `task_ops::lifecycle` |
| 81 | GET | `/projects/{id}/docs` | 案件の文書のツリー（`?q=` は `git grep -il`。ADR-0044 D7、Phase 57） | `DocsTree` | `git ls-tree` / `git log` |
| 82 | GET | `/projects/{id}/docs/page` | ページ 1 枚（raw / html / front matter / 履歴 / etag） | `DocPage` | `git show` / `git log` |
| 83 | POST | `/projects/{id}/docs/init` | 文書リポジトリを用意する（無い案件だけ。**管理系**） | 200 `DocsInitResult` | `git init` + store |
| 84 | PUT | `/projects/{id}/docs/page` | ページを既定のブランチに直接コミットする（**管理系**） | 200 `DocPageResult` | 一時 worktree + `git commit` |
| 85 | DELETE | `/projects/{id}/docs/page` | ページを消す（**管理系**） | 200 `DocPageResult` | 一時 worktree + `git commit` |
| 86 | POST | `/tasks/{id}/artifacts/promote` | 成果物をページに昇格する（**管理系**） | 200 `DocPageResult` | 成果物 + 一時 worktree |
| 89 | GET | `/tasks/{id}/runs/{run_id}/events` | その run のイベントだけ（折り畳んだ進行を開いたとき） | `EventsPage` | store `event_rows_for` |
| 90 | GET | `/knowledge/tree` | 知識ベースのツリー（`?scope=` / `?q=`。ADR-0047、Phase 61） | `KnowledgeTree` | `index.json` + `grep` |
| 91 | GET | `/knowledge/page` | ページ 1 枚（raw / html / front matter / 履歴 / etag） | `KnowledgePage` | ファイル + 履歴 |
| 92 | PUT | `/knowledge/page` | ページを 1 件 1 コミットで書く（**管理系**） | 200 `KnowledgePageResult` | ファイル + コミット |
| 93 | GET | `/knowledge/inbox` | `_inbox/` の候補（出典・取り込み先・添付の provenance つき） | `KnowledgeInbox` | ファイル + `chat_attachment_refs` |
| 93a | GET | `/knowledge/inbox/{id}` | 候補 1 件（添付の provenance つき） | `KnowledgeCandidate` | ファイル + `chat_attachment_refs` |
| 93b | POST | `/knowledge/inbox` | 候補を 1 件作る（添付の pin つき。**管理系**、CoS は `knowledge.record`） | 201 `KnowledgeRecordResult` | ファイル + コミット + `chat_attachment_refs` |
| 94 | POST | `/knowledge/inbox/{id}/accept` | 候補を正本に取り込む（**管理系**） | 200 `KnowledgePageResult` | ファイル + コミット |
| 95 | POST | `/knowledge/inbox/{id}/reject` | 候補を捨てる（**管理系**） | 200 `KnowledgeRejectResult` | ファイル + コミット |
| 97 | GET | `/llm/sources` | LLM source ごとの到達性・残量・cooldown・直近 1 時間の要求数（ADR-0053 D4。`[llm_proxy]` が無効なら 409） | `LlmSourcesView` | celeris の `LlmSourcesReader` |
| — | GET | `/llm/sources/{source_id}` | source 1 件の詳細（一覧と同じ catalog・health view） | `LlmSourceView` | celeris の `LlmSourcesReader` |
| 103 | GET | `/harnesses` | LLM harness 宣言・適格規則・route candidates | `Vec<HarnessView>` | celeris の `HarnessesReader` |
| — | GET | `/harnesses/{harness_id}` | harness 1 件の詳細（不明 id は 404） | `HarnessView` | celeris の `HarnessesReader` |
| 99 | GET | `/mcp/clients` | MCP クライアントの一覧（トークンの値は出ない。ADR-0056 D4） | `McpClientsView` | store `mcp_clients` |
| 100 | GET | `/mcp/calls` | MCP の呼び出しログ（`?client=`） | `McpCallsView` | store `mcp_calls` |
| 101 | GET | `/skills` | skill の一覧（name / description / updated / mounted_by。ADR-0056 D3 続き、Phase 82） | `SkillList` | KB `skills/` + org |
| 102 | GET | `/skills/{name}` | `SKILL.md` 本文と付属ファイルの一覧 | `SkillDetailView` | KB `skills/<name>/` |
| 103 | PUT | `/skills/{name}` | skill を作る・更新する（**管理系**） | 200 `SkillPutResult` | ファイル + コミット |
| 104 | DELETE | `/skills/{name}` | skill を消す（mount されていれば 409 `skill_mounted`。**管理系**） | 204 | ファイル + コミット |
| 105 | POST | `/org/{id}/skills` | ノードに skill を mount する（**管理系**） | 200 `OrgNode` | store |
| 106 | DELETE | `/org/{id}/skills/{skill}` | ノードから skill を unmount する（**管理系**） | 200 `OrgNode` | store |
| 107 | GET | `/tasks/{id}/routing` | なぜその担当・harness・lane・model になったか（run ごとの監査と routing の出自。ADR-0069 D5） | `TaskRoutingView` | `task_ops::routing_audit` |
| 108 | POST | `/tasks/{id}/accept` | `draft` だけを `ready` にする（ADR-0070 D2 追記。§3.125.6）（**管理系**） | `TransitionResult` | `task_ops::gate::accept` |
| 109 | POST | `/tasks/{id}/retry` | `failed` / `cancelled` のタスクを複製してやり直す（§3.63・§3.125.6）（**管理系**） | 201 `RetryResult`（`Location`） | `task_ops::retry` |
| — | POST | `/tasks/{id}/delivery/prepare-failure/{release}/close` | 開いた準備失敗を閉じる（管理系）。body `{reason, note}`。reason は `wait_release`・`dismissed`、後者の note は必須。200 / 409 / 400。主体は token から取得 | `Delivery` | `task_ops::delivery::close_prepare_failure_via` |
| 110 | POST | `/tasks/{id}/rereview` | `done`（または最終レビューの不合格だけで `failed`）の task の最終レビューをやり直す（**管理系**） | `TransitionResult` | `task_ops::comment::rereview` |
| 111 | POST | `/tasks/{id}/pause` | task の subtree を一時停止する（ADR-0079 D13。§3.125.9）（**管理系**） | `TaskPauseResult` | `task_ops::lifecycle::pause_task` |
| 112 | POST | `/tasks/{id}/resume` | subtree の一時停止を解く（§3.125.9）（**管理系**） | `TaskPauseResult` | `task_ops::lifecycle::resume_task` |
| 113 | GET | `/llm/accounts` | アカウントのプール（claude-code / codex。ADR-0024・ADR-0025）と暗黙アカウント、各アカウントの実効上限（§3.29） | `AccountList` | `[accounts]` のディレクトリ + スナップショット + `account_limits` |
| 114 | POST | `/llm/sources/{source_id}/accounts` | アカウントを足す（§3.30）（**管理系**） | 201 `AccountView`（`Location`） | celeris（ディレクトリ作成） |
| 115 | DELETE | `/llm/sources/{source_id}/accounts/{account_id}` | アカウントを消す（使用中は 409。§3.31）（**管理系**） | 200 `{}` | celeris（`AdminRequest`） |
| 116 | POST | `/llm/sources/{source_id}/accounts/{account_id}/check` | アカウントの疎通確認（§3.32）（**管理系**） | `AccountCheckResponse` | celeris（`AdminRequest`） |
| 117 | POST | `/llm/sources/{source_id}/accounts/{account_id}/login` | ログインの中継を始める（§3.33）（**管理系**） | `AccountLoginStart` | celeris（`AdminRequest`） |
| 118 | POST | `/llm/sources/{source_id}/accounts/{account_id}/login/code` | ログインのコードを渡す（§3.34）（**管理系**） | `AccountLoginResult` | celeris（`AdminRequest`） |
| 119 | DELETE | `/llm/sources/{source_id}/accounts/{account_id}/login` | 進行中のログインを取り消す（§3.35）（**管理系**） | 200 `{}` | celeris（`AdminRequest`） |
| 120 | PUT | `/clusters/{id}/settings` | クラスタの `work_dir` を設定する（**管理系**） | `ClusterSettingsView` | store |
| 121 | GET | `/org/{id}/memory` | そのノードの覚え書き（`?project=`。`[memory] dir` が無ければ 409。§3.62） | `MemoryView` | `[memory] dir` のファイル |
| 122 | GET | `/reports` | 報告の一覧（ADR-0033 D3。§3.50） | `ReportList` | store |
| 123 | GET | `/reports/{id}` | 報告 1 件（§3.51） | `ReportDetail` | store |
| 126 | GET | `/approvals` | 認可の一覧（`?pending=&project=&node=`。ADR-0033 D5。§3.56） | `ApprovalList` | store |
| 127 | POST | `/approvals/{id}/decide` | 認可を決める（§3.57）（**管理系**） | `ApprovalDecideResult` | store + task-ops |
| 128 | GET | `/standing-rules` | 永続の認可の一覧（`?node=`。§3.58） | `StandingRuleList` | store |
| 129 | POST | `/standing-rules` | 永続の認可を足す（§3.59）（**管理系**） | 201 `StandingRule` | store |
| 130 | DELETE | `/standing-rules/{id}` | 永続の認可を消す（§3.60）（**管理系**） | 204 | store |
| 131 | POST | `/projects/{id}/plan` | **ADR-0079 R5a で撤去（410 `removed_by_adr_0079`。§3.125.8）**。旧: 案件の分解・案件計画（§3.61） | 410 `Problem`（旧 202 `ProjectPlanAccepted`） | `crate::project_plan` |
| 132 | POST | `/projects/{id}/project-plan/{version}/decide` | **ADR-0079 R5a で撤去（410。§3.125.8）**。旧: 案件計画の版の承認・却下（ADR-0074 D3.3） | 410 `Problem`（旧 202 `ProjectPlanDecided`） | `crate::project_plan` |
| 133 | GET | `/projects/{id}/docs/maintenance` | repository docs の監査・提案・方針・保存済みの報告（ADR-0068。`docs/guides/repository-documentation-maintenance.md`） | `{audit, proposal, policy, saved_report}` | `task_ops::docs_maintenance` |
| 134 | POST | `/projects/{id}/docs/maintenance` | docs 整理の監査・方針の採用・計画の承認・適用（本文 `MaintenanceAction`: `audit` / `adopt` / `approve` / `apply`）（**管理系**） | 動作ごとの JSON（`{policy}` / `{approved, plan}` / `{sha, worktree, merged, task_id}` など） | `task_ops::docs_maintenance` |
| 135 | GET | `/tasks/{id}/execution` | 計画・WU・run・metrics・ExecutionPhase をまとめた実行の詳細（ADR-0072 D19。§3.125.1） | `TaskExecutionView` | `task_ops::view` + `task_ops::execution` |
| 136 | GET | `/tasks/{id}/execution-plan` | 有効な ExecutionPlan と WU・版の履歴（§3.125.2） | `ExecutionPlanView` | `task_ops::execution::active_plan` |
| 137 | POST | `/tasks/{id}/execution-plan` | 人の計画を採用する（新規だけ。§3.125.3）（**管理系**） | 201 `ExecutionPlanView` | `task_ops::execution::adopt_human_plan` |
| 138 | PUT | `/tasks/{id}/execution-plan` | 人の計画の採用、有効な計画があれば人の replan（§3.125.3）（**管理系**） | 201 / 200 `ExecutionPlanView` | `task_ops::execution::{adopt_human_plan, replan}` |
| 139 | POST | `/tasks/{id}/tree/adopt` | 採用済みの /3 の計画の unit に既存の task を結ぶ（ADR-0079 D15。§3.125.4）（**管理系**） | `AdoptionOutcome` | `task_ops::tree_adopt::adopt` |
| 140 | POST | `/tasks/{id}/execution/phase-gate` | 途中確認中の task を判定する（`continue` / `replan` / `withdraw`。§3.125.11）（**管理系**） | `TransitionResult` | `task_ops::phase_gate` |
| 141 | POST | `/tasks/{id}/execution/plan-gate` | root の計画の人の承認（ADR-0079 D8。§3.125.12）（**管理系**） | `TransitionResult` | `task_ops::plan_gate` |
| 142 | POST | `/tasks/{id}/execution/decompose` | 実行の形（`compound` / `atomic`）を人が決め直す（§3.125.7）（**管理系**） | `DecomposeResult` | `task_ops::regate::set_execution_mode` |
| 143 | GET | `/tasks/{id}/task-tree` | 再帰的な task の木と roll-up（`?root=`。ADR-0079 D11。§3.125.10） | `TaskTreeView` | `task_ops::tree_view::task_tree` |
| 144 | GET | `/metrics/execution` | 期間で集計した gate の判定分布・completion rate など（`?since=&group_by=`。§3.125.5） | `ExecutionMetricsSummary` | `task_api::stats` |
| 145 | GET | `/metrics/scratch` | scratch pool の観測値（ADR-0075 D6。`celerisctl scratch status --json` と同じ形。まだ無ければ 404 `scratch_unavailable`） | `ScratchStatus` | スナップショット |
| 146 | GET | `/decisions` | 決定の要求の一覧（`?open=&root_id=`。ADR-0079 D7。§3.125.13） | `DecisionList` | `task_ops::decision::list` |
| 147 | GET | `/tasks/{id}/decisions` | その task の subtree の決定（`?open=`。§3.125.13） | `DecisionList` | `task_ops::decision::for_subtree` |
| 148 | POST | `/decisions/{id}/answer` | 決定に答える（§3.125.13）（**管理系**） | `DecisionOutcome` | `task_ops::decision::answer` |
| 149 | POST | `/decisions/{id}/withdraw` | 決定を取り下げる（§3.125.13）（**管理系**） | `DecisionOutcome` | `task_ops::decision::withdraw` |
| 150 | POST | `/decisions/{id}/revise` | 回答済みの決定の答えを変える（§3.125.13）（**管理系**） | `DecisionOutcome` | `task_ops::decision::revise` |
| 151 | GET | `/tasks/{id}/browser/policy` | task の browser policy（ADR-0080） | `{policy}` | store |
| 152 | PUT | `/tasks/{id}/browser/policy` | task の browser policy を設定する（**管理系**） | `{updated: true}` | store |
| 153 | POST | `/tasks/{id}/browser/requests` | 登録待ち・承認待ちを開く（§3.118）（**管理系**） | 201 / 200 `BrowserRequestResult` | `crate::browser` |
| 154 | GET | `/tasks/{id}/browser/waits` | その task の wait（§3.119） | `BrowserWaitList` | store |
| 155 | GET | `/browser/waits` | 人の対応待ちの wait（§3.120） | `BrowserPendingList` | store |
| 156 | POST | `/tasks/{id}/browser/waits/{wait_id}/credential` | 手動登録の credential を broker に渡す（§3.121）（**管理系** + attestation） | `BrowserWaitResult` | `crate::browser` + credential broker |
| 157 | POST | `/tasks/{id}/browser/waits/{wait_id}/registered` | broker の receipt で登録済みにする（§3.122）（**管理系** + attestation） | `BrowserWaitResult` | `crate::browser` |
| 158 | POST | `/tasks/{id}/browser/waits/{wait_id}/decision` | 使用の承認・拒否（§3.123）（**管理系** + attestation） | `BrowserWaitResult` | `crate::browser` |
| 159 | POST | `/tasks/{id}/browser/waits/{wait_id}/revoke` | 未消費の承認を失効させる（§3.124）（**管理系** + attestation） | `BrowserWaitResult` | `crate::browser` |
| 160 | GET | `/browser/identities` | Browser Identity の一覧（`?project_id=` 必須。ADR-0101） | `{identities}` | `crate::browser_identity` |
| 161 | POST | `/browser/identities` | Browser Identity を登録する（**管理系**） | 201 `{identity}` | `crate::browser_identity` |
| 162 | DELETE | `/browser/identities/{id}` | Browser Identity を消す（**管理系**） | `{identity}` | `crate::browser_identity` |
| 163 | POST | `/browser/identities/{id}/revoke` | Browser Identity を失効させる（**管理系**） | `{identity}` | `crate::browser_identity` |
| 164 | POST | `/browser/identities/{id}/restore` | identity を開封して稼働中の隔離 session の controller に渡す（ADR-0101 D3 / ADR-0108 D5。attestation 必須）（**管理系**） | 204 | `crate::browser_identity` |
| 165 | POST | `/tasks/{id}/browser/live/{run}/{session}/grant` | Live View の閲覧許可を得る（GUI 署名の assertion） | `GrantResponse` | `crate::browser_live` |
| 166 | POST | `/tasks/{id}/browser/live/{run}/{session}/check` | 閲覧許可を確かめる | `CheckResponse` | `crate::browser_live` |
| 167 | POST | `/tasks/{id}/browser/live/{run}/{session}/read` | Live View の event を読む | `ReadResponse` | store `browser_live_after` |
| 168 | POST | `/tasks/{id}/browser/live/{run}/{session}/events` | Live View の event を追記する（daemon bearer） | `EventResponse` | store `browser_live_append` |
| 169 | POST | `/tasks/{id}/browser/live/{run}/{session}/frames` | owner 専用の揮発 frame stream（4-byte length + binary body、no-store） | binary stream | `crate::browser_live` |
| 175 | GET | `/releases/{sha12}/promotion-preview` | `current` から対象リリースまでに入る全リリースの要約（同じ task は 1 回。§3.67a。ADR 2026-10-04-release-notes） | `ReleasePromotionPreview` | `crate::releases` |
| 176 | GET | `/deliveries` | 配送記録の task と commit の対応（`release.sh` が notes の task 判別に使う。§3.67b） | `DeliveryList` | store `delivery_list` |
| 177 | GET | `/tasks/{id}/work-units/{wu_id}/check-log` | 統合 WU の検査・葉の WU の受け入れ検査（実行中・済み）のログの末尾（§3.126.19。ADR 2026-10-04-integration-check-progress、ADR-0040 付記 2026-10-04） | `WorkUnitCheckLog` | events + ファイル |
| 178 | GET | `/chat/threads` | CoS チャットのスレッド一覧（§3.128） | `ChatThreadListResponse` | `crate::chat` + task-core chat store |
| 179 | POST | `/chat/threads` | スレッドを作る（`client_thread_id` で冪等）（**管理系**） | 201 `ChatThreadResponse` | `crate::chat` |
| 180 | GET | `/chat/threads/{t}` | スレッドの詳細と実行中の run | `ChatThreadDetailResponse` | `crate::chat` |
| 181 | PATCH | `/chat/threads/{t}` | 題名・状態の変更（`expected_revision`）（**管理系**） | `ChatThreadResponse` | `crate::chat` |
| 182 | GET | `/chat/threads/{t}/messages` | メッセージ一覧（`before_seq` / `after_seq`） | `ChatMessageListResponse` | `crate::chat` |
| 183 | POST | `/chat/threads/{t}/messages` | 人の発言を受け付ける（`queue` / `interrupt`）（**管理系**） | 202 `ChatPostMessageResponse` | `crate::chat` |
| 184 | DELETE | `/chat/threads/{t}/messages/{m}` | queued の人の発言を取り消す（**管理系**） | `ChatMessageResponse` | `crate::chat` |
| 185 | POST | `/chat/threads/{t}/stop` | run を止める（**管理系**） | 202 `ChatStopResponse` | `crate::chat` |
| 186 | POST | `/chat/threads/{t}/resume-queue` | 停止で止まった queue を再開する（**管理系**） | `ChatThreadResponse` | `crate::chat` |
| 187 | GET | `/chat/threads/{t}/runs/{r}` | run の状態 | `ChatRunResponse` | `crate::chat` |
| 188 | GET | `/chat/threads/{t}/runs/{r}/events` | run の event（`after` / `limit`） | `ChatEventListResponse` | `crate::chat` |
| 189 | GET | `/chat/threads/{t}/stream` | スレッドの SSE（§4 のチャット stream） | `text/event-stream` | `crate::chat::stream` |
| 190 | POST | `/chat/threads/{t}/attachments` | 添付を upload する（multipart、`file` と `client_upload_id`）（**管理系**） | 201 `ChatAttachmentResponse` | `crate::chat::attachments` |
| 191 | GET | `/chat/attachments/{a}` | 添付の情報 | `ChatAttachmentResponse` | `crate::chat::attachments` |
| 192 | DELETE | `/chat/attachments/{a}` | 未参照の upload を消す（**管理系**） | 204 | `crate::chat::attachments` |
| 193 | GET | `/chat/attachments/{a}/content` | 添付のバイト列（`attachment` として返す） | バイト列 | `crate::chat::attachments` |
| 194 | GET | `/chat/attachments/{a}/preview` | 安全に再エンコードした raster の preview | バイト列 | `crate::chat::attachments` |
| 195 | POST | `/chat/attachments/{a}/references` | 添付を task / 受信箱の知識へ参照させる（**管理系**） | 200 `ChatReferenceResponse` | `crate::chat::attachments` |
| 196 | POST | `/cos/operations` | credential による CoS 監査付き変更 | 200 `OperationView` | `crate::cos::operations` |
| 197 | GET | `/cos/operations/{o}` | CoS operation の詳細 | 200 `OperationView` | `crate::cos::operations` |
| 198 | POST | `/cos/threads/{t}/checkpoint` | run-scoped thread summary checkpoint | 200 `CheckpointResponse` | `crate::cos` |
| 199 | GET | `/cos/inbox` | 受信箱の一次対応 item（`?state` / `?limit`） | 200 `CosInboxList` | `crate::cos::inbox` |
| 200 | POST | `/cos/inbox/{i}/resolve` | CoS の一次対応（answer / observe / escalate） | 200 `ResolveResponse` | `crate::cos::inbox` |
| 201 | POST | `/cos/operations/{o}/override` | 人の取消・差し戻し（revoke / return。管理系） | 200 `OverrideResponse` | `crate::cos::override_op` |
| 227 | POST | `/cos/review-report` | 定期見直しの報告を統括 CoS チャットに 1 件出す（CoS operation `chat.review_report` だけ。§3.129a） | 200 `OperationView` | `crate::cos::review` |
| 228 | GET | `/cos/review-thread` | 統括 CoS の裏 thread（review thread。無ければ 404、作らない。§3.129a） | 200 `ChatThreadResponse` | `crate::cos::review` |
| 203 | GET | `/llm/models` | 自動発見したモデル catalog と上書き・最終発見記録（§3.127。ADR 2026-10-06 D5） | `ModelCatalogView` | store `model_catalog_list` |
| 204 | PUT | `/llm/models/{source}/{model_id}/override` | モデルの上書き（`disabled` / `tier` / `alias` / `note`）を置く | `ModelCatalogItem` | store `model_catalog_set_override` |
| 205 | DELETE | `/llm/models/{source}/{model_id}/override` | 上書きを消す（204。無ければ 404 `model_override_not_found`） | なし | store `model_catalog_delete_override` |
| 206 | POST | `/llm/models/discover` | 発見を今すぐ走らせる（202） | `DiscoverResponse` | celeris の `ModelDiscoveryHook` |
| 211 | POST | `/browser/trusted-devices` | 信頼端末を登録する（201。秘密の hash と名前。owner session の assertion）（**管理系** + assertion。§3.131.1） | `TrustedDeviceResult` | store `trusted_device_register` |
| 212 | POST | `/browser/trusted-devices/verify` | 提示された hash を検証し回転する（`readonly: true` は何も書かない。§3.131.2）（**管理系** + assertion） | `TrustedDeviceResult` | store `trusted_device_verify_and_rotate` / `trusted_device_verify_readonly` |
| 213 | GET | `/browser/trusted-devices` | 信頼端末の一覧（hash は返さない。§3.131.3）（**管理系** + header の assertion） | `TrustedDeviceList` | store `trusted_device_list` |
| 214 | DELETE | `/browser/trusted-devices/{id}` | 信頼端末を失効させる（actor 付き event。§3.131.4）（**管理系** + header の assertion） | `TrustedDeviceRevokeResult` | store `trusted_device_revoke` |
| 215 | GET | `/chat/threads/{t}/runs` | run 一覧（`before` / `limit`）と usage telemetry | `ChatRunListResponse` | `crate::chat` |
| 216 | PATCH | `/llm/sources/{source_id}/accounts/{account_id}` | アカウント（暗黙アカウントを含む）の上限 `max_runs` を設定・解除する（§3.29a）（**管理系**） | `AccountView` | celeris（`AdminRequest::AccountLimitSet`） |
| 217 | GET | `/routing/stages` | genre×harness ごとの routing の段階（`shadow`/`enforce`・since・根拠表の版・直近の `routing_stage_changed`。`?genre` / `?harness_id`。§3.126.20） | `RoutingStageList` | `task_ops::routing_stage` |
| 218 | POST | `/routing/stages` | 人の段階変更（actor `human`。`enforce` は D1 の根拠が立たなければ 409 `routing_evidence_insufficient`。§3.126.21） | `RoutingStageView` | `task_ops::routing_stage` |
| 219 | GET | `/routing/evidence` | 組ごとの最新版の根拠表（区間・D1 を満たすか。`?genre` / `?harness_id`。§3.126.22） | `RoutingEvidenceList` | `task_ops::routing_stage` |
| 220 | POST | `/routing-eval/trials` | 評価 run の試行をまとめて投入する（1 回の POST = 1 batch。同じ試行の再投入は既存行を返す＝冪等。§3.133.1） | 201 `EvalTrialsCreated` | store `insert_eval_trials` |
| 221 | GET | `/routing-eval/trials` | 評価試行の一覧（`?batch_id=` / `?status=`。`check_cmd` は返さない。§3.133.2） | `EvalTrialList` | store `eval_trials_list` |
| 222 | POST | `/routing-eval/trials/{trial_id}/cancel` | 評価試行の取り消し（`queued` / `running` だけ。終端は 409。§3.133.3） | `EvalTrialView` | store `eval_trial_cancel` |
| 223 | PUT | `/clusters/local/settings` | ローカルマシンの `workspace_root`・`max_concurrency` の上書きを全置換する（ADR 2026-10-14-local-machine-settings。§3.126.23）（**管理系**） | `LocalMachineView` | store `local_settings_set` + celeris（`AdminRequest::LocalSettingsChanged`） |
| 224 | GET | `/config/fields` | config.toml の欄の一覧（分類・反映の単位・設定ファイルの値・稼働中の値・再起動待ち・分類表。secret の値は `<redacted>`。ADR 2026-10-22-dynamic-config D1。**管理系**） | `ConfigFieldsView` | celeris（設定ファイル + 起動時の本文） |
| 225 | PATCH | `/config/fields` | 動的な欄を検証してから config.toml に書き戻し（コメント・並びは保つ）、稼働中の daemon に入れる。`{changes:[{key, value}]}`、`value: null` は欄を消す。起動時のみ・種・secret の欄、不正値は 422（`config_restart_required` / `config_invalid`）で何も変えない。人だけ（CoS の operation には無い。**管理系**） | 200 `ConfigPatchResult` | celeris + `config_events` |
| 226 | GET | `/config/events` | config の変更履歴（新しい順、最大 200 件。誰が・いつ・どの欄を・前後の値。secret の値は出ない） | `ConfigEventList` | store `config_events`（追記専用） |
| 227 | GET | `/script/domains` | TS 制御層の領域ごとの mode・active generation（id と `bundle_sha256`）・`version`（ADR 2026-11-02-ts-control-layer-boundary 付記 S2-5。§3.134.1） | `ScriptDomainList` | store `script_domain_modes` |
| 228 | PUT | `/script/domains/{domain}/mode` | TS 制御層の領域の mode を `rust` / `compare` / `canary` / `ts` に切り替える（`version` の CAS。`canary`・`ts` は人の主体だけで、同じ generation の前の段から。版の不一致は 409 `script_domain_version_conflict`。付記 S5-4。§3.134.2） | `ScriptDomainModeResult` | store `script_domain_set_mode`・`script_domain_set_canary` |
| 229 | GET | `/script/generations` | TS 制御層の generation の一覧（古い順。状態・manifest の `domains`。付記 S5-1。§3.134.3） | `ScriptGenerationList` | store `script_generations` |
| 230 | POST | `/script/generations` | 配備済みの bundle を daemon が新しい isolate で検証して `loaded` で登録する（未接続は 503 `script_runtime_unavailable`。§3.134.3） | `ScriptGenerationView` | celeris（`ScriptGenerationControl`）+ store `script_generation_record` |
| 231 | POST | `/script/generations/{id}/retire` | generation を退役させる（`active` は 409 `script_generation_active`。§3.134.3） | `ScriptGenerationView` | celeris（`ScriptGenerationControl`）+ store `script_generation_transition` |
| 232 | POST | `/script/guard/clear` | script-guard の全体の停止を解く（人の主体だけ。付記 S5-4。§3.134.4） | `ScriptGuardClearResult` | store `script_guard_clear` |
| 233 | GET | `/script/behavior-changes` | TS の方針改善の仕様の全版と記録（ADR 2026-11-03-ts-intended-behavior-change D4。§3.134.5） | `ScriptBehaviorChangeList` | store `script_behavior_changes` |
| 234 | POST | `/script/behavior-changes` | 方針改善の仕様を承認する（人の主体だけ。§3.134.5） | `ScriptBehaviorChangeApproveResult` | store `script_behavior_change_approve` |
| 235 | POST | `/script/behavior-changes/{spec_sha256}/revoke` | 承認を取り消す（認証された誰でも。§3.134.5） | `ScriptBehaviorChangeRevokeResult` | store `script_behavior_change_revoke` |
| 236 | POST | `/script/domains/{domain}/exhaustive-runs` | `lane_rules` の全入力を daemon の isolate で流す網羅を始める（人・外部 operator の主体だけ。ADR 2026-11-04 D7。§3.134.6） | `ScriptExhaustiveRun`（202） | `ScriptGenerationControl::exhaustive_start` |
| 237 | GET | `/script/domains/{domain}/exhaustive-runs` | 網羅の証拠の立場と最新の行（認証された誰でも。§3.134.6） | `ScriptExhaustiveRunList` | store `script_exhaustive_runs`・`script_exhaustive_standing` |
| 238 | POST | `/cos/knowledge-use` | CoS run の `celerisctl knowledge search\|get`（KB の根を直接読み API を通らない）の 1 回を数える（body `{op: search\|get, ok}`。`record` は operation `knowledge.record` の受け側が数えるので 422。run は credential が決める。`GET /knowledge/tree`・`GET /knowledge/page` も CoS run credential の呼び出しを受け側で数える。ADR 2026-11-12-knowledge-usage-per-run D1） | 200 `{run_id, knowledge_use}` | `crate::cos::knowledge_use` |
| 239 | PATCH | `/chat/threads/{t}/messages/{m}` | 自分の発言の本文を直す（`expected_revision`。人の token で author 本人だけ。ADR 2026-11-21-chat-discussion-mode D5） | `ChatMessageResponse` | `crate::chat::revise` + `task_core::chat_revision` |
| 240 | POST | `/chat/threads/{t}/messages/{m}/retract` | 届いた自分の発言を撤回する（本文を空にする。人の token で author 本人だけ。D5） | `ChatMessageResponse` | `crate::chat::revise` + `task_core::chat_revision` |
| 241 | GET | `/chat/threads/{t}/messages/{m}/revisions` | 発言の前の本文（`message_revised` の event、古い順。D5） | `ChatEventListResponse` | `crate::chat::revise` + `task_core::chat_revision` |
| 242 | POST | `/chat/threads/{t}/exchange/shares` | 案件 thread の発言を外部 LLM 向けに共有する（今の revision と本文の sha256 に固定。秘密の形を含む発言は 422 `exchange_secret`。人の token だけ。ADR 2026-11-22-external-llm-discussion-exchange D2.1・D4.1） | 201 `ChatExchangeShareResponse` | `crate::chat::exchange` + `task_core::discussion_exchange` |
| 243 | POST | `/chat/threads/{t}/exchange/shares/{share_id}/revoke` | 共有を取り消す（`exchange_share_revoked` を追記。人の token だけ。D2.1） | `ChatExchangeShareResponse` | `crate::chat::exchange` + `task_core::discussion_exchange` |
| 244 | GET | `/chat/threads/{t}/exchange/export` | 共有の範囲を `celeris.discussion-snapshot/1` の JSON か Markdown で書き出す（読むだけ。人の token だけ。D1.4・D4.1） | `celeris.discussion-snapshot/1`（JSON・Markdown） | `crate::chat::exchange` + `task_core::discussion_exchange` |
| 245 | POST | `/chat/threads/{t}/exchange/imports` | 人が外部 LLM との議論から選んだ要約・引用を 1 件、`discuss` の発言として取り込む（人の token だけ。D4.2・D4.3） | 201・200 `ChatExchangeImportResponse` | `crate::chat::exchange` + `task_core::discussion_exchange` |
| 246 | GET | `/projects/{id}/overview` | 案件の概要（14 項目・印・強い警告・drill-down の link。読むだけで何も書かない。ADR 2026-11-23-project-observability-publish D1。§3.135.1） | `ProjectOverview` | `handlers/project_overview.rs` + `task_ops::project_overview` |
| 247 | POST | `/chat/threads/{t}/messages/{m}/review` | chat の案を人が採用・却下・コメントする（`adopt`・`reject`・`comment`。人の token だけ、他は 403 `proposal_verdict_requires_human`。D2.1。§3.135.2） | 202 `ChatPostMessageResponse` | `crate::chat::proposal_review` + `task_core::proposal_review` |
| 248 | GET | `/tasks/{id}/publish/{manifest_id}` | publish manifest の表示（claims → evidence → 再現条件 → limitations・未解決 → 人の署名。検査と署名の状態は読むたびに導く。D3。§3.135.3） | `ManifestView` | `decisions.rs` + `crate::publish` + `task_core::publish` |
| 249 | POST | `/tasks/{id}/work-units/{wu_id}/retry` | 木の子 task の基盤の失敗で `blocked(infra)` になった unit をやり直す（ADR 2026-12-16-blocked-infra-unit-retry。§3.126.24）（**管理系**。CoS は EXCLUDED `human_only`） | `UnitRetryResult` | `task_ops::unit_retry::retry_blocked_unit` |

browser の制御（`crate::browser_control`）の 6 本は、route を定数 `BASE`（`/api/v1/tasks/{id}/browser/control/{run}/{session}`）と `format!` で組み立てて登録している（`browser_control.rs` の `routes()`）。詳細は `docs/guides/browser-capability.md`。

| メソッド | パス | 目的 | 応答型 | 出所 |
|---|---|---|---|---|
| GET | `/tasks/{id}/browser/control/{run}/{session}` | browser の制御状態（ADR-0099 D3。worker が参照） | `ControlStatus` | store `browser_control` |
| POST | `/tasks/{id}/browser/control/{run}/{session}` | pause・takeover・renew・resume・stop（署名付き assertion） | `ControlOutcome` | store `browser_control_mutate` |
| POST | `/tasks/{id}/browser/control/{run}/{session}/disconnect` | 人の操作の接続を切る | `ControlStatus` | store `browser_control_mutate` |
| POST | `/tasks/{id}/browser/control/{run}/{session}/agent/begin` | agent の操作の開始を記録する（daemon bearer） | `ControlStatus` | store `browser_control_mutate` |
| POST | `/tasks/{id}/browser/control/{run}/{session}/agent/end` | agent の操作の終わりを記録する（daemon bearer） | `ControlStatus` | store `browser_control_mutate` |
| POST | `/tasks/{id}/browser/control/{run}/{session}/auth-section` | 認証の区間を記録する | `ControlStatus` | store `browser_control_mutate` |

---

## 3. 各エンドポイント

記法: `→` は成功応答。エラーは §1.5 の共通分に加え、各項に書いたもの。

### 3.1 `GET /health` → 200 `Health`

```json
{"api_version":"1","schema_version":37,"celeris_version":"0.9.0","instance_id":"01J…",
 "started_at":"…","now":"…","db":{"journal_mode":"wal","busy_timeout_ms":5000,"filesystem":"ext4","device":"/dev/sda1"},
 "release":"a1b2c3d4e5f6","mode":"normal","role":"active","pricing_version":"2026-09-approx-1",
 "cos_policy_version":"1"}
```

- `api_version` は `"1"` 固定。互換性を壊す変更は `/api/v2` で行う（ADR-0013 D8）。
- `schema_version` は `schema_migrations` の最大版数（= `task_core::SCHEMA_VERSION`）。
- `journal_mode` は `PRAGMA journal_mode` の実測値（`"wal"` でなければ設定不備。GUI は警告を出す）。
- `db.filesystem` / `db.device` は `/proc/self/mountinfo` から引いた DB のファイルシステム種別とマウントソース。
  判定できなければ省略される（ADR-0064 D1）。
- `release` はこのプロセスのリリース（`--release <sha12>` / 環境変数 `CELERIS_RELEASE` / 既定 `"dev"`）、
  `mode` は `"normal"` か `"verify"`（`--mode`）、`role` は `"active"` / `"standby"` / `"draining"` / `"verify"`。
  昇格（`promote.sh`）と検証（`verify.sh`）は「どの版がどの役割で動いているか」をここだけで判定する。
  `role` が `standby` / `draining` の間はディスパッチャの状態を要する管理系が 503 `standby`（§1.5。ADR-0040 D3/D4）。
- `pricing_version` は費用推定に使う単価表の版（`task_core::pricing::PRICE_TABLE_VERSION`）、`cos_policy_version` は
  `[cos.triage] policy_version`（CoS が無効なら `null`）。campaign は試行の開始時にこの 2 つと `release` を観測し、
  契約 revision の宣言と照合する（ADR 2026-10-27-trial-observed-versions）。
- `mode == "verify"` のプロセスは、**`genre = "smoke"` かつアダプタが `fake` のタスクだけ**を dispatch する
  （他の ready は動かさない）。その役割・分野・プロバイダは verify モードが組み込みで足すもので、すべて偽のアダプタ
  （`adapter = "fake"`）。`GET /config` にだけ姿が出る（§3.21）。本番（`normal`）には何の影響も無い（ADR-0041 D5）。
- 無認証（1.3）。DB のパスは出さない（`GET /config` に出す）。

### 3.2 `GET /inbox` → 200 `Inbox`

計算規則は §5.1。クエリ無し（あれば 400）。応答は `task_ops::inbox::Inbox`:
`{approvals, questions, drafts, attention, browser_waits, decisions, counts}`（`counts` は各配列の件数と
DB 全体の status 別件数 `by_status`）。`attention[]` は `type` で区別する（`failed` / `requeue_limit_near` /
`unroutable` / `cluster_unavailable` / `phase_checkpoint` / `plan_approval` / `delivery_skipped` / `delivery_prepare_failed` / `stalled` / `review_resync_halted` /
`health_repeat` / `dependents_reopened`）。
`type: "unroutable"` はデーモンのスナップショット（3.20）の `task_waits[]` の `unroutable` から合成する。スナップショットがまだ無ければ出ない。
`type: "stalled"` はスナップショットの `stalled_tasks[]`（生存確認が `StallDetected` を出し、その後まだ何も起きていない task）のうち `ready` の task から合成する。
`type: "review_resync_halted"` はスナップショットの `review_resync_halted[]`（review 前の再同期が上限 `MAX_TARGET_RESYNCS` を超えて `ReviewResyncHalted` を残した task）のうち `reviewing` の task から合成する（ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse D3）。
`type: "health_repeat"` は木の root の event `health_findings_repeated` から `(root, set_sha256)` ごとに 1 件合成する（`task` は root、`sources[]` はまだ Blocked の源の task と位置 `site`（`{kind: work_unit|phase, key}` か `{kind: review}`）。源がすべて Blocked を出たか root が終端なら出ない。ADR 2026-11-08-health-enforcement-loop D4.3）。
`type: "dependents_reopened"` は依存先の task ごとに最新の event `dependents_reopened` から 1 件合成する（`task` は依存先、`pending[]` は `restored[]` のうちまだ動いていない後続（今 `draft`・`ready` で、最後の遷移の理由が `dependency_reopened`）と戻した時点の依存先、`kept[]` は event の写し）。`pending[]` が空なら出ない（`kept[]` だけの event も出ない）。ADR 2026-11-08-health-enforcement-loop D7.3）。

- `questions[].approval_id`: その質問に対応する**未決の** `approvals` の id（§3.56）。GUI はこれで
  `POST /approvals/{id}/decide`（3.57）へ直接リンクできる。行がまだ無い、または既に決定済みなら `null`。
- `browser_waits[]` は人の対応を待つ browser の wait（ADR-0080 D5）、`decisions[]` は未回答の決定の要求
  （回答は `POST /decisions/{id}/answer`。ADR-0079 D7）。

### 3.3 `GET /tasks` → 200 `TaskList`

| クエリ | 型 | 既定 | 意味 |
|---|---|---|---|
| `status` | `Status`、複数可（`?status=ready&status=running` または `status=ready,running`） | 全て | |
| `kind` | `TaskKind`、複数可 | 全て | |
| `genre` | 文字列（自由記述）、複数可（`kind` と同じ形） | 全て | `Task.genre` の完全一致（`ListFilter.genres`。ADR-0027 D1）。列挙型の検証はしない |
| `parent` | `TaskId` | — | 直接の子だけ（`ListFilter.parent_id`） |
| `project` | `ProjectId`（ULID） | — | その案件のタスクだけ（`ListFilter.project_id`。ADR-0033 D2）。ULID でなければ 400 |
| `root_only` | bool | false | `parent_id IS NULL` のものだけ。`parent` と AND で効く（同時指定は空になるだけで、エラーではない） |
| `q` | 文字列（最大 200 文字） | — | `title` / `objective` / **コメント本文**の部分一致（`ListFilter.text_contains` + `text_includes_comments`。SQLite の LIKE なので **ASCII の大文字小文字は区別しない**。`%` `_` はリテラル。ADR-0014 D2 / ADR-0044 D4）。200 文字超は 400、空文字は絞り込まない |
| `label` | 文字列（小文字 `[a-z0-9-]`）、複数可 | 全て | **AND**（指定したラベルを全部持つタスクだけ）。規則に合わない値は 400（ADR-0044 D4） |
| `category` | `feature`/`bug`/`research`/`ops`/`docs`/`other`、複数可 | 全て | OR。知らない値は 400（ADR-0044 D3/D4） |
| `assignee` | 文字列（`org_nodes.id`） | — | 完全一致（`ListFilter.assignee`）。空文字は絞り込まない |
| `milestone` | `MilestoneId`（ULID） | — | その途中目標のタスクだけ。ULID でなければ 400 |
| `tier` | `frontier`/`standard`/`cheap`、複数可 | 全て | `worker_hint.tier`（`json_extract`）。知らない値は 400 |
| `priority` | `P0`〜`P3`（大文字小文字は区別しない）または整数、複数可 | 全て | `Task.priority` の完全一致（ラベルは P0=30 / P1=20 / P2=10 / P3=0 に写す）。どちらでもなければ 400 |
| `order` | `dispatch` / `updated_desc` / `created_desc` | `updated_desc` | `ListOrder` と同じ: `dispatch` = `priority DESC, created_at ASC, id ASC`（`ready_tasks` と同じ）。`updated_desc` = `updated_at DESC, id DESC`。`created_desc` = `created_at DESC, id DESC`。他は 400 |
| `limit` | 1 以上の整数 | 100 | 0 は 400。500 を超える値は 500 に丸める |
| `archived` | bool（`1`/`0`/`true`/`false`） | `false` | `true` なら**アーカイブされた案件のタスクも返す**。既定はそれらを隠す（`ListFilter.hide_archived`。ADR-0044 D6）。案件に属さないタスクは常に見える。`GET /tasks/{id}`（個別）は既定でもそのまま見える |
| `with` | `integrations`（カンマ区切りの集合） | なし | 付けると各行に `integrations` と `promotion`（取り込み状態・release への到達）を付ける。既定は付けず、git も起動しない（ADR 2026-10-21-task-list-opt-in-integrations）。要求ごとに `task_integration_list` を 1 回、repo ごとに既定 branch の解決を 1 回、最新 release の走査を 1 回だけ行う。他の値は 400。`GET /tasks/{id}` は従来どおり常に付く |
| `cursor` | 不透明文字列 | — | 前応答の `next_cursor`（`Page<T>.next_cursor` をそのまま）。解読できない cursor は 400 |

- 知らないクエリキー、複数可でないキーの重複は 400。
- `task_ops::view::task_list`（`SqliteStore::list_page(&ListFilter, ListOrder, cursor, limit) -> Page<Task>`）を使い、`Task` を `TaskSummary` に写す（`children` / `waits` / `runnable` / `backoff_until` の付加は task-ops）。
- `total` は `Page.total`（同じフィルタでの総件数。cursor に依らない）。
- `items[].children` は `parent_id` で集計。`waits` は DB・計画・直近 daemon snapshot の待ち理由、`runnable` は ready かつ待ち理由が空であることを示す。`run_state=runnable|waiting` で絞り込める。`backoff_until` は §5.3。
- `items[].role` は `Task.role`（ADR-0016 D1）。一覧の行に役割のラベルを出すための値で、`TaskDetail.role` と同じ（役割なしは `null`）。
- `items[].genre` は `Task.genre`（ADR-0027 D1）。`role` と同じ理由で一覧の行に出す値で、`TaskDetail.genre` と同じ（分野なしは `null`）。
- `items[].assignee` は `Task.assignee`（組織のノード id。ADR-0033 D2。担当なしは `null`）、
  `items[].conversation` は**対話用タスクか**（`true` なら人への返事のための run。§3.54〜3.55）。
  仕事の木やタスク一覧から対話用タスクを隠すのに使う（API 側の絞り込みは無い。GUI がこの真偽値で弾く）。
- `items[].support` は**裏方タスクの印**: `"milestone_review"` | `"conversation"` | `"plan"` | `"compaction"` |
  `"knowledge"` | `"doc_gardener"` | `"approval"` | `"review"` | `null`。決定的な優先順（`task_core::support_kind`）で 1 つだけ付く:
  途中目標レビュー（対話 + `milestone_id`）> 対話 > 計画（`kind == "plan"`）> 圧縮（`role == "report-compressor"`）>
  知識整理（`role == "knowledge"`）> `role == "doc-gardener"` > 承認（`kind == "approval"`）> 合成レビュー（`kind == "review"`）。
  人が見る本体の仕事は `null`。GUI はこれで仕事の木から裏方を一括で外せる（`conversation` は互換のため残す）。
- `items[].labels` / `items[].category` / `items[].priority_label` / `items[].project_id` /
  `items[].milestone_id` はボードのカードが要るもの（ADR-0044 D3/D4）。
  `priority_label` は `priority`（`i32`）を P0〜P3 に丸めた文字列（30 以上 = P0、20..30 = P1、
  10..20 = P2、10 未満 = P3）。`priority`（`i32`）は互換のため残す。
- `items[].is_root_task` は案件の root task か、`items[].paused` はそのタスク自身が subtree の一時停止中か
  （ADR-0079 D13）。`items[].actions` は今この状態で許される操作（§5.4）。
- 複数のフィルタを同時に書いたら **AND**（`label` どうしも AND、`category` / `tier` / `priority` /
  `status` / `kind` / `genre` は同じキーの中では OR）。
- `counts_by_status` は**フィルタに関係なく** DB 全体の status 別件数（0 件の status は現れない）。タイトルバーの件数表示用。
- 空のときは `{"items":[],"next_cursor":null,"total":0,"counts_by_status":{…}}`。

### 3.3a `GET /tasks/counts` → 200 `TaskStatusCounts`

`GET /tasks/counts` → 200 `TaskStatusCounts` は `{ "counts_by_status": { "ready": 12, "running": 3 } }` を返す。
`SqliteStore::count_by_status` の SQLite `GROUP BY status` を使い、タスク行は取得しない。
検索語・案件・状態などの一覧条件は件数に影響せず、DB 全体の各状態を数える。0 件の状態は省略する。
クエリは受けない。読み取り専用で、`celerisctl show --json` の応答は変えない。

### 3.4 `POST /tasks` → 201 `Task`（`Location: /api/v1/tasks/{id}`。**管理系**）

`POST /tasks` と `POST /tasks/{id}/retry` の本文には任意の `idempotency_key` を指定できる。
キーは 1〜200 文字（空白だけは不可）で、主体と両 endpoint をまたぐ共通の名前空間を持つ。
接頭辞 `objective:` のキーは 400（`adopt` の判断と、その判断から作った root の結び付きの行が使う。ADR 2026-12-16-objective-decision-loop 付記 A1）。
同じキー・method・対象 path・本文なら既存結果を 200 で返す。本文のキー順序は無視し、
`idempotency_key` 自身は比較から除く。それ以外の本文が違えば 409 `idempotency_key_conflict`。
キー無しは毎回作成する。retry の再送は同じ複製先 ID と依存の張替え結果を返す。
キーは SQLite に永続化する。campaign の作成にも同じ欄を使う。
CoS `/cos/operations` は操作自身のキーを使い、本文への二重指定は 400。


CoS の `/cos/operations` 経由では、coding または objective・acceptance に repo の path/コマンドを含む task に
案件と非空 repos が無ければ 422 `repository_required`（task は作成されない）。人の直接 POST は同じ検査で
`celeris-warning: repository_required: ...` 応答ヘッダを返し、作成は許す。後付けまで実行を待つには `status: "draft"` を指定する。

案件の thread（kind `project`）の CoS の `/cos/operations` 経由の作成は、さらに次を 422 で返す（task は作成されず、`rejected` の監査が残る。
ADR 2026-12-07-goal-loop-real-llm-loop 付記 pivot-fix3 D2。`instructed_by` があっても同じ）。`parent` も `project_id` も無い本文は
`project_cos_task_needs_project`（detail は `"parent":"<root of this project>"` と案件の `"project_id"` を求める）。組み立てた task が
dispatcher と同じ matching で振り分け不能なら `project_cos_task_unroutable`（detail は matching の質問の文と、`genre` を外す指示）。
前者を先に判定する。人の直接 POST と統括 CoS の作成は変わらない。


`token_file` 未設定でも 401（`require_admin`。認可は本文の検証より先）。クエリは受けない。
要求本文は `task_ops::add::NewTaskSpec`（`celerisctl add` の引数と 1:1。`deny_unknown_fields`。§6.2）:

```json
{"title":"add CLI parsing","objective":"…",
 "acceptance":[{"type":"human","text":"reviewer is happy"},
               {"type":"command","cmd":"cargo test","expect_exit":0},
               {"type":"artifact_exists","name":"bench.json"},
               {"type":"knowledge_page","path":"design/cli.md"},
               {"type":"reviewer","text":"the diff is minimal"}],
 "kind":"execute","tier":"standard","adapter":null,"priority":0,
 "parent":null,"depends_on":["01J…"],
 "max_turns":10,"max_wall_secs":600,"max_retries":2,
 "workspace":null,"cluster":null,"workspace_mode":null,
 "role":"lead","genre":null,"aggregate":false,
 "project_id":null,"milestone_id":null,"assignee":null,"repos":[],
 "labels":["infra"],"skills":[],"mode":null,"category":"ops","status":"ready",
 "features":null,"execution":null,"pause_after":null,"stages_hint":[]}
```

- `acceptance[]` は `task_ops::add::CriterionSpec`（`Human{text}` / `Command{cmd, expect_exit}` / `ArtifactExists{name}` /
  `KnowledgePage{path}` / `Reviewer{text}`）を `#[serde(tag = "type", rename_all = "snake_case")]` で表したもの。
  `expect_exit` は省略可（既定 0）。
- 必須は `title` / `objective` / `acceptance`。省略可能なフィールドと既定は `celerisctl add` と同じ: `kind=execute`、
  `parent=null`、`depends_on=[]`、`max_retries=2`、`workspace=null`（→ `Local{path: "<task_id>"}`、相対）、
  `role=null`、`genre=null`、`aggregate=false`。
- `tier` / `max_turns` / `max_wall_secs` / `adapter` は任意。省略時は
  **タスクに書いた値 → `role` に一致する `[[roles]]` の既定 → `assignee` のノードの分野の `default_role` の既定 →
  `genre` の `default_role` の既定 → 全体の既定**（`tier=standard`、`max_turns=10`、`max_wall_secs=600`、`adapter=null`）
  の順で埋める（ADR-0016 D1 / M3、ADR-0027 D1、ADR-0033 D2）。`max_retries` に役割・分野の既定は無い（常に 2）。
- `role` は自由記述の役割名（ADR-0016 D1）。`[[roles]]` に無い名前でもエラーにせず、名前だけ保存する（既定も指示文も付かない）。
  状態機械は `role` を見ない。`GET /config` の `roles[]` が設定にある役割の一覧。
- `project_id` / `milestone_id` / `assignee` は任意（ADR-0033 D2）。`project_id` はその案件の
  仕事の木にタスクを載せる（`GET /projects/{id}` に出る）。`milestone_id` は `project_id` と同じ案件のもので
  あること。`assignee` は `GET /org` のノード id。違反（無い案件・`project_id` 無しの `milestone_id`・案件違いの途中目標・
  知らない `assignee`・そのタスクのハーネスを許さない `assignee`）は 422 `validation`。
- `genre` は分野の id（ADR-0027 D1）。**`[[genres]]` が 1 件でも設定されている celeris では常に検証する**
  （`celerisctl add --config` 無しのような「検証しない」緩さは API には無い）。
  `genre` を省略し `role` が指定されていれば、その役割を含む分野がちょうど 1 つだけあるとき、その分野を継ぐ
  （0 件・2 件以上は継がない）。それも無ければ `assignee` のノードの分野を継ぐ。`GET /config` の `genres[]` が設定にある分野の一覧
  （`{id, description, capabilities?, input_artifacts?, output_artifacts?, default_role, roles}`。
  `capabilities` / `input_artifacts` / `output_artifacts` は任意の自由記述で、空なら省略される。要素は `名前` でも
  `名前: 説明` でもよい（GUI は `:` の前を名前として扱う）。ADR-0028 D1）。
- `aggregate`（ADR-0016 D3）: true の親は、委譲した子が全て終端になった後に集約 run を 1 回だけ行い `artifacts/summary.md` を書く。
  応答の `Task` では **false のとき省略される**（`#[serde(skip_serializing_if)]`。`role` / `genre` / `project_id` /
  `milestone_id` / `assignee` も `null` のとき、`labels` / `skills` / `repos` は空のとき省略）。
- `acceptance` は**クライアントが並べた順**で保存する（並びに意味は無い）。
  `command` の `text` は `` `<cmd>` exits 0 ``（`expect_exit` に関わらずこの文）、`artifact_exists` の `text` は `artifact <name> exists`、
  `knowledge_page` の `text` は `knowledge base page <path> exists`。整形は task-ops が行う。
- `labels` / `category` / `priority` のラベル表記 / `status` は任意（ADR-0044 D1/D3）:
  - `labels`: 小文字の `[a-z0-9-]`、1〜64 文字、最大 8 個（重複は畳む）。違反は 422 `validation`。
  - `category`: `feature` / `bug` / `research` / `ops` / `docs` / `other`。**既定は `other`**
    （応答の `Task` では既定のとき省略される）。
  - `priority`: `"P1"` のようなラベルでも `20` のような整数でも書ける（P0=30 / P1=20 / P2=10 / P3=0）。
    **省略時は P2（= 10）**。`celerisctl add` は `--priority` の既定 0 を明示して渡すので従来どおり。
  - `status`: `"draft"` か `"ready"` だけ（他は 422）。
- `skills`（小文字 `[a-z0-9._-]`、最大 12 個。`assignee` を書かなければこれで担当が決まる。ADR-0046 D2/D5）、
  `mode`（`prototype` / `production` / `research`。既定 `production`。ADR-0046 D4）、
  `cluster` / `workspace_mode`（`WorkspaceSpec::Remote` と作業場所の扱い。ADR-0018 / ADR-0059 D1）、
  `features`（ADR-0069 D3）、`execution`（`atomic` / `compound`。人が書けば Complexity Gate の明示。ADR-0072 D13）、
  `pause_after`（ADR-0074 D2.1）、`stages_hint`（`[{title, scope}]`、最大 16 件。ADR-0079 D12）も任意。
- `unblocks`（任意。`[task_id]`、最大 8 件・重複不可・存在する task だけ。違反は 422 `validation`、`field: "unblocks"`。
  ADR 2026-10-27-unblocks-reopen-on-promotion）: この task（修正）を待っている task。task と同じ transaction で
  `task_unblocks` に結ぶ。この task（かその祖先）が昇格した release の `promoted.json` の `included.tasks` に載ったら、
  daemon が待っている task を 1 度だけ処理する（`failed` は system コメント付きで reopen、`blocked` はコメントだけ、
  それ以外は何もしない）。CoS の `task.create` も同じ本文。
- 初期 `status`（ADR-0044 D1）: `kind=approval` なら常に `ready`。それ以外は
  **`POST /tasks` では `ready`**（人は Go を出す側なので draft を挟まない）。`status: "draft"` を
  明示したときだけ Go 待ちの `draft` で始まる。`celerisctl add`・委譲・分解の子は `draft`
  （API のハンドラが `status` を省略時に `ready` で埋める。`task_ops::add` の既定は `draft`）。
  `Created` イベントと同一トランザクション（`task_ops::add::create_task_with_roles(store, spec, roles, genres, now) -> Task`）。
- 422 `validation`（`OpsError::Validation` の文言そのまま。`celerisctl add` も同じ関数を通る。主な検査をこの順で。ADR-0014 D3 / ADR-0027 D1）:
  - `stages_hint` の形（件数・空の `title`・長さ）
  - `genre` が `[[genres]]` に無い（`[[genres]]` が空でない設定に限る）→ `unknown genre: "<genre>"`
  - `genre` と `role` を両方指定し、`role` がその分野の `roles` に無い（同上）→ `role "<role>" is not one of genre "<genre>"'s roles`
  - `assignee` が組織のノードに無い → `assignee "<id>" is not an org node`
  - `project_id` が無い → `project <id> does not exist`、`project_id` 無しの `milestone_id` → `milestone_id requires project_id`、
    案件違い → `milestone <id> does not belong to project <id>`
  - `status` が `draft` / `ready` 以外、`labels` / `skills` の規則違反
  - `title` が空白だけ → `title must not be blank`（`field: "title"`）
  - `objective` が空白だけ → `objective must not be blank`（`field: "objective"`）
  - `acceptance` が空 → `at least one acceptance criterion is required (--accept, --check-cmd, --check-artifact, or --check-reviewer)`（`field: "acceptance"`）。
    `human` を含むのに `artifact_exists` も `knowledge_page` も無い → 422（ADR-0067 D2）
  - `parent` が存在しない → `parent <id> does not exist`（`field: "parent"`）
  - `depends_on[i]` が存在しない → `dependency <id> does not exist`、`failed` / `cancelled` → `dependency <id> has status Failed and cannot be depended on`（`Failed` / `Cancelled` は `{:?}` 表記。`field: "depends_on"`）
  - `repos` の違反（下記）
- 検証に失敗したら何も挿入しない。
- **`repos`** は任意（ADR-0043 D2）。そのタスクが使う案件のリポジトリを**名前で**並べる
  （`"repos": ["benchfs", "benchfs-paper"]`。名前は `GET /projects/{id}/repos` の `name`）。
  省略すると **親のタスクの `repos` → 案件の primary** を継ぐ。`repos[0]` がワーカーの
  カレントディレクトリになる。422 `validation` になるのは次のとき:
  - `project_id` を書かずに `repos` を書いた → `repos can only be used on a task that belongs to a project`
  - その案件に無い名前 → `task repo "<name>" is not one of this project's repositories`
  - リモートのリポジトリを他と混ぜた → `a task cannot mix a remote repository with other repositories yet (ADR-0043 D2)`
  - 手元の `workspace` とリモートのリポジトリを組み合わせた → `a local workspace cannot be combined with the remote repo "<name>"; …`
  応答の `Task.repos[]` は `{"repo_id": "01J…", "name": "benchfs"}` の配列（空なら省略される）。
- **`attachment_ids`** は任意（既定 空。ADR 2026-10-07 cos-live-fixes D1）。チャット添付の id
  （`POST /chat/threads/{t}/attachments` の応答の `attachment.id`）を並べると、task の行・`ready` への遷移と
  各添付の pin（`chat_attachment_refs` の `owner_kind: "task"`。`POST /chat/attachments/{id}/references` と同じ
  `add_ref_tx`）を **1 つの transaction** で書く。commit まで dispatcher から task は見えないので、
  最初の run の入力 manifest（stage と前置きの「## 入力の添付」）に添付が載る。pin した添付は期限が外れる。
  - 1 件でも次に当たれば 422 `invalid_attachment` で、**task も pin も作らない**: ULID でない id、存在しない添付、
    削除済み（`state = deleted`）、期限切れ（`expires_at` が過去）、同じ id の重複、21 件以上（上限 20）、
    CoS operation 経由では credential の thread に属さない添付。
  - CoS operation `task.create`（`POST /cos/operations` に包んだ同じ本文）も同じ欄を受け、`cos_operations` の
    `result` は `{"task_id": "…", "attachment_ids": ["…"]}`。拒否は `state: "rejected"` の行と監査 event に残る。
  - 既存の owner への後からの pin（KB 候補を含む）は従来どおり `POST /chat/attachments/{id}/references`。
- **`expected_write_paths`** は任意（ADR-0130 の書き込み範囲の予告。正規化できない path は 400）。

### 3.5 `GET /tasks/{id}` → 200 `TaskDetail`

- `celerisctl show --json <id>` と**同じ型・同じ直列化**（task-ops の `TaskDetail` を compact な JSON で出す。ADR-0013 D12）。差は次の 3 点:
  API は `runs[].files` を埋める（celerisctl は `null`）、`timers.now` は応答時刻、celerisctl は `--config <config.toml>`
  （または `CELERIS_CONFIG`）を渡さない限り `workspace_dir` / `timers.backoff_until` / `timers.max_requeues` / `worktree` を
  設定の既定値で計算する（`--workspace-root` で基準だけ上書き可）。`--config` を渡せば API と同じ値になる。
- `workspace_dir` は `WorkspaceSpec::Local{path}` を `workspace_root` で絶対化した文字列（`canonicalize` はしない。存在しなくてもよい）。
  `Remote{cluster, path}` では**手元の写し** `workspace_root/<task_id>`（run のログ `runs/` と成果物はここ。クラスタ側のパスは `task.workspace.path`。ADR-0018 D1）。
- `cluster` は `WorkspaceSpec::Remote` の `cluster`（`[[clusters]] id`）。`Local` は `null`。
- `worktree` は `sync = "worktree"` のクラスタで動くタスクだけに出る（ADR-0019 D2）。
  `{project, dir, branch}` = 元のリポジトリ / クラスタ上の worktree のパス（既定 `<project>/.celeris-worktrees/<task_id>`、
  `worktree_root` があればその下）/ ブランチ `celeris/<task_id>`。**celeris は commit しない**ので、変更は worktree の作業ツリーに残る。
  GUI はここを「クラスタで結果を見る場所」として出す（`git -C <dir> diff`、`git -C <dir> commit`、`git worktree remove <dir>` は人の操作）。
- ローカルの作業場所（`kind = "local"`、`mode = "worktree"` 既定）が git リポジトリの
  タスクにも `worktree` が出る（`{project, dir, branch}` = 元のリポジトリ / `<workspace_root>/<task_id>/tree` /
  `celeris/<task_id>`）。このとき `workspace_dir` は `<workspace_root>/<task_id>`（run のログ `runs/` と成果物は
  作業ツリーの**外**にある）。celeris が用意した目印 `<workspace_dir>/worktree.json` があるタスクだけがこの扱いで、
  worktree を消した後も `runs/` と `artifacts/` は同じ場所から引ける（ADR-0041 D1）。
  `sync = "rsync"` / `"none"` のクラスタと worktree を切らない Local のタスクでは `null`。
  `celerisctl show --json` は `--config <config.toml>`（または `CELERIS_CONFIG`）を渡したときだけ `worktree` を出せる
  （`[[clusters]]` を知らないと worktree のパスが決まらないため）。
- `role` は `task.role` と同じ値を最上位にも出したもの（GUI の表示用。ADR-0016 D1）。役割が無ければ `null`。
- `genre` は `task.genre` と同じ値を最上位にも出したもの（`role` と同じ理由。ADR-0027 D1）。分野が無ければ `null`。
- `priority_label` は `task.priority` を P0〜P3 に丸めたもの（§3.3 と同じ規則。ADR-0044 D3）。
- `delegated[]` は、このタスクの run が `delegate` で作った子の履歴（`Event::Delegated` の出現順。ADR-0016 D2）。
  1 要素は `{run_id, ts, tasks: TaskRef[]}` で、`ts` はイベントの `ts`、`tasks` は子の**現在の**状態（既に存在しない ID は落とす）。
  委譲された子は `children[]` にも出る（`delegated[]` はどの run が作ったかを足すだけ）。
- `failure` は `status == failed` のときだけ値を持つ（分類・理由。ADR-0070 D1）。`execution` は gate・計画・WorkUnit の活動が
  あるときだけ出る（無ければ省略。ADR-0072 D20）。`is_root_task` / `paused_by`（一時停止で dispatch を止めている task。
  無ければ省略）は ADR-0079 D13、`cluster_job_wait`（待っているクラスタ job。無ければ省略）は ADR-0090 D5。
- `execution.plan.work_units[].check_progress` は統合 WU（`integrate-<phase>`）の最後の試行の検査（2026-10-04、
  ADR 2026-10-04-integration-check-progress D4）。`total`（検査の数）・`current`（実行中の検査 `{index, cmd, started_at}`。
  WU が `running` で終了の event がまだ無いときだけ）・`finished[]`（`{index, cmd, pass, exit?, timed_out, duration_ms}`）。
  events の `integration_check_started` / `integration_check_finished` から組み立てる。統合の検査を始めていなければ省略。
  出力の末尾は §3.126.19 で読む。葉の WU では、worker run の後に daemon が流す受け入れ検査（`spec.checks`）の最後の
  試行を同じ形で出す（events の `work_unit_check_started` / `work_unit_check_finished`。ADR-0040 付記 2026-10-04 D3）。
- `timers.now` は応答時刻。クライアントは `lease_expires_at - now` 等をこの `now` 基準で計算する（時計ずれ対策）。
- `runs[].files` は task-api が `<workspace_dir>/runs/<run_id>/` を `stat` して埋める（task-ops は `null`）。
- `actions` は今この状態で許される操作（§5.4）。GUI はボタンの表示にこれを使い、押した結果の 409 も正常系として扱う。
- 404 `task_not_found`。`{id}` が ULID でなければ 400。

### 3.6 `GET /tasks/{id}/events` → 200 `EventsPage`

| クエリ | 既定 | 意味 |
|---|---|---|
| `after_seq` | −1 | この `seq` より大きいものから（−1 未満は 400） |
| `limit` | 500（最大 5000。超える値は 5000 に丸める。0 は 400） | |
| `types` | 全て | `Event` の `type` 名をカンマ区切り（例 `transitioned,worker_finished`）。未知の名前は 400 |

`worker_progress` は `{run_id, msg}` に加えて
`kind`（`tool_use` / `tool_result` / `text` / `thinking` / `status`）/ `tool` / `summary` / `detail`（4 KiB まで）/
`truncated` / `error` を**あれば**持つ（**追加のみ**。付けないワーカー・導入前のイベントには無い。ADR-0048 D2）。

`worker_policy_violation` は `{run_id, kind, tool, matched, command}`（ADR 2026-10-07-worker-no-subagents-no-llm-cli D5）: worker が
subagent の道具（`kind = subagent_tool`）・別の LLM CLI（`llm_cli`）・LLM API（`llm_api`）を起動しようとした、または名前の pattern で
process を止めた（`pattern_kill`。`killall`、`-P` の無い `pkill`。ADR 2026-12-06-worker-no-pattern-kill D2）決定的な検出。警告で
run は止めない。同じ内容は `worker_progress`（`kind = status`・`error = true`・`msg` が `policy: ` で始まる）にも出る。reviewer には
`ReviewRequest.policy_violations` として渡る（D6）。

`trusted_device_registered` / `trusted_device_used` / `trusted_device_revoked` / `trusted_device_rejected`
（ADR 2026-10-07-browser-trusted-devices D5）はブラウザの信頼端末の登録・使用（回転と期限延長）・失効（`reason` = `owner` / `reuse`）・
拒否（`reason` = `unknown` / `mismatch` / `revoked` / `expired` / `reuse` / `limit`）。task に属さず、疑似 task
`trusted_device::trusted_device_event_task_id()` の列に入る。端末の秘密も hash も載せない。拒否の `device_id` は実在する id のときだけ。

`types` の語彙は `task_api::query::EVENT_TYPES`（76 種。主なもの）: `created`、`transitioned`、`worker_started`、`worker_progress`、`worker_policy_violation`、
`artifact_produced`、`worker_finished`、`review_verdict`、`approval_requested`、`approval_decided`、`approvals_withdrawn`、
`answered`、`provider_throttled`、`cluster_unavailable`、`delegated`、`question_raised`、`retried`、`edited`、`assigned`、
`browser_updated`、`browser_wait_opened`、`browser_wait_resolved`、`browser_prerequisite_blocked`、`browser_prerequisite_resumed`、`cluster_job_wait_started`、`cluster_job_wait_polled`、
`cluster_job_wait_finished`、`workspace_mode_downgraded`、`cluster_master_exited`、`workspace_pruned`、`target_sweep_ran`、`routing_decided`、
`checkpoint_saved`、`execution_planned`、`work_unit_transitioned`、`work_unit_spec_overridden`、`work_unit_checks_failed`、
`execution_gated`、`execution_hint_set`、`repair_scheduled`、`quota_estimated`、`pause_points_resolved`、`phase_reported`、
`project_plan_proposed`、`project_plan_decided`、`child_task_created`、`child_adopted`、`unit_gate_overridden`、
`decision_requested`、`decision_answered`、`decision_withdrawn`、`plan_approval_requested`、`stall_detected`、`delivery_skipped`、`design_review_requested`、`design_reviewed`、`health_review_input_built`、`health_review_input_skipped`。
主なものの形:

- `approvals_withdrawn`（`{approval_ids, task_status, reason}`）: タスクが終端になり、未決の認可の要求
  （§3.56）を celeris が `withdrawn` で閉じた。`reason` は `task_terminal` か `reconcile`。状態は変えない。
- `cluster_unavailable`（`{cluster, host, reason}`。ADR-0018）。
- `delegated`（`{run_id, task_ids}`。ADR-0016 D2）。状態は変えないので `replay` は無視する。
- `question_raised`（`{run_id, text}`。ADR-0021）: ディスパッチャが人に出した質問。同じトランザクションの
  `transitioned{to: "blocked", reason: "child_failed"}` と対。状態は変えないので `replay` は無視する。
- `retried`（`{from}`）: `failed`/`cancelled` を複製してやり直した新しいタスクに付く。状態は変えないので `replay` は無視する（§3.63）。
- `edited`（`{fields, by}`。ADR-0044 D1）: 人が `PATCH /tasks/{id}` で変えた項目名の一覧。
- `assigned`（`{node, score, reason}`。ADR-0046 D5）: `assignee` が無いタスクの担当を matching が決定的に決めたときに
  1 件だけ付く。`node` は決まった担当の id、`score` はタスクの `skills` とその担当の実効 `skills` の重なりの件数、
  `reason` は人が読める理由の文。GUI のタスク画面の「なぜこの担当か」はこれを表示する。
- `design_review_requested`（`{plan_sha256, plan, risk: {level, reasons?}, policy_sha256?}`）・`design_reviewed`
  （`{plan_sha256, review_run, pass, findings?}`）: risk が `high`・`unknown` の計画を採用の前に設計 review に回した・その
  判定（[ADR 2026-11-07 health-review-integration](../../../agent-docs/adr/2026-11-07-health-review-integration.md) D3.5）。
  `level` は `none` / `low` / `high` / `unknown`。同じ `plan_sha256` の `design_reviewed` が無い間が設計 review 待ち。
  `findings` は reviewer の `review.json` の `design.findings` の写し。状態は変えない。
- `health_review_input_built`（`{review_run, repo_id, target_sha, reviewed_sha, definition_sha256, input}`）・
  `health_review_input_skipped`（`{review_run, repo_id, reason, target_sha?, reviewed_sha?, policy?}`）: final review に
  渡す 1 repo の health の材料を作った・作らなかった理由（同 ADR D4.3・D4.4）。`input` は worker protocol の
  `HealthRepoInput` の写し、`policy` は `HealthPolicyState` の写し（base に検査器がある repo だけ。candidate
  `target_sha..reviewed_sha` の policy の状態で、policy の関門（同 ADR I8・D6.4）が読む）。`policy.source` が
  `unavailable` の記録は policy の状態を決められなかった（不明）ことを表し、関門は変更と同じに人の承認を求める。
  reviewer run の無い final review（`Check::Reviewer` の無い task）は reviewer に何も渡さず、candidate ごとに
  `health_review_input_skipped`（`review_run` は worker run の id、`policy` 付き）だけを残す（同じ candidate の既知の
  記録があれば残さない）。状態は変えない。

`work_unit_committed` / `phase_integrated` / `work_units_serialized` は応答の `items[]` には現れるが、`types` の語彙には無い（指定すると 400）。

- `seq` 昇順。`has_more` が true なら最後の `seq` を `after_seq` に入れて続きを取る。
- `items[].id` はグローバル id（ADR-0013 D6）。`items[].ts` は `events.ts`。
- 404 `task_not_found`。

### 3.7 `GET /tasks/{id}/runs` → 200 `RunList`

§5.2 の規則で events から組み立て、`files`（`{stdout, stderr, result, request, prompt}` の有無）を埋める。
応答は `{"runs": [...]}`。events 上の出現順（`started_at` 昇順）。クエリは受けない。404 `task_not_found`。

### 3.8 ファイル系: `GET /tasks/{id}/runs/{run_id}/{stdout|stderr|result|request|prompt}`、`GET /tasks/{id}/artifacts/{idx}`

**パス解決（ユーザ入力のパスは受け取らない。ADR-0013 D11）**

1. run: `run_id` が `^[0-9A-HJKMNP-TV-Z]{26}$` に一致しなければ（ファイルシステムに触る前に）403 `path_forbidden`。
   成果物: `idx` が非負整数でなければ 400。タスクが無ければ 404 `task_not_found`。
2. `<ws>` = タスクの手元の作業場所（`task_ops::workspace::local_dir`）を `canonicalize`。`Local{path}` は `workspace_root` 基準
   （worktree を切ったタスクは `<workspace_root>/<task_id>`。ADR-0041 D1）、`Remote` は手元の写し `<workspace_root>/<task_id>`
   （ADR-0018 D1）。存在しなければ 404 `file_not_found`。
3. run: 対象 = `<ws>/runs/<run_id>/{stdout.jsonl|stderr.log|result.json|request.json|prompt.txt}`。
   `request.json` は**ワーカーに渡した `RunRequest`**（objective・役割の指示文・クラスタ用の追記・前回の判定・人の回答・子の結果。ADR-0023 D2）。
   `prompt.txt` は claude-code / codex に**実際に渡した文面**（`build_prompt` の結果。ADR-0023 M1。fake アダプタの run には無い）。
   どちらにも秘密は含まれない（source の環境変数やトークンは `RunRequest` に入らない）。run のディレクトリごと無ければ 404 `run_not_found`。
4. 成果物: `idx` は `GET /tasks/{id}/artifacts` の `items[].idx`（`ArtifactProduced` の出現順、0 始まり）。範囲外 → 404 `artifact_not_found`。
   記録された `ArtifactRef.path` が空・絶対パス・`..` を含む → 403 `path_forbidden`。対象 = `<ws>` + `ArtifactRef.path`。
5. 対象を `canonicalize` し、`<ws>` の canonical パスで始まらなければ 403 `path_forbidden`（symlink でワークスペース外へ出るものを弾く）。ファイルでなければ（ディレクトリ等）403。存在しなければ 404 `file_not_found`。
6. ワークスペースの**外は絶対に出さない**が、中は信頼境界の内側とする。

**応答**

- `Content-Type` は拡張子から次の**閉じた表**で決める。それ以外は `application/octet-stream`。`text/html`、`image/svg+xml`、`application/javascript` 等の能動的な型は**決して返さない**。
  - `text/plain; charset=utf-8`: `.txt .log .jsonl .diff .patch .csv .tsv .toml .yaml .yml .rs .py .sh .ts .js .c .h .cpp .go .java .sql`（ソースは全て text/plain）
  - `application/json`: `.json`（`result` は常にこれ）
  - `text/markdown; charset=utf-8`: `.md`
  - `image/png` / `image/jpeg` / `image/gif` / `image/webp`: 対応する拡張子
- `Content-Disposition: inline; filename="<basename>"; filename*=UTF-8''<RFC 8187 でエスケープ>`（`?download=1`（または `true`）で `attachment`）。
- 成果物には `X-Celeris-Sha256: <記録値>` と `X-Celeris-Sha256-Current: <現在の値>`（計算は 64 MiB までで、超えるファイルは省略）。
- `X-Celeris-Size: <現在のバイト数>` と `Accept-Ranges: bytes` を常に付ける（追尾用）。
- 範囲: `Range: bytes=a-b`（`a-` / `-n` も可）に 206 + `Content-Range` で応える（単一範囲のみ。複数範囲・不正な形・開始がサイズ以上は 416。`bytes` 以外の単位は無視して全体を返す）。
  または `?offset=N&length=M`（`Range` と併用不可、併用は 400）。`offset == size` は **200 で空本体**（追尾で「新着なし」を表すため）。`offset > size` → 416。
- 受けるクエリは `offset` / `length` / `download` だけ（他は 400）。
- 本体はストリーミング。サイズ上限は設けない（追尾は `offset` で行う）。

### 3.9 `GET /tasks/{id}/artifacts` → 200 `ArtifactList`

`{"items": [...]}`。`ArtifactProduced` を出現順に並べ、`idx`、`run_id`、`ts`、`artifact`（`ArtifactRef`）、`exists`、`forbidden`、`size`、`sha256_current`、`sha256_matches`（記録値との一致。`exists=false` なら `null`）。パス検査（3.8）で `path_forbidden` に落ちるものは `exists=false, forbidden=true` として一覧には残す（GUI は警告表示、本体は 403）。ワークスペースやファイルが無いものは `exists=false, forbidden=false`。クエリは受けない。404 `task_not_found`。

### 3.10 `POST /tasks/{id}/approve` → 200 `TransitionResult`（**管理系**）

`token_file` 未設定でも 401（`require_admin`。§3.11〜3.13 も同じ。認可は本文の検証より先）。
本文 `DecisionBody{note?: string, expected_status?: Status}`（空本体は `{}` と同じ。ただし `Content-Type` は必要）。呼ぶのは `task_ops::gate::approve(store, id, note, expected_status)`。
応答 `TransitionResult{id, from, to, reason, cascaded: TaskRef[]}`。

- 写像は `celerisctl approve` と同じ: `status == draft`（kind 不問）→ `Trigger::Accept`（イベント追加無し）。`kind == approval && status == ready` → `Trigger::Approve` + `Event::ApprovalDecided{by:"human", approved:true, note}` を同一トランザクション。
- それ以外 → 409 `invalid_transition`（`OpsError::InvalidState`: `detail: "task <id> (kind=<kind>, status=<status>) cannot be approved"`（`kind` / `status` は `{:?}` 表記）、`trigger: "approve"`、`task_status`、`kind`）。
- `expected_status` があり現在と違う → 409 `conflict`（`OpsError::Conflict`。`expected` / `actual` を添える。写像より先に検査される）。
- `by` は `"human"` 固定（H9）。
- 404 `task_not_found`。

### 3.11 `POST /tasks/{id}/reject` → 200 `TransitionResult`（**管理系**）

本文 `DecisionBody`。`task_ops::gate::reject(store, id, note, expected_status)`: `kind == approval && status == ready` のみ `Trigger::Reject` + `ApprovalDecided{by:"human", approved:false, note}`。それ以外は 409 `invalid_transition`（`cannot be rejected`、`trigger: "reject"`）。`draft` の取り消しは `cancel`（ADR-0004 D2）。

### 3.12 `POST /tasks/{id}/answer` → 200 `TransitionResult`（**管理系**）

本文 `AnswerBody{answer: string, expected_status?, intent?}`（`answer` は必須。空本体は 400）。`answer` が空白のみ → 422 `validation`（`answer must not be blank`、`field: "answer"`。task-api が task-ops を呼ぶ前に検査する。CLI は clap が空文字を通すので挙動は CLI と同じにしない）。
`task_ops::gate::answer(store, id, answer, expected_status)`: `status != blocked` → 409 `invalid_transition`（`cannot be answered; only blocked tasks accept an answer`、`trigger: "answer"`）。
`blocked` でも、工程の後の途中確認（`awaiting_human`）と root の計画の承認待ちは質問ではないので 409 `invalid_transition`
（それぞれ `POST /tasks/{id}/execution/phase-gate`・`POST /tasks/{id}/execution/plan-gate` を使う。ADR-0074 D2.2 / ADR-0079 D8）。
`Trigger::Answer` + `Event::Answered{question, answer}`（`question` は §5.5 の `latest_question`。無ければ空文字列）を同一トランザクション。

- `intent`（ADR 2026-10-22-plan-issue-answer-replans）: `resume`（既定。回答して再開。止まった WU は計画のまま `ready` に戻る）か
  `replan`（計画を直す）。`replan` は active な計画に `blocked(plan_issue)` の WU があるときだけ受け（無ければ 400 `validation`）、
  `Answered` と同じトランザクションで `ExecutionHintSet{replan: true, note: <申告と回答>, source: "<by> (plan_issue)"}` を書く。
  次の dispatch は人の replan として planner を起こし（`max_replans` に数えない）、planner は回答を指示に該当 unit の check・範囲を直す。
  受信箱の質問は `QuestionItem.plan_issue_units` が空でなければ選択肢 `answer`（回答して再開）と `replan`（計画を直す。推奨）を出し、
  `POST /inbox/{id}/answer` の `option: "replan"` は `intent: "replan"` に写る。
- 遷移の後、このタスクの未決の `approvals`（§3.56）があれば `once` + 同じ `answer` の文言で決定済みにする
  （`approvals` が無ければ何もしない。決定的）。`POST /approvals/{id}/decide`（3.57）は既にこの経路（`gate::answer`）に
  相乗りしているので、どちらから答えても `GET /approvals?pending=true` から同じように消える。

### 3.13 `POST /tasks/{id}/cancel` → 200 `TransitionResult`（**管理系**）

本文 `CancelBody{expected_status?}`（空本体は `{}` と同じ）。`task_ops::gate::cancel(store, id, expected_status)`: 終端（`done|failed|cancelled`）→ 409 `invalid_transition`（`cannot be cancelled`、`trigger: "cancel"`）。伝播（Approval の子、`depends_on` の後続）はストアが同一トランザクションで行い、`cascaded` にその id を列挙する（§5.7）。
取り消しの後、そのタスクの browser の session をすべて止める（ADR-0099 D3）。

### 3.14 `POST /plans` → 410 `removed_by_adr_0079`（**管理系**）

廃止（ADR-0079 U-R6）。認可（`require_admin`）を通ると本文を見ずに 410 を返す（problem の `adr: "ADR-0079"`、
`instead: "POST /api/v1/tasks (a root task; name the stages in stages_hint)"`）。分解は root task の Complexity Gate と
planner が行う（`POST /tasks` で root task を作る。§3.4）。既存の `kind = plan` の行と子はそのまま読める。

### 3.15 `POST /replay` → 200 `ReplayReport`（**管理系**）

`token_file` 未設定でも 401（`require_admin`）。本文は空（`{}`。空本体も可。未知のフィールドは 400）。`task_ops::replay::replay(store) -> ReplayReport{tasks, mismatches}`（`mismatches[]` = `{task_id, field: "status"|"attempts", replayed, stored}`）。`celerisctl replay` と同じ規則（`Created` で初期化、`Transitioned` で上書き、`worker_error|lease_expired|review_fail` と `ready` へ戻る `child_failed` で attempts+1、`reopen` で attempts を 0 に戻す）で全タスクを再構築し、`tasks` との差分を返す。**DB は変更しない。** 数万イベントで数秒かかりうるので、`spawn_blocking` で行い、同時実行は 1 つ（2 つ目は 503 `replay_in_progress`、`Retry-After: 5`）。

### 3.16 `GET /graph` → 200 `Graph`

| クエリ | 既定 | 意味 |
|---|---|---|
| `root` | — | このタスクの祖先・子孫（`depends_on` と `parent_id` を両方向にたどる）だけ。無いタスクは 404 `task_not_found` |
| `depth` | 無制限 | `root` からの最大ホップ数 |
| `include_terminal` | true | false で `done\|failed\|cancelled` を除く（辺も除く） |

`nodes[] = {id, title, status, kind, parent_id, role}`（`role` は `Task.role`。ノードに役割のラベルを出すための値。役割なしは `null`）、
`edges[] = {from, to, kind: "depends_on"}`（`from` = 先行、`to` = 後続）。親子は `parent_id` で表し、辺にしない。レイアウトはクライアント。上限 5,000 ノード（超えたら 422 `validation`、`detail` で `root` の指定を促す）。

### 3.17 `GET /events` → 200 `EventsPage`

| クエリ | 既定 | 意味 |
|---|---|---|
| `after_id` | 0 | このグローバル id より大きいものから |
| `limit` | 500（最大 5000。超える値は 5000 に丸める。0 は 400） | |
| `task_id` | — | 1 タスクに絞る（ULID でなければ 400） |
| `types` | 全て | 3.6 と同じ |

`id` 昇順。`task_id` も `types` も無ければ `events_since(after_id, limit)` そのもの。SSE を使えないクライアント（`curl`、テスト）用。

### 3.18 `GET /stream`

§4。

### 3.19 `GET /providers`（削除）

旧 provider の定義・稼働状況・集計 API は削除した。実行設定は `llm_sources`、`harnesses`、`routes` から得る。

### 3.20 `GET /daemon` → 200 `DaemonView`

```json
{"now":"…","snapshot":{"instance_id":"01J…","pid":1234,"hostname":"lab-01","started_at":"…","last_tick_at":"…","ticks":8812,"tick_ms":2000,
  "in_flight":[{"task_id":"01J…","run_id":"01J…","source":"claude_oauth","kind":"worker","since":"…"}],
  "cooldowns":[{"source":"claude-code","account_id":"acct-1","until":"…","reason":"throttled"}],
  "awaiting_human":["01J…"],"awaiting_children":["01J…"],"unroutable":[],
  "reports":null,"approvals_pending":0,"decisions_open":0,
  "clusters":[],"accounts_root":null,"max_runs_per_account":null,"accounts_roots":{},"accounts":[]}}
```

- ディスパッチャが tick の最後に `DaemonSnapshot` を `tokio::sync::watch` に送り、API は最新値を読む（ADR-0013 D4）。DB には書かない。クエリは受けない。
- 最初の tick より前は `snapshot: null`。
- `reports`（秘書レベルの未読の報告と通知の判定）・`approvals_pending`（未決定の認可の件数）・`decisions_open`（未回答の決定の要求の件数）は
  ディスパッチャではなく **API が応答を組むときに埋める**（ADR-0033 D3/D5、ADR-0079 D7）。
- `clusters[]`（ADR-0018）、`accounts_root` / `max_runs_per_account` / `accounts_roots` / `accounts[]`（ADR-0024 / ADR-0025）、
  `implicit_accounts[]`（`{source, models[], in_use}`。LLM source 単位の暗黙アカウント。ADR 2026-10-08-account-concurrency-limits）、
  `scratch`（scratch pool の観測値。無ければ省略。`GET /metrics/scratch` と同じ。ADR-0075 D6）も載る。
  `script_tick_wait`（TS 制御層の同期の待ちの直近 1000 tick の集計。daemon の 10 分ごとの `script_tick_wait` の log 行と同じ値。
  境界 ADR 付記 S5-8）も載る（tick を数える前は省略）。
- `task_waits[]`（ADR 2026-10-11-task-wait-reasons D4）は、この tick に dispatcher のメモリだけで決まった見送りの理由（`{task_id, wait: TaskWait}`）。
  `{kind: "backoff", cause: "reviewer_infra", until}` は、reviewer run 自身の基盤の失敗で延期した review が `until`（RFC 3339）まで始まらないこと
  を示す（task は `reviewing` のまま。長さは `[review] reviewer_backoff_base_secs`・`reviewer_backoff_max_secs`。
  ADR 2026-12-16-reviewer-infra-backoff）。
- cooldown は source・account 単位で公開する。プールを持たない source は `account_id` が source ID の暗黙 account となる。`until` は RFC 3339、`reason` は `throttled | auth_failed | exhausted`。
- `last_tick_at` が `now` から `3 × tick_ms` 以上古ければ GUI は「ディスパッチャが遅延」と表示する（API は判定しない）。
- API に繋がらないこと自体が「celeris 停止」を意味する（GUI 側で表示）。
- **`containers`**（ADR-0043 D3。古いスナップショットには無いので任意）: コンテナ実行の設定と、
  **起動時に 1 度だけ**調べた runtime の能力。

```json
"containers":{"preference":"auto","runtime":"docker","image_default":"celeris-worker:latest",
  "build_dir":"/home/u/.local/celeris/containers",
  "probes":[{"runtime":"podman","detail":"newuidmap: write to uid_map failed: Operation not permitted"},
            {"runtime":"docker","detail":"ok"}]}
```

  - `preference` は `[containers] runtime`（`"auto"` / `"podman"` / `"docker"`）。`"auto"` は podman を先に試す。
  - `runtime` は実際に使うもの。**無ければ（省略）`run = container` のタスクは dispatch されず `blocked`** になる
    （質問「コンテナ runtime が使えません…」）。GUI は設定画面で赤く出す。
  - `probes[]` は試した順の `<runtime> info` の結果（`detail` は成功なら `"ok"`、失敗なら理由の 1 行）。
  - これは**観測値**で、DB には書かないし `replay` の対象でもない（再起動すると調べ直す）。

### 3.21 `GET /config` → 200 `ConfigView`

`config.toml` の要約。`config_path`、`db`（絶対パス）、`workspace_root`、`tick_ms`、`max_concurrency`、`lease_grace_secs`、`idle_timeout_secs`、`kill_grace_secs`、`review_timeout_secs`、`error_cooldown_secs`、`retry_backoff_base_secs`、`retry_backoff_max_secs`、`max_requeues`、`plan_auto_accept`（`[plan] auto_accept`）、`reviewer{adapter, tier?}`（`tier` は `[reviewer] tier` を明示したときだけ。無ければ worker run の lane に合わせて動的に決まる）、
`harnesses[]` と `llm_sources[]`（source の `id`, `kind`, `models` など）、
`clusters[]{id, host, work_dir?, concurrency, sync, delete_on_push, has_setup, env_keys, rsync_excludes, auth, forwards}`（ADR-0018。`work_dir` は設定ファイルの値だけ）、
`roles[]{id, tier, adapter, max_turns, max_wall_secs, has_instructions}`（`[[roles]]` の順。ADR-0016 D1）、
`genres[]{id, description, capabilities?, input_artifacts?, output_artifacts?, default_role, roles}`（ADR-0027 D1 / ADR-0028 D1。
`capabilities` / `input_artifacts` / `output_artifacts` は自由記述の任意フィールドで、空なら省略される。
`[[genres]]` の順。`[[genres]]` を書かない設定では `[]`）、
`delegation{max_delegate_per_run, max_tree_depth, max_tree_runs, on_child_failure}`（ADR-0021。既定 8 / 5 / 100 /
`"retry_then_ask"`。`on_child_failure` は `"retry_then_ask"` か `"ignore"`）、`api{bind, auth_required, allowed_hosts}`。クエリは受けない。
source 環境変数の**値**、`[adapters.*].env` の値、`[[clusters]].env` の値と `setup` の中身、`[[roles]].instructions` の**本文**（有無だけを `has_instructions` で出す）、`token_file` のパスと内容は出さない。

- `GET /health` の `mode` が `"verify"` のプロセスでは、`roles[]` / `genres[]` /
  `harnesses[]` / `llm_sources[]` の末尾に組み込みの **`smoke`**（`kind = "fake"`）が
  増え、`reviewer` が `{adapter: "fake", tier: "standard"}` になる。設定ファイルに同じ id があっても
  上書きされる（煙試験が本物の LLM を呼ぶ経路を設定で開けられないようにするため。ADR-0041 D5）。**型は変わらない**し、
  本番（`mode = "normal"`）の応答も変わらない。`task-api` は `celeris` crate に依存しないので、この型は task-api に置き、celeris が起動時に値を作って `ApiState` に渡す。

### 3.22 `GET /schema` → 200 `application/schema+json`

コミット済み `docs/api/v1/api-v1.schema.json` を `include_str!` で返す（開発・型生成の確認用。GUI の型生成はリポジトリのファイルから行い、この応答には依存しない）。クエリは受けない。

### 3.23 `GET /clusters` → 200 `Clusters`（ADR-0018。トンネルは ADR-0053 D3）

`items[]` は `[[clusters]]` の順。定義（`id` / `host` / `concurrency` / `sync` / `delete_on_push` / `has_setup` = `setup` の有無 / `env_keys` = **キー名だけ** / `rsync_excludes` / `auth`）は設定から、
`in_use`（そのクラスタで走っている run + 判定の数）/ `connected`（この tick の `ssh -O check` の結果 = 多重接続があるか）/ `cooldown_until` / `cooldown_remaining_secs` / `connect_pending` /
`tunnel_forwards` / `tunnel_login_needed` は スナップショットから（無ければ `in_use`・`connected` は `null`、`connect_pending`・`tunnel_login_needed` は `false`）。`env` の値と `setup` の中身は出さない（ADR-0018 D7）。
`cooldown_until` が過ぎていれば `cooldown_until`・`cooldown_remaining_secs` とも `null`。無認証の読み取り。

`local`（`LocalMachineView`、常に 1 つ。ADR 2026-10-14-local-machine-settings D4）は celeris 自身が動くローカルマシンの行で、
`items` には混ぜない（リモート専用の欄を持たないため型を分ける）。画面は `local` を先頭の行として描く。

- `id` は予約 id `"local"`。`hostname` はスナップショットの host 名（無ければ `/proc/sys/kernel/hostname`、どちらも無ければ `null`）。
  `in_use` は走行中の run の数（スナップショットの `in_flight` の数。無ければ `null`）。
- `workspace_root` / `max_concurrency` は `LocalSetting`: `value`（実効値）、`source`（`"cli"` = `--workspace-root` /
  `"settings"` = store の上書き / `"config"` = 設定ファイル。優先順位は cli > settings > config、`max_concurrency` に cli は無い）、
  `config_value`（上書きを消したときに戻る設定ファイルの値）、`apply`（`workspace_root` は `"new_tasks"` = この後に足回りを
  初めて用意する task から効き、既存 task と走行中 run の作業場所は動かない。`max_concurrency` は `"next_tick"` = dispatcher の次の tick から）。
- `scratch_root` は `[scratch]` の root（表示のみ。無効なら `null`）。`updated_at` は store の上書きの最終更新（上書きが無ければ `null`）。

- `auth`: `"manual"`（既定）/ `"publickey"` / `"totp"`（ADR-0032 D1）。GUI はこれで「クラスタ」画面の案内を出し分ける
  （3.39〜3.41、§9）。
- `connect_pending`: GUI 発の接続（`POST /clusters/{id}/connect`）が celeris 側で進行中か（ADR-0032 D5）。
  **プロンプト文字列はここには出さない**（`POST /clusters/{id}/connect` の応答にだけ載る。ADR-0024/0025 の
  「URL とコードは action の戻り値にだけ置く」と同じ規律）。
- ディスパッチャは 1 tick に 1 回、設定の全クラスタに `ssh -o BatchMode=yes -O check <host>` を実行する（unix ソケットを見るだけ。ネットワークにも認証にも触れない）。
  接続が戻れば cooldown はその tick で解ける。`auth = "publickey"` のクラスタは、未接続を見つけると cooldown にする前に
  1 回だけ自動で接続を試みる（ADR-0032 D3）。
- GUI は `connected == false` のクラスタに、`auth` に応じた案内を出す（3.39〜3.41）。受信箱の `attention[].cluster_unavailable`（§5.1 (d)）と対。
- `tunnel_forwards[]`（ADR-0053 D3）: `[[clusters.forwards]]`
  （`listen` / `target`）と、観測。`up`（forward 越しに `GET <listen>/v1/models` が届くか＝
  `listener && target_healthy`）、`listener`（手元の `-O forward`/`ssh -N -L` の待ち受けが有るか）、
  `target_healthy`（listener 越しに target が `/v1/models` に応答するか）、`last_error`（直近の失敗理由）。
  観測が無ければ `up`/`listener`/`target_healthy` は**欄ごと省略**し、`last_error` も失敗が無ければ省略する。
  `forwards` を持たないクラスタは空配列。
  - **`listener == true` かつ `target_healthy == false`** は「転送（forward）はあるが先方が応答しない」
    （GUI はこれを 1 語のバッジとは別に、理由の文で示す）。celeris はこの状態では `-O forward` を
    **再発行しない**（listener は既に有るので無意味。ADR-0053 D3）。target の健康 probe 自体も
    `[[clusters.forwards]] probe_interval_secs`（既定 30 秒）の間隔でしか行わない。
  - **`listener == false`** は「転送そのものが無い」。celeris は次の tick で `-O forward` の(再)発行を
    試みる。
- `tunnel_login_needed`（ADR-0053 D3）: `[[clusters.forwards]]` を持つクラスタで、ssh master が落ち、
  **鍵認証を試しても**繋がらなかった状態（人の TOTP 入力が要る）。`GET /clusters` にはこれだけが出る
  （プロンプト文字列やコードは `POST /clusters/{id}/connect`/`connect/code` の応答にだけ載る。§3.39〜3.41
  と同じ経路で接続する）。この状態は Discord にも `cluster_login_needed`（§5.1）で 1 回だけ知らせる。
- `stats`（ADR-0078 D5）: ssh master の接続・切断の回数 `{last_24h, since_start}`。各値は `connects_totp` /
  `connects_publickey` / `connects_borrowed`（人や前の daemon が張った master を見つけた回数）/ `losses` /
  `losses_by_cause`（`check_failed` / `probe_failed` / `master_exited` / `explicit` → 回数）/ `key_auth_attempts` /
  `last_lost_at` / `last_lost_cause`。`last_24h` は DB の `cluster_connection_log` から（再起動をまたぐ）、
  `since_start` はこの daemon の起動以降（スナップショットが無ければ `null`）。
- `work_dir` / `work_dir_source`（ADR-0059 D6）: 実効の作業ディレクトリと出どころ。DB の上書き
  （`PUT /clusters/{id}/settings`）があれば `"settings"`、無ければ設定ファイルの `[[clusters]] work_dir` で `"config"`。
  どちらも無ければ両方とも欄ごと省略。

```json
{"local": {"id": "local", "hostname": "lab-01", "in_use": 3,
   "workspace_root": {"value": "/local/celeris/data/workspaces", "source": "settings",
                      "config_value": "/home/u/.local/celeris/workspaces", "apply": "new_tasks"},
   "max_concurrency": {"value": 6, "source": "settings", "config_value": 4, "apply": "next_tick"},
   "scratch_root": "/local/celeris/data/scratch", "updated_at": "2026-10-14T00:00:00Z"},
 "items": [
  {"id": "pegasus", "host": "pegasus", "concurrency": 2, "sync": "rsync", "delete_on_push": false,
   "has_setup": false, "env_keys": [], "rsync_excludes": [], "auth": "totp",
   "in_use": 0, "connected": true, "cooldown_until": null, "cooldown_remaining_secs": null,
   "connect_pending": false,
   "tunnel_forwards": [{"listen": "127.0.0.1:18000", "target": "bnode150:18000", "up": false,
     "listener": true, "target_healthy": false,
     "last_error": "target bnode150:18000 did not answer /v1/models through the forward"}],
   "tunnel_login_needed": false,
   "stats": {"last_24h": {"connects_totp": 1, "connects_publickey": 0, "connects_borrowed": 0, "losses": 0,
                          "losses_by_cause": {}, "key_auth_attempts": 0, "last_lost_at": null, "last_lost_cause": null},
             "since_start": null},
   "work_dir": "/work/NBB/u", "work_dir_source": "settings"}
]}
```

### 3.24〜3.28 provider 管理 API（削除）

llm source と harness の選択を実行時に行うため、`GET/POST /providers`、`PATCH/DELETE /providers/{id}`、
`POST /providers/{id}/check` は削除した。設定の再読込を行う `POST /reload` は引き続き利用できる。

### 3.29〜3.35 アカウントのプール（claude-code / codex。ADR-0024・ADR-0025）と上限（ADR 2026-10-08-account-concurrency-limits）

設計は ADR-0024（claude-code）と ADR-0025（codex を追加）。`[accounts] claude_dir` / `codex_dir` の下の 1
ディレクトリ（`<claude_dir>/<id>/` または `<codex_dir>/<id>/`）が 1 アカウントで、アカウントは `(source_id, account_id)`
で識別する（**account_id が同じでも source が違えば別のアカウント**）。source ID と内部のアダプタの対応は固定で、
`claude_oauth` が claude-code、`codex_oauth` が codex、`opencode_go` が opencode-go（ADR 2026-10-11-llm-source-harness-selection）。
プールを持たない LLM source には暗黙アカウントが 1 件あり、その `account_id` は source ID と同じ。
実アカウントの run は残量（claude-code は stream-json の `rate_limit_event`、codex は `token_count` の `rate_limits` が出す
`five_hour` / `seven_day` の `utilization`）から選んだアカウントの環境変数（claude-code は `CLAUDE_SECURESTORAGE_CONFIG_DIR`、
codex は `CODEX_HOME`）で起動する（選び方は ADR-0024 D3。アダプタが違っても同じ計算式を使う）。`[accounts]` はどちらか一方の根ディレクトリだけでもよい。
`[accounts]` が無い構成では、`GET /llm/accounts` は `{"roots": {}, "max_runs_per_account": 2, "items": [<暗黙アカウントだけ>]}`、
3.30〜3.35 は 409 `accounts_unavailable`（3.29a の暗黙アカウントの編集は使える）。**3.30 以降はすべて管理系**（`token_file` 未設定でも 401。ADR-0017 M3）。3.29 は無認証の読み取り。
`account_id` の規則は 1〜64 文字の ASCII 英数字・`-`・`_`（暗黙アカウントは source ID そのもの）。
クエリ（`?adapter=`）は無い。3.31〜3.35 は `active` のときだけ受け、`standby`/`draining` の間は 503 `standby`（§1.5）。celeris への管理要求の経路が
無い構成も 409 `accounts_unavailable`。

#### 3.29 `GET /llm/accounts` → 200 `AccountList`

```json
{"roots": {"claude_oauth": "/home/u/celeris/claude-accounts", "codex_oauth": "/home/u/celeris/codex-accounts"},
 "max_runs_per_account": 2,
 "items": [
   {"source_id": "claude_oauth", "account_id": "a", "dir": "/home/u/celeris/claude-accounts/a", "logged_in": true, "in_use": 1,
     "usage": {"five_hour": {"utilization": 0.14, "resets_at": "…"}, "seven_day": {"utilization": 0.24, "resets_at": "…"},
               "status": "allowed", "observed_at": "…", "source": "run"},
     "score": 0.81, "excluded_reason": null, "cooldown": null,
     "last_check": {"at": "…", "result": "ok", "detail": "ok"}, "login_pending": false,
     "stats": {"runs": 12, "done": 10, "error": 1, "input_tokens": 1234, "output_tokens": 567},
     "max_runs": null, "effective_max_runs": 2, "max_runs_source": "default", "implicit": false, "models": []},
   {"source_id": "qwen", "account_id": "qwen", "dir": null, "logged_in": true, "in_use": 2,
     "usage": null, "score": null, "excluded_reason": "at_capacity", "cooldown": null,
     "last_check": null, "login_pending": false,
     "stats": {"runs": 40, "done": 38, "error": 1, "input_tokens": 0, "output_tokens": 0},
     "max_runs": null, "effective_max_runs": 2, "max_runs_source": "default", "implicit": true,
     "models": ["qwen3.8-27b", "qwen3.8-27b-instruct"]}]}
```

（1 件目の `claude_oauth/a` と codex の実アカウントも同じ欄を持つ。例では省略した。）

- `roots` は source ID → 設定されていればその絶対パス・無ければ `null`。旧 `root`（claude-code 専用の別名）は無い。
- `items[]` は実アカウントを `source_id` → `account_id` の順に並べ（`"claude_oauth"` が先）、その後ろに暗黙アカウントを設定順に並べる。
  `logged_in` はログイン済みを示すファイル（claude-code は `.credentials.json`、codex は `auth.json`）の有無（中身は読まない）。
- 各要素の欄: `source_id`・`account_id`・`implicit`（暗黙アカウントは `true`）・`models`（暗黙アカウントの source に紐付く model id。実アカウントは空）。
  旧 `adapter` / `id` 欄は無い。
- `usage` / `score` / `excluded_reason` / `cooldown` / `last_check` / `login_pending` / `in_use` はスナップショットの観測値（最初の tick 前は `null` / `false` / 0）。
  `usage` と `cooldown` はそのアダプタの根ディレクトリの `.celeris-usage.json` にも保存され、再起動後も残る（`last_check` も同じ）。
- `excluded_reason`（選ばれない理由）: `not_logged_in` / `at_capacity` / `cooldown` / `five_hour_exhausted` / `seven_day_exhausted` / `rejected`。選べるなら `null` で `score` が入る。
- `cooldown` は `{until, reason}`。`reason`: `auth_failed`（再ログインが必要）/ `throttled` / `exhausted`。
- `stats` は `WorkerStarted.account` と対応する `WorkerFinished` から、同じ `WorkerStarted.adapter` のものだけ集計する（§5.8 の source 別集計と同じ規則。同じ id でも source が違えば別集計）。
- 時刻はすべて RFC 3339。
- **上限**（ADR 2026-10-08-account-concurrency-limits §(c)）: `max_runs` はそのアカウントに保存された上限（3.29a で設定。無ければ `null`）。
  `effective_max_runs` は実効上限で、`max_runs` → `max_runs_per_account` の順に決まる（旧 `[[providers]].concurrency` は使わない）。
  どれを使ったかが `max_runs_source`（`"account"` / `"default"`）。
  実アカウントは非 CoS の run を `effective_max_runs` 本まで、CoS run はその +1 まで載せる（ADR-0089 規則 2）。
  `max_runs` / `effective_max_runs` / `max_runs_source` は DB（`account_limits`）から読むので、3.29a の直後から反映される
  （`in_use` / `excluded_reason` はスナップショットなので次の tick から）。
- `max_runs_per_account` は保存値の無いアカウントの**既定**（`[accounts] max_runs_per_account`。`[accounts]` が無ければ組み込みの 2）。
  これの変更は従来どおり再起動が要る。
- **暗黙アカウント**（§(e)）: プールを持たない LLM source ごとに 1 件。`implicit: true`・`account_id = source_id`・`models`（その source の model id、設定順）。
  同じ source を使う行は 1 件を共有する。実アカウントの後ろに、source を使い始めた順に並ぶ（スナップショットから作るので最初の tick 前は出ない）。
  `dir: null`・`logged_in: true`・`usage` / `score` / `cooldown` / `last_check` は `null`。`in_use` はその source を使う run の合計で、
  CoS の +1 は無い（全数を `effective_max_runs` と比べ、満杯なら `excluded_reason: "at_capacity"`）。
  3.30〜3.35（作成・削除・確認・ログイン）の対象外。保存値は source を使う行が無くなると消える（reload / 再起動で判定）。
  実アカウントの `account_id`・`max_runs` は `(source_id, account_id)` ごとで、`DELETE /llm/sources/{source_id}/accounts/{account_id}` で保存値も消え、
  `POST /llm/sources/{source_id}/accounts` で作り直すと古い保存値は引き継がない。

#### 3.29a `PATCH /llm/sources/{source_id}/accounts/{account_id}` → 200 `AccountView`

**管理系**（`token_file` 未設定でも 401）。`active` のときだけ受け、`standby`/`draining` の間は 503 `standby`。クエリは受けない。
アカウントの上限を設定・解除する（ADR 2026-10-08-account-concurrency-limits §(d)）。

- 要求本文 `{"max_runs": 3}` で設定、`{"max_runs": null}` で保存値を消して既定（3.29 の `effective_max_runs` の 2・3 番目）に戻す。
  `max_runs` の欄が無い本文・未知の欄・オブジェクトでない本文・1..=32 の整数でない値（0、負数、33 以上、小数、文字列）は 400 `bad_request`。
- `{source_id}` は source ID（`claude_oauth` / `codex_oauth` / `opencode_go` / 暗黙の source の ID）、`{account_id}` は公開 account ID。
  実 account の account ID が 1〜64 文字の ASCII 英数字・`-`・`_` でなければ 400 `bad_request`。暗黙アカウントの account ID は source ID と同じ。
- 存在しないアカウントは 404 `account_not_found`。実 account: 根の下にディレクトリが無い、または source の根が設定されていない。
  暗黙アカウント: `account_id` が source ID と違う、または source が今の設定に無い。
  管理要求の経路が無い構成・根が無い構成の管理要求は 409 `accounts_unavailable`。暗黙アカウントは `[accounts]` が無くても編集できる。
- **使用中でも変更できる**。下げても走っている run は止めない（新しい run が `in_use` が下がるまで待つ）。celeris が DB に書いてから
  ディスパッチャの表を更新するので、**次の tick から効く**。再起動も `POST /reload` も要らず、どちらを跨いでも残る（DB が正本。backups の対象）。
- PATCH は `/llm/sources/{source_id}/accounts/{account_id}` を使い、静的な `check` / `login` suffix と衝突しない。
- 応答は更新後の `AccountView`（3.29 と同じ形）。

#### 3.30 `POST /llm/sources/{source_id}/accounts` → 201 `AccountView`（`Location` も同じ source/account 路）

**管理系**。要求本文 `{"id": "b"}`。`source_id` は account pool に対応する source ID（`claude_oauth` / `codex_oauth`）。
`id` の形が不正なら 400 `bad_request`。`<root>/<id>/` を 0700 で作る
（`root` はその source の根ディレクトリ。設定されていなければ 409 `accounts_unavailable`）。既にあれば 409
`account_exists`。作っただけでは `logged_in: false`（3.33 でログインする）。本文に `adapter` 欄は無い（未知の欄は 400）。

#### 3.31 `DELETE /llm/sources/{source_id}/accounts/{account_id}` → 200 `{}`

`source_id` は account pool に対応する source ID。ディレクトリを `<root>/.removed/<id>-<unix秒>/` に移す（認証ファイルは消さない。人が後で片付ける）。
`in_use > 0` なら 409 `account_in_use`、無ければ 404 `account_not_found`。進行中のログインは止める。
**実装は celeris 側で行う**（`AdminRequest::AccountRemove` 経由。`in_use` はディスパッチャの権威ある値
`account_in_use`（running/reviewing を直接見る。`(source_id, account_id)` に対応する実 account で判定するので、task-api のスナップショット経由のレースが無い）。

#### 3.32 `POST /llm/sources/{source_id}/accounts/{account_id}/check` → 200 `AccountCheckResponse`

`source_id` は account pool に対応する source ID。

```json
{"result": "ok" | "auth_failed" | "throttled" | "spawn_failed", "checked_at": "…", "detail": "ok",
 "usage": {"five_hour": {…}, "seven_day": {…}, "status": "allowed", "observed_at": "…", "source": "check"}}
```

`detail` と `usage` は無ければ欄ごと省略。存在しない `account_id` は 404 `account_not_found`。
claude-code はそのアカウントで `claude -p … --max-turns 1 --model <[accounts].check_model>` を、codex は
`codex exec --json --skip-git-repo-check "Reply with exactly: ok"`（モデルは指定しない）を、それぞれ 1 回だけ
（60 秒まで）実行し、観測値（`rate_limit_event` / `token_count`）を記録する。codex は出力に 401 の行が出たら
再試行を待たずに打ち切って `auth_failed` にする（未ログインだと 10 回ほど再試行して約 40 秒かかるため）。
**自動では走らない**（ADR-0022 D3 と同じ理由）。celeris 側で実行する（task-api はプロセスを起動しない）。

#### 3.33 `POST /llm/sources/{source_id}/accounts/{account_id}/login` → 200 `AccountLoginStart`

`source_id` は account pool に対応する source ID。アダプタで流儀が違う（ADR-0025 D5）:

- **claude-code**（`kind: "paste_code"`）: `{"kind": "paste_code", "url": "https://claude.com/cai/oauth/authorize?…", "expires_at": "…"}`。
  celeris が `claude auth login` を `CLAUDE_SECURESTORAGE_CONFIG_DIR=<dir>` で起動し、出力から認可 URL を取り出して返す
  （15 秒以内に出なければ 502 `login_failed`）。人はこの URL を自分のブラウザで開いて認可し、表示されたコードを
  3.34 で渡す。10 分で打ち切る。
- **codex**（`kind: "device_code"`）: `{"kind": "device_code", "url": "https://auth.openai.com/codex/device", "user_code": "ABCD-EFGHI", "expires_at": "…"}`。
  celeris が `codex login --device-auth` を `CODEX_HOME=<dir>` で起動し（標準入力は使わない）、URL と一回限りの
  コードを取り出して返す。人はこの URL を別のデバイスで開いて `user_code` を入力する（**GUI には貼り戻さない**）。
  子プロセスの終了を待って（最大 15 分）完了を判定する: `auth.json` ができていれば `logged_in: true` になる
  （GUI は tick ごとの再検証で気づく）。**`login/code`（3.34）は使わない**。

どちらも既に進行中のログインがあれば古い方を止めてやり直す。**`user_code`・URL はログに出さない**（3.34 も同様）。

#### 3.34 `POST /llm/sources/{source_id}/accounts/{account_id}/login/code` → 200 `AccountLoginResult`

claude-code のみ。要求本文 `{"code": "…"}`。`{"result": "ok" | "failed", "detail": "…"}`（`detail` は無ければ省略）。コードを `claude auth login` の標準入力に渡し、終了を 30 秒まで待つ。
exit 0 かつ `.credentials.json` ができたら `ok`。空・空白だけのコードは 422 `validation`（`errors[].field = "code"`）。
進行中のログインが無ければ 409 `login_not_started`。**コードはログにも応答にも出さない**。
source が Claude account pool 以外の場合は 409 `login_code_not_supported`（codex はデバイス認証だけで完結する。ADR-0025 D5）。

#### 3.35 `DELETE /llm/sources/{source_id}/accounts/{account_id}/login` → 200 `{}`

`source_id` は account pool に対応する source ID。進行中のログインを止める（無ければ何もしない）。

#### provider account-pool API（削除）

provider を使った account-pool の作成・編集 API は削除した。アカウント自体は `POST /llm/sources/{source_id}/accounts` と
`[accounts]` の source 設定で管理する。

### 3.36〜3.38 秘密（API キー等）の管理（ADR-0030。**すべて管理系: `token_file` 未設定でも 401**）

設計は ADR-0030。ADR-0017 の「API キーを GUI から入力して保存しない」を上書きする（人間の依頼）。秘密は celeris が
`[secrets] dir` の下にファイルで持つ（1 秘密 = 1 ファイル、ファイル名 = id、中身 = 値 1 行・0600。ディレクトリは 0700）。**値を返す
API は無い**（作成・削除だけ）。`[secrets]` が未設定なら 3 本とも 409 `secrets_unavailable`。`id` の規則はプロバイダ
と同じ（1〜64 文字の ASCII 英数字・`-`・`_`。`PUT`/`DELETE` の id はパスにあるので、無効な形は
provider 路は 2026-10-12 に廃止したので、他の管理系と同じく 404 `secret_not_found` にする）。

**使い方（`env_from_secrets`）**: `[adapters.<種別>]` と `[llm_sources.<id>]` の両方に、環境変数名 → 秘密 id の
対応 `env_from_secrets = { LDR_SEARCH_ENGINE_WEB_TAVILY_API_KEY = "tavily" }` を書ける（source の設定の
LLM 認証用キーは 3.24 の `credential_refs` からも書ける）。値は `build_adapters`
（アダプタを組み立てるとき）に読むので、鍵を入れ替えたら `POST /reload` が要る（GUI は保存後に自動で呼ぶ）。
優先順は celeris の環境 < `[adapters.*].env` < `[adapters.*].env_from_secrets` < 行の `env` < 行の
`env_from_secrets`。**秘密が見つからないのは設定エラーにしない**（`warn!` を出してその環境変数を渡さず、その層
は下の層の値に道を譲る。run はワーカー自身のエラー（鍵が無い）で失敗する）。source の環境変数に平文で書く
従来の方法も残る（既存設定を壊さない）。

#### 3.36 `GET /secrets` → 200 `SecretList`

```json
{"dir": "/home/u/celeris/secrets",
 "items": [
   {"id": "tavily", "updated_at": "2026-09-17T01:00:00Z", "fingerprint": "a1b2c3d4",
    "used_by": [
      {"scope": "adapter", "name": "local-deep-research", "env": "LDR_SEARCH_ENGINE_WEB_TAVILY_API_KEY"},
      {"scope": "source", "name": "claude_oauth", "env": "credential"}
    ]}]}
```

**値は返さない**。`fingerprint` は値（末尾の改行を除く）の sha256 の先頭 8 桁（16 進。人が「入れ替えた鍵が届いているか」を確かめる
ためで、値そのものは復元できない）。`updated_at` はファイルの mtime。`used_by` は celeris の**起動時の設定から導いた**もの
（`[adapters.*].env_from_secrets`、`[knowledge.langmem].api_key_secret`、`[llm_sources.<id>].credential_ref` を走査する。`POST /reload` では更新されない。
GUI は再計算しない）。**設定が参照している id は、まだ鍵を入れていなくても `items[]` に載る**
（`updated_at` と `fingerprint` が `null`。GUI が「鍵を入れる場所」を一覧に出せるようにするため）。したがって
`items[]` = ファイルとして存在する秘密 ∪ どこかの `env_from_secrets` が指している id。ファイルがある id を
先に id 昇順、続けて未設定の id を id 昇順で並べる。`dir` のディレクトリがまだ無ければファイルは 0 件として扱う。

#### 3.37 `PUT /secrets/{id}` → 200 `SecretPutResult`

要求本文 `{"value": "tvly-abc123..."}`。作成／置き換え（既にあれば上書き）、ファイルを 0600 で
atomic（一時ファイル→rename）に書く。空文字・空白だけの値は 422 `validation`。本文が JSON として読めない・型違いは
400 `bad_request`（`detail` は固定文で、本文の値を反射しない）。応答は
`{"id", "updated_at", "fingerprint"}`（**値は含まない**）。無効な id（パス区切りを含む等）は 404
`secret_not_found`（他の管理系と同じ規約。本文を見る前に判定する）。

#### 3.38 `DELETE /secrets/{id}` → 200 `{}`

ファイルを削除する。無ければ 404 `secret_not_found`。

**ログ・応答のどこにも値は出ない**（`who = "admin"`, `op = "secret_put" | "secret_delete"`, `secret_id` だけ記録
する。ADR-0024 D5 と同じ規律）。

### 3.39〜3.41 クラスタへの接続を GUI から張る（ADR-0032。**すべて管理系: `token_file` 未設定でも 401**）

設計は ADR-0032。ADR-0018 D2/D7 の「celeris から対話的な認証は絶対に行わない・接続を張るのは人力」を、
`[[clusters]].auth` で opt-in する形に上書きする（既定 `"manual"` は従来どおり celeris が接続を張らない）。
実際の ssh の起動・`SSH_ASKPASS` を使った検証コードの中継は celeris 側（`AdminRequest::ClusterConnect*`）が行い、
task-api 自身は ssh を起動しない（DESIGN §5.10 の境界）。未知の `id`（`[[clusters]]` に無い）はどの操作も
404 `cluster_not_found`。3 本とも `active` のときだけ受け、`standby`/`draining` の間は 503 `standby`（§1.5）。
celeris への管理要求の経路が無い・応答が時間内に返らない（3.39・3.40 は 40 秒、3.41 は 10 秒）ときは 500 `internal`。

#### 3.39 `POST /clusters/{id}/connect` → 200 `ClusterConnectStart`

```json
{"kind": "connected"}
```
```json
{"kind": "needs_code", "prompt": "(rmaeda@130.158.241.2) Verification code: ", "expires_at": "2026-09-17T01:35:00Z"}
```

- `kind = "connected"`: コード不要で張れた（`auth = "publickey"` で鍵だけの接続が通った、または既に
  多重接続があった。ADR-0032 D2: 既にあれば新しく張らずに成功を返す）。`prompt`・`expires_at` は欄ごと省略。
- `kind = "needs_code"`: ssh がプロンプトを出した（`auth = "totp"`）。`prompt` は ssh が実際に出した文字列を
  そのまま返す（ユーザ名・ホスト名を含みうる）。人はこれを見て検証コードを入力し、3.40 に渡す。
  `expires_at`（300 秒後）を過ぎたセッションは celeris が自動で片付ける。進行中のセッションがあれば古い方を畳んでやり直す。
- `auth = "manual"` のクラスタへの `connect` は 409 `cluster_connect_not_supported`
  （人が `scripts/cluster-login.sh` で張る運用のまま。ADR-0032 D7）。
- `kind = "needs_host_key"`（ADR 2026-11-30 D4）: ssh が初めての接続先の host key の確認を求めた。`prompt` は
  fingerprint を含む ssh のプロンプトの全文。人が信頼するなら 3.40b、しないなら 3.41 の取り消し。検証コードの
  `/connect/code` はこのセッションに 409 `cluster_connect_not_started` を返す。
- 接続そのものの失敗（ssh の失敗、タイムアウト）は 502 `cluster_connect_failed`。`detail` に一行の手がかり、拡張欄
  `stage`（止まった段階: `tcp_connect` | `host_key` | `prompt_wait` | `code_verify`）と `stderr_tail`（ssh の stderr の
  末尾。検証コードは入らない）を持つ（ADR 2026-11-30 D1）。`[[clusters]] fallback_hostnames` があれば、`tcp_connect` で
  落ちたときに次の候補を試し、全て落ちたら接続先ごとの stderr を `[<名前>]` 付きで並べる（D3）。
- **プロンプト文字列はログに出さない**（ユーザ名・ホスト名が入るため。ADR-0032 D4）。`GET /clusters` にも出さない
  （3.23）。

#### 3.40 `POST /clusters/{id}/connect/code` → 200 `ClusterConnectResult`

要求本文 `{"code": "123456"}`。`{"ok": true}`（`detail` は無ければ欄ごと省略）。

- 本文が JSON として読めない・型違いは 400 `bad_request`（`detail` は固定文で、本文の値を反射しない）。
- コードは `trim` して空、または制御文字を含めば ssh に渡さず 422 `validation`（`claude_account.rs::submit_code`
  と同じ注入防止。長さや文字種は制限しない）。この場合 `admin_tx` には何も送らない。
- 進行中のセッションが無ければ 409 `cluster_connect_not_started`。
- **コードが間違っていた（ssh が接続できなかった）場合は 422 ではなく 200 `{"ok": false, "detail": "…"}`**。
  422 は「celeris がコードを ssh に渡すことすら拒んだ」ときだけで、ssh の認証結果は `ok` で伝える
  （ADR-0032 D5。GUI は `ok: false` を握りつぶさずに画面へ出す）。`detail` に**コードは含まれない**。
- **コードは受け取ってもログにも応答にも出さない**（`who = "admin"`, `op = "cluster_connect_code"`, `cluster`
  だけ記録する。ADR-0032 D4）。

#### 3.40b `POST /clusters/{id}/connect/host-key` → 200 `ClusterConnectStart`

本文は取らない（`{}`）。進行中のセッションが host key の確認を待っていれば ssh に `yes` を渡し、次のプロンプト
（`needs_code`）か接続の成立（`connected`）を 3.39 と同じ形で返す。失敗は 3.39 と同じ 502 `cluster_connect_failed`
（`stage`・`stderr_tail` 付き）。host key の確認を待つセッションが無ければ 409 `cluster_connect_not_started`。
ADR 2026-11-30 D3 の候補の接続先では、信頼した host key は celeris の known_hosts
（`$XDG_STATE_HOME/celeris/ssh_known_hosts`）に入り、人の `~/.ssh/known_hosts` は変わらない。

#### 3.40a `POST /terminals` → 201 `TerminalOpened`、`POST /terminals/{id}/close` → 204

ADR 2026-10-27-web-terminal D3・D4。主体が `human:web`（web gateway の token）でなければ 403
`terminal_forbidden`（operator・MCP・CoS・別の人の token・token の無い構成）。本文 `{"target": "local" |
"cluster:<id>", "client": "<Host と接続元>"}`。`local` は daemon のユーザーの login shell（`-l`、cwd は HOME）。
クラスタは snapshot で ControlMaster が繋がっていなければ 409 `cluster_not_connected`、絶対の作業 dir が無ければ
409 `work_dir_unset`。応答は `{session_id, target, argv, cwd, remote_dir?}`。close の本文は `{reason, duration_secs?,
exit_code?}`、`reason` は `user`・`disconnect`・`idle_timeout`・`max_duration`・`logout`・`exited`・`spawn_failed`・
`gateway_shutdown`。開始・終了は追記専用の表 `terminal_session_events` に残る。端末の入出力は daemon に来ない。

#### 3.41 `DELETE /clusters/{id}/connect` → 200 `{}`

進行中の接続セッションがあれば取り消し（ssh の子プロセスをプロセスグループごと落とす）、celeris が保持している
master も落とし、さらに人が張った master が残っている場合に備えて `ssh -o BatchMode=yes -O exit <host>` を呼ぶ。
接続が元から無い（`-O exit` が失敗する）場合も 200。

### 3.42〜3.49 組織・案件・途中目標（ADR-0033 D1/D2）

SPEC §3.2〜§3.3 の「組織（一つ、役割の木）」と「案件・仕事の木」を第一級のエンティティにしたもの。
既存の `tasks` は実行基盤として残り、案件の仕事の木は `tasks WHERE project_id = ?`（DAG は従来どおり
`parent_id` / `depends_on`）。**組織の編集（3.43〜3.45）、案件の作成と変更（3.46 の `POST`、3.48）、
途中目標の作成と変更（3.49）が管理系**（`token_file` 未設定でも 401。案件を作ると秘書の run が起きるので、
`POST /org/{id}/messages` と同じ規律）。読み取り（3.42・3.46 の `GET`・3.47）は通常の要求（トークンを設定した
celeris では、他の全要求と同じくトークンが要る）。

#### 3.42 `GET /org` → 200 `OrgList`

```json
{"items":[{"id":"secretary","parent_id":null,"name":"秘書","kind":"secretary","brief":"…",
           "position":0,"created_at":"…","updated_at":"…"},
          {"id":"research-survey","parent_id":"research","name":"関連研究調査課","kind":"section",
           "genre":"literature","brief":"…","position":6,"created_at":"…","updated_at":"…"}]}
```

- クエリは受けない（知らないクエリキーは 400）。
- 並びは `position` 昇順、同値なら `id` 昇順。**木は GUI が `parent_id` で組む**（API は入れ子にしない）。
- `kind` は `secretary`（根。1 つだけ）/ `department`（部）/ `section`（課）。
- `genre` は `[[genres]] id`（無ければ項目ごと出ない）。その「人」が仕事に使うハーネスの束（ADR-0027/0028）。
  書き込み（3.43 / 3.44）では**設定の `[[genres]]` にある id だけ**を受ける（無い id は 422 `validation`、
  `errors[0].field = "genre"`。分野を 1 つも設定していない celeris では検証しない）。
- 初期の形は `org_include` が指すファイル（`config/org.example.toml`）から、**DB の `org_nodes` が空のときだけ**
  蒔かれる。以後は DB が正で、設定を書き換えても反映されない（ADR-0033 D1）。

各ノードは `profile` を持ち、**子は親を継ぐ**（ADR-0046 D1）。応答には
そのノード自身の `profile`（空なら項目ごと出ない）と、**継いだ後**の `effective_profiles[]` の両方が入る。

```json
{"items":[{"id":"cos","parent_id":null,"name":"Chief of Staff","kind":"secretary",
           "profile":{"harnesses":{"allowed":["conversation","plan"],"default":"conversation"},
                      "knowledge":[{"kind":"kb","scope":"user"}],
                      "policy":["人に返す文は、人が数十秒で読める分量にする。"]},
           "position":0,"created_at":"…","updated_at":"…"},
          {"id":"software-engineering","parent_id":"engineering","name":"Software Engineering","kind":"section",
           "profile":{"skills":["rust","sqlite"],"tools":["gh"],"harnesses":{"default":"coding"}},
           "position":0,"created_at":"…","updated_at":"…"}],
 "effective_profiles":[{"node_id":"cos","chain":["cos"],"harnesses_allowed":["conversation","plan"],
                        "harness_default":"conversation","policy":["…"]},
                       {"node_id":"software-engineering","chain":["cos","engineering","software-engineering"],
                        "skills":["software","rust","sqlite"],"harnesses_allowed":["coding"],
                        "harness_default":"coding","tools":["gh"],"policy":["…","…"]}],
 "lead_sessions":[{"node_id":"engineering","turns":3,"approx_tokens":12345,"last_used_at":"…"}]}
```

`lead_sessions[]`（`NodeSessionSummary`）は部門長（`kind = "department"`）
の継続セッション（`node_sessions`、`kind = "lead"`）が**あるノードだけ**、`node_id` で
対応づけて渡す（無いノードは配列に出ない。空なら `lead_sessions` 自体を省略。ADR-0054 D1/D3）。組織画面はこれで
「継続中のセッション: turns / tokens / 最終使用」を部門長ノードに出す。CoS の対話セッションはここには
出ない（CoS チャットの画面が状態を見せるため）。

- `effective_profiles[]` は `items[]` と**同じ並び**で、`node_id` で対応づく（空なら省略）。`chain` は根から葉までの
  ノード id（GUI の「どこから継いだか」）。
- 継ぎ方（ADR-0046 D1。GUI はこれを再実装しない。表示は `effective_profiles` をそのまま使う）:
  `skills` / `knowledge` / `skills_mounts` / `tools` / `harnesses.allowed` / `permissions.approvals` は**親と和**
  （根→葉の順、重複は落ちる）、`deny_tools` は和だが**常に勝つ**（実効の `tools` から引かれる）、
  `browser` / `run` / `model.tier` / `harnesses.default` / `review.*` は**子が勝つ**、`model.allowed_tiers` は**交わり**
  （空の親は制限なし）、`budget.max_lane` / `budget.max_attempts` は**最も厳しい値**（ADR-0069 D2）、
  `policy` は根→葉の順に**連結**。
- `profile` の項目はすべて任意。空の `profile` は応答に出ない。

#### 3.43 `POST /org` → 201 `OrgNode`（`Location: /api/v1/org/{id}`）（**管理系**）

要求本文 `{"id":"coding-poc","name":"PoC・R&D 課","kind":"section","parent_id":"coding","genre":"coding","brief":"…","position":4}`。
`parent_id` / `genre` / `brief` / `position` / `profile` は省略可（`brief` と `position` の既定は `""` / `0`）。
知らない欄・本文の解析の失敗は 400 `bad_request`。

- `id` は英小文字ケバブ（`[a-z0-9-]`、1〜64 文字、先頭末尾は `-` でない）。
- 既にある `id` は 409 `org_node_exists`（更新は 3.44）。
- 検証に落ちたら 422 `validation`: `id` の綴り違反、空白だけの `name`、秘書が 2 人、秘書に親がある、
  秘書以外に親が無い、親が存在しない、自分を祖先にする、種類の順序違反（`secretary` > `department` > `section`）。

任意で `profile` を受ける（省略時は空。ADR-0046 D1）。`profile` の検証に落ちたら
422 `validation`（`errors[0].field = "profile"`）:

- `tools` / `deny_tools` の語彙は `gh` / `tavily` / `exa` / `docker` / `cluster:<id>` だけ（それ以外は 422）。
- `harnesses.allowed[]` / `harnesses.default` / `review.harness` は**設定にある分野（ハーネス）id**か組み込み
  （`conversation` / `plan` / `reviewer` / `smoke` / `knowledge`）だけ（分野を 1 つも設定していない celeris では検証しない）。
- `skills[]` は小文字の `[a-z0-9._-]`、1〜64 文字。`skills_mounts[]` は小文字の `[a-z0-9-]`、1〜64 文字。
- `browser` は `BrowserCapability` の検証に通ること。
- `run` は `"host"` / `"container"`、`model.tier` と `model.allowed_tiers[]` と `review.tier` は
  `"frontier"` / `"standard"` / `"cheap"` だけ（知らない綴り・知らない欄は本文の解析で落ちて 400 `bad_request`）。

#### 3.44 `PATCH /org/{id}` → 200 `OrgNode`（**管理系**）

`{"name":…, "kind":…, "parent_id":…, "genre":…, "brief":…, "position":…, "profile":…}` のうち**書いた項目だけ**を変える
（空の本文は `{}` と同じ）。`genre` は設定の `[[genres]]` にある id だけ（無い id は 422 `validation`）。
`"genre": null` と書けば分野を外せる（書かなければ今の値のまま）。`parent_id` は付け替えだけで、`null` は
「書かない」と同じ（親を外せない）。無い id は 404 `org_node_not_found`。
検証は 3.43 と同じ（付け替え・`kind` の変更で木が壊れるなら 422。既存の子との種類の順序も見る）。

`profile` は**丸ごと差し替え**（部分更新はしない）。書かなければ今の値のまま、
`{}` を書けば空になる。検証は 3.43 と同じ。実効 profile（継いだ後）は `GET /org` の
`effective_profiles[]` で読む（`PATCH` の応答は**そのノード自身の** `profile` だけを返す。ADR-0046 D1）。

#### 3.45 `DELETE /org/{id}` → 204（**管理系**）

- そのノードを `assignee` に持つ**未終了のタスク**があれば 409 `org_node_in_use`（SPEC の「消すときに仕事を
  抱えていたら」。ADR-0033 D1）。
- 子ノードが残っていても 409 `org_node_in_use`（木を宙ぶらりんにしない）。
- 無い id は 404 `org_node_not_found`。

#### 3.46 `GET /projects` → 200 `ProjectList` / `POST /projects` → 201 `Project`（**`POST` は管理系**）

`POST` の要求本文 `{"title":"Pluvio の新テーマ","request":"Pluvio を基盤に用いた新たな研究テーマの模索、検証"}`
（応答に `Location: /api/v1/projects/{id}`）。
作られた案件は必ず `status = "proposed"`（秘書が理解確認・方針を返すまで人の返事待ち。
SPEC §7 / ADR-0033 D2）。空白だけの `title` / `request` は 422 `validation`。知らない欄は 400 `bad_request`。
一覧は `created_at` の降順。

`GET /projects` の各項目（`ProjectListItem`）は `Project` の欄を平らに持ち、ADR 2026-10-27-project-brief D4 の
`brief`（§3.48a の要約。無ければ省略）・`task_counts`（task の状態 → 件数）・`last_activity_at`（task の
`updated_at` の最大と案件の `updated_at` の遅い方）・`human_waits`（`GET /inbox/items?project=` と同じ数え方の
件数）・`oldest_human_wait_at`（その最古の `created_at`。無ければ省略）を添える。`GET /projects/{id}` にも `brief` が付く。

`GET /projects` は**アーカイブされた案件を既定で隠す**。`?archived=1`
（`1`/`0`/`true`/`false`）で全部返す（他のクエリキーは 400）。`GET /projects/{id}`（個別）は既定でもそのまま見える。
`Project` の状態は `proposed` / `active` / `paused` / `done` / `cancelled`。`paused` / `cancelled` は
§3.84〜3.91 の専用のエンドポイントでだけ入る（ADR-0044 D6）。

任意で `workspace`（**案件の作業場所** = コードのある場所）を受ける（ADR-0039 D1）:

```json
{"title":"Pluvio の PoC","request":"…",
 "workspace":{"kind":"local","path":"~/workspace/rust/pluvio-poc"}}
{"title":"benchfs の検証","request":"…",
 "workspace":{"kind":"remote","cluster":"pegasus","path":"/work/NBB/rmaeda/workspace/rust/benchfs"}}
```

- `kind` は `local`（手元の普段のパス。SPEC §2.1）か `remote`（クラスタ側の作業ディレクトリ。ADR-0018 D1。
  celeris は写しを持ち、`sync` の設定で往復する）。
- `local` の `~` / `~/…` は celeris の `$HOME` で**展開して保存する**（`GET` は展開後の絶対パスを返す）。
  `remote` の `path` はクラスタ側なので展開しない。`remote` の `path` は省略可（省略・相対パスはクラスタの
  `work_dir` から解決する。ADR-0059 D6）。
- `remote` の `cluster` が `[[clusters]]`（`GET /clusters`）に無ければ 422 `validation`
  （`errors[].field = "workspace.cluster"`）。
- 省略すれば「作業場所なし」（`Project.workspace` は応答に出ない）。
- この作業場所は案件に属するタスクの**子タスク（分解・委譲）**が継ぐ（明示 > 案件 > 親。ADR-0039 D2）。
  コードを扱う案件では、GUI から必ず入れてもらうのがよい。

案件は**リポジトリを複数持てる**（3.68〜3.71。ADR-0043 D1）。
`POST /projects {workspace}` と `PATCH /projects/{id} {workspace}` は **primary のリポジトリを
作る／書き換える**（`"workspace": null` は primary を消す。未終端のタスクが使っていれば 409 `repo_in_use`）。
`Project.workspace` は primary の `location` の写し。`GET /projects/{id}` の応答には `repos[]`（primary が先頭）が入る。

`kind = "local"` も `kind = "remote"` も任意で `mode` を持てる（`"worktree"` | `"shared"`、**既定
`"worktree"`**。ADR-0041 D1 / ADR-0059 D1）。知らない値は 400 `bad_request`（本文の解析で落ちる）。

```json
{"workspace":{"kind":"local","path":"~/workspace/agent-platform","mode":"worktree"}}
```

- `local` の `"worktree"`（既定）: `path` が git リポジトリなら、celeris は**タスクごとに `git worktree` を切る**
  （ブランチは `celeris/<task_id>`。接頭辞は `[workspace] worktree_branch_prefix`）。run のログ（`runs/`）と
  成果物（`artifacts/`）は**作業ツリーの外**の `<workspace_root>/<task_id>/` に置かれ、ファイル系エンドポイント
  （§3.7〜§3.9）と `workspace_dir` もそちらを指す。置き場所・base・後片付けは ADR-0041 D1 / ADR-0043 / ADR-0079 D6。
- `local` の `"shared"`: `path` をそのまま作業ディレクトリにする（celeris 専用の使い捨てリポジトリ向け）。
- `path` が git リポジトリでなければ `"worktree"` でも `"shared"` と同じ。
- `remote` の `mode` はクラスタ側の同期方針（`"worktree"` = クラスタの `sync` に従う。ADR-0059 D1）。
- 省略したものは応答の JSON にも出ない。

#### 3.47 `GET /projects/{id}` → 200 `ProjectDetail`

```
GET /api/v1/projects/{id}?include_frozen=true
```

```json
{"project":{…Project…},
 "repos":[{…ProjectRepo…}],
 "milestones":[],
 "milestones_frozen":2,
 "milestones_frozen_open":1,
 "tasks":[{"id":"01J…","title":"調べる","status":"ready","parent_id":null,"depends_on":[],
           "assignee":"research-survey","milestone_id":null,"is_root_task":true,
           "conversation":false,"support":null}],
 "root_totals":{…ProjectRootTotals…}}
```

`project` には案件の作業場所（`workspace`。ADR-0039 D1。決めていない案件では出ない）も入る。
`repos` は案件のリポジトリ（primary が先頭。ADR-0043 D1）。
`tasks` は**仕事の木を描くのに必要な分だけ**（`created_at` 降順で最大 2,000 件。詳細は `GET /tasks/{id}`）。
`project_id` が一致するタスクだけが入り、他の案件・案件に属さないタスクは出ない。
ULID でない id・無い案件は 404 `project_not_found`。知らないクエリキーは 400。

- `is_root_task` が `true` の行は案件の root task（案件直下・木の子でない・対話でも裏方でもない。ADR-0079 D13）。
- `conversation` が `true` の行は**対話用タスク**（人への返事のための run。3.54 参照）なので、仕事の木からは
  隠してよい。`support`（§3.3 の `TaskSummary.support` と同じ規則）が `null` でない行は裏方なので、
  GUI は仕事の木から一括で外せる。
- `root_totals` は root task の数（状態ごと）とその subtree の合計（`tasks` と同じ 2,000 件の範囲。ADR-0079 D11）。

途中目標と案件計画は**凍結した履歴**（ADR-0079 D13）。既定では `milestones` は空で、件数だけ
`milestones_frozen`（全行）と `milestones_frozen_open`（そのうち終端でないまま凍結した行）に入る。
`?include_frozen=true` のときだけ、`milestones[]` に全行と `project_plan`（案件計画の DAG。無ければ省略）を
読み取り専用で返す。

`milestones[]` の各行は `Milestone` のフィールドが**そのまま平らに**出たうえで、
2 つが増える（どちらも無ければ省略。ADR-0038 D1 / D4）:

- `review`: その途中目標についての**秘書のレビューの返事**（`{message_id, text, at}`）。
- `proposal`: その返事が提案した**次の途中目標**（`proposed` の最新。`review` がある行にだけ付く）。

#### 3.48b `/projects/{id}/controller`（ADR 2026-11-04-project-controller A1）
案件ごとの durable wake の状態。`project_controller_state`・`project_wakes`・`project_controller_decisions`（migration 0112）。
wake は events（root の done・failed・review 不合格、子の待ちの解消、回答・承認、外部待ちの解除）・停滞の検出・
cron の `project_reconcile`・人の操作から daemon が作り、`UNIQUE(project_id, wake_key)` で再配送を 1 件に束ねる。
mode は `off`（既定）・`dry_run`・`shadow`・`enabled`。`off` の案件は wake を積まない。

- `PUT` の本文 `{"mode": "shadow", "expected_revision": 0, "reason": "…"}`。mode を上げる（`off` → `shadow` など）のは
  人の token だけ（他は 403 `project_controller_mode_requires_human`）。`shadow`・`enabled` は `[project_controller]
  allowed_project_ids` の案件だけ（403 `project_controller_not_allowed`）。`expected_revision` が今の `revision` と
  違えば 409 `project_controller_revision_conflict`。
- `GET` の `ProjectControllerView` は `{state, pending_wakes, last_decision, budget_today, summary}`。`budget_today` は `{day, cos_inputs, roots, tokens, usd, usd_unknown_runs, not_launched_runs, price_table_version, chat_starts}`（`usd` は案件の task run と案件 CoS chat run の換算費用の和＝`max_usd_per_day` の判定に使う量、`usd_unknown_runs` は費用不明の run の数、`not_launched_runs` は起動前に確かに終わった案件 CoS chat run の数〈`finished_at` あり・`launched_at` なし・`prelaunch_reason` が閉じた列挙内の run だけ。費用不明にも `usd` にも入れない。UTC 日付は `usd_unknown_runs` と同じ〉、`price_table_version` は換算に使った単価表の版、`tokens` は表示用の input + output）。`summary.budget_limits` は `max_usd_per_day`（USD 相当。token 数の上限欄は無い）を返す。`summary`（第 3 フェーズ P2-J、
  [ADR](../../../agent-docs/adr/2026-11-05-phase3-p2j.md)）は画面の写しで、判定の根拠ではない:
  - `outcomes[]`: `{id, title, source, recorded, evidence_root_ids[], reached}`。`reached` は人の到達の記録（承認済みの Roadmap の
    `reached`。`POST …/roadmap/outcomes/{oid}/status` だけが書く。controller は記録しない）と条件を満たす root（done・合格・取り込み済み）の
    両方があるときだけ真（判定の I1 と同じ規則）。`outcomes_invalid` は依頼文の block の誤り。
  - `waiting`: phase が `waiting`・`blocked`・`paused`・`cancelled` のときだけ `{phase, kind, rule_id, details[], decision_id, decided_at, resume_note}`。
    `kind` は `guard`・`authority`・`achievement_unverified`・`script_unavailable`・`invalid_proposal`・`escalation`・`wait`・`paused`・
    `cancelled`・`other`（最後の判断の規則と効果から）。`resume_note` は再開の条件の文（問いの通知の本文の末尾と同じ文。正本は
    `task_core::project_wake::resume_note`）で、最後の判断の効果が `open_escalation` のときだけその `category` から入る。`category` が空・
    文が空（`guard_budget`。期限は通知の要約が書く）・他の効果（TS の `wait` など）は `null`
    （[ADR](../../../agent-docs/adr/2026-12-07-controller-wait-resume-note.md)）。画面はこの文を出すだけで判定しない。
  - `authority`: `{launch_root_allowed, launch_root_reason, grants[{id, action_class, scope_kind, scope_ref, expires_at, budget_remaining}]}`
    （生きている許可だけ）。
  - `next_wake`: `{at, backoff_until, pending_kinds[]}`。`budget_limits`: `[project_controller.budget]` の起動時の値。
  - `trace`: 最後の判断の `{decision_id, rule_id, mode, effect_state, effect_ref, based_on_revision, snapshot_sha256, generation_id, decided_at}`。
- `POST …/wake` の本文 `{"external_ref": "job-1", "note": "…", "idempotency_key": "k1"}`。wake key は
  `external:<external_ref>:<idempotency_key>`（`:` は書けない）。応答 `{"wake_key": "…", "added": true}`。

#### 3.48c `/projects/{id}/roadmap`（ADR 2026-11-04-project-controller 付記 A5）
案件の Roadmap は人が認可した途中目標の版。旧 milestones（ADR-0079 で凍結、410 のまま）とは別の名詞で、
`milestones` 表・`Task.milestone_id`・ExecutionPlan の stage は読まない。brief（§3.48a、動的な要約の全置換）の
書き込みは版を変えない。
- `RoadmapVersion`: `{project_id, version, status: proposed|approved|rejected|superseded, base_version, request_sha256, change_reason, outcomes: [{id, title, acceptance[], priority, depends_on[], dropped}], proposed_by, proposed_at, decided_by, decided_at, decision_note, superseded_at}`。行は追記専用（status の前進だけ）。
- `Roadmap`: `{project_id, version, status, request_sha256, change_reason, proposed_by, decided_by, decided_at, outcomes: [{id, title, acceptance[], evidence[], priority, depends_on[], status: open|in_progress|reached|dropped, root_task_ids[]}]}`。`root_task_ids` は controller の起票（`outcome_ids`）と状態の記録から。
- `RoadmapHistory`: `{versions: [RoadmapVersion], outcome_events: [{id, outcome_id, kind: status|root_linked, status, root_task_id, roadmap_version, evidence[], reason, actor, created_at}]}`。
- Outcome の `id` は版をまたいで不変。approved の版の id は次の版で消せず、`dropped: true` で取り下げる。
- approved の版があれば controller の snapshot は request の ```` ```celeris-outcomes ```` block の代わりにその版の（取り下げを除く）Outcome を `source: roadmap` で読み、`roadmap` に `Roadmap` を入れる。

#### 3.48a `PUT /projects/{id}/status` → 200 `ProjectBrief`（**管理系**）

案件の状態の要約（ADR 2026-10-27-project-brief）を**全置換**で書く。本文:

```json
{"objective":"…","state":"…","open_issues":["…"],"next_actions":["…"],
 "waiting_on":[{"kind":"human","note":"P0-2 の判断"},{"kind":"task","target":"01J…","note":"計測"},
               {"kind":"external","target":"sirius","note":"保守明け"}],
 "evidence_refs":["task:01J…","run:01J…","docs/x.md"]}
```

- `objective`（≤ 2,000 字）・`state`（≤ 4,000 字）は必須で空は 422。一覧は各 20 件・各 500 字まで。
- `waiting_on[].kind` は `human` / `task` / `external`。`task` の `target` はこの案件の task id（違えば 422）。
- 応答と `GET /projects`・`GET /projects/{id}` の `brief` は本文に `project_id`・`updated_at`・`updated_by` を足したもの。
  `updated_by` は直接の `PUT` では呼び出しの principal（`human:web`・`operator:<name>`）、CoS では `cos:<thread id>`。
- CoS（`/cos/operations` の `project.status_put`）からは**その案件の案件 CoS スレッドの run だけ**が書ける
  （統括 CoS・他案件の CoS は 403 `project_brief_forbidden`、`rejected` で記録）。案件が無ければ 404。

#### 3.48 `PATCH /projects/{id}` → 200 `Project`（**管理系**）

`{"status":…, "workspace":…, "slug":…, "title":…, "request":…}` のうち**書いたものだけ**を変える。
知らない欄・知らない `status` の値は 400 `bad_request`（本文の解析で落ちる）。

- `status`: `"proposed"` / `"active"` / `"done"`。**`paused` / `cancelled` は入れられない**
  （422 `validation`、`errors[0].field = "status"`。§3.84〜3.91 の専用のエンドポイントを使う。ADR-0044 D6）。
- `{"workspace":{"kind":"local","path":"~/workspace/rust/pluvio-poc"}}` — 作業場所（primary のリポジトリ）を
  設定・差し替える（`POST` と同じ検証・`~` の展開・422）。`{"workspace":null}` は作業場所を消す
  （未終端のタスクが使っていれば 409 `repo_in_use`）。
- `slug`: 知識ベースの置き場 `projects/<slug>/` の slug（小文字の `[a-z0-9-]`、1〜64 文字、`-` の連続・先頭末尾は
  不可、案件 ID の形は不可。違反は 422、他の案件と重複すれば 409 `project_slug_in_use`）。KB のディレクトリは動かさない
  （ADR-0044 D7）。
- `title`（前後の空白を除いて 1〜200 文字）/ `request`（同じく 1〜20,000 文字）。空・長すぎるものは 422。
  `request` を書き換えても run は起きない（ADR-0072）。
- `auto_integrate` は案件の欄ではなくなった（リポジトリの欄。§3.69・§3.70）。書けば（値によらず）422 `validation`
  （`errors[0].field = "auto_integrate"`。ADR 2026-11-14-repo-auto-integrate D8）。
- `auto_advance` は廃止（書けば 422 `validation`、`errors[0].field = "auto_advance"`。ADR-0079 D13）。
- どれも書かない（`{}`）は 422 `validation`。
- ULID でない id・無い案件は 404 `project_not_found`。

#### 3.49 途中目標: `POST /projects/{id}/milestones` → 201 `Milestone` / `PATCH /milestones/{id}` → 200 `Milestone`

**廃止**（ADR-0079 D13）。どちらも管理系の認証（401）を通ったあと、本文を見ずに 410 `removed_by_adr_0079`
（`adr = "ADR-0079"`、`instead` に代わりの経路）を返す。途中目標は root task の段階で表す
（`POST /tasks` に `project_id` と `stages_hint`）。既存の途中目標は凍結され、読み取りは
`GET /projects/{id}?include_frozen=true`（3.47）。

### 3.50〜3.53 報告（ADR-0033 D3）

報告は**下から上へ**流れる。生成は決定的（run の `done` / `error` / `question` から celeris が 1 件作る。LLM は呼ばない）、
**圧縮だけが LLM**（親ノードに子の報告が既定 4 件（`[reports] compress_after`）たまるか、最古が既定 2 時間
（`[reports] compress_after_secs`）を過ぎたら「まとめの run」を 1 回起こし、その `done` が
親の報告になる。`sources` に子の id が入る）。**悪い知らせ（`bad_news`）は圧縮を待たず、各祖先に複製されて秘書まで届く**
（SPEC §2.4）。人が見るのは `level = 0`（秘書）の報告。

- **読み取り（3.50 / 3.51）は通常の認証**、**既読と通知（3.52 / 3.53）は管理系**（`token_file` 未設定でも 401）。

#### 3.50 `GET /reports` → 200 `ReportList`

```
GET /api/v1/reports?project=<ULID>&node=<org id>&level=<n>&unread=true&limit=50
```

- 新しい順（`created_at` 降順、同値は id 降順）。`limit` の既定は 50、1〜500 に丸める。知らないクエリキーは 400。
  ULID でない `project` は 400 `bad_request`。
- `level=0&unread=true` が**秘書レベルの未読**（GUI の「報告の流れ」の既定）。
- `Report`: `{id, project_id?, node_id, task_id?, kind, level, headline, body, sources[], read_at?, created_at}`。
  `kind` は `progress` / `result` / `bad_news` / `proposal` / `question`。`project_id` が無いものは「案件なし」
  （クラスタが落ちた等、案件に紐づかない悪い知らせ）。

#### 3.51 `GET /reports/{id}` → 200 `ReportDetail`

- `{report, sources_expanded[]}`。`sources_expanded` は `report.sources` の順に引いた元の報告（消えていたものは飛ばす）。
- 無い id・ULID でない id は 404 `report_not_found`。

#### 3.52 `POST /reports/read` → 200 `{updated}`（**管理系**）（廃止。2026-11-17、ADR 2026-11-17-console-deprecated-api-aider-removal）

#### 3.53 `POST /reports/notified` → 200 `{last_notified_at}`（**管理系**）（廃止。2026-11-17、ADR 2026-11-17-console-deprecated-api-aider-removal）

#### `GET /daemon` への追加（3.20）

`DaemonSnapshot.reports`（`ReportsLive`。未読数を読めなければ `null`）:

```
reports: { unread_secretary: u32, unread_bad_news: u32 }
```

このフィールドはディスパッチャではなく**API が応答を組むときに DB から数えて埋める**。`last_notified_at`・`notify_now` は 2026-11-17 に消した（ADR 2026-11-17-console-deprecated-api-aider-removal D3）。

#### 3.54〜3.55 対話（ADR-0033 D4）

SPEC §3.4「組織の木を見て誰に言うかを決め、その担当に直接言う。相手は人なので先週の議論の続きとして話せる」。
**新しいプロトコルは足していない**: 話しかけると `messages` に `role = "user"` の行が 1 つ入り、そのノードの
run を 1 回起こすための**対話用タスク**（`kind = "execute"`、受け入れ条件なし、`assignee` = そのノード、
`title` = `"対話: <本文の先頭 40 字>"`）が `ready` で 1 件できる。返事はその run の `artifacts/result.json` の
`summary` で、ディスパッチャが `role = "node"` の行として（`run_id` 付きで）足す。

#### 3.54 `GET /org/{id}/messages?project=<ULID>&limit=<n>` → 200 `MessageList`

```json
{"items":[{"id":"01J…","node_id":"secretary","project_id":"01J…","role":"user",
           "text":"この案件をお願いします","task_id":"01J…","created_at":"…"},
          {"id":"01J…","node_id":"secretary","project_id":"01J…","role":"node",
           "text":"理解の確認です。…","run_id":"01J…","task_id":"01J…","created_at":"…"}]}
```

- `task_id` は**その 1 往復を起こした対話用タスク**（`role = "user"` の行にも `role = "node"` の行にも
  同じ id。古い行には無い）。`metadata`（`author` や実行した操作の記録）は有るときだけ出る。

- 並びは**古い順**（`created_at` 昇順、同値は `id` 昇順）。`limit`（既定 50、上限 500、0 は 400）を超えるときは
  **新しい方**を残す（直近のやり取りを読むため）。知らないクエリキーは 400。
- `project` を書けばその案件のスレッド、書かなければ**案件に紐づかない雑談**だけ（混ざらない）。
- 無いノードは 404 `org_node_not_found`、ULID でない `project` は 404 `project_not_found`
  （存在しない案件の ULID は空の一覧）。
- 読み取りなので管理系ではない（トークンを設定した celeris では他の読み取りと同じくトークンが要る）。
- GUI はここをポーリングするか、`GET /stream` のイベントを見て引き直す（返事は同期では返らない）。

#### 3.55 `POST /org/{id}/messages` → 202 `MessageAccepted`（**管理系**）

要求本文 `{"text":"先週の続きで、隣接分野も見てほしい","project_id":"01J…"}`（`project_id` は省略可）。
応答は `{"message_id":"01J…","task_id":"01J…"}`。

- **202**（同期で返事を待たない）。返事が入ったかは 3.54 で見る。
- 人格を持つノードに指示を出す経路なので**管理系**（`token_file` 未設定でも 401。`POST /org` と同じ規律）。
- 無いノードは 404 `org_node_not_found`。空白だけの `text`・存在しない `project_id` は 422 `validation`。
- run の道具立ては決定的に決まる: ノードの `genre` に関係なく**対話用分野**（設定の `[conversation] genre`、
  既定 `"secretary"`）→ その分野の `default_role` → 役割の `tier` / `adapter`（役割が無ければ `standard`）。
  予算は対話用の小さい既定（`max_turns = 10` / `max_wall_secs = 300` / `max_retries = 1`）で、役割の既定より優先する。
- run のプロンプトには、ノードの `brief`・そのノードの長期記憶（ADR-0033 D6）・**この案件のこのノードとの
  直近のやり取り（既定 20 件）**が前置きされる。
- run が `error` に終わったときの返事は `"返事できませんでした: <理由>"`。これを書くのは**タスクが `failed` に
  落ちたときだけ**で、途中のやり直し（retryable / requeue）では書かない（1 通の問いに返事は 1 行）。
  `question` は本文をそのまま返事にすることに加え、**`approvals` に 1 件を作る**（§3.6）。
- **同じノード・同じ案件の対話は直列**: 未終了の対話タスクがあれば、新しい対話タスクの
  `depends_on` にそれが入る。つまり 2 通続けて送ると、2 通目は 1 通目の返事が終わるまで `ready` にならない
  （GUI は `GET /tasks/{id}` の `depends_on` で待ち行列を見せられる）。CoS（`cos`）だけは**案件をまたいで**直列
  （継続セッションが全体で 1 本のため。ADR-0054 D1/D2）。
- 対話用タスクは**報告を作らない**（返事は `messages` で読むもので、報告の流れには出ない）。
- **秘書の最初の返事**: `POST /projects`（3.46。こちらも管理系）で案件を作ると、その直後に秘書ノード
  （`kind = "secretary"`）へ `request` を本文とした対話が 1 回自動で起きる（SPEC §7）。秘書がいない構成
  （組織を種蒔きしていない）では何も起きない。失敗しても案件の作成は成功のまま。

### 3.56〜3.60 認可（ADR-0033 D5）

SPEC §3.6「少しでも聞くべきだとエージェントが判断したら、あなたに指示を仰ぐ。あなたはそれに対して
『今回だけ』か『同じようなことは今後ずっと』のどちらかの認可を出す。永続の認可は文字で記録してエージェントに
注入する」。既存の `Question` 終端（`Status::Blocked` / `answers[]`。ADR-0010）に接続する: run が質問で終わると
`approvals` に 1 件できる（宛先は `task.assignee`、無ければ秘書）。**新しいプロトコルは足していない**:
人が答えると、既存の「質問に答える」経路（`POST /tasks/{id}/answer` と同じ `answers[]`）でタスクが再開する。

- **読み取り（3.56 / 3.58）は通常の認証**、**決める・作る・消す（3.57 / 3.59 / 3.60）は管理系**
  （`token_file` 未設定でも 401）。

#### 3.56 `GET /approvals?pending=&project=&node=` → 200 `ApprovalList`

- 古い順（`created_at` 昇順、同値は id 昇順。答える順に並ぶキュー）。`pending` は**三値**:
  `pending=true` で未決定だけ（`decision` 無し）、`pending=false` で**決定済みだけ**（`decision` あり。
  「決めたものの履歴」）、省略すると全件。
  `project` / `node` と AND で効く。
- `Approval`: `{id, project_id?, node_id, task_id?, question, decision?, answer?, created_at, decided_at?}`。
  `decision` は `once` / `standing` / `denied` / `withdrawn`（未決定は無い）。
- **`withdrawn`（ADR-0033 D5）**: 認可元のタスク（`task_id`）が終端
  （`done` / `failed` / `cancelled`）になったので、**celeris が自動で閉じた**（人の決定ではない）。
  人が中止した・子として連鎖で中止された・依存先の失敗で `dependency_failed` になった・run が失敗した・
  完了した、のどれでも、その終端への遷移と**同じトランザクション**で、そのタスクの未決の行がすべて
  `decision = "withdrawn"`、`answer = "task <status>: 認可元のタスクが終わったため、celeris が自動で取り下げました"`、
  `decided_at` = 遷移の時刻になり、タスクに `Event::ApprovalsWithdrawn {approval_ids, task_status,
  reason: "task_terminal"}`（`type = "approvals_withdrawn"`）が 1 件つく。遷移で取りこぼした行は、ディスパッチャの tick の照合が
  同じ形で閉じる（`reason: "reconcile"`）。
  閉じた行は `pending=true`・`DaemonSnapshot.approvals_pending`・受信箱の `questions[].approval_id`・
  通知から消え、`pending=false`（決めたものの履歴）に残る。部をまたぐ委譲の判定では `withdrawn` を
  「まだ決まっていない」と読む（`denied` のように「もう聞かない」にはしない）。
- **部をまたぐ委譲の認可**（SPEC §3.1）は `question` が
  **`"cross-department: <委譲元> -> <委譲先>: <理由>"`** の固定の形で来る（`node_id` = 委譲元、
  `task_id` = 委譲しようとした親タスク）。`once` ならそのタスクの次の run で委譲が通り、`standing` なら
  以後ずっと通る（このとき `standing_rules.rule` には答えの文ではなく
  **`"cross-department: <委譲元> -> <委譲先>"`** が入る）。`denied` なら子は作られず、ワーカーには
  `answers[]` の「認めない: …」が見える。GUI は接頭辞 `cross-department: ` で「連携の認可」として
  見せ分けられる。

#### 3.57 `POST /approvals/{id}/decide` → 200 `ApprovalDecideResult`（**管理系**）

要求本文 `{"decision":"once"|"standing"|"denied","answer":"…","scope":"node"|"all"}`（`scope` は省略可、既定
`node`。`standing` のときだけ意味を持つ）。

- `once` → 既存の「質問に答える」経路（`answers[]`）でそのタスクを再開する。
- `standing` → 同じことをして、さらに `standing_rules` に 1 行追加する（`scope = "node"` ならそのノード宛て、
  `"all"` なら全員）。
- `denied` → 答えを `"認めない: <answer>"` にして再開する（ワーカーが自分で判断できるように）。
- 応答は `{approval, standing_rule?, transition?, note?}`。`standing_rule` は `decision = "standing"` のときだけ、
  `transition`（`TransitionResult`。3.12 `POST /tasks/{id}/answer` と同じ形）は `approval.task_id` のタスクに
  答えて再開したときだけ載る。
- **認可元のタスクの状態で分かれる（ADR-0033 D5）**。どれも**書く前に**判定する（半端に書かない）:
  - `blocked`（段階の途中確認 `awaiting_human`・計画の承認待ち `awaiting_plan_approval` ではない）:
    上のとおり答えて再開する。
  - **終端（`done` / `failed` / `cancelled`）またはタスクが無い**: 答える相手がいないので、**決定だけ記録して
    200**（`once` / `standing` / `denied` のどれでも。`standing` なら規則も足す）。`transition` は載らず、
    `note`（例 `"task … is already cancelled; decision recorded without resuming the task"`、タスクが無ければ
    `"task … no longer exists; decision recorded only"`）が載る。
    取り下げ済み（`withdrawn`）の行に人が答え直すのもこれ。
  - それ以外（`ready` / `running` / `reviewing` / `draft`、途中確認・計画の承認待ちの `blocked`）:
    409 `invalid_transition`（`task_status` / `kind` / `trigger: "decide"` 付き）、**何も書かない**（行は未決のまま）。
  - `task_id` の無い行: 決定だけ記録して 200（`transition` も `note` も載らない）。
- `decision = "withdrawn"` は celeris だけが書く。人が送ると 422 `validation`。
- `answer` が空白だけは 422 `validation`。無い id・ULID でない id は 404 `approval_not_found`。
  `scope` が `"node"`/`"all"` 以外、`decision` が上の 4 値以外、知らない欄（`deny_unknown_fields`）は 400。

#### 3.58 `GET /standing-rules?node=` → 200 `StandingRuleList`

- `node` を書けば**全員向け（`node_id = null`）+ そのノード向け**、書かなければ**絞り込み無し（全ノード分。
  GUI の一覧・編集用）**。古い順。
- `StandingRule`: `{id, node_id?, rule, created_at}`。`node_id` が無いものは全員向け。

#### 3.59 `POST /standing-rules` → 201 `StandingRule`（**管理系**）

要求本文 `{"node_id":"coding-poc","rule":"…"}`（`node_id` は省略すると全員向け）。GUI から直接、質問を経ずに
永続の認可を足すためのもの。`rule` が空白だけは 422 `validation`。

#### 3.60 `DELETE /standing-rules/{id}` → 204（**管理系**）

無い id・ULID でない id は 404 `standing_rule_not_found`。

#### `GET /daemon` への追加（3.20）

`DaemonSnapshot.approvals_pending`（`u32`。古いスナップショットには無いので既定は 0）: 未決定の認可の件数。
`reports` と同じ理由で**API が応答を組むときに埋める**（ディスパッチャの送るスナップショットでは常に 0）。

### 3.61〜3.62 GUI 監査対応の API（ADR-0033 D4 / D6）

3.61 は撤去済みで 410（ADR-0079 D13。`POST /milestones/{id}/decide` も同じ撤去理由で §3.125.8 にまとめてある）。
3.62 は SPEC §3.2 の「記憶は案件をまたぐ」を人が確認するための読み取り専用の窓口（ADR-0033 D6）。

#### 3.61 `POST /projects/{id}/plan` → 410 `removed_by_adr_0079`（**管理系**）

撤去済み（ADR-0079 D13。§3.125.8）。案件は計画を持たない。**本文も id も読まずに** 410 を返す（管理系のまま:
トークンが無ければ先に 401）。`instead` は「`POST /tasks` に `project_id` を付けて root task を作る（段階は
`stages_hint` で名付ける）」。要求・応答の型（`ProjectPlanBody` / `ProjectPlanAccepted`）は
`api-v1.schema.json` の互換のためにだけ残る。

#### 3.62 `GET /org/{id}/memory?project=<id>` → 200 `{notes, project, notes_path, project_path}`（読み取り）

```json
{"notes":"- 2026-09-17: pegasus は pjsub で投げる\n",
 "project":"- 2026-09-17: Pluvio は非同期ランタイム基盤らしい\n",
 "notes_path":"/var/lib/celeris/memory/secretary/notes.md",
 "project_path":"/var/lib/celeris/memory/secretary/projects/01J….md"}
```

- `<memory_dir>/<node_id>/notes.md`（案件をまたぐ記憶）と `projects/<project_id>.md`（案件の引き出し）の
  **全文**（前置き用の 8,000 字カット。ADR-0033 D6 とは別で、上限は切らない）。無ければ空文字列。
  `project` を書かない・空文字列なら `project` / `project_path` は `null`（`project` は案件の存在を確かめない。
  ファイルが正）。
- `[memory]`（`config.toml`）が設定されていなければ 409 `memory_unavailable`（ノードの確認より先）。
  無いノードは 404 `org_node_not_found`。知らないクエリは 400。
- **書き込み API は無い**（記憶は run の後にワーカーが書く。ADR-0033 D6）。人が直したければ
  `notes_path` / `project_path` のファイルを直接編集する。この応答がパスを返すのはそのため。

### 3.63 `POST /tasks/{id}/retry` → 201 `RetryResult`

経緯は [ADR-0070](../../../agent-docs/adr/0070-task-failure-visibility-and-handoff-safe-runs.md) を参照。要求本文 `RetryBody` は省略可。
`accept` の既定は `true`。`workspace` を指定すると複製先の作業場所を差し替える。
`execution` は `"compound"` / `"atomic"` の明示指定で、対象外のタスクには 422 を返す。
指定しなければ元の `execution_hint` を継ぎ、元の gate 判定は継がずに再判定する（§3.125.6）。

- `failed` または `cancelled` のタスクを**複製して新しいタスクを作る**（`Failed`/`Cancelled` を非終端に
  戻す状態機械の遷移は**足していない**。DESIGN の状態機械を壊さないため）。それ以外の状態は 409
  `invalid_transition`（`trigger: "retry"`）。無いタスクは 404 `task_not_found`。
- 複製するもの: `title` / `objective` / `acceptance` / `inputs` / `worker_hint` / `budget` / `role` /
  `genre` / `project_id` / `milestone_id` / `assignee` / `parent_id` / `workspace`。`depends_on` は
  **元と同じ**。`attempts` は 0 から。新しいタスクは既定で `ready` から始まる。`accept: false`
  を本文に付けたときだけ `draft` にする（別の遷移は経由しない。`task_ops::add::create_support_task` と同じ「その場で
  `ready` を書く」流儀）。新しいタスクに `Event::Created` + `Event::Retried{from: <元の id>}` を記録する。
- **元のタスクに依存していた未終端のタスク**（`draft` / `ready` / `blocked`。対話タスクは
  `DependencyFailed` の対象外なので `draft`/`ready` のまま残っていることがある。P-78）と、**その依存の
  失敗で `cancelled` になっていたタスク**（最後の `Transitioned` の `reason` が `"dependency_failed"`
  のもの。人が直接 `cancel` したものは対象外）の `depends_on` を、元の id から新しい id に張り替える。
  後者は `cancelled` → `draft` に戻し（`Event::Transitioned{from: "cancelled", to: "draft",
  reason: "retried"}` を記録）、前者は状態を変えずに `depends_on` だけ書き換える。
- 応答は `201 {"task_id": "01J…", "rewired": ["01J…", …]}`（`Location: /api/v1/tasks/{task_id}`）。
  `rewired` は張り替えたタスクの id（順不同）。
- 管理系。`token_file` が無くてもトークン無しの操作は 401。
- `task_ops::actions(task)`（§5.4）は `failed` / `cancelled` のタスクに `Action::Retry`（`"retry"`）を足す。
  受信箱の `failed` 項目、`GET /tasks/{id}` の `failed`/`cancelled` 表示、案件の仕事の木の失敗ノードは、
  みな `actions` にこれが立つのでボタンの表示に迷わない。

### 3.64〜3.65 通知（Discord）（ADR-0037）

「人の判断が要るとき」だけ Discord の webhook に 1 通投げる仕組みの、設定の確認とテスト送信。
**判定と送信は celeris の tick が決定的に行う**（LLM は関与しない）。API は台帳（`notifications` 表）を
読むだけで、送信は celeris に委譲する。

知らせるのは「人の判断が要る」出来事だけ（ADR-0037 D1）: `milestone_ready` / `approval_pending` /
`question_blocked` / `bad_news` / `secretary_reply` / `cluster_login_needed`
（`cluster_login_needed` は ADR-0053 D3。クラスタの ssh master が落ち、鍵認証も失敗して
人の TOTP 入力が要る状態。`key` = クラスタ id。celeris が outage ごとに 1 回だけ台帳へ書くので、
同じ outage で 2 通目が来ることはない）/ `root_done_summary`（ADR 2026-10-15-root-done-cos-summary。
root task の done に 1 回、CoS のまとめか決定的な fallback の短文で、`key` = `<task_id>:<done 遷移の seq>`）。`result` / `progress` は**知らせない**（SPEC §3.5 の
数時間単位の流れは GUI の報告の仕事）。同じ `(kind, key)` は 1 回だけ送り、失敗したら次の tick で
再送する（最大 3 回。429 はここに数えない）。

通知条件の経緯は ADR-0037 を参照。現在の条件:

- `milestone_ready` は「動いているものが無く、人の手が要る」状態（ready/running/reviewing/blocked が
  0 件、done が 1 件以上）で鳴る。**全部が終端である必要はない** — Go 待ちの `draft` が残っていてもよい
  （むしろそここそが人の判断が要る瞬間）。`key` は `<途中目標 id>:<done の件数>` で、Go を出して
  また止まると done の件数が変わるので再び鳴る。
- `milestone_ready` / `approval_pending` / `question_blocked` / `bad_news` / `secretary_reply` のうち
  `milestone_ready` を除く 4 種は、**celeris の起動より前に作られた出来事は対象にしない**
  （backfill 禁止。GUI で既に見た昨日以前の履歴が起動直後に一斉送信されることはない）。
- 1 tick（`interval_secs`）に送るのは最大 1 通。`bad_news` が複数 pending なら 1 通に束ねる
  （台帳の行は個別に決着する）。

webhook の URL は**秘密**で、`[secrets]`（§3.36〜3.38 / ADR-0030）に id `discord-webhook`（既定。
`[notify] discord_webhook_secret` で変えられる）で登録する。**URL は応答にもログにも問題詳細にも出ない。**

#### 3.64 `GET /notify` → 200 `NotifyView`（読み取り）

```jsonc
{
  "configured": true,                 // その id の秘密が登録されていて、送れる状態か
  "secret_id": "discord-webhook",     // GUI はこの id で「API キー」画面への導線を出す
  "fingerprint": "3f9a1c02",          // 値の sha256 の先頭 8 桁（値は復元できない）。未登録なら省略
  "web_base_url": "http://192.168.1.103:7721",  // 文面に付けるリンクの根。未設定なら省略
  "recent": [                          // 直近 10 件（新しい順）
    {
      "kind": "milestone_ready",
      "key": "01J…:2",                // 途中目標 id / 認可 id / タスク id / 報告 id / 案件 id
                                       // （`milestone_ready` は `<途中目標 id>:<done の件数>`）
      "project_id": "01K…",           // milestone_ready はその途中目標の
                                       // 案件、secretary_reply はその案件自身、他の種は省略（null 相当）
      "created_at": "2026-09-18T12:00:00Z",
      "sent_at": "2026-09-18T12:00:01Z",   // まだなら省略
      "attempts": 1,
      "ok": true,                      // 省略 = まだ決着していない（次の tick で再送）、false = 諦めた
      "error": "http status 404"       // 失敗の理由（**URL・ホスト名は入らない**）。無ければ省略
    }
  ]
}
```

- 通常の認証だけ（`token_file` があればトークン必須）。本文に URL は**絶対に含まれない**。
- `configured` が false のとき、GUI は「未設定」と出し、`secret_id` を添えて API キー画面へ導く。
- 送らずに畳んだ行（秘密が無い間に起きた出来事）は `ok: false`、`attempts: 0`、
  `error: "discord webhook is not configured"` で並ぶ（ADR-0037 D2:「秘密が無い間の出来事は通知しない」）。
- `project_id` は GUI がリンクを作るためだけの補助情報で、判定は celeris がその通知を作った時点で
  分かっている案件 id をそのまま台帳に書いたもの（応答時に途中目標から逆引きしない）。

#### 3.65 `POST /notify/test` → 200 `NotifyTestResult`（**管理系: `token_file` 未設定でも 401**）

要求本文は無し（`{}` でよい）。定型のテスト文を 1 通だけ送る。台帳（`notifications`）には残さない。

```jsonc
{ "ok": true, "detail": "the test message was delivered" }
```

- `ok: false` でも 200（送り先が 404 を返した等）。`detail` は**種別だけ**の短い文で、URL・ホスト名は入らない。
- 409 `notify_unavailable`: 秘密が登録されていない（`[secrets]` 自体が無い場合も含む）、または celeris に
  委譲できない構成。`detail` には id（既定 `discord-webhook`）だけを書く。
- 401 `unauthorized`: トークン無し（`token_file` を設定していない構成でも 401）。

### 3.66〜3.67 リリース（自己改善のデプロイ）（ADR-0040 D6）

`scripts/selfdeploy/release.sh` が作った**不変のリリース**（`~/.local/celeris/releases/<sha12>/`）を一覧し、
検証済みのものへ**人が**昇格する。設計は `agent-docs/adr/0040-self-improvement-deploy.md`、運用は
`docs/ops/selfdeploy.md`。読む先は `[selfdeploy] releases_dir`（既定 `releases`。設定ファイルのディレクトリ基準）。

| | |
|---|---|
| 何を読むか | `<releases_dir>/<sha12>/{manifest.json, gate.json, verify.json, changes.json, promoted.json}`、`promote.lock`、`<releases_dir>` の**親**の `current` / `previous` の symlink、`daemon_instances`（ADR-0040 D4）、`[selfdeploy] repo` の git（`on_main` のためだけ。ADR-0041 D3） |
| 何を書くか | `POST .../promote` のときだけ `<release>/promote.lock` と `<release>/promote.log`。**DB も設定も本番プロセスも、`[selfdeploy] repo` の git リポジトリも触らない** |
| 誰が昇格するか | **人だけ**（ADR-0040 D5）。この API か shell から。celeris の中に自動で呼ぶ経路は無い |

`.build` / `.cargo-target` のような `.` で始まる名前と、組み立て途中の `<sha12>.partial` は一覧に出ない。
`manifest.json` / `gate.json` が壊れていても一覧は落ちず、その 1 件が `gate_ok: false` と `problem` を持つ。

#### 3.66 `GET /releases` → 200 `Releases`（読み取り。**管理系ではない**）

```jsonc
{
  "current": "9ca90bd4f1c2",          // <releases_dir>/../current が指す sha12。無ければ null
  "previous": "448ae0c33b19",         // 同 previous。rollback 先
  "running": {                        // いまこの要求に答えているプロセス自身（GET /health と同じ値）
    "release": "9ca90bd4f1c2",        // --release / CELERIS_RELEASE / "dev"
    "role": "active",                 // active | standby | draining | verify
    "instance_id": "01K…"
  },
  "instances": [                      // daemon_instances（ADR-0040 D4）。started_at 昇順
    { "instance_id": "01K…", "release": "9ca90bd4f1c2", "pid": 1234, "role": "draining",
      "started_at": "2026-09-19T09:00:00Z", "heartbeat_at": "2026-09-19T10:00:00Z",
      "handoff_requested_at": "2026-09-19T09:59:00Z", "drained_at": null }
  ],
  "items": [                          // built_at の新しい順（読めなかったものは最後）
    {
      "sha12": "abcdef123456",
      "ref": "self/01M2…",            // release.sh に渡した ref。読めなければ null
      "built_at": "2026-09-19T08:00:00Z",
      "schema_version": 11,
      "gate_ok": true,                // gate.json の ok（cargo test / clippy / build / pnpm … が全部 exit 0）
      "verify": { "ok": true, "live_ok": true, "at": "2026-09-19T08:30:00Z" },  // null = 未検証
      "promoted_at": null,            // promoted.json（昇格に成功したときだけ）。null = 一度も昇格していない
      "on_main": false,               // git merge-base --is-ancestor <sha> main。null = 分からない
      "changes": {                    // changes.json（ADR-0041 D4）。null = 古いリリース
        "base": "9ca90bd4f1c2",       // ビルド時の current の sha12（null = current が無かった）
        "stale": false,               // base != いまの current（＝この差分はもう「いま」の話ではない）
        "commit_count": 3,
        "file_count": 12,
        "sensitive": ["scripts/selfdeploy/verify.sh"],   // 安全に関わる変更。空なら普通のリリース
        "commits": [{ "sha": "…40 桁…", "subject": "phase 50: …" }]   // 新しい順、最大 50 件
      },
      "notes": null,                  // <release>/notes.json（そのリリースの説明。ReleaseNotes）。無い・壊れていれば null
      "promotion": null,              // current から昇格したら入るものの要約（ReleasePromotionPreview。§3.67a）。current 自身と notes の無いリリースは null
      "is_current": false,
      "is_previous": false,
      "promoting": false,             // promote.lock の pid がまだ生きている
      "promote_failed": null,         // promote_failed.json（直近の昇格の試みが失敗したときだけ）。§3.67 の後注
      "problem": null                 // manifest/gate が読めなかったときだけ一行（普段は省略）
    }
  ]
}
```

- 通常の認証だけ（`token_file` があればトークン必須。`GET /notify` と同じ扱い）。
- `[selfdeploy]` が無い構成、`releases_dir` がまだ無い（初回）ときも **200**（`items: []`）。
- GUI は `verify` で状態を出し分ける: `null` =「未検証」、`ok && live_ok` =「検証済み（ライブ引き継ぎ）」、
  `ok && !live_ok` =「検証済み（停止 → 起動）」、`!ok` =「検証に落ちた」。
- 引き継ぎの進行は `instances` で見える（旧が `draining`、新が `active`。ADR-0040 D4）。
  昇格の最中は `GET /releases` を数秒ごとに読み直せばよい（SSE には載らない）。

`promoted_at`・`on_main`・`changes` の仕様（経緯は ADR-0041）:

- **`promoted_at`**: `promote.sh` が昇格に成功したときに書く `<release>/promoted.json` の
  `{promoted_at, mode, from}` の `promoted_at`。まだ昇格していないリリースは `null`。
- **`on_main`**: その sha が `[selfdeploy] repo`（既定 `~/workspace/agent-platform`。`~` は celeris の
  `$HOME` で展開）の `main` の**祖先**か。`git -C <repo> merge-base --is-ancestor <sha> main` の
  終了コードそのままで、`0` → `true`、`1` → `false`、それ以外（リポジトリが無い・`main` が無い・
  git が無い・時間切れ・その sha を知らない）は **`null`**。**celeris はこのリポジトリを読むだけ**で、
  checkout も fetch も merge もしない（反映は人がやる。ADR-0041 D3）。
  GUI は `current` の行が `on_main: false` のときだけ「本番は main に未反映: `git merge --ff-only <sha12>`」と出す。
- **`changes`**: `release.sh` が**ビルド時に**書いた `<release>/changes.json` の要約。
  `sensitive` は `scripts/selfdeploy/lib.sh` の `SD_SENSITIVE_PATTERNS`（`scripts/selfdeploy/`、`deploy/`、
  `crates/celeris/src/instance.rs`、`crates/celeris/src/releases.rs`、`crates/task-api/src/releases.rs`、
  `crates/task-core/migrations/`、`CLAUDE.md`、`.claude/`、`config/`、`agent-docs/adr/0040-`、
  `agent-docs/adr/0041-`）に**前方一致**したファイル。**判定は `release.sh` の側で済んでいて、API も GUI も
  その結果を運ぶだけ**（パターンを 2 か所に置かない）。`changes.json` が無い古いリリースでは `null`。

#### 3.67 `POST /releases/{sha12}/promote` → 202 `ReleasePromoteAccepted`（**管理系: `token_file` 未設定でも 401**）

要求本文は無し（`{}` でよい）。`promote.sh <sha12>` を **detached**（`setsid`、stdin は `/dev/null`、
stdout/err は `<release>/promote.log`）で起こし、`promote.lock` に pid を書いてすぐ返す。
**昇格の完了は待たない。**

**どちらの `promote.sh` を起こすか**（ADR-0041 D4）:
**いま動いている版**のもの（`<releases_dir>/<current>/scripts/promote.sh`）を使う。昇格は「動いている
本番を止めて／引き継いで新しい版に替える」作業で、その手順を知っているべきなのはいまの本番だから。
実装者が `scripts/selfdeploy/` を壊したリリースを作っても、その壊れた昇格スクリプトは走らない
（新しい昇格スクリプトは、それ自身が一度昇格されてから次の昇格で使われる）。`current` に `scripts/` が
無い（古いリリース、または初回）ときだけ昇格先のものを使う。どちらを使ったかは `script_from`。

```jsonc
{ "sha12": "abcdef123456",
  "log": "/home/…/celeris/releases/abcdef123456/promote.log",   // 中身は API では出さない
  "started_at": "2026-09-19T10:00:00Z",
  "script_from": "current" }   // "current" | "target"
```

- 404 `release_not_found`: その sha12 のディレクトリが無い（sha12 の形＝16 進 7〜40 桁でないときも同じ）。
- 409 `release_not_promotable`: `verify.json` が無い／`ok` でない、既に `current`、既に昇格中
  （`promote.lock` の pid が生きている）、`current` にも昇格先にも `scripts/promote.sh` が無い
  （どちらも 古いリリース）、`[selfdeploy]` が無い。`detail` に理由の一行。
- 401 `unauthorized`: トークン無し（`token_file` を設定していない構成でも 401）。
- **この要求に答えた celeris 自身が、その昇格で `draining` になって最後には終わる**（ADR-0040 D4 の
  ライブ引き継ぎ）。202 を返した後に同じプロセスの API が閉じるのは正常。GUI は `GET /releases` を
  読み直して `running.release` が新しい sha12 になるのを待つ（同じポートを新旧が `SO_REUSEPORT` で
  共有するので接続は切れない）。
- `promote.sh` は `verify.json.ok` を自分でも確かめる（`--force` は無い）。この API の 409 はその前段の
  早い拒否で、二重の防壁になっている。
- **`promote.sh` が detached で始まった後に失敗しても、この 202 は変わらない**（celeris は「起こせた」
  ことしか知らない）。経緯は ADR-0041 を参照。`promote.sh` は失敗時に
  `<release>/promote_failed.json` に `{failed_at, error}`（`error` はログの末尾 20 行）を書くようになった。
  `GET /releases` の `items[].promote_failed` はこれを写す（§3.66）。次の昇格の試みが始まる
  （この API が呼ばれる）と、そのリリースの `promote_failed.json` は消える — 古い失敗が残り続けない。
  GUI は `promoting` が偽で `promote_failed` が非 `null` のときだけ赤いバナーを出す。

#### 3.67a `GET /releases/{sha12}/promotion-preview` → 200 `ReleasePromotionPreview`（読み取り）

ADR 2026-10-04-release-notes。`current` から `{sha12}` へ昇格したら**何が入るか**を、間にある全リリースの
`notes.json` を 1 つにまとめて返す（`GET /releases` の `items[].promotion` と同じ値）。クエリは受け付けない。
`releases_dir` に `{sha12}` が無い（`[selfdeploy]` が無い構成を含む）と 404 `release_not_found`。

```jsonc
{
  "from": "cccccccccccc",        // いまの current（無ければ null）
  "to": "bbbbbbbbbbbb",
  "complete": true,              // current まで notes で辿り切れた。false なら対象側の notes にある分だけ
  "problem": null,               // 辿れなかった理由（notes.json が無い・base が current に着かない 等）
  "releases": [{ "sha12": "bbbbbbbbbbbb", "built_at": "…", "task_count": 1 }],   // 新しい順、対象が先頭
  "tasks": [{ "task_id": "01J…", "title": "…", "summary": "…", "status": "done",
              "source": "delivery",                 // delivery | branch
              "commits": [{ "sha": "…", "subject": "…" }],
              "children": [{ "task_id": "01J…", "title": "…" }] }],   // 同じ task は 1 回
  "direct_commits": [{ "sha": "…", "subject": "…" }],   // task に属さない first-parent の commit
  "migrations": [{ "path": "crates/task-core/migrations/0099_x.sql", "status": "added", "commit": "…", "title": null }],
  "schema": { "from": 10, "to": 11, "changed": true },  // from = current、to = 対象の schema_version
  "mode": "stop-start",          // live（対象の verify.json の live_ok が真）| stop-start（偽）| null（未検証）
  "adrs": [{ "path": "agent-docs/adr/….md", "status": "added", "commit": "…", "title": "# の題" }],
  "config_examples": [{ "path": "config/celeris.example.toml", "status": "modified", "commit": "…",
                        "added_lines": ["key = 2"], "added_sections": ["[new]"], "needs_review": true }],
  "gate_skips": [{ "step": "e2e", "reason": "no display" }]   // 対象の gate で飛ばした段
}
```

- 決定的（git と JSON だけ。LLM は関与しない）。`notes.json` が壊れていても落ちず、そのリリースは
  notes 無しとして扱い `complete: false` + `problem` になる。
- `config_examples[].needs_review` が真なら、本番 config に足す設定がないか人が見る。
- `notes` 自体（`items[].notes`）の形は `ReleaseNotes`（`version`・`sha`・`sha12`・`base`・`first_parent`・
  `tasks`・`direct_commits`・`migrations`・`schema`・`adrs`・`config_example`・`gate_skips` ほか）。型は
  `docs/api/v1/api-v1.schema.json` の `$defs`。

#### 3.67b `GET /deliveries` → 200 `DeliveryList`（読み取り）

配送記録（`deliveries` 表）の task と commit の対応だけ。`release.sh` がリリースの説明で first-parent の
commit を task に結ぶのに使う。クエリは受け付けない。`items[]` は `task_id` 昇順。

```jsonc
{ "items": [{ "task_id": "01J…", "repo": "…", "branch": "celeris/01J…",
              "base": "…40 桁…",          // 配送時の取り込み先の先端。task の区間はここで終わる。無ければ null
              "head": "…40 桁…",          // 配送した branch の先端
              "reviewed_sha": null, "merge_candidate_sha": null,
              "state": "ready",           // DeliveryState の code
              "release": null }] }        // 配送が作った release の sha12
```

配送は task ごとに最新の 1 件だけが残る（同じ task の古い配送は上書きされる）。

### 3.68〜3.71 案件のリポジトリ（ADR-0043 D1。**変更系は管理系**）

案件は**リポジトリを複数持つ**（論文の `benchfs-paper` とコードの `benchfs`、git ではないデータの置き場）。
`is_primary` の 1 件が「主なリポジトリ」で、**`Project.workspace` はその `location` の写し**である
（GUI の後方互換。`PATCH /projects {workspace}` は primary を書き換える）。

#### 3.68 `GET /projects/{id}/repos` → 200 `RepoList`

- 読み取り（トークン不要）。並びは **primary が先頭**、あとは作った順
- 知らない案件は 404 `project_not_found`

#### 3.69 `POST /projects/{id}/repos` → 201 `ProjectRepo`

```json
{
  "name": "benchfs",
  "kind": "git",
  "location": {"kind": "local", "path": "~/workspace/rust/benchfs"},
  "default_branch": "main",
  "run": "auto",
  "is_primary": true,
  "auto_integrate": false
}
```

- `location` だけが必須。`name` を省略するとパスの末尾から slug を作る（`benchfs`）。
  `kind` を省略すると `<path>/.git` があれば `git`、無ければ `dir`（リモートは `git`）
- `location.kind = "local"` の `path` の `~` は celeris の `$HOME` で展開して保存する（ADR-0039 D5）。
  `remote` の `cluster` が `[[clusters]]` に無ければ 422 `validation`
- `name` は案件内で一意の slug（`[a-z0-9._-]`、1〜64 文字、先頭が `.` / `-` でないこと）。
  重複・不正な名前は 422。`<workspace_root>/<task_id>/repos/<name>/` というディレクトリ名になるため
- **案件の最初の 1 件は自動的に `is_primary = true`** になる（案件に主なリポジトリが無い状態を作らない）。
  `is_primary: true` を立てると、同じ案件の他の行の `is_primary` は落ちる
- `sync` は `location.kind = "remote"` のときだけ（`worktree`〈既定〉 / `rsync` / `none`）。
  **`sync: "none"` は 422**（ADR-0043 D7 のリモート (b) は未実装）
- `run` は `auto`（既定。`workspace.toml` の `[run] mode` に従う）/ `host` / `container`。
  `container` または `auto` で `[run] mode = "container"` なら container 実行を選ぶ。
- `auto_integrate`（boolean、既定 `false`）: このリポジトリだけに書く（`task.repos` のすべてが有効な）レビュー合格の
  root task を既定ブランチへ自動で取り込むか（ADR 2026-11-14-repo-auto-integrate D1）。**`kind = "git"` かつ
  `location.kind = "local"` の行だけ**が有効にできる。remote・`dir` の行で `true` は 422 `validation`
  （条件の正本は task-core の検証。何も書かない）。管理トークンが要り、CoS の `repo.create` は欄があれば 422（D6）。
  一覧・`GET /projects/{id}` の `repos[]` にも出る。

#### 3.70 `PATCH /repos/{id}` → 200 `ProjectRepo`

- 書いたものだけ変える（1 つも書かなければ 422）。`default_branch` / `sync` は `null` を明示すると消える
- `is_primary: true` でこの行が primary になる（`false` は何もしない。primary を空にはできない）
- `kind` を `dir` にすると `default_branch` は落ちる。`location` を `local` にすると `sync` は落ちる
- `auto_integrate: true/false`（§3.69）。省略なら変えない。変更を当てた後の行が remote か `dir` で `true` なら 422
  `validation`。`location` を remote に・`kind` を `dir` に変える要求で、既に有効な行も 422（黙って `false` に落とさない。
  同じ要求で `auto_integrate: false` を書くか、先に無効にする）。変えたら管理系のログに `op = "repo_update"` と書いた欄の名前
  （`fields`）を残す。CoS の `repo.update` は `auto_integrate` を書けない（欄があれば 422、拒否の理由が操作の記録に残る）
- 知らない id は 404 `repo_not_found`

#### 3.71 `DELETE /repos/{id}` → 204

- **未終端（`done` / `failed` / `cancelled` 以外）のタスクがそのリポジトリを使っていたら 409 `repo_in_use`**
- primary を消したら、残りのうち一番古いものが primary になる

### 3.72〜3.73 タスクの作業ツリーの閲覧（ADR-0043 D6。読み取り）

タスクの作業場所は `<workspace_root>/<task_id>/repos/<name>/`（git は worktree、`dir` は実体への
シンボリックリンク）。`<workspace_root>/<task_id>/worktree.json` がその目印で、この 2 つの
エンドポイントはそれだけを見る（git は起こさない）。

#### 3.72 `GET /tasks/{id}/tree?repo=&path=` → 200 `TreeView`

- `repo` を省略すると**先頭のリポジトリ**（= ワーカーのカレントディレクトリ）。そのタスクに無い名前は 404
- `path` はそのリポジトリの作業ツリーからの**相対パス**（省略・空は根）。
  `..` を含むもの・絶対パスは **403 `path_forbidden`**。解決した実体が作業ツリーの外に出るもの
  （シンボリックリンクでの脱出）も 403
- 作業ツリーを持たないタスク（`worktree.json` が無い）は 404 `file_not_found`
- `entries` はディレクトリが先、あとは名前順（決定的）。`kind` は `dir` / `file` / `other`

```json
{
  "repo": "benchfs",
  "path": "src",
  "repos": [
    {"name": "benchfs", "kind": "git", "dir": "/home/u/.local/celeris/workspaces/01J.../repos/benchfs",
     "branch": "celeris/01J...", "base": "9602b596826c..."},
    {"name": "data", "kind": "dir", "dir": "/home/u/.local/celeris/workspaces/01J.../repos/data"}
  ],
  "entries": [
    {"name": "bin", "path": "src/bin", "kind": "dir"},
    {"name": "lib.rs", "path": "src/lib.rs", "kind": "file", "size": 1234}
  ]
}
```

#### 3.73 `GET /tasks/{id}/tree/file?repo=&path=` → 200 `TreeFileView`

- `path` は必須（省略は 400 `bad_request`）。境界の規則は 3.72 と同じ
- ディレクトリを指したら 403 `path_forbidden`
- **テキストで 512 KiB 以下のときだけ `text` を返す**。超えたら `too_large: true`（`text` なし）、
  バイナリ（NUL を含む・UTF-8 でない）は `binary: true`（`text` なし）。どちらも `size` は返す

---

### 3.74〜3.78 タスク管理: 編集・コメント・再開・タイムライン（ADR-0044 B1）

`POST /tasks` と `PATCH /tasks/{id}` は次の項目も受け付ける（経緯は [ADR-0046](../../../agent-docs/adr/0046-organization-as-agent-profiles.md)）。

| 項目 | 型 | 意味 |
|---|---|---|
| `skills` | `string[]` | そのタスクに**必要な能力タグ**（小文字 `[a-z0-9._-]`、最大 12 個）。`assignee` が無いタスクの担当は、これとノードの実効 `skills` の重なりで決まる（ADR-0046 D5） |
| `mode` | `"prototype"` / `"production"` / `"research"` | 進め方。既定 `production`。前置きの規則とレビューの厳しさが変わる（ADR-0046 D4） |
| `harness` | `string`（`PATCH` は `null` で外せる） | 実行契約の id。**`Task.genre` 列がそのまま harness id**（応答の `Task` では従来どおり `genre` として出る） |

- `skills` の綴り違反・件数超過は 422 `validation`。`mode` / `harness` の知らない綴りは本文の解析で落ちて
  400 `bad_request`（`harness` は「設定に無い id」なら 422 `validation`）。
- `assignee` と `harness` の組み合わせが合わない（その担当が `harnesses.allowed` にその harness を持たない）
  ときは 422 `validation`（作成時も編集時も）。**profile を 1 つも書いていないノードは従来どおり通る**。
- `EditResult.fields` には `"skills"` / `"mode"` / `"harness"` が入りうる。

人がタスクに手を入れるための 5 本。**`PATCH /tasks/{id}` と `POST /tasks/{id}/comments`、
`POST /tasks/{id}/reopen` は管理系**（`token_file` 未設定でも 401）。読み取り 2 本は通常の認証だけ。

#### 3.74 `PATCH /tasks/{id}` → 200 `{task, fields}`（**管理系**）

要求本文は `task_ops::edit::TaskEdit`。**書いた項目だけ**が変わる。`null` を書ける項目
（`assignee` / `role` / `adapter` / `milestone_id` / `harness`）は `null` で消す、省略で据え置き。
`workspace` は `WorkspaceSpec`、`project_id` は案件を持たない未実行の draft/ready または lease の無い blocked task への案件付与（子も含む）、
`pause_after` は次の計画採用時に解決する停止点の指定。これらも省略時は据え置く。

案件の後付けは `{"project_id":"<案件 ID>","repos":["code"]}`。既存案件の変更・削除は 422。
子は親が案件を持たないか同じ案件の場合だけ受け付ける。repos 省略時は同じ案件の親の repos、次に案件 primary。
blocked は解除せず、回答・再開後の run でリポジトリが配置される。既存の子への一括伝播はしない。


```json
{"title":"…","objective":"…","acceptance":[{"type":"human","text":"…"}],
 "priority":"P1","labels":["infra"],"category":"ops","repos":["benchfs","benchfs-paper"],
 "assignee":"infra-section","role":"implementer","tier":"frontier","adapter":null,
 "milestone_id":"01J…","depends_on":["01J…"],
 "max_turns":30,"max_wall_secs":1800,"max_retries":2,
 "expected_status":"ready"}
```

- 応答の `fields` は**実際に変わった項目の名前**。何も変わらなければ空配列で、イベントも積まない。
- 変わったときは `Event::Edited{fields, by: "human"}` を**同じトランザクション**で積む
  （`replay` はこのイベントを無視する。状態機械は通らない）。
- **終端（`done` / `failed` / `cancelled`）は原則 409 `invalid_transition`**。
  例外として `failed` の `workspace` だけの変更は受け付ける。`workspace` は
  `running` / `reviewing` / `done` / `cancelled` では変更できない。
  やり直すなら `POST /tasks/{id}/retry`、同じ worktree で続けるなら `POST /tasks/{id}/reopen`。
- **`running` / `reviewing` は受け付けるが、走っている run は止めない**（次の run から効く）。
  止めたければ `POST /tasks/{id}/comments`（D2 の割り込み）か `POST /tasks/{id}/cancel`。
- `expected_status` が現在と違えば 409 `conflict`（`expected` / `actual` 付き）。
- 422 `validation`: 1 つも項目を書いていない、空白だけの `title` / `objective`、空の `acceptance`、
  ラベルの規則違反（`[a-z0-9-]` でない・9 個以上）、知らない `assignee`、案件違い・案件なしの
  `milestone_id`、存在しない・`failed`/`cancelled` の `depends_on`、自分自身への依存、
  **依存の循環**（`depends_on would create a cycle: …`。作成時は新しい id が誰の `depends_on` にも
  入っていないので起きないが、編集では起こせる。循環した 2 件は `ready_tasks` が永久に返さない）、
  **`genre` の `roles` に無い `role`**（作成時と同じ規則。`genre` はこの API では変えられない）。
- **`tier` / `adapter` / 予算は再解決しない**。ADR-0033 D2 の解決順（タスク > 役割 > 担当 > 分野）は
  **作成時に 1 回**効いて `worker_hint` と `budget` に焼き付く。`assignee` や `role` を変えても
  それらは動かないので、変えたければ同じ本文に `tier` / `adapter` / `max_turns` …も書くこと
  （GUI の編集フォームは tier を担当の隣に並べている）。
- **`status` / `attempts` / リースは原則触らない**。ただし経路が無く `blocked` のタスクに
  `workspace` または `assignee` を設定し、実行可能になったときは `ready` に戻す。
  ストアは状態を、編集を書き戻すトランザクションの
  中で読み直した値で書く（編集フォームを開いている間にディスパッチャが run を始めていても、
  その run を壊さない）。応答の `task` はその読み直した状態を持つ。
- 知らないキーは 400 `bad_request`（`deny_unknown_fields`）。
- **`repos`（ADR-0043 D2）**: この案件のリポジトリを**名前で**差し替える
  （`project_repos.name`。§3.68）。解決の規則は `POST /tasks` と同じで、**そのタスクの案件の中**から引く
  （継承〈親 → primary〉は作成時だけの規則なので、`[]` を書けば「リポジトリを使わない」になる）。
  知らない名前・リモートと他のリポジトリの混在・案件に属さないタスクの空でない `repos` は 422 `validation`。
  **走っている run には効かない**（次の run の worktree から。`PATCH` は run を止めない）。

#### 3.75 `GET /tasks/{id}/comments` → 200 `CommentList`

`{"items":[{"id":"01J…","task_id":"01J…","author_kind":"human","author":null,
  "body":"…","run_id":null,"created_at":"2026-09-19T…Z"}]}` — **古い順**（`created_at`、同時刻は `id`）。
`author_kind` は `human`（人）/ `node`（組織の「人」。`author` にノード id）/ `system`（celeris）。
知らないタスクは 404 `task_not_found`。

#### 3.76 `POST /tasks/{id}/comments` → 201 `CommentResult`（**管理系**）

本文は `{"body":"…"}`（空白だけは 422、20,000 文字超は 422）。応答:

```json
{"comment":{…TaskComment…},"effect":"interrupted",
 "transition":{"id":"…","from":"running","to":"ready","reason":"comment","cascaded":[]},
 "can_reopen":false}
```

**人のコメントの効き方（ADR-0044 D2 の表。決定的）**:

| タスクの状態 | `effect` | 何が起きる |
|---|---|---|
| `running` / `reviewing` | `interrupted` | 新しいトリガ `Interrupt` で `ready` に戻す（**attempts 据え置き**、`Transitioned{reason:"comment"}`）。`WorkerFinished{outcome:"interrupted: comment"}` を同じトランザクションで積む。走っていた run はディスパッチャが次の tick で止める（`cancel` と同じ `abort_stale_runs` の経路）。**報告（ADR-0034）は作らない**。次の run の前置きの先頭に「**人からの割り込み**: …」として載る |
| `blocked` | `answered` | `POST /tasks/{id}/answer` と同じ（`Event::Answered`、`Trigger::Answer`、未決の `approvals` も決まる） |
| `ready` / `draft` | `stored` | 記録するだけ（次の run の前置きの「コメント」節に載る。`draft` は Go 待ちのまま） |
| `done` / `failed` / `cancelled` | `terminal` | 記録するだけ。`can_reopen` が真なら GUI は「再開」を出せる（`cancelled` は worktree が無いので偽） |

- ワーカーのコメントはこの API では作れない（ワーカー・プロトコルの `{"type":"comment"}` 行が
  `author_kind = node` で入る。`docs/protocol/worker-protocol.md` §4.7）。ワーカーのコメントは
  **人を起こさない**（状態も変えない）。対話 run とレビュー run にはコメントを書かせない。
- ADR-0044 D8: `interrupted` は `bad_news` にも `error_cooldown` にも数えない
  （`RunOutcomeKind::Interrupted`。§5.2）。
- `WorkerFinished{outcome:"interrupted: comment"}` は、**いま走っているワーカー run**
  （= リースの `worker_run_id`）にだけ付く。`reviewing` の割り込みでは付かない（直近のワーカー run は
  既に `done: …` で終わっており、そこに重ねるとその run の記録を壊すため）。遷移
  （`Transitioned{reason:"comment"}`）はどちらでも残る。
- `blocked` のタスクへのコメントは `POST /tasks/{id}/answer` と同じ状態変化を起こす。
  コメント・回答・中止・retry・タスク作成はいずれも管理系で、トークン未設定でも 401 を返す。

#### 3.77 `POST /tasks/{id}/reopen` → 200 `TransitionResult`（**管理系**）

本文は `{"expected_status":"done"}`（任意）。新しいトリガ `Reopen` で **`done` / `failed` → `ready`**、
**attempts は 0 に戻す**（`reason: "reopen"`）。worktree とブランチはそのままなので、続きから直せる。

- `cancelled` は**再開しない**（worktree もブランチも消してある。ADR-0044 D6）→ 409 `invalid_transition`。
  やり直すなら `POST /tasks/{id}/retry`（複製）。
- 非終端も 409 `invalid_transition`。`expected_status` 不一致は 409 `conflict`。

#### 3.78 `GET /tasks/{id}/timeline` → 200 `Timeline`

そのタスクに起きたことを **`at` の昇順で 1 本**にまとめる（同時刻は元の順を保つ安定ソート）。

```json
{"task_id":"01J…","items":[
  {"kind":"event","at":"…","seq":0,"event":{…Event…}},
  {"kind":"comment","at":"…","comment":{…TaskComment…}},
  {"kind":"approval","at":"…","approval":{…Approval…}},
  {"kind":"report","at":"…","report":{…Report…}},
  {"kind":"delegation","at":"…","run_id":"…","tasks":[{…TaskRef…}]},
  {"kind":"release","at":"…","sha12":"abcdef012345","commits":["…"]},
  {"kind":"integration","at":"…","action":"pr","detail":"gui: merged — PR #42 https://…"}]}
```

- `event`: `events` の 1 行（遷移・run・質問・回答・**編集**・**割り込み**）。ただし `Delegated` だけは
  `delegation` に畳む（同じことを 2 回出さない）。
- `approval`: そのタスクの認可（`at` は決まっていれば `decided_at`、まだなら `created_at`）。
- `report`: そのタスクが元になった報告（ADR-0034）。
- `delegation`: `Event::Delegated` の run と、作られた子の `TaskRef`。
- `release`: **そのタスクのブランチのコミット**（`worktree.json` の `branch` と `base` から
  `rev-list <base>..<branch>` で引く）が `~/.local/celeris/releases/*/changes.json` の `commits` に含まれる
  リリース。`worktree.json` が無い・**`base` が空**・git が動かない・`[selfdeploy]` が無いときは
  **何も出さない**（タイムラインは落ちない）。`base` が無いまま `rev-list <branch>` を引くと
  `main` の歴史まで「このタスクの変更」として並ぶので、そこは出さない側に倒す。
- `items[].event` は**新しい方から 2,000 件**まで（それより古いイベントは `GET /tasks/{id}/events`
  でページングして見る）。クエリパラメータは受け付けない。
- 並びは `at` を**時刻として**比べる（RFC 3339 の小数秒があるので、文字列比較では順が狂う）。
- `integration`（ADR-0043 D5 / A2 の取り込み: merge / PR / discard）は `task_integrations`（§3.79〜3.83）から
  出る。`action` は `merge` / `pr` / `discard`、`detail` は
  `<リポジトリ>: <行方>` + PR の番号と URL + 理由の一行。`at` は**人が押した時刻**（記録の `created_at`。
  PR の同期では動かない）。GUI は知らない `kind` を無視できるようにしておくこと。
- `doc`（ADR-0044 D7 の逆リンク）は **front matter の `tasks:` にこのタスクを持つページ**
  （`{"kind":"doc","at":"…","project_id":"01J…","path":"docs/research/fs.md","title":"調べたこと"}`）。
  案件の文書の根を `git grep -l "<タスク id>"` で絞ってから front matter を確かめるので、本文に id が
  出ただけのページは載らない。`at` はそのページの**最後のコミットの時刻**（読めなければ空）。
  文書の根が無い案件・git が動かないときは**何も出さない**（タイムラインは落ちない）。
- `knowledge`（ADR-0047 D4/D5）は、そのタスクの終端から起きた知識整理 run（`knowledge_runs`）を
  1 件（`state` は `scheduled` / `applied` / `failed`。`applied` のときだけ `ingested` / `inbox` / `discarded`）。
  `via` は ADR-0052 D2 による: `"langmem"` なら route が選んだ source・model で LangMem が抽出した
  （ADR 2026-12-10-knowledge-extraction-source-routing）、`"fallback:<adapter>"` なら接続先の proxy に届かず
  tier `cheap` の汎用ハーネスで抽出した（GUI は後者に「cheap のハーネスで抽出」を出す）。
  run が 1 度も始まっていなければ `via` は付かない。
- 知らないタスクは 404 `task_not_found`。

---

### 3.79〜3.83 変更の取り込み（ADR-0043 D5。**変更系は管理系**）

タスクは `celeris/<task_id>` ブランチに変更を積む（ADR-0043 D2）。それを**人が**見て、`main` に
取り込むか、PR にするか、捨てる。**押せるのは人だけ**（SPEC §3.6）。ワーカープロトコル
（`docs/protocol/worker-protocol.md`）にはこの経路が無いので、組織の「人」が `main` を動かす道は無い。

見る先は §3.72 と同じ目印（`<workspace_root>/<task_id>/worktree.json`）で、`kind = "git"` の
リポジトリだけが対象（`dir` は出ない）。目印が無いタスクは 404 `file_not_found`。

celeris はここで **`git` と `gh` だけ**を、待ち時間の上限付きで起こす（読み取り 30 秒、書き込み 300 秒、
`gh pr view` 10 秒、`gh pr create` / `gh pr merge` 120 秒）。LLM もワーカーも起こさない。

#### 3.79 `GET /tasks/{id}/changes` → 200 `ChangesView`

- リポジトリごとに `base`（`merge-base(default_branch, head)`）/ `head` / `ahead`（`base..head` の
  コミット数）/ `files` / `stat` / `dirty` / `missing` / `origin` / `integration` を返す
- `files` は **base から「いまの作業ツリー」まで**（コミット済み + 未コミット + 追跡外）。
  `dirty` は `git status --porcelain` が空でないこと、`ahead` はコミットの数なので、
  **コミットが 1 つも無いタスクは `ahead = 0`**（GUI は「変更なし」）
- worktree が消えていてもブランチが残っていれば、元のリポジトリで `base..<branch>` を見る
  （そのとき `dirty` は常に `false`）。**どちらも無ければ `missing: true`、`ahead: 0`、`files: []`**
- `default_branch` は `project_repos.default_branch`、無ければ検出（`origin/HEAD` → `main` → `master`）
- **PR の同期はここでだけ行う**（ADR-0043 D5「常時同期はしない」）。`integration.state` が `open` で
  `pr_number` があれば `gh pr view <n> --json state,mergedAt,mergeable,reviewDecision,url` を 10 秒で呼び、
  `OPEN` / `MERGED` / `CLOSED` を `open` / `merged` / `closed` に写す。`merged` になったら**その場で
  worktree とローカルのブランチを片付ける**。`gh` が失敗したときは記録を**触らない**（`failed` にしない）
- `gh`（真偽）は `gh auth status` の結果（**プロセス内で 60 秒だけ覚える**）。`merge_method` は `[github] merge_method`

```json
{
  "task_id": "01J...",
  "gh": true,
  "merge_method": "merge",
  "repos": [
    {"repo": "benchfs", "branch": "celeris/01J...", "default_branch": "main",
     "base": "9602b596826c...", "head": "1f2e3d4c5b6a...", "ahead": 3,
     "files": [{"path": "src/lib.rs", "status": "M", "additions": 12, "deletions": 3},
               {"path": "notes.md", "status": "?", "additions": 8, "deletions": 0}],
     "stat": {"files": 2, "additions": 20, "deletions": 3},
     "dirty": true, "missing": false, "origin": true,
     "integration": {"id": "01J...", "task_id": "01J...", "repo": "benchfs", "method": "pr",
                     "state": "open", "pr_number": 42, "pr_url": "https://github.com/o/r/pull/42",
                     "created_at": "2026-09-19T10:00:00Z", "updated_at": "2026-09-19T10:00:00Z"}}
  ]
}
```

#### 3.80 `GET /tasks/{id}/changes/{repo}/diff?path=` → 200 `ChangeDiffView`

- `path` は必須（省略は 400 `bad_request`）。`..` と絶対パスは 403 `path_forbidden`
- そのタスクに無い `repo` は 404 `file_not_found`
- **200 KiB で切る**（切ったら `truncated: true`）。差分が無ければ `diff` は空文字列
- 追跡外のファイルは `git diff --no-index -- /dev/null <path>` の出力（「全部追加」の形）
- 既定 branch を解決できないときは 409 `default_branch_unresolvable`（`detail` は `"<repo>: <理由>"`）。`base` の計算に既定 branch を使うため

#### 3.81 `POST /tasks/{id}/changes/{repo}/integrate` → 200 `IntegrateResult`（**管理系**）

要求本文 `IntegrateBody`: `{"method": "merge" | "pr" | "discard", "note"?: string, "confirm"?: bool}`。

- **`merge`**: 一時 worktree（`<workspace_root>/.integrate/<ulid>`）でブランチを `default_branch` に
  `rebase` し、成功したら `default_branch` を進める。`origin` へ push は**しない**
  - 人のチェックアウトが `default_branch` を出していて `git status --porcelain` が空でなければ
    **409 `default_branch_busy`**（`detail` は `"<default_branch> が編集中"`）。**記録も残さない**
  - 出していて綺麗なら `git -C <local.path> merge --ff-only <sha>`（人の作業ツリーも進む）
  - 別のブランチ（または detached）なら `git -C <local.path> update-ref refs/heads/<default_branch> <new> <old>`
    （**人の作業ツリーには触らない**）
  - 成功したら worktree を消してブランチを `git branch -D` し、`state = "done"`（`merged_at` も入る）
  - `rebase` が衝突したら `rebase --abort` して worktree もブランチも残し、`state = "conflict"` を記録して
    **「衝突の解消: <題名>」タスクを自動で作る**（応答の `child_task_id`。下の注記）
- **`pr`**: `origin` リモートが無い、または `gh` が使えない（PATH に無い・認証されていない）ときは
  **409 `pr_unavailable`**。そうでなければ `git push -u origin <branch>` →
  `gh pr create --base <default_branch> --head <branch> --title <タスクの題名> --body <生成>` →
  `state = "open"`（`pr_number` / `pr_url`）。本文は**決定的**（目的 / 受け入れ条件 / 最新の報告の要約 /
  `Celeris task <id>` と `[notify] web_base_url` があればそのリンク）。LLM は使わない
- **`discard`**: `{"confirm": true}` が要る（無ければ 422 `validation`、`errors[0].field = "confirm"`）。
  worktree を消してブランチを `git branch -D` し、`state = "done"`
- 既定 branch を解決できない（`merge` と `pr`。`discard` は解決しない）ときは **409 `default_branch_unresolvable`**
  （`detail` は `"<repo>: <理由>"`）。git にも記録にも触らない
- `git` / `gh` が失敗したときは **200** を返し、記録が `state = "failed"` と `detail`（理由の一行）を持つ
  （GUI はそれをそのまま出す）。409 になるのは `default_branch_busy`・`pr_unavailable`・`default_branch_unresolvable` だけ
- `note` は記録の `detail` の先頭に入る（PR の本文には入れない）

**衝突の解消タスク**（ADR-0043 D5）: 親 = 元のタスク、担当（`assignee` / `role` / `genre` / `tier` / 予算）は
親と同じ、`status = "ready"`、前置きに衝突したファイルの一覧。受け入れ条件は `Check::Command` 3 本
（作業ツリーが clean / rebase が進行中でない / `default_branch` が `HEAD` の祖先）。
**親のブランチの上で**働かせるため、`workspace` は**親の worktree のパス + `mode = "shared"`** で
`repos` は空（ADR-0043 D5）。終わったら人がもう一度 `merge` を押す。

#### 3.82 `POST /tasks/{id}/changes/{repo}/pr/merge` → 200 `IntegrateResult`（**管理系**）

- 本文は空の JSON（`{}`）でよい
- そのリポジトリの最新の記録が `method = "pr"` かつ `state = "open"` でなければ **409 `pr_unavailable`**
- `gh pr merge <n> --<[github] merge_method> --delete-branch` → そのまま `gh pr view` で同期する。
  `merged` になったら worktree とローカルのブランチを片付ける
- `gh` が失敗したら 200 で `state = "failed"` と `detail`

#### 3.83 `GET /projects/{id}/integrations` → 200 `ProjectIntegrations`

- その案件のタスクの取り込みを、**タスク × リポジトリごとに最新の 1 件**だけ、新しい順に最大 200 件
- `state = "open"` のものは `gh pr view` で同期する（**1 回の呼び出しで 20 件まで**）
- 無い案件は 404 `project_not_found`

```json
{"items": [{"integration": {"id": "01J...", "task_id": "01J...", "repo": "benchfs", "method": "pr",
                            "state": "open", "pr_number": 42, "pr_url": "https://github.com/o/r/pull/42",
                            "created_at": "2026-09-19T10:00:00Z", "updated_at": "2026-09-19T10:05:00Z"},
            "task_title": "ワークスペース A2", "task_status": "done"}]}
```

---

### 3.84〜3.91 案件の中止・一時停止・アーカイブと旧途中目標 API

経緯は [ADR-0044](../../../agent-docs/adr/0044-task-management.md) と
[ADR-0079](../../../agent-docs/adr/0079-recursive-task-decomposition.md) を参照。
全 route が管理系で、トークンが無ければ 401。本文は空または `{}`、クエリは受け付けない。

#### 3.84〜3.88 案件の操作

| # | route | 成功時の応答 | 要点 |
|---|---|---|---|
| 3.84 | `POST /projects/{id}/cancel` | 200 `ProjectLifecycle` | 非終端のタスクを同期的に中止し、案件を `cancelled` にする |
| 3.85 | `POST /projects/{id}/pause` | 200 `ProjectLifecycle` | 案件を `paused` にし、新たな dispatch を止める |
| 3.86 | `POST /projects/{id}/resume` | 200 `ProjectLifecycle` | `paused_from` の状態に戻す |
| 3.87 | `POST /projects/{id}/archive` | 200 `ProjectLifecycle` | 終端の案件を一覧から隠す。再送は冪等 |
| 3.88 | `POST /projects/{id}/unarchive` | 200 `ProjectLifecycle` | アーカイブを解除する。再送は冪等 |

`ProjectLifecycle` は `project`、`cancelled_tasks[]`、`cancelled_milestones[]` を返す。
後二者は中止時だけ埋まる。未知の案件は 404 `project_not_found`、状態に合わない操作は
409 `invalid_transition`。`pause` は実行中の run を中断しない。

#### 3.89〜3.91 途中目標の旧 route

| # | route | 応答 |
|---|---|---|
| 3.89 | `POST /milestones/{id}/cancel` | 410 `Problem` |
| 3.90 | `POST /milestones/{id}/pause` | 410 `Problem` |
| 3.91 | `POST /milestones/{id}/resume` | 410 `Problem` |

3 本とも `removed_by_adr_0079` を返す。本文と id は読まない。代わりに task の subtree には
`POST /tasks/{id}/cancel`・`POST /tasks/{id}/pause`・`POST /tasks/{id}/resume`、
案件には上の 3.84〜3.86 を使う（§3.125.8〜9）。`MilestoneLifecycle` は互換用の型だけ残る。

---

### 3.92〜3.97 文書（ADR-0044 D7。**変更系は管理系**）

**正本は git のファイル**（DB には何も持たない）。案件の文書の根は

1. その案件の **primary リポジトリ**（`project_repos.is_primary`。ADR-0043 D1）が `kind = "git"` で
   **手元（`location.kind = "local"`）**にあれば、その `.config/celeris/workspace.toml` の
   `[outputs] docs`（既定 `docs`）
2. primary が `dir`、または案件にリポジトリが無ければ **`POST /projects/{id}/docs/init`（§3.94）で
   `~/workspace/<案件 slug>/` に作る**（`git init -b main` + `docs/README.md` の最初のコミット）。
   作ったら primary の `git` リポジトリとして登録する

見えるのは **`<docs>/**/*.md` の default_branch の中身**（人の作業ツリーの未コミットの変更は出ない）。
`path` は**リポジトリ相対**（`docs/research/xxx.md`）で、文書の根で始まっていなければ根の下だと解釈する
（`?path=research/xxx.md` も同じページ）。`..`・絶対パスは **403 `path_forbidden`**、`.md` で終わらない
パスは **422 `validation`**。文書の根がまだ無い案件の**読み取り**は **409 `docs_unavailable`**
（読み取りは何も作らない。作るのは管理系の §3.94 / §3.95 / §3.97 だけ）。

celeris はここで **`git` だけ**を、待ち時間の上限付きで起こす（読み取り 30 秒、書き込み 300 秒。§3.79 と同じ
枠組み）。LLM もワーカーも起こさない。人の編集は**一時 worktree でコミットして default_branch を
fast-forward** する（ADR-0043 D5 の `merge` と同じやり方）。author / committer は
`Celeris (human) <celeris@local>`。

組織の「人」（ワーカー）にはこの経路を**出していない**。ワーカーは自分の worktree のブランチに
`docs/` を書き、人が「変更」タブ（§3.81）で取り込む。

#### 3.92 `GET /projects/{id}/docs` → 200 `DocsTree`

- `root`（文書の根）・`repo`（リポジトリの名前）・`default_branch` と、ページの一覧（パスの昇順、最大 500。
  超えたら `truncated: true`）
- 1 件ごとに `path` / `title`（front matter の `title` → 1 行目の `# ` → ファイル名）/ `updated_at` /
  `last_commit`（`sha` / `at` / `author` / `subject`）
- `?q=` があれば **`git grep -i -l -F`**（大文字小文字を区別しない固定文字列。正規表現ではない）で絞る
- 無い案件は 404 `project_not_found`、文書の根が無ければ 409 `docs_unavailable`

```json
{"project_id": "01J...", "repo": "benchfs", "root": "docs", "default_branch": "main", "truncated": false,
 "items": [{"path": "docs/research/fs.md", "title": "調べたこと", "updated_at": "2026-09-19T11:00:00Z",
            "last_commit": {"sha": "…", "at": "2026-09-19T11:00:00Z", "author": "Celeris (human)",
                            "subject": "docs: docs/research/fs.md"}}]}
```

#### 3.93 `GET /projects/{id}/docs/page?path=` → 200 `DocPage`

- `raw`（front matter を含む Markdown のもと）、`html`（**サーバで描画**。`pulldown-cmark`、表・脚注・
  打ち消し線あり、**生 HTML は捨てる**）、`title` / `tags[]` / `tasks[]`（front matter）、
  `history`（直近 20 件、新しい順）、`etag`（**blob の sha**）
- 本文中の `celeris:task/<ULID>` は `/tasks/<ULID>` に、`[[相対パス.md]]` は文書タブへのリンクに開く
  （根の外に出るものはリンクにしない）
- 512 KiB を超えるページは `too_large: true` で `raw` / `html` が空
- 無いページは 404 `page_not_found`

#### 3.94 `POST /projects/{id}/docs/init` → 200 `DocsInitResult`（**管理系**）

- 本文は空の JSON（`{}`）でよい
- 文書の根が既にあれば**何もせず** `created: false`（その根を返す）
- 無ければ `~/workspace/<案件 slug>/` に作る（slug は案件の題名の ASCII 化。作れなければ案件の id）。
  既に同じ名前の git リポジトリがあればそれを使い、**中身は触らない**
- `$HOME` が分からない・`git` が動かない・置き場が空でないときは 409 `docs_unavailable`

#### 3.95 `PUT /projects/{id}/docs/page` → 200 `DocPageResult`（**管理系**）

```json
{"path": "docs/research/fs.md", "body": "# 調べたこと\n…", "etag": "<blob sha>", "message": "docs: 直した"}
```

- `etag` は **§3.93 が返した値**。ページが既にあるのに `etag` が無い / 違えば **409 `etag_mismatch`**
  （`etag` 拡張フィールドにいまの値が載る）。新しいページは `etag` を付けない
- `message` の既定は `docs: <path>`
- **人のチェックアウトが default_branch を出していて未コミットの変更があれば 409 `default_branch_busy`**
  （ADR-0043 D5 と同じ規則。何も触らない）
- 中身が同じなら新しいコミットを作らず `unchanged: true` を返す
- 文書の根が無い案件では**その場で作る**（§3.94 と同じ）

#### 3.96 `DELETE /projects/{id}/docs/page?path=&etag=` → 200 `DocPageResult`（**管理系**）

- `etag` の規則は §3.95 と同じ（無い / 違えば 409 `etag_mismatch`）。消えたページは 404 `page_not_found`
- 応答は `deleted: true`、`etag: null`

#### 3.97 `POST /tasks/{id}/artifacts/promote` → 200 `DocPageResult`（**管理系**）

```json
{"name": "answer.md", "path": "docs/research/fs.md", "title": "調べたこと", "overwrite": false}
```

- `name` はそのタスクの成果物（`ArtifactProduced` の `name`。同じ名前が複数あれば**いちばん新しいもの**）。
  無ければ 404 `artifact_not_found`、UTF-8 で読めなければ 422 `validation`
- 中身の先頭に front matter を**混ぜて**コミットする（`title` と `tasks: [<タスク id>]`。既にある
  front matter の `tags` は残し、同じタスクは 2 回足さない）
- 宛先が既にあれば **409 `page_exists`**（`overwrite: true` なら上書き）
- 案件に属さないタスクは 409 `docs_unavailable`、知らないタスクは 404 `task_not_found`
- コミットの規則（一時 worktree・fast-forward・`default_branch_busy`）は §3.95 と同じ
- 昇格したページはそのタスクの `GET /tasks/{id}/timeline` に `kind = "doc"` として出る（逆リンク）

### 3.98〜3.100 Console（ADR-0048 D1/D2。読み取り）

Console は「全案件の流れが一本で見える画面」。celeris は**正規化したブロック**だけを返し、GUI は
イベントの種類やアダプタごとの差を知らない。**読み取りだけ**で状態は変えない。入力（`POST /console/instruct`）と
CoS の `actions` は ADR-0048 D3（§3.107）。

#### 3.98 `GET /console?scope=&since=&limit=` → 200 `ConsolePage`（廃止。2026-11-17、ADR 2026-11-17-console-deprecated-api-aider-removal）

#### 3.99 `GET /console/stream?scope=&since=`（廃止。2026-11-17、ADR 2026-11-17-console-deprecated-api-aider-removal）

#### 3.100 `GET /tasks/{id}/runs/{run_id}/events?after_seq=&limit=` → 200 `EventsPage`

折り畳んだ `progress` を開いたときに取る、その run の**全行**。`GET /tasks/{id}/events` の run 絞り込み版で、
`run_id` を持つイベント（`worker_started` / `worker_progress` / `artifact_produced` / `worker_finished` /
`review_verdict` / `question_raised` / `delegated`）だけを `seq` 昇順で返す（遷移は run に紐づかないので入らない）。
`limit` は既定 500・最大 5,000。知らないタスクは 404 `task_not_found`。

`worker_progress` の行には ADR-0048 D2 の `kind` / `tool` / `summary` / `detail` / `truncated` / `error` が
**あれば**入っている（付けないワーカー・導入前のイベントには無い）。

### 3.101〜3.106 知識ベース（ADR-0047。**変更系は管理系**）

**正本は `[knowledge] root`（既定 `~/.local/share/celeris/knowledge`）の Markdown**（DB には何も持たない）。案件の文書（§3.92〜3.97）と
同じ流儀だが、**正本は作業ツリーのファイルそのもの**なので、読み取りは常にファイルを読む（人が編集中の未コミットの
変更もそのまま見える）。書き込みは作業ツリーに書いてから**そのパスだけを 1 件 1 コミット**する。
author / committer は `Celeris (human) <celeris@local>`（`celerisctl knowledge record` が作る候補だけ
`Celeris (knowledge) <celeris@local>`）。

- `path` は **KB の根からの相対**（`environment/clusters/pegasus.md`）。`..`・絶対パスは **403 `path_forbidden`**、
  `.md` で終わらないパスは **422 `validation`**
- `etag` は**ページの中身の sha256**（文書の blob sha とは別物。GUI は opaque な値として扱う）
- `[knowledge] root` が設定されていなければ **409 `knowledge_unavailable`**。設定されていてもディレクトリが
  まだ無ければ、**読み取りは `initialized: false` を返すだけ**（何も作らない）、変更系は
  409 `knowledge_unavailable`（用意するのは `celerisctl knowledge init` だけ）
- 書き込みのあとは必ず `index.json` を作り直す（索引は**再生成できる派生物**。バージョン管理には入らない）
- `_inbox/` の候補は**索引にも検索にも出ない**。日次整理が検証後に適用し、人も §3.105 / §3.106 で accept / reject できる

組織の「人」（ワーカー）はこの HTTP ではなく **`celerisctl knowledge`**（ADR-0047 D3）で KB を読む。
前置きには実効マウントと検索・本文取得の手順を載せる。索引の列挙と本文の挿入はしない。

#### 3.101 `GET /knowledge/tree?scope=&q=` → 200 `KnowledgeTree`

- `root`（絶対パス）・`initialized`・`generated_at`（`index.json` を作った時刻）・`inbox_count`
- `items`: `path` / `title` / `tags[]` / `scope` / `sources[]` / `updated` / `confidence`
  （`?q=` が無ければパスの昇順、最大 500。超えたら `truncated: true`）
- `scopes`: **ページのあるディレクトリ**の一覧（`items[].path` の親ディレクトリを重複無し・名前順に並べたもの。
  画面のツリーの見出し）。front matter の `scope`（`project:pluvio` のようなラベル）はここには入らない
  — それは `items[].scope` の方。`?scope=` / `?q=` で絞っても **`scopes` は KB 全体のまま**（見出しは動かない）
- `?scope=` は **KB の相対パスの接頭辞**（`user` / `environment/clusters` / `projects/pluvio`）か
  front matter の `scope` の値（`project:pluvio`）
- `?q=` があれば **索引の `tags` / `title` と本文の全文一致**で絞り、
  **tag 一致数 → title 一致数 → 本文一致 → `updated` の新しい順**に並べる（ADR-0047 D3）

```json
{"root": "/home/u/knowledge", "initialized": true, "generated_at": "2026-09-20T01:00:00Z",
 "inbox_count": 2, "truncated": false, "scopes": ["environment/clusters", "user"],
 "items": [{"path": "environment/clusters/pegasus.md", "title": "pegasus の使い方",
            "tags": ["environment", "cluster", "pegasus"], "scope": "environment",
            "sources": ["human"], "updated": "2026-09-20", "confidence": "low"}]}
```

#### 3.102 `GET /knowledge/page?path=` → 200 `KnowledgePage`

- `raw`（front matter を含む Markdown のもと）、`html`（**サーバで描画**。`pulldown-cmark`、
  **生 HTML は捨てる**）、`title` / `tags[]` / `scope` / `sources[]` / `confidence` / `updated`、
  `history`（直近 20 件、新しい順）、`etag`
- 本文中の `celeris:task/<ULID>` は `/tasks/<ULID>` に、`[[相対パス.md]]` は `/knowledge?path=…` に開く
- 512 KiB を超えるページは `too_large: true` で `raw` / `html` が空
- 無いページは 404 `page_not_found`

#### 3.103 `PUT /knowledge/page` → 200 `KnowledgePageResult`（**管理系**）

```json
{"path": "environment/clusters/pegasus.md", "body": "---\ntitle: …\n---\n…", "etag": "<sha256>", "message": "knowledge: 直した"}
```

- `etag` は **§3.102 が返した値**。ページが既にあるのに `etag` が無い / 違えば **409 `etag_mismatch`**
  （`etag` 拡張フィールドにいまの値が載る）。新しいページは `etag` を付けない
- `message` の既定は `knowledge: <path>`
- 中身が同じなら新しいコミットを作らず `unchanged: true`
- `_inbox/` のパスは **403 `path_forbidden`**（候補は §3.105 / §3.106 で扱う）

#### 3.104 `GET /knowledge/inbox` → 200 `KnowledgeInbox`

- `items`: `id`（`_inbox/<id>.md` のファイル名から `.md` を取ったもの）/ `path` / `title` / `tags[]` /
  `scope` / `sources[]` / `confidence` / `created`（front matter のまま。RFC 3339 か `YYYY-MM-DD`）/ `body` / `html` /
  `target`（取り込み先。front matter の `path`、無ければ `scope` と題名からの既定）/ `target_exists`
- `provenance[]`（ADR 2026-10-05 cos-chat-home D4）: この候補に pin されたチャット添付（`chat_attachment_refs`
  owner_kind=`knowledge_inbox`）の原ファイルの出どころ。pin の古い順。`attachment_id` / `name` / `media_type` /
  `size_bytes` / `sha256` / `thread_id` / `message_id`（その添付を最初に載せたメッセージ。無ければ欠く）/
  `request_text`（そのメッセージの本文 = 人の依頼本文）/ `pinned_at`。SQLite の表の join だけで出すので、チャット run の
  一時 file やチャットの作業場所を消しても残る。添付の保存が無効なら空
- 新しい順（id の降順 = 記録した時刻の降順）
- `GET /knowledge/inbox/{id}` は同じ形の 1 件（`KnowledgeCandidate`）。知らない id は 404 `candidate_not_found`、
  `/` や `..` を含む id は 403 `path_forbidden`
- accept / reject は参照（`chat_attachment_refs`）を消さない。候補が `_inbox/` から消えても参照が残る間は添付の
  保存期限は付かない（`remove_ref` で外したときだけ保持期限が付く）

#### 3.104a `POST /knowledge/inbox` → 201 `KnowledgeRecordResult`（**管理系**。ADR 2026-10-07 cos-live-fixes D2）

```json
{"title": "fern03 の使い方", "scope": "project:agent-platform", "body": "PDF の要点。",
 "sources": ["message:01J…"], "tags": ["fern03"], "confidence": "high", "attachment_ids": ["01J…"]}
```

- 本文は `KnowledgeRecordBody`（未知の欄は 400）。`title`・`scope`・`body`・`sources[]`（1 件以上）が必須、`tags[]`・
  `confidence`（`high` / `medium` / `low`）・`path`（取り込み先）・`attachment_ids[]` は任意
- 候補の検査と形は `celerisctl knowledge record` と同じ（`task_ops::knowledge::record_in`。秘密を含む本文・
  置き場のガードに落ちる `path` は 422）。**scope は `user` / `environment` / `environment/<分類>` / `experience` /
  `project:<slug>`**。`projects/<slug>` は互換で受けて `project:<slug>` に正規化して記録する。知らない scope・案件は
  422 `validation`（`field: "scope"`）
- `attachment_ids` の各添付を候補に pin する（`chat_attachment_refs` owner_kind=`knowledge_inbox`）。検査は §3.4 の
  task 作成と同じ（ULID・重複・20 件まで・`ready`・期限、CoS なら credential の thread の添付だけ）。1 件でも落ちれば
  422 `invalid_attachment` で**候補を残さない**。候補を `_inbox/<id>.md` に書いて git commit し、pin（と CoS の監査）を
  SQLite に commit する。pin か監査が落ちれば候補を捨てる commit をして `_inbox` から消す
- 応答: `id`（`GET /knowledge/inbox/{id}` の id）/ `path` / `target` / `scope`（正規化後）/ `op` / `attachment_ids` / `sha`。
  pin した添付は §3.104 の `provenance[]` に出る
- CoS は `/cos/operations` の action `knowledge.record` で送る（§3.129。`result` は同じ形、`target_kind`
  `knowledge`・`target_id` 候補 id）。CoS credential で直接叩くと 422 `cos_audit_context_required`。KB が無ければ 409
  `knowledge_unavailable`、添付の保存が無効で `attachment_ids` を渡せば 503 `attachments_unavailable`

#### 3.105 `POST /knowledge/inbox/{id}/accept` → 200 `KnowledgePageResult`（**管理系**）

```json
{"path": "environment/clusters/pegasus.md", "overwrite": false}
```

- 本文は省略してよい（`{}` か空）。`path` を渡せばそこへ、渡さなければ候補の `target` へ移す
- `_inbox/` から消して宛先に書き、**両方のパスを 1 コミット**にする。`path:`（候補専用の鍵）は落ち、
  `updated` は今日になる
- 宛先が既にあれば **409 `page_exists`**（`overwrite: true` なら上書き）
- 知らない id は 404 `candidate_not_found`、`/` や `..` を含む id は 403 `path_forbidden`

#### 3.106 `POST /knowledge/inbox/{id}/reject` → 200 `KnowledgeRejectResult`（**管理系**）

- `_inbox/<id>.md` を消してコミットする（履歴には残る）。応答は `{"id": "…", "sha": "…"}`
- 知らない id は 404 `candidate_not_found`

### 3.107 `POST /console/instruct` → 202 `ConsoleInstructAccepted`（管理系。ADR-0048 D3）（廃止。2026-11-17、ADR 2026-11-17-console-deprecated-api-aider-removal）

### 3.108 `GET /llm/sources` → 200 `LlmSourcesView`（ADR-0053 D4）

### `GET /harnesses` / `GET /harnesses/{harness_id}`

Returns configured LLM harness declarations, eligible selection rules, execution-class defaults, and source/model route candidates. The API omits command and argument details. The detail route returns 404 for an unknown id. Both routes are read-only and use the standard read authentication.

`GET /llm/sources/{source_id}` は一覧と同じ認証・query 制約を持ち、指定 source の `LlmSourceView` を返す。source が無ければ 404。

LLM source のローカル OpenAI 互換プロキシ（`crates/llm-proxy`。`127.0.0.1:18100`、`/api/v1` の外）が
使っている供給元の観測。判断（選択・cooldown）はプロキシの中で決定的に行われる。ここは**見えるように
するだけ**（GUI の表示は `/llm/accounts` の「LLM source」節）。

- 通常の読み取り認証（`token_file` があれば Bearer 必須）。
- `[llm_proxy]` が無効（`enabled = false`、または `claude_oauth`/`codex_oauth`/`openai_compatible` が
  1 つも無い）なら **409 `llm_proxy_unavailable`**。

```json
{"sources": [
  {"id": "claude-oauth", "kind": "claude-oauth", "enabled": true,
   "accounts": [{"id": "acct-a", "logged_in": true, "remaining": 0.62,
                 "remaining_short": 0.62, "remaining_long": 0.81}],
   "last_hour_requests": 12, "last_hour_prompt_tokens": 3400, "last_hour_completion_tokens": 900},
  {"id": "openai-compatible:qwen", "kind": "openai-compatible", "enabled": true, "reachable": true,
   "accounts": [], "last_hour_requests": 40, "last_hour_prompt_tokens": 9000,
   "last_hour_completion_tokens": 5000}
],
"celeris_tiers": [
  {"tier": "frontier", "resolves_to": "claude-oauth"},
  {"tier": "standard", "resolves_to": "claude-oauth"},
  {"tier": "cheap", "resolves_to": "openai-compatible:qwen"}
]}
```

- `sources[].id`: `claude-oauth` / `codex-oauth` / `openai-compatible:<id>`（設定の `[[llm_proxy.sources.openai_compatible]] id`）。
- `reachable`: `openai-compatible` だけ `GET <base_url>/models` の probe 結果（60 秒キャッシュ）。
  `claude-oauth`/`codex-oauth` は到達性ではなくアカウントの残量で見るので、フィールド自体が省略される
  （`null` を書かない。省略 = 「この供給元には意味が無い」）。
- `accounts[].remaining`: 0.0〜1.0。短期・長期のうち**厳しい方**（残りが少ない方）。測れないとき
  （観測が古い・無い）はフィールドを省略する（値を捏造しない。ADR-0024 D3 と同じ規律）。
  `cooldown_until`/`cooldown_reason` も 429/401 を受けた直後だけ載る（このアカウントプールは CLI
  ワーカーの dispatch と**同じ帳簿**を共有するので、`GET /llm/accounts` の cooldown とも一致する）。
- `accounts[].remaining_short` / `remaining_long`（ADR-0053 D4）: 短期枠（Claude の 5 時間 /
  Codex の週内相当）・長期枠（7 日）それぞれ単独の残り。`remaining` と同じ「測れないときは省略」の規律。
- `last_hour_*`: `llm_proxy_requests`（migration 0022）の直近 1 時間の集計。本文は記録しないので
  ここにも出ない。
- `celeris_tiers[]`（ADR-0053 D4）: 旧 tier alias の解決先。今の daemon は常に空配列を返す（alias は廃止済み）。
  形（`tier` / `resolves_to`）は古いスナップショットとの互換のために残すだけで、新しい読み手は使わない。
  古いスナップショットには無いので省略時は空配列として扱う。

### 3.109 `POST /console/new-conversation`（廃止。2026-10-22）

ADR 2026-10-22-cos-fixed-threads D2 で消した（404）。CoS のスレッドは統括 1 本と案件ごとに 1 本に固定され、旧 Console の入力（§3.107）も
その scope の固定スレッドへ入る。新しい会話を作る入口は無い。

### 3.110〜3.111 MCP サーバーの観測（ADR-0056 D4。読み取り）

外部エージェントが Celeris を操作する MCP サーバー（`crates/celeris-mcp`。`[mcp] listen` の既定
`127.0.0.1:18200`、`/api/v1` の外・別ポート）が持つクライアント表（`mcp_clients`）と呼び出しログ
（`mcp_calls`）の観測。判断（認証・スコープ・流量制限）は MCP サーバーの中で決定的に行われる。ここは
**見えるようにするだけ**（GUI の表示は「アカウント」画面の「MCP クライアント」節、後続の GUI Phase）。

- `GET /mcp/clients` → 200 `{"items": [McpClient]}`。`McpClient` は `id` / `name` / `scopes[]`
  （`"knowledge:read"` 等の文字列） / `created_at` / `last_used_at`（無ければ省略） /
  `revoked_at`（無ければ省略）。**トークンの値は出ない**（DB にも平文では無い。ハッシュも出さない）。
- `GET /mcp/calls?client=<id>` → 200 `{"items": [McpCall]}`。`client` は省略可（省略時は全クライアント）。
  新しい順、直近 100 件。`McpCall` は `id` / `client_id` / `tool` / `ok` / `error_kind`（成功なら省略） /
  `latency_ms` / `at` / `request`（読み取りの道具 `db_query` の SQL 本文と params・`api_get` の path と query だけ。
  4000 文字まで。他の道具は省略。ADR 2026-10-23-mcp-read-only-db-and-api D6）。**結果の本文は残さない**（ADR-0056 D4）。`console_instruct` の呼び出しは
  チャットに発言を保存する（2026-10-08 の変更。§3.128）。
- どちらも読み取り専用。`token_file` があれば Bearer 必須。

### 3.112〜3.117 skills を GUI から見る・作る・mount する（ADR-0056 D3）

KB の専用ディレクトリ `skills/<name>/SKILL.md`（Claude Code の skills 形式。
frontmatter に `name` / `description` 必須）と `Profile.skills_mounts` を、MCP だけでなく GUI からも見て・
作って・mount できるようにする。**MCP の `skills_put` / `org_mount_skill` / `org_unmount_skill` と同じ
`task_ops::knowledge::{skills_put, set_skill_mount}` を呼ぶ**ので、挙動は MCP 経由でも GUI 経由でも同一。
`skills`（能力タグ、§3.44）とは別物（名前が近いが役割が違う）。

- KB（`[knowledge] root`）が未設定なら §3.101〜3.106 と同じ 409 `knowledge_unavailable`。ディレクトリは
  あるが skill が 1 つも無ければ `initialized: true` かつ `items: []`
- skill 名は `[a-z0-9-]{1,64}`。合わない名前は 422 `validation`
- `mounted_by`（§3.112・3.113）は**継いだ後**（`EffectiveProfile.skills_mounts`）で判定する。親ノードで
  mount すれば、その子ノードの id もここに現れる（GUI は継承を再計算しない。§3.44 と同じ規律）
- skill が 1 つでもどこかのノードに mount されていれば §3.115 の `DELETE` は 409 `skill_mounted` で断る
  （まず §3.117 で unmount してから消す）

#### 3.112 `GET /skills` → 200 `SkillList`

- `root`（絶対パス）・`initialized`
- `items[]`: `name` / `description`（frontmatter）/ `updated`（`SKILL.md` の最後のコミット時刻、RFC 3339。
  無ければ省略）/ `mounted_by[]`（mount している組織ノードの id、無ければ省略）

```json
{"root": "/home/u/knowledge", "initialized": true,
 "items": [{"name": "rust-review", "description": "Rust のコードレビューの手順",
            "updated": "2026-09-21T10:00:00Z", "mounted_by": ["coding"]}]}
```

#### 3.113 `GET /skills/{name}` → 200 `SkillDetailView`

- `name` / `skill_md`（frontmatter を含む本文）/ `files[]`（同じディレクトリの付属ファイルの相対パス。
  本文は運ばない ＝ `SKILL.md` 自身しか本文を持たない。ADR-0056 D3 P-79-a と同じ「索引だけ渡す」設計）/
  `updated` / `mounted_by[]`
- 無い skill は 404 `skill_not_found`

#### 3.114 `PUT /skills/{name}` → 200 `SkillPutResult`（**管理系**）

```json
{"skill_md": "---\nname: rust-review\ndescription: …\n---\n\n# rust-review\n…",
 "files": [{"path": "checklist.md", "content": "- fmt\n- clippy\n"}]}
```

- 作成・更新の両方（`skills/<name>/` が無ければ作る）。`skill_md` の frontmatter の `name` は URL の
  `{name}` と一致していること、`description` は空でないこと（違反は 422 `validation`。
  `task_ops::knowledge::SkillError` の文言をそのまま返す）
- frontmatter に `source:` が無ければ `source: gui` を足す（MCP 経由は `mcp:<client_id>`。ADR-0056 D3）。
  冪等（既に `source:` があれば触らない）
- `files[]` は省略してよい（既定 `[]`）。パスは相対で `..` を含めない（違反は 422 `validation`）
- 応答は `{"path": "skills/<name>/SKILL.md"}`

#### 3.115 `DELETE /skills/{name}` → 204（**管理系**）

- どこかの組織ノードに mount されていれば **409 `skill_mounted`**（`detail` に mount しているノード id
  の一覧）。無い skill は 404 `skill_not_found`
- `skills/<name>/` をまるごと消して 1 コミット

#### 3.116 `POST /org/{id}/skills` → 200 `OrgNode`（**管理系**）

```json
{"skill": "rust-review"}
```

- そのノードの `profile.skills_mounts` に skill 名を足す（重複は足さない。冪等）。応答は更新後の
  `OrgNode`（`PATCH /org/{id}` §3.44 と同じ形）
- 知らないノードは 404 `org_node_not_found`。skill 名の形が不正なら 422 `validation`
  （**KB に実在するかは検査しない** — ADR-0056 D3「mount が門」。まだ無い skill 名を先に mount しておける）

#### 3.117 `DELETE /org/{id}/skills/{skill}` → 200 `OrgNode`（**管理系**）

- そのノードの `profile.skills_mounts` から skill 名を外す（無くても 200。冪等）。応答は更新後の `OrgNode`
- 知らないノードは 404 `org_node_not_found`

---

### 3.118〜3.124 browser の人待ち: 登録依頼・承認（ADR-0080 D4/D5）

task は `blocked` のまま、wait の `reason`（`waiting_for_auth` / `waiting_for_approval`）が `BrowserRunState`
の `WAITING_FOR_AUTH` / `WAITING_FOR_APPROVAL` を運ぶ。wait の保存と同じトランザクションで task が
`running → blocked`（worker の lease を解放）になり、`browser_wait_opened` を追記する。解決・終端化は
`browser_wait_resolved`（固定の `code`）。**秘密は wait・event・応答のどこにも無い**。全応答
`Cache-Control: no-store`、エラーは固定コードだけ（要求の値を反射しない）。

| # | 接点 | 認可 | 本文 → 応答 |
| --- | --- | --- | --- |
| 3.118 | `POST /tasks/{id}/browser/requests` | 管理系（supervisor） | `NewBrowserWait` → 201 / 200（同じ `resume_key` の再送）`BrowserRequestResult` |
| 3.119 | `GET /tasks/{id}/browser/waits` | 読み取り | → `BrowserWaitList` |
| 3.120 | `GET /browser/waits` | 読み取り | 人の対応待ち（`pending`）→ `BrowserPendingList`（inbox の `browser_waits` と同じ形） |
| 3.121 | `POST /tasks/{id}/browser/waits/{wait_id}/credential` | 管理系 + attestation（`register`） | `BrowserCredentialBody`（username/password は broker の control IPC にだけ渡す）→ `BrowserWaitResult` |
| 3.122 | `POST /tasks/{id}/browser/waits/{wait_id}/registered` | 管理系 + attestation（`register`） | `BrowserRegisteredBody`（broker の receipt を照合）→ `BrowserWaitResult` |
| 3.123 | `POST /tasks/{id}/browser/waits/{wait_id}/decision` | 管理系 + attestation（`approve_once` / `deny`） | `BrowserDecisionBody` → `BrowserWaitResult` |
| 3.124 | `POST /tasks/{id}/browser/waits/{wait_id}/revoke` | 管理系 + attestation（`revoke`） | `BrowserRevokeBody`（未消費の承認を失効）→ `BrowserWaitResult` |

- human attestation: `{payload, signature}`。`payload` は `AttestationClaims` の JSON（actor・owner session
  hash・task/wait・`expected_version`・decision・policy hash・nonce・30 秒以内の `expires_at`）で、GUI 専用鍵の
  Ed25519 署名（hex）を付ける。daemon は公開鍵だけを持つ。bearer token だけでは登録・承認・拒否できない。
- 状態: 登録待ちは `registered`（task → `ready`。使用承認は兼ねない）か拒否・期限切れで `failed`。承認待ちは
  `approved`（task → `ready`、worker が同じ run/session で一度だけ消費）か `deny` / 期限切れで `failed`
  （`approval_denied` / `browser_wait_expired`、自動 retry なし）。cancel は wait を `cancelled` に閉じる。
- 期限: 登録待ちは既定・上限 24 時間、承認待ちは既定・上限 30 分（ADR 2026-10-08-browser-click-download-approval-policy
  D3。人の決定 2026-10-08 で 5 分から変更）。期限切れはディスパッチャの tick（起動直後を含む）が一度だけ終端化する。
- 承認の対象: `credential_use` は常に毎回承認。`click` / `download` は既定では承認なし（許可 origin の中で実行し、
  session 記録と event に残る）で、task policy（`PUT /tasks/{id}/browser/policy` の `approval_actions`）か組織の grant
  （`PATCH /org/{id}/browser-settings` の `approval_actions`）に書いたときだけ承認対象になる（同 ADR D1）。承認対象の
  操作は harness の allow から外れ、agent が shim の `request-approval` で開いた `waiting_for_approval`
  （`operation.action` が `click` / `download`、`args_digest` は対象 ref の digest、`credential` 無し）を人が
  `approve_once` すると、次の run が同じ論理 session でその操作を一度だけ実行する（同 ADR D2）。
- 未解決の wait がある間、一般の `answer` / 途中確認の再開では `ready` に戻せない（409 `invalid_transition`）。
  inbox の `questions` には出さず `browser_waits`（`counts.browser_waits`）に出す。
- エラー: 401 bearer なし、403 `attestation_invalid` / `attestation_replayed`、404 `browser_wait_not_found`、
  409 `browser_wait_version_conflict` / `browser_wait_state` / `task_not_running`、410 `browser_wait_expired`、
  422 `browser_body_invalid` / `browser_wait_invalid`（`field` だけ）/ `credential_receipt_invalid` /
  `credential_rejected`、503 `browser_unavailable`（attestation 鍵・broker が未設定）。

### 3.125 実行・計画・木・決定の要求（ADR-0072・ADR-0079）

ExecutionPlan と WorkUnit、再帰的な task の木（ADR-0079）、人への決定の要求、ADR-0079 R5a で撤去した入口をまとめる。
認証・本文の規約・エラーの形は §1 のとおり（変更系はすべて管理系）。型名は `api-v1.schema.json` の `$defs` を指す。

#### 3.125.1 `GET /tasks/{id}/execution` → 200 `TaskExecutionView`

タスクの実行詳細。`runs`（`RunSummary[]`）と `metrics`（`ExecutionMetrics`）は必須。次の欄は値が無ければ省略する（`null` は出さない）: `gate`（`ExecutionGateDecision`。gate の対象外か未判定なら無い）、`phase`（`ExecutionPhase`）、`plan`（`ExecutionPlanView`。計画の無い atomic タスクでは無い）、`phase_checkpoint`（工程の後の途中確認で止まっているときだけ）、`waits`（待ち理由。空なら省略）、`plan_approval`（`PlanApprovalView`。`phase = awaiting_plan_approval` のときだけ）。`metrics.total_cache_read_tokens` は観測できた cached input tokens の合計で、未観測なら省略する。不明なタスクは 404。クエリは受け付けない。

#### 3.125.2 `GET /tasks/{id}/execution-plan` → 200 `ExecutionPlanView`

有効な計画と `work_units[]` を返す。`versions[]` は `ExecutionPlanVersionView` の版履歴（`version` 昇順、superseded を含む）。有効な計画が無ければ 404 `execution_plan_not_found`。`ExecutionPlanView` は `id`、`task_id`、`version`、`origin`、`status`、`plan`、`created_at`、`work_units` が必須で、`versions` は既定 `[]`。`plan` は採用した `ExecutionPlanSpec` をそのまま返す（/3 を内部の /2 の形に写したものではない）。`plan.schema` は `celeris.execution-plan/1`、`celeris.execution-plan/2`（`phases` と `work_units`）、`celeris.execution-plan/3`（ADR-0079 D2。`stages`・`units`・`decisions` を持ち、`work_units` は空。空の `stages` / `units` / `decisions` は出力しない）のいずれか。/3 でも `work_units[]`（`WorkUnitView`）は段階を工程として写した行（`phase` = 段階の key、統合 WU を含む）。クエリは受け付けない。

#### 3.125.3 `POST /tasks/{id}/execution-plan`・`PUT /tasks/{id}/execution-plan` → 201 `ExecutionPlanView`（管理系）

本文は `ExecutionPlanSpec`（知らない欄は 400）。型の上で必須なのは `schema` と `rationale` だけで、ほかの欄は省略すると空配列になる。schema ごとの必須欄は検証（`task_core::execution_plan::validate_with`）が決め、違反は 422:

- `celeris.execution-plan/1`: `work_units` が 1 件以上。`phases`・`children`・`stages`・`units`・`decisions` は空。
- `celeris.execution-plan/2`: `work_units` が 1 件以上、`phases` が 1 件以上で、各 WU に `phase` が要る。`children` は書けるが、この入口（人の計画）では子 Task を作らない（`adopt_plan` は子なしで採用する）。`stages`・`units`・`decisions` は空。
- `celeris.execution-plan/3`: `stages` と `units` が 1 件以上、`decisions` は任意。`work_units`・`phases`・`children` は空か省略（書くと 422）。unit の `depends_on` は同じ計画の unit の key か、木の外の task を指す `task:<task id>`（ADR 2026-11-11-unit-task-dependencies。26 文字の task id。段の規則には数えない）。`task:` の task は存在し、計画を持つ task と同じ案件で、その task の木（自分・祖先〈`parent_id` と木の親を辿る。委譲の親を含む〉・子孫〈委譲の子を含む〉・自分と祖先が属する木の節点）の外にあり（委譲の兄弟は木の外）、`depends_on`・子（親は子を待つ）・計画の `task:` 依存を辿ってこの task の木を待たないこと（違反は 422 `validation`）。unit はその task が `done` で、root 同士なら依存先の branch が既定 branch に入るまで始まらない（task 全体の `depends_on` と同じ判定）。待ちは `TaskWait` の kind `task_dependency` に出る。依存先が failed・cancelled・取り込みの破棄なら unit は始まらず、生存確認の `stalled`（理由 `task_dependency_ended`）で知らせる。`design_brief`（設計 brief。ADR 2026-11-07-health-review-integration D3）は任意で、書けば `root_cause`・`owner` が空でない、`options` が 2 件以上で `chosen = true` がちょうど 1 件、配列の要素が空でないことを検証する（違反は 422）。/1・/2 に `design_brief` を書くと 422。人の計画では brief を必須にしない。`[execution.tree] enabled = true` が要る（下記）。

人が提案した計画（origin `human`）として検証・採用し、応答に `work_units` と `versions` を含む。`POST` は新規だけで、既に有効な計画があれば 409。`PUT` は有効な計画が無ければ `POST` と同じ（201）、**有効な計画があれば人の replan**（200。ADR-0079 付記「R5b-fix1」）: 本文は新しい版の計画の**全体**（差分の形は受け付けない）で、`task_ops::execution::replan`（origin human）を通す。done の WU は同じ key・`kind`・`phase`（/3 は段階）・`depends_on` で残す必要があり（消す・構造を変えると 422）、spec のほかの欄（`checks` など）は上書きできる（状態は `done` のまま、`work_unit_spec_overridden` の event）。応答には `replan`（`added` / `changed` / `removed` / `overridden_done`）が付く。クエリは受け付けない。管理トークンが無ければ 401、計画が無効なら 422。

`celeris.execution-plan/3`（ADR-0079 D2。`stages` / `units` / `decisions`）は daemon と同じ実効の上限（`[execution.tree]`）で検証する。`[execution.tree] enabled = false`（既定）なら 422（本文に `[execution.tree] enabled = true` を案内する `TreeDisabled`）。有効なら planner の計画と同じ経路を 1 トランザクションで通す（ADR-0079 付記「R5b-prep 実装時の逸脱・明確化」）:

- unit の gate（D4 (3)）: leaf ↔ kind task の上げ下げを採用する spec に当て、食い違いは `unit_gate_overridden` に残す（`adopt` の unit は構造上の理由で `kept_task`）。
- 採用の直後の止め: 計画の決定（計画と unit の `decisions`）は決定の要求（origin `human`、`raised_by.run_id` なし、path は root から）になり、`GET /decisions`・受信箱・Discord（人の計画の版ごとに `plan:<plan_id>:decisions` の 1 通）に出る。答えの無い決定を待つ leaf は `blocked(decision)`、kind task の unit は子を作らずに待つ。木の上限（`max_tree_leaves` など）を超える unit は `kind: limit` の決定で止まる。計画の上限（段階の数・段階あたりの unit・子 task・`max_depth`）の違反は人の計画では 422（planner の最後の試行のように緩めて採用しない）。**`adopt` の unit は `max_child_tasks_per_plan` に数えない**（子を作らない）。
- kind task の unit の `adopt: <task_id>`（D15、人の計画だけ）は同じトランザクションで結ぶ（§3.125.4 の `POST /tasks/{id}/tree/adopt` と同じ条件）。対象が `done` / `failed` なら unit は `done`（`child_adopted`）、まだ終端でなければ unit は結ばれずに待つ（後で `tree/adopt`）。条件に合わない unit があれば計画全体を 409 / 422 で拒否し、何も書かない（`code` は `adopt_*`）。
- root の計画の承認（D8 の `PlanGate`）は挟まない（書いた人の承認とみなす）。報告の流れに「計画を採用して進めます: …」を 1 件残し、承認が要る形（決定・`review: human`・上限に近い）だったなら理由も本文に書く。部をまたぐ子の認可の質問（ADR-0074 F4b）も出さない。

応答（`PUT` / `POST` のときだけ）には `adoptions[]`（`AdoptionOutcome`: `plan_id`、`unit_key`、`stage`、`task_id`、`adopted`、`task_status`、`unit_status`、`detail`。`adopt` の unit があるときだけ）と `decisions_raised`（出した計画の決定の数。0 なら省略）が付く。`GET` では出ない。`celerisctl execution plan set|put <task> --file <json> [--config <config.toml>]`（`--config` 省略時は `CELERIS_CONFIG`。どちらも無ければ木は無効）は同じ関数を呼ぶ。有効な計画の人の replan は `celerisctl execution plan replan <task> --file <json> [--reason <text>] [--config <config.toml>]`（`set|put` は新規だけ）。

#### 3.125.4 `POST /tasks/{id}/tree/adopt` → 200 `AdoptionOutcome`（管理系。ADR-0079 D15）

採用済みの /3 の計画の kind task の unit に、既存の task を木の子として後から結ぶ（人の計画の `adopt` の対象がその時点で終端でなかったとき）。本文は `AdoptRequest`: `task_id`（採用する task）、`stage`（unit の段階）、`unit_key`（unit の key）がすべて必須、知らない欄は拒否。条件: `[execution.tree] enabled`（無ければ 422 `tree_disabled`）、`{id}` が有効な /3 の計画を持つ（422 `adopt_no_tree_plan`）、unit があり（422 `adopt_unit_not_found`）kind task で（422 `adopt_unit_not_task`）同じ段階で（422 `adopt_stage_mismatch`）`adopt` にこの `task_id` が書かれている（422 `adopt_id_mismatch`）、対象は同じ案件（422 `adopt_other_project`）、`{id}` 自身でも祖先でもない（422 `adopt_ancestor`）、execute の仕事の task（対話・裏方でない。422 `adopt_target_kind`）、他の木に属さず自分も木の root でない（409 `adopt_target_in_tree`）、`done` か `failed`（`cancelled` は 409 `adopt_target_cancelled`、終端でなければ 409 `adopt_target_not_terminal`）、unit の行が `pending` / `ready` で子を持たない（409 `adopt_unit_not_open`）、`{id}` が終端でない（409 `adopt_owner_terminal`）。結ぶと 1 トランザクションで unit を `done`（`child_task_id` = 対象、`work_unit_transitioned{reason: child_adopted}` と `child_adopted{plan_id, unit_key, stage, child_task_id}` を `{id}` に）、依存が満たされた unit を `ready` に、対象の `tree` = `{root_id, depth, parent_unit}`（`base_commit` なし）と、`parent_id` が無ければ `{id}`（あれば書き換えない）を書き、対象に `edited{fields: ["tree", ("parent_id")], by: "human"}` を積む。対象の状態・履歴・ブランチ・作業場所は変えない。段階の統合は対象のブランチ `celeris/<task_id>` を任意の項目として扱い、既に main か親のブランチに入っていれば `skipped`、無ければ飛ばす。競合（同時の変更）は 409 `adopt_conflict`、無い task は 404、トークン無しは 401。`celerisctl tree adopt <root> --task <id> --stage <s> --unit <key> [--config <config.toml>]` も同じ。MCP には出していない。

#### 3.125.5 `GET /metrics/execution?since=&group_by=` → 200 `ExecutionMetricsSummary`

`since` は RFC 3339 の時刻（省略可）。`group_by` は `gate_mode`（既定）、`genre`、`assignee`、`lane`、`depth`（ADR-0079 R4a）のいずれか。応答は `group_by`、`total_tasks`、`groups[]` が必須で、`since` は指定したときだけ出る。`accounts_now[]` は schema 上は省略可能だが、応答では常に出る（`[llm_proxy]` が無効なら `[]`）。各 group は `ExecutionMetricsGroup`。不正な日時・group_by は 400。

`group_by=depth`（ADR-0079 D11 / U-R7「深さ別の review run 数と費用」）: `key` は task の層（`"1"` = root と木の無い task、`"2"` = 子、`"3"` = 孫）。各 group にだけ `rollup`（`RollupMetrics`）が付く: その深さの task の**自分の分**の和で、`tasks`、`runs_by_role`（`worker` / `planner` / `reviewer` / `wrap_up`。reviewer を含む）、`runs`（reviewer を除く）、`reviewer_runs`、`reviewer_cost_usd`、`runs_in_flight`、`input_tokens` / `output_tokens` / `tokens`（cache を除く）、`cost_usd`、`cost_usd_complete`、`quota[]`（`QuotaUse`。(source, account, window) ごと）、`first_run_started_at` / `last_run_finished_at` / `wall_ms`（壁時計: 最初の run の開始 → 最後の run の終わり）、`busy_ms`（終わった run の長さの和）、`leaves_total` / `leaves_done`、`child_tasks_total` / `child_tasks_done`、`open_decisions`。run・定価は `runs` の索引、quota は `quota_estimated` のイベントから決定的に数える（LLM は使わない）。他の `group_by` には `rollup` は出ない（互換）。

#### 3.125.6 `POST /tasks/{id}/accept` → 200 `TransitionResult` / `POST /tasks/{id}/retry` → 201 `RetryResult`（管理系）

**accept**: `draft` を `ready` にする。本文は省略可能な `ReopenBody`（`expected_status` のみ。楽観的競合検出）。既に draft でない場合は状態競合。これは `approve`（人の承認チェック）とは異なる操作。クエリは受け付けない。

**retry**（§3.63 の現行の形）: `failed` または `cancelled` のタスクを複製し、新しいタスクの `task_id` と `rewired` を返す。本文は省略可能な `RetryBody`。`accept` の既定は **`true`** で、新しいタスクは `ready` で始まる。`false` の場合だけ `draft`。`workspace` を指定すると複製先の作業場所を差し替える。`execution?: "compound" | "atomic"`（ADR-0072）は複製先の実行の形の人の明示で、複製先に `execution_hint = {mode, explicit: true}` と `execution_hint_set` イベント（`source: "human"`）を残す。省略時は元の `execution_hint` を引き継ぐ。**どちらの場合も元の gate の判定（`routing.execution`）は引き継がず**、複製先の最初の dispatch で今の `[execution] gate` の設定で判定し直し、複製先自身の `execution_gated` を残す。gate の対象外のタスクに `execution` を書くと、複製せずに 422。応答の `Location` は新しいタスクの URL。クエリは受け付けない。

#### 3.125.7 `POST /tasks/{id}/execution/decompose` → 200 `DecomposeResult`（管理系）

起票済みのタスクの実行の形を人が決め直す（ADR-0072）。本文は `DecomposeRequest`: `mode`（`ExecutionMode`: `compound` = 計画を作らせる / `atomic` = 直接実行）が必須、`note` は任意（2,000 文字まで）。`routing.execution_hint = {mode, explicit: true}` を書き、前の gate の判定（`routing.execution`）を消し、`execution_hint_set` イベント（`source: "human"`、`previous`、`previous_decision`、`note`、`replan`）を残す。次の dispatch で gate が `human/explicit` として判定し直し（新しい `execution_gated`）、`compound` なら planner run が ExecutionPlan を作る（`gate = "shadow"` でも人の明示の compound は採用される。`gate = "off"` では効かない）。計画を既に持つタスクへの `compound` は replan の依頼（`replan: true`。次の dispatch が replan の planner run、`max_replans` の範囲。`note` は planner の「起こした理由」）。応答は `task`（`Task`）、`mode`、`replan` が必須、`previous_decision`（`ExecutionGateDecision`）は消した判定があるときだけ。受け付ける状態は `draft` / `ready` / `blocked`（`blocked` は `ready` に戻った次の dispatch から効く）。管理トークンが無ければ 401、JSON の構文・型が不正（知らない `mode` を含む）なら 400、gate の対象外（`kind != execute`・対話・support-task・`routing` の無い旧タスク・固定パイプラインの harness・`workspace_mode = shared`）と長すぎる `note` は 422、不明なタスクは 404、`running` / `reviewing`（走っている run は止めない）・終端（`retry` の `execution` を使う）・計画を持つタスクの `atomic` は 409 `invalid_transition`。クエリは受け付けない。

#### 3.125.8 撤去した入口 → 410 `removed_by_adr_0079`（ADR-0079 D13 / U-R6）

案件は計画を持たず、途中目標は root task の段階で表す（既存の途中目標の行は凍結）。次の入口は**本文も id も読まずに** 410 Gone を返す（管理系のまま: トークンが無ければ先に 401）。problem は `type: "urn:celeris:problem:removed_by_adr_0079"`、`code: "removed_by_adr_0079"`、`detail`（例 `ADR-0079: 案件は計画を持たない。root task を作る`）に、`adr: "ADR-0079"` と `instead`（代わりの入口の短い説明）を添える。要求・応答の型（`ProjectPlanBody` / `ProjectPlanDecided` / `MilestoneCreateBody` / `MilestonePatchBody` / `MilestoneDecideBody` / `MilestoneLifecycle` / `NewPlanSpec` など）は `api-v1.schema.json` の互換のためにだけ残す。

| 入口 | 以前 | 代わり |
|---|---|---|
| `POST /projects/{id}/plan`（`mode: decompose` / `milestones` とも） | 202 `ProjectPlanAccepted`（案件の分解 task / 案件計画 run） | `POST /tasks` に `project_id`（root task）。段階の名指しは `stages_hint` |
| `POST /projects/{id}/project-plan/{version}/decide` | 202 `ProjectPlanDecided` | 木の中の決定は `POST /decisions/{id}/answer`、root 計画の承認は `POST /tasks/{id}/execution/plan-gate` |
| `POST /projects/{id}/milestones` | 201 `Milestone` | root task の段階（`stages_hint`、計画の `review: human`） |
| `PATCH /milestones/{id}` | 200 `Milestone` | 同上 |
| `POST /milestones/{id}/decide` | 202 `MilestoneDecided`（ADR-0038 の判定） | 段階の `review: human`（`POST /tasks/{id}/execution/phase-gate`） |
| `POST /milestones/{id}/{cancel,pause,resume}` | 200 `MilestoneLifecycle` | `POST /tasks/{id}/{cancel,pause,resume}`（subtree）・`POST /projects/{id}/{cancel,pause,resume}` |
| `POST /plans`（ADR-0028 の Plan kind） | 201 `Task`（`kind = plan`） | `POST /tasks`（root task。分解は gate と planner） |

既存の `kind = plan` の行とその子、途中目標の行、`tasks.milestone_id` はそのまま読める（`GET /projects/{id}?include_frozen=true`、`GET /tasks?milestone=`）。`celerisctl projects plan approve|reject` は削除した。

#### 3.125.9 `POST /tasks/{id}/pause` / `POST /tasks/{id}/resume` → 200 `TaskPauseResult`（管理系。ADR-0079 D13）

task の **subtree の一時停止**。本文は `{}` か空（未知の欄は 400）。`pause` は task に `paused_at` を入れ `Event::Edited{fields: ["paused_at"], by: "human"}` を残す（状態機械は触らない。replay の状態・attempts は変わらない）。以後、その task と子孫（`parent_id` の鎖と、採用で `parent_id` を書き換えない木の子〈`tree.parent_unit`〉）は `ready_tasks` に返らず dispatch されない（一時停止の後に作られた子も止まる）。**走っている run は終わるまで走る**（案件の一時停止と同じ意味）: その後 `ready` に戻っても起きず、`running` の task の並列 WU の 2 本目以降も起きない。最終レビュー（`reviewing`）と人の操作（回答・承認・中止）は止めない。`resume` は `paused_at` を消す（祖先がまだ一時停止中なら子孫は止まったまま）。応答は `task`（`TaskRef`）、`paused_at?`（RFC 3339。`resume` の後は省略）、`subtree[]`（非終端の子孫の `TaskRef`。自分は含まない）。終端の task・既に一時停止中・対話 task の `pause` と、一時停止中でない task の `resume` は 409 `invalid_transition`、不明な task は 404、トークンが無ければ 401。

案件の `POST /projects/{id}/pause|cancel` も root task の subtree に効く: 案件が paused / cancelled / archived なら、`project_id` を持たない子孫も祖先の案件で止まる（`ready_tasks` と並列 WU の判定）。案件の中止は属する task を `project_cancelled` で中止し、木の子へは `parent_cancelled` で連鎖する（ADR-0079 R1b）。

`TaskSummary`（`GET /tasks` の `items[]`）には `is_root_task` と `paused`（この task 自身の `paused_at` の有無）、`TaskDetail`（`GET /tasks/{id}`）には `is_root_task` と `paused_by?`（dispatch を止めている task: 自分か `paused_at` を持つ一番近い祖先）が付く。`Task.paused_at` は `Task` の JSON にも出る（無ければ省略）。

ADR-0090 D5: `TaskDetail.cluster_job_wait?: ClusterJobWaitView` — この task が待っているクラスタ job（`cluster_job_waits` の `waiting` の行。無ければ省略）。欄は `wait_id`、`work_unit_id?`（WU の run の wait）、`run_id`、`cluster`、`scheduler`（`pbs` | `slurm` | `nqsv`。登録の時点の `[[clusters]] scheduler` の写し。ADR 2026-11-25-cluster-scheduler-from-config D1）、`jobs[]`（`ClusterJobStatus`: `job_id`、`state` = `queued` | `held` | `running` | `exiting` | `finished` | `gone` | `unknown`、`exit_status?`、`raw_state?`。申告の順、まだ poll していない job は `unknown`）、`status_line`（`42634 (R) 42635 (Q)`）、`poll_secs`、`created_at`、`deadline`、`last_polled_at?`、`next_poll_at?`（`last_polled_at + poll_secs`）、`summary?`。wait の間の task は `blocked`（直前の遷移の reason `waiting_for_cluster_jobs`）で、受信箱の質問には出ず、`POST /tasks/{id}/answer` は 409 `invalid_transition`（trigger `cluster_job_wait_pending`）。すべての job が終われば daemon が `cluster_job_resume` で `ready` に戻す。上限（`deadline`）を過ぎると wait は `timed_out` になり、質問（延長／job の取り消し／取り下げ）が受信箱に出る。v2 / v3 の計画の unit の wait では task は `ready` のままで、unit が `blocked(cluster_jobs)`（`WorkUnitBlockedReason::ClusterJobs`）になる。`runs[].status` / `WorkerFinished.end` に `waiting` が加わった。events の `types` は `cluster_job_wait_started` / `cluster_job_wait_polled`（状態が変わった poll だけ）/ `cluster_job_wait_finished`（`state` = `satisfied` | `timed_out` | `cancelled`）を受ける。

ADR 2026-10-08-browser-prod-enablement D2: browser の前提（適合台帳）が無い・古いとき、browser task は dispatch の前に `blocked`（直前の遷移の reason `browser_prerequisite`、attempts 不変）になり、`browser_prerequisite_blocked`（`code` = `missing` | `invalid` | `stale_release` | `stale_agent_browser` | `agent_browser_missing` | `no_conformant_backend` | `ledger_lacks_credential` | `browser_policy_missing`、`message` = 人向けの固定の文。path・秘密は載せない）を 1 回残す。worker が台帳を読めなかった run も infra_requeue にせず同じく止める。台帳が揃うと daemon が `browser_prerequisite_resolved` で `ready` に戻し、`browser_prerequisite_resumed`（`code` は止めたときの code）を残す。

#### 3.125.10 `GET /tasks/{id}/task-tree?root=` → 200 `TaskTreeView`

ADR-0079 D11: 再帰的な task の木と roll-up（読み取り。トークン不要）。ADR の `GET /tasks/{id}/tree` は ADR-0043 D6 の作業ツリーの閲覧（`TreeView`）が既に使っているため、パスは `task-tree`（ADR-0079 付記「R4a 実装時の逸脱・明確化」）。既定は問い合わせた task を根にした subtree、`root=true` なら木の root から。応答は `root_id`（木の root）、`subtree_root`（この view の根）、`tree_enabled`（`[execution.tree] enabled`）、`nodes[]`（`TaskTreeNode`。前順 = 親が子より先、先頭が view の根）、`totals`（view の根の subtree の合計。`nodes[0].subtree` と同じ）が必須で、`limits`（`TreeLimitsUsage`: `leaves` / `max_leaves`、`runs` / `max_runs`〈reviewer を除く〉、`replans` / `max_replans`、`usd` / `max_usd?`（換算費用。USD 相当。単価表 `task_core::pricing` で cache read・cache write も単価で数える。`max_tree_usd` の判定に使う量）、`usd_unknown_runs`（費用不明の run の数。単価が引けない model・usage の無い run。1 以上なら上限に達したとして止める）、`tokens`（表示用の input + output。判定には使わない）、`open_decisions` / `max_open_decisions`。`max_*` は `raise-once` / `replan` の回答の余裕を当てた値）は view の根が木の root のときだけ。各節点は `id`、`title`、`status`、`phase?`（`TreeNodePhase`: `planning` / `executing` / `repairing` / `verifying` / `awaiting_human` / `awaiting_plan_approval`。終端・待ちの無い task は省略）、`depth`（root = 1）、`parent_id?`（view の根では省略）、`parent_unit_key?` / `parent_stage?`（この節点を作った親の unit）、`plan_version?`、`open_decisions`（この節点が出した未回答の決定）、`stall?`（ADR-0079 D10。`TreeNodeStall`: `reason`、`since?`、`detail`。節点の最後の event が `StallDetected` で終端でないときだけ = D10 の「理由なく止まっています」。何か event が積まれれば消える）、`children[]`（作られた順）、`waits[]`（未完の理由）、`stages[]`（`TreeStageView`: `key`、`order`、`state` = `done|current|pending`、`integrate_key`。段の直列順）、`units[]`（`TreeUnitView`: `key`、`stage?`、`kind`、`title`、`status`、`blocked_reason?`、`child_task_id?`、`seq`、宣言順の `depends_on[]`、未完の依存 `waiting_on[]`、前段待ちの `waiting_stage?`。統合 WU と superseded を含む履歴）、`own`（自分の分）、`subtree`（自分と子孫の合計）。`own` / `subtree` は `RollupMetrics`（§3.125.5 の `group_by=depth` と同じ形）で、件数・トークン・定価・quota は和、`cost_usd_complete` は論理積、壁時計は最小の開始と最大の終わりなので、root の `subtree` は各節点の `own` の和と一致する。木の無い task（`[execution.tree] enabled = false` の旧い task を含む）は 1 節点（深さ 1）の木。不明な task は 404 `task_not_found`、知らないクエリ・真偽値でない `root` は 400。`GET /tasks/{id}/execution` の `metrics` は自分の分のまま（互換）。

#### 3.125.11 `POST /tasks/{id}/execution/phase-gate` → 200 `TransitionResult`（管理系）

途中確認中の Task を判定する。本文は `PhaseGateRequest` で、`action`（`PhaseGateAction`: `continue`、`replan`、`withdraw`）が必須。`note` は `continue` では任意の次工程への指示、`replan` では空白以外の文字が必要。応答の `id`、`from`、`to`、`reason` は必須で、`cascaded[]` は既定で空配列。管理トークンが無ければ 401、JSON の構文・型が不正なら 400、空の replan note は 422、不明な Task は 404、Task が `awaiting_human` でなければ 409 `invalid_transition`。クエリは受け付けない。

#### 3.125.12 `POST /tasks/{id}/execution/plan-gate` → 200 `TransitionResult`（管理系。ADR-0079 D8）

root の /3 の計画が人の承認を待っている Task（`blocked` で直前の遷移の reason が `awaiting_plan_approval`。`GET /tasks/{id}/execution` の `phase = awaiting_plan_approval`、`plan_approval`: `PlanApprovalView`〈`plan_id`、`reasons`、`summary`〉）を判定する。承認を求めるのは、計画の採用の時点で決定を含む（`decisions:<key>,…`）・`review: human` の段階がある（`review_human:<stage>`）・上限の `approval_near_limit_ratio`（既定 0.8）以上（`near_limit:<設定名>:<値>/<上限>`。段階数・段階あたりの unit・子 task・見込みの leaf〈leaf + 子 task × 4〉・見込みの木の run）のどれかのとき（root の replan の版にも同じ規則。子の計画は求めない）。本文は `PlanGateRequest`: `action`（`PlanGateAction`: `approve` / `replan` / `withdraw`。`decision` は `action` の別名）が必須、`note` は `approve` では任意（次の run に「計画の承認（ADR-0079 D8）」として渡る）、`replan` では空白以外の文字が必要（planner への指示。2,000 文字まで）。`approve` は `PhaseResume{plan_approve}`（reason `plan_approved`）で unit が起き始める（決定への回答は別。答えの無い決定に依存する unit は待つ）、`replan` は reason `plan_replan` と `ExecutionHintSet{replan: true, source: "human (plan-gate)"}` で次の dispatch が replan の planner run（`max_replans` に数える。新しい版にも同じ承認の規則）、`withdraw` は `Cancel`（subtree に連鎖）。応答の `id`、`from`、`to`、`reason` は必須。管理トークンが無ければ 401、JSON の構文・型が不正（知らない `action`）なら 400、空の replan note・長すぎる note は 422、不明な Task は 404、Task が `awaiting_plan_approval` でなければ 409 `invalid_transition`。承認待ちの Task への `POST /tasks/{id}/answer` も 409。クエリは受け付けない。MCP では `task_plan_gate`（scope `tasks:decide`、`by = mcp:<client_id>`。`tasks:interact` だけの client は呼べない。ADR 2026-11-22-external-llm-discussion-exchange D6）。

`GET /inbox`: 承認待ちの root は `questions` ではなく `attention[]` の `type: "plan_approval"`（`task`〈`actions` に `plan_gate`、`answer` は無い〉、`plan_id`、`plan_version`、`reasons`、`summary`、`stages[]`〈`key`・`title`・`review_human`・`units[]`〉、`decision_ids[]`〈同じ節点の未回答の決定。`decisions[]` の節にも出る〉、`at`）に出る（`counts.attention` に数える）。通知は `plan_approval`（key `plan:<plan_id>:approval`、その計画の決定を 1 通に束ねる。`decision_requested` の `plan:<plan_id>:decisions` は鳴らさない）。承認の要らない root の計画は報告の流れ（`GET /reports`）に `kind: progress` の「計画を採用して進めます: <段階の一覧>」を 1 件残すだけで、通知しない。

#### 3.125.13 決定の要求（ADR-0079 D7）

人への決定の要求（`DecisionRequest`。計画の `decisions`・worker の `result.json` の `decisions`・daemon の `leaf_too_large` / `limit` / `plan_invalid`）の一覧と回答。`[execution.tree] enabled = false`（既定）では決定が作られないので、一覧は空（404 ではない）、回答は 404 になる。効き目（選択肢 → 効き目の表）は ADR-0079 付記「R3a 実装時の逸脱・明確化」。MCP では `decision_list`（scope `tasks:interact`。読むだけ）/ `decision_answer`（scope `tasks:decide`。`tasks:interact` だけの client は答えられない。ADR 2026-11-22-external-llm-discussion-exchange D6、`docs/guides/mcp.md`）。

深さ上限の compound leaf は `[execution.tree] auto_leaf=true`（既定）なら決定を出さず実行する。
計画に紐づく `UnitGateOverridden.action=auto_leaf` と `reason` に理由が残る。実測の compaction / context rollover または
continuation が各設定閾値（既定はともに 2、超過は 3 回目）を超えると、既存 `kind=leaf_too_large` の決定を
`key=auto_leaf_budget:<work_unit_id>:<run_id>` で発行する。`question` に回数・閾値・直近の進捗、`path` に leaf の位置、
`needed_before` に停止対象の leaf key が入る。受信箱の決定として回答待ちになる。
選択肢は `run-as-leaf`（続ける。回答以降を再計数して checkpoint/session を引き継ぐ）、`replan`、`withdraw`。
`auto_leaf=false` は実行前の従来の判断待ちを使う。新しい決定 kind は追加していない。


##### `GET /decisions?open=&root_id=` → 200 `DecisionList`

`items[]` は `DecisionView`（`decision`: `DecisionRequest`、`task_id` = 決定を出した節点、`root_id`、`created_at`、`answered_at?`、`effect?` = 回答済みならその効き目 `DecisionEffect`: `resume` / `raise_once` / `replan` / `atomic` / `withdraw`）。`created_at` 昇順。`open=true` は未回答だけ、`false` は回答済み・取り下げ済みだけ、省略は全件。`root_id` で 1 つの木（root task の id）に絞る。不正な `open` / `root_id` は 400。

##### `GET /tasks/{id}/decisions?open=` → 200 `DecisionList`

その task の subtree（その task が出した決定と、`path` にその task を含む子孫の決定）。不明な Task は 404 `task_not_found`。

##### `POST /decisions/{id}/answer` → 200 `DecisionOutcome`（管理系）

本文は `DecisionAnswerBody`: `option?`（決定の `options[].key` のどれか）、`note?`（2,000 文字まで。依存する仕事の入力に固定の書式で入る）。`kind = choice` の決定だけ `option` を省いて `note` に自由記述で答えられる（記録される `option` は `other`）。1 トランザクションで `DecisionAnswered{by: "human"}`、表の更新、待っていた unit の再評価（`blocked(decision)` → 最後の止めの遷移の `from` で決める戻り先: `pending` / `ready` / `needs_continuation`、kind task の unit は `running`〈子の `done` は次の照合が写す〉。取り下げなら走った後に止めた unit も `cancelled`。ADR-0079 付記 2026-12-09 5.・7.）、効き目の event（replan の依頼 = `ExecutionHintSet{replan: true}`、atomic の run の `self` への答え = `Answered`）を書く。`needed_before: [self]` の取り下げは続けて節点を中止する。応答は `decision`（回答後の `DecisionView`）、`effect`、`resumed[]`（戻した unit の key）、`cancelled[]`（unit の key）、`replan_requested`、`cancelled_task?`。管理トークンが無ければ 401、JSON が不正なら 400、無い id は 404 `decision_not_found`、`open` でない・決定を出した節点が終端なら 409 `decision_not_open`（`decision_status` を添える）、選択肢の外・daemon の決定で `option` 無し・note が長すぎるなら 422。

署名の決定（key `publish-signoff-v<n>`。ADR 2026-11-23-project-observability-publish D3.3）には人だけが答える。主体の規則は
`task_core::publish::is_signoff_actor`（`human:<名前>` で `human:local`〈token の無い構成〉でないもの）で、operator・`mcp:`・`cos:`・接頭辞の無い
`human`・worker の run は 403 `publication_requires_human`（決定の行も event も書かない）。判定は `task_ops::decision::plan_answer`・`plan_revise` の
`signoff_actor` が持ち、CoS の operation `decision.answer`・`decision.revise`（`/cos/operations`）と MCP の `decision_answer`（`ToolError::rejected`、
文は `publication_requires_human` で始まる）も同じ関数を通る。
人の HTTP の回答で `sign` を選ぶと、回答の前に `crate::publish::check_before_sign` が manifest を検査する: 問いに manifest の name と sha256 が
1 回ずつ無い、または検査の違反があれば 422 `publish_manifest_invalid`（違反は `violations[]`〈`ManifestViolation`: `rule`・`code`・`path`・`detail`〉）、
file の今の byte 列の sha256 が問いの sha256 と違えば 409 `publish_manifest_stale`（`current_sha256` を添える）。`reject` の回答は検査しない。
署名は記録だけで、Celeris は外へ何も送らない（D3.5）。

##### `POST /decisions/{id}/withdraw` → 200 `DecisionOutcome`（管理系）

人が決定を取り下げる（`DecisionWithdrawn`）。本文は省略可能な `DecisionWithdrawBody`（`reason?`）。効き目は選択肢の `withdraw` と同じ（止めていた unit〈`needed_before` の unit・`stage:<key>` の unit・その決定を `needs_decisions` に持つ unit〉と、それに依存する未着手の unit を `cancelled`。`needed_before: [self]` なら節点を中止）。`open` でなければ 409、無い id は 404。

##### `POST /decisions/{id}/revise` → 200 `DecisionOutcome`（管理系）

回答済みの `choice` の決定の答えを変える（新しい `DecisionAnswered`。最後の回答が有効）。本文は `DecisionAnswerBody`。これから作られる子・これから走る leaf は新しい答えを読む。既に作られた非終端の子は作り直さず、node のコメント（人を起こさない）で新しい答えを届け、応答の `notified_children[]` に並ぶ。未回答・取り下げ済み・daemon の決定（回答の時点で効き目を当てたもの）は 409。

署名の決定（`publish-signoff-v<n>`）の答えの改めも answer と同じ: 人以外は 403 `publication_requires_human`（`plan_revise` の `signoff_actor`。
CoS の operation `decision.revise` も同じ）、人の `sign` は `check_before_sign` で 422 `publish_manifest_invalid`・409 `publish_manifest_stale`。

##### `GET /inbox` の `decisions` と `counts.decisions`

受信箱に `decisions[]`（`DecisionInboxItem`: `id`、`key`、`kind`、`task_id`、`root_id`、`path`〈パンくず〉、`question`、`options`、`recommended`、`cost_of_reversal`、`cost_note?`、`needed_before`、`origin`、`created_at`、`age_secs`）と `counts.decisions` が付く。未回答で、決定を出した節点が終端でないものだけ（古い順）。`GET /daemon` の `snapshot.decisions_open` は同じ件数（API が応答を組むときに埋める）。

#### 3.125.14 案件の詳細と編集の現行の形（§3.47・§3.48 への追加。ADR-0079 D13 / ADR-0072 F6）

##### `GET /projects/{id}?include_frozen=` → 200 `ProjectDetail`

案件詳細。`project`（`Project`）、`milestones[]`（`MilestoneView`）、`tasks[]`（`ProjectTaskView`）は必須で、`repos[]`（`ProjectRepo`）は既定で空配列。

**ADR-0079 D13 / U-R8: 途中目標は凍結した履歴**。既定（`include_frozen` 省略・`false`）では `milestones` は空配列で、`project_plan` も出ない。`milestones_frozen`（`u32`、既定 0）はこの案件の途中目標の行の数（隠していても数える。GUI の「以前の途中目標 N 件」用）。`milestones_frozen_open`（`u32`、既定 0、ADR-0079 R6-4）はそのうち終端（`reached` / `redesigned` / `cancelled`）でないまま凍結した行の数。`?include_frozen=true` のときだけ全行を読み取り専用で返し（`MilestoneView`: 秘書のレビューの返事と提案を添えたもの）、案件計画の版があれば `project_plan`（`ProjectPlanDagView`: `nodes[]`〈`PlanDagNode`〉が必須、`current_version` と `pending`〈`PlanDagProposal`〉は省略可能）も返す。行は消さず状態も変えない（書き込みの入口は §3.125.8 の 410）。真偽値でない `include_frozen` と知らないクエリは 400。

`tasks[]` の各行には `is_root_task`（`boolean`、既定 `false`。`task_core::is_root_task`: 案件直下〈`parent_id` なし〉・木の子〈`tree.parent_unit`〉でない・対話でも裏方〈`support_kind`〉でもない）が付く。案件ページの root task の一覧はこれで絞る。`root_totals`（`ProjectRootTotals`。ADR-0079 D11）は同じ述語の root task の `root_tasks`（数）、`by_status`（状態ごとの数。0 件の状態は出ない）、`totals`（root task ごとの subtree の roll-up の和。`RollupMetrics`。run・reviewer の run・トークン・定価・leaf・未回答の決定・壁時計。**quota は数えない**〈events を読まない。quota は `task-tree` と `metrics/execution` で見る〉）。範囲は `tasks[]` と同じ上限（2,000 件）。`project.auto_advance` は `boolean` で常に読める（R5a からは書けず、読まない列）。`project.slug` は知識ベースでのこの案件の置き場 `projects/<slug>/`（ADR-0047。作るときに題名 → primary リポジトリの名前 → id の末尾から決まり、案件の間で一意）。管理トークンは不要。不明な案件は 404。

##### `PATCH /projects/{id}` → 200 `Project`（管理系）

本文は `ProjectPatchBody`。`auto_advance` は **ADR-0079 D13 で廃止**: 値が `true` でも `false` でも（他の欄と一緒でも）422 `validation`（`field: "auto_advance"`。列 `projects.auto_advance` は残すが書かない・読まない）。同じ本文には `status` と `workspace` も指定できる。`slug?: string` は知識ベースの置き場 `projects/<slug>/` の slug を変える（小文字の `[a-z0-9-]`、1〜64 文字、先頭・末尾・連続の `-` と案件 ID の形は不可 → 422。他の案件が使っていれば 409 `project_slug_in_use`）。**KB のディレクトリは動かさない**（`projects/<旧>/` は人が動かす）。`title?: string` は案件の名前、`request?: string` は案件の説明（依頼文。GUI の「依頼文」）を変える（ADR-0072P3。前後の空白を除いて保存し、空は 422、`title` は 200 文字・`request` は 20,000 文字まで）。値が変わった欄だけを書き、管理系のログに `op = "project_updated"` と変えた欄の名前を残す（案件には events の列が無い）。説明を変えても CoS への再依頼にはならない。管理トークンが無ければ 401、JSON の構文・型が不正なら 400、空の変更指定や許されない状態変更は 422、不明な案件は 404。クエリは受け付けない。

#### 3.125.15 `POST /tasks` の `stages_hint`（ADR-0079 D12）

`NewTaskSpec.stages_hint?: StageHint[]`（`{title: string, scope?: string}`。未知の欄は 400）。人（API・CLI）と CoS（`create_task.stages_hint`）が名指しした段階の名前と範囲で、そのまま `Task.routing.stages_hint` に入り、root の planner への入力になる（構造の強制ではない。子は継がない）。16 件まで、`title` は空白以外の 1〜120 文字、`scope` は 2,000 文字まで（違反は 422）。省略時は空で、`routing` の JSON にも出ない。


### 3.126 §2 の追加 route

以下は §2 の一覧にある route のうち、上の節に独立した説明が無かったもの。
読み取りは通常の認証、管理系は `token_file` が無くても bearer token を要求する。

#### 3.126.1 `GET /tasks/{id}/routing` → 200 `TaskRoutingView`

`task_id`、`assignee`、`routing`、`runs[]` を返す。run ごとの routing 監査はイベントから組み立てる。
クエリは受け付けず、不明な task は 404 `task_not_found`。`routing.rs` を参照。

#### 3.126.2 `POST /tasks/{id}/rereview` → 200 `TransitionResult`（管理系）

省略可能な `ReopenBody.expected_status` を受け付ける。reviewer 条件を持つ通常の task の
最終レビューをやり直す。`failed` の場合は直前の実装 run が成功し、最終レビューの不合格だけが
失敗の理由である必要がある。例外として、reviewing で再同期が上限で止まっている task は reviewer 条件の有無・
support task を問わず受け付け、遷移せずに event `review_resync_resumed` を残す
（ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse D4）。不明な task は 404、状態競合は 409、対象外は 422。

#### 3.126.3 `PUT /clusters/{id}/settings` → 200 `ClusterSettingsView`（管理系）

本文 `ClusterSettingsPutBody.work_dir` は絶対パス・`~`・`~/…` のいずれか。
`null` または省略で DB の上書きを消す。応答は `cluster_id`、`work_dir`、`updated_at`。
不明な cluster は 404、不正な path は 422。クエリは受け付けない。

`local` は予約 id で、`PUT /clusters/local/settings`（§3.126.23）に当たる（静的な route が優先される）。

#### 3.126.4 `GET /projects/{id}/docs/maintenance` → 200 JSON

案件の文書リポジトリの `audit`、`proposal`、`policy`、`saved_report` を返す。
文書の根が使えない場合は Problem を返す。クエリは受け付けない。

#### 3.126.5 `POST /projects/{id}/docs/maintenance` → 200 JSON（管理系）

本文は `op` で区別する `MaintenanceAction`。`audit` は監査と提案、`adopt` は `policy`、
`approve` と `apply` は `plan` が必要。応答は順に `{audit,proposal}`、`{policy}`、
`{approved,plan}`、`{sha,worktree,merged,task_id}`。適用は隔離 worktree に置き、
検証用 task を作る。クエリは受け付けず、実行できなければ 409 `docs_maintenance`。

#### 3.126.6 `GET /metrics/scratch` → 200 `ScratchStatus`

直近の daemon snapshot の `scratch` をそのまま返す。未公開または shared build cache が
無効なら 404 `scratch_unavailable`。クエリは受け付けない。

#### 3.126.7 `GET /tasks/{id}/browser/policy` → 200 `{policy}`

保存した `BrowserTaskPolicy`（無ければ `null`）を返す。不明な task は 404。
クエリは受け付けず、応答は `Cache-Control: no-store`。

#### 3.126.8 `PUT /tasks/{id}/browser/policy` → 200 `{updated: true}`（管理系）

本文は `BrowserTaskPolicy` の JSON。型や内容が不正なら 422 `browser_body_invalid`、
状態が変更を許さなければ 409 `browser_policy_state`。クエリは受け付けない。

#### 3.126.9 `GET /browser/identities` → 200 `{identities: IdentityView[]}`

`project_id` クエリが必須で、欠落・余分なクエリは 400 `identity_query_invalid`。
封緘した state は返さず metadata だけを返す。封緘の設定が無ければ 503 `identity_unavailable`。

#### 3.126.10 `POST /browser/identities` → 201 `{identity: IdentityView}`（管理系）

本文 `IdentityRegisterInput` は `identity_id`、`project_id`、`origin`、`demand_confirmed_by`、
`state` と任意の `ttl_secs`。需要を確認した人が無ければ拒否する。本文不正は 400
`identity_body_invalid`。state は封緘して保存し、応答には含めない。

#### 3.126.11 `DELETE /browser/identities/{id}` → 200 `{identity: IdentityView}`（管理系）

対象を削除し、削除後の metadata を返す。不明な id は 404 `identity_not_found`。

#### 3.126.12 `POST /browser/identities/{id}/revoke` → 200 `{identity: IdentityView}`（管理系）

対象を失効させ、失効後の metadata を返す。不明な id は 404 `identity_not_found`。

#### 3.126.13 `POST /browser/identities/{id}/restore` → 204（管理系）

本文は `project_id`、`origin`、任意の `session_id`。稼働中の隔離 session とその場の
attestation が一致した場合だけ、開封した state を controller に渡す。条件を満たさなければ
403 `isolation_required` などの固定コードで拒否し、平文は返さない。

#### 3.126.14 `POST /tasks/{id}/browser/live/{run}/{session}/grant` → 200 `GrantResponse`

本文は GUI 署名の `{assertion}`。閲覧を許可すると `{grant_id,expires_at,frames_available,live_reason}` を返す。
通常の bearer に加えて署名と owner session を検証する。
`frames_available` は同じ task/run に結び付いた session に揮発 frame slot がある場合 `true`。
無い場合 `live_reason` は `launcher_protocol_no_live_frames`。frame 本体はこの応答に含めない。

#### 3.126.15 `POST /tasks/{id}/browser/live/{run}/{session}/check` → 200 `CheckResponse`

本文は `{assertion,grant_id}`。閲覧可能なら `{connected:true}`。同じ許可条件を毎回検証する。

#### 3.126.16 `POST /tasks/{id}/browser/live/{run}/{session}/read` → 200 `ReadResponse`

本文は `{assertion,grant_id}`、クエリは任意の `after`。`plan` と `events[]` を返す。
許可と session を検証してから最大 1,000 件を読む。

#### 3.126.17 `POST /tasks/{id}/browser/live/{run}/{session}/events` → 200 `EventResponse`

daemon bearer が使う。本文は `kind` が `status` / `tabs` / `url` / `console` の
イベント。run が稼働中であることを確認し、秘密を除去して記録した `seq` を返す。

#### 3.126.18 browser control の 6 route

`{run}` と `{session}` は稼働中 browser session を指定する。人の変更系は GUI 署名の
assertion で owner session を確認し、worker の route は daemon bearer を要求する。

| route | 成功時の応答 | 本文・要点 |
|---|---|---|
| `GET /tasks/{id}/browser/control/{run}/{session}` | 200 `ControlStatus` | worker が phase・version・lease・操作可能状態を読む |
| `POST /tasks/{id}/browser/control/{run}/{session}` | 200 `ControlOutcome` | `assertion`、`command`（pause / takeover / renew / resume / stop）、`expected_version`、`idempotency_key` |
| `POST /tasks/{id}/browser/control/{run}/{session}/disconnect` | 200 `ControlStatus` | `{assertion}`。人の接続を切る |
| `POST /tasks/{id}/browser/control/{run}/{session}/agent/begin` | 200 `ControlStatus` | worker が操作開始を記録する |
| `POST /tasks/{id}/browser/control/{run}/{session}/agent/end` | 200 `ControlStatus` | worker が操作終了を記録する |
| `POST /tasks/{id}/browser/control/{run}/{session}/auth-section` | 200 `ControlStatus` | worker が `{active?: boolean}` で認証区間を始める・終える。既定 `true` |

署名や bearer が使えない構成は 403、状態や版の競合は 409、本文の不正は 422 を返す。

#### 3.126.19 `GET /tasks/{id}/work-units/{wu_id}/check-log` → 200 `WorkUnitCheckLog`

段の統合（統合 WU）は worker の run を持たず、daemon が merge の後に検査（unit の checks と workspace.toml の check）を
流す。検査 1 件ごとに event `integration_check_started`（`work_unit_id`・`key`・`index`（0 始まり）・`total`・`cmd`・
`log_path`・`started_at`）と `integration_check_finished`（`pass`・`exit`・`timed_out`・`duration_ms`。所要時間は
timeout の再実行・merge-base の修復を含む）が残り、stdout と stderr は出た順に
`<workspace_root>/<task_id>/integration-checks/<wu_key>/<started_ms>-<index>.log`（repo の作業ツリーの外）へ逐次書かれる
（1 件 8 MiB で切り、その旨を 1 行残す）。

葉の WU の受け入れ検査（`spec.checks`）も worker の run の外で daemon が流す（ADR-0040 付記 2026-10-04 D3）。同じ形の
 event `work_unit_check_started` / `work_unit_check_finished`（上の欄に、検査を起こした worker run の `run_id` を足したもの）
が残り、出力は `<workspace_root>/<task_id>/work-unit-checks/<wu_key>/<started_ms>-<index>.log` へ逐次書かれる。
この保存先は repo の作業ツリー外にある。live 引き継ぎで draining
になった旧 instance は検査を始めず（途中の検査は止め）、event `work_unit_checks_handed_off`（`work_unit_id`・`key`・
`run_id`）を残す。新しい active instance が `runs/<run_id>/result.json` から確定し直して検査を始める（状態は変えない event）。

この route は `{wu_id}` の最後の `integration_check_started` または `work_unit_check_started`（`index` 指定ならその index の
最後のもの）のログの末尾を返す。
path は event の `log_path` から引き、要求からは受け取らない。

- クエリ: `index`（任意。検査の番号）、`bytes`（任意。既定 16384、1〜65536 に丸める）。
- 応答: `work_unit_id`・`key`・`index`・`total`・`cmd`・`started_at`・`running`（終了の event がまだ無い）・`pass?`・
  `exit?`・`duration_ms?`・`size`（ログの大きさ。まだ無ければ 0）・`truncated`（前を切った）・`tail`（UTF-8 の境界で切る）。
- その WU に検査の開始が無ければ 404 `file_not_found`、不明な task は 404 `task_not_found`。
- GUI は task 詳細の WU の行で `check_progress.current` があるときにこれを数秒おきに読む。

#### 3.126.20 `GET /routing/stages` → 200 `RoutingStageList`

ADR 2026-10-11-llm-source-model-routing-evaluation D3。段階表（`routing_stage`）と根拠表（`routing_evidence`）に現れる
genre×harness の組を `(genre, harness_id)` 順に返す。段階表に行が無い組は `stage = "shadow"`・`since` 無し。
`evidence_version` は段階を決めたときの版、`latest_evidence_version` は根拠表の最新版、`last_change` は直近の
`routing_stage_changed`（記録した `task_id`・`ts`・`from`・`to`・`reason`・`window`・`actor`）。クエリは `genre` と
`harness_id`（どちらも任意の完全一致）だけで、他のキーは 400。DB は読み取り専用の別接続で読む。

#### 3.126.21 `POST /routing/stages` → 200 `RoutingStageView`

人の段階変更。本文は `RoutingStageChangeBody`（`task_id`・`genre`・`harness_id`・`stage`（`shadow` | `enforce`）・`reason`。
未知の欄は 400）。`task_id` は `routing_stage_changed` を記録する task（受信箱の承認の対象の task など）で、不明なら 404。
`reason` が空白だけなら 422。`enforce` は根拠表の最新版に D1 の「根拠が立つ」行（`n >= 24` かつ Wilson 下限
`pass_lower >= 0.5`）が 1 行以上要り、無ければ 409 `routing_evidence_insufficient`。actor は常に `human`
（`enforce` から `shadow` へ自動で戻すのは daemon の guardrail）。CoS の operation からは呼べない（人だけ）。
クエリは受け付けない。

#### 3.126.22 `GET /routing/evidence` → 200 `RoutingEvidenceList`

組ごとの最新版の根拠表（`groups[]`: `genre`・`harness_id`・`evidence_version`・`rows[]`）。行は
`harness_version`・`source_id`・`model_id`・`n`・`pass`・`pass_lower`・`pass_upper`（Wilson 95% 区間）・`wall_p90_s`・
`usd_per_pass`・`quota_per_run`・`timeout_rate` と、D1 を満たすかの `qualifies`。行の無い組は出さない。
クエリは `genre` と `harness_id` だけ。

#### 3.126.23 `PUT /clusters/local/settings` → 200 `LocalMachineView`（管理系）

ADR 2026-10-14-local-machine-settings D4/D5。ローカルマシンの store の上書き（`local_settings`）を**全置換**する。
`token_file` 未設定でも 401（`require_admin`）。本文 `LocalSettingsPutBody`: `workspace_root`（絶対 path か `~`/`~/…`）と
`max_concurrency`（1..=256）。`null` または省略の欄は上書きを消し、設定ファイルの値に戻る（全欄が消えれば行を削除）。
未知の欄は 400。設定ファイルは書き換えない。応答は変更後の `LocalMachineView`（§3.23 の `local` と同じ）。

検証（失敗は 422 `validation`。`errors[].field` は `"workspace_root"` / `"max_concurrency"`、両方が悪ければ 2 件）:

1. `~` / `~/…` は daemon の `$HOME` で展開し、展開後が絶対 path であること。`..` を含まないこと。
2. 保護 path と**同じか、その中か、それを含む**なら拒否: DB の file とその dir、`[selfdeploy] releases_dir`、
   `~/.config/systemd`・`~/.local/celeris/releases`・`~/.config/celeris`（db_guard と同じ定義
   `task_core::local_machine::HOST_PROTECTED_HOME_DIRS`）、`/local/celeris/state/releases`、設定ファイルのある dir。
   `/` と `$HOME` そのものも拒否。照合は canonicalize 後の path（symlink 経由のすり抜けを防ぐ）で、dir を作る前と後の両方で見る。
3. `create_dir_all` でき、一時 file を作って消せること。
4. `max_concurrency` は 1..=256 の整数。

監査: 書き込みと同じ transaction で `local_settings_events`（追記専用）に before/after を 1 行（actor `admin`）。
CoS の `local.settings_put` は `cluster.settings_put` と同じ `OperationAudit` の経路で、`cos_operations` にも残る
（target は `local` / `local`）。書いた後に `AdminRequest::LocalSettingsChanged` を admin チャネルに送る（返事は待たない）。
`workspace_root` の変更は新しい task の足回りだけに効き（`apply = "new_tasks"`）、`max_concurrency` は次の tick から
（`apply = "next_tick"`）。クエリは受け付けない。

#### 3.126.24 `POST /tasks/{id}/work-units/{wu_id}/retry` → 200 `UnitRetryResult`（管理系）

ADR 2026-12-16-blocked-infra-unit-retry。木の子 task が基盤の失敗で終わり、自動のやり直しも終わって `blocked(infra)` になった
kind task の unit を、人がやり直す。`{id}` は計画を持つ親の task、`{wu_id}` は `ExecutionWorkUnitView.id`。クエリは受け付けない。

- 本文（省略可）`UnitRetryBody`: `expected_child_task_id?`（画面で見た unit の子 task の id。今の子と違えば 409）。未知の欄は 400。
- 応答 `UnitRetryResult`: `task_id`・`work_unit_id`・`unit_key`・`action`・`child_task_id`（これから走る子）・`previous_child_task_id`
  （失敗していた子）。unit は `running` になっている。`action` は server が子の events から決める。

| `action` | いつ | すること |
|---|---|---|
| `rereview` | 子が reviewer に判定されずに終わり、rereview できる | 同じ子を `reviewing` に戻す。worker の run は起きない。`child_task_id` は `previous_child_task_id` と同じ |
| `recreate` | それ以外の失敗 | 同じ unit から新しい子 task を 1 つ作る（attempt + 1、同じ基点）。元の子と branch は残る |

- 404: `task_not_found`、`work_unit_not_found`（その task の unit でない id を含む）。
- 409 `invalid_transition`（何も書かない。`detail` に理由）: unit が `blocked(infra)` でない（もうやり直された・計画が替わった）、
  `expected_child_task_id` が違う、子が `failed` でない（直接 rereview・reopen された）、親が終端、計画の承認・途中確認・段階の人の
  review を待っている、計画の作り直しを待っている、unit が待つ決定に答えが無い、読んだ後に状態が変わった。同時に届いた 2 つの要求は
  片方だけが通り、子は 1 つしか増えない。
- 422 `validation`: unit の今の定義から子 task を組み立てられない。
- 自動の上限との関係: 人のやり直しは自動のやり直しの回数に数えない。一度 `blocked(infra)` になった unit の子がまた基盤の失敗で
  終わると、自動ではやり直さずに `blocked(infra)` に戻し、障害通知を 1 件出す（計画の版が替わると数え直す）。
- 子 task を直接 rereview・reopen しても、unit は次の tick で `running` に戻り、子が `done` になれば `done` になる。

### 3.127 モデル catalog（ADR 2026-10-06 D4 / D5）

利用可能モデルは daemon が定期的（`[model_catalog] refresh_interval_seconds`、既定 3600、`0` で無効）に発見して
SQLite の catalog に残す。発見は決定的な HTTP・コマンド実行だけで、LLM は呼ばない。`source` は
`claude-oauth`・`codex-oauth`・`opencode-go`・`openai-compatible:<id>`。取得に失敗した source は catalog を変えず、
失敗だけを `last_discovery` に残す（消えたと誤認しない）。今回見えなかった既存のモデルは行を残して `available = false`。
追加・消失・復活は event `model_catalog_changed`（`source`・`added[]`・`removed[]`・`restored[]`）に追記する
（task に属さないので、nil ULID の疑似 task の列）。

#### 3.127.1 `GET /llm/models` → 200 `ModelCatalogView`

通常の読み取り認証。クエリは受け付けない。

```json
{"items": [{"source": "opencode-go", "model_id": "glm-5", "display_name": null, "available": true,
            "first_seen": "2026-10-06T00:00:00Z", "last_seen": "2026-10-06T01:00:00Z", "capabilities": {},
            "override": {"disabled": false, "tier": "cheap", "alias": null, "note": null}}],
 "last_discovery": [{"source": "opencode-go", "at": "2026-10-06T01:00:00Z", "ok": true, "error": null, "count": 12}]}
```

- `items` は `source`・`model_id` の昇順。`override` は人の上書き（無ければ `null`）。
- `last_discovery` は source ごとの最後の発見（`ok = false` なら `error` に理由。`count` は成功時の件数）。

#### 3.127.2 `PUT` / `DELETE /llm/models/{source}/{model_id}/override`

管理系（bearer 必須）。`PUT` の本文 `{disabled?, tier?, alias?, note?}`（`tier` は `frontier|standard|cheap`）を
置き換えで保存し、200 で `ModelCatalogItem` を返す。catalog に無いモデルにも置ける（その場合 `available = false` の行で返る）。
`disabled = true` か catalog で `available = false` のモデルの deployment は routing の候補から外れる
（`celeris::config::apply_model_catalog`）。上書きは自動の発見では書き換わらない。不明な `source`・不正な `tier` は 400。
`model_id` に `/` を含むものは `%2F` で符号化する。`DELETE` は 204、上書きが無ければ 404 `model_override_not_found`。

#### 3.127.3 `POST /llm/models/discover` → 202 `DiscoverResponse`

管理系。本文 `{source?}`（省略で全 source）。daemon が発見の係を渡していれば同期に走らせ、
`{"results": [{"source", "ok", "count", "error", "delta": {"source", "added", "removed", "restored"}}], "unavailable": false}`
を返す。係が無い process（試験・standby 等）では `{"results": [], "unavailable": true}`。不明な `source` は 400。
`celerisctl models list|discover [--source S]` が同じ API を呼ぶ。

#### 3.127.4 model assignment API（削除）

旧 `model_assignments` の model 別 role assignment API は削除した。source × model の選択は `llm_route` と
config の route 宣言で行う。


### 3.128 CoS チャット: スレッド・メッセージ・run・添付（ADR 2026-10-05-cos-chat-home D2）

§2 の 178〜195。パスは `/api/v1` から。閲覧は既存の認証（Bearer / Host）、書込みは管理権限。型は `ChatThread`・`ChatMessage`・`ChatRun`・`ChatAttachment`・`ChatCard`・`ChatEvent` と各 request/response（§6、`api-v1.schema.json` の `$defs`）。設計の正本は [ADR 2026-10-05](../../../agent-docs/adr/2026-10-05-cos-chat-home.md) D2。

MCP の console_instruct は 2026-10-08 の人の決定で legacy facade から独立した。
通常の human スレッドに queue し、thread_id を返す（引数・返信は [MCP ガイド §5](../../../docs/guides/mcp.md)）。
REST の旧 Console エンドポイントは 2026-11-17 に消した（ADR 2026-11-17-console-deprecated-api-aider-removal D1）。

| 事項 | 決め |
|---|---|
| 時刻・id | 時刻は RFC3339 UTC、id は文字列（SSE cursor も文字列） |
| 未知フィールド | 書込みで 400、型・内容不正は 422 |
| エラー | `application/problem+json`（§1.5）。状態・冪等 key 不一致は 409、容量超過は 413、queue 上限は 429 |
| 冪等 | スレッドは `client_thread_id`（再送は 200）、発言は `client_message_id`（同じ本文・添付・mode なら同じ応答、違えば 409）、upload は `client_upload_id`（同じ key と bytes なら 200、違えば 409）。再送で新しい run を増やさない |
| 上限 | 本文 64 KiB（UTF-8）。空白だけの本文は添付がある場合だけ可。1 発言 10 添付。thread あたりの queue 100 件。題名 200 字。一覧は最大 100 件、メッセージは最大 200 件、event は最大 500 件 |
| 添付 | 1 ファイル 25 MiB、1 発言 100 MiB、保存先の総量 10 GiB（超過は 413）。発言に参照されない upload は 24 時間後に掃除し、参照が外れた添付は 30 日後に掃除する。`sha256` で内容を識別する |
| 配信の順序 | 人の発言は受信 transaction で即保存し、`seq` の順に一つずつ run へ渡す。稼働中の run に新発言は混ぜない（`mode=interrupt` だけが停止を要求して次の入力にする） |
| 停止 | `stop` は run の停止を要求し、確認してから `stopped` にする。停止は `queue_paused=true` にして次を自動起動しない。`resume-queue` か `resume_queue=true` の送信で再開 |
| 履歴 | `messages` の応答の `snapshot_event_id` と同じ read transaction の値。そこから SSE を `after` で継げば取りこぼさない |
| run 本体 | run の起動・継続・CoS の処理は次の段（cos-run）。本段では `POST …/messages` は run_id を null で返し、状態遷移だけを試せる。CoS 無効時の 503 判定は cos-run の段で入れる |

| メソッド・endpoint | 入力（JSON / query） | 成功 |
|---|---|---|
| GET `/chat/threads` | `q`、`status=open`、`before`、`limit`（既定 50） | 200 `ChatThreadListResponse` |
| POST `/chat/threads` | `{"title","project_id","client_thread_id"}` | 201 `ChatThreadResponse` |
| GET `/chat/threads/{t}` | なし | 200 `ChatThreadDetailResponse` |
| PATCH `/chat/threads/{t}` | `{"title"?,"status"?,"expected_revision"}`（title と status の少なくとも一方） | 200 `ChatThreadResponse`。queue や run が残る archive は 409 |
| GET `/chat/threads/{t}/messages` | `before_seq`、`after_seq`（両方は不可）、`limit` | 200 `ChatMessageListResponse`（seq 昇順）。CoS の返事に添付された要約（`discussion/summary/<name>.json`）・案（`strategy/<id>/v<n>.json`）の引用は `ChatMessage.citations`（`ChatCitationView {path, citation{thread_id,message_id,revision,sha256}, state}`）。`state`（`current`・`edited`・`retracted`・`missing`）は保存せず、引いた発言の今の revision・本文・撤回から返すたびに導く。SSE の `message` event（replay を含む）も同じ（ADR 2026-11-21-chat-discussion-mode D6） |
| POST `/chat/threads/{t}/messages` | `{"client_message_id","text","attachment_ids","reply_to_id","mode":"queue\|interrupt","resume_queue","discussion_mode"?:"discuss\|propose\|execute"}` | 202 `ChatPostMessageResponse`（`run_id`・`queue_position`）。`discussion_mode` は任意。`discuss`・`propose` だけを `metadata_json` と `ChatMessage.discussion_mode` に記録し、省略と `execute` は何も書かない（今と同じ）。3 語の外は 422（ADR 2026-11-21-chat-discussion-mode D1.1） |
| POST `/chat/threads/{t}/relays` | `{client_message_id, text, said_at, task_ids?, expires_at?, discussion_mode?}` | operator principal のみ。202 `ChatPostMessageResponse`。原文・発言時刻・範囲を保存。`discussion_mode` は人が選んだ mode をそのまま運ぶ（messages と同じ記録） |
| POST `/chat/threads/{t}/forwards` | `{client_message_id, message_id, task_ids?, expires_at?, grant_id?}` | CoS operation `chat.relay_forward` のみ（直接の呼び出しは 403 `chat_forward_cos_only`）。統括スレッドの人の発言 `message_id` の原文と時刻を案件スレッド `{t}` へ取り次ぐ（`relay.relayed_by = cos:<統括スレッド id>`、`relay.source`）。`grant_id` が無ければ task 1〜20 件と期限が必須。`grant_id`（global か `{t}` の案件の台帳の、範囲が global か案件全体の生きた許可で、元の根拠が `message_id` の人の発言）があれば task と期限を省け、`relay.grant_id` に残る。別の発言に `grant_id` を付けると 422。grant の付いた取り次ぎは `instructed_by` にならず（422 `cos_instruction_invalid`。CoS は grant の id を根拠に挙げる）、許可が取り消し・期限切れになると案件 CoS の prompt の一覧から外れる（ADR 2026-11-11-cos-standing-context D4）。202 `ChatPostMessageResponse`（ADR 2026-10-28-single-human-window-general-cos D3） |
| POST `/chat/threads/{t}/proposals` | `{client_message_id, text, task_ids, expires_at}` | CoS operation `chat.proposal_forward` のみ（直接の呼び出しは 403 `chat_proposal_cos_only`）。統括スレッドの run が自分の提案を案件スレッド `{t}` へ `role=system`・`state=queued` の入力として置く。本文の先頭に Rust が「【統括 CoS の提案（人の指示ではない）】」を付け、`cos_proposal{proposed_by=cos:<統括スレッド id>, from_thread_id, run_id, operation_id, task_ids, expires_at}` を記録する。`instructed_by` には引けない（422 `cos_instruction_invalid`）。task 1〜20 件と期限が必須。200 `ChatMessageResponse`（ADR 2026-11-04-project-controller §A4） |
| DELETE `/chat/threads/{t}/messages/{m}` | なし | 200 `ChatMessageResponse`（`state=cancelled`）。queued の人の発言だけ可、開始済みは 409 |
| PATCH `/chat/threads/{t}/messages/{m}` | `{"text","expected_revision"}`（未知の欄は 400） | 200 `ChatMessageResponse`（`revision` が 1 増え、`edited{by,at}` が付く）。書けるのは `Principal::Human` で、その `human:<name>` が発言の `author` のときだけ。operator・MCP・CoS・別の人・relay の発言・`assistant`・`system` は 403 `chat_message_edit_forbidden`（MCP の token の書き込みは guard が先に 403 `forbidden`、CoS run credential の直接の書き込みは 422 `cos_audit_context_required`。`/cos/operations` の allowlist に無い）。`running`・`cancelled`・撤回済みと `expected_revision` の不一致は 409 `chat_conflict`。`queued` は編集できる。本文の上限・空の規則は POST と同じ、同じ本文は 422。mode は変えず、`human_epoch` を上げない。前の本文は同じ transaction で `chat_events` の `message_revised` に残り、続けて `message` event が流れる。発言の seq が要約の `summary_through_seq` 以下なら要約と cursor を空に戻し（前の要約は event の `checkpoint_reset`）、live の CoS session の `delivered_through_seq` 以下なら session を retire する（ADR 2026-11-21-chat-discussion-mode D5） |
| POST `/chat/threads/{t}/messages/{m}/retract` | `{"expected_revision","reason"}`（`reason` は 500 文字まで、空でよい） | 200 `ChatMessageResponse`（`text` は空、`retracted{by,at,reason}`）。届いた発言（`completed`・`failed`・`interrupted`）だけ。`queued` は 409（DELETE で取り消す）。権限・409・event・要約と session の扱いは PATCH と同じ。撤回した本文は履歴検索（`GET /chat/threads?q=`）に出ない。添付の参照は残す |
| GET `/chat/threads/{t}/messages/{m}/revisions` | なし | 200 `ChatEventListResponse`（`type=message_revised` の event、古い順、`next_cursor` は null）。読む権限は thread の読み出しと同じ |
| POST `/chat/threads/{t}/exchange/shares` | `{"message_ids":[…],"scope":"selected_excerpt\|summary","include_confidential"?,"expires_at"}`（`message_ids` は 1〜200 件の重ならない id、`expires_at` は今より後で 30 日以内。未知の欄は 400） | 201 `ChatExchangeShareResponse {share_id, revoked:false}`。`project` の thread だけ（他は 422 `thread_kind_not_project`）。撤回済みの発言は 422 `exchange_invalid`、秘密の形を含む発言は 422 `exchange_secret`。operator・MCP・CoS・認証無しは 403 `exchange_forbidden`（MCP・CoS の書き込みは middleware が先に拒む）。記録は `chat_events` の `exchange_shared`（`by` は呼んだ人） |
| POST `/chat/threads/{t}/exchange/shares/{share_id}/revoke` | なし | 200 `ChatExchangeShareResponse {share_id, revoked:true}`。無い共有は 404、取り消し済みは 409。主体の制限は共有と同じ |
| GET `/chat/threads/{t}/exchange/export` | `format=json\|markdown`（既定 `json`）、`share_id`（1 つの共有に絞る）、`after_seq`、`limit`（既定 50、上限 200） | 200。`application/json` か `text/markdown` の `celeris.discussion-snapshot/1`（ADR 2026-11-22-external-llm-discussion-exchange D1.4）。共有の有効な発言だけで、撤回・共有の後の編集は `omitted`。本文の秘密の形は `[masked]`。要約・戦略の文書（`ExchangeDocument`）はまだ出さない。人の token だけ（他は 403 `exchange_forbidden`）。記録は作らない |
| POST `/chat/threads/{t}/exchange/imports` | `{"format":"json\|markdown","client_message_id","envelope"?,"content"?}`（`json` は `envelope`、`markdown` は `content` に front matter と本文の全文。`actor`・`consent`・`approval` を書いた文書は 422） | 新しい発言は 201、同じ `client_message_id` と本文は 200 `duplicate:true`（`ChatExchangeImportResponse`）。違う本文は 409 `R7:idempotency_conflict`。別案件の envelope・秘密・注入文で `discussion`・`proposed` から進めない状態・上限超えは 422。発言は `role=user`・author は呼んだ人・`discussion_mode=discuss`・`metadata_json.exchange`。人の token だけ（他は 403 `exchange_forbidden`） |
| POST `/chat/threads/{t}/messages/{m}/review` | `{"verdict":"adopt\|reject\|comment","expected_revision","sha256","attachment"?,"note"?,"client_message_id"?}`（未知の欄は 400） | 202 `ChatPostMessageResponse`。人の token だけ（§3.135.2） |
| POST `/chat/threads/{t}/stop` | `{"run_id"}` | 202 `ChatStopResponse`。終端への再送は 200、現在の run と違えば 409 |
| POST `/chat/threads/{t}/resume-queue` | `{"expected_revision"}` | 200 `ChatThreadResponse` |
| GET `/chat/threads/{t}/runs` | `before`（前ページの `next_before`）、`limit`（既定 50、最大 200） | 200 `ChatRunListResponse` |
| GET `/chat/threads/{t}/runs/{r}` | なし | 200 `ChatRunResponse` |
| GET `/chat/threads/{t}/runs/{r}/events` | `after`、`limit`（既定 100、最大 500） | 200 `ChatEventListResponse` |
| GET `/chat/threads/{t}/stream` | `after`、または `Last-Event-ID`（両方あり不一致は 400） | 200 `text/event-stream`（§4） |
| POST `/chat/threads/{t}/attachments` | multipart: `file` 1 個、`client_upload_id` 1 個 | 201 `ChatAttachmentResponse`（同じ key・bytes は 200） |
| GET `/chat/attachments/{a}` | なし | 200 `ChatAttachmentResponse` |
| GET `/chat/attachments/{a}/content` | なし | 200 バイト列。`Content-Disposition: attachment`、`X-Content-Type-Options: nosniff` |
| GET `/chat/attachments/{a}/preview` | なし | 200 安全に再エンコードした raster。非対応は 404（`preview_url` は null） |
| DELETE `/chat/attachments/{a}` | なし | 204。未参照の upload だけ。参照ありは 409、削除済みへの再送は 204 |
| POST `/chat/attachments/{a}/references` | `{"owner_kind":"task\|knowledge_inbox","owner_id","idempotency_key"}` | 200 `ChatReferenceResponse`。owner が無ければ 404（task は `task_not_found`、KB 候補は `candidate_not_found`。CoS の `attachment.reference` も同じ） |

#### chat run の起動境界と費用の状態（ADR 2026-11-06-cos-run-launch-accounting-and-drain D1・D4・D5）

`ChatRun`（`GET /chat/threads/{t}/runs`・`/runs/{r}`・run event の `data.run`・`GET /chat/threads/{t}` の `active_run`）は同じ表現で次の欄を持つ。

| 欄 | 型 | 意味 |
|---|---|---|
| `launched_at` | RFC 3339 文字列。値が無いときは欄ごと省略（null と同じ意味） | harness の process を spawn する直前の時刻。最初の 1 回だけ書き、route の failover で書き換えない。起動前に終わった run と、migration 0119 より前の旧行には無い。 |
| `prelaunch_reason` | 閉じた列挙。無いときは省略 | 起動せずに閉じた理由。`route_unavailable`・`skills_unavailable`・`wall_expired_before_launch`・`slot_wait_expired`・`daemon_restart_before_launch`・`stopped_before_launch`。起動後の run、旧行、列挙外の保存値には付かない。 |
| `cost_state` | `known` / `unknown` / `not_launched` | 予算の和と同じ判定。下の規則。 |

- `not_launched`: 終わっていて、境界を記録した行（旧行ではない）で、`launched_at` が無く、`prelaunch_reason` が列挙内。予算の和から除き、`budget_today.not_launched_runs` に数える。
- `known`: 終わっていて、`usage` が読め、attempt に usage の欠測が 1 件も無い。
- `unknown`: それ以外すべて。走行中、起動後で usage が無い・壊れた行、旧行（境界の記録が無い。推測で起動前にしない＝fail closed）、`launched_at` が無く理由も無い・列挙外の行、attempt の一部だけ usage が欠けた行。案件の予算は `usd_unknown_runs` に数えて止める。
- attempt の usage: failover の attempt ごとに store が記録する。既知の usage は `usage` に加算して残し、欠測は 1 件でもあれば `cost_state=unknown`（既知の分は消さない）。
- 通知と責務: store は初回の `launched_at` と各終端で、同じ transaction で `run` event（`data.run` に更新後の run）を 1 件ずつ追記する。再送では追記しない。`launched_at` を書けない（`Conflict`・`Err`）ときは spawn してはならない。この API 文書の範囲では worker の起動側の接続（spawn 直前の記録、attempt usage の記録、起動前終端、再起動時の回収）は未接続で、後続の task が行う。

### 3.129 CoS run credential と監査付き操作（ADR 2026-10-05-cos-chat-home D2/D3）

以下の route は `Authorization: Bearer celeris-cos-run.<credential>` を要求する。credential から actor=`cos`・thread_id・run_id を確定し、本文や header の actor/thread/run 主張は受け付けない。credential が無効・期限切れ・失効済みなら 401。CoS credential で既存の変更 route を直接呼ぶと 422 になり、`/cos/operations` の監査経路を必ず通す。

| メソッド・endpoint | 入力 | 成功 |
|---|---|---|
| POST `/cos/operations` | `{"idempotency_key","expected_revision","reason","policy_version","request":{"method","path","body"}}` | 200 `OperationView`（再送含む） |
| GET `/cos/operations/{o}` | なし | 200 `OperationView` |
| POST `/cos/threads/{t}/checkpoint` | `{"run_id","summary","through_seq","expected_summary_through_seq"}` | 200 checkpoint 応答 |

登録済みの KB 操作は `POST /api/v1/knowledge/inbox`（`knowledge.record`。候補の作成と添付の pin。§3.104a）と
`POST /api/v1/knowledge/inbox/{id}/reject`（`knowledge.reject`）。`celerisctl knowledge record` は CoS credential のとき
KB を直接書かず `knowledge.record` を送る（ADR 2026-10-07 cos-live-fixes D2）。

操作の範囲は ADR 2026-10-09-cos-operations-all-mutations（人の決定「API で人ができる変更操作の全て」）で決まり、
registry は `crates/task-api/src/cos/ops/{tasks,decisions,projects,admin,surface}.rs` の `ALLOWED`（登録済み）・
`EXCLUDED`（人の決定による除外。理由コード付き）の 2 つに分かれる。変更 route（router と本書 §2 の表の和集合、143 行）は
必ずどちらか一方だけに入る（ALLOWED 107・EXCLUDED 36。試験 `cos_ops_registry_classifies_every_mutation_as_allowed_or_excluded`）。
登録済みの操作（action）:

| 領域 | method と path | action |
|---|---|---|
| tasks | `POST /tasks` | `task.create` |
| tasks | `POST /tasks/{id}/changes/{repo}/integrate` | `task.integrate`（外部効果: git・GitHub。pending → applied。`default_branch_busy` は変更前の拒否で `rejected`） |
| tasks | `POST /tasks/{id}/changes/{repo}/pr/merge` | `task.pr_merge`（外部効果。`gh pr merge` の失敗は取り込み記録の `failed` として applied） |
| tasks | `POST /tasks/{id}/approve` | `task.approve` |
| tasks | `POST /tasks/{id}/reject` | `task.reject` |
| tasks | `POST /tasks/{id}/accept` | `task.accept` |
| tasks | `POST /tasks/{id}/cancel` | `task.cancel` |
| tasks | `POST /tasks/{id}/delivery/prepare-failure/{release}/close` | `delivery.prepare_failure_close` |
| tasks | `POST /tasks/{id}/rereview` | `task.rereview` |
| tasks | `POST /tasks/{id}/integration-requests/{request}/integrate-task` | `integration.integrate_task`（task の起票と元の task への結びの event が 1 transaction） |
| tasks | `POST /tasks/{id}/execution-plan` | `execution.plan_adopt` |
| tasks | `POST /tasks/{id}/tree/adopt` | `tree.adopt` |
| tasks | `POST /tasks/{id}/execution/decompose` | `execution.decompose` |
| decisions | `POST /notifications/{id}/read` | `notification.read` |
| decisions | `POST /notifications/read-all` | `notification.read_all` |
| tasks | `POST /tasks/{id}/comments` | `comment.create` |
| tasks | `POST /tasks/{id}/answer` | `question.answer` |
| tasks | `POST /tasks/{id}/execution/phase-gate` | `execution.phase_gate` |
| tasks | `POST /tasks/{id}/execution/plan-gate` | `execution.plan_gate` |
| tasks | `PATCH /tasks/{id}` | `task.update`（`Edited.by = cos`） |
| tasks | `POST /tasks/{id}/reopen` | `task.reopen` |
| tasks | `POST /tasks/{id}/retry` | `task.retry`（`result.new_task_id`） |
| tasks | `POST /tasks/{id}/pause` | `task.pause` |
| tasks | `POST /tasks/{id}/resume` | `task.resume` |
| tasks | `PUT /tasks/{id}/execution-plan` | `execution.put_plan`（active な計画の replan だけ。計画が無い task への初回採用は `POST …/execution-plan`（`execution.plan_adopt`）） |
| decisions | `POST /decisions/{id}/answer` | `decision.answer` |
| decisions | `POST /decisions/{id}/revise` | `decision.revise` |
| decisions | `POST /decisions/{id}/withdraw` | `decision.withdraw` |
| decisions | `POST /approvals/{id}/decide` | `approval.decide` |
| decisions | `POST /knowledge/inbox` | `knowledge.record` |
| decisions | `POST /knowledge/inbox/{id}/reject` | `knowledge.reject` |
| decisions | `POST /knowledge/inbox/{id}/accept` | `knowledge.accept` |
| decisions | `PUT /knowledge/page` | `knowledge.page_put`（外部効果: KB の git。etag 不一致・page 無しは `rejected`） |
| decisions | `POST /inbox/items/{id}/answer` | `inbox.answer` |
| projects | `POST /projects` | `project.create`（作成後の秘書の返事は commit 後に best-effort） |
| projects | `PATCH /projects/{id}` | `project.update` |
| projects | `POST /projects/{id}/cancel` | `project.cancel`（`result.cancelled_tasks`） |
| projects | `POST /projects/{id}/pause` | `project.pause` |
| projects | `POST /projects/{id}/resume` | `project.resume` |
| projects | `POST /projects/{id}/archive` | `project.archive` |
| projects | `POST /projects/{id}/unarchive` | `project.unarchive` |
| projects | `PUT /projects/{id}/status` | `project.status_put`（その案件の案件 CoS スレッドだけ。他は 403 `project_brief_forbidden` で `rejected`） |
| projects | `PUT /projects/{id}/controller` | `project.controller_put`（CoS は `mode: off` だけ。上げると 403 `project_controller_mode_requires_human`） |
| projects | `POST /projects/{id}/controller/wake` | `project.controller_wake`（外部待ちの解除の wake。同じ key は 1 件） |
| projects | `POST /projects/{id}/roadmap/proposals` | `project.roadmap_propose`（Roadmap の版の提案。版は進まない。決定と Outcome の状態は人だけ） |
| projects | `POST /projects/{id}/authority/grants/{g}/revoke` | `authority.grant_revoke`（誰でも取り消せる） |
| projects | `POST /projects/{id}/authority/check` | `authority.check`（読み取りの判定。結果は `result`） |
| projects | `POST /projects/{id}/authority/proposals` | `authority.grant_propose`（人の発言を引いた提案。許可そのものは人だけが作る） |
| projects | `POST /objectives/decide` | `objective.decide`（目的ごとの判断の記録。追記だけ。§3.129b） |
| projects | `POST /standing-rules` | `standing_rule.create`（人の決定で CoS にも許可） |
| projects | `DELETE /standing-rules/{id}` | `standing_rule.delete` |
| projects | `POST /projects/{id}/docs/init` | `docs.init`（外部効果: pending → applied） |
| projects | `PUT /projects/{id}/docs/page` | `docs.page_put`（外部効果。etag 不一致・main 編集中・path の誤りは変更前の拒否で `rejected`） |
| projects | `DELETE /projects/{id}/docs/page` | `docs.page_delete`（`path`・`etag`・`message` は body。外部効果） |
| projects | `POST /projects/{id}/docs/maintenance` | `docs.maintenance`（記録の action は `docs.maintenance_<op>`。apply 後の失敗 `docs_maintenance_partial` は pending のまま人の確認へ） |
| admin | `PUT /llm/models/{source}/{model_id}/override` | `model_override.put` |
| admin | `DELETE /llm/models/{source}/{model_id}/override` | `model_override.delete`（無ければ 404） |
| admin | `POST /llm/models/discover` | `model_catalog.discover`（外部効果: daemon の発見 hook を 1 回） |
| admin | `POST /org` | `org.create` |
| admin | `PATCH /org/{id}` | `org.update`（browser grant が変われば `org_browser_events` に actor `cos`） |
| admin | `DELETE /org/{id}` | `org.delete`（未終了 task・子ノードがあれば 409） |
| admin | `PATCH /org/{id}/browser-settings` | `org.browser_settings`（actor `cos` の browser 設定監査行も同じ transaction） |
| admin | `POST /org/{id}/skills` | `org.skill_mount` |
| admin | `DELETE /org/{id}/skills/{skill}` | `org.skill_unmount` |
| admin | `PUT /skills/{name}` | `skill.put`（外部効果: KB の git。入力の誤りは `rejected`、I/O 失敗は pending） |
| admin | `DELETE /skills/{name}` | `skill.delete`（外部効果。mount 中は 409） |
| admin | `POST /projects/{id}/repos` | `repo.create` |
| admin | `PATCH /repos/{id}` | `repo.update` |
| admin | `DELETE /repos/{id}` | `repo.delete`（未終了 task が使っていれば 409） |
| admin | `PUT /clusters/local/settings` | `local.settings_put`（store の監査 `local_settings_events` の actor は `cos:<operation id>`。書いた後に dispatcher へ知らせる） |
| admin | `PUT /clusters/{id}/settings` | `cluster.settings_put` |
| admin | `POST /llm/sources/{source_id}/accounts` | `account.create`（ディレクトリ作成を監査 transaction の最後に行う） |
| admin | `DELETE /llm/sources/{source_id}/accounts/{account_id}` | `account.delete`（外部効果: daemon が退避する。body は空） |
| admin | `POST /llm/sources/{source_id}/accounts/{account_id}/check` | `account.check`（外部効果。body は空） |
| admin | `PATCH /llm/sources/{source_id}/accounts/{account_id}` | `account.limit_set`（外部効果。body `{"max_runs": 1..=32 または null}`。暗黙 account の account_id は source_id。ADR 2026-10-08-account-concurrency-limits §(d)） |
| admin | `POST /notify/test` | `notify.test`（外部効果: Discord に 1 通） |
| admin | `POST /reload` | `daemon.reload`（外部効果。設定の誤りは 400 で `rejected`） |
| admin | `POST /replay` | `daemon.replay`（同時に 1 つ。実行中は 409） |
| admin | `POST /releases/{sha12}/promote` | `release.promote`（人の決定で許可。外部効果: `promote.sh` の起動。昇格できない release は 409 で `rejected`） |
| admin | `POST /cron-jobs` | `cron_job.create`（名前の重複は 409） |
| admin | `PATCH /cron-jobs/{id}` | `cron_job.update` |
| admin | `DELETE /cron-jobs/{id}` | `cron_job.delete` |
| admin | `POST /cron-jobs/{id}/pause` | `cron_job.pause` |
| admin | `POST /cron-jobs/{id}/resume` | `cron_job.resume` |
| admin | `POST /cron-jobs/{id}/run` | `cron_job.run`（外部効果の手順。`pending` を先に記録して 1 回だけ実行し `applied`。同じ key の再送は記録を返し再実行しない） |
| admin | `PUT /script/domains/{domain}/mode` | `script_domain.mode_set`（`rust`→`compare` と戻し（`ts`→`compare`・→`rust`）。`→ts` は 403 `script_mode_requires_human` で rejected を記録。`canary` と他領域の `ts` は 422、版の不一致は 409。書き込み 1 回の外部効果の手順で記録） |
| surface | `POST /chat/attachments/{id}/references` | `attachment.reference` |
| surface | `POST /chat/threads` | `chat.thread_create` |
| surface | `PATCH /chat/threads/{t}` | `chat.thread_update` |
| surface | `POST /chat/threads/{t}/messages` | `chat.message_post`（CoS の書き込みは完了済みの `assistant` 発言として入り待ち行列に入らないので CoS run を起こさない。`mode=interrupt`・`resume_queue=true` は 422 `validation`） |
| surface | `DELETE /chat/threads/{t}/messages/{m}` | `chat.message_cancel` |
| surface | `POST /chat/threads/{t}/stop` | `chat.run_stop` |
| surface | `POST /chat/threads/{t}/forwards` | `chat.relay_forward`（統括スレッドの run だけ。統括の人の発言の原文を案件スレッドへ取り次ぐ。ADR 2026-10-28-single-human-window-general-cos D3） |
| surface | `POST /chat/threads/{t}/proposals` | `chat.proposal_forward`（統括スレッドの run だけ。CoS 起案の提案を案件スレッドへ `role=system` で渡す。人の指示ではない。ADR 2026-11-04-project-controller §A4） |
| surface | `POST /chat/threads/{t}/resume-queue` | `chat.queue_resume` |
| surface | `POST /chat/threads/{t}/attachments` | `chat.attachment_upload`（外部効果: file。本文は `{"client_upload_id","name","content_base64"}`、記録に中身は残さない） |
| surface | `DELETE /chat/attachments/{a}` | `chat.attachment_delete`（外部効果: file） |
| surface | `POST /cos/review-report` | `chat.review_report`（review thread の run だけ。統括 thread に assistant の報告を 1 件。§3.129a） |
| surface | `POST /org/{id}/messages` | `org.message`（外部効果: run の起動。`{id}`=cos は 422 `cos_self_chain`） |
| surface | `POST /tasks/{id}/artifacts/promote` | `artifact.promote`（外部効果: docs git） |
| surface | `PUT /browser/site-policies/{policy_id}` | `browser.site_policy_put`（外部効果） |
| surface | `DELETE /browser/site-policies/{policy_id}` | `browser.site_policy_delete`（外部効果） |
| surface | `PUT /tasks/{id}/browser/policy` | `browser.task_policy_put`（外部効果） |
| surface | `POST /tasks/{id}/browser/requests` | `browser.request_open`（外部効果。credential・credential_policy_id・trusted_login を含む待ちは 422 `browser_credential_attestation`） |
| surface | `POST /tasks/{id}/browser/control/{run}/{session}` | `browser.control`（外部効果。owner session の署名付き assertion・origin・lease の検査は route と同じ。記録では assertion を伏せる） |
| surface | `POST /tasks/{id}/browser/control/{run}/{session}/disconnect` | `browser.control_disconnect`（外部効果。assertion 必須） |
| surface | `POST /tasks/{id}/browser/control/{run}/{session}/agent/begin` | `browser.agent_begin`（外部効果。daemon 認証の構成だけ） |
| surface | `POST /tasks/{id}/browser/control/{run}/{session}/agent/end` | `browser.agent_end`（外部効果） |
| surface | `POST /tasks/{id}/browser/control/{run}/{session}/auth-section` | `browser.auth_section`（外部効果） |
| surface | `POST /tasks/{id}/browser/live/{run}/{session}/events` | `browser.live_event`（外部効果。run が動いている間だけ） |

tasks の実行計画初回採用 `POST /api/v1/tasks/{id}/execution-plan`（`execution.plan_adopt`）と既存計画への late tree adoption `POST /api/v1/tasks/{id}/tree/adopt`（`tree.adopt`）も登録済み。両方とも domain write と operation audit を同一 transaction で commit する。CoS credential での `celerisctl execution plan set` と `celerisctl tree adopt` はこれらの operation 経由で送る。CoS credential の `celerisctl cron create|update|pause|resume|run` は `cron_job.*` を送る。`celerisctl models discover` は `model_catalog.discover`、`celerisctl replay`（`--check`/`--apply` なし）は `daemon.replay`、`celerisctl approve|reject|accept|cancel|rereview|retry|answer`・`execution phase-gate`・`execution plan replan` は `task.*`・`question.answer`・`execution.*` を送る（CoS credential の変更系 subcommand の包みは試験 `cos_mapped_table_wraps_every_allowed_subcommand` で固定。API に対応 route の無い手元の操作は CoS credential では拒否）。daemon channel（reload・check・account 退避・notify test）・発見・release 昇格・skill の KB 書き込みも外部効果の手順で記録する。task の取り込み（integrate）と PR merge、案件の文書、KB ページの編集、定期実行の手動実行は外部効果の手順（ADR 2026-10-09-cos-operations-external-effects: pending を先に記録し 1 回だけ実行、再送は再実行しない、変更前の拒否は `rejected`、結果不明は pending のまま起動時に `needs_remediation`）で記録する。

除外（422 `cos_operation_not_allowed`、detail に理由コード）: 秘密の値を扱う操作（`secret_operations`。`/secrets/*`・
`/llm/sources/{source_id}/accounts/{account_id}/login*`・`/clusters/{id}/connect*`）、browser の credential/attestation 系
（`browser_credential_attestation`）、`/cos/*`（`recursive_cos`。登録済みの `POST /cos/review-report` を除く）、
ADR-0079 で撤去済みの入口（`removed_by_adr_0079`）。
path の placeholder は 1 segment（英数字・`-`・`_`・`.`・`:`）に一致する。

外部 URL、任意 proxy、`/cos` 以下の再帰操作、未登録 path は 422 で拒否理由付き監査 event に残す。`reason`・`policy_version`・`idempotency_key` は必須（reason は空白不可）。`policy_version` は daemon がその run に渡した版（`chat_runs.resolved_config_json.policy_version`。run には `cos_chat.policy_version` と環境変数 `CELERIS_COS_POLICY_VERSION` で渡す）と一致しなければならず、違う値や記録の無い run は 422 `cos_policy_version_mismatch`（拒否理由付きで daemon の版の rejected 行を残す。`/cos/inbox/{i}/resolve` も同じ。ADR 2026-10-28-cos-session-policy-key D2）。run の discussion mode（入力の message の `discussion_mode` から `task_core::discussion_mode::discussion_mode_of_run` が毎回導く。最も厳しいものを採る）が `discuss`・`propose` なら、登録済みの操作はすべて 403 `discussion_mode_forbidden` で拒否し、`payload.discussion_mode{mode, decided_by[{message_id, author}]}` 付きの rejected 行と監査 event を残す。`bind_run_policy` の後・`instructed_by` の解釈の前に判定するので、人の発言を引いても外れない。`/cos/inbox/{i}/resolve` も同じ（ADR 2026-11-21-chat-discussion-mode D2）。`expected_revision` は対象が revision を持つ操作で必須。idempotency key は thread 内一意で、同じ key の異なる request hash は 409。適用結果・`cos_operations` 行・監査 envelope event・chat card は同じ transaction に記録する。checkpoint は credential の run/thread に限り、run に配送済みの `through_seq` 以下、本文 32 KiB 以下。現在の checkpoint revision と `expected_summary_through_seq` が異なる場合は 409。

スレッドの種類 `kind`（`human` / `inbox` / `legacy`）は人からは指定できない。`inbox` の thread は archive できない。`legacy` は旧 Console の履歴を移したもの（ADR D6）。

### 3.129a 定期見直しの報告と統括 CoS の裏 thread（ADR 2026-10-28-cos-review-back-thread D1・D4'・D6）

cron の `cos_review` job は統括 CoS の裏 thread（`ChatThreadKind` `review`。daemon 全体で 1 件、`project_id` なし、題
『統括 CoS（定期見直し）』）に入力を積み、その thread の CoS run が見直す。人に伝える事があるときだけ、run は
`chat.review_report` で統括 thread に報告を 1 件出す。

| メソッド・endpoint | 入力 | 成功 |
|---|---|---|
| POST `/cos/operations` の `request` が `POST /cos/review-report` | `request.body` = `{"review_message_id","text"}`（`ReviewReportBody`） | 200 `OperationView`。`result` は `{message, created}`（`ReviewReportResult`） |
| GET `/cos/review-thread` | なし | 200 `ChatThreadResponse`。まだ無ければ 404 `chat_not_found`（作らない） |

- `chat.review_report` は呼び出した run の credential の thread が review thread のときだけ受ける。統括・案件・legacy の
  thread の run、`review_message_id` が review thread の入力（`role=user`、`client_message_id` が `cron-cos-review:` で始まる）
  でないとき、`text` が空か 4000 字を超えるときは 422 `cos_review_report_invalid`（`cos_operations` に rejected の行が残る）。
- 書くもの: 統括 thread に `role=assistant`・`state=completed` の message を 1 件（`client_message_id`
  `cos-review-report:<入力 id>`、`provenance` `{kind: cos_review_report, review_thread_id, review_message_id, run_id}`）。
  message と `cos_operations` の行（`target_kind` `chat_thread`、`target_id` `general`）は同じ transaction で書く。同じ入力への 2 回目は
  最初の報告を `created: false` で返し何も書かない。報告は待ち行列に入らないので統括 CoS の run は起きない。未読には数える。
- `POST /cos/review-report` を直接呼ぶと 422: CoS run の credential は `cos_audit_context_required`（`instead`:
  `/cos/operations`。rejected の行を残す）、人・operator・MCP の token は `cos_review_report_invalid`。
- review thread は `GET /chat/threads` の一覧・検索・未読の合計に出ない。`GET /chat/threads/{t}`・`…/messages`・`…/stream` は
  id の直接指定で読める。`POST …/messages`・`…/relays`・`…/attachments`・`PATCH /chat/threads/{t}`・`…/resume-queue` は
  人・operator・MCP・CoS のどの主体からも 403 `chat_thread_read_only`（CoS operation でも同じ）。`…/forwards` の宛先は案件 thread
  だけなので、review thread 宛ては CoS operation で 422 `validation`（直接の呼び出しは従来どおり 403 `chat_forward_cos_only`）。
  `…/stop`・`…/read` は受ける。
- `GET /cron-jobs`・`GET /cron-jobs/{id}` の `review_thread_id` は `cos_review` の job で review thread の id（まだ無ければ `null`）。

### 3.129b 目的ごとの判断の記録（ADR 2026-12-16-objective-decision-loop D2・付記 A1）

CoS operation `objective.decide` の `request` は `POST /api/v1/objectives/decide`。1 回の操作が `objective_decisions` に 1 行を追記し、
`cos_operations` の監査と同じ transaction で書く。書き換えと削除の操作は無く、判断を改めるときは同じ `objective_key` で新しい判断を足す
（最後の行が今の判断）。

| 欄 | 必須 | 意味 |
|---|---|---|
| `project_id` | 必須 | 目的の root の案件。監査の target（`project`） |
| `objective_key` | 必須 | `outcome:<outcome id>`・`incident:<署名>`・`goal:<root task id の先頭 12 字>`（`^(outcome\|incident\|goal):[A-Za-z0-9-]{1,64}$`） |
| `kind` | 必須 | `integrate`（既存の task に統合）・`adopt`（起票を認める）・`hold`（条件付き保留）・`reject`（棄却）・`close`（目的の達成で終了） |
| `reason` | 必須 | 理由（空白だけは不可） |
| `reevaluate_when` | `hold` だけ必須 | 再評価の条件。`{"kind":"fingerprint","value":"<指紋>"}`・`{"kind":"evidence","value":"<案件 id か、その案件の root の task id>"}`・`{"kind":"deadline","value":"<RFC3339>"}` |
| `refs` | `integrate`・`close` は必須 | 根拠の参照（task id・提案の指紋・`root_done:<task id>`・証拠）。`integrate` は同じ案件の task の id を 1 つ以上持ち、ほかの案件の task の id を含められない |
| `fingerprints` | 任意 | この判断が答えた同一事象の指紋 |

- `operation.result` は記録した行（上の欄と `id`・`decided_by`・`thread_id`・`run_id`・`human_epoch`・`created_at`）。`decided_by` は credential の
  主体（`cos:<thread>`）で、本文では渡せない。`human_epoch` は案件の controller の値の写しで、この操作は増やさない（状態の行が無ければ `null`）。
- 案件 CoS は自分の案件だけ（ほかは 403 `objective_decision_forbidden`）。統括 CoS と定期の見直しの run は `project_id` で案件を指す。
- 欄の誤り（必須欄の欠け・形・無い案件・ほかの案件の task）は 422 `validation`。断った要求は `rejected` の監査だけが残る。
- controller の状態・mode は読まない。controller の判断の記録（77e）にも 1 日の予算にも入らない。
- 直接の呼び出しは 403 `cos_credential_required`（CoS run は 422 `cos_audit_context_required`）。

### 3.130 CoS 受信箱の一次対応と代答の取消（ADR 2026-10-06-cos-inbox-triage / 2026-10-05-cos-chat-home D3・D6）

`GET /cos/inbox` と `POST /cos/inbox/{i}/resolve` は CoS run credential（§3.129 の `celeris-cos-run.<credential>`）のみ。`POST /cos/operations/{o}/override` は**人だけが**（管理系。CoS credential は 403）。

| メソッド・endpoint | 認証 | 入力 | 成功 |
|---|---|---|---|
| GET `/cos/inbox` | CoS credential | `?state=<pending\|running\|answered\|observed\|escalated\|fallback\|resolved>`・`?limit=1..=500`（既定 100） | 200 `CosInboxList {items[]:CosInboxItem}`（新しい順） |
| POST `/cos/inbox/{i}/resolve` | CoS credential | `{"idempotency_key","expected_revision","outcome":"answer\|observe\|escalate","reason","policy_version","confidence"?,"answer"?,"escalation"?,"basis"?}` | 200 `ResolveResponse {item?,operation,notification_id?}` |
| POST `/cos/operations/{o}/override` | 人（管理系） | `{"action":"revoke\|return","reason"}` | 200 `OverrideResponse` |

`CosInboxItem` は `cos_inbox_items` の 1 行（`id`・`source_kind`・`source_key`・`source_revision`・`state` など。§6）。`resolve` は判断そのものは worker が行うが、構造・credential・現在の revision（`expected_revision` と不一致は 409 `cos_inbox_revision_conflict`）・`human_required`（403 `cos_human_required`）は API が決定的に検査する。worker の自由質問（`kind=question`）には `answer: {"note":"回答本文"}` として option を省略できる（空本文は拒否）。明示する option は提示された key に限り、`replan` は明示時のみ計画変更を要求する。他の kind の受信箱回答は option が必須。`answer` は `InboxAnswerBody` を既存の受信箱 answer と同じ domain request へ変えて `dispatch` する（`/cos/operations` と同じ操作層）。`observe` は判断を要さない待ち（notice）にだけ許され、判断を要する待ちへは 422 `cos_observe_needs_judgment`。`escalate` は escalation packet（`EscalationPacket`）を検証し永続 outbox を claim する（`web_path` は対象から導出、`recommended` は `options[].key` の 1 つか null）。`idempotency_key` は thread 内一意で、同じ key の異なる request は 409。`confidence` は任意の 0..=1（範囲外・非有限は 422 `validation`）で、`reason` に混ぜず、`cos_operations` の `payload`（本文そのもの）と observe / escalate の `result` に残る（skill cos-inbox-triage §4・§5。欠落は拒否せず、低確信の扱いは skill 側）。

CoS の回答の根拠（ADR 2026-10-28-cos-routine-delegated-answers D2、ADR 2026-11-12-cos-triage-scope D3）: `outcome=answer` と、`POST /cos/operations` で開いている待ちに答える操作（`decision.answer`・`approval.decide`・`execution.phase_gate`・`execution.plan_gate`・`question.answer`・`inbox.answer`、受信箱に失敗の件が開いている task への `task.reopen`）のうち `instructed_by` の無いものは `basis`（`DelegatedBasis`）が必須。`basis` は `{"category":"task_scope|within_approved_frame|raise_once|review_rework|plan_conforms|job_wait_extend","refs":[{"kind","id"}],"frame"?,"failures"?,"plan"?}`。`task_scope` は人に残す件の列挙以外の判断で、`refs` に根拠（`task`〈task の id〉・`adr`・`doc`・`progress`・`decision`・`standing_rule`・`approval`・`message`・`authority_grant` のどれか）が 1 件以上要る（無ければ 422 `cos_basis_invalid`）。認可（authorization）への回答は `job_wait_extend` か `within_approved_frame` だけ。API は category ごとの条件（承認済みの枠の実在と `used + requested <= limit`、`raise-once` の一度だけと失敗の違い）を決定的に検査する。件の種類と本文から人に残す件（`credential_wait`・`cluster_login` は `credential_input`、`browser_wait` は `security_boundary`、承認の理由に `near_limit:` のある計画の承認は `beyond_approval`。`task_ops::triage_match`）と判定した待ちへの回答は 422 `cos_reserved_for_human`。欠けは 422 `cos_basis_missing`、形・対象の誤りは 422 `cos_basis_invalid`、枠超えは 422 `cos_basis_over_frame`、同じ失敗は 422 `cos_basis_repeated_failure`、同じ task の 2 回目の `raise-once` は 422 `cos_basis_raise_once_used`（どれも監査に rejected で残る）。`review_rework`（ADR 2026-10-29-cos-review-rework-reopen）は失敗の件への `reopen` だけに使え、`refs` に `{"kind":"review","id":"<差し戻した reviewer run の id>"}` が要る。task の最後の試行が reviewer の判定（`reviewer(<id>): …`）で落ちていなければ 422 `cos_basis_invalid`、human check を持つ task は 403 `cos_human_required`、同じ差し戻し文の繰り返しは 422 `cos_basis_repeated_failure`、同じ task で CoS がこの category で 2 回開き直した後は 422 `cos_basis_rework_limit`。失敗の件への `reopen` を他の category で答えると 422 `cos_basis_invalid`。`plan_conforms`（ADR 2026-10-30-cos-plan-conforms-approve）は計画の承認（plan gate）の推奨 `approve` だけに使え、`plan` に `{"plan_id":"<承認を待つ版の id>","guarded_stages":[{"stage","kind":"billing|node_hours|production|external_publish|destructive|secrets_permissions","guard":"review_human|standing_rule|decision|approval","id"}]}` が要る（`kind` は必須）。`replan`・`withdraw`、待っている版と違う `plan_id`、未回答の決定を持つ task（detail に `key（kind）`、例 `plan_invalid`）は 422 `cos_basis_invalid`、`guarded_stages` の段がそれより前の `review: human` の段・人の承認（standing rule・人が答えた decision・認めた approval）の内側に無ければ 422 `cos_basis_plan_unguarded`、同じ task が 24 時間に 3 版以上の計画を採用していれば 422 `cos_basis_plan_churn`。計画の承認の `approve` は `plan_conforms` か `within_approved_frame` でだけ答えられ、他の category は 422 `cos_basis_invalid`。どちらの category でも（ADR 2026-10-30-plan-conforms-human-guards）、acceptance に human check を持つ task は 403 `cos_human_required`、直近の `PlanApprovalRequested.reasons` に `review_human:`・`decisions:` 以外の理由（`near_limit:` など）がある、または前の版の承認以降（初版は task 作成以降）に objective・acceptance の編集がある計画は 422 `cos_basis_plan_needs_human`。`job_wait_extend`（ADR 2026-10-30-cos-job-wait-extend）はクラスタ job の待ち上限の認可にだけ使え、答えは `once` と note（`approval.decide` では `answer`）「延長」だけ、`refs` に `{"kind":"approval","id":"<認可の id>"}` が要る。待ち上限で出た認可でない・答えが延長でない（`standing`・`denied`・取り消し等）は 422 `cos_basis_invalid`、最後の poll で job が全て待ち（queued）でなければ 422 `cos_basis_job_not_queued`、同じ job の上限到達が 3 回を超えると 422 `cos_basis_extend_limit`。通った回答は監査の reason が「CoS の判断（<category>）: …」になり、payload に `basis`、操作の記録の `policy_version` に方針の版が残る。escalation packet の `to`（必須）は `human`（outbox の通知・Discord・統括 CoS の札）か `operator`（外部 operator 宛て。経路だけを記録し、通知と札を作らない。`GET /api/v1/cos/inbox` の item の `addressee` が `operator`）。人に残す件（照合の分類と、人が設定した `human_required`・human check・override の待ち）を `operator` 宛てにすると 422 `cos_reserved_for_human` で、経路は取られない。observe・escalate に `basis` を付けると 422 `validation`。明示の `human_required` の 403 が先に効く。

人への質問の必須欄（ADR 2026-12-16-objective-decision-loop D5・付記 A12-4）: `to = human` の packet は `background`・`on_answer`・`objective_key`（`^(outcome|incident|goal):[A-Za-z0-9-]{1,64}$`）・`decide_now_reason`・`deadline_at`（RFC 3339、今より後）・`on_no_answer`（`hold`|`recommended`|`close`。`recommended` は `recommended` が null でないこと）・`urgency`（`daily`|`immediate`）と各 `options[].consequence`（選んだ後に何が変わるか）が必須で、欠け・空白・形の誤りは 422 `cos_escalation_invalid`（detail に欄の名前。`on_no_answer`・`urgency` の未知の値は 422 `validation`）。`urgency = immediate` は `deadline_at` が 24 時間以内か、件の種類が重大障害の一覧（`disk_full`・`unroutable`・`stalled`・`project_stalled`・`review_resync_halted`・`cluster_login`）のときだけで、それ以外は 422 `cos_escalation_urgency_not_allowed`。逆にその 2 つの件は `immediate` でなければならず、`daily` は 422 `cos_escalation_urgency_required`（urgency は `task_core::notify::required_urgency` が決め、packet の値はそれと同じでなければならない。fallback の行も同じ関数。付記 A12-10）。件の案件の objective-ledger で `objective_key` の今の判断が `close`・`reject`、または再評価の来ていない `hold` なら 422 `cos_escalation_objective_settled`（案件の無い件は照合しない）。これらの欄は outbox の本文 JSON にそのまま入る。`to = operator` は新しい欄を求めない（経路の行だけ）。

受信箱の件の経路（ADR 2026-12-16-objective-decision-loop D5・付記 A12-6）: `GET /inbox/items` と `GET /inbox/items/{id}` の各件は
`route`・`urgency`・`digest_at` を必ず持つ（値が無ければ null）。`route` はその件の今の版（`(kind, id, created_at)`。dispatcher の取り込みの鍵）の
`cos_notification_routes.route` で、`escalation`（CoS が人に回した）・`fallback`（CoS が期限までに判断せず人に回った）・`operator`（外部の運用者だけ。
outbox の行を作らず送らない）・null（CoS がまだ回していない）。`urgency` はその件の outbox の行の `task_core::notify::urgency_of`（`daily` は日次の集約、
`immediate` は次の tick）で、行が無ければ null。`digest_at` は `daily` で未送信の行を送る集約の時刻（`task_core::notify::next_digest_at` を
`[notify] digest_schedule`（UTC）に当てた値）で、`immediate`・送信済み・行なしは null。宛先は `EscalationPacket.to`（`Addressee`）が決めた経路の行を
読むだけで、API は別の判定をしない。外部の運用者の台本は `route = "operator"` の件だけを拾い、`escalation`・`fallback` の件（人に届く件）と `route` が null の件は
拾わない（同じ件を人と外部の運用者の両方に届けない。付記 A12-10）。null の件は daemon が CoS の判定か fallback で必ず経路を書く。fallback の時計は
`created_at` ではなく到着・件の run の開始・thread の直前の run の終わりの遅い時刻から数えるので、`created_at` から時間で拾うと後で人にも届く。旧来の `GET /inbox`（§3.2、
後継は `GET /inbox/items`）にはこの 3 欄を足さない。

`override` は適用済み（`applied`）の CoS 操作を 1 回だけ修正する。`revoke` / `return` で、元の payload・event は残し現在状態を投影として書き換える。不可逆な操作（decision/approval 以外）は `state=needs_remediation` にし `remediation_task_id`（人が確認する修正 task）を返す。decision/approval は `superseded` にし、`new_wait_id` / `new_revision` で代わった人の待ちを返す（CoS は代答できない）。run が既に消費していた操作は対象 task の subtree を pause し `paused_task_ids` を返す。

### 3.131 ブラウザの信頼端末（ADR 2026-10-07-browser-trusted-devices）

呼ぶのは web gateway だけ（`crate::browser_trusted_devices`）。owner session の再承認を、password login 済み session ＋
登録端末の 2 要素で置き換えるための端点。全端点で次を確かめる:

- 管理系の Bearer（daemon token。`token_file` が無い構成では 401）。
- web の Ed25519 assertion（`HumanAttestation`）。鍵・検証は Live View と同じ（`browser_live::verify_signature`。公開鍵が無ければ
  403 `live_view_disabled`）。`payload` は `DeviceClaims`（`deny_unknown_fields`）で、`purpose`
  （`device_register` / `device_resume` / `device_list` / `device_revoke`）が端点と一致し、`owner_session_id`・`actor_id` が空でなく、
  `expires_at` が daemon の時計で現在から 30 秒以内の未来であること。登録・一覧・失効は `owner_session: true` を要する。
  本文・path の値（名前・hash・`device_id`・`next_hash`・`readonly`）は claims と一致しなければならない。
  いずれかに反すれば 403 `not_owner_session`。
- GET と DELETE は本文を持てないので、assertion を header `x-celeris-assertion-payload` と `x-celeris-assertion-signature` で渡す。

秘密の値は daemon に来ない（web が `sha256("celeris-device\0" + secret)` の小文字 hex を送る）。応答・events のどこにも hash を返さない。
時刻は `ApiState` に注入した時計（UNIX 秒。試験は `ApiState::with_clock` で差し替える）。`TrustedDevice` の時刻欄はすべて UNIX 秒。

#### 3.131.1 `POST /browser/trusted-devices` → 201 `TrustedDeviceResult`

本文 `TrustedDeviceRegisterBody` `{name, secret_hash, assertion}`（claims の `name`・`presented_hash` と一致）。daemon が ULID の `id` を振り、
期限は `now + 90 日`（使うと延長。絶対上限なし）。`trusted_device_registered` を actor 付きで追記する。

- 有効な端末が既に 5 台: 409 `device_limit`（`limit: 5`）。`trusted_device_rejected`（`reason = limit`）を残す。古い端末を自動で落とさない。
- 名前が空・64 文字超、hash の形が不正: 422 `device_invalid`。

#### 3.131.2 `POST /browser/trusted-devices/verify` → 200 `TrustedDeviceResult`

本文 `TrustedDeviceVerifyBody` `{device_id, presented_hash, next_hash?, readonly?, assertion}`。

- 通常（`readonly` 省略か `false`、`next_hash` 必須）: 1 つの IMMEDIATE transaction で、現行の hash と一致すれば `next_hash` へ回転し、
  `last_used_at = now`・`expires_at = now + 90 日` にして `trusted_device_used` を追記する。回転前の hash の再提示は端末を `reuse` で失効させる。
- `readonly: true`（`next_hash` を付けない。付ければ 422 `device_invalid`）: web-follow の probe 用。判定だけを返し、回転・最終使用・期限・
  失効・event のいずれも書かない。
- 未知の id・不一致・失効済み・期限切れ・再提示: 403 `device_rejected`（理由は応答で区別せず、通常の検証では `trusted_device_rejected` の
  `reason` にだけ残す）。

#### 3.131.3 `GET /browser/trusted-devices` → 200 `TrustedDeviceList`

`{devices, limit, now}`。`devices[]` は失効・期限切れも含めて新しい順で、`id`・`name`・`method`（`cookie`）・`created_at`・`last_used_at`・
`expires_at`・`absolute_expires_at`・`revoked_at`・`revoked_reason`（`owner` / `reuse`）・`actor`。hash は含まない。`now` は daemon の時計で、
画面が期限切れを判定するのに使う。

#### 3.131.4 `DELETE /browser/trusted-devices/{id}` → 200 `TrustedDeviceRevokeResult`

claims の `device_id` が path と一致すること。行を即時に失効させ（`revoked_reason = owner`）、`trusted_device_revoked` を actor 付きで追記する。
`{revoked, device}` の `revoked` は今回失効させたか（既に失効済みなら `false`・event なし）。未知の id は 404 `device_not_found`。

### 3.132 ブラウザの site policy と grant の credential 設定（ADR 2026-10-08-browser-prod-enablement D3）

site policy（ログインの exact origin・URL・selector。秘密は持たない）の正本は DB の `browser_site_policies`（migration 0060）。
全端点が**管理系**（daemon token）。web は owner session を要求してから呼ぶ。daemon の broker control は手動登録のたびに DB を
読む（`task_api::browser::StoreSitePolicies`）ので、変更は daemon の再起動なしに次の判定から効く。変更は同じ transaction で
追記専用の `browser_site_policy_events`（`policy_id`・`op`〈`upsert` / `delete`〉・`source`・`actor`。URL・selector は載せない）に残す
（site policy には task_id が無いので、`org_browser_events` と同じく task の events とは別の流れ）。

config の `[[api.browser_site_policies]]` は空の DB に入れる種: daemon 起動時に検証し（失敗は起動エラー）、DB に同じ `policy_id` が
無いものだけを `source = config` で入れる。DB にあれば DB が勝つ。

#### 3.132.1 `GET /browser/site-policies` → 200 `SitePolicyList`

`{items}`。`items[]` は `policy_id` 昇順の `BrowserSitePolicyRecord`（`policy_id`・`exact_origin`・`login_url`・`password_selector`・
`submit_selector?`・`source`〈`api` / `config`〉・`created_at`・`updated_at`）。

#### 3.132.2 `PUT /browser/site-policies/{policy_id}` → 201（作成）/ 200（置換） `SitePolicyPutResult`

本文 `SitePolicyPutBody` `{exact_origin, login_url, password_selector, submit_selector?}`（`deny_unknown_fields`）。`policy_id` は
`[A-Za-z0-9._-]` の 1〜64 文字。ADR-0110 D2 の形式検証（`TrustedSitePolicy::validate`）に落ちれば 422 `site_policy_invalid`
（`reason` に固定 code。id の形・本文の形は `policy_id` / `body`）。応答 `{created, policy}`。置換は `source = api` にする。

#### 3.132.3 `DELETE /browser/site-policies/{policy_id}` → 204

いずれかの組織のノードの grant の `credential_policy_ids` が参照している、または未解決（`pending` / `registered` / `approved`）の
browser wait が参照していれば 409 `site_policy_in_use`（`node_ids`・`wait_ids`）。無ければ 404 `site_policy_not_found`。

#### 3.132.4 `PATCH /org/{id}/browser-settings` の追加欄

- `credential_use: bool`: `true` は grant の `allowed_actions` に `credential_use` を加える（欄が無い grant は Phase 1 の集合を実体化して
  から）。`false` は外す。`allowed_actions` の任意編集は開けない。使用は毎回人の承認のまま（`BrowserAction::ALWAYS_APPROVED`）。
- `credential_policy_ids` の各 id が `browser_site_policies` に無ければ 422 `unknown_site_policy`（`policy_ids`）。
- 変化は従来どおり `org_browser_events` の before/after（`allowed_actions` を含む）に残る。

### 3.133 評価 run の試行（ADR 2026-10-11-llm-source-model-routing-evaluation 付記 2026-10-12「評価 run の受け口（eval-dispatch）」）

評価 run 1 試行 = harness 固定・source×model 固定・新 session・新 worktree の run 1 本。行の正本は `eval_trials`（migration 0076）。
この API は行を投入・観測・取り消すだけで、run は dispatcher の `eval_trials` 段が起こす（評価予約枠 `[routing_eval] reserved_runs` の中だけ）。
採点用の `check_cmd` は worker にも API の利用者にも見せない: 応答の型（`EvalTrialView`・`EvalTrialSummary`）に欄が無い。
書き込み（POST）は他の書き込み API と同じ認証（daemon token を設定していれば bearer 必須）。

#### 3.133.1 `POST /routing-eval/trials` → 201 `EvalTrialsCreated`

本文 `EvalTrialsCreateBody` `{manifest_sha, trials[]}`（`deny_unknown_fields`）。`trials[]` は
`{problem_id, trial_no, source_id, model_id, harness_id, repo, base_commit, objective, check: {cmd, timeout_secs?}}`
（`timeout_secs` の既定は 900、上限 86400）。応答は `{batch_id, trials: [{trial_id, problem_id, trial_no, status}]}`。

- **冪等**: `(manifest_sha, problem_id, trial_no, source_id, model_id, harness_id)` が既にある試行は行を作らず既存行を返す
  （`batch_id` も既存のまま。再送で二重に評価しない）。
- 400 `eval_trial_invalid`（`detail` に全ての理由を `; ` 区切りで並べる）: 空の `trials`・256 件超・空欄
  （`manifest_sha` / `problem_id` / `base_commit` / `objective` / `check.cmd`）・daemon が知らない
  `source_id` / `model_id` / `harness_id`・`repo` のディレクトリが無い・`timeout_secs` が 0 または上限超・同じ batch 内の重複試行。
  id の照合先は daemon の設定（`[[providers]]` の adapter・model・lane 束縛・解決した LLM source）・routing catalog
  （`GET /llm/routing/catalog` と同じ snapshot）・`[[genres]]`＋組み込み harness。source は `-`/`_` と大文字小文字を区別しない
  （`claude-oauth` = `claude_oauth`）。照合先が空の欄（最小構成の daemon）はその欄を検査しない。
- 400 `bad_request`: JSON の構文誤り・未知欄・型違い・query を付けた。

#### 3.133.2 `GET /routing-eval/trials` → 200 `EvalTrialList`

`{trials: [EvalTrialView]}`（投入順）。query は `batch_id` と `status`（`queued|running|scoring|passed|failed|error|cancelled`）だけ。
`EvalTrialView` は `trial_id`・`batch_id`・`manifest_sha`・`problem_id`・`trial_no`・`source_id`・`model_id`・`harness_id`・
`harness_version`・`repo`・`base_commit`・`check_timeout_secs`・`status`・`run_id`・`decision_id`・`worktree_path`・`check_exit`・
`timed_out`・`error`・`created_at`・`started_at`・`finished_at`。`check_cmd` と `objective` は返さない。
`worktree_path` は daemon が作業ツリーの用意を始めた tick から入る（試行が `queued` のまま用意と予約枠を待つ間も）。run を起こさないまま
終端（`cancelled` / `error`）になった試行は、daemon が作業ツリーを片付けた後 `null` に戻る（用意の git が走っている間に終端になった試行は、
その git が返った後の tick で片付ける。ADR 2026-12-13-tick-git-nfs-stall §23 と付記）。
未知の `status` は 400 `eval_trial_invalid`、未知の query は 400 `bad_request`。

#### 3.133.3 `POST /routing-eval/trials/{trial_id}/cancel` → 200 `EvalTrialView`

`queued` / `running` の試行を `cancelled` にする（`finished_at` を書く）。応答は取り消した行。
`running` の run 自体を止めるのは dispatcher 側（この端点は行の状態だけを変える）。
`scoring`・終端（`passed` / `failed` / `error` / `cancelled`）は 409 `eval_trial_not_cancellable`、無い id は 404 `eval_trial_not_found`。
本文は取らない（空か `{}`）。

### 3.134 TS 制御層の領域の mode と generation（ADR 2026-11-02-ts-control-layer-boundary (d)・付記 S2-4・S2-5・S5-1・S5-4）

領域（`lane_rules`・`route_priority`・`cos_digest`・`execution_gate`）ごとの mode と active generation の正本は表 `script_domain_modes`（migration 0103、`cos_digest` の行は migration 0104、`canary_bps` は migration 0105、`execution_gate` の行は migration 0109）。
mode は `rust` → `compare` → `canary` → `ts`。全領域で全 mode を受ける（付記 S5-4）。
config の欄は無い（mode は DB の表が持つ）。CLI は `celerisctl script domains` と `celerisctl script mode <domain> rust|compare`。

#### 3.134.1 `GET /script/domains` → 200 `ScriptDomainList`

`{domains: [ScriptDomainView], guard_halted}`（`domain` の順）。`ScriptDomainView` は `domain`・`mode`・`generation_id`・
`bundle_sha256`・`generation_state`（`rust` ではどれも `null`）・`canary_bps`（`canary` 以外は `null`）・`version`（CAS の版）・
`updated_at`・`updated_by`。`guard_halted` は script-guard の全体の停止の理由（止まっていなければ `null`）。query は取らない（付けたら 400）。

#### 3.134.2 `PUT /script/domains/{domain}/mode` → 200 `ScriptDomainModeResult`

本文 `ScriptDomainModeBody` `{mode, expected_version, generation?, canary_bps?, reason?}`（`deny_unknown_fields`）。`generation` は
`compare`・`canary`・`ts` で使う generation の `bundle_sha256`（必須。`rust` では書かない）。`canary_bps` は `canary` の比率
（1〜9999 の万分率。`canary` では必須、他では書かない）。応答は `{changed, event_id, domain: ScriptDomainView}`。

- 表の更新は `UPDATE … WHERE domain=? AND version=?` の CAS で、同じ transaction で追記専用の `script_domain_events` に
  `script_domain_mode_changed`（`actor` は要求の主体、`reason` は本文の `reason`）を書き、generation の状態を動かす（付記 S5-2）。
- 同じ mode・同じ generation・同じ `canary_bps` への変更は表も記録も変えずに 200（`changed: false`、`event_id: null`）。
- 404 `script_domain_not_found`: 未知の領域名。
- 403 `script_mode_requires_human`: `canary`（`canary_bps` の変更を含む）・`ts` への切り替えを人の API token 以外の主体
  （外部 operator・MCP・CoS・`system:*`）が求めた。
- 422 `script_mode_requires_previous_stage`: `canary` の元が同じ generation の `compare`（または `canary`）でない、`ts` の元が同じ
  generation の `canary` でない（`rust`・`compare` からの直行、generation の同時変更）。戻し（`→rust`、`canary`・`ts`→`compare`）は
  認証された誰でも行える。
- 422 `script_canary_not_ready`: `compare→canary`・`canary→ts` で script-guard の計数が (f) の「進む条件」を満たさない
  （`extra.readiness` に計数）。
- 409 `script_guard_halted`: script-guard の全体の停止の間に `rust` 以外を求めた（`extra.halted` に理由）。
- 409 `script_domain_version_conflict`: `expected_version` が表の `version` と違う（`extra` に `expected_version` と `version`）。
- 422 `script_checkpoint_incompatible`: 別の generation へ移るとき、その manifest の `checkpoint_versions` が保存済みの版を含まない（付記 S5-5）。
- 422 `script_generation_invalid`: `compare`・`canary`・`ts` に `generation` が無い・`rust` に `generation` がある・その
  `bundle_sha256` の generation が無い・`loaded`・`active` でない・manifest の `domains` にその領域が無い・`canary_bps` が範囲外か
  `canary` 以外に付いている。
- 400 `bad_request`: JSON の誤り・未知欄・未知の mode 名・query を付けた。
- どの拒否でも表・`script_domain_events`・`script_generation_events` は変わらない。
- CoS は `/cos/operations` の `script_domain.mode_set`（admin の ALLOWED）で同じ関数を呼ぶ。直接の PUT は 422
  `cos_audit_context_required`。CoS の `canary`・`ts` は effect の前に 403 `script_mode_requires_human`（`human_only`）で rejected に
  なる。本番で mode を変えるのは人の手順で、進行中の測定 daemon では切り替えない（境界 ADR (g)）。

#### 3.134.3 generation の一覧・登録・退役（付記 S5-1）

- `GET /script/generations` → 200 `ScriptGenerationList` `{generations: [ScriptGenerationView]}`（古い順）。`ScriptGenerationView` は
  `id`・`bundle_sha256`・`host_api`・`schema_sha256`・`state`（`loaded`・`active`・`draining`・`retired`・`invalid`）・`domains`・
  `checkpoint_versions`・`created_at`・`updated_at`。
- `POST /script/generations` 本文 `{bundle_sha256}`（64 桁の小文字 hex）→ 200 `ScriptGenerationView`。bundle の本文は受け取らない
  （`script-deploy` が `<state_dir>/script-bundles/<bundle_sha256>/` に置く）。daemon（`ScriptGenerationControl`）が新しい isolate で
  load・検証し、`loaded` で記録する。同じ hash が `loaded`・`active`・`draining` なら何も変えずに今の行を返し、`retired` なら
  load し直して `loaded` に戻す。422 `script_generation_invalid`（hash の形・検証の失敗。失敗は `invalid` で記録される）、422
  `script_generation_invalidated`（`invalid` の hash）、409 `script_generation_limit`（生きた generation が 2 つ）、409
  `script_bundle_not_deployed`（配備先の dir が無い。表に行を書かず、`script-deploy` の後に同じ hash で登録し直せる）、503
  `script_runtime_unavailable`（daemon に `[script]` が無い）。
- `POST /script/generations/{id}/retire` 本文 `{reason?}`（空でもよい）→ 200 `ScriptGenerationView`。`loaded`・`draining` を
  `retired` にする。404 `script_generation_not_found`、409 `script_generation_active`、409 `script_generation_transition`
  （`retired`・`invalid` から）、503 `script_runtime_unavailable`。
- 登録と退役は人・外部 operator・CoS operations（`script_generation.register`・`script_generation.retire`）が行える。

#### 3.134.4 `POST /script/guard/clear` → 200 `ScriptGuardClearResult`

本文 `{reason}`。script-guard の全体の停止（付記 S5-7 の `halted`）を解く。人の API token の主体だけ（他は 403
`script_mode_requires_human` で、表も記録も変えない）。止まっていなければ `{cleared: false}` で何も変えない。CoS の operation には
無い（EXCLUDED `human_only`）。

#### 3.134.5 `/script/behavior-changes`（ADR 2026-11-03-ts-intended-behavior-change D4）

- `GET /script/behavior-changes` → 200 `ScriptBehaviorChangeList`（`changes`: 全版の行〈`state` は `approved`・`revoked`・`superseded`〉、
  `events`: 追記専用の記録）。
- `POST /script/behavior-changes` 本文 `{spec, spec_sha256, reason}` → 200 `ScriptBehaviorChangeApproveResult`。人の API token の主体だけ
  （他は 403 `script_behavior_change_requires_human` で表も記録も変えない）。422 `behavior_change_invalid`（形・`supersedes` の食い違い）・
  `behavior_change_domain_unsupported`（今は `cos_digest` だけ）・`behavior_change_hash_mismatch`、409 `behavior_change_version_taken`・
  `behavior_change_version_not_newer`・`behavior_change_retired`。同じ hash が承認済みなら `{changed: false}`。
- `POST /script/behavior-changes/{spec_sha256}/revoke` 本文 `{reason}` → 200 `ScriptBehaviorChangeRevokeResult`（認証された誰でも。
  未知の hash は 404 `behavior_change_not_found`）。
- 承認済みの仕様は、`cos_digest` の比較で差分が期待差分と byte 一致したときだけ outcome `explained` にする。CoS の operation には無い
  （EXCLUDED `human_only`・`script_api_only`）。

#### 3.134.6 `/script/domains/{domain}/exhaustive-runs`（ADR 2026-11-04-lane-rules-exhaustive-evidence D7）

- `POST` 本文 `{generation, reason}`（`ScriptExhaustiveRunBody`。未知欄は 400。どちらも必須）→ 202 `ScriptExhaustiveRun`
  （`state` は `running`。実行は daemon の中で続く）。`generation` は領域の mode の行（`compare`・`canary`）が指す generation の
  `bundle_sha256`。対象はその generation の isolate そのもので、入力は Rust 側で列挙した 19,683 通りを正順・逆順の 2 回、
  live と同じ 50 ms の deadline で流す。live の計数（`script_guard_state`・`script_compare_log`）は変えない。
  - 主体は人（`human:*`）と外部 operator（`operator:*`）の token だけ。他は 403 `script_exhaustive_requires_operator`
    （CoS の run credential の直接の POST も通らない）。
  - 404 `script_domain_not_found`、422 `script_exhaustive_domain_unsupported`（`lane_rules` 以外）、422
    `script_generation_invalid`（`reason` が空）、409 `script_exhaustive_mode_conflict`（mode が `compare`・`canary` でない、または
    `generation` が今の行と違う）、409 `script_exhaustive_running`（`extra.running_run_id`）、409 `script_guard_halted`、503
    `script_runtime_unavailable`（`[script]` が無い・standby）。どの拒否でも表を変えない。
- `GET` → 200 `ScriptExhaustiveRunList`: `domain`、`generation`（今の行の `bundle_sha256`、`rust` では `null`）、`standing`
  （`not_applicable`・`missing`・`passed`・`failed`。今の generation と今の binary の `reference_sha256` に対する立場）、
  `reference_sha256`、`runs`（新しい順、最大 50 行）。認証された誰でも読める。
- CoS の operation には無い（EXCLUDED `script_api_only`。包むと 422 `cos_operation_not_allowed`）。昇格（`→canary`・`→ts`）は今までどおり
  人の token だけで、`lane_rules` は `standing` が `passed` のとき連続 100 件・窓の timeout と失敗 0 件で通る（§3.134.2 の 422 の
  `readiness.exhaustive`・`readiness.required` が読み取り口）。

### 3.135 案件の概要・chat の案の採否・publish manifest（ADR 2026-11-23-project-observability-publish）

3 つの口（エンドポイント 246〜248）を足した。新しい表・migration・event の種類は無い。概要と manifest の状態は読むたびに既存の行・event・成果物から導き、保存しない。
採否は同じ thread の人の message 1 件として書く。Celeris は署名を受けても外へ何も送らない（D3.5）。

#### 3.135.1 `GET /projects/{id}/overview` → 200 `ProjectOverview`

案件の概要（`celeris.project-overview/1`）。読むだけで、どの表にも書かず、cache も持たない（D1・D5）。読める主体は `GET /projects/{id}` と同じ。MCP の道具は無い。
導出は `task_ops::project_overview::overview`、handler は `crates/task-api/src/handlers/project_overview.rs`。O14 の manifest の状態は §3.135.3 と同じ関数 `crate::publish::manifest_status` から写す。

- 応答 `ProjectOverview`: `schema`（`celeris.project-overview/1`）、`project_id`、`generated_at`（RFC 3339）、`request_sha256`（`Project.request` の sha256。本文は `GET /projects/{id}`）、
  `items[]`（14 件、下の順）、`warnings[]`、`truncated[]`（`entries` が上限 50 件で切れた項目の key）。
- `ProjectOverviewItem`: `key`、`recorded`（記録が無ければ `false` で `mark` を省く）、`mark?`、`entries[]`。`ProjectOverviewEntry`: `id`、`mark`、`detail`（項目ごとの JSON）、`links[]`。
- 印 `ProjectOverviewMark` は 4 語: `confirmed`（確認済み）・`estimated`（推定）・`needs_decision`（要判断）・`contradicted`（矛盾・反証）。子 2 の `confidence` と同じ語。
  `needs_decision` と `contradicted` の entry は強い警告になる（O3 は回答待ちの版の候補だけ、O13 は対象外）。
- `ProjectOverviewWarning`: `code`、`item`（項目の key）、`strong`、`entry?`、`links[]`。文は Web が `code` から組む。code は印の `needs_decision`・`contradicted` と、
  `strategy_stale`・`refute_unapplied`・`evaluation_invalid`・`evaluation_unsupported`・`citation_stale`・`budget_exceeded`・`cost_unknown`・`controller_blocked`・
  `manifest_invalid`・`signoff_stale`、manifest の強い警告 `manifest_confidential`・`manifest_blocking_question`。

14 項目（`items[].key`。この順）:

| # | key | 導く元 | entry の link |
|---|---|---|---|
| O1 | `original_goal` | `Project.request` の sha256 だけ | — |
| O2 | `approved_strategy` | 決定 `strategy-approve-v<n>` から系列ごとの承認済みの最新の版と回答待ちの版 | `artifact`・`task` |
| O3 | `candidates` | 戦略の文書の候補の比較。回答待ちの版の候補は `needs_decision` | 文書の参照 |
| O4 | `hypotheses` | 戦略の文書の仮説の `confidence` | 文書の参照 |
| O5 | `verification` | 仮説を識別する候補の実験の task と、その証拠の件数（support・refute・unknown） | 実験の task ごとに `task`・`notebook`・`log` |
| O6 | `refutations` | 文書の refute の証拠と評価の記録の `refuted[]` | 文書の参照 |
| O7 | `latest_findings` | strategy root の最新の評価の記録（3 軸と `negative_result` を別の entry にする） | 評価の参照 |
| O8 | `discussion_sources` | 案件 thread の新しい 50 件の message のうち、外部の文・案・引用を持つもの | `chat`（`state` 付き） |
| O9 | `experiments_and_tasks` | 戦略を付けた `task.create` で作られた実験の task（X(v)） | `task`・`log`・`git`（`task_id` 付き） |
| O10 | `budget_spent` | X(v) の task の木の消費（`project_root_totals`）と候補の予算の和。超過は `contradicted` | 実験の task ごとに `task`・`log` |
| O11 | `next_verification` | task の無い open の候補の実験、保留した前提の再検討の条件、評価の `next` | 文書・評価の参照 |
| O12 | `pending_human_decisions` | 案件の task の未回答の決定と、採否の無い chat の案。1 件以上なら `needs_decision` | `task`・`chat` |
| O13 | `risks` | 警告の code ごとの件数。強い警告があれば `contradicted` | 警告の link |
| O14 | `publish_readiness` | 決定 `publish-signoff-v<n>` から manifest ごとの最新の版。違反・file の上書きは `manifest_invalid`、`stale`・`superseded` の署名は `signoff_stale` | `artifact`・`task` |

drill-down の link `ProjectOverviewLink`（`kind` で区別する 7 種。D1.4）:

- `task {task_id}`、`artifact {task_id, name, sha256}`、`notebook {task_id, name}`（name が `.ipynb` で終わる成果物）、`log {task_id, run_id}`、
  `git {repo, sha, task_id?}`、`literature {url?, path?, sha256?}`（`https://` の URL か Knowledge の path）、`chat {thread_id, message_id, revision, sha256, state?}`。
- 実験の task（O9 の X(v)）の drill-down は、その task の `runs` の索引と event から読む: `log` は最後の run（`runs` の索引の `started_at` の順）、
  `notebook` は `ArtifactProduced` のうち name が `.ipynb` で終わるもの、`git` は最後の `IntegrationMerged` の repo の名前と head の sha（`task_id` はその実験の task）。
  `log` は O5・O9・O10、`notebook` は O5、`git`（`task_id` 付き）は O9 に出る。文書の参照の `commit` も、実験の task の取り込みの sha と一致すれば `git` に `task_id` が付く。
- 別の案件の task・thread と `https://` でない URL は link にしない。

エラー: 不明・不正な id は 404 `project_not_found`、クエリは受け付けない（400）。

#### 3.135.2 `POST /chat/threads/{t}/messages/{m}/review` → 202 `ChatPostMessageResponse`

人が chat の案を採用・却下・コメントする（D2.1〜D2.3）。案は、author が `mcp:` で始まる外部 LLM の案、人の取り込み（`human_paste`・`markdown_import`）、CoS の戦略の添付の 3 種
（`ChatMessageProposal.kind`: `external_llm`・`human_import`・`cos_strategy`）。handler は `crate::chat::proposal_review`、記録は `task_core::proposal_review`。

- 本文 `ProposalReviewRequest`: `verdict`（`adopt`・`reject`・`comment`）、`expected_revision`・`sha256`（人が見た案の revision と本文の sha256。CoS の案は `attachment` で添付を指し、`sha256` はその添付の sha256）、
  `attachment?`、`note?`（2,000 文字まで。`comment` では 1 文字以上が要る）、`client_message_id?`（同じ key と本文は前に書いた採否を返す）。未知の欄は 400。
- 採否は同じ thread の人の message 1 件として `metadata_json.proposal_review` 付きで書く（案の本文は写さない）。`adopt` は子 2 の経路（task の成果物と決定 `strategy-approve-v<n>`）に進めという人の指示で、承認ではない。
- 案の状態は保存せず、読むたびに導く: `ChatMessage.proposal`（`ChatMessageProposal`: `kind`、`review_state`〈`pending`・`adopted`・`rejected`・`commented`・`stale`〉、`review_message_id?`、`reviewed_by?`、`reviewed_at?`）。
  外部の文には `ChatMessage.external`（`ChatMessageExternal`: `source_kind`、`source_label`、`untrusted`）が付く。
- 権限: `Principal::Human` だけ。operator（relay を含む）・MCP の client・CoS の run・認証の無い呼び出しは 403 `proposal_verdict_requires_human`。
  CoS の operation に無い（registry の EXCLUDED `human_proposal_verdict`）。MCP の道具も無い。
- エラー: 403 `proposal_verdict_requires_human`、409 `proposal_review_stale`（見た revision・本文・添付と違う、撤回済み）、422 `proposal_review_not_a_proposal`（案でない message）、
  422 `validation`（note・要求の形）、503 `cos_unavailable`（CoS chat が無効）、thread・message の誤りは chat の共通の code。

#### 3.135.3 `GET /tasks/{id}/publish/{manifest_id}?version=` → 200 `ManifestView`

publish manifest（`celeris.publish-manifest/1`、task の成果物 `publish/<manifest_id>/v<n>.json`）の 1 版を表示する（D3）。`version` を省けば最新の版。読むだけで、検査の違反と署名の状態は読むたびに導く（D3.4）。
route は `crates/task-api/src/decisions.rs`、導出は `crate::publish::manifest_status` と `task_core::publish`。

- 応答 `ManifestView`（欄の順は人が読む順）: `task_id`、`project_id?`、`manifest_id`、`version`、`versions[]`（同じ id の版、昇順）、`name`、`recorded_sha256`（`ArtifactProduced` の値）、
  `current_sha256?`（file の今の byte 列）、`file_matches_record`、`violations[]`（`ManifestViolation`: `rule`・`code`・`path`・`detail`）、`unsupported_claims[]`、`strong_warnings[]`、`target?`、
  `claims[]` → `evidence[]` → `reproduction[]` → `limitations[]`・`open_questions[]` → `signoff`。
- `signoff`（`ManifestSignoffView`）: `state`（`unsigned`・`signed`・`rejected`・`stale`・`superseded`）、`key`（`publish-signoff-v<n>`）、`decision_id?`、`decision_status?`、`answered_by?`、`answered_at?`。
  署名は §3.125.13 の `POST /decisions/{id}/answer` で人が `sign` を選ぶことだけ（人以外は 403 `publication_requires_human`）。
- 違反の code: `publish_manifest_invalid`（形・根拠の無い claim・解決しない参照・矛盾・不確実性の隠し、file が読めない）、`publish_manifest_stale`（file の上書き）、
  `publish_manifest_refute_removed`、`publish_manifest_secret`、`publish_manifest_other_project`、`publish_manifest_idempotency_conflict`、`publish_manifest_id_conflict`。
- エラー: 404 `task_not_found`、404 `publish_manifest_not_found`（その task にその manifest・版が無い。`manifest_id` を添える）、`version` が正の整数でなければ 400。

---

## 4. SSE `GET /stream`

```
event: hello
data: {"cursor":12345,"now":"…","daemon":{…DaemonSnapshot…}}

event: task.event
id: 12346
data: {"id":12346,"task_id":"01J…","seq":7,"ts":"…","event":{"type":"transitioned","from":"ready","to":"running","reason":"dispatch"}}

event: daemon
data: {…DaemonSnapshot…}

event: heartbeat
data: {"now":"…"}

event: reset
data: {"reason":"cursor_too_old","cursor":20000}
```

| 事項 | 決め |
|---|---|
| 応答ヘッダ | `Content-Type: text/event-stream; charset=utf-8`、`Cache-Control: no-store`、`X-Accel-Buffering: no`。`hello`（と必要なら `reset`）は接続直後に送る |
| 再開 | `Last-Event-ID` ヘッダ（`EventRow.id`）または `?after_id=`（ヘッダが優先）。省略時は「今」（`SqliteStore::latest_event_id()`）から（過去は送らない）。`hello.cursor` が送信開始位置（この id より後を送る）。数値でない `Last-Event-ID` は 400 `bad_request` |
| 取りこぼし | `最新 id − 要求 id > 10,000`（`STREAM_RESET_THRESHOLD`）なら `reset{reason: "cursor_too_old"}`、要求 id が最新より大きい（DB が入れ替わった）なら `reset{reason: "cursor_ahead"}` を `hello` の直後に送り、`cursor` = 最新 id から続ける。クライアントは全体を再取得する |
| `task.event` | 接続ごとの購読ループが `events_since(cursor, 1000)`（`STREAM_BATCH`）を **250 ms 間隔**（`STREAM_POLL_INTERVAL`）でポーリングし、1,000 件読めたら追いつくまで続けて読む。`id:` 行に `EventRow.id`、`data` は `EventRow`。`?task_id=` で 1 タスクに絞る（`hello.cursor` は絞らない）。DB エラーは次のポーリングで再試行する |
| `daemon` | デーモンのスナップショット（`watch`）が変わるたび（= 毎 tick）に `DaemonSnapshot`。値が `null` の間は送らない（`hello.daemon` は `null` になりうる）。`?task_id=` があっても送る |
| `heartbeat` | 15 秒ごと（`STREAM_HEARTBEAT_INTERVAL`）。`StreamHeartbeat{now}` |
| クエリ | `after_id` と `task_id` だけ。他は 400 |
| 接続数 | 定数 16（`MAX_STREAMS`、設定キーにしない）。超過は 503 `too_many_streams` |
| 認証 | 他の読み取りと同じ（Bearer / Host） |
| 終了 | クライアントが切ればサーバは購読ループを止める。celeris の停止時は接続を閉じる |

`data` は 1 行の JSON（`event: <name>\n[id: <id>\n]data: <json>\n\n`）。型は `StreamHello` / `EventRow` / `DaemonSnapshot` / `StreamHeartbeat` / `StreamReset`（§6）。

### チャット stream `GET /chat/threads/{t}/stream`（ADR 2026-10-05-cos-chat-home D2）

`text/event-stream`。`event:` は下の type、`id:` は `chat_events.id` の十進文字列。`data:` は共通の envelope `ChatEvent`: `{"id","type","thread_id","run_id","message_id","at","data"}`（run_id・message_id は対象が無ければ null）。id は thread 内で単調増加する（連番とは限らない）。

| type | data の形 | 表示・適用 |
|---|---|---|
| `message` | `{"message":ChatMessage}` | id ごとに全体を置き換える（queued・確定した返事・system カード） |
| `text_delta` | `{"offset","text"}`（offset は UTF-8 byte） | 現在の本文長と offset が一致するときだけ追記。不一致は履歴を取り直す |
| `status` | `{"phase":"queued\|starting\|thinking\|working\|waiting","summary"}` | 公開の要約だけ。非公開の推論本文は保存しない |
| `tool` | `{"call_id","name","state":"running\|completed\|failed","summary","detail","error","truncated"}` | call_id ごとに更新。detail は redact 後 4 KiB まで |
| `run` | `{"run":ChatRun}` | 開始・停止・終端。終端の後に同じ run の本文差分は送らない |
| `queue` | `{"message_ids","paused"}` | 順序と pause 状態を全置換 |
| `card` | `{"card":ChatCard}` | kind・id ごとに全置換 |
| `thread` | `{"thread":ChatThread}` | 題名・件数・archive の更新 |
| `message_revised` | `ChatMessageRevisedData` `{"message_id","kind":"edit\|retract","revision","previous_revision","previous_text","previous_sha256","by","reason","checkpoint_reset"}` | 人が発言を直した・撤回した記録（前の本文を持つ）。表示は続く `message` event で直す。retention は消さない |

| 事項 | 決め |
|---|---|
| 接続 | 接続時に `after`（または `Last-Event-ID`。両方あって不一致なら 400）より後の event を DB から再生し、そのまま live へ続ける。`after=0` は残っている全 event |
| 永続化 | event は保存してから送る。再送は同じ id。UI は適用済みの id 以下を捨てる |
| heartbeat | 15 秒ごとの SSE コメント（`: heartbeat`）。id を進めない |
| 期限切れ | retention（30 日）で cursor が消えたら HTTP 410 `application/problem+json`（code=`chat-cursor-expired`）。クライアントは `GET /chat/threads/{t}` と messages を取り直す |
| 未来の cursor | 400 |
| 切断 | run の停止とはみなさない |

run の詳細・一覧・終端の `run` event は同じ `ChatRun` を返す。一覧は新しい run から順に返し、`items` と `next_before`（末尾なら null）でページングする。不明または別 thread の `before` は 400。

CoS chat の `usage` は worker の Terminal Usage を保存したもので、`input_tokens`・`output_tokens`・`cache_read_tokens`・`cache_creation_tokens`・`cost_usd`（名目 USD、請求額ではない）・`session_resumed`・`duplicate_reads` を含む。usage を報告しない harness や旧 run では `usage` 自体を省略する。未知の cache・cost・session 指標を 0 として補完しない。既存の fresh retry がある場合は、報告された試行の token・cost・duplicate_reads を加算し、両試行で項目が取得できなければその項目は不明とする。`session_resumed` は最後に usage を報告した試行の値。既存の `session_mode` は最終 session 選択のまま。

`skill_reads` は stream の `tool_use` で観測した `Skill` 呼び出しと `.claude/skills/**/SKILL.md` の `Read` の合計（再試行を含む）。tool_result や通常ファイルの Read は数えない。これは観測回数であり、harness 内部の暗黙の読み込みは不明。`first_output_at` は最初の空でない本文差分の時刻で、thinking/status/tool は含めない。`latency_ms` は保存した `started_at` → `finished_at`、`time_to_first_output_ms` は `started_at` → `first_output_at` のミリ秒差。本文差分がなければ first output の指標を省略する。これらは dispatcher の時計で計測する。prompt・skill 配送・session 選択・rollover の条件は変えない。

run の詳細（`tool` の大きな出力など）は `GET /chat/threads/{t}/runs/{r}/events` で必要なときだけ読む。

クライアント（BFF）の規約: `task.event` を受けたら該当画面のデータを**再取得**する（イベント本体から状態を組み立てない。真実は DB）。`celerisctl` による書き込みも同じ経路で流れる（in-process 通知は使わない。ADR-0013 D6）。

---

## 5. 派生値の計算規則（task-ops / task-api）

**`crates/task-ops`** の関数として実装し、`celerisctl show --json` / `celerisctl` の各コマンド / `task-api` / ディスパッチャが同じ関数を使う。GUI は結果を表示するだけ（規則を再実装しない）。関数はモジュールの下にある（`lib.rs` から再輸出していない）。

### 5.1 受信箱（`task_ops::inbox::inbox(store, snapshot, ctx: &ViewContext, now, evidence)`）

`GET /api/v1/inbox/items` の `kind: "integration_request"` は、未回答の統合依頼を `(task, target_sha, source_sha)` ごとに 1 件だけ返す。一般通知の `GET /api/v1/notifications` には載せない。管理者は `POST /api/v1/inbox/items/{id}/answer` に `{"option":"integrated"|"declined"|"retry", "note":"任意のメモ"}` を送る。回答は task の `IntegrationAnswered` 事象として追記され、その依頼は受信箱から消える。未知または回答済みの id は 404。

KB の取り込み待ち（`GET /knowledge/inbox` の候補）は `GET /api/v1/inbox/items` に出さない。`InboxKind` に `knowledge_review` は無く（人の決定 2026-10-08、ADR-0133 末尾の付記）、`GET /api/v1/inbox/items/knowledge_review` と answer は 404 `inbox-item-gone`。候補は知識画面で `POST /knowledge/inbox/{id}/accept|reject`（§3 の 94・95）で扱う。通知にも代わりの項目は作らない。

`Inbox { approvals, questions, drafts, attention, browser_waits, decisions, counts }`。`evidence` は task-api が渡す関数で、`<ws>/runs/<run_id>/result.json` の `evidence[]` を読む（読めなければ `[]`）。

| 区画 | 抽出 | 各項目の埋め方 | 並び |
|---|---|---|---|
| `approvals[]` | `kind == approval && status == ready` | `parent` = `parent_id` のタスク（無ければ `null`）。`criterion_idx` / `attempt` は title を `Approval needed: <title> — criterion <idx> (attempt <n>)` として解析（`view::parse_human_approval_title`）。解析できなければ `null`。`criterion_text` = 親の `acceptance[idx].text`（無ければ approval の `objective`）。`requested_at` = `ApprovalRequested` の `ts`（無ければ `created_at`）。`last_run` = 親の `last_run_id` の `RunSummary`。`evidence` = その run が `done` のときだけ。`other_verdicts` = 親の同 run の `ReviewVerdict`。`artifacts[]` = `ApprovalArtifact{idx, ...ArtifactRef}`（`ArtifactRef` を flatten。`idx` は `GET /tasks/{parent}/artifacts/{idx}` の添字）。`knowledge_pages[]` = 親の `Check::KnowledgePage`。`previous_decisions` = 親の他の Approval 子（同じ `criterion_idx`）の `ApprovalDecided` | `requested_at` 昇順 |
| `questions[]` | `status == blocked` のうち、browser の wait・クラスタの job 待ち・工程の途中確認（phase gate）・計画の承認（plan gate）で止まっているものを除く | `question` = §5.5。`asked_at` = その `WorkerFinished`（または `QuestionRaised`）の `ts`。`run_id` = 同。`previous` = `answers_from_events`。`approval_id`（そのタスクに保留中の承認があるとき） | `asked_at` 昇順 |
| `drafts[]` | `status == draft` を `parent_id` でまとめる。案件計画の提案は別のグループ（`project_plan: {project_id, version, supersedes}`） | `parent` = Plan 等（`null` = 根）。`plan_summary` = 親の直近 `WorkerFinished.outcome` が `done: ` 始まりならその後ろ。`drafts` = `TaskSummary` | 親の `created_at` 昇順 → 案件計画の提案 → 根 |
| `attention[]` | `type` で分かれる tagged union（`snake_case`）: `failed`（`updated_at >= now − 24h`）、`requeue_limit_near`（`ready && max_requeues > 0 && consecutive_requeues > 0 && consecutive_requeues >= max_requeues − 1`）、`unroutable`（スナップショット）、`cluster_unavailable`（`WorkspaceSpec::Remote` で終端でないタスクの `ClusterUnavailable` が `ts >= now − 24h` にあるクラスタ。**クラスタごとに 1 件**。`clusters[].connected == true` なら出さない）、`phase_checkpoint`（工程の途中確認待ち。ADR-0074）、`plan_approval`（root の計画の承認待ち。ADR-0079 D8）、`delivery_skipped`（取り込みを見送った root。ADR-0051）、`delivery_prepare_failed`（done task の開いた配送準備の再失敗。配送行から導出） | `failed`: `reason` = 直近 `WorkerFinished.outcome` と直近 run の fail の `ReviewVerdict.reason` を `; ` で結合、`class`（`infra` / `work`）、`delivered_release`。`requeue_limit_near`: `count` / `max`。`unroutable`: `hint` = `worker_hint`、`at` = `last_tick_at`。`cluster_unavailable`: `cluster` / `host`（空なら `clusters[].host`）/ `at` = 最新の `ts` / `tasks` = 該当タスク数 | `at` 降順 |
| `browser_waits[]` | 人の対応（credential の登録・一回だけの承認・拒否）を待つ browser の wait（ADR-0080 D5） | `task_ops::browser::BrowserWaitItem` | |
| `decisions[]` | 未回答の決定の要求（ADR-0079 D7）。回答は `POST /decisions/{id}/answer` | `task_ops::decision::DecisionInboxItem` | |
| `counts` | 各区画の要素数 + `by_status`（status 名 → 件数、DB 全体） | `drafts` は **draft タスクの件数**（グループ数ではない） | |

### 5.2 run の要約（`task_ops::view::runs(rows: &[EventRow]) -> Vec<RunSummary>`）

- `WorkerStarted{run_id, adapter, model, provider}` で開始（`started_at` = `ts`）。同じ `run_id` の `WorkerProgress` を `progress` に、`ArtifactProduced` を `artifacts` に、`ReviewVerdict` を `verdicts` に数える。
- `WorkerFinished{run_id, outcome, end, usage}` で終了（`finished_at` = `ts`）。`RunOutcomeKind` は、構造化された `end` が `Yielded` / `BudgetExhausted` なら `continued`、それ以外は `outcome` の**接頭辞**で決める（ディスパッチャの文字列と対）:
  - `done: ` → `done`
  - `question: ` → `question`
  - `requeue: ` / `infra_requeue: ` → `requeue`
  - `lease_expired`（完全一致）→ `lease_expired`
  - `interrupted: ` → `interrupted`（人のコメントで止めた run。ADR-0044 D2）
  - `continue: ` → `continued`（予算切れ・yield の続き。ADR-0072 D9/D11）
  - それ以外（`error(retryable=…): …`）→ `error`
- `interrupted` と `continued` は失敗ではないので、`bad_news`（ADR-0034）にも `error_cooldown` にも §5.8 の集計にも数えない。
- `outcome_text` は接頭辞を除いた残り（`error` は文字列全体、`lease_expired` は `null`）。
- `WorkerFinished` が無い run は `finished_at = null, outcome = null`（実行中、または回収前）。
- `selection` は `runs` 索引の保存値から後段で埋める。4 欄が揃った run は `{status:"selected", harness_id, source_id, model_id, account_id, basis}`、選択記録が無い導入前の run は `{status:"legacy_unresolved"}`。provider / adapter から推測しない。
- Reviewer run も `WorkerStarted` / `WorkerFinished`（`role: "reviewer"`）を持つので一覧に現れ、`RunSummary.role` が `reviewer` になる（ADR-0014 D1。`role` の無いイベントは `worker`）。Reviewer run の進捗は対象 run に `reviewer run <id>: ` 接頭辞で付き、`reviewer run requeued: ` で始まるものは対象 run の `reviewer_deferrals` に数える。

### 5.3 タイマー（`task_ops::view::timers(task, rows, ctx: &ViewContext, now)`）

- `lease_expires_at` = `task.lease.expires_at`（`running` のとき。`renew_lease` はイベントを出さないので、GUI は `running` の詳細を 5 秒ごとに再取得する）。
- `backoff_until` = `status == ready && attempts > 0` のとき `updated_at + retry_backoff(base, max, attempts)`（`min(base·2^(attempts−1), max)`。`base = 0` なら `null`）。過去なら `null`。
- `consecutive_requeues`（`Transitioned` を新しい順に見て `requeue` を数え `dispatch` は読み飛ばす）/ `consecutive_reviewer_requeues`（最後の `Transitioned` 以降の `REVIEWER_REQUEUED_PREFIX` を数える）は `task_ops::derive` にある。`retry_backoff` / `artifacts_for_run` / `last_run_id` / `latest_question` / `answers_from_events` も同じモジュール。
- `max_requeues` は設定値（`ViewContext`）。

### 5.4 可能な操作（`task_ops::view::actions(task)` / `actions_with_events(task, events)`）

`actions(task)`: `approve`: `status == draft` または `kind == approval && status == ready`。`reject`: `kind == approval && status == ready`。`answer`: `status == blocked`。`cancel`: 非終端。`retry`（§3.63）: `status == failed` または `cancelled`。`edit`（ADR-0044 D1。§3.74）: 非終端。`reopen`（ADR-0044 D2。§3.77）: `status == done` または `failed`（`cancelled` には付かない）。

`actions_with_events(task, events)` は上に events が要る 3 つを足す: `rereview`（`done`、または直前の遷移が `review_fail` の `failed`。ADR-0070 D2。加えて再同期の上限で止まった `reviewing`。reviewer 条件・support task を問わない）、`phase_gate`（`blocked(awaiting_human)`。ADR-0074 D2.4）、`plan_gate`（`blocked(awaiting_plan_approval)`。ADR-0079 D8）。後の 2 つのときは `answer` を出さない。

`TaskDetail.actions` と受信箱の `attention[]` の `task.actions` は `actions_with_events`、`TaskRef` / `TaskSummary` の `actions` は `actions(task)`（ADR-0015 D4）。GUI は `actions` を見るだけでよい。一括承認の API は無い（GUI が 1 件ずつ `POST /tasks/{id}/approve` を呼ぶ。原子性は無い）。

### 5.5 質問文（`task_ops::derive::latest_question(events)`）

events を後ろから見て最初に見つかった質問。次の 2 つを同じように扱う（Reviewer run の `WorkerFinished` は飛ばす）:
- `WorkerFinished{outcome}` が `"question: "` で始まるもの（ワーカーが聞いた。接頭辞を除いた文字列）
- `QuestionRaised{text}`（ディスパッチャが聞いた。ADR-0021 D2）

無ければ空文字列。

### 5.6 検証（`task_ops::add::create_task` の中）

文言は §3.4 のとおり（`OpsError::Validation` → 422）。`title` / `objective` の空白、`parent` / `depends_on` / `project` の存在を検査する（ADR-0014 D3）。`celerisctl add` も同じ関数を通す。テーブル駆動テストは `crates/task-ops/src/add/tests.rs`。

### 5.7 `TransitionResult.cascaded`（`task_ops::gate`。`#[serde(default)]`）

`apply_transition` の前の最新 event id を控え、後で増分を読んで、遷移対象以外の `task_id` に付いた `Transitioned{to: cancelled}` のうち `reason` が `cancel` / `dependency_failed` / `parent_cancelled` のものを `TaskRef` にして返す（同時に他の書き込みが挟まっても過剰には含まれない）。

### 5.8 LLM source 別の集計（`task_api::stats`。task-ops ではなく task-api のメモリ）

- `GET /llm/accounts`で `events_since(0, 5000)` を繰り返して全イベントを走査し、以後は要求のたびに増分だけ読む。**メモリ内の観測値**で、真実ではない（再起動で再計算）。
- `WorkerStarted{run_id, provider}` で run 表に `provider`（dispatch が選んだ route の source ID。`null` なら `"unknown"`）を登録し、`WorkerFinished{run_id, outcome, usage}` で閉じる。分類は §5.2（`continued` / `interrupted` はどの区分にも数えない）。`input_tokens` / `output_tokens` は `usage` の和（`null` は 0）。
- `runs` は `WorkerStarted` の数（実行中を含む）。`by_day` は `WorkerFinished.ts` の UTC 日付で今日を含む直近 30 日、`by_day[].runs` はその日に終わった run の数。
- Reviewer run（`role: reviewer`）も同じ規則で集計に**含める**（ADR-0014 D1）。
- アカウント別（`GET /llm/accounts` の `stats`）は `WorkerStarted.account` と `adapter` の組で同じ規則。

---

## 6. 型

### 6.1 型の出所

型の正は Rust の定義と、そこから生成した `docs/api/v1/api-v1.schema.json`（§7）。この文書には欄の一覧を写さない（写しは古くなる）。欄を知りたいときは schema の `$defs/<型名>` か下のファイルを読む。

| 出所 | 主な型 |
|---|---|
| `crates/task-core/src/`（`model.rs`・`store/` ほか） | `Task`, `TaskId`, `TaskKind`, `Status`, `Tier`, `WorkerHint`, `WorkspaceSpec`, `Check`（`KnowledgePage` を含む）, `Criterion`, `ArtifactRef`（`declared`、既定 `true`）, `Usage`, `Event`, `EventRow`, `ListFilter`, `Page<T>`、案件・リポジトリ・取り込み・delivery・routing の監査などの永続の型（`repos.rs`, `integrations.rs`, `delivery.rs`, `routing_audit.rs` …） |
| `crates/task-ops/src/view.rs` | `TaskRef`, `TaskSummary`, `TaskList`, `TaskDetail`, `Timers`, `CriterionView`, `VerdictView`, `RunSummary`, `RunFiles`, `RunOutcomeKind`, `Action`, `ViewContext` |
| `crates/task-ops/src/inbox.rs` | `Inbox`, `InboxCounts`, `ApprovalItem`, `ApprovalArtifact`, `EvidenceView`, `QuestionItem`, `DraftGroup`, `AttentionItem` |
| `crates/task-ops/src/daemon.rs` | `DaemonSnapshot`, `InFlight`, `InFlightKind`, `CooldownView`, `ProviderLive`, `AccountLive` ほか（task-dispatch が作り task-api が読むので、両者が依存する task-ops に置く。ADR-0013 D3/D4） |
| `crates/task-ops/src/` のその他（`add.rs`, `plan.rs`, `gate.rs`, `graph.rs`, `replay.rs`, `retry.rs`, `decision.rs`, `tree_view.rs`, …） | `NewTaskSpec`, `NewPlanSpec`（`POST /tasks` / `POST /plans` の本文そのもの。`deny_unknown_fields`）, `TransitionResult`, `Graph`, `ReplayReport`, `RetryResult`, `DecisionInboxItem` ほか |
| `crates/task-api/src/types.rs` | HTTP の要求・応答の包み（`Health`, `Problem`, `DecisionBody`, `AnswerBody`, `CancelBody`, `ReopenBody`, `EventsPage`, `RunList`, `ArtifactList`, `DaemonView`, `ConfigView`, `StreamHello`, `StreamHeartbeat`, `StreamReset`, `AccountList`, `SecretList`, `TaskRoutingView` …） |
| `crates/task-api/src/` のその他（`approvals.rs`, `browser.rs`, `knowledge.rs`, `skills.rs`, `docs.rs`, `project_plan.rs`, `reports.rs`, `console.rs`, …） | その module の endpoint だけが使う要求・応答 |

### 6.2 表記の約束

- 全ての公開型が `JsonSchema` を derive し、`crates/task-api/src/schema.rs` の `ApiV1Schema`（1 フィールド = 1 公開型）から辿れる。
- 列挙は serde の表現そのまま（§1）。tagged union（`Event`, `Check`, `AttentionItem` は `type`、`WorkspaceSpec` は `kind`）。
- 要求本文の型は多くが `#[serde(deny_unknown_fields)]`（未知フィールドは 400）。応答の任意の欄は `skip_serializing_if` で省かれることがある（GUI は欠落と `null` を同じに扱う）。

---

## 7. スキーマファイルと生成

| 事項 | 決め |
|---|---|
| ファイル | `docs/api/v1/` に 2 つ。**(1) `event.schema.json`**（ルート `EventRow`。task-core の `store/tests.rs` が一致を検証。`UPDATE_SCHEMA=1 cargo test -p task-core` で再生成）。**(2) `api-v1.schema.json`**（ルート `ApiV1Schema`、`Event` / `EventRow` / `Task` / `DaemonSnapshot` / `Status` などの共有型は `$defs` に 1 回だけ現れる）。**GUI の型生成は (2) だけを読む**（(1) は celeris 自身の契約・テスト用） |
| 生成 | `UPDATE_SCHEMA=1 cargo test -p task-api`（`schemars::schema_for!(ApiV1Schema)`、整形は `serde_json::to_string_pretty`、末尾改行 1 つ）。task-core（`event.schema.json` ほか）と task-worker（`docs/protocol/`）の schema も同じ `UPDATE_SCHEMA=1 cargo test -p <crate>` で再生成する |
| 一致テスト | `crates/task-api/src/schema.rs` の `committed_schema_matches_generated`（生成結果 == コミット済みファイル。差分があれば `schema drift: run UPDATE_SCHEMA=1 cargo test -p task-api` で失敗）と `schema_uses_defs_once_for_shared_types`（共有型が `$defs` にあり `$dynamicRef` を使わない） |
| `GET /schema` | コミット済みのファイル（`API_V1_SCHEMA_JSON`、`include_str!`）をそのまま返す |
| 方言 | schemars 1.x の既定（JSON Schema 2020-12、`$defs`）。`$dynamicRef` は使わない |
| GUI 側 | `web/`: `pnpm gen:types`（`web/scripts/gen-types.mjs`。schema から `web/api/generated/` を生成し、`--check` で差分を検査）。生成物をコミットする |
| 互換性 | フィールドの追加（任意）は v1 のまま。削除・型変更・意味変更は `/api/v2` |

---

## 8. 試験の置き場所

HTTP 越しの試験は `crates/task-api/tests/`（fake の `SqliteStore` と `tempfile` だけで動く。ネットワークは loopback のみ）、派生値の規則の試験は `crates/task-ops/src/*/tests.rs` に置く。`GET /tasks/{id}` の本体は、同じ `ViewContext` で呼んだ `task_ops::view::task_detail` の compact な直列化と byte 単位で一致する（`timers.now` と API が埋める `runs[].files` を除く。`celerisctl show --json` も同じ関数。§3.5）。

---

## 9. 要求の検査と細部の挙動

GUI はこれを契約として扱ってよい（ADR-0013 の実装メモ）。

**要求の検査**（`crates/task-api/src/middleware.rs`）
- 順序: Host → `OPTIONS` の 405 → 認証（`/health` を除く。`/health` は無認証で版と `journal_mode` だけを返す）→ `POST` / `PUT` / `PATCH` / `DELETE` の Origin（403）→ `POST` / `PUT` / `PATCH` の Content-Type（415）と本文サイズ（413）→ ルーティング。
  - 認証が有効な構成では、未定義のパスも 404 より先に 401 になる。
  - `Content-Type` の無い `POST` / `PUT` / `PATCH` は、未定義のパスでも 415 になる。
- 400 `bad_request` / `host_not_allowed` になるもの:
  - Host ヘッダが複数ある要求、absolute-form の URI で authority が許可されない要求。
  - **未知のクエリパラメータ**と、単一値のキーの重複（全エンドポイント）。`status` / `kind` などの一覧のキーは繰り返し指定・カンマ区切りが可。
  - 数値でない `Last-Event-ID`。
- 空文字の `q=` / `cursor=` は指定無しとして扱う。`q` は `title` と `objective`（とコメント本文）を対象にする（ADR-0014 D2、ADR-0044 D4）。

**存在しない id**
- `/events?task_id=<存在しない id>` → 200 で空のページ。
- `/graph?root=<存在しない id>` → 404 `task_not_found`。
- 422 の `errors[].field` は、推定できるときだけ（`title` / `objective` / `acceptance` / `parent` / `depends_on` / `goal` / `answer`）。

**デーモンのスナップショット**
- `DaemonSnapshot.in_flight[]` の `kind: "reviewer"` の `run_id` は **Reviewer run 自身の id**（`WorkerStarted{role: reviewer}` と同じ。ADR-0014 D1）。
- `DaemonSnapshot.task_waits[]` の `unroutable` は「設定に合うプロバイダ／クラスタが無い」タスクだけ。クラスタの多重接続待ち（cooldown 中を含む）のタスクは `cluster` で、`unroutable` には**ならない**（受信箱の `attention[].cluster_unavailable` が代わりに知らせる。ADR-0018 実装メモ M8）。

**SSE**
- 送る順は `hello` →（必要なら）`reset` → `task.event` …（§4）。

**ファイル**（`crates/task-api/src/files.rs`）
- Remote ワークスペースの `runs[].files` とファイル系エンドポイントは、手元の写し `workspace_root/<task_id>` を見る。写しが無ければ 404 `file_not_found`（`workspace directory does not exist`）。64 MiB を超える成果物は `sha256_current` と `sha256_matches` が `null`。
- `run_id` の形式検査は、ワークスペースの解決より先に行う（不正な `run_id` は、ワークスペースが無くても 403）。
- run ディレクトリが無ければ 404 `run_not_found`、ファイルが無ければ 404 `file_not_found`、ディレクトリなら 403。
- 成果物のパスは、空・絶対パス・`..` を含むものを字句的に 403 にしてから canonicalize する。
- クエリは `offset` / `length` / `download` だけ。
- 範囲指定:
  - `Range` の開始がサイズ以上なら 416（空ファイルを含む）。複数範囲・`end < start`・`bytes=-0` も 416。
  - `bytes` 以外の単位は無視して全体を 200 で返す。
  - `Range` と `offset` / `length` を同時に指定すると 400。
  - `offset` / `length` は 200（`offset == size` は空の本文）。`offset > size` は 416。

**運用ログ（ADR-0015）**
- API は要求ごとに `method` / `path` / `status` / `duration_ms` / `request_id`（= `X-Request-Id`）を記録する。既定は `debug`、**1 秒以上かかった要求は `warn`**（`slow api request`）。`GET /stream` は長時間つなぐのが正常なので警告の対象外。
- デーモンは `max(1 秒, tick_ms × 2)` を超えた tick を `warn`（`slow tick`）で記録する。
- DB がネットワークファイルシステム（NFS など）上にあると起動時に `warn`。SQLite の WAL はローカルディスクを前提にしている（ADR-0013 D5）。

**起動**
- celeris は `[api]` の `token_file` が読めない・空なら exit 2（設定の誤り）。DB が知らない新しい版数でも exit 2。
- API の DB 接続を開けない・bind できない場合は起動に失敗する（API 無しで動き続けない）。
- `celeris_version` は celeris crate の版（`CARGO_PKG_VERSION`）。

### 部署レビューからデプロイ準備への引き渡し（ADR-0051）

`GET /tasks/{id}/changes` の省略可能な `delivery` は自己改善案件の進行状態（`task_core::delivery::Delivery`）。
`state` は `reviewing | merge_queued | merging | preparing | ready | blocked`。
ほかに `task_id, project_id, repo_id, repo, branch, base, head, default_branch, department,
review_run, worker_run, criterion_idx, decision, detail, release, prepare_pid, notification`
と、push したときの `pushed_at` / `push_error` を持つ。
`decision` は既存Reviewer runのマージ判定。`release` は検証対象sha12。
`ready` はビルドとsnapshot検証の成功であり、本番昇格とは異なる。
既存 `/releases/{sha12}/promote` だけが人のデプロイ操作を受け付ける。

管理系 `POST /tasks/{id}/rereview` は `ReopenBody {expected_status?}` を受け取り（不一致は 409）、
Reviewer条件がある `done` の仕事、または直前の遷移が `review_fail` の `failed` を reviewing へ戻す。reviewing で再同期が上限で止まっている task は
reviewer 条件・support task を問わず遷移なしで再開する（それ以外は 422）。返却は `TransitionResult`。
実装runは再実行せず、既存成果のレビューを再実行する。認証、404 は他の管理操作と同じ。

### タスクの routing の監査（ADR-0069 D5）

`GET /tasks/{id}/routing` → 200 `TaskRoutingView {task_id, assignee?, routing?, runs[]}`（読み取り。認証は他の
読み取りと同じ）。`routing` は `Task.routing`（`tier_source`・`assignee_explicit`・CoS/計画/委譲が書いたが
捨てた担当 `dropped_assignee`・`features` の上書き・継いだ Remote の作業場所を作成時に Local へ落とした理由
`workspace_downgrade`）。`runs[]` はワーカー run ごとの `RoutingAudit`（古い順:
`task_id, run_id, org_node, harness, adapter, provider, account, lane, model, reasoning_effort, features, rule_id,
policy_version, reasons, escalation, outcome, cost_usd, input_tokens, output_tokens, wall_ms, retries, review`）。
各 run の `escalation` がエスカレーションの履歴。run が無いタスクは `runs: []`、知らないタスクは 404、
クエリパラメータは 400。

### 配備監査の履歴

`GET /api/v1/releases` の `items[].deployment_audit` は対象 release に対する操作の配列。
各記録は `actor`, `reason`, `policy_ref`, `task_refs`, `decision_refs`, `verify`（開始時の verify.json）、
`operation`（promote / rollback）、`mode`, `from`, `to`, `started_at`, `status`（started / succeeded / failed）、
`exit_code` と終了時の `finished_at` を持つ。既存 release に記録が無ければ空配列。
人の昇格 API は actor=human、CoS は actor=cos と認証済み操作の理由・方針・操作 ID を渡す。

### 取り次がれた人の指示

[取り次ぎ ADR](../../../agent-docs/adr/2026-10-27-relayed-instructions.md) に従い、`ChatMessage.author` は認証した投稿主体、
`relay` は `{relayed_by, said_at, scope: {project_id?, task_ids?, expires_at?}}`。
人の原文は `text`、発言時刻と期限は RFC 3339。案件はスレッドから決める。task は同案件に限り、最大20件。
未来の発言・既に過ぎた期限・存在しない task は422。人の token による取り次ぎは403 `chat_relay_forbidden`。
同じ `client_message_id` と同じ内容の再送は同じ message を返し、内容が違えば409。

`POST /cos/operations` の `instructed_by` は当該 run の人の入力に加え、同じスレッドの有効な取り次ぎを受け付ける。
案件・task の適用範囲から外れる対象、期限切れ、取消済み、他スレッドの指示は422 `cos_instruction_invalid`。
監査の `payload.instructed_by` に `message_id`・`seq`・`relay`・`decided_by`・`executed_by` を残す。
`instructed_by` の無い待ちへの回答は `basis` が必須（§3.130 の「CoS の回答の根拠」）。`instructed_by` があれば `basis` は検査せず payload にも入れない。
判断者は human（取り次ぎ主体を併記）、実行者は cos_project / cos_general。token 値は保存しない。
