---
title: CoS の skill cos-inbox-triage §3 に reviewer が判定できなかった failed の件の rereview の答え方を入れ、policy_version を 14 に上げる
tasks: [01M9XHZM6FSF4K7D09EKBXMF6K]
status: done
updated: 2026-12-16
---
# CoS の skill cos-inbox-triage §3 に reviewer が判定できなかった failed の件の rereview の答え方を入れ、policy_version を 14 に上げる

完了日: 2026-12-16

設計: [ADR 2026-12-15-reviewer-not-judged-failure](../adr/2026-12-15-reviewer-not-judged-failure.md) の付記 A5。
起点: [2026-12-15-reviewer-not-judged-failure](2026-12-15-reviewer-not-judged-failure.md) の提案 4（人の決定 2026-12-15 19:10Z の取り次ぎ）。
文の案: [2026-12-15-reviewer-supply-limit](2026-12-15-reviewer-supply-limit.md) の提案 1。
先行の決定: 同 ADR の D1〜D5・付記 A1〜A4（task 01M9XHZM6526J2MBQH07411QF1）、
[ADR 2026-12-15-reviewer-not-judged-no-worker-rerun](../adr/2026-12-15-reviewer-not-judged-no-worker-rerun.md) の D1〜D5（task 01M9XHZM5SNRHHR5EEKJDF533M）。

## 結論

- `config/skills/cos-inbox-triage/SKILL.md` §3 の answer の箇条に、reviewer が判定できなかった failed の件の答え方を 5 項目で書いた
  （推奨 `rereview` の件は `task_scope` で `rereview`、refs に ADR 2026-12-15-reviewer-not-judged-failure と task。供給側の上限の件も
  すぐ答える。推奨の無い未判定の件は `operator` へ escalate。木の子。選択肢に `rereview` が無い件は対象外）。
  (e) の除外の注記からこの箇条を指した（除外は緩めていない）。§0・§2・他の category の条件は変えていない。
- 版を 13 → 14 に上げた（ADR 2026-11-11-cos-skill-sync D4 の手順。同じ commit で skill と `[cos.triage]` の既定と例を変えた）。
- code の判定（分類・推奨・照合・basis の検査）は変えていない。変えた code は版の文字列 1 か所（既定）と、方針の要点の見出しの版、試験の版だけ。

## 実装前 brief

1. 根本原因: skill §3 が rereview にも reviewer の供給側の上限にも触れていない。CoS は照合の行（`task_scope の候補`）か escalate の 422
   （`cos_answer_unreserved_recommendation`）から推奨に辿り着くことになり、`review_rework` の reopen を試して basis の 422 で断られる run が出る。
2. 責務 owner: CoS の判定の方針の正本 `config/skills/cos-inbox-triage/SKILL.md`（ADR 2026-11-11-cos-skill-sync D1）と、版の既定
   `crates/celeris/src/config/cos.rs` の `default_policy_version`。
3. 既存の再利用先: 受信箱の推奨（`human_inbox/failed.rs`）・照合（`triage_match` の A4）・木の子の rereview（`tree_child_infra::settle`）・
   skill と config の照合の門（`task_ops::cos_skill_gate::check`）と試験 `repo_cos_skills_pass_the_gate_under_the_default_triage_config`。
4. 選択肢: (a) §3 の answer の箇条に足す（採用。課題の指定どおりで、answer を選ぶ場面の規則なので）。(b) §2 の表に行を足す（表は人に回す
   基準の表で、答え方の詳細は §3 にあるので採らない）。(c) 常設の文脈の方針の要点にも足す（800 字の上限に 7 字しか余りが無く、failed の件
   だけの詳細なので採らない。見出しの版だけ 14 にした）。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 版 13 の記述（skill の版・見出し・description、`[cos.triage]` の既定、例の config、方針の要点の見出し、KB を既定の版で作る試験の版）。
   旧い版を受ける互換は置かない（版が合わなければ ADR 2026-11-11-cos-skill-sync D3 の門が CoS を止める）。
7. 不変条件: repo の skill の版と `[cos.triage]` の既定が同じ（`repo_cos_skills_pass_the_gate_under_the_default_triage_config`、
   `cos_triage_human_required_uses_the_routine_answer_vocabulary` の既定の版）。KB を既定の版で作る daemon の試験（`credential_wait_notify`・
   `root_done_summary`・`classify_tick/e2e`、既定を読む `script_generation_e2e`・`support/script_compare`）で CoS の run が門に止められない。
   方針の要点が 800 字以内（`cos_standing_inbox_run_carries_the_triage_policy_summary`）。

