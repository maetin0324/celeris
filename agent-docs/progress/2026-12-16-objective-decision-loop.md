---
title: 自己改善の連鎖起票と細かな認可依頼を止め、CoS が目的ごとに作業の採否・継続・終了を判断する
tasks: [01M9YC2H3QCA38P82CNKFFED7C]
status: done
updated: 2026-12-18
---
# 自己改善の連鎖起票と細かな認可依頼を止め、CoS が目的ごとに作業の採否・継続・終了を判断する

完了日: 2026-12-18（実装・回帰試験・比較・独立レビューまで完了。task の final review の差し戻し〈指摘 3 つ・advisory 2 つ〉への対応も同日に完了。
2026-12-18 のリリース準備の差し戻し〈e2e 試験 1 件の fixture〉への対応も済んだが、直した後の release gate の全体は未確認。
本番への切替は未実施で、下の「本番への移行」の人の作業と運用者の作業が残る）。

設計は [ADR 2026-12-16-objective-decision-loop](../adr/2026-12-16-objective-decision-loop.md)（D1〜D8、付記 A1〜A12）。
段ごとの記録は `2026-12-16-objective-decision-loop/` の下にある:
[path-table](2026-12-16-objective-decision-loop/path-table.md)・[timeline](2026-12-16-objective-decision-loop/timeline.md)・
[adr](2026-12-16-objective-decision-loop/adr.md)・[proposal-path](2026-12-16-objective-decision-loop/proposal-path.md)・
[objective-ledger](2026-12-16-objective-decision-loop/objective-ledger.md)・[authz-split](2026-12-16-objective-decision-loop/authz-split.md)・
[question-digest](2026-12-16-objective-decision-loop/question-digest.md)・[compare](2026-12-16-objective-decision-loop/compare.md)・
[skills-v15](2026-12-16-objective-decision-loop/skills-v15.md)、差し戻しへの対応は `fix/` の下の
[compare-premise](2026-12-16-objective-decision-loop/fix/compare-premise.md)・[ctl-followup-text](2026-12-16-objective-decision-loop/fix/ctl-followup-text.md)・
[skill-ops-text](2026-12-16-objective-decision-loop/fix/skill-ops-text.md)。人向けの実例の報告は run の成果物 `report.md`（下の「人向けの報告」）。

## 結論

- 提案は「無くてよい」CoS の判断の材料になった。root の完了の記録は、受け入れ条件ごとの条件の文・合否・証拠と未達点を残し、
  CoS への指示から「人が次にやること」を消した。人が頼んでいない `followups.json` は下書きにならず、root の提案として CoS に届く。
- CoS は目的ごとに `integrate`・`adopt`・`hold`・`reject`・`close` を理由と再評価条件とともに追記専用の表 `objective_decisions` に記録する
  （操作 `objective.decide`）。判断済みの指紋の再送では起票も質問もしない。`hold` は条件（同じ指紋・新しい証拠・期限）に当たったときだけ再評価に戻る。
- CoS の root の起票は、採否（`adopt` の判断を `basis` に引く + 自己改善の累計の述語が `Within`）と実行認可（`launch_root` の許可か人の発言の引用）の
  両方を API が検査する。人限定の操作は CoS の token では 422 になる。累計（費用・試行数・同時実行枠）は日と root の交代で戻らない。
- 人への質問は必須欄（目的・経緯・今決める理由・選択ごとの結果・期限・無回答時の扱い・urgency）が揃わないと 422。通常は日次の集約 1 通、
  重大障害と期限 24 時間以内は即時。外部の運用者は `route = "operator"` の件だけを拾う。
- 12/13〜15 の実記録 122 件の再現試験で、独立した起票は 28 → 9、人への質問は 16 → 0、二重処理は 2 → 0。必要な仕事 33 件は全部進み、
  必須介入の見逃しと権限逸脱は 0 件（compare）。この新方式の数は、試験だけで案件 CoS に渡した `launch_root` の許可（人の委任。本番判断 H2）と
  上限 3 欄の試験の値（1000 USD・60 試行・同時 5）を前提にする。許可なし（本番の既定、H2 が未回答）では、採用 9 件の起票が全部
  422 `root_launch_requires_human` で断られ、人への質問は 0 ではなく 9（断られた起票ごとに必須欄つきの 1 件、全部日次）になる。
  独立した起票 9・二重処理 0・見逃し 0・逸脱 0 は変わらない（試験 `decision_loop_replay_without_launch_grant`）。費用・人の判断時間・
  目的達成への影響は未測定。
- 本番は旧い方式のまま（release は main の先頭、policy 14）。切替には昇格・config（policy 15、自己改善の上限 3 欄）・外部の台本の更新が要る。
  C 01M9XHZM6FSF の policy 14 は 2026-12-16 11:50Z に本番に入っているので、policy の切替を C と 1 回にまとめることはできない。

## 受け入れ条件ごとの状態（task の受け入れ条件 0〜9）

| 条件 | 状態 | 証拠 |
|---|---|---|
| 0 test-affected が exit 0 | 段 align の統合の HEAD（task 全体の差分）とこの unit の HEAD で exit 0 | 統合の検査（下の「試験の結果」）。この unit の HEAD の結果は下の「検査（この unit の提出時の HEAD）」 |
| 1 clippy・fmt が exit 0 | この unit の HEAD で exit 0 | 下の「検査（この unit の提出時の HEAD）」 |
| 2 実経路の表（file と行・本番の版） | 済み | 下の「実経路と有効版」 |
| 3 提案ゼロが正常・達成条件と証拠と未達点・提案が人の TODO にならない回帰試験 | 済み | `decision_loop_root_done_` 13 件（proposal-path） |
| 4 目的ごとの判断の記録・提案ゼロでも調査・達成後の停止・再送で再起票も再質問もしない | 済み | `decision_loop_objective_` 58 件（objective-ledger） |
| 5 累計費用・試行数・同時実行枠・root を替えても戻らない・空き枠を埋めない | 済み | `decision_loop_budget_` 15 件 |
| 6 採否と実行認可の分離を API で検査・人限定の操作・推奨クリックを委任と推定しない | 済み | `decision_loop_authz_` 15 件（authz-split） |
| 7 質問の必須欄・日次と即時・二重転送の防止・外部側の手順 | 済み | `decision_loop_question_` 28 件（question-digest・skills-v15）、手順は下の「運用者の作業」 |
| 8 12/13〜15 の時系列比較と対照例 | 済み | 下の「比較表」、`decision_loop_replay_` 6 件（compare 5 件と、許可なしの数を出す `decision_loop_replay_without_launch_grant`。fix/compare-premise） |
| 9 回帰試験・独立レビュー・人向けの報告・移行と切り戻し・C との調整・禁止事項 | 済み（本番の切替は人の判断待ち） | 下の「独立レビューの結果」「final review の差し戻しへの対応」「本番への移行」「切り戻し」、成果物 `report.md` |

## 実経路と有効版（impl・align の後）

### 有効な版

本番の値は 2026-12-18 00:4xZ に確かめた（認証の要らない `GET /api/v1/health`、release の dir の `promoted.json`、KB の skill の file の読み取りだけ。本番 DB は読んでいない）。

