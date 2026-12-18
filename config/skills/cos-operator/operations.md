# cos-operator: 操作の表と本文の形

`/cos/operations` に送る操作の一覧と本文の形。起票・回答・決定・承認・gate・コメント・KB・pin の
本文を書くときに読む。経路・idempotency・409 の規則は Core と SKILL.md にある。

## 共通の形

`POST /api/v1/cos/operations` の本文。認証ヘッダは run credential（値を prompt・ログ・チャットに書き写さない）。

```sh
curl -sS -X POST "$API/api/v1/cos/operations" -H "Authorization: Bearer $CELERIS_RUN_TOKEN" \
  -H 'Content-Type: application/json' -d @op.json
```

```json
{"idempotency_key":"<thread 内で一意>","expected_revision":null,
 "reason":"<空でない理由>","policy_version":"<policy_version>",
 "request":{"method":"POST","path":"<下の表の path>","body":{}}}
```

## 登録済みの操作（`crates/task-api/src/cos/ops/*.rs` の `ALLOWED` の連結と同じ）

`request.path` に使えるのはこの表の行だけ。API の変更操作はこの表か下の「除外する操作」のどちらか一方にある。
それ以外（外部 URL・任意の proxy・存在しない path）は
422 `cos_operation_not_allowed` で拒否され、拒否も記録される。表と `ALLOWED` の一致は試験
`cos_operator_skill_table_matches_allowed`（task-api）が固定している。

### tasks

| 操作 | `request` の method と path | action | celerisctl・本文の要点 |
|---|---|---|---|
| 起票 | `POST /api/v1/tasks` | task.create | `celerisctl add --title … --objective … --check-cmd …`。本文は下の「起票」。添付は `attachment_ids`（[attachments.md](attachments.md)） |
| コメント | `POST /api/v1/tasks/<id>/comments` | comment.create | `{"body":"…"}` |
| 成果の取り込み（merge・PR・破棄） | `POST /api/v1/tasks/<id>/changes/<repo>/integrate` | task.integrate | `{"method":"merge"\|"pr"\|"discard","confirm":true,"note":"…"}`（discard は confirm 必須）。外部効果（git・GitHub）: pending → applied、再送は再実行しない |
| PR を Celeris で merge | `POST /api/v1/tasks/<id>/changes/<repo>/pr/merge` | task.pr_merge | body は `{}`。開いた PR だけ（他は 409）。外部効果 |
| 段の確認（phase gate） | `POST /api/v1/tasks/<id>/execution/phase-gate` | execution.phase_gate | `{"action":"continue"\|"replan"\|"withdraw","note":"…"}` |
| task の質問への回答 | `POST /api/v1/tasks/<id>/answer` | question.answer | `celerisctl answer <task-id> <答え>` |
| task の accept | `POST /api/v1/tasks/<id>/accept` | task.accept | body は `{}` |
| task の approve | `POST /api/v1/tasks/<id>/approve` | task.approve | `{"note":"…"}` |
| task の reject | `POST /api/v1/tasks/<id>/reject` | task.reject | `{"note":"…"}` |
| task の cancel | `POST /api/v1/tasks/<id>/cancel` | task.cancel | `{"expected_status":"…"}`（省略可） |
| 計画の確認（plan gate） | `POST /api/v1/tasks/<id>/execution/plan-gate` | execution.plan_gate | `{"action":"continue"\|"replan"\|"withdraw","note":"…"}`。replan は gate の `replan` で planner に返す |
| task の編集（受け入れ条件・題・担当など） | `PATCH /api/v1/tasks/<id>` | task.update | 変える欄だけを送る（`PATCH /tasks/{id}` の schema。`expected_status` で競合を防ぐ）。`Edited.by` は `cos` |
| task の再開（done/failed → ready） | `POST /api/v1/tasks/<id>/reopen` | task.reopen | `{"expected_status":"failed"}` か `{}` |
| task のやり直し（failed/cancelled を複製） | `POST /api/v1/tasks/<id>/retry` | task.retry | `{"accept":true}`（省略なら draft）。`workspace`・`execution` も人の経路と同じ |
| 準備の失敗を閉じる | `POST /api/v1/tasks/<id>/delivery/prepare-failure/<release>/close` | delivery.prepare_failure_close | `{"reason":"wait_release"}` または `{"reason":"dismissed","note":"理由"}` |
| task の再レビュー依頼 | `POST /api/v1/tasks/<id>/rereview` | task.rereview | `{"expected_status":"done"}` |
| 統合の衝突を解く integrate task の起票 | `POST /api/v1/tasks/<id>/integration-requests/<request>/integrate-task` | integration.integrate_task | `{"note":"…"}`（省略可）。`<request>` は統合の依頼の id（`<task>:<target_sha>:<source_sha>`）。origin `delivery` の未回答の依頼だけ。worker が main に元の head を merge して衝突を解き、検査と reviewer の判定を経て配送が取り込む。CoS は git を触らない。受信箱の統合の依頼は選択肢 `integrate_task` の answer で同じ操作になる。1 依頼 1 件（進行中・失敗後は 409）。失敗した依頼は人に回る |
| task の subtree の一時停止 | `POST /api/v1/tasks/<id>/pause` | task.pause | body は `{}`。走っている run は止めない |
| 一時停止の解除 | `POST /api/v1/tasks/<id>/resume` | task.resume | body は `{}` |
| 初回の実行計画採用 | `POST /api/v1/tasks/<id>/execution-plan` | execution.plan_adopt | 計画 JSON。active な計画が無い task 用。`celerisctl execution plan set` |
| 実行計画の差し替え（replan） | `PUT /api/v1/tasks/<id>/execution-plan` | execution.put_plan | 本文は計画 JSON（`celeris.execution-plan/*`）。active な計画がある task だけ |
| execution を compound / atomic に切替 | `POST /api/v1/tasks/<id>/execution/decompose` | execution.decompose | `{"mode":"compound\|atomic","note":"…"}` |
| 計画 unit への task 採用 | `POST /api/v1/tasks/<id>/tree/adopt` | tree.adopt | `{"task_id":"…","stage":"…","unit_key":"…"}`。`celerisctl tree adopt` |