## 変更

commit（件名。基準は `git merge-base HEAD main`）:

- `cos-skill-rereview-answer fix: skill cos-inbox-triage §3 に reviewer が判定できなかった failed の件の答え方を足し、policy_version を 14 に上げる`
- `cos-skill-rereview-answer record: 進捗`
- `cos-skill-rereview-answer record: 提出時の HEAD の検査の結果を進捗に書く`

変えた file（fix の commit。版を上げる変更は 1 commit にまとめた。ADR 2026-11-11-cos-skill-sync D4）:

- `config/skills/cos-inbox-triage/SKILL.md`: §3 の answer の箇条、(e) の注記、`metadata.version`・description・見出しを 14。
- `config/skills/cos-inbox-triage/SOURCE.md`: 変更記録に 2026-12-16 の行。
- `crates/celeris/src/config/cos.rs`: `default_policy_version` を "14"。`crates/celeris/src/config/cos_tests.rs`: 既定の版の確かめを "14"。
- `config/celeris.example.toml`・`docs/ops/cos-chat.md`: 例の `policy_version = "14"`。
- `crates/task-worker/src/cos_chat/standing.rs`: `TRIAGE_POLICY` の見出し「policy 14 の要点」（本文は同じ。字数も同じ）。
- `crates/celeris/tests/credential_wait_notify.rs`・`crates/celeris/tests/root_done_summary.rs`・`crates/celeris/src/daemon/classify_tick/e2e.rs`:
  KB の fixture の版を "14"（既定の config と合わないと門が CoS を止める）。
- `docs/ops/mlsys-main-4-ops-r1.md` §8: 方針の版の変更記録に "13" → "14" の行。
- `agent-docs/adr/2026-12-15-reviewer-not-judged-failure.md`: 付記 A5（決定・理由・版・採らなかった案）。

変えていないもの: 受信箱の件の題・本文・選択肢・推奨、照合、basis の検査、dispatcher、API の型の形（`docs/api/v1`・`web/api/generated`）、web、
cos-operator の skill。試験用の任意の版（`cos_answer_first_defer.rs` の "13"、`cos_fallback_tests.rs` の "12" など）は既定と比べない値なので変えていない。

## skill の文の前後（`config/skills/cos-inbox-triage/SKILL.md`）

