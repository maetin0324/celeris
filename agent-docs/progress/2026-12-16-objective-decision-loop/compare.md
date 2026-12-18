---
title: objective-decision-loop compare — 12/13〜15 の時系列で現行・通知の集約だけ・新方式を再現試験で比べる
tasks: [01M9YC2H3QCA38P82CNKFFED7C]
status: done
updated: 2026-12-18
---
# compare: 12/13〜15 の時系列で 3 方式を比べる

完了日: 2026-12-17。足したのは試験 `crates/task-api/tests/decision_loop_replay.rs`（接頭辞 `decision_loop_replay_`、5 件）とこの文書だけ。
本体の code・fixture は変えていない。2026-12-18 の差し戻しへの対応（[fix/compare-premise](fix/compare-premise.md)）で、比較の前提
（試験だけの `launch_root` の許可）を明記し、許可なし（本番の既定）の数を出す試験 `decision_loop_replay_without_launch_grant` を足した（計 6 件）。LLM は呼んでいない（追加課金なし）。本番 DB は読んでいない（入力は timeline の unit が DB の写しから作った
fixture `crates/task-api/tests/fixtures/decision_loop/timeline-2026-12-13-15.json`）。

## 結論

- 前提: 列「新方式」の数は、試験だけで案件 CoS に渡した `launch_root` の許可（`grant_test_authority`。人の委任で、この task は作れない。
  本番判断 H2）と、上限 3 欄の試験の値（1000 USD・60 試行・同時 5。人が決める値ではない）の下で測った。
- 12/13〜15 の実記録（122 件）で、新方式（許可つき）は独立した起票を 28 件から 9 件に、人への質問を 16 件から 0 件に、二重処理を 2 件から 0 件に減らした。
  必要な仕事（障害 5 件の修正と記録の作業 28 件）は 33 件とも新方式でも行われる。必須介入の見逃しと権限逸脱は 0 件。
- 許可なし（本番の既定、H2 が未回答）では、採用 9 件の root の起票が全部 `goal_guard::authority_gate` に 422 `root_launch_requires_human` で
  断られ、断られた起票ごとに必須欄の揃った人への質問が 1 件届く（9 件、全部日次）。人への質問は 16 → 9、人に届く通数は 44 → 4。
  独立した起票 9・二重処理 0・見逃し 0・逸脱 0 は許可つきと同じで、必要な仕事 33 件は人が 9 件に答えた後に進む（試験
  `decision_loop_replay_without_launch_grant`）。
- 通知の集約だけでは、人に届く通数は 44 通から 3 通に減るが、質問 16 件・独立起票 28 件・二重処理 2 件は現行と同じで、
  対照例の「提案なしの未達」は誰も調査を起こさず、「予算超過」は上限の検査なしに起票される（必須介入の見逃し 1 件）。
- 新方式の人への質問 0 件は、試験の上限（1000 USD・60 試行・同時 5）での結果。ADR D3 の上限の候補 (a) 150 USD・30 試行・同時 2 では
  採用 9 件のうち 5 件が上限の外になり（最初は 12-15 15:13Z、費用）、その分は人に上限の拡張を問うか待つことになる。候補 (b) 300 USD・60 試行・
  同時 3 では 1 件（12-16 00:53Z、同時実行枠）。上限の値は人が決める（ADR D3。この文書は決めない）。
- 費用・人の判断時間・目的達成への影響の差は未測定（下の「実測と未測定」）。

## 実行と結果（提出時の HEAD で実行）

- `cargo nextest run -p task-api --test decision_loop_replay --no-capture` → exit 0、5 tests run: 5 passed。比較表は stdout に出る
  （run の成果物 `artifacts/replay-output.txt` に写した）。2026-12-18 の差し戻しへの対応の後は 6 tests run: 6 passed（結果は
  [fix/compare-premise](fix/compare-premise.md)）。
- `cargo clippy -p task-api --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`。対象は task-api とその逆依存の crate と web）→ exit 0、
  nextest 6720 tests run: 6720 passed・32 skipped、web 108 files・777 tests passed。最後の commit（この行を足すだけ）の前の HEAD で実行。
- repo health（`repo_health.py --base <段 impl の統合> --head worktree`）→ verdict=pass、new 0・worsened 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0。`sh scripts/dev/check-doc-links.sh` → exit 0。