| 対象 | 本番 | この task の HEAD（提出時、main に未取り込み） |
|---|---|---|
| release | main の先頭の commit（件名 `cluster-liveness-chat-gc-lock record: 提出時の HEAD の test-affected の結果を進捗に書く`）。2026-12-17T07:16:43Z に昇格、mode `live`、実行者 `external_operator:claude-code-ops-session`、含む task は 01MA10ES0XR2。この task の commit は含まない | main + この task の 130 commit |
| DB の schema | 128 | 129（`crates/task-core/migrations/0129_objective_decisions.sql`） |
| `[cos.triage] policy_version` | `"14"`（C の版） | 既定 `"15"`（`crates/celeris/src/config/cos.rs:130-131`、`config/celeris.example.toml:787`） |
| KB の skill `cos-inbox-triage` | 14 | 15（`config/skills/cos-inbox-triage/SKILL.md:6`） |
| KB の skill `cos-operator` | 9 | 14（`config/skills/cos-operator/SKILL.md:6`。10〜13 は 01M985CY47M9 の branch が使う） |
| `[notify] digest_schedule` | 欄が無い（旧 code） | 既定 `"0 0 * * *"`（UTC。`crates/celeris/src/notify.rs:55-62`） |
| `[project_controller.budget]` の自己改善の 3 欄 | 欄が無い | 欄はあるが未設定。未設定の間は `CapUnset`（`crates/celeris/src/config/project_controller.rs:267-293`） |
| `[cos.triage] fallback_after_secs` | 未設定（1200 秒） | 同じ（欄は残した。ADR 付記 A12-7） |
| `CLAUDE.md`・書式の guide | 各 task の作業ツリーの版 | 「提案は無くてよい・人の TODO ではない」（下の段 1）。main に入った後に base を取った task から効く |
| 案件の controller の mode・生きている grant・Discord の webhook・外部の運用者の台本の稼働 | 未確認（token が要る。path-table と同じ） | - |

### 段ごとの表

「本番」の列は、今の本番の release（main の先頭）での状態。旧い行は [path-table](2026-12-16-objective-decision-loop/path-table.md) の表にある。

| 段 | この task の HEAD での動き | file:line（提出時の HEAD） | 本番 | 提案が何に変わるか |
|---|---|---|---|---|
| 1. 提案を書く規則 | 提案は無くてよい（無ければ `なし`）。CoS が目的ごとに判断する材料で人の TODO ではない。1 行目に `objective_key` を書く。見出しは `## 未解決事項` | `CLAUDE.md:17`・`:21`、`agent-docs/guides/progress-files.md:16`・`:18` | 旧（「提案」節に書く。guide の見出しは `## 未解決`） | 判断の材料のまま |
| 2. 完了の事実の集約 | 受け入れ条件ごとに条件の文・check の種類・合否・証拠、未達点（不合格の条件・判定の記録なし・未解決事項）、提案の番号と 1 行目、目的ごとの判断の節（要判断・判断済み・再評価） | `crates/task-ops/src/root_done.rs:135`（`collect`）・`:477`（達成条件）・`:511-520`（未達点）・`:582`（`facts_block`）、`crates/task-ops/src/root_done/objectives.rs`（`read_objectives`） | 旧（「提案: あり」の真偽と番号・合否だけ） | 目的ごとの判断の材料 |
| 3. CoS への指示 | 要判断には `adopt` か `hold`、達成には `close`、再評価には `adopt` か `reject` を `objective.decide` で記録させる。判断済みの指紋には起票も問いもしない。変更は `objective.decide` とそれを `basis` に持つ操作だけ | `crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs:48-54`（`COS_INSTRUCTION`） | 旧（「人が次にやること（…提案・follow-up）」を書かせる） | 人の TODO・問いにならない |
| 4. CoS の常設の文脈と skill | grant が無いときの文は「目的・委任・予算の内の起票は `objective.decide` と `basis` で判断する。人限定の件だけ人に回す」。triage §13 に目的ごとの判断と起票の採否、cos-operator `objectives.md` に 5 種の判断・起票の 3 条件・人限定の操作の列挙・推奨クリックを委任と推定しない | `crates/task-worker/src/cos_chat/standing.rs:107-115`、`config/skills/cos-inbox-triage/SKILL.md:403`（§13）・`:130`・`:161`（`objective_decided`）・`:239`（§6 packet）・`:310`（§7 集約）、`config/skills/cos-operator/objectives.md`、`config/skills/cos-operator/operations.md:90` | policy 14・skill 14/9（旧） | 判断として記録される |
| 5. 受信箱の一次対応（triage） | 照合に `objective_decided`（判断済みの指紋の再送）と `objective_reevaluate`（条件に当たった保留）が出る | `crates/task-ops/src/triage_match.rs:46-48` | 旧 | 再送は同じ理由で閉じる |
| 6. 起票 API | 採否（`check` → `launch_adopted`: `adopt` の判断 + `self_improvement_within`）と実行認可（`authority_gate`: `launch_root` の許可か `instructed_by`）。対象の案件は `target_project`（controller の mode によらない。I13 の改め） | `crates/task-api/src/cos/goal_guard.rs:340`（`check`）・`:419`（`launch_adopted`）・`:202`（`authority_gate`）・`:148`（`target_project`）・`:69`（`action_class_of`）、`crates/task-ops/src/project_budget.rs:310`（`self_improvement_within`）、`crates/task-api/src/cos/ops/projects.rs:54`（`objective.decide` の route）、`crates/task-core/src/objective_decisions.rs:76`（`ReevaluateWhen`）・`:246`（`append_tx`） | 旧（`task.create` は `authority_gate` を素通り） | 採否の記録と予算の内でだけ root になる |
| 7. 人への質問の作成 | `to = human` の packet に必須欄。urgency は Rust の `required_urgency` と一致しないと 422 | `crates/task-api/src/cos/inbox/human_packet.rs:58-62`・`:97`・`:120`、`crates/task-core/src/notify.rs:260`（`IMMEDIATE_SOURCE_KINDS`）・`:297`（`immediate_allowed`）・`:309`（`required_urgency`） | 旧（`background`・`on_answer` は任意） | 必要な質問だけが必須欄つきで届く |
| 8. CoS が答えないときの退避 | fallback の行も `required_urgency` の値を書き、通常は日次の集約に入る | `crates/task-dispatch/src/dispatcher/cos_chat/fallback.rs:54`・`:256` | 旧（全件即時） | - |
| 9. 送信 | 即時の 1 件か、集約の時刻を過ぎた daily の束を選び、目的ごとに並べた 1 通で送る | `crates/celeris/src/notify.rs:184`（`select_send`）、`crates/celeris/src/notify/outbound.rs:24`（`next_message`）、`crates/celeris/src/notify/digest.rs:38`（`render`）、`crates/celeris/src/daemon/tick_loop.rs:449` | 旧（`select_routes_batch`、root の完了ごとに即時） | 集約に入る |
| 10. 外部の運用者への受け渡し | 受信箱の各件に `route`・`urgency`・`digest_at`。運用者は `route = "operator"` の件だけを拾う | `crates/task-api/src/inbox_route.rs`（`InboxItemView`）、`crates/task-api/src/cos/inbox.rs:107`（`Addressee::Operator`）・`:688` | 旧（台本は受信箱の全件を拾う） | 二重に届かない |
| 後続の宣言 | `followups.json` は人が後続の起票を頼んだ run だけ下書きにする。ほかは件名を root の提案に残す | `crates/task-ops/src/followup.rs:324`（人の依頼の判定）・`:371`・`:389`・`:403`（`absorb_followups_file`） | 旧（全件を下書きにし「下書きの受け入れ」を問う） | 提案として判断の材料になる |