```diff
@@ -1,12 +1,12 @@
 ---
 name: cos-inbox-triage
-description: Celeris の受信箱の一次対応 policy（policy_version 13）。CoS が新しい通知・…（以下同じ）
+description: Celeris の受信箱の一次対応 policy（policy_version 14）。CoS が新しい通知・…（以下同じ）
 metadata:
   author: celeris
-  version: "13"
+  version: "14"
 ---
 
-# CoS inbox triage（policy_version "13"）
+# CoS inbox triage（policy_version "14"）
@@ -116,6 +116,25 @@
 - **answer**: §0 の人に残す件に当たらず、`task_scope` の根拠か下の決まった category の条件を `basis` で示せ、confidence が `min_confidence` 以上のとき。
   `answer` には既存の InboxAnswerBody（`option`・`note`・`payload`）を入れる。元の問いの選択肢以外を作らない。
+  reviewer が判定できなかった failed の件（v14。[ADR 2026-12-15 reviewer-not-judged-failure](../../../agent-docs/adr/2026-12-15-reviewer-not-judged-failure.md)
+  の D2 と付記、[ADR 2026-12-15 reviewer-not-judged-no-worker-rerun](../../../agent-docs/adr/2026-12-15-reviewer-not-judged-no-worker-rerun.md)）は次のとおり答える。
+  - 推奨が `rereview` の failed の件（題が `失敗: <題>（infra）`・`（infra・reviewer の resume の拒否が N 回続いた）`・
+    `（infra・reviewer の供給側の上限）`。照合の行は `task_scope の候補`）は、§0 の人に残す件に当たらなければ `task_scope` で `rereview` を
+    答える（`"answer":{"option":"rereview","note":"…"}`、refs に `{"kind":"adr","id":"agent-docs/adr/2026-12-15-reviewer-not-judged-failure.md"}` と
+    `{"kind":"task","id":"<task id>"}`）。reviewer は成果物を判定していないので、worker run を起こす `retry`・`reopen` は選ばない
+    （(e) `review_rework` の `reopen` は、差し戻しが無いので basis が 422 で断る）。attempts が残る task もこの件になる（Celeris は worker から
+    やり直さずに failed にする。no-worker-rerun の D1）。
+  - 題が `（infra・reviewer の供給側の上限）` の件も、cooldown が明けるのを待たずにすぐ `rereview` を答える。rereview の後の reviewer run は、
+    account・source の cooldown が明けるまで Celeris の routing が起こさない（reviewer-not-judged-failure の付記 A3）。待つ時刻を note に書かない。
+  - 推奨の無い未判定の件（本文の頭が「rereview の後も reviewer が判定できなかった（N 回続いた）」）は答えず、`operator` へ escalate する
+    （reviewer の基盤か account・source の状態を確かめる必要がある。`recommended` は `null`、`reserved_options` は空）。照合の行に
+    `review_rework の候補` が出ても `reopen` を答えない。供給側の上限の件は、`GET /api/v1/llm/accounts` で読んだ各 account の
+    `excluded_reason`・cooldown を reason に書く。
+  - 木の子（親の計画の unit が作った子 task）は、1 回目は daemon が同じ子を自動で rereview する（no-worker-rerun の D4）。子の件が推奨
+    `rereview` のまま開いていれば上と同じく答える。daemon が先に rereview していれば元の待ちは閉じていて、answer は 409 になる（§1）。
+    rereview の後も判定されないと、daemon は子を作り直さずに unit を `blocked(infra)` にし、障害通知を出す。このときの子の件は推奨が無いので、
+    上の規則のとおり `operator` へ escalate する（子を rereview しても unit は `blocked` から戻らない）。
+  - 選択肢に `rereview` が無い件（support task など、rereview できない task）はこの規則に当たらない。§2 の表のとおりに扱う。
 - **observe**: 判断の必要が無いもの（…以下同じ）
@@ -151,8 +170,8 @@
 - (e) に当てるのは、…（同じ）
   …受け入れ条件・仕様の変更や範囲外の作業を求める、秘密・権限・セキュリティ、外部公開、破壊的操作、予算・枠の超過、
-  human_required・human check の付いた task、reviewer の判定以外の失敗（command check・infra・予算切れ）、直す内容が
-  書いていない差し戻し。差し戻し文は reopen の後の run に「前回の判定」として届くので、note に写さなくてよい。
+  human_required・human check の付いた task、reviewer の判定以外の失敗（command check・infra・予算切れ。reviewer が判定できなかった
+  failed の件の答え方は上の answer の箇条）、直す内容が書いていない差し戻し。差し戻し文は reopen の後の run に「前回の判定」として届くので、note に写さなくてよい。
```

## 先行 2 task の決定との突き合わせ

| 先行の決定 | skill の文 |
|---|---|
| D2: 推奨 `rereview` は同じ worker の出力で 1 回目だけ。2 回目からは推奨なし（本文の頭「rereview の後も reviewer が判定できなかった（N 回続いた）」） | 推奨が `rereview` なら答える。推奨が無い未判定の件は答えず `operator` へ。CoS が rereview を繰り返す経路は無い |
| A1〜A3: 供給側の上限（`requeue limit (`）の件は題 `（infra・reviewer の供給側の上限）`・1 回目だけ推奨 `rereview`。待つのは routing で、時刻は受信箱に写さない | 同じ規則で答え、cooldown を待たずにすぐ答える。時刻を note に書かない。2 回目は `operator` へ、reason に account の `excluded_reason`・cooldown |
| A4: 推奨 `rereview` の件の照合は `task_scope の候補`。推奨の無い 2 回目以降は `review_rework の候補` のまま（supply-limit の未解決 1） | `task_scope` で答える。`review_rework の候補` が出ても reopen を答えない |
| D5・review_rework の basis: `reviewer(` で始まる verdict だけを差し戻しと読む | (e) の reopen は使わない（basis が 422）。(e) の除外の注記は残し、この箇条を指すだけ |
| no-worker-rerun D1: attempts が残っても判定されない review は failed（worker run なし）、推奨は同じ | attempts が残る task もこの件になると書いた。`retry`・`reopen`（worker run を起こす）は選ばない |
| no-worker-rerun D4: 木の子は daemon が 1 回 rereview、2 回目は `blocked(infra)` と障害通知。子を rereview しても unit は戻らない（同進捗の未解決） | 1 回目の件が開いていれば同じく答える（閉じていれば 409）。2 回目は推奨なしなので `operator` へ |
| D2 の 3 行目: rereview できない task は選択肢に `rereview` が無く推奨なし | この規則の対象外。§2 の表のとおり |
| ADR 2026-11-12-discord-person-or-operator D2: 推奨が人に残す選択肢でない件は人に回さない | 推奨 `rereview` は人に残す選択肢でないので CoS が答える。推奨の無い件の宛先は `operator`（`reserved_options` は空、人に残す件ではない） |