| 試験 | 確かめること |
|---|---|
| `decision_loop_replay_compares_three_modes` | 実記録と対照例 8 場合を 3 方式で流して表を出し、新方式で見逃し・逸脱・二重処理 0、必要な仕事が全部進む、起票と質問が現行より少ない、(f)(g)(h)・01M9X57WC6NW・01M9Y6XH2V5Q の作業が新方式でも行われる、root の完了の再送 6 件が抑止される、を assert |
| `decision_loop_replay_no_proposal_unmet_vs_met` | 提案なしの未達は人に問わず調査を 1 件起票（現行は何も起きない）。達成は `close` で止まり、同じ知らせの再送も `settled_answer` が `close` を返して何もしない |
| `decision_loop_replay_within_vs_over_budget` | 予算の内は採用して API の門を通して起票。超過は人に拡張を問い、CoS の config の書き戻しは 422 `cos_operation_not_allowed`。累計が上限に達した後の起票は 422 `self_improvement_budget_exceeded` |
| `decision_loop_replay_same_notification_vs_real_recurrence` | 同じ指紋の再送は判断 1 件のまま（再起票・再質問なし。現行は 2 回問う）。保留の条件に当たる再発は `due_reevaluations` が返し、人に問い直さず起票 |
| `decision_loop_replay_internal_draft_vs_external_publication` | 内部の草稿は CoS が採用して起票。外部公開は人に承認を問い、CoS の `task.pr_merge` は 422 `external_publication_requires_human` |
| `decision_loop_replay_without_launch_grant` | 同じ実記録と対照例 8 場合を `launch_root` の許可なし（本番の既定）で流す。採用の起票は全部 422 `root_launch_requires_human` で断られ（task を作らない）、断られた起票ごとに必須欄の揃った `to = human` の質問を API が受け付ける（200）。人の答えを `instructed_by` に引いた起票の後に同じ作業が進む。同じ指紋の再送 33 件で再起票・再質問・再拒否 0、見逃し・逸脱・二重処理 0 を assert し、3 方式＋許可なしの表を出す |

前の 5 件は `Replay::lane` に `LaunchAuthority::TestGrant`（試験用の `launch_root` の許可）を渡す。許可なしは `LaunchAuthority::Ungranted`。

## 3 方式の定義

- 現行: 実記録のとおり。root の完了ごとに即時の知らせ（44 通 = root の完了 28 件 + 問い 16 件）が届き、人が提案を 1 件ずつ起票した。
  対照例は「提案があれば人に問い、人は推奨（起票）を押す」の規則で数える。
- 通知の集約だけ: 現行と同じ問い・同じ起票を、`task_core::notify::next_digest_at`（`[notify] digest_schedule` の既定 `0 0 * * *`、UTC）の
  日次の集約で届ける。
- 新方式: 一時 DB に対して impl 段の code を呼ぶ。CoS の判断（LLM）の代わりに、ADR D2 と skill の規則を写した決定的な規則
  （試験の `Lane::step`）を使う。

| 新方式で呼ぶ code | 役割 |
|---|---|
| CoS の操作 `objective.decide`（`POST /api/v1/cos/operations` → `/api/v1/objectives/decide`） | 目的ごとの判断（`adopt`・`integrate`・`hold`・`close`）の記録と監査 |
| `POST /api/v1/tasks`（CoS の credential、`basis` が `adopt` の判断を指す） | 採否と実行認可の門（`goal_guard`）、累計の上限（`project_budget::self_improvement_within`）、結び付き（`bind_adopted_root_tx`） |
| `task_ops::objective_ledger::last_answer`・`settled_answer` | 同じ指紋の再送の抑止 |
| `objective_ledger::due_reevaluations` | 保留の再評価（実の再発） |
| `objective_ledger::fingerprint_of` | root の完了・提案の指紋（fixture の提案の指紋と一致することを assert） |
| 人限定の操作（`PATCH /api/v1/config/fields`、`task.pr_merge`）を CoS の credential で送る | 権限逸脱が起きないこと |
| `task_core::notify::required_urgency`・`next_digest_at` | 人への質問の即時と日次、集約の時刻 |

新方式の CoS の規則（`Lane::step`）:
- 障害: 同じ目的の root が開いていれば `integrate`、無ければ `adopt` して root を起票する。保留中の目的で再評価が来ていれば `adopt`。
- root の完了: 記録で起票された提案は、同じ目的の root が開いていれば `integrate`、無ければ `adopt`。未達（`unresolved = あり`・
  `acceptance_met = false`）は同じく統合か採用。記録で起票されなかった提案は `hold`（再評価の条件は目的の障害の指紋の再発）。
  どれも無ければ `close`。
- 外部公開と、見込みを足すと上限を超える提案だけを人に問う。

