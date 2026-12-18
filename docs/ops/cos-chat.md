# CoS チャットの設定と運用

---
tasks: [01M4E0WA5ZYVT32A4W6E74GQGC, 01M46VVAD0ZAVZ9C4Q0KJM9ESV, 01M4APB5FP8T3TAAE51Z20E3M1]
---

[CoS チャット ADR](../../agent-docs/adr/2026-10-05-cos-chat-home.md) D1〜D6 の運用手順。本番 config・service・release・DB を変える操作は、以下を読んだ人が本番 host で実行する。導入時は [selfdeploy](selfdeploy.md) の release → verify → promote と、旧 CoS run の drain・停止、DB と添付の一体バックアップを先に計画する。

## 設定

本番の `~/.config/celeris/config.toml` に置く例。既存の節があれば重複させず統合する。`route_candidates` の `source`・`model` は `[llm_sources]` に宣言済みの実値へ置き換える。候補は優先順に、適格性・quota・cooldown・同時実行数を見て最初に admission を通ったものを選ぶ。継続 session の account を優先する。tier の指定は廃止した。

```toml
[cos]
enabled = true
harness = "claude-code" # 既定。ほかに codex / opencode（ACP）
# 候補は優先順。供給元と model は具体的に書く（tier は使わない）。
route_candidates = [
  { source = "claude_oauth", model = "claude-opus-5-5" },
  { source = "codex_oauth", model = "gpt-6.1-sol" },
]
max_turns = 70
max_wall_secs = 900
inline_read_max_commands = 20 # 1 run の短い読取の shell コマンド数。超えると run を止める（ADR 2026-11-04-project-controller §A4）
stream_retention_days = 30
worker_reserve_five_hour = 0.90

[cos.triage]
policy_skill = "cos-inbox-triage"
policy_version = "15"
min_confidence = 0.85
human_required = ["objective_change", "beyond_frame", "external_publish", "destructive", "secret_or_security", "standing_permission", "explicit_human"]
# fallback_after_secs = 1200  # 安全網。未設定なら max_wall_secs + 300

[cos.attachments]
max_file_bytes = 26214400
max_message_bytes = 104857600
max_files_per_message = 10
max_storage_bytes = 10737418240
orphan_ttl_hours = 24
unreferenced_retention_days = 30
```

`route_candidates` の `source` は `claude_oauth` / `codex_oauth` などの `[llm_sources]` に宣言済みの供給元を指定する。harness・source・account・model の不整合は config 検証で拒否される。`[execution] max_cos_runs` の既定は 2。0 は専用並列枠を使わない設定であり、CoS の停止は `cos.enabled = false` で行う。CoS の経路・予約設定は daemon 起動時に解決されるため、運用者が設定変更後に再起動する。新しい設定の run で、session の照合条件が変われば旧 session を retire して DB の要約・履歴から再開する。quota 切れの固定 account を同じ経路の別 account に自動変更しない。`route_candidates` を指定した順に試し、利用上限の応答でも同じ run・入力を次の候補で再試行する。harness/source/account/model が変わると新しい session に要約・履歴・添付を渡す。全経路が使えなければ失敗本文に理由と再送の案内が出る。チャットの「CoS 実行経路」と run 詳細で実効経路を確認できる。

`worker_reserve_five_hour` は 0 より大きく 0.97 以下。CoS 有効時、Claude の観測済み5時間使用率がこの値以上なら通常 worker に新しく割り当てない。reset 後は解除し、観測不明なら通常どおり選ぶ。既に走っている worker は止めず、CoS も quota・ログイン制約は迂回しない。[代替経路と予約の ADR](../adr/2026-10-08-cos-source-fallback.md) を参照。

## 権限と受信箱