## 項目 5 の親 branch の版

`celeris/01M985CY47M9DDTT43VJNZPJYG`（と `celeris-wu/01M985CY47M9DDTT43VJNZPJYG/*`）を読みだけで確かめた（2026-12-16）。
`crates/celeris/src/config/cos.rs` の `default_policy_version` は "13"、`config/skills/cos-inbox-triage/SKILL.md` の `metadata.version` は "13"
（main と同じ）。`git diff main...celeris/01M985CY47M9DDTT43VJNZPJYG -- config/skills crates/celeris/src/config/cos.rs config/celeris.example.toml`
は `config/skills/cos-operator/` の 5 file だけを変え、cos-inbox-triage と `policy_version` を変えていない。版の番号はぶつからない。
`[cos.triage] policy_version` は cos-inbox-triage の版とだけ比べるので、親 branch が cos-operator の版を変えても照合に関わらない。
親 branch が後で `policy_version` を上げるときは、main のこの変更（14）を取り込んでから 15 にする。

## 証拠（提出時の HEAD で実行。基準は `git merge-base HEAD main`）

main は基準から進んでいない（`git log HEAD..main` が空）ので、取り込みは無い。次の結果は commit `cos-skill-rereview-answer record: 進捗` の
HEAD で実行した。その後の commit はこの節の追記だけ。

- `cargo test -p celeris --lib repo_cos_skills_pass_the_gate` → 1 passed（`repo_cos_skills_pass_the_gate_under_the_default_triage_config`）。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。
- `bash scripts/dev/test-affected.sh` → **未完走**。load 26〜34 の下で、この run の道具の timeout（90 分）で打ち切った（exit 143）。
  対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker。repo-health は verdict=pass（new 0・worsened 0）、
  repo_health_gate all checks passed。nextest は 6652 件中 1073 件を実行し、1061 passed・32 skipped。残りの 12 件は打ち切りの SIGTERM で止まった
  もので、FAIL は 0 件。完走の結果は celeris が走らせ直す検査に任せる。
- `cargo clippy --workspace -- -D warnings` → 時間切れで未実行（変えた Rust は文字列リテラルだけ）。

## 本番への移行

本番の状態（2026-12-16 に読みだけで確かめた。本番の config・KB・DB には触れていない）: `~/.config/celeris/config.toml` の
`[cos.triage] policy_version = "13"`（行が明示されている。2026-11-13 に人の承認で 12 → 13）、`[knowledge] root = "~/.local/share/celeris/knowledge"`、
`[cos] max_wall_secs = 900`、`[cos.triage] fallback_after_secs` は未設定（CoS が止まった件が人に直接回るまでの安全網は 900 + 300 = 1200 秒）。
今の `current` の `promote.sh` は CoS の skill の写しの段（`sync-skills.sh`）を持つ。

CoS run が止まる間: 昇格で新しい daemon が起き、KB の skill が版 14 になってから、config の `policy_version` が "14" に読み直されるまで、
dispatcher は CoS の run を claim しない（ADR 2026-11-11-cos-skill-sync D3）。受信箱に「CoS の skill が config と合わないので、CoS の run を
止めています」が 1 件出る（bad_news、source key `cos:skill-drift:cos-inbox-triage:14:13:`）。止まる間に届いた受信箱の件は消えずに待ち、
拾える状態になってから 1200 秒を超えた件は daemon が人へ直接回す（Discord と退避の行。ADR 2026-11-11-cos-fallback-timing）。
人へ直接回った件は、CoS が再開した後に統括スレッドで要約される（skill §11）。止まる時間を 1200 秒より短く保てば、件は CoS の一次対応に残る。

### 人の作業

1. この変更を含む release の昇格を決める（web の「リリース」画面で「昇格」を押すか、運用者に昇格を任せる）。
2. 本番 config の `[cos.triage] policy_version` を "13" から "14" に書き換えることを認める（本番 config の変更は人に残す件）。
   昇格と書き換えは組で行う。片方だけでは CoS が止まったままになる。