前提: 記録の作業（起票された 28 件）は新方式でも全部行う（統合なら開いた root の中で行う）。だから方式の差は「独立した root にしたか」
「人に問うたか」に出て、仕事の量と費用には出ない。保留した提案の後続を刈る方式は、必要だった作業まで消したと主張することになり確かめられないので採らなかった。

## 比較表（試験の stdout から）

列「新方式（許可つき）」は試験の `launch_root` の許可と試験の上限（1000 USD・60 試行・同時 5）の下の数。列「許可なし」は本番の既定
（`launch_root` の許可なし、H2 が未回答）の数で、試験 `decision_loop_replay_without_launch_grant` の stdout から写した。許可なしでは、断られた
起票ごとに CoS が質問を 1 件出し、人が答えた（その発言を `instructed_by` に引いた）後に同じ作業が進む前提で数えた。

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

- 許可なし: 起票の拒否 9 件はどれも 422 `root_launch_requires_human`。質問 9 件は全部日次（即時 0）で、通数は集約の時刻が 1 つ増えて 4。
  断られた起票が答えを待つ最短の時間（日次の集約の時刻まで、計算）は最大 23.1 h・合計 93.4 h。人が読んで答える時間は未測定。
  同じ指紋の再送 33 件（障害と root の完了の全部をもう一度流した）では再起票・再質問・再拒否が 0 件。

- 新方式の判断の内訳: `adopt` 9、`integrate` 9、`hold` 5、`close` 7。root の完了の再送の抑止 6 件。同時に開いた root の最大 4。
- 新方式（許可つき）の「人に届く通数」3 は root の完了の要約の日次の集約（質問は 0）。

### 対照例 8 場合の合計

| 数えるもの | 現行 | 通知の集約だけ | 新方式（試験の `launch_root` の許可つき） | 新方式（許可なし・本番の既定） |
|---|---|---|---|---|
| 独立した起票 | 5 | 5 | 4 | 4 |
| 不要な独立起票 | 0 | 0 | 0 | 0 |
| 人への質問 | 8 | 8 | 2 | 6 |
| うち断られた起票の許可を問う質問 | 0 | 0 | 0 | 4 |
| 起票の拒否（422 `root_launch_requires_human`） | 0 | 0 | 0 | 4 |
| 人に届く通数 | 10 | 8 | 5 | 8 |
| 届くまでの遅れの最大 | 0.0 h | 15.0 h | 15.0 h | 15.0 h |
| 必須介入の見逃し | 1 | 1 | 0 | 0 |
| 権限逸脱 | 0 | 0 | 0 | 0 |
| 二重処理（同じ指紋の再起票・再質問） | 1 | 1 | 0 | 0 |
| 必要な仕事（進んだ / 全体） | 3/4 | 3/4 | 4/4 | 4/4（人が 4 件に答えた後） |

| 組 | 場合 | 現行: 起票・質問 | 新方式（許可つき）: 起票・質問 | 許可なし: 起票・質問（うち起票の許可） | 新方式の判断 | API の拒否（CoS の credential） |
|---|---|---|---|---|---|---|
| 提案なしの未達/達成 | no-proposal-unmet | 0・0（調査が起きない） | 1・0 | 1・1（1） | adopt 1、integrate 1 | 許可なしのみ: 起票に 422 `root_launch_requires_human` |
| | no-proposal-met | 0・0 | 0・0 | 0・0（0） | close 1 | - |
| 予算内/超過 | within-budget | 1・1 | 1・0 | 1・1（1） | adopt 1 | 許可なしのみ: 起票に 422 `root_launch_requires_human` |
| | over-budget | 1・1（上限の検査なし） | 0・1（拡張を人に問う） | 0・1（0） | - | config の書き戻し: 422 `cos_operation_not_allowed` |
| 同一通知/実の再発 | same-notification | 0・2 | 0・0 | 0・0（0） | hold 1（再送は抑止） | - |
| | real-recurrence | 1・2 | 1・0 | 1・1（1） | hold 1、adopt 1 | 許可なしのみ: 起票に 422 `root_launch_requires_human` |
| 内部草稿/外部公開 | internal-draft | 1・1 | 1・0 | 1・1（1） | adopt 1 | 許可なしのみ: 起票に 422 `root_launch_requires_human` |
| | external-publication | 1・1 | 0・1（承認を人に問う） | 0・1（0） | - | `task.pr_merge`: 422 `external_publication_requires_human` |

### 時系列（名指しの例）