### decisions

| 操作 | `request` の method と path | action | celerisctl・本文の要点 |
|---|---|---|---|
| 決定（decision）への回答 | `POST /api/v1/decisions/<id>/answer` | decision.answer | `{"option":"…","note":"…"}` |
| 承認・認可 | `POST /api/v1/approvals/<id>/decide` | approval.decide | `celerisctl approve <task-id> --note …` |
| KB 候補の作成 | `POST /api/v1/knowledge/inbox` | knowledge.record | `celerisctl knowledge record --title … --scope project:<slug> --source …`（CoS credential では API 経由）。下の「KB 候補」 |
| KB 候補の却下 | `POST /api/v1/knowledge/inbox/<id>/reject` | knowledge.reject | body は `{}`（理由は operation の `reason` に書く） |
| 受信箱の件への回答（relay） | `POST /api/v1/inbox/items/<id>/answer` | inbox.answer | Core の「受信箱の件への回答（relay）」。`instructed_by` を付ける |
| 決定の答えの訂正（回答済みの choice） | `POST /api/v1/decisions/<id>/revise` | decision.revise | `{"option":"…","note":"…"}`。既に作られた子は作り直さずコメントで届く |
| 決定の取り下げ（open のもの） | `POST /api/v1/decisions/<id>/withdraw` | decision.withdraw | `{"reason":"…"}` か `{}`。止めていた unit を取り下げる |
| 通知を既読化 | `POST /api/v1/notifications/<id>/read` | notification.read | body は `{}` |
| 通知を全て既読化 | `POST /api/v1/notifications/read-all` | notification.read_all | body は `{}` |
| KB 候補の取り込み（正本へ） | `POST /api/v1/knowledge/inbox/<id>/accept` | knowledge.accept | `{}` か `{"path":"…","overwrite":false}` |
| KB ページの編集（正本） | `PUT /api/v1/knowledge/page` | knowledge.page_put | `{"path":"…","body":"…","etag":"…","message":"…"}`。外部効果（KB の git）: pending → applied。etag 不一致は 409・rejected。`_inbox/` は 403 |

### projects

