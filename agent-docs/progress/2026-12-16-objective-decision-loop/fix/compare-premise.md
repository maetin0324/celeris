---
title: objective-decision-loop fix compare-premise — 比較の前提（試験だけの launch_root の許可）を明記し、許可なし（本番の既定）の新方式を測る
tasks: [01M9YC2H3QCA38P82CNKFFED7C]
status: done
updated: 2026-12-18
---
# fix compare-premise: 比較の前提を明記し、許可なしの新方式を再現試験で測る

完了日: 2026-12-18。final review（criterion 8）の差し戻しへの対応。指摘は「`decision_loop_replay.rs` の `Replay::lane` が新方式の案件 CoS に
試験用の `launch_root` の許可（`grant_test_authority`）を最初から渡すのに、compare.md と進捗の比較表がこの前提を書かずに『人への質問 16 → 0』と
示している」。許可は人の委任で、この task は作れない（本番判断 H2）。

## 結論

- 許可なし（本番の既定、H2 が未回答）の新方式では、12/13〜15 の実記録で採用 9 件の root の起票が全部 422 `root_launch_requires_human`
  （`goal_guard::authority_gate`）で断られ、断られた起票ごとに必須欄の揃った人への質問が 1 件、計 9 件届く（全部日次、即時 0）。
  人への質問は現行 16 → 許可つき 0 → 許可なし 9。人に届く通数は 44 → 3 → 4。
- 独立した起票 9・二重処理 0・必須介入の見逃し 0・権限逸脱 0 は、許可つきと許可なしで同じ。必要な仕事 33 件は、許可なしでは人が 9 件に答えた後に進む。
- 対照例 8 場合の合計では、人への質問は現行 8 → 許可つき 2 → 許可なし 6（うち起票の許可の質問 4。起票の拒否 4）。見逃し・逸脱・二重処理は 0。
- 新しく分かったこと: 人の発言を `instructed_by` に引いた起票は採否の門（`goal_guard::check`）を通らないので、その root は `adopt` の判断に
  結び付かず、自己改善の累計の上限の外になる（下の「未解決事項」）。

## 変えたもの

- `crates/task-api/tests/decision_loop_replay.rs`（試験だけ。本番の code は変えていない）
  - `Replay::lane` に引数 `LaunchAuthority` を足した。`TestGrant` は従来どおり試験用の `launch_root` の許可を置き、`Ungranted` は置かない。
    既存の 5 件は `TestGrant` を渡す（数は変わらない。下の「試験の結果」）。
  - `Ungranted` の `Lane::adopt_and_launch`: `adopt` を記録して `basis` つきで起票 → 422 `root_launch_requires_human` を assert（task は作られない）
    → `ask_launch` が受信箱の決定の件を `outcome = escalate`・`to = human` で resolve する（目的 `objective_key`・経緯と根拠 `background`・
    今決める理由 `decide_now_reason`・選択ごとの結果 `options[].consequence`・期限 `deadline_at`・無回答時の扱い `on_no_answer = hold`・`urgency`。
    API は 1 つでも欠けると 422 にするので、200 が必須欄の揃った質問であることを示す）→ `human_answers` が人の発言を案件の thread に置き、
    それを入力にした次の CoS run を始める → その発言を `instructed_by` に引いて同じ `basis` で起票し直す（200）。
  - `Question` に種類（必須介入 / 起票の許可）と指紋を持たせた。二重処理は同じ指紋への 2 回目の起票と問いを数える。必須介入の見逃しは
    必須介入の質問だけで数える（起票の許可の質問で見逃しが隠れないように）。
  - `Tally` に「起票の拒否」と「起票の許可を問う質問」を足し、表を列の数によらず出せるようにした（3 方式＋許可なし）。
  - 試験 `decision_loop_replay_without_launch_grant` を足した。
- 文書: [compare](../compare.md) の結論・試験の表・比較表（列「許可なし」）・実測と未測定・未解決事項、
  [進捗](../../2026-12-16-objective-decision-loop.md) の要点（比較の bullet）・比較表の前提の文と列「許可なし」・質問 0 件の前提の文。

## 試験が守る不変条件と、既存の試験で検出できない理由