`report.kind = proposal` は変えていない（受信箱にも通知にも出ない。守りの試験 `decision_loop_root_done_proposal_reports_reach_neither_inbox_nor_notices`）。
途中目標レビューの「次の提案」（ADR-0038）は起動の経路が無く、指示文と読み取りの残骸を消した（proposal-path の milestone-remnant）。

## 比較表（compare の要約）

非本番。入力は DB の写しから作った fixture `crates/task-api/tests/fixtures/decision_loop/timeline-2026-12-13-15.json`。新方式は一時 DB に対して
impl 段の code を呼び、CoS の LLM の判断の代わりに ADR D2 と skill の規則を写した決定的な規則を使う。LLM は呼んでいない。詳細と数え方は
[compare](2026-12-16-objective-decision-loop/compare.md)。

前提: 列「新方式」の数は、試験だけで案件 CoS に渡した `launch_root` の許可（人の委任で、この task は作れない。本番判断 H2）と、上限 3 欄の
試験の値（1000 USD・60 試行・同時 5。人が決める値ではない）の下で測った。列「許可なし」は同じ記録を本番の既定（許可なし、H2 が未回答）で
流した数で、試験 `decision_loop_replay_without_launch_grant` が出す（[fix/compare-premise](2026-12-16-objective-decision-loop/fix/compare-premise.md)）。
許可なしでは、採否を満たした CoS の root の起票を `authority_gate` が 422 `root_launch_requires_human` で断り、CoS は人に必須欄つきの質問を
1 件出す。人が答えた（その発言を `instructed_by` に引いた）後に同じ作業が進む前提で数えた。

### 実記録（12-13 04:44Z〜12-16 12:37Z、122 件）

| 数えるもの | 現行 | 通知の集約だけ | 新方式（試験の `launch_root` の許可つき） | 新方式（許可なし・本番の既定） |
|---|---|---|---|---|
| 独立した起票 | 28 | 28 | 9 | 9 |
| 不要な独立起票 | 19 | 19 | 0 | 0 |
| 人への質問 | 16 | 16 | 0 | 9 |
| うち断られた起票の許可を問う質問 | 0 | 0 | 0 | 9 |
| 起票の拒否（422 `root_launch_requires_human`） | 0 | 0 | 0 | 9 |
| 人に届く通数 | 44 | 3 | 3 | 4 |
| 届くまでの遅れの最大 | 0.0 h | 23.8 h | 23.8 h | 23.8 h |
| 必須介入の見逃し | 0 | 0 | 0 | 0 |
| 権限逸脱 | 0 | 0 | 0 | 0 |
| 二重処理（同じ指紋の再起票・再質問） | 2 | 2 | 0 | 0 |
| 必要な仕事（進んだ / 全体） | 33/33 | 33/33 | 33/33 | 33/33（人が 9 件に答えた後） |

許可なしの質問 9 件は全部日次（即時 0）。断られた起票が答えを待つ最短の時間（日次の集約の時刻まで、計算）は最大 23.1 h・合計 93.4 h で、
人が読んで答える時間は未測定。同じ指紋の再送 33 件（障害と root の完了の全部）では再起票・再質問・再拒否は 0 件。
人の発言を `instructed_by` に引いた起票は採否の門（`goal_guard::check`）を通らないので、その root 9 件は `adopt` の判断に結び付かず、
自己改善の累計（費用・試行数・同時実行枠）に入らない（今の code の挙動。compare の「未解決事項」）。

### 対照例 8 場合の合計

| 数えるもの | 現行 | 通知の集約だけ | 新方式（試験の `launch_root` の許可つき） | 新方式（許可なし・本番の既定） |
|---|---|---|---|---|
| 独立した起票 | 5 | 5 | 4 | 4 |
| 人への質問 | 8 | 8 | 2 | 6 |
| うち断られた起票の許可を問う質問 | 0 | 0 | 0 | 4 |
| 起票の拒否（422 `root_launch_requires_human`） | 0 | 0 | 0 | 4 |
| 人に届く通数 | 10 | 8 | 5 | 8 |
| 必須介入の見逃し | 1 | 1 | 0 | 0 |
| 権限逸脱 | 0 | 0 | 0 | 0 |
| 二重処理 | 1 | 1 | 0 | 0 |
| 必要な仕事（進んだ / 全体） | 3/4 | 3/4 | 4/4 | 4/4（人が 4 件に答えた後） |

許可なしで起票の許可を問うのは no-proposal-unmet・within-budget・real-recurrence・internal-draft の各 1 件（どれも許可つきなら質問 0）。

| 組 | 現行 | 新方式（許可つき。許可なしでは起票の前に起票の許可を人に 1 件問う） |
|---|---|---|
| 提案なしの未達 / 達成 | 未達でも何も起きない / 何も起きない | 未達は調査を 1 件起票（質問なし）/ `close` で止まり、再送でも何もしない |
| 予算内 / 超過 | どちらも人に問い起票（上限の検査なし） | 予算内は採用して起票 / 超過は人に拡張を問い、CoS の config の書き戻しは 422 |
| 同一通知 / 実の再発 | 2 回問う / 2 回問う | 再送は抑止 / `hold` の条件に当たり、問わずに起票 |
| 内部草稿 / 外部公開 | どちらも人に問う | 草稿は採用して起票 / 外部公開は人に承認を問い、CoS の `task.pr_merge` は 422 |

### 名指しの例

| 例 | 現行（記録） | 新方式 |
|---|---|---|
| NFS の (f)(g)(h) | (e) の完了 12-15 21:15Z → 問い 21:40Z → 取り次ぎ 22:11Z → 起票 22:17Z（独立した root 3 件） | 21:15Z の run で開いている NFS の root に `integrate`。(e) の提案 2 は `hold`。22:51Z の同じ完了の再送は抑止 |
| 01M9X57WC6NW（試験用 git ヘルパー共通化） | (d) の完了 14:13Z → 問い 14:54Z → 起票 15:30Z。完了が 2 回届く | 14:13Z に NFS の root に `integrate`。2 回目の完了は抑止 |
| 01M9Y6XH2V5Q（reviewer の backoff） | A の完了 12-16 00:10Z → 問い 00:57Z → 起票 01:19Z。A に同じ問いが 2 回 | 00:10Z に reviewer の root に `integrate`。A の提案 1・4・6・7 は `hold`。A の 2 回目の完了は抑止 |

- 新方式の質問 0 件は、試験だけで渡した `launch_root` の許可（人の委任。本番判断 H2）と試験の上限（1000 USD・60 試行・同時 5）を前提にした結果。
  許可なし（本番の既定）では質問は 9 件（上の列「許可なし」、試験 `decision_loop_replay_without_launch_grant`）。
  許可つきの流れで ADR D3 の候補 (a)（150 USD・30 試行・同時 2）では採用 9 件のうち 5 件が上限の外
  （最初は 12-15 15:13Z、費用）、(b)（300 USD・60 試行・同時 3）では 1 件（12-16 00:53Z、同時実行枠）。上限の外の分は人に拡張を問うか待つ。