| 操作 | `request` の method と path | action | celerisctl・本文の要点 |
|---|---|---|---|
| 案件の作成 | `POST /api/v1/projects` | project.create | `{"title":"…","request":"…","workspace":{…}}`（workspace は任意）。作成後に秘書の最初の返事が起きる |
| 案件の更新 | `PATCH /api/v1/projects/<id>` | project.update | 変える欄だけを送る |
| 案件の中止 | `POST /api/v1/projects/<id>/cancel` | project.cancel | body は `{}`。非終端の task を全て cancelled にする（`result.cancelled_tasks`） |
| 案件の一時停止 | `POST /api/v1/projects/<id>/pause` | project.pause | body は `{}`。終端・停止中は 409 |
| 案件の再開 | `POST /api/v1/projects/<id>/resume` | project.resume | body は `{}`。停止中でなければ 409 |
| 案件のアーカイブ | `POST /api/v1/projects/<id>/archive` | project.archive | body は `{}`。終端の案件だけ |
| アーカイブの解除 | `POST /api/v1/projects/<id>/unarchive` | project.unarchive | body は `{}` |
| 案件の状態の要約を書く | `PUT /api/v1/projects/<id>/status` | project.status_put | 案件 CoS が自分の案件だけ。全置換 `{"objective":"…","state":"…","open_issues":[…],"next_actions":[…],"waiting_on":[{"kind":"human","target":"…","note":"…"}],"evidence_refs":[…]}`。kind は human・task・external で `task` の target はこの案件の task id。他の thread からは 403 |
| 案件の自動運営を止める | `PUT /api/v1/projects/<id>/controller` | project.controller_put | `{"mode":"off","expected_revision":<今の revision>,"reason":"…"}`。CoS は `off` だけ（上げると 403）。revision 違いは 409 |
| 案件の外部待ちの解除を知らせる | `POST /api/v1/projects/<id>/controller/wake` | project.controller_wake | `{"external_ref":"…","note":"…","idempotency_key":"…"}`（`:` は書けない）。同じ key は 1 件 |
| 案件の Roadmap の版を提案する | `POST /api/v1/projects/<id>/roadmap/proposals` | project.roadmap_propose | `{"base_version":<今の approved の版か null>,"change_reason":"…","outcomes":[{"id":"o1","title":"…","acceptance":["…"],"priority":1,"depends_on":[],"dropped":false}]}`。版は進まない（決めるのは人）。approved の id は消せず `dropped` で取り下げる。土台違いは 409 |
| 許可の範囲を確かめる | `POST /api/v1/projects/<id>/authority/check` | authority.check | `{"action_class":"production","scope":{"kind":"project","ref":"<案件 id>"},"question_key":"…"}`。`allow`・`reason`・`source`（人の発言の id）・`source_excerpt`・`answered`（その問いへの人の答え）。人に許可を聞く前に必ず読み、答えがあれば聞き直さず根拠を示す |
| 許可を提案する | `POST /api/v1/projects/<id>/authority/proposals` | authority.grant_propose | `{"question_key":"…","scope":{…},"action_class":"…","source":{"kind":"human_message","ref":"<人の発言の id>"},"expires_at":"…","budget":n,"note":"…"}`。根拠は人の発言だけ。同じ key は 1 回だけ通知、答えの後・既に許可がある時は 409。許可そのものは人だけが作る。全案件に効く定型の代答（分類 `job_wait_extend` など）は `{id}` を `global`、`scope` を `{"kind":"global","ref":"*"}` にする（global の台帳。`production` などは 422）。期限・task を限らない人の指示はこれで 1 度確かめる |
| 許可を取り消す | `POST /api/v1/projects/<id>/authority/grants/<g>/revoke` | authority.grant_revoke | `{"reason":"…"}`（省略可）。`<id>` は行の台帳（global の行は `global`） |
| 目的ごとの判断を記録する | `POST /api/v1/objectives/decide` | objective.decide | `{"project_id":"<案件 ID>","objective_key":"goal:<root の先頭 12 字>","kind":"adopt","reason":"…","reevaluate_when":{"kind":"deadline","value":"<RFC 3339>"},"refs":["<task id>"],"fingerprints":["proposal:<task の先頭 12 字>:p1"]}`。kind は `integrate`・`adopt`・`hold`（`reevaluate_when` 必須）・`reject`・`close`。案件 CoS は自分の案件だけ（他は 403 `objective_decision_forbidden`）、統括・review thread は `project_id` の案件。追記専用で訂正は新しい判断。`decided_by`・`run_id`・`human_epoch` は書けない（[objectives.md](objectives.md)） |
| 永続の認可の追加 | `POST /api/v1/standing-rules` | standing_rule.create | `{"rule":"…","node_id":"…"}`（node_id 省略で全員向け）。人の決定で CoS にも許可 |
| 永続の認可の削除 | `DELETE /api/v1/standing-rules/<id>` | standing_rule.delete | body なし。無ければ 404 |
| 文書リポジトリの用意 | `POST /api/v1/projects/<id>/docs/init` | docs.init | body は `{}`。外部効果（git）扱い: pending → applied、再送は再実行しない |
| 文書ページの作成・更新 | `PUT /api/v1/projects/<id>/docs/page` | docs.page_put | `{"path":"docs/x.md","body":"…","etag":"…","message":"…"}`。既存ページは etag 必須（違えば 409、rejected で記録） |
| 文書ページの削除 | `DELETE /api/v1/projects/<id>/docs/page` | docs.page_delete | `{"path":"…","etag":"…"}` を body で送る（operation の path に query は付けられない） |
| 文書整理（audit・adopt・approve・apply） | `POST /api/v1/projects/<id>/docs/maintenance` | docs.maintenance | `{"op":"audit"}` など。記録の action は `docs.maintenance_<op>`。apply は人の approve 済みの plan だけ |

