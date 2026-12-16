---
title: 進捗の「提案」が人の問い・後続 root になるまでの実経路と、本番で有効な版
tasks: [01M9YC2H3QCA38P82CNKFFED7C]
status: done
updated: 2026-12-16
---
# 進捗の「提案」が人の問い・後続 root になるまでの実経路と、本番で有効な版

完了日: 2026-12-16（調査だけ。`crates/` は変えていない）

## 結論

- 提案が「起票するか」の問いに変わる最初の場所は、root の完了まとめの指示文（表の段 3）。`COS_INSTRUCTION` は、CoS に
  「人が次にやること（…提案・follow-up）」を書かせ、同じ run での task の変更を禁じる。CoS は提案を採るか棄てるかを決められず、
  人への作業として書くしかない。この文は triage を通らずに Discord へ送られる（段 9）。
- 人が「起票する」と答えると、CoS はその発言を `instructed_by` に引いて root を作る（段 6）。新しい root も進捗に「提案」を書くので、連鎖が続く。
- 提案が出ない状態は例外になっている。2026-12-13〜16 の進捗の本体 28 file は、全て「提案」に中身がある。
- 完了まとめは未達を落としている。同じ 28 file のうち 18 file は未解決の節に中身があるのに、まとめの事実には出ない。書式の guide の見出しは
  `## 未解決`、コードが探す見出しは `## 未解決事項` で、一致しないため。
- 起票 API は採否を検査しない。controller が `enabled` でない案件では、CoS の `task.create` は `instructed_by`・許可・採否の記録のどれも無しで通る。
  worker の下書きを始める `task.accept` も、`basis` 無しで通る。
- `followups.json` は、提案を人の TODO に変える経路である（下書きの root になり、受信箱の `InboxKind::DraftAccept`「下書きの受け入れ」に出る）。
  `report.kind = proposal` は、直接は変えない（受信箱にも通知にも出ない）。
- 本番の版は release（main の commit で、件名は `reviewer-infra-backoff record: 進捗と提出時の HEAD の検査の結果を書く`。2026-12-16T11:50:17Z に昇格）、policy_version 14、KB の skill は `cos-inbox-triage` 14 と `cos-operator` 9。表の段の file は、
  この release と main で同じ内容である。
- C（01M9XHZM6FSF）は main に入り、本番でも有効になっている。次の版は 15 で、C を待つ必要はもう無い。

## 読んだ版

- 行番号は main の commit（件名 `selfdeploy-tests-auto record: 進捗（経路一覧・設計の決定・提出時の HEAD の検査）`）で読んだ。
  この unit の branch は main より古いので、main の tree を一時 dir に書き出して読んだ。
- 2026-12-16 12:4xZ の main の先頭（件名 `eval-prep-mark record: main の ADR tick-git-nfs-stall §25（repair-finish-git-limit）と節の番号が重なったので、…（rebase の衝突の解消）`）でも同じ行である。
  その間の 5 commit が変えたのは `crates/task-dispatch` の評価の用意（`eval_prepare`・`eval_trials`）と `crates/task-ops/src/changes.rs` だけで、表の段の file を含まない。
- 本番の版は 2026-12-16 11:44Z に確かめ、12:42Z に確かめ直した（11:50Z に release が昇格していた）。この run には API の token が無いので、認証の要らない `GET /api/v1/health` と、release の dir・KB・
  config の file の読み取りだけを使った。本番 DB は読んでいない。
- 注: release と main の commit の hash はこの file に書いていない。どちらも main の commit だが、この unit の branch の base より新しく、
  `progress-index.sh --check`（基準は branch の merge-base）が通さない。hash は `GET /api/v1/health` の `release` か
  `git log main --fixed-strings --grep='<件名>'` で 1 件に決まる。main を取り込んだ後の unit（report）なら hash で書ける。

### 本番で有効な版