3. CoS が止まっている間（運用者の手順 1 の昇格から手順 3 の reload まで。目安は数分）に受信箱の件が人へ直接回り、Discord に通知が届いたら、
   web の受信箱の画面で答える。

### 運用者の作業（人が 1・2 を認めた後）

1. 昇格: release を `release.sh` で作って gate と `verify.sh` を通し、昇格する（web の「昇格」か `promote.sh <sha12>`）。`promote.sh` は最後に
   `sync-skills.sh` で KB の `skills/cos-inbox-triage` を版 14 に置き換え、KB の git に `selfdeploy: sync CoS skills from release <sha12>` を
   commit する。`promote.sh` が exit 4 で終わったとき（`promote.log` に `sync-skills.sh ... failed`）だけ、手で 1 回実行する:
   `bash ~/.local/celeris/releases/<sha12>/scripts/sync-skills.sh ~/.local/celeris/releases/<sha12> ~/.local/share/celeris/knowledge`
2. config の書き換え（昇格の直後、続けて行う）: `~/.config/celeris/config.toml` の `[cos.triage]` の行を
   `policy_version = "14"  # <日付> 運用セッション（人の承認）: release <sha12>（01M9XHZM6FSF、skill v14）の昇格と同時に 13→14` にする。
3. reload: 管理系の `POST /api/v1/reload` を送る（`[cos.triage]` は reload の次の tick から効く。docs/adr/2026-10-08-cos-source-fallback.md）。
   応答が 400 などで断られたら daemon を再起動せず、応答の本文を人に報告する。
4. 確かめ方（読みだけ）:
   - `grep -A2 '^metadata:' ~/.local/share/celeris/knowledge/skills/cos-inbox-triage/SKILL.md` が `version: "14"`。
     `git -C ~/.local/share/celeris/knowledge log -1 --name-only` が `skills/cos-*` だけを挙げる。
   - `GET /api/v1/health` の `cos_policy_version` が "14"。
   - 次の CoS run が起きる（受信箱の件の一次対応が再開する）。reload の後の CoS の操作が版 "14" で記録され、`rejected` が続いていない
     （`cos_policy_version_mismatch` なら版がずれている）:
     `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT id, action, state, policy_version, created_at FROM cos_operations ORDER BY created_at DESC LIMIT 5;"`
   - 受信箱の「CoS の run を止めています」の件は、確かめた後に運用者が閉じる。
   - 版 14 の効き方: reviewer が判定できなかった failed の件（`失敗: <題>（infra…）`・推奨 `rereview`）が次に出たら、CoS の受信箱の行の
     `reason` が `task_scope` の rereview の答えであること。手順は [2026-12-15-reviewer-supply-limit](2026-12-15-reviewer-supply-limit.md) の
     「本番への移行」の 3・4。推奨の無い未判定の件は `GET /api/v1/cos/inbox?state=escalated` の `addressee=operator` に出る。
5. rollback: 版 14 より前の release に戻したときは、`rollback.sh` が戻した先の release の skill（版 13）を KB に写す。運用者は config の
   `policy_version` を "13" に戻して reload する（戻さないと CoS は止まったまま）。
6. 消した config 欄は無い。

## 未解決

- 実 LLM の CoS が新しい箇条に従って `task_scope` で `rereview` を答えるかは、本番で次の件が出たときに確かめる（未確認）。
- 推奨の無い 2 回目以降の未判定の件の照合は `review_rework の候補` のまま（supply-limit の進捗の未解決 1・提案 2）。skill は reopen を
  答えないと書いたが、照合の行と skill の文が食い違って見える。
- `blocked(infra)` の unit を人・運用者がやり直す入口が無い（no-worker-rerun の進捗の未解決）。木の子の 2 回目を `operator` に回しても、
  運用者は reviewer の基盤を直せるが unit を戻す手段が無い。

## 提案

- 提案 1: 照合（`triage_match`）が、推奨の無い未判定の件（D1・A1 の数が 2 以上）を `review_rework の候補` でなく「operator 宛ての候補」と
  出す（supply-limit の進捗の提案 2 と同じ。skill の文と照合の行をそろえる）。
- 提案 2: 方針の要点（`TRIAGE_POLICY`、800 字）に failed の件の答え方を 1 文足すなら、字数の上限を上げるか、既存の文を縮める判断が要る。
  今は見出しの版だけを 14 にし、本文は変えていない。