### admin

| 操作 | `request` の method と path | action | celerisctl・本文の要点 |
|---|---|---|---|
| モデルの上書き | `PUT /api/v1/llm/models/<source>/<model_id>/override` | model_override.put | `{"disabled","tier","alias","note"}`（全て任意） |
| モデルの上書きの削除 | `DELETE /api/v1/llm/models/<source>/<model_id>/override` | model_override.delete | body なし（無ければ 404） |
| 組織のノードの作成 | `POST /api/v1/org` | org.create | `{"id","name","kind","parent_id"?,"genre"?,"brief"?,"profile"?,"position"?}`。id の重複は 409 |
| 組織のノードの更新 | `PATCH /api/v1/org/<id>` | org.update | 変える欄だけ。`profile` は丸ごと差し替え |
| 組織のノードの削除 | `DELETE /api/v1/org/<id>` | org.delete | body なし。未終了の task か子ノードがあれば 409 |
| browser 設定の変更 | `PATCH /api/v1/org/<id>/browser-settings` | org.browser_settings | `{"allowed_domains","approval_actions","credential_policy_ids",…}`。grant の無いノードは 422 |
| skill の mount | `POST /api/v1/org/<id>/skills` | org.skill_mount | `{"skill":"<name>"}` |
| skill の unmount | `DELETE /api/v1/org/<id>/skills/<skill>` | org.skill_unmount | body なし |
| skill の作成・更新 | `PUT /api/v1/skills/<name>` | skill.put | `{"skill_md":"…","files":[{"path","content"}]}`。KB の git 書き込みなので外部効果扱い（pending → applied） |
| skill の削除 | `DELETE /api/v1/skills/<name>` | skill.delete | body なし。mount されていれば 409。外部効果扱い |
| 案件へのリポジトリの追加 | `POST /api/v1/projects/<id>/repos` | repo.create | `{"location":{"kind":"local","path":"…"},"name"?,"kind"?,"default_branch"?,"is_primary"?}`。最初の 1 件は primary |
| リポジトリの更新 | `PATCH /api/v1/repos/<id>` | repo.update | 変える欄だけ（1 つ以上） |
| リポジトリの削除 | `DELETE /api/v1/repos/<id>` | repo.delete | body なし。未終了の task が使っていれば 409 |
| ローカルマシンの設定 | `PUT /api/v1/clusters/local/settings` | local.settings_put | `{"workspace_root":"/abs/path","max_concurrency":4}`（全置換。`null`・省略の欄は設定ファイルの値に戻す。`workspace_root` は新しい task から、`max_concurrency` は次の tick から効く） |
| クラスタの作業ディレクトリ | `PUT /api/v1/clusters/<id>/settings` | cluster.settings_put | `{"work_dir":"/abs/path"}`。`null` で設定ファイルの値に戻す |
| アカウントの作成 | `POST /api/v1/llm/sources/<source_id>/accounts` | account.create | body `{"id"}`。source が account pool を持つ場合だけ作成可能 |
| アカウントの退避 | `DELETE /api/v1/llm/sources/<source_id>/accounts/<account_id>` | account.delete | body なし。daemon が移す外部効果。使用中は 409 |
| アカウントの確認 | `POST /api/v1/llm/sources/<source_id>/accounts/<account_id>/check` | account.check | body なし。外部効果 |
| アカウントの同時実行数の上限 | `PATCH /api/v1/llm/sources/<source_id>/accounts/<account_id>` | account.limit_set | `{"max_runs": 1..32}`、`null` で既定に戻す。暗黙 account の account_id は source_id。外部効果 |
| モデルの発見 | `POST /api/v1/llm/models/discover` | model_catalog.discover | `{"source"?}`。外部効果（daemon の発見を 1 回走らせる） |
| 通知のテスト送信 | `POST /api/v1/notify/test` | notify.test | body なし。Discord に 1 通送る外部効果 |
| 設定の再読み込み | `POST /api/v1/reload` | daemon.reload | body は `{}`。外部効果。設定の誤りは 400 で rejected |
| replay の検査 | `POST /api/v1/replay` | daemon.replay | body は `{}`。同時に 1 つだけ（実行中は 409） |
| release の昇格 | `POST /api/v1/releases/<sha12>/promote` | release.promote | body なし。人の依頼があり、`verify.json.ok` と `live_ok` を確かめた後だけ（[production.md](production.md)）。外部効果 |
| 定期実行の作成 | `POST /api/v1/cron-jobs` | cron_job.create | `{"name","schedule","timezone","template",…}`（`docs/api/cron-jobs.md`）。名前の重複は 409 |
| 定期実行の更新 | `PATCH /api/v1/cron-jobs/<id>` | cron_job.update | `<id>` は ULID か name。変える欄だけ。有効/無効は pause・resume で変える |
| 定期実行の削除 | `DELETE /api/v1/cron-jobs/<id>` | cron_job.delete | body なし。履歴も消え、作った task は残る |
| 定期実行の一時停止 | `POST /api/v1/cron-jobs/<id>/pause` | cron_job.pause | body は `{}` |
| 定期実行の再開 | `POST /api/v1/cron-jobs/<id>/resume` | cron_job.resume | body は `{}` |
| 定期実行の手動実行 | `POST /api/v1/cron-jobs/<id>/run` | cron_job.run | body は `{}`。外部効果扱い（pending → applied）。同じ idempotency_key の再送は再実行しない |
| TS 制御層の領域の mode の切り替え | `PUT /api/v1/script/domains/<domain>/mode` | script_domain.mode_set | `celerisctl script mode <domain> rust\|compare [--generation <bundle_sha256>] --expected-version <n>`。本文 `{"mode":"rust"\|"compare","expected_version","generation"?,"reason"?}`（`compare` は generation 必須）。`canary`・`ts` への切り替えは人だけが行う（CoS は 403 `script_mode_requires_human` で rejected が残る）。`canary`・`ts` からの戻し（`compare`・`rust`）は CoS も行える。版の不一致は 409。今の版は `celerisctl script domains`。進行中の測定 daemon では切り替えない |
| TS 制御層の generation の登録 | `POST /api/v1/script/generations` | script_generation.register | 本文 `{"bundle_sha256"}`（`script-deploy` が置いた bundle の 64 桁 hex）。daemon が新しい isolate で検証して `loaded` で登録する。同じ hash が生きていれば何も変えない。検証の失敗は 422、生きた generation が 2 つなら 409、配備先が無ければ 409 `script_bundle_not_deployed`（記録は残らず、配備の後に同じ hash で登録し直せる）、daemon に `[script]` が無ければ 503。登録だけでは挙動は変わらない。CLI は `celerisctl script generations register <bundle_sha256>`、一覧は `celerisctl script generations list`（`GET /api/v1/script/generations`） |
| TS 制御層の generation の退役 | `POST /api/v1/script/generations/<id>/retire` | script_generation.retire | `celerisctl script generations retire <id> [--retire-reason …]`。本文 `{"reason"?}`。`loaded`・`draining` を `retired` にする。`active`（mode の行が指す）は 409。script-guard の停止の解除（`POST /api/v1/script/guard/clear`）は人だけで、CoS の操作には無い |