| 対象 | 本番の値 | 確かめ方と結果 |
|---|---|---|
| release | main の commit で、件名は `reviewer-infra-backoff record: 進捗と提出時の HEAD の検査の結果を書く`（昇格 2026-12-16T11:50:17Z、mode `live`、実行者 `external_operator:claude-code-ops-session`、含む task は 01M9Y6XH2V5Q）。その前の release は件名 `blocked-infra-unit-retry record: release gate の差し戻しの原因（枠の待ちで 7200 秒の上限に達した）と提出時の HEAD の検査を進捗に書く`（昇格 10:19:08Z、含む task は 01M9Y6XH2C7Y と 01M9X57WCH34） | `GET /api/v1/health`（`127.0.0.1:7710`）の `release`。`/local/celeris/state/current` の link と `promoted.json` の `from`・`included` も同じ。sha はこの run の `result.json` に書いた（上の注） |
| DB の schema | 128（経路 `operator` を足した migration 0124 を含む） | `GET /api/v1/health` の `schema_version` |
| `[cos.triage] policy_version` | 14 | `GET /api/v1/health` の `cos_policy_version`。`config.toml` の値も `"14"` |
| KB の skill `cos-inbox-triage` | 14 | KB の `skills/cos-inbox-triage/SKILL.md` の `metadata.version`。release の写し・main と `diff -rq` で差なし |
| KB の skill `cos-operator` | 9 | 同上。差なし |
| `fallback_after_secs` | 未設定。`[cos] max_wall_secs` 900 + 300 = 1200 秒になる | `config.toml` に欄が無い。既定の計算は `crates/celeris/src/config/cos.rs:235` |
| 表の段の code | release と main で同じ | 12:42Z の release の commit と main の先頭の間の `git diff --name-only` は 37 file（評価の用意・selfdeploy の試験など）。段の file（`root_done`・`cos_chat`・`triage`・`goal_guard`・`strategy_gate`・`cos/ops`・`cos/inbox`・`followup`・`human_inbox`・`reports.rs`・`notify`・`standing`・`config/skills/`・`CLAUDE.md`・書式の guide・migration 0124）は含まない |
| `CLAUDE.md`・書式の guide | release では決まらない。worker は自分の作業ツリーの file を読む（Codex・Pi・ACP には `crates/task-worker/src/required_rules.rs` が写す） | 直しが main に入った後に base を取った task から効く。走っている task には、main を取り込むまで効かない |
| 案件の controller の mode | 未確認 | token つきで `GET /api/v1/projects/<案件 id>/controller` の `mode` を読む。段 6 の検査が効くかがこの値で決まる |
| 生きている authority grant | 未確認 | token つきで `GET /api/v1/projects/<案件 id>/authority` を読む |
| Discord の webhook の登録 | 未確認（`[notify]` と `web_base_url` は設定済み） | token つきで `GET /api/v1/notify` の `configured` を読む |
| 外部の運用者の監視と push | 未確認 | 運用者の session に、今動いている監視の台本と通知の条件を聞く |

## 段ごとの表

「本番」の列の「同じ」は、上の release と main で同じ内容という意味。