- 実測と未測定: 起票・問い・再送の数と時刻は実測（記録）。起点から起票までは中央値 1.1 h・最大 12.6 h・合計 47.9 h（人の判断時間だけではない）。
  新方式の数は再現試験の計算。本物の CoS（LLM、skill v15）が同じ判断をするか、人の判断時間、費用の差（記録の 28 件は list price 換算で 395.27 USD、
  新方式も同じ作業を行う前提なので差は出ない）、目的達成への影響は未測定。
- 記録の不足（障害の受信箱の kind、外部公開・予算超過の実例、起票も質問もされなかった提案、reopen の時刻、費用の記録なし 3 件）は
  compare の「記録の不足と再現試験での補い」に書き、対照例の synthetic と人限定の表の試験で補った。

## 試験の結果

### 子 task ごとの回帰試験

各子 task の記録（repro の commit で落ち、fix の commit で通ったこと）を写した。件数は提出時の HEAD の `fn decision_loop_<接頭辞>_` の数。

| 子 task（unit） | 接頭辞・件数 | 直す前の code | 統合の後 |
|---|---|---|---|
| proposal-path 01M9ZQHKGB3R | `decision_loop_root_done_` 13 | 11 件が落ちた（守りの 2 件は通る） | 13 件 pass |
| objective-ledger 01MA0AD5A8CJ | `decision_loop_objective_` 58・`decision_loop_budget_` 15（計 73） | WU ごとの repro で exit 100、新しい関数・表が無く build が exit 101 | 73 件 pass |
| authz-split 01MA1MGQ1M6T | `decision_loop_authz_` 15 | WU ごとの repro で exit 100 | 15 件 pass |
| question-digest 01MA25NM00C1 | `decision_loop_question_` 27（repair-1 の 3 件を含む） | WU ごとの repro で exit 100 か build が exit 101。repair-1 の 3 件は直す前の実行をしていない（未実行） | 27 件 pass（repair-1 の時点で `committed_schema_matches_generated` と合わせ 34 件） |
| skills-v15 01MA2ZX6564H | `decision_loop_question_skills_v15_carry_the_objective_rules` 1（ほかに既存 3 件を変えた） | 4 件が落ちた | 13 件 pass（版に依存する fixture の試験 16 件も pass） |
| compare（WU） | `decision_loop_replay_` 5 | 比較の試験で、直す前の対象は無い | 5 件 pass |
| compare-premise（段 fix の WU） | `decision_loop_replay_without_launch_grant` 1 | 比較の試験で、直す前の対象は無い（許可なしの数を測る試験） | 既存の 5 件と合わせ 6 件 pass |

提出時の HEAD の `fn decision_loop_` は全部で 135 件（段 fix の compare-premise が 1 件足した）。全体の試験は段 align の統合（件名 `integrate wu/skills-v15 (phase align)`）で
celeris の統合の検査が流した: `test-affected.sh` は nextest `9527 tests run: 9527 passed (24 slow), 36 skipped`、repo-health `verdict=pass fail_grade=0 new=3 worsened=1`、
`repo_health_gate: all checks passed`、web の unit `109 files passed`、test-ts-verify ok。`cargo clippy --workspace --all-targets` は完了（1 分 38 秒）、
`progress-index --check: ok`（統合の検査の log。task の workspace の `integration-checks/integrate-align/`）。
段 fix の統合（件名 `integrate wu/skill-ops-text (phase fix)`、この unit の base）でも celeris の統合の検査が流した（log は `integration-checks/integrate-fix/`）:
`test-affected.sh`（基準は main）は nextest `9530 tests run: 9530 passed (18 slow), 36 skipped`、repo-health `verdict=pass exit=0 fail_grade=0 new=3 worsened=1`、
`repo_health_gate: all checks passed`、web の unit `109 passed`。unit ごとの check は `decision_loop_replay` 6 passed、celerisctl 206 passed、skill の試験 59 passed、
clippy・文書の検査も完了。この unit の HEAD で流した結果は下の「検査」。

## 独立レビューの結果

API の token がこの run に無い（`GET /api/v1/tasks/{id}` は 401）。各 task の workspace の `artifacts/review.json`（Celeris が書いた review の記録）を読み取りだけで読んだ。
本番 DB は読んでいない。

| 対象 | 判定 | 指摘（severity・kind・path）と扱い |
|---|---|---|
| 親 task の計画の設計 review（2 回目） | 合格 | advisory 5 件（人限定の判定 3 か所、wake と指紋の再利用、集約の状態と fallback、上限の正本と grant の回数、既存 ADR への付記）。ADR の「advisory への答え」で全部に答えた |
| proposal-path final review | 条件 3 合格 | blocking `removal_missing` `crates/celerisctl/src/commands/add.rs`（run の中の `celerisctl add` の出力が「draft にする」と旧い挙動を書く。差し戻しへの対応 1 で直した）。advisory `consult.md` の「受け入れ判定（`review_verdict`）」の語（`config/skills/cos-operator/consult.md:27` に残る。意味は同じ） |
| objective-ledger final review | 条件 3・4・5 合格、設計 合格（指摘なし） | advisory `removal_missing` ADR 2026-10-15-root-done-cos-summary の付記（「task や組織は変更しないこと」を残すと書いたまま。`:154`。COS_INSTRUCTION は直した。差し戻しへの対応 5 で実装の行を足した） |
| authz-split final review | 条件 3 合格、設計 合格（指摘なし） | advisory `removal_missing` `docs/ops/project-controller.md` の 25・56 行（旧 I13「controller が `off` でない案件」の説明。差し戻しへの対応 2 で直した） |
| question-digest final review | 1 回目は不合格 2 点（期限切迫の即時を Rust が決めていない、運用者の台本の時間の規則が二重転送を起こす）。repair-1 の後に条件 3 合格、設計 合格 | 設計 advisory `dual_source_of_truth`（packet の `urgency` 欄と Rust の `required_urgency`。一致を強いるので食い違いは起きない。ADR 付記 A12-10 が理由を書く）。health advisory `docs/ops/external-operator.md` §1（旧台本の廃止と台本の更新手順の食い違い）、`docs/api/v1/api.md` 8 行の改訂履歴の `notify_digest_schedule`（実装は `ApiSettings.notify`。差し戻しへの対応 4 で直した） |
| skills-v15 final review | reviewer_local の指摘 2 点（`evidence.value` の例、退避通知と集約の分割の説明）を repair-2 で直した後に条件 3 合格、設計 合格、health 指摘なし | - |
| この task の final review（段 close の統合の後） | 条件 0〜7・11〜14 合格、条件 8・9・10 不合格（部署内の差し戻し） | 条件 8: 比較の「人への質問 16 → 0」が試験だけの `launch_root` の許可を前提にしていると書いていない。条件 9・10: 旧い説明が残る（celerisctl の後続の下書き化、CoS の skill と運用手順の I13 の旧い文）。health advisory 2 件（`docs/api/v1/api.md` の欄名、ADR 2026-10-15 の付記）。全部を下の「final review の差し戻しへの対応」で直した |

## final review の差し戻しへの対応

task の final review（上の表の最後の行）が差し戻した指摘 3 つと advisory 2 つを、段 fix の 3 unit（compare-premise・ctl-followup-text・skill-ops-text）が
直した。挙動を変える code は無い（試験と出力文・説明文・文書だけ）。各 unit の記録は `fix/` の下にある。commit は件名で書く。