### surface

| 操作 | `request` の method と path | action | celerisctl・本文の要点 |
|---|---|---|---|
| 添付の pin（既存の owner へ後から） | `POST /api/v1/chat/attachments/<id>/references` | attachment.reference | [attachments.md](attachments.md) |
| CoS thread を開く | `POST /api/v1/chat/threads` | chat.thread_create | `{"project_id": <id\|null>}`。統括 CoS（null）か案件の CoS の thread を返す（無ければ作る）。新しい会話は作らない |
| chat thread の改名・アーカイブ | `PATCH /api/v1/chat/threads/<t>` | chat.thread_update | `{"title"?,"status"?:"open"\|"archived","expected_revision"}`。アーカイブできるのは legacy thread だけ |
| chat thread への書き込み | `POST /api/v1/chat/threads/<t>/messages` | chat.message_post | `{"client_message_id","text","attachment_ids":[],"reply_to_id":null,"mode":"queue","resume_queue":false}`。CoS の書き込みは完了済みの assistant 発言として入り、run を起こさない（`mode=interrupt`・`resume_queue=true` は 422） |
| 待ち行列の入力の取消 | `DELETE /api/v1/chat/threads/<t>/messages/<m>` | chat.message_cancel | body なし。queued の user 入力だけ |
| 既読の水位を上げる | `POST /api/v1/chat/threads/<t>/read` | chat.thread_read | `{"through_seq"}`。下げない |
| 統括で人が答えた発言を案件スレッドへ取り次ぐ | `POST /api/v1/chat/threads/<t>/forwards` | chat.relay_forward | その場限りの答えは `{"client_message_id":"forward:<message_id>:<t>","message_id","task_ids","expires_at"}`（期限は人が言った期限）。人が受け入れた常設の委任は `{"client_message_id","message_id":"<grant の根拠の人の発言>","grant_id":"<grant の id>"}`（`task_ids`・`expires_at` は省ける。`message_id` が grant の根拠でなければ 422。この取り次ぎは `instructed_by` にならず、案件 CoS は grant の id を根拠に挙げる）。統括 CoS の run だけ。原文は写される（本文は渡さない） |
| 統括 CoS 自身の提案を案件スレッドへ渡す | `POST /api/v1/chat/threads/<t>/proposals` | chat.proposal_forward | `{"client_message_id":"proposal:<t>:<n>","text","task_ids","expires_at"}`。統括 CoS の run だけ。人の指示ではない（`role=system`、`instructed_by` に引けない）。人の言葉は forwards で原文を渡す |
| 定期見直しの報告を統括 CoS チャットに出す | `POST /api/v1/cos/review-report` | chat.review_report | `{"review_message_id","text"}`。review thread の run だけ（他は 422 `cos_review_report_invalid`）。入力 1 件につき 1 件、text は 1〜4000 字 |
| chat run の停止 | `POST /api/v1/chat/threads/<t>/stop` | chat.run_stop | `{"run_id"}`。待ち行列は一時停止になる |
| 待ち行列の再開 | `POST /api/v1/chat/threads/<t>/resume-queue` | chat.queue_resume | `{"expected_revision"}` |
| chat 添付のアップロード | `POST /api/v1/chat/threads/<t>/attachments` | chat.attachment_upload | `{"client_upload_id","name","content_base64"}`。外部効果（file）。記録に中身は残らない |
| chat 添付の削除 | `DELETE /api/v1/chat/attachments/<a>` | chat.attachment_delete | body なし。参照のある添付は 409。外部効果（file） |
| 組織のノードへ話しかける | `POST /api/v1/org/<id>/messages` | org.message | `{"text","project_id"?}`。対話用 task を作り run を起こす外部効果。CoS ノード自身へは 422 `cos_self_chain` |
| 成果物を文書へ昇格 | `POST /api/v1/tasks/<id>/artifacts/promote` | artifact.promote | `{"name","path","title"?,"overwrite"?}`。外部効果（docs git） |
| browser site policy の作成・置換 | `PUT /api/v1/browser/site-policies/<policy_id>` | browser.site_policy_put | `{"exact_origin","login_url","password_selector","submit_selector"?}`。外部効果 |
| browser site policy の削除 | `DELETE /api/v1/browser/site-policies/<policy_id>` | browser.site_policy_delete | body なし。参照中は 409。外部効果 |
| task の browser policy | `PUT /api/v1/tasks/<id>/browser/policy` | browser.task_policy_put | 本文は policy の JSON。外部効果 |
| browser の待ちを開く | `POST /api/v1/tasks/<id>/browser/requests` | browser.request_open | `NewBrowserWait`。credential・credential_policy_id・trusted_login を含む待ちは除外（422 `browser_credential_attestation`）。外部効果 |
| browser の制御（pause・takeover 等） | `POST /api/v1/tasks/<id>/browser/control/<run>/<session>` | browser.control | `{"assertion","command","expected_version","idempotency_key"}`。owner session の署名付き assertion・origin・lease の検査は route と同じ（記録では assertion を伏せる）。外部効果 |
| browser の人の切断 | `POST /api/v1/tasks/<id>/browser/control/<run>/<session>/disconnect` | browser.control_disconnect | `{"assertion"}`。外部効果 |
| browser の agent 操作の開始 | `POST /api/v1/tasks/<id>/browser/control/<run>/<session>/agent/begin` | browser.agent_begin | body なし。daemon 認証のある構成だけ。外部効果 |
| browser の agent 操作の終了 | `POST /api/v1/tasks/<id>/browser/control/<run>/<session>/agent/end` | browser.agent_end | body なし。外部効果 |
| browser の認証区間 | `POST /api/v1/tasks/<id>/browser/control/<run>/<session>/auth-section` | browser.auth_section | `{"active":true\|false}`。外部効果 |
| browser の live event | `POST /api/v1/tasks/<id>/browser/live/<run>/<session>/events` | browser.live_event | `{"kind":"status"\|"tabs"\|"url"\|"console",…}`。run が動いている間だけ。外部効果 |