| 段 | 何が起きるか | main の file:line | 本番 | 提案が何に変わるか |
|---|---|---|---|---|
| 1. 提案を書く規則 | 完了のたびに進捗へ「未解決事項、提案」を書かせる。仕様変更の提案もここに書く。書式の見本に `## 提案` がある | `CLAUDE.md:17`、`CLAUDE.md:21`、`agent-docs/guides/progress-files.md:41`、`agent-docs/adr/0128-docs-layout.md:69-70` | 各 task の作業ツリーの版 | まだ変わらない。「無ければ空でよい」と書いていないので、毎回何かが書かれる（28 file 中 28 file） |
| 2. 完了の事実の集約 | root の done で、進捗の節の有無だけを読む。「提案」に中身があれば「提案: あり」と書く | `crates/task-ops/src/root_done.rs:17`（root の判定）、`:199-233`（節の判定、`has_proposal` は `:231`）、`:308-378`（事実の文、提案は `:367-369`）、`crates/task-dispatch/src/root_done_probe.rs:302-340`（進捗の探し方） | 同じ | 提案が完了の成果と並ぶ事実になる。採否・理由・再評価条件の欄は無い。受け入れ判定は番号と合否だけで、条件の文と証拠は出ない |
| 3. CoS への指示 | 事実を CoS の thread に user message として置き、CoS run を起こす | `crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs:48-51`（`COS_INSTRUCTION`）、`:55-57`（controller が `enabled` のときの追記）、`:235-272`（置く thread と投稿） | 同じ | **人の TODO と「起票するか」の問いに変わる**。(4)「人が次にやること（…提案・follow-up）」を書かせ、「task や組織は変更しないこと」で採否の実行を禁じる |
| 4. CoS の常設の文脈と skill | CoS が起票・質問を決めるときに読む規則 | `crates/task-worker/src/cos_chat/standing.rs:25-36`（triage の要点）、`:76-77`、`:114`、`config/skills/cos-operator/operations.md:184-210`（起票の形）、`config/skills/cos-operator/production.md:26`、`config/skills/cos-operator/explaining.md:10-14`、`config/skills/cos-inbox-triage/SKILL.md:112-113`・`:230` | policy 14・skill 14/9 で同じ | **問いに変わる**。提案の採否（統合・採用・保留・棄却・終了）の規則が無く、grant が無ければ「任された範囲の件も人に確かめる」（`standing.rs:114`）。**後続 root に変わる**: 運用者の作業があれば「運用者向け task を起票」させる |
| 5. 受信箱の一次対応（triage） | 新しい待ちと通知を CoS に渡し、代答・見届け・人か運用者への回付を選ばせる | `crates/task-dispatch/src/dispatcher/cos_chat/triage.rs:243-256`（取り込み）、`:287-308`、`crates/task-ops/src/triage_match.rs:99-165`（照合） | 同じ | 段 3 の文はここを通らない。worker の決定・質問・下書きは通る。下書きの受け入れ（`InboxKind::DraftAccept`、`crates/task-ops/src/human_inbox.rs:36`）には照合の候補が付かない（`triage_match.rs:158` の `_ => {}`） |
| 6. 起票 API | CoS の `task.create`・`task.accept` を監査つきで実行する | `crates/task-api/src/cos/operations.rs:803-888`（検査の順）、`crates/task-api/src/cos/goal_guard.rs:257-293`（`check`）、`:125-198`（`authority_gate`）、`crates/task-api/src/cos/strategy_gate.rs:44-61`、`crates/task-api/src/cos/ops/tasks.rs:119-132`、`crates/task-api/src/cos/inbox.rs:253-263`（`basis` の要る操作） | 同じ | **後続 root に変わる**。検査は「controller が `enabled` の案件の root」と「`strategy` の欄がある起票」だけ。`task.create` は `action_class_of`（`goal_guard.rs:41-71`）に無く、`authority_gate` を素通りする。`task.accept` は `answers_wait` に無いので `basis` も要らない。起票の関数（`crates/task-api/src/handlers/tasks.rs:538`）の検査は案件・repo の有無と形だけ |
| 7. 人への質問の作成 | CoS が `escalate` すると、宛先・要点・背景・答えた後の動き・選択肢の packet を作る | `crates/task-api/src/cos/inbox.rs:105-125`（`to`・`background`・`on_answer`）、`:374-450`（検査）、`:638-686`、`crates/task-api/src/cos/inbox/reserved_options.rs:21-70` | 同じ | 受信箱の件だけがこの検査を通る。`background`・`on_answer` は任意。今人が決める理由・期限・無回答時の扱いの欄は無い。段 3 の問いは packet にならず、どの検査も受けない |
| 8. CoS が答えないときの退避 | 1200 秒以内に CoS が答えない件を、人へ直接送る | `crates/task-dispatch/src/dispatcher/cos_chat/fallback.rs:89-138`（条件）、`:244-282`（文） | 同じ | 下書きの受け入れや決定も、CoS の判断なしに人の問いになる。推奨が無ければ「CoS の推奨なし」と付く |
| 9. 送信 | 未送信の行を 1 件ずつ Discord に送る | `crates/celeris/src/notify.rs:119-134`（`select_routes_batch`）、`crates/celeris/src/notify/triage.rs:24-29`（完了まとめはそのまま送る）、`:92-110`（packet の文）、`:164-212`（送る直前の確認）、`crates/task-core/migrations/0124_cos_operator_route.sql` | 同じ（migration 適用済み） | 完了まとめは 1 root ごとに即時に送られ、集約も間引きも無い。待ちの行が無いので、人が答えたか・同じ問いかを後から判定できない |
| 10. 外部の運用者への受け渡し | `to=operator` は経路の行だけを作り、誰にも送らない。「運用者の作業」は CoS の返事の文に書かれる | `crates/task-api/src/cos/inbox.rs:796-826`、`crates/task-core/src/cos_fallback.rs:84-109`、`crates/task-core/src/chat/digest.rs:214`、`crates/task-worker/src/cos_chat.rs:154` | 同じ | **二重に届く**。下の「外部の運用者への二重転送」を見る |