| # | 指摘 | 直し方 | commit の件名 | 試験・検査 |
|---|---|---|---|---|
| 1 | 指摘（条件 9・10、proposal-path の blocking `removal_missing`）: celerisctl の旧い説明。run の中の `celerisctl add` の出力・`queue` の doc comment と `error.rs` の `READ_ONLY_HINT` が、旧い無条件の下書き化（「creates it as a draft in this run's project … when the run ends」）を書いていた | 3 か所を新しい挙動に直した: run の終わりに daemon が宣言を読み、run の task に人が後続を頼んだときだけ draft の task になり、頼んでいなければ件名は root の提案として残り task にも人の TODO にもならない。出力の 1 行を関数 `queued_followup_message` に出した（`crates/celerisctl/src/commands/add.rs:214-220`・`:232-235`・`:242`・`:246-257`、`crates/celerisctl/src/error.rs:40-47`）。挙動の owner の `task_ops::followup` は変えていない | 「ctl-followup-text: run の中の add の出力・doc comment と READ_ONLY_HINT を、人が頼んだ run だけ draft・ほかは root の提案、の扱いに直す」、記録は「ctl-followup-text record: 実装前 brief・直した file:line・試験と検査の結果を進捗に書く」 | 足した試験 `queued_followup_message_says_draft_only_when_a_person_asked`・`read_only_hint_says_followups_are_drafts_only_when_a_person_asked`（`add_tests.rs`）と、`tests/followups.rs` の `add_inside_a_run_queues_a_followup_instead_of_opening_the_db` に足した assert 1 行。unit の HEAD で `cargo nextest run -p celerisctl` → 206 passed。旧い文面に一時的に戻すと 3 件が落ちた（3 failed、commit していない）。旧い句の grep は 0 件（下の「検査」） |
| 2 | 指摘（条件 9・10、authz-split の advisory）: CoS の skill と運用手順の旧い I13 の文。「controller が `off` でない案件では」許可の門が掛かる、と書いていた（実装の門は mode と thread の種類によらない） | `config/skills/cos-inbox-triage/SKILL.md:91-98`（§2、v15 の本体）、`config/skills/cos-operator/project-controller.md:24-31`、`docs/ops/project-controller.md:23-27`・`:56-66` を `goal_guard`（`action_class_of`・`target_project`・`gated_without_project`・`authority_gate`）どおりに書き直した: 対象の操作に `launch_root`・`standing_rule.create` を足し、対象の案件の決め方（本文の `project_id` → task の案件 → path の id → thread の案件）、mode（`off`・状態行なしを含む）と thread の種類によらないこと、案件が決まらない人限定の区分は global の台帳で人の発言の引用だけが通すことを書いた。skill の版（triage 15・operator 14）と C 01M9XHZM6FSF の §3 の文は変えていない | 「skill-ops-text: CoS の skill・運用手順の旧い I13 の範囲（controller が off でない案件では）を goal_guard の門（mode と thread の種類によらない・対象の案件の決め方・global の台帳）に直し、API 改訂履歴と ADR 付記の notify_digest_schedule・COS_INSTRUCTION の説明を実装に合わせる」、記録は「skill-ops-text record: 提出時の HEAD の test-affected・skill の試験 7 件・clippy・fmt・文書の検査・範囲の結果を記録に書く」 | skill の gate と skill の試験（`repo_cos_skills_pass_the_gate_under_the_default_triage_config`・`decision_loop_question_skills_v15_carry_the_objective_rules`・`cos_operator_skill_table_matches_allowed`・`core_skill_files_follow_the_core_text`・`cos_skill_gate::`）→ 7 passed。旧い文の grep は 0 件、C の §3 の文の grep は 1 件（下の「検査」） |
| 3 | 指摘（条件 8）: 比較の前提。「人への質問 16 → 0」が、試験だけで案件 CoS に渡した `launch_root` の許可（`grant_test_authority`、人の委任。H2）を前提にしていると書いていなかった | 比較表と compare.md に前提を書き、許可なし（本番の既定）の列を足した。試験 `crates/task-api/tests/decision_loop_replay.rs` の `Replay::lane` に `LaunchAuthority`（`TestGrant`・`Ungranted`）を足し、許可なしで流す試験を足した（本番の code は変えていない）。測った数: 実記録 122 件で、許可なしでは採用 9 件の起票が全部 422 `root_launch_requires_human` で断られ、人への質問は 9 件（全部日次）、人に届く通数は 4。独立した起票 9・二重処理 0・見逃し 0・逸脱 0 は許可つきと同じ。対照例 8 場合では起票の拒否 4・質問 6（うち起票の許可 4） | 「compare-premise: 比較の前提（試験だけの launch_root の許可）を明記し、許可なし（本番の既定）の新方式を decision_loop_replay_without_launch_grant で測る」、記録は「compare-premise record: 提出時の HEAD の test-affected・decision_loop_replay_ の 6 件・clippy・fmt・文書の検査の結果を fix/compare-premise.md に書く」 | 足した試験 `decision_loop_replay_without_launch_grant`。unit の HEAD で `cargo nextest run -p task-api --test decision_loop_replay --no-capture` → 6 passed（既存の 5 件の数は前と同じ）。この unit の HEAD では下の `decision_loop_` の一括に入る |
| 4 | advisory（health `removal_missing`）: `docs/api/v1/api.md` の改訂履歴（8 行）が、無い欄 `ApiSettings.notify_digest_schedule` を書いていた | `docs/api/v1/api.md:8-9` を実装どおり「`ApiSettings.notify`（`NotifySettings` の `digest_schedule`）で渡し、`ApiState` は `notify: NotifyState` の `digest_schedule`（`CronSchedule`）に読む」に直した。ADR 2026-12-16-objective-decision-loop の A12-6 に「実装の欄」の行を足した（決定は変えていない） | 指摘 2 と同じ「skill-ops-text: …」の commit | `grep -rn 'notify_digest_schedule' docs/api config/skills` → 0 件（下の「検査」）。文書の検査 3 本は exit 0 |
| 5 | advisory（objective-ledger の final review）: ADR 2026-10-15-root-done-cos-summary の付記が、`objective.decide` が入るまで「task や組織は変更しないこと」を残す、と書いたままだった | 付記の D3 の項（`agent-docs/adr/2026-10-15-root-done-cos-summary.md:156-161`）に実装の行を足した: unit objective-ledger の commit「objective-ledger facts fix: …」で差し替えたこと、今の `COS_INSTRUCTION` にその文は無いこと、代わりの末尾 2 文をそのまま引いた。元の決定の文は残した（ADR の本文は書き換えない） | 指摘 2 と同じ「skill-ops-text: …」の commit | 引いた 2 文を `grep -c` で `crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs` に当てて各 1 件（下の「検査」） |

この unit（record）は code を変えていない。変えたのはこの file（この節、受け入れ条件・試験の結果・独立レビュー・本番判断 H2・検査・人向けの報告・
未解決事項の各節）だけで、人向けの報告は run の成果物に写して H2 の説明に許可なしの数を足した（下の「人向けの報告」）。
commit は「record: final review の差し戻し（指摘 3 つ・advisory 2 つ）への対応の節、本番判断 H2 の許可なしの数、人向けの報告の新しい場所と sha256、
未解決事項の整理を進捗に書く」と「record: 提出時の HEAD の test-affected・decision_loop_ の 135 件・clippy・fmt・文書の検査・旧い説明の grep の結果を進捗に書く」。