CoS は特別 worker として shell・ファイル・git・登録済み MCP・celerisctl・REST・KB・browser/cluster の道具を使う。作業場所は `<data_dir>/cos/threads/<thread_id>/workspace`。登録 repo の編集は専用 worktree を使う。本番 DB、token、service、release をファイル操作で直接変更せず、制御操作は認証済み API/その API を呼ぶ celerisctl に通す。CoS の操作には actor=cos、対象 revision、理由、policy version と operation id が events に残る。秘密は broker 経由で参照し、値や webhook URL をチャット・添付・ログ・Discord に出さない。

新しい通知・質問・decision・approval・plan/phase gate・失敗は CoS の受信箱スレッドへ届く。CoS は判断不要なら理由を残して観測し、既存の指示・認可内なら代答する。設計の根本変更、外部公開・push、破壊的操作、資源上限超過、秘密・権限・セキュリティ、人が指定した人の判断、低確信は人へ回す。対象に付いた `human_required` は config/skill で解除できない。代答はチャットに「CoS が代わりに答えた」と表示され、人は取消・差し戻しを行える。

人への Discord 通知は通常 CoS の escalation と root の完了の要約だけ。通常の件は日次の集約の 1 通で、重大障害と期限まで 24 時間以内の件だけが即時に 1 件ずつ届く（[受信箱と通知](inbox-notifications.md)）。要点・選択肢・推奨と理由・web の該当画面リンクを送る。Discord の返信・リアクションは回答にならないので、リンク先の認証済み web 画面で答える。CoS run の失敗、quota 切れ、無効化、期限超過時は、未解決の待ちを決定的な直接通知へ退避する。Webhook が未設定・送信失敗でも待ちは解決しない。旧 inbox reminder/digest を通常通知として運用しない。通知設定と到達確認は [受信箱と通知](inbox-notifications.md) を参照する。