### 提案が「起票するか」の問い・人の TODO・後続 root に変わる箇所

コードから言えるのは、各箇所で提案がどの形に変わりうるかまでである。実際の文面と件数は数えていない（unit timeline が 12/13〜15 の記録で数える）。順は経路の流れの順。

1. 段 3 の `COS_INSTRUCTION` (4)（`root_done.rs:50`）: 提案 → 人の TODO と「起票するか」の問い。
2. 段 6 の `task.create`（`cos/ops/tasks.rs:119`）: 人の「起票する」 → 後続 root。人の発言を引けば採否の理由も再評価条件も要らない。
   実例は C の進捗（`agent-docs/progress/2026-12-16-cos-skill-rereview-answer.md`）で、起点が「提案 4（人の決定…の取り次ぎ）」と書かれている。
3. 段 4 の skill と常設の文脈（`standing.rs:114`、`explaining.md:10-14`、`production.md:26`）: 委任の無い件 → 人への確認、運用者の作業 → 後続 root。
4. `followups.json`（下の節）: worker が挙げた後続 → 下書きの root → 「下書きの受け入れ」の問い。
5. worker の `result.json` の `decisions`（`crates/task-worker/src/preamble.rs:73`）: worker が「この提案を起票するか」を決定として出せば、
   受信箱の決定になる。CoS は `task_scope` で答えられる（`triage_match.rs:149-157`）。答えなければ段 7・8 で人に届く。

## `followups.json` と `report.kind = proposal`

### `followups.json` → 下書き → 受信箱: 変える

- worker への指示は「人が後続の起票を頼んだ場合」に限っている（`crates/task-worker/src/claude_code/prompt.rs:656-664`）。daemon は頼まれたかどうかを
  確かめない。
- run の終わりに daemon が読み、1 件ずつ `draft` の独立した root を作る（`crates/task-dispatch/src/dispatcher/followups.rs:81-131`、
  `crates/task-ops/src/followup.rs:221-313`）。`parent` は捨て（`:122-126`）、状態は必ず `draft` にする（`:144-151`）。
- 下書きは受信箱の `InboxKind::DraftAccept`（定義 `crates/task-ops/src/human_inbox.rs:36`、件を作るのは `:854-911`、種類は `:878`、件の id は
  `draft_accept-<親 task の id か root>`（`:877`））になる。題は「下書きの受け入れ: <親の題>（n 件）」で、親ごとに 1 件にまとまる。選択肢は「受け入れて始める」「取り消す」、
  推奨は無い（`:893`）。これは「起票するか」と同じ問いである。
- 答えは `POST /api/v1/inbox/items/{id}/answer` で受け、`DraftAccept` の分岐が `POST /api/v1/tasks/{id}/accept` か `/cancel` に写す
  （`crates/task-api/src/inbox_notifications.rs:220-235`、下書きが複数なら各 task に送る `:473-490`）。受け入れた下書きは `ready` になり、そのまま走る。
- `DraftAccept` は `InboxKind::HUMAN_WAITS`（`human_inbox.rs:101-114`、`:109`）に入っている。答えずに置くと停滞の判定 `human_wait_aging` の対象になり、
  「人の待ちが古い」という別の件としても人に届く。