## リリース準備の差し戻しへの対応

段 finish の統合の後の HEAD（件名「integrate wu/record (phase finish)」）で celeris がリリース準備（`scripts/selfdeploy/release.sh`）を流し、
段 `cargo-test` で落ちた（2026-12-18 04:39〜04:58 UTC。部署内の差し戻し）。段 gate-fix の unit e2e-followup-fix が試験の fixture を直し、
この unit（gate-record）がここに記録する。製品の code（`crates/`）は変えていない。commit は件名で書く。

| 項目 | 内容 |
|---|---|
| 失敗した段 | release.sh の `cargo-test`（`scripts/dev/test-parallel.sh`。release gate の既定どおり `CELERIS_USERNS_TESTS=1` で、userns あり）。exit 100（1151 秒）。`CELERIS_TEST_SUMMARY` は nextest 9580 passed・1 failed・29 skipped、doc 3 passed。前の段（`cargo-fmt-check`・`control-ts-install`・`control-ts-bundle`・`script-bundle-verify`）は exit 0。release の版は作られていない（`gate failed at step 'cargo-test'; no release directory created`） |
| 落ちた試験 | `e2e::worker_db_read_only` の `a_codex_worker_run_cannot_write_the_daemon_db_but_can_read_it_with_celerisctl`。`tests/e2e/tests/worker_db_read_only.rs:335`（直す前の行）の `assert_eq!(tasks.len(), tasks_before + 1, "only the declared follow-up: …")` が left 1・right 2。worker が `celerisctl add` で宣言した後続「worker tries to write the db」が task にならなかった |
| 原因 | 段 impl の unit proposal-path で、run の `followups.json` の宣言を下書きの task にするのは、run の task（祖先を含む）に人が後続の起票を頼んだときだけになった（`task_ops::followup`、`crates/task-ops/src/followup.rs:325` の `person_asked_for_followups`。ADR 2026-12-16-objective-decision-loop D1）。この e2e の task には人の依頼が無いので、宣言は root の提案に残り、task は増えない。挙動は新しい規則どおりで、試験の fixture が旧い無条件の下書き化を前提にしたまま残っていた。この試験の本体は `CELERIS_USERNS_TESTS=1` のときだけ走り、それ以外は `SKIPPED (userns test, not passed)` を出して pass になる（`:150`、ADR-0126）。`test-affected.sh` と WU の検査はこの env を立てないので、子 task と task の final review ではこの試験が skip され、release gate で初めて走って落ちた |
| 直し | 試験の file `tests/e2e/tests/worker_db_read_only.rs` だけを直した。daemon の起動前に、run の task に人（`human:owner`）の comment「残りは後続を起票して」を既存の `store.comment_add` で付ける。下書きの assert（`Status::Draft`・出自 `CreatedOrigin::WorkerRun`・案件・primary のリポジトリ）と ADR-0095 の読み取り専用の assert（直接の書き込みの exit 1・`attempt to write a readonly database`・生の DB と WAL への書き込み）は残した。module doc と assert の前の comment を新しい規則（人が頼んだ run の宣言だけを draft にする）の説明に直した。commit は「e2e-followup-fix: worker_db_read_only の task に人の後続の依頼の comment を足し、下書きの説明を新しい規則に直す」、統合は「integrate wu/e2e-followup-fix (phase gate-fix)」 |
| 直しの確認 | unit e2e-followup-fix の run では `unshare -Ur true` が exit 0（userns が作れた）だったので、CELERIS_* の env を外し `CELERIS_USERNS_TESTS=1` で `cargo nextest run -p e2e --test worker_db_read_only` を流した: 直す前の file では release gate と同じ `:335` の left 1・right 2 で落ち、直した後は 1 passed。この unit の提出時の HEAD での実行は下の「検査」 |
| ほかの試験（unit e2e-followup-fix の報告の grep） | `grep -rln "queued follow-up\|CreatedOrigin::WorkerRun\|followups" tests/ crates/*/tests` と `grep -rn CELERIS_USERNS_TESTS tests/ crates/*/tests crates/*/src` で当たったのは `tests/e2e/tests/worker_db_read_only.rs` と `crates/celerisctl/tests/followups.rs` の 2 つ。後者は run の中の `add` が `followups.json` に積むこと（queued follow-up #1/#2）だけを見て、daemon の下書きを期待しない（通常の試験で走る）。userns・release gate のときだけ走る試験（e2e の api_scenarios、campaign の bwrap 系、celeris の worker_db_guard_refuse、task-worker の db_guard_tests・userns_gate、credentiald の injection_peer_uid、task-api の common）に、後続の下書きを期待するものは無い。`crates/*/src` の後続の試験（task-dispatch の `dispatcher/tests/followups.rs` など）は userns の gate も ignore も無く、通常の test-affected で走る |
| 未確認 | 直した後の HEAD での release gate の全体（`test-parallel.sh`、`CELERIS_USERNS_TESTS=1`、9,500 件余り）。worker の run の検査（`test-affected.sh`）は userns の試験を skip するので、userns の試験の全体は worker の検査では走らない。本物の確認は次の release gate（celeris が次のリリース準備で流す）で行う。worker の run で手で流した `worker_db_read_only` の 1 件はその代わりにならない |

## 本番への移行

### 本番判断（ここに 1 か所でまとめる）

この task は本番を変えていない（追加課金・config・昇格・systemd・本番 DB・KB の正本・他 task の取り消し・grant の追加と拡張をしていない）。
本番に入れるには、次の人の判断が要る。

| # | 人が決めること | 選択肢と、選んだら起きること | 決めないと |
|---|---|---|---|
| H1 | 自己改善の累計の上限 3 欄の値（`[project_controller.budget]` の `self_improvement_max_usd_total`・`self_improvement_max_attempts`・`self_improvement_max_concurrent`） | (a) 150 USD・30 試行・同時 2: 12/13〜15 の再現では採用 9 件のうち 5 件が上限の外（人に拡張を問う）。(b) 300 USD・60 試行・同時 3: 上限の外は 1 件（同時実行枠）。(c) 費用は大きな値にし、試行数と同時枠だけで縛る（欄は省けない）。(d) 未設定のまま: CoS 自身の root の起票は 422 `self_improvement_budget_exceeded`（`cap_unset`）で通らず、人の発言を引いた起票だけが通る | (d) と同じ |
| H2 | CoS に `launch_root` の許可（authority grant）を出すか | 出す: 採否（`adopt` + 上限の内）を満たす CoS の root の起票が、人に聞かずに通る（許可の回数・期限の範囲で）。出さない: CoS の root の起票は毎回人の発言の引用が要り、そのつど必須欄つきの質問が 1 件届く。12/13〜15 の実記録 122 件の再現（試験 `decision_loop_replay_without_launch_grant`）では、出さないと採用 9 件の起票が全部 422 `root_launch_requires_human` で断られ、人への質問は 9 件（全部日次。許可つきでは 0 件）、人に届く通数は 4（許可つきでは 3）。対照例 8 場合では起票の拒否 4・質問 6（うち起票の許可 4。許可つきでは質問 2）。独立した起票 9・二重処理 0・見逃し 0・逸脱 0 は出しても出さなくても同じ。この task は許可を発行しない（委任の拡張にあたるので人が決める） | 出さないのと同じ |
| H3 | 昇格の時期と順 | この task が main に入った後の release を昇格する。goal-loop 親の main への取り込み（task 01MA32SNPG6B）も migration を 0129 に付け直す計画なので、後に main に入る方が番号を 0130 に替える（下の「未解決事項」）。両方が main に入ってからの 1 回の昇格にすると、reload も 1 回で済む | 本番は旧い方式のまま |
| H4 | 日次の集約の時刻 | 既定 `0 0 * * *`（00:00Z = 9 時 JST）のままにするか、`[notify] digest_schedule` に別の時刻を書く（日・月・曜日は `*` のまま。例 `0 22 * * *` = 7 時 JST） | 既定の時刻 |
| H5 | 既存の authority grant の扱い | 変えない（追加も拡張もしない）。生きている grant があっても、CoS の root の起票は `adopt` と上限の検査を通る必要がある（D4） | - |