案件 thread で CoS が出す Roadmap の提案の承認・却下（人だけ）と controller の mode の手順は [project-controller の「goal-loop の実用の runbook と最小構成」](project-controller.md#goal-loop-の実用の-runbook-と最小構成)。

## CoS skill の配置（導入時に必須）

CoS の前置きは KB の skill を読む。`[knowledge] root` の `skills/` に、repo の `config/skills/cos-operator` と `config/skills/cos-inbox-triage` をディレクトリごと置く（cos-operator は入口の `SKILL.md` と参照 file `operations.md`・`attachments.md`・`production.md`・`deploy.md`・`explaining.md` の組。全部が要る）。無いと CoS run は `CoS unavailable: CoS skills unavailable` で起動せず、チャットは失敗する。本番の KB への配置は人が行う。

```sh
# <kb_root> は config の [knowledge] root。付属 file ごと取り込む（冪等）
celerisctl skills import config/skills --name cos-operator --name cos-inbox-triage --root <kb_root>
```

mount は場面で変わる。`cos-operator` は全ての CoS run に、`cos-inbox-triage` は受信箱スレッドの run と受信箱の件を渡された run にだけ載る。毎 run 要る最小の規則（操作経路・idempotency・秘密・actions 禁止・checkpoint・添付 pin の要点）は prompt の Core にあり、skill は必要な場面でだけ読まれる。認可と監査は API（`/cos/operations` の登録表・run credential・standing rule）が強制するので、skill を読まない run でも未登録の操作は 422 で拒否される（ADR 2026-10-08-cos-chat-prompt-cache 付記 D7）。

確認: `test -s <kb_root>/skills/cos-operator/SKILL.md && test -s <kb_root>/skills/cos-inbox-triage/SKILL.md`。そのうえで web の新規スレッドで一往復し、返事が返れば配置できている（`CoS skills unavailable` が出たら path と `[knowledge] root` を見直す）。

## CELERIS_API_URL（API の向き先）

CoS run の `celerisctl` は、run の環境に入る `CELERIS_API_URL`（起動した daemon 自身の `[api] listen` から作る `http://127.0.0.1:<port>/api/v1`）を最優先で使う。優先順は `--api-url` > `CELERIS_API_URL` > `CELERIS_CONFIG` の `[api] listen`。試験用 DB の staging daemon から起動した CoS run も、本番ではなく自分の daemon へ送る。手で `celerisctl` を使うときも staging を向けたいなら `CELERIS_API_URL` を明示する。値は `/api/v1` で終わる必要がある。

## 添付の引き継ぎ（attach-handoff）

- task へ: CoS は起票の request（`POST /api/v1/tasks`・operation `task.create`）の `attachment_ids` で、task の作成と添付の pin を同じ transaction で行う（[ADR 2026-10-07-cos-live-fixes](../../agent-docs/adr/2026-10-07-cos-live-fixes.md) D1。「起票してから pin」はしない）。pin された添付は、その task の作業 run の開始時に hash・size を照合して作業ツリー外へ read-only で stage し、前置きの入力 manifest に載る（screenshot を見て画面修正する依頼など）。照合失敗と ssh remote の task は `delivery=unavailable` になる。
- 知識ベースへ: PDF などは `POST /api/v1/knowledge/inbox`（CoS operation `knowledge.record`、scope は `project:<slug>`）の `attachment_ids` で、候補の作成と同時に provenance 付きで pin される（同 ADR D2）。candidate は日次整理の検証を通ると daemon が正本に適用する（人も受信箱で accept / reject できる）。
- 確認は task 詳細の入力添付と KB の candidate で行う。stage 先の完了後削除は未実装。

## 実機確認の再実行（cos-chat-live.sh）

CoS chat の (a)〜(e)（往復・session の継続・画像入力・起票・screenshot の task への引き継ぎ・PDF の KB 取り込み）は
`scripts/dev/cos-chat-live.sh` で再実行する（同 ADR D5）。試験用 data dir に専用の config・DB・KB を作り、`CELERIS_CONFIG` ほか
`CELERIS_*` をその下だけに向けて一時 daemon を起こす。本番の設定・DB・KB・port（既定 17932、`COS_CHAT_LIVE_PORT` で変える）は
読まない・書かない。外部への通信は `full` の LLM 呼び出し（claude_oauth の既存ログイン）だけ。試験・CI からは呼ばない。

```sh
cargo build -p celeris -p celerisctl
bash scripts/dev/cos-chat-live.sh "$PWD" "$CARGO_TARGET_DIR/debug" <data dir> dry   # LLM を呼ばない疎通確認
bash scripts/dev/cos-chat-live.sh "$PWD" "$CARGO_TARGET_DIR/debug" <data dir> full  # (a)〜(e) を流す
```

- 引数が 4 つでない、または 4 つ目が `dry|full` 以外なら usage を出して exit 2。`<data dir>` は毎回新しい空の場所にする。
- 試験用の供給元は `max_runs = 4`（1 では CoS の turn が task worker と受信箱の triage の後ろで止まる）。
- 各 turn の `run_id` は `POST …/messages` の応答（queued では `null`）でなく、`GET /api/v1/chat/threads/{t}/messages` を
  `client_message_id` で引いて待つ。
- 終わりに一時 daemon を process group ごと止め、`pgrep -f <data dir>` で残りが無いことを `steps.log` に書く。

見る証跡（`<data dir>/evidence/`）:

- `verdict.txt` — (d)・(e) の PASS/FAIL。(d) は operation `task.create` が `applied` で `result` に screenshot の添付 id があり、
  `chat_attachment_refs`（`owner_kind=task`）があり、その task の最初の run の `prompt.txt` の「## 入力の添付」に載ること。
  (e) は operation `knowledge.record` が `applied` で、`GET /api/v1/knowledge/inbox/{id}` の `provenance` に PDF の添付 id が出ること。
- `steps.log` — 各 turn の `run_id`・終端状態・`session_mode`、daemon の停止と残り process。
- `db.txt` — `chat_runs`・`node_sessions`・`chat_messages`・`cos_operations`（`result_json` つき）・`cos_operation` の events・
  `chat_attachment_refs`・`tasks`。
- `kb-inbox.json`・`kb-inbox-<id>.json` — KB 候補の一覧と詳細（provenance）。
- `input-manifest.txt`・`prompt-files.txt`・`staged.txt` — 起票された task の入力 manifest、`prompt.txt` の一覧、stage された添付。
- `run-<turn>.json`・`post-<turn>.json`・`msg-<turn>.json`・`daemon.log` — 各 turn の run と daemon のログ。

## 質問への回答の live 比較（cos-chat-bench.sh answers）

既存の `full` 26 run 台本は起票・コメントだけを含む。回答の成功率は補助モード `answers` で別に確認する。
新しい試験用 data dir に質問待ち task を3件作り、通常 thread から指定した回答を適用する。
fixture の準備だけ一時 DB に質問と blocked 状態を挿入する。回答は run credential を使う
`/cos/operations` から適用され、指定 run の `question.answer` が applied、回答本文が一致、
CoS 監査記録が一致、`blocked → ready` の遷移、一時停止の維持を検証する。task worker は起動しない。

```sh
COS_CHAT_BENCH_PORT=17957 \
COS_CHAT_BENCH_LAB_DIR=<claude_max_lab のディレクトリ> \
bash scripts/dev/cos-chat-bench.sh "$PWD" "$CARGO_TARGET_DIR/debug" <新しい試験用 data dir> answers claude-code
python3 scripts/dev/test_cos_chat_answer_bench.py  # 検証器の負例。LLM は呼ばない
```

`claude_oauth` / `claude_max_lab` に固定する。認証ファイルは data dir へ権限600でコピーし、
host の認証ファイルを更新しない。OAuth の更新後に古いコピーを使うと認証失敗になり得る。
その失敗も保存し、有効な lab ログインで比較する。本番 config・DB・KB・release・systemd は変更しない。
`evidence/answers.json` に適用判定、`runs.json` に skill 読込回数・非 cache input 等を保存する。
証跡として保存するのは `evidence/` のみ。data dir の認証ファイル・api.token・run token を公開しない。

変更前を archive からビルドする場合も渡された `CARGO_TARGET_DIR` を維持し、ソースの時刻が古く
Cargo が変更後の binary を再利用しないように freshness を確認する。binary を別々に保存し、
source SHA と binary hash を残す。`COS_CHAT_BENCH_SOURCE_SHA=<変更前のSHA>` と
`COS_CHAT_BENCH_DRIVER_REPO=<この補助台本を含むworktree>` を指定すれば、変更前の skill と
binary に同じ補助台本を流せる。`full` の既存データと回答3件の集計は混ぜない。

## 添付と保持

画像・PDF を含む任意ファイルを送れる。既定は 1 ファイル 25 MiB、1 メッセージ 100 MiB・10 件、インスタンス全体 10 GiB。元 blob は DB の親ディレクトリを `data_dir` とした `<data_dir>/chat/attachments/<attachment_id>/blob`、upload 中は `<data_dir>/chat/staging/` に置く。DB に原名・サイズ・MIME・SHA-256・参照を保存する。CoS へは検証した添付を read-only で stage し、画像は harness の画像入力または読取 tool、その他は path と manifest で渡す。task/KB へ引き継ぐ際は参照を pin する。

CoS が thread workspace に書いた file（run の前後で新しく現れたか変わった通常 file）と、返事の本文が path で触れた workspace の file は、その返事の添付になる（[ADR 2026-10-08-cos-workspace-files-in-chat](../../agent-docs/adr/2026-10-08-cos-workspace-files-in-chat.md)）。dot で始まる名前・`attachments/`・`runs/`・symlink は除き、件数・大きさは上と同じ上限で、超える分は付けない。web では返事の本文の path が添付への link になり、押すとチャットの中で本文が開く（md は描画、text・csv は行番号付き。HTML・SVG・PDF は download だけ）。API の message には `workspace_files`（`path` と `attachment_id`）が載る。

未送信 upload は 24 時間後、最後の参照が外れた blob は 30 日後に GC される。参照中の message・task・KB candidate と実行中 run の blob は自動削除しない。本文・要約・監査は保持し、終端 run の text/tool stream 詳細だけ既定 30 日で GC する。daemon の周期 GC は約 1 時間ごと。容量不足時は参照と保持期限を web/API で確認し、管理外の `rm` で blob だけを消さない。backup/restore は SQLite と `chat/attachments` を同じ整合点で扱い、復元後に hash と参照の整合を確かめる。

## 本番への反映と昇格

1. 人が現行 config と DB・添付のバックアップ方法を確認し、上記設定を本番 config に反映する。旧 CoS run を drain/stop し、移行中に旧 Console と新チャットの両方を正本にしない。
2. 人が [selfdeploy](selfdeploy.md) に従い `scripts/selfdeploy/release.sh <ref>` → `scripts/selfdeploy/verify.sh <sha12>` を実行する。`scripts/selfdeploy/status.sh` で `verify.json.ok` と `live_ok`、`celerisctl release preview <sha12>` で対象・schema・差分を確認する。
3. 人が上記の検査結果と [selfdeploy の昇格条件](selfdeploy.md#4-昇格するpromotesh人だけ) を確認してから `scripts/selfdeploy/promote.sh <sha12>` を実行する。CoS に将来 standing authorization を与える場合も、対象・範囲・安全確認を policy skill に明記し、その範囲外や結果不明は人へ回す。現行 selfdeploy runbook の「人だけ」の指定を CoS が自己承認で越えない。
4. 人が `scripts/selfdeploy/status.sh`、`GET /api/v1/health`、web の新規スレッドでの一往復、`GET /api/v1/cos/inbox` と Discord test 送信で起動・経路を確認する。本番の変更操作や test 送信は、この手順を実施する人が行う。

旧版へ戻す場合は、まず [rollback 手順](selfdeploy.md#5-戻すrollbacksh人だけ) と schema version を確認する。旧 binary が新 schema を開けない場合は停止時に取得した DB と添付の対を人が復元する。DB だけ、または blob だけを戻さない。復元後に生じたチャットや操作は失われるため、作業前に現在の状態を保全する。

## 停止・session rollover・障害確認

チャットの「停止」は当該 run を止め、未着手 queue を pause する。再開は「キューを再開」または明示的な送信操作で行う。`cos.enabled=false` は新しい CoS 入力を止め、待ちの直接通知への退避条件になる。daemon 全体を止めた間は Discord 送信もできず、再起動時に未解決分を回収する。

rollover は context 上限、`[sessions] rollover_tokens`、または harness/session 設定の変更で起きる。`node_sessions` の thread ごとの現役 session と `chat_runs` の resolved config、スレッドの summary/`summary_through_seq`、次 run の履歴を照合する。session cache 消失や resume 拒否時は DB 要約・履歴から fresh session を作る。CoS が同じ入力・操作を二重実行していないか、operation id と events の actor/reason を確認する。

返答が止まったときは web で run の `queued/running/stopping/failed`、queue pause、quota/account 理由と最後の tool event を見る。`GET /api/v1/chat/threads/{thread_id}`、`GET /api/v1/chat/threads/{thread_id}/stream` または `GET /api/v1/chat/threads/{thread_id}/runs/{run_id}/events`、`GET /api/v1/cos/inbox` で保存状態を確認し、通知は `GET /api/v1/notify` と未達表示・daemon ログを見る。SSE cursor の期限切れは履歴 snapshot を取り直す。外部副作用の成否が不明なら再実行せず人に判断を上げる。CoS 不在の待ちは fallback 通知の理由・web link・未解決状態を確認する。

## 受信箱一次対応の運用確認

導入後と通知設定を変えた後に、人が web と API で次の 4 点を確かめる。本番での test 送信と override は人が行う。

1. **代答**: `GET /api/v1/cos/inbox?state=answered` で item の `reason`・`policy_version`・`operation_id` を見る。`GET /api/v1/cos/operations/{operation_id}` と元 task の events で actor=cos と理由を確認し、「受信箱」スレッドに「CoS が代わりに答えた」カードがあることを見る。
2. **Discord escalation**: `state=escalated` で `addressee=human` の item に対応する通知が `GET /api/v1/notify` に 1 件だけあり、本文に要点・選択肢・推奨と理由・web link（`[notify] web_base_url` + 該当画面）が入っていることを見る。通常の件は `[notify] digest_schedule` の時刻（既定は毎日 0 時 UTC）まで未送信（`sent_at` なし）で残り、過ぎると 1 通の集約で送られて同じ `sent_at` が付く。`web_base_url` が未設定・不正なら送信せず、`notify.web_base_url is missing or invalid` として未達のまま残る。webhook の secret（`[notify] discord_webhook_secret`）が無ければ未設定扱いで未達になる。どちらでも元の待ちは解決しない。Discord の返信・リアクションでは状態が変わらないことも確かめる。`addressee=operator` の item（CoS が外部 operator に回した件。ADR 2026-11-12-cos-triage-scope D2）には通知が無く、受信箱 thread の要約の判断は「外部 operator に回した」、card の state は `operator` で人待ちに数えない。
3. **CoS 不在の退避**（ADR 2026-11-11-cos-fallback-timing）: どの種類の件も、件の run か、件が後ろで待つ同じ thread の run が動いている（queued・running・stopping）間は退避しない。item が `fallback` になるのは、`cos.enabled=false`、CoS run が resolve せずに終わったとき（失敗・quota 切れ・途中で止まった・未処理のまま完了・run の記録が無い）、または安全網 `[cos.triage] fallback_after_secs`（未設定なら `[cos] max_wall_secs + 300`）を超えたときだけである。安全網は run の開始（件の run か、件が後ろで待つ run の `started_at`）から数え、動いている run が無ければ件を拾えるようになった時刻（到着と thread の直前の run の終わりの遅い方）から数える。どれかで item が `fallback` になり、「CoS 不在のため直接通知」の見出しと不在理由が付いた通知が revision ごとに 1 件だけ出ることを見る。送られる前に CoS が answer・observe・escalate したら、CoS の判定が採られ、fallback の通知は `ok=0`・`error="withdrawn: CoS judged before the send"` で取り下げられる（行は残る。escalate なら CoS の文面が同じ route で 1 回だけ送られる）。通常の件の退避は集約の時刻まで送られないので、その間に CoS が戻れば CoS の判定が採られる。送られた後の CoS の判定は件を変えず、resolve は 409 `cos_inbox_revision_conflict` を返し、判定と理由は rejected の CoS 操作の監査行に残る。送り直さない。CoS が回復しても同じ revision を再通知・代答しない。
4. **取消・差し戻し**: 代答カードの取消/差し戻し、または `POST /api/v1/cos/operations/{o}/override`（`mode=revoke|return`、人の認証のみ、理由必須）を使う。未消費の回答は待ちが新 revision で開き直り、消費済みは対象 task が pause されて新しい人待ちになり、不可逆な副作用は補償 task の id が返る。いずれも元の events は消えない。CoS の認証で override すると拒否される。

通知の通常経路が CoS の escalation と root の完了の要約だけであることは、旧 inbox reminder/digest・完了通知などが Discord に出ないこと（`GET /api/v1/notify` に直接送信の新規行が増えないこと）で確かめる。例外は上の退避と管理者の明示 test だけである。