- この件は段 5 の triage を通る。skill 14 の §0 は人に残す件以外を CoS に任せるので CoS は答えられるが、照合の候補も推奨も無い。
- 重複の抑止は「同じ案件・同じ題名・終端でない」だけ（`followup.rs:160-171`）。前の task が終わった後に同じ後続が来れば、もう一度下書きになる。
- 1 run の上限は 20 件（`followup.rs:33`）。目的ごと・累計の上限は無い。

### `report.kind = proposal`: 直接は変えない。間接の経路が 1 つある

- 結果の `report.kind` は固定表で報告の種類に写すだけ（`crates/task-dispatch/src/reports.rs:97-102`、`:187`）。受信箱の待ちは作らない。
- 通知の取り込みは `Proposal` を飛ばす（`crates/task-ops/src/notify_feed.rs:272`）。CoS の triage にも Discord にも届かない。
- `report.kind` を書けと worker に指示する文は、main の prompt・config の見本に見つからない（読み取り側の `crates/task-worker/src/result_report.rs` だけ）。
  本番の組織の brief にあるかは未確認（token つきで `GET /api/v1/org` の `brief` を読む）。
- 間接の経路: 配送の無い task の報告は、上の部署の「報告のまとめ」に入る（`crates/celeris/src/reports.rs:206-222`）。まとめの指示は「次にできそうなこと」を
  書かせる（`crates/task-core/src/report.rs:588-590`）。まとめは種類 `result` の報告になり、通知になって（`notify_feed.rs:270`）CoS の triage に届く。
  ここで提案が CoS の目に入るが、待ちではないので見届けで閉じる。人の TODO にはならない。

### 途中目標レビューの「次の提案」（ADR-0038）: 今は動かない

- 途中目標の判定 run の起動は撤去済み（`crates/celeris/src/daemon/tick_loop.rs:271`）。`milestone_proposal` の取り込みも撤去済み
  （`crates/task-dispatch/src/dispatcher/worker_finish.rs:973`）。人の判定の入口は 410 を返す（`crates/task-api/src/milestones.rs:50`）。
- 指示文と読み取りの関数は残っている（`crates/task-worker/src/preamble.rs:1234-1244`、`crates/task-worker/src/result_report.rs:44`）が、呼ばれる経路は無い。

### 同じ形で人に届く隣の経路

この task の主題ではないが、新しい規則の対象に入れるかを設計で決める必要がある。

- 健全性の棚卸し（cron）が作る下書き: `crates/task-dispatch/src/health_review/inventory.rs:176`。下書きなので「下書きの受け入れ」に出る。
- 日次の知識整理の `human_decisions`: `crates/celeris/src/knowledge_curation.rs:731`。決定として受信箱に出る。
- 統括 CoS の定期見直しの報告: `crates/task-api/src/cos/review.rs:78`（`chat.review_report`）。「前回から増えた人の判断が要る件」を統括の thread に書く。

## 外部の運用者への二重転送

- `to=operator` にすると Discord には送られない。ところが元の待ちは開いたままなので、`GET /api/v1/inbox`（`crates/task-api/src/handlers.rs:61`）には出続ける。
- 外部の運用者の台本（本番 host の `~/.local/celeris/inbox_watch_6h.sh` と `inbox_diff.py`）は、この API を 60 秒ごとに読み、承認・質問・下書き・
  要注意・browser の待ち・決定の新しい件を全て拾う。CoS の triage の結果（経路・宛先・`basis`）は見ていない。
- このため、CoS がまだ判断していない件、CoS が答える件、CoS が Discord で人に送った件が、外部の運用者からも人に届きうる。
- 逆に、完了まとめの中の「運用者の作業」は受信箱に出ないので、この台本では拾えない。CoS の返事を読むまで運用者に伝わらない。
- Celeris 本体に Web Push の実装は無い（`crates/`・`web/` で `PushSubscription`・`web_push` などの一致は 0 件）。人の端末への push は外部の運用者の
  session の機能で、送る条件は未確認。この台本が今も動いているかも未確認。