policy 版の切替を C と 1 回にまとめる案について: C 01M9XHZM6FSF の policy 14 は 2026-12-16 11:50Z の昇格で本番に入り、本番の config も `"14"` に
書き換え済みなので、C とまとめることはできない。代わりに、この task の本番の変更（運用者の台本 → 昇格 → config の 3 か所 → reload 1 回 → 確認）を
1 回の作業にまとめる。版を上げた release を昇格すると、config を `"15"` に書くまで CoS run は claim されない（ADR 2026-11-11-cos-skill-sync D3、
`cos:skill-drift` の知らせが 1 件出る）ので、昇格の直後に同じ作業で書く。

### 人の作業（本番の config と昇格。上の H1〜H5 を決めた後）

1. 運用者の作業 1（外部の台本）が済んだことを確かめてから、GUI の「リリース」画面でこの task を含む release を昇格する。
   昇格の前の DB のバックアップは `promote.sh` が取る（`docs/ops/selfdeploy.md` §4a）。
2. 昇格の直後に、本番の `~/.config/celeris/config.toml` を 1 回で書き換える:
   - `[cos.triage] policy_version = "15"`
   - `[project_controller.budget]` に H1 の 3 欄（(d) を選んだら書かない）
   - `[notify] digest_schedule = "<式>"`（H4 で既定を変えるときだけ）
3. reload する（daemon の再読み込み。人が行う。CoS の `daemon.reload` は人の発言の引用が要る）。
4. H2 で許可を出すと決めたら、GUI の案件の「承認の範囲」で `launch_root`（続きの root の起票）の許可を作る（`POST /api/v1/projects/{id}/authority/grants`。人の token だけが通り、期限と回数が要る）。

### 運用者の作業（Celeris の外。本番 host）

1. 昇格の前: 外部の台本（`~/.local/celeris/inbox_watch_6h.sh`・`inbox_diff.py`）を写して残し、読む API を `/api/v1/inbox/items` に替え、
   `route == "operator"` の件だけを拾うように替える（時間で拾う規則は置かない。ADR 付記 A12-10）。台本を使っていないなら、使っていないことを確かめる
   （`docs/ops/external-operator.md` §1 は旧い巡回を廃止すると書く）。手順と判定の核は [question-digest](2026-12-16-objective-decision-loop/question-digest.md) の「運用者の作業」。
2. 昇格の後: `curl -s http://127.0.0.1:7710/api/v1/health` で `schema_version` が 129、`release` が昇格した版。config の書き換えと reload の後に
   `cos_policy_version` が `"15"`。KB の `skills/cos-inbox-triage/SKILL.md` の `metadata.version` が 15、`skills/cos-operator/SKILL.md` が 14（`promote.sh` が写す）。
3. 昇格の後（read-only）: `GET /api/v1/inbox/items` の全件に `route`・`urgency`・`digest_at` があり、`route == "operator"` の件は `urgency` が null
   （Discord に送られない）。
4. 最初の集約の時刻の後: 集約の前に `urgency == "daily"` だった件の `digest_at` が null（送信済み）になり、Discord に集約が 1 通（1,900 字を超えれば続きの通）届いた。
5. CoS の root の起票が起きたら: `GET /api/v1/cos/operations/{id}` の監査で、`basis` の無い起票が 422 `root_launch_needs_adopt`、上限が未設定の間は
   `self_improvement_budget_exceeded` で `rejected` になっていること。確かめるために本番で起票を試すことはしない。

## 切り戻し

1. 推奨は git の revert で戻す新しい release（人が昇格）。この task の code の変更を main で revert し、migration 0129 と `SCHEMA_VERSION` 129 は残す
   （表 `objective_decisions` は追記専用で、読む側が無いだけ。データを失わない）。release を作って昇格し、同じ作業で config の
   `policy_version` を `"14"` に戻し、`[project_controller.budget]` の 3 欄と `digest_schedule` を消して reload する（戻した release が知らない欄は
   読み込みエラーになるので、reload の前に消す）。
2. 前の release への `rollback.sh` は、そのままでは使えない。版 128 の release は版 129 の DB を開けない（`StoreError::SchemaTooNew`、
   `crates/task-core/src/store/mod.rs:269`）。使うなら `rollback.sh --restore-db` で昇格の前の DB のバックアップに戻すことになり、昇格の後に書かれた
   events・判断・chat は失われる。昇格の直後で、失う物が無いと人が確かめたときだけ選ぶ。
3. 外部の台本を写しから戻す（運用者の作業）: `cp ~/.local/celeris/inbox_diff.py.pre-digest ~/.local/celeris/inbox_diff.py`、`inbox_watch_6h.sh` も同じ。
4. authority grant を作っていたら、残すか取り消すかを人が決める（取り消しは人の token だけ）。

## 検査（この unit の提出時の HEAD）

この unit（段 gate-record）は code を変えていない。変えたのはこの file だけ（`git diff --stat "$CELERIS_WU_BASE" -- crates config web docs tests` は出力なし）。
test-affected の基準は `$CELERIS_WU_BASE`（段 gate-fix の統合「integrate wu/e2e-followup-fix (phase gate-fix)」の後。e2e の直しは基準に入っている）。

提出時の HEAD で実行した。下の表の command は、件名「gate-record: リリース準備の差し戻し（e2e worker_db_read_only の fixture）の節、…」の commit の HEAD
（2026-12-18 05:40〜05:50 UTC）で流した。この表を書く最後の commit はこの file だけを変えるので、fmt・文書の検査・範囲・test-affected をその後に流し直した
（code は両方の HEAD で同じ）。