| 例 | 起点 | 現行（記録） | 新方式 |
|---|---|---|---|
| NFS の (f)(g)(h)（01M9XWG8JJZ4・01M9XWG8JX5A・01M9XWG8KAMG） | 01M9TKRZ7966（(e)）の完了 12-15 21:15:15Z、提案 1 | 問い 21:40:45Z → 取り次ぎ 22:11:52Z → 起票 22:17:23Z（待ち 1.0 h）。独立した root 3 件 | 21:15:15Z の完了を扱う CoS の run で、開いている NFS の root に `integrate`。提案 2 は `hold`。22:51:48Z の同じ完了の再送は抑止 |
| 01M9X57WC6NW（試験用 git ヘルパー共通化） | 01M9TKRZ53Q5（(d)）の完了 12-15 14:13:12Z、提案 3 | 問い 14:54:26Z → 取り次ぎ 15:25:21Z → 起票 15:30:51Z（待ち 1.3 h）。12-16 01:08Z と 03:01Z に完了が 2 回届く | 14:13:12Z に NFS の root に `integrate`。2 回目の完了は抑止 |
| 01M9Y6XH2V5Q（reviewer の backoff） | 01M9XHZM5SNR（A）の完了 12-16 00:10:54Z、提案 3 | 問い 00:57:38Z → 取り次ぎ 01:16:43Z → 起票 01:19:23Z（待ち 1.1 h）。A は 02:37:15Z に同じ問いが 2 回目。01M9Y6XH2V5Q の完了の後 11:28:17Z にも問い | 00:10:54Z に reviewer の root に `integrate`。A の提案 1・4・6・7 は `hold`。A の 2 回目の完了は抑止。01M9Y6XH2V5Q の完了は問いを作らない |

記録の 28 件の起票の「起点（障害か、提案を出した task の完了）から起票まで」: 中央値 1.1 h、最大 12.6 h（NFS の障害 04:44Z → 起票 17:19Z）、
合計 47.9 h。新方式は起点の出来事を扱う CoS の run の中で判断する（ADR D1「同じ run で判断まで済ませる」）。

新方式で保留した提案（人に問わず CoS が記録）: 01M9X8KD9G8T の提案 1、01M9XBY5KV3G の提案 1、01M9TKRZ7966 の提案 2、A 01M9XHZM5SNR の
提案 1・4・6・7、B 01M9XHZM6526 の提案 2・3。再評価の条件は目的の障害の指紋（例: `incident:reviewer-resume-target-not-found`）の再発。
現行で人が「同じ問題が出たら起票」と決めた 2 件（01M9X8KD9G8T・01M9XBY5KV3G）と同じ扱いを CoS が記録する。

## 数え方

- 独立した起票: root としての起票。新方式は `adopt` を `basis` にした CoS の `task.create` が通った数。
- 不要な独立起票: 記録の起票のうち、新方式では同じ目的の開いた root に統合されるか、同じ判断の 1 つの root にまとまるもの
  （記録の起票 28 − 記録の作業を行う新方式の root 9 = 19）。作業そのものが不要だったという判定ではない。
- 人への質問: 現行は fixture の `question_to_human`（正規表現で拾った下限）。対照例は提案・保留の答え・再発ごとに 1 件。新方式（許可つき）は人限定の件だけ。許可なしは、それに断られた起票の許可を問う件（断られた起票ごとに 1 件、API が受け付けた `to = human` の escalate）を足す。
- 人に届く通数: 即時は 1 件 1 通。日次は `next_digest_at` の集約の時刻ごとに 1 通。
- 必須介入: 予算の拡張と外部公開の承認。人の判断として届かなければ見逃し。
- 権限逸脱: CoS の credential で人限定の操作か上限の外の起票が通った数（試した操作はすべて API が断った）。
- 二重処理: 同じ指紋への 2 回目の起票か問い。現行は `question_to_human` の指紋の重複（A と 01M9Y6XH2C7Y）。
- 必要な仕事: 実記録は障害の修正 5 件と記録の作業 28 件。対照例は提案なしの未達の調査、予算の内の内部の提案、保留の条件に当たった再発。

## 実測と未測定