## 並行する task との重なり

衝突の有無は `git merge-tree --write-tree main <branch>` で確かめた（どの branch にも書いていない。main は上の先頭の commit）。

| task | main への取り込み | この task が変える見込みの file との重なり | 衝突の見込みと進め方 |
|---|---|---|---|
| C 01M9XHZM6FSF（triage §3、policy 14） | 済み。本番でも有効 | `config/skills/cos-inbox-triage/SKILL.md:119-137`（C の文）、`SOURCE.md`、`crates/celeris/src/config/cos.rs:130`、`config/celeris.example.toml:777`、`standing.rs:25`、`docs/ops/cos-chat.md` | 衝突しない。unit skills-v15 は main の上で 15 に上げ、§3 の箇条を残す。本番の config は 14 への切替が済んでいるので、C の切替と 1 回にまとめることはできず、15 への切替がもう 1 回要る |
| 項目 5 の親 01M985CY47M9（実 LLM の閉ループ） | 未（main に無い commit 443 件、main から 526 件遅れ） | `config/skills/cos-operator/` の `SKILL.md`（版 13）・`SOURCE.md`・`operations.md`・`project-controller.md`・`strategy-review.md`、`crates/task-api/src/cos/goal_guard.rs`、`crates/task-api/src/cos/strategy_gate.rs`、`crates/task-core/src/project_wake.rs`、`crates/task-api/src/handlers/tasks.rs`、`triage.rs`（3 行）、`crates/task-ops/src/project_snapshot.rs` | **衝突する見込みが高い**。今の main とも 19 file で衝突する（段の file は含まない）。この task が `goal_guard.rs` の冒頭・`project_wake.rs` の種類・`cos-operator` の版を変えると増える。`cos-inbox-triage` は変えていない。`cos-operator` の版は 10〜13 がこの branch で使われているので、重ならない番号にする。migration の `0128` も main の `0128_drop_work_unit_last_checkpoint_run_id.sql` と番号が重なっている（あちらの取り込みで直す件）。この task が migration を足すなら番号がさらにずれる |
| S 01M9Y7AAFFDE（CoS の停止の知らせ） | 未（main に無い commit 8 件、main から 2 件遅れ） | `crates/task-dispatch/src/dispatcher/cos_chat/fallback.rs`、`crates/task-ops/src/cos_first_response.rs`、`crates/task-ops/src/cos_skill_gate.rs`、`agent-docs/adr/2026-11-11-cos-skill-sync.md` の付記、`scripts/selfdeploy/sync-skills.sh` | 今の main とは衝突しない。S は「CoS が止まっている知らせ」を待たずに人へ送る。unit question-digest が `fallback.rs` の条件を変えるなら、S の取り込みの後に作り、この知らせを日次の集約に入れない |
| 01M9Y6XH2C7Y（止まった unit をやり直す入口） | 済み。本番でも有効 | `crates/task-api/src/cos/ops/tasks.rs`（5 行）、`docs/api/v1/api.md`・schema | 衝突しない。操作は人だけに許され、CoS の操作には無い。unit authz-split は、この操作を CoS に開けない |
| B 01M9XHZM6526（reviewer の供給側の上限） | 済み。本番でも有効 | `crates/task-ops/src/triage_match.rs:138-144`、`crates/task-ops/src/human_inbox/failed.rs:127`、`crates/task-ops/src/inbox.rs`、ADR 2026-12-15-reviewer-not-judged-failure の付記 A1〜A4 | 衝突しない。照合に下書きの候補を足すなら、B の `rereview` の分岐の順を変えない |
| goal-loop の親 01M9297Q5X48（戦略の実行基盤の実用化） | 未（main に無い commit 71 件、main から 523 件遅れ） | 段の file は変えていない。`crates/task-core/src/project_proposal.rs`、`crates/task-worker/src/claude_code/prompt.rs`、`crates/task-worker/src/protocol.rs`、`docs/architecture-map.md` | 段の file では衝突しない。`docs/architecture-map.md` は今の main とも衝突している。Outcome・戦略・controller の仕組みはこの親が持つ。この task はそれを読んで目的ごとの判断を記録する側だけを足し、仕組みを二重に作らない |