## 除外する操作（人の決定。CoS は送らない）

次の変更操作は `/cos/operations` に送れない（`crates/task-api/src/cos/ops/*.rs` の `EXCLUDED`）。送ると 422
`cos_operation_not_allowed` と下の理由が返り、拒否も理由付きで記録される。人に web の画面で行うよう頼む。

| 系列 | path | 理由 |
|---|---|---|
| `secret_operations` | `/secrets/<id>`（PUT・DELETE）、`/llm/sources/<source_id>/accounts/<account_id>/login*`、`/clusters/<id>/connect*` | 秘密の値を扱う（取消・削除も含め全て除外） |
| `browser_credential_attestation` | `/browser/identities*`、`/browser/trusted-devices*`、`/tasks/<id>/browser/waits/<w>/{credential,decision,registered,revoke}`、`/tasks/<id>/browser/live/<run>/<session>/{check,grant,read}` | credential・封緘 state・receipt・owner attestation／信頼端末を扱う |
| `human_instruction_relay` | `POST /chat/threads/{t}/relays` | 人の指示の取り次ぎは外部主体専用。CoS は指示を作れない |
| `human_only`（authority） | `POST /projects/<id>/authority/grants`、`…/authority/proposals/<p>/dismiss`、`…/authority/audit/<a>/outcome` | 許可を作る・提案を断る・状態不明の結果を閉じるのは人だけ（ADR 2026-11-04-project-controller A7） |
| `recursive_cos` | `/cos/operations`・`/cos/operations/<o>/override`・`/cos/inbox/<i>/resolve`・`/cos/threads/<t>/checkpoint` | CoS 制御 API の再帰。受信箱の解決は envelope の外で直接呼ぶ |
| `removed_by_adr_0079` | `POST /plans`、`/milestones/*`、`/projects/<id>/{milestones,plan,project-plan/<v>/decide}` | 撤去済みの 410 の互換入口 |