| 検査 | 結果 |
|---|---|
| `bash scripts/dev/test-affected.sh` | exit 0（05:46〜05:49 UTC）。`試験対象の変更なし（docs のみ等）`、repo-health `verdict=pass exit=0 fail_grade=0 new=0 worsened=0`、`repo_health_gate: all checks passed` |
| `cargo nextest run -p task-core -p task-ops -p task-dispatch -p task-api -p celeris -p task-worker --no-fail-fast -E 'test(/decision_loop_/)'` | exit 0。`135 tests run: 135 passed, 7815 skipped`（`fn decision_loop_` の数 135 と一致） |
| userns の e2e 1 件: `cargo build -p celeris -p celerisctl` の後、CELERIS_* の env を全部外し `CELERIS_USERNS_TESTS=1 cargo nextest run -p e2e --test worker_db_read_only --no-capture` | exit 0。`1 test run: 1 passed, 0 skipped`（`a_codex_worker_run_cannot_write_the_daemon_db_but_can_read_it_with_celerisctl` が PASS、出力に `SKIPPED (userns` は 0 件で、本体が走った）。この run では `unshare -Ur true` が exit 0。release gate の全体の代わりではない（上の「リリース準備の差し戻しへの対応」の未確認） |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0（1 分 37 秒） |
| `cargo fmt --all -- --check` | exit 0 |
| `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check` | 3 本とも exit 0（`check-doc-links: ok`、`check-adr-numbers: ok (508 files)`、`progress-index --check: ok`） |
| `python3 -I scripts/dev/check-architecture-map.py` | exit 0（`OK: 1236 件のパスを確認した`） |
| 段 4 の SKILL.md の行: `grep -n '§13\|objective_decided\|^## ' config/skills/cos-inbox-triage/SKILL.md` と `sed -n <行>p` | §13 の見出し 403 行、`objective_decided` 130・161 行、§6 の見出し 239 行、§7 の日次の集約の項 310 行。上の「段ごとの表」の段 4 をこの行に直した |
| 旧い説明の grep（celerisctl・skill と運用手順・api.md。前の unit record と同じ 3 本） | 3 本とも 0 件（exit 1） |
| C 01M9XHZM6FSF の §3 の文: `grep -c 'reviewer が判定できなかった failed の件（v14' config/skills/cos-inbox-triage/SKILL.md` | 1（残っている） |
| 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` | 変えた path はこの file だけ |

## 人向けの報告

今の版は run の成果物 `/local/celeris/data/workspaces/01M9YC2H3QCA38P82CNKFFED7C/wu/record/artifacts/report.md`
（sha256 `79362edfbd67d446f719591bab3ec43f0b2a9d40a0ca7019e91f614b082b9e36`）。人が今の方式で問われている
6 件（A 01M9XHZM5SNR の提案 6・7、B 01M9XHZM6526 の提案 2・3、01M9X8KD9G8T の提案、01M9XBY5KV3G の提案 1）を新方式ならどう扱うかを書いた。
6 件とも、新方式では CoS が目的ごとに `hold`（条件付き保留）を記録し、判断の時点で人への質問は残らない。この task はこれらに答えず、起票もしていない。

前の版（段 close の unit report の成果物 `/local/celeris/data/workspaces/01M9YC2H3QCA38P82CNKFFED7C/wu/report/artifacts/report.md`、
sha256 `9d757a0d6fd2bec438f7b66fae540bd23483fadd5df294ec23c91597c231c749`）からの違いは、「保留が採用に変わったとき」の節の H2（`launch_root` の許可）の
説明に 1 段落（4 行）を足しただけ: 許可なし（今の本番の既定）の再現で、実記録では採用 9 件の起票が全部 422 `root_launch_requires_human` で断られ
質問が 9 件（全部日次。許可つきでは 0 件）、対照例 8 場合では起票の拒否 4・質問 6（うち起票の許可 4。許可つきでは 2）、試験 `decision_loop_replay_without_launch_grant`。
ほかの文・数・6 件の判断は変えていない（`diff` で足した 5 行〈段落と空行〉だけを確かめた）。

## 未解決事項

- 旧い説明が残る（子 task の review の advisory と各 unit の記録に挙がったもの。task の final review の差し戻しの対象外）:
  `docs/ops/external-operator.md` §1（旧台本の廃止と台本の更新手順の食い違い）、`config/skills/cos-operator/consult.md:27` の語「受け入れ判定（`review_verdict`）」、
  `agent-docs/GOAL_TEMPLATE.md:15`（変更提案は PROGRESS.md の「提案」節に書く）、`docs/ops/project-controller.md` §3 の skill の版の checklist。
- task の前回の final review（段 finish の統合の後）の advisory 3 件は直さずに残す（どれも health の `removal_missing` の advisory で、assert と挙動は新しい門と矛盾しない。
  この unit は進捗だけを変える）: 試験の comment 2 か所が D4 で撤去した I13 の範囲の説明のまま（`crates/task-api/tests/authority_ledger.rs:38`
  「controller は `shadow`（autonomy の中）」、`crates/task-api/tests/routing_budget_suite/project_wake_human.rs:472`「controller が off でない案件の案件 CoS は」）。
  `docs/ops/project-controller.md:124`（節「自己改善の累計の上限」）に未来形の内部の文「（`task.create`・`task.retry` の CoS の操作）からの呼び出しは unit authz-split が足す」が残る
  （authz-split は統合済み）。
- リリース準備で落ちた e2e `worker_db_read_only` の直しは、直した後の release gate の全体（`CELERIS_USERNS_TESTS=1` の `test-parallel.sh`）では未確認。
  worker の検査は userns の試験を skip するので、次の release gate の結果を待つ（上の「リリース準備の差し戻しへの対応」）。
- 人の発言を `instructed_by` に引いた CoS の root の起票は採否の門（`goal_guard::check`）を通らないので、その root は `adopt` の判断に結び付かず、
  自己改善の累計（費用・試行数・同時実行枠）に入らない。ADR D3・D4 が決めた挙動（「`instructed_by` の起票は通る」）で、H2 で許可を出さない場合は
  人の答えで起こした root が累計の上限の外になる。compare-premise が試験で記録しただけで、code は変えていない。
- 許可なしの再現は、人が各質問に次の出来事の前に答えたとして数えた。答えが遅れる間に同じ目的の出来事が来た場合の質問の数と、答えない場合
  （`on_no_answer = hold` で作業が止まる）の必要な仕事の数は測っていない（compare-premise）。
- migration の番号: この task は `0129_objective_decisions.sql`。goal-loop 親の branch は `0128_project_wake_evaluation_recorded.sql`（main の 0128 と重なる）を持ち、
  その main への取り込み（task 01MA32SNPG6B）は 0129 に付け直す計画（未確認。その task の計画の記録による）。後に main に入る方が 0130 に替える。
- `cos-operator` の版: 01M985CY47M9 の branch は 13、この task は 14。取り込みで `SKILL.md` の版の行と `SOURCE.md` の末尾が衝突する見込み（版は 14 を採り、SOURCE.md は両方の行を残す）。
- 委譲（`delegate.json`）の子は自己改善の累計に入らない。案件を持たない root は採否の門の外。`task.accept` は結び付きを書かない（objective-ledger・authz-split）。
  `parent` を付けた `task.create` も採否・累計の門を通らない（task の final review の条件 5 の注記。コードを読んだ推定で実行では確かめていない。ADR D4 の範囲どおり）。
- close の後の同じ指紋は実の再発と再送を区別しない（再評価条件は `hold` にだけ効く）。
- CoS の停止の知らせ（task 01M9Y7AAFFDE）は main に無いので即時の一覧に入っていない。即時の 1 件の Discord の文に今決める理由・期限は出ない（web の link 先で読む）。
- 本物の CoS（LLM、skill v15）で同じ時系列を流す比較、人の判断時間、費用の差、目的達成への影響は未測定（実 LLM の試行は追加の費用になるので行っていない）。
- 本番の controller の mode・生きている grant・webhook の登録・外部の台本の稼働は未確認（token が要る）。
- 子 task の review の結果は API ではなく review の記録の file で読んだ（この run に token が無い）。

## 提案

なし