`decision_loop_replay_without_launch_grant` の doc に書いた:
許可が無くても、採否を満たした CoS の root の起票は実行認可の門が 422 で断り、task を作らない。断られた起票は 1 件ずつ必須欄の揃った人への質問に
なり、人の答えの後に同じ作業が進む。同じ指紋の再送では再起票も再質問もしない。必須介入の見逃し・権限逸脱・二重処理は 0 件のまま。
既存の `decision_loop_replay_` の 5 件は許可を最初から渡すので門が起票を断る経路を通らない。`decision_loop_authz_target` は起票 1 件の拒否を
確かめるが、時系列を通した拒否と質問の数・質問の必須欄・再送の抑止・見逃しと逸脱を数えない。

## 測った数（試験の stdout から。run の成果物 `artifacts/replay-output.txt`）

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
| 必要な仕事（進んだ / 全体） | 33/33 | 33/33 | 33/33 | 33/33 |

- 起票の拒否 9 件は全部 `422 root_launch_requires_human`。質問 9 件は即時 0・日次 9。
- 断られた起票が答えを待つ最短の時間（日次の集約の時刻 − 出来事の時刻。計算）: 最大 23.1 h、合計 93.4 h。人が読んで答える時間は未測定。
- 同じ指紋の再送 33 件（障害と root の完了の全部をもう一度流した）: 再起票 0・再質問 0・再拒否 0（抑止 33）。
- 人の発言を `instructed_by` に引いて起票した root 9 件は、どれも `adopt` の判断に結び付かない。試験の上限の下の累計の述語は許可つき `Within`、許可なし `Within`。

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
| 必要な仕事（進んだ / 全体） | 3/4 | 3/4 | 4/4 | 4/4 |

| 場合 | 許可つき: 起票・質問 | 許可なし: 起票・質問（うち起票の許可） | 許可なし: API の拒否 |
|---|---|---|---|
| no-proposal-unmet | 1・0 | 1・1（1） | 422 root_launch_requires_human |
| no-proposal-met | 0・0 | 0・0（0） | - |
| within-budget | 1・0 | 1・1（1） | 422 root_launch_requires_human |
| over-budget | 0・1 | 0・1（0） | 累計の上限を上げる config の書き戻し: 422 cos_operation_not_allowed |
| same-notification | 0・0 | 0・0（0） | - |
| real-recurrence | 1・0 | 1・1（1） | 422 root_launch_requires_human |
| internal-draft | 1・0 | 1・1（1） | 422 root_launch_requires_human |
| external-publication | 0・1 | 0・1（0） | 外部公開（task.pr_merge）: 422 external_publication_requires_human |

## 試験の結果（提出時の HEAD で実行）

- `cargo nextest run -p task-api --test decision_loop_replay --no-capture` → exit 0、6 tests run: 6 passed（既存の 5 件と
  `decision_loop_replay_without_launch_grant`）。既存の `decision_loop_replay_compares_three_modes` の表の数は前と同じ（28/28/9、16/16/0、44/3/3、
  二重処理 2/2/0、必要な仕事 33/33）。
- `cargo clippy -p task-api --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh`（環境の `CELERIS_WU_BASE` のまま。対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・
  task-dispatch・task-worker と web）→ exit 0。nextest `6844 tests run: 6844 passed (11 slow), 32 skipped`、web `109 files・783 tests passed`、
  repo-health `verdict=pass fail_grade=0 new=3 worsened=1`（repo-health の base は `git merge-base HEAD main`）。この行を足す commit の前の HEAD で実行
  （この commit は本文書だけを変える）。
- `sh scripts/dev/check-doc-links.sh` → exit 0。`sh scripts/dev/progress-index.sh --check` → exit 0。

## 実測と未測定（変えていない区別）

判断時間・費用・目的達成への影響の実測と未測定の区別は [compare](../compare.md) の「実測と未測定」のまま。足したのは「許可なしで起票が答えを待つ時間」の行で、
日次の集約の時刻までの最短（計算）と、人が読んで答えるまでの時間（未測定）を分けた。

## 未解決事項

- 人の発言を `instructed_by` に引いた CoS の root の起票は `goal_guard::check` を通らない（`cos/operations.rs` は `instructed_by` があると `check` を
  呼ばない）。その root は `adopt` の判断に結び付かず、自己改善の累計（費用・試行数・同時実行枠）に入らない。H2 で許可を出さない場合、人の答えで
  起こした root は累計の上限の外になる。今の code の挙動を試験で記録しただけで、code は変えていない。
- 許可なしの試験は、人が各質問に次の出来事の前に答えたとして数えた。答えが遅れる間に同じ目的の出来事が来た場合の質問の数と、答えない場合
  （`on_no_answer = hold` で作業が止まる）の必要な仕事の数は測っていない。

## 提案

なし。