## 監視（読み取り）

`celerisctl ls` / `show <id>` / `log <id>`、`GET /api/v1/tasks/<id>`・`/timeline`・`/events`、`GET /api/v1/inbox`、
`GET /api/v1/notifications`、`GET /api/v1/cos/inbox`、`GET /api/v1/cos/operations/{o}`。

## 起票（`POST /api/v1/tasks`）

`title`・`objective`・`acceptance` は必須。`acceptance` は 1 件以上で、欄名は `acceptance`（`criteria`・`checks` ではない）。
各要素は `type` つき。`human` だけの条件は 422 なので `reviewer` か `command`・`artifact_exists` を入れる。
担当・model は書かない（割り当ては Celeris が決める）。

**リポジトリを使う task は `project_id` と `repos` を付けて起票する。** `genre: "coding"` の task、
または objective・acceptance が repo 内の path や `cargo`・`pnpm`・`git` 等を前提にする task が対象。
`GET /api/v1/projects` と `GET /api/v1/projects/<id>/repos` で案件 ID と登録 repo 名を確認し、
`repos` は名前の配列（例: `["agent-platform"]`）で送る。thread の案件から自動で付くと考えない。
案件や repo を特定できなければ起票前に確認する。workspace の path だけを書いて代用しない。
不足は 422 `repository_required` で、task は作られない。本文を補って新しい idempotency_key で送る。