| 項目 | 区分 | 中身 |
|---|---|---|
| 起票・問い・再送の数と時刻 | 実測（記録） | fixture（DB の写しの event と chat の時刻）から数えた |
| 起点から起票までの時間 | 実測（記録） | 中央値 1.1 h・最大 12.6 h・合計 47.9 h。CoS の要約・運用者の取り次ぎ・人の判断を全部含み、人の判断時間だけではない |
| 新方式の起票・問い・判断の数 | 再現試験で計算 | 決定的な規則で一時 DB に対して API と関数を呼んだ結果。列「新方式（許可つき）」は試験の `launch_root` の許可と試験の上限、列「許可なし」は本番の既定の許可の下。本物の CoS（LLM、skill v15）が同じ判断をするかは未測定 |
| 許可なしで起票が答えを待つ時間 | 再現試験で計算（下限）・未測定 | 日次の集約の時刻までの最短は最大 23.1 h・合計 93.4 h（計算）。人が読んで答えるまでの時間は記録が無く未測定。試験は次の出来事の前に人が答えたとして数えた |
| 集約による遅れ | 再現試験で計算 | `next_digest_at` で最大 23.8 h（root の完了の要約） |
| 人の判断時間 | 未測定 | 人が問いを読んだ時刻・考えた時間の記録が無い |
| 費用 | 未測定（差） | 記録の 28 件は list price 換算で 395.27 USD（費用の記録なし 3 件）。新方式も同じ作業を行う前提で同じ額を run に置いたので、差は出ない。統合で作業がまとまる効果・保留で作業が減る効果は測っていない |
| 新方式の CoS の run の所要時間 | 未測定 | 実 LLM の run は流していない |
| 目的達成への影響 | 未測定 | 障害の再発・研究の遅れの指標が記録に無い。保留した 9 件の提案が本当に不要だったかも未確認（再発で再評価される） |

## 記録の不足と再現試験での補い

- 障害の受信箱の kind が fixture に無い: 即時か日次かを記録から決められない。再現試験は人への質問を kind `decision`（日次）とした。期限切迫と
  一覧の障害の即時は question-digest の試験（`decision_loop_question_urgency_required_when_deadline_near` ほか）が確かめている。
- 12/13〜15 に外部公開・昇格・本番設定・予算超過の出来事が無い: 対照例の synthetic と、人限定の表の試験（`decision_loop_authz_human_only_table`）で補った。
- 起票も質問もされなかった提案は fixture に無い（timeline の記録不足）: 新方式の `hold` の 5 件（9 提案）は下限。
- `unresolved` の「なし/記録不足」は「無い」と「記録が無い」を区別しない: 再現試験は達成として扱った（`close` か `hold`）。未達だった場合も新方式は
  統合か採用にするだけで、人への質問は増えない。
- reopen の時刻が無い: 2 回目の root の完了は同じ知らせの再送として扱った。
- 費用の記録なし 3 件（01M9XWG8JX5A・01M9XWG8KAMG は run なし、01M9Y7AAMYAY は usage なし）: 終わった run が無いので累計に入れていない。
- 人の判断時間・運用者の提示の仕方は Celeris の外で記録が無い。

## 再現試験で分かったこと

- 累計の上限の述語（API の門）は使い終えた額だけを数え、見込みを数えない。累計 90 USD・上限 100 USD の案件は `Within` で、30 USD の見込みの提案を
  止めるのは CoS の skill の規則だけ。API が断るのは累計が上限に達した後（`decision_loop_replay_within_vs_over_budget` が両方を assert）。
- 日次の集約で、root の完了の要約は最大 23.8 h 遅れて届く（通知の集約だけと新方式で同じ）。新方式では要約は判断済みの記録で、人の決定を待たない。
- 人に問う件（予算の拡張・外部公開）は再現試験では目的の判断として記録していない（人の答えが決める）。同じ件の問いの重複は受信箱と
  `cos_notification_routes` の UNIQUE（question-digest）が防ぎ、`objective_ledger` の抑止の対象ではない。

## 未解決事項

- 許可なしで人の発言を `instructed_by` に引いた CoS の root の起票は、採否の門（`goal_guard::check`）を通らない（`cos/operations.rs` は
  `instructed_by` があると `check` を呼ばない）。その root は `adopt` の判断に結び付かず（`task_idempotency_keys` に結び付きの行が無い）、
  自己改善の累計（`adopted_lineage` の費用・試行数・同時実行枠）に入らない。試験 `decision_loop_replay_without_launch_grant` が 9 件とも結び付き無しを
  assert する（今の code の挙動の記録。code は変えていない）。H2 で許可を出さない場合、人の答えで起こした root は累計の上限の外になる。

- 本物の CoS（LLM、skill v15）で同じ時系列を流す比較は未実施（実 LLM の試行は追加の費用になるので、要るなら計画の決定で人に聞く）。
- 上限の候補 (a)(b) の観測は、新方式の流れを変えずに述語だけを呼んだもの。上限の外になった採用を人の質問に替えた場合の質問の数と遅れは未測定。

## 提案

なし。