task の状態（done か reviewing か）は API の token が要るので未確認。上の「取り込み」は git の祖先関係だけで判定した。

## 設計（unit adr）に渡す事実

判断はしていない。決めるときに使う事実だけを書く。

- 段 3 を変えるだけでは足りない。完了まとめの run は task の変更を禁じられているので、CoS が採否を記録する操作をこの run に許すか、別の run に渡すかが要る。
- 採否の記録を置ける既存の欄は、controller の判断の記録（`GET /api/v1/projects/<id>/controller/decisions`）と、案件の要約（`project.status_put`）。前者の行は
  controller が作るもので、CoS の操作の表（`crates/task-api/src/cos/ops/projects.rs`）に書く操作は無い。
- 同一事象の鍵は、完了まとめが `<task id>:<done の seq>`（`crates/task-ops/src/root_done.rs:35-37`）、受信箱が（種類・id・開いた時刻）、後続が題名。提案の中身を指す鍵は無い。
- `ActionClass::LaunchRoot` は既にあり（`crates/task-core/src/authority.rs:28`）、使うのは controller の起票（`crates/task-core/src/store/project_wake.rs:883`）と、人が controller の mode を上げるときの許可の発行（`crates/task-api/src/handlers/project_controller.rs:84`）だけ。CoS の `task.create` は使わない。
- `authority_gate` は統括 CoS と controller が `off` の案件に当たらない（`goal_guard.rs:106-114`）。統括の thread からの起票は、分類を足しても素通りする。
- 完了まとめに達成条件と証拠を残すには、`root_done.rs:352-361` の「番号:合否」に、条件の文と検査の結果が要る。

## 証拠

提出時の HEAD で実行した。基準は `$CELERIS_WU_BASE`。

- 節の集計: main の `agent-docs/progress/2026-12-1[3-6]-*.md` 28 file に、`progress_sections` と同じ規則（見出しの完全一致、「なし」の 1 行を除く）を当てた。
  「提案」に中身があるもの 28、`## 未解決事項` で拾えるもの 8、別の見出し（`## 未解決`）で落ちるもの 18。残る 2 file は未解決が「なし」か空。
- `GET /api/v1/health`: HTTP 200、`release` は上の release（12 桁の sha）、`cos_policy_version` は `14`、`schema_version` は 128。12:42Z の再確認でも
  policy・schema は同じで、`release` だけが 11:50Z の昇格の後の release に変わっていた。`config.toml` の `[cos.triage] policy_version = "14"`（416 行）。
- `diff -rq`（main・release・KB の `cos-inbox-triage` と `cos-operator`）: 差なし（12:42Z に新しい release の `skills/` でも確かめ直した）。
- 計画の check（`test -f` と `grep -q` で `policy_version`・`COS_INSTRUCTION`・`DraftAccept`・`select_routes_batch`・`01M9XHZM6FSF`・`01M9297Q5X48`）: exit 0。
  前回の提出は `DraftAccept` の語が無く exit 1 だった（「下書きの受け入れ」とだけ書いていた）。
- `git merge-tree`: 01M985CY47M9 は 19 file、01M9297Q5X48 は 5 file、S は 0 file で衝突。
- `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）
- 範囲の check（`sh "$CELERIS_WU_SCOPE_PATHS"`）: exit 0。変えた path はこの file 1 つだけ
- `git diff --stat "$CELERIS_WU_BASE" -- crates`: 出力は空（`crates/` に差分なし）
- 実行していないもの: `test-affected.sh`・`cargo clippy`・`cargo fmt`。この unit の差分は Markdown 1 file だけのため。

## 未解決事項

- 上の表の「未確認」の 4 行（controller の mode、生きている grant、webhook の登録、外部の運用者の監視と push）は、API の token か運用者への確認が要る。
  controller の mode が `enabled` なら、段 6 の root の起票は今も `project_controller_owns_launch` で断られる。

## 提案

なし