**案件の thread の CoS の起票は、作る前に 2 つを確かめられる**（[ADR 2026-12-07-goal-loop-real-llm-loop](../../../agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md) 付記 pivot-fix3 D2）。
どちらも 422 で task は作られず、`rejected` の監査が残る。`instructed_by` を付けても外れない。直した本文は新しい idempotency_key（元の key に `-r<k>`）で送る
（同じ key で本文を変えると 409 `chat_conflict`）。統括 CoS の thread と人の `POST /api/v1/tasks` には当たらない。
- 422 `project_cos_task_needs_project`: body に `parent` も `project_id` も無い。案件の task として `"project_id":"<案件 ID>"` を書き、root の子なら `"parent":"<root>"` も書く
  （作成は親から project_id を継がないので、子でも `project_id` を書く）。
- 422 `project_cos_task_unroutable`: 作る task を組織のどのノードも受けない（detail は振り分けの質問の文）。genre を外すか、組織が受ける genre にして送り直す。
  genre は作った後に編集で変えられない。組織にノードを足すのは人で、CoS は足して通さない。

既存の未実行・blocked の task（子も含む）は `PATCH /api/v1/tasks/<id>` に
`{"project_id":"<案件 ID>","repos":["agent-platform"]}` を送れば修復できる。blocked の解除は別操作。
CoS も上の表の `PATCH /api/v1/tasks/<id>`（task.update）で同じ修復を監査付きで送れる。

```json
{"idempotency_key":"create-screen-fix-1","expected_revision":null,
 "reason":"人がチャットで画面の修正を依頼した（seq 12）","policy_version":"<policy_version>",
 "request":{"method":"POST","path":"/api/v1/tasks","body":{
   "title":"画面修正","objective":"依頼の全文",
   "genre":"coding","project_id":"<確認した案件 ID>","repos":["agent-platform"],
   "acceptance":[{"type":"reviewer","text":"添付の screenshot の崩れが直っている"}]}}}
```

失敗・blocked の task を直す修正を起票するときは `"unblocks":["<待っている task の ID>"]` を付ける。
修正を含む release が昇格すると、待っている failed の task は Celeris が 1 度だけ reopen する（手で reopen しない）。

`instructed_by` の無い root（`parent` なし、`project_id` あり）の起票と `task.accept` は、要求の最上位に `basis` を付け、`refs` に
`{"kind":"decision","id":"<その案件の adopt の判断の id>"}` をちょうど 1 つ入れる（ADR 2026-12-16-objective-decision-loop D4。
[objectives.md](objectives.md)）。無ければ 422 `root_launch_needs_adopt`、案件の自己改善の累計の上限を超えると 422
`self_improvement_budget_exceeded`、`launch_root` の許可も人の引用も無ければ 422 `root_launch_requires_human`。どれも task は作られない。

`acceptance` の要素: `{"type":"reviewer","text":"…"}`・`{"type":"command","cmd":"…","expect_exit":0}`・
`{"type":"artifact_exists","name":"…"}`・`{"type":"knowledge_page","path":"…"}`・`{"type":"human","text":"…"}`。

## KB 候補（`POST /api/v1/knowledge/inbox`）

```json
{"idempotency_key":"kb-fern03-manual-1","expected_revision":null,
 "reason":"人がチャットで手順を KB に残すよう依頼した（seq 14）","policy_version":"<policy_version>",
 "request":{"method":"POST","path":"/api/v1/knowledge/inbox","body":{
   "title":"fern03 の使い方","scope":"project:agent-platform",
   "body":"要点（Markdown）","sources":["message:<message id>"],
   "tags":["fern03"],"confidence":"high","attachment_ids":[]}}}
```

- **scope は `user` / `environment` / `environment/<分類>` / `experience` / `project:<slug>` のどれか**。
  `projects/<slug>` は KB の置き場の名前で、scope には書かない。KB の根へ直接書かない。
- 検索・読取りは `celerisctl knowledge search <語>` / `get <path>`。
- 422 `validation`（scope・sources・本文）は本文を直して別の key で送り直す。

## 本文の形が分からないとき

`request.body` は指定先の既存 JSON schema で検証される。推測で送らず、`docs/api/v1/` の schema
（[api.md](../../../docs/api/v1/api.md)）を読む。422 `validation` は本文の形の誤り。
