---
title: objective-decision-loop timeline — 12/13〜15 の提案→質問→起票の連鎖を記録から時系列の fixture にする
tasks: [01M9YC2H3QCA38P82CNKFFED7C]
status: done
updated: 2026-12-16
---
# timeline: 12/13〜15 の提案→質問→起票の連鎖の時系列

完了日: 2026-12-16。code（crates/ の src・web/）は変えていない。足したのは fixture
`crates/task-api/tests/fixtures/decision_loop/timeline-2026-12-13-15.json` とこの文書だけ。

## 結論
- 2 つの連鎖（NFS の git 停止、reviewer の基盤の失敗）が 12-13 04:44Z と 12-14 23:23Z の障害から始まり、
  12-16 02:49Z（この task の起票）までに、人の決定の取り次ぎ 14 通（うち 12 通が起票）で task が 28 件起票された。
  28 件すべてが、進捗の提案（23 件）か障害（5 件）を人が 1 件ずつ起票すると決めたもの。
- root の完了のたびに CoS の要約が「提案を後続の task にするか」を人に問う（明示の問い 11 件。12-16 13:07Z の写しの時点では 16 件）。
  人の答えは 13 件が「起票」、2 件が「同じ問題が出たら起票」（条件付き保留）、1 件が「この task の結果まで止める」。
- 同じ root の完了の知らせが 2 回届いた task が写しの時点で 6 件ある（reopen の後の再完了）。A には 2 回とも提案の問いが出た（1 回目は提案 1〜4、2 回目は提案 6・7）。
- 費用は定額 plan の list price 換算でしか分からない（実費は未測定）。人の判断時間は測れない（取り次ぎの時刻だけ分かる）。

## 出典と読み方
- 本番 DB は直接読まなかった。読んだのは昇格の前の DB の写し
  `/local/celeris/state/backups/20261216-130728-pre-<release>.sqlite3`（12-16 13:07Z の昇格の前の backup）を、
  python の sqlite3 で `mode=ro&immutable=1` で開いたもの（file 名の全桁は fixture の最上位の `source_db`）。read-only の API は worker の run から token が無く使えなかった（無 token の GET は 401）。
  運用者の token は使っていない。
- 使った表: `tasks`・`events`（seq 0 の created、`cos_operation` の reason、`transitioned` の done）・`runs.usage_json`・
  `root_done_summaries`・`chat_messages`（CoS の thread 01M5JJTVPW15CKFRCA0FAYCHK4「CoS: celeris の自己改善」）。
- 生成の script は run の成果物 `artifacts/timeline-gen.py` に残した（repo には置かない）。同じ写しから同じ fixture が出る。
- 人の発言（運用者の取り次ぎの本文）は写していない。`human_answer` の `summary` は、起票の `cos_operation` の reason・task の背景・
  CoS の返答から書いた要旨で、出典は chat の seq で示す。

## fixture の schema
ファイルは JSON の object で、最上位の欄は次の 4 つ。出来事は `events` の配列に入れ、1 要素が 1 件の出来事。
実記録 122 件、synthetic 11 件（対照例 8 場合）。並びは `at` の昇順（実記録）、その後に synthetic。

| 最上位の欄 | 型 | 意味 |
|---|---|---|
| `schema` | 文字列 | 形の版。今は `decision_loop.timeline/1` |
| `source_db` | 文字列 | 読んだ DB の写しの path と開き方 |
| `period` | `{from, to}` | 実記録の `at` の最小と最大 |
| `events` | 配列 | 出来事（下の表の欄を持つ object） |

`events` の要素の欄:

| 欄 | 型 | 意味 |
|---|---|---|
| `at` | RFC 3339 UTC | 出来事の時刻（DB の event の ts、chat の created_at） |
| `kind` | `proposal` \| `question_to_human` \| `human_answer` \| `task_created` \| `incident` \| `root_done` | 出来事の種類 |
| `task` | task id \| null | 主語の task。取り次ぎ・障害の一部は null。synthetic は `synthetic:<case>` |
| `objective` | 文字列 | 目的の識別（下の表） |
| `fingerprint` | 文字列 | 同一事象の指紋（下の規則） |
| `scope` | `internal` \| `external` | 実記録はすべて internal（外部公開の出来事は 12/13〜15 に無い） |
| `cost_usd` | 数 \| null | `task_created` にだけ入れる。その task の全 run の `usage_json.cost_usd` の合計（写しの時点）。run が無い・値が無ければ null |
| `source` | 文字列 | 出典（表と行の鍵、chat の seq） |
| `synthetic` | bool | 対照例は true、実記録は false |

種類ごとの追加の欄:
- `task_created`: `cost_basis`（費用の根拠）、`status_at_snapshot`（写しの時点の status）。
- `root_done`: `done_seq`、`proposals`（root_done の事実の「提案: あり/なし」）、`unresolved`（「未解決事項」）。
- `human_answer`: `decision`（`file` 起票 / `hold_conditional` 条件付き保留 / `hold_pending` 他の結果を待って止める）、`refs`（決めた対象の指紋）、`summary`（要旨）。
- `proposal`: `number`（提案の番号）。
- synthetic: `case`（場合の名前）、`expect`（新方式で期待する扱い）と場合ごとの値（`acceptance_met`・`cap_usd`・`cumulative_usd_before`・`resend`・`new_evidence`）。

目的の識別:

| objective | 中身 | 起点 |
|---|---|---|
| `obj:nfs-tick-git-stall` | NFS 上の git を tick が同期で待って止まる件（(b)〜(h)、(d) の提案 1〜4、01M9X57WC6NW を含む） | 12-13 04:44Z の昇格の引き渡しの停止 |
| `obj:reviewer-infra-failure` | reviewer の基盤の失敗（A・B・C、01M9Y6XH2V5Q を含む） | 12-14 23:23Z からの reviewer の起動失敗 |
| `obj:review-target-advance` | review の途中で対象が進んだときの指摘の引き継ぎ（01M9X8KD9G8T） | 12-15 15:43Z |
| `obj:generated-artifact-check` | A の gate の失敗（生成物の作り直し漏れ）から起票した 01M9Y7AAMYAY | 12-16 00:53Z |
| `obj:cos-skill-sync` | sync-skills の停止（01M9Y7AAFFDE） | 12-15 23:13Z |

指紋の規則:
- `proposal:<元の task の先頭 12 字>:p<番号>` — 進捗の提案。起票した task の `task_created` も、実現した提案の指紋を持つ
  （分割は `#b`〜`#h`、束ねは `p1+p5`）。同じ指紋の `task_created` が 2 件あれば二重起票。
- `incident:<slug>` — 障害。障害から直接起票した task も同じ指紋を持つ。
- `root_done:<task の先頭 12 字>` — 完了の知らせ。reopen の後の再完了も同じ指紋（同一の知らせの再送として数えられる）。
- `question:<task の先頭 12 字>:proposals` — 提案を起票するかの問い。同じ task への問い直しは同じ指紋。
- `relay:<chat message id の先頭 14 字>` — 人の決定の取り次ぎ。1 通に別の決定が入るときは `:<対象>` を足す。

## 数え方
- 期間: 12/13〜15（JST）を中心に、連鎖が続く範囲として 12-13 04:44Z〜12-16 12:37Z（写しの時点まで）を入れた。
  この task の起票（12-16 02:49:30Z）の前と後を分けて数えられるよう、`at` だけで切れる形にした。
- `question_to_human`: root_done の CoS の要約（root_done の入力に reply_to する最初の assistant の message）が、
  正規表現 `起票するか|決めていただきたい|決めてほしい|決めるのは|後続の task にするか` に当たるものだけ。
  当たらない要約（例: 01M9R6N4KZH4 の 2 回、01M9T1CGCHWK）も「提案: あり」を人に届けており、人はその後に提案を決めている。
  したがってこの数は人に届いた問いの下限。
- `proposal`: 番号が分かるもの（取り次ぎ・起票の理由・CoS の返答に出た番号）だけを 1 件ずつ入れた。時刻は元の task の最初の done。
  起票も質問もされなかった提案（例: 01M9R6N4KZH4 の提案 2）は数に入っていない（下の記録不足）。
- `human_answer`: 起票の `cos_operation` の reason が指す取り次ぎと、保留を決めた取り次ぎ（seq 5605・5608・5717）。
  起票に結び付かない取り次ぎ（seq 5381・5386・5414・5466 など）は入れていない。
- `task_created`: 2 連鎖と、その途中の障害から起票した root。`cost_usd` を合計すると目的ごとの費用になる。

## 集計（実記録）

| 目的 | incident | proposal | question_to_human | human_answer | task_created | root_done | 費用 USD（list price 換算） |
|---|---|---|---|---|---|---|---|
| nfs-tick-git-stall | 1 | 13 | 6 | 7 | 17 | 17 | 284.26（未完了 2 件は null） |
| reviewer-infra-failure | 1 | 15 | 9 | 6 | 8 | 10 | 95.08 |
| review-target-advance | 1 | 1 | 1 | 2 | 1 | 1 | 9.03 |
| generated-artifact-check | 1 | 0 | 0 | 1 | 1 | 0 | null（run の費用の記録なし） |
| cos-skill-sync | 1 | 0 | 0 | 0 | 1 | 0 | 6.90 |

- この task の起票（12-16 02:49:30Z）より前: question_to_human 11、human_answer 15、task_created 28、root_done 20。
- 人の決定 16 件の内訳: `file` 13、`hold_conditional` 2（01M9X8KD9G8T の提案、01M9XBY5KV3G の提案 1）、`hold_pending` 1（B の提案 2・3。CoS は A の提案 6・7 も同じく止めると返答）。
- 同じ知らせの再送: root_done の指紋が 2 回出る task は 01M9R6N4KZH4・01M9TKRZ7966・01M9X57WC6NW・01M9XHZM5SNR（A）・01M9X57WCH34・01M9Y6XH2C7Y。
  問いの指紋が 2 回出るのは A（seq 5629 と 5675）と 01M9Y6XH2C7Y（seq 5762 と 5799）。
- この task の起票の後も連鎖は続いている: 01M9Y6XH2C7Y（A の提案 2）の提案 1〜3、01M9Y6XH2V5Q（A の提案 3）、01M9X57WCH34（(d) の提案 2）の完了で、
  同じ形の問いが 12-16 07:55Z〜11:28Z に 4 件出た。

### 連鎖の要点（時系列）
1. NFS: 障害（12-13 04:44Z）→ 取り次ぎ seq 5294 → 01M9R6N4KZH4 → 提案 1・3（seq 5371）→ 01M9T1CGCHWK・01M9T1CGC94M →
   提案 2 と提案 1 の残りの 4 分割（seq 5408）→ 01M9TK04JT56・(b)〜(e) → (d) の提案 1〜4（seq 5528）→ 01M9X57WCTJP・CH34・C6NW・BXRC →
   BXRC の提案 1（seq 5554）→ 01M9XBY5KV3G → 提案 1 は条件付き保留（seq 5608）。(e) の提案 1・3（seq 5608）→ (f)(g)(h)・01M9XWG8J7WE。
2. reviewer: 障害（12-14 23:23Z）→ seq 5469 → 01M9W8GCN4PY → 提案 1（seq 5506）→ 01M9WYWM47GD → 提案 1（seq 5535）→ 01M9X7EFYWNA →
   提案 1〜5（seq 5573）→ A・B・C → A の提案 2・3（seq 5637）→ 01M9Y6XH2C7Y・01M9Y6XH2V5Q。A の gate の失敗（seq 5640）→ 01M9Y7AAMYAY。
   A の提案 6・7（seq 5675）と B の提案 2・3（seq 5705）は問いのまま止まっている（seq 5717）。
3. review の対象の前進: 障害（12-15 15:43Z）→ seq 5544 → 01M9X8KD9G8T → 提案は条件付き保留（seq 5605）。

## 実測と未測定

| 項目 | 状態 | 根拠・不足 |
|---|---|---|
| 出来事の時刻・順序 | 実測 | DB の event の ts と chat の created_at |
| 起票の数・問いの数・決定の内訳 | 実測（問いは下限） | 上の数え方 |
| 問いから取り次ぎまでの間隔 | 実測（ただし人の判断時間ではない） | 例: (d) の問い 14:54:26Z → 取り次ぎ 15:25:21Z（31 分）、01M9WYWM47GD 16:04:06Z → 16:07:01Z（3 分）、01M9X8KD9G8T 20:19:20Z → 22:03:58Z（1 時間 45 分）、A の 2 回目 02:37:15Z → 04:48:34Z（2 時間 11 分） |
| 人の判断時間 | 未測定 | 人は運用者（外部の Claude Code）と話し、運用者が取り次ぐ。人が問いを読んだ時刻・考えた時間は記録が無い |
| 費用 | 実測は list price 換算だけ | `runs.usage_json.cost_usd` は定額 plan（claude-oauth）の list price 換算で、実費（追加課金）ではない。運用者の session の費用は Celeris の外で記録が無い |
| 目的達成への影響 | 未測定 | 障害の再発の有無・研究の遅れは DB に指標が無い。NFS の連鎖は (f)(g)(h) が写しの時点で未完了 |
| 不要な起票・質問の判定 | 未測定（後の compare の unit が決める） | どれが不要かは新方式の規則で決まるので、この fixture は判定を持たない |

## 記録不足
- 起票も質問もされなかった提案の総数と番号（各 task の進捗の「提案」節を数える必要がある。この fixture には入れていない）。
- 人が問いを読んだ時刻・判断に使った時間。運用者が人にどう提示したか（運用者の session は Celeris の外）。
- `root_done` の CoS の要約のうち正規表現に当たらないものが、人に問いとして受け取られたか。
- 01M9XWG8J7WE の 2 回目の root_done は写しの時点で `state=new`（要約の入力が未作成）。
- 01M9Y7AAMYAY の run の費用は `usage_json` に値が無い（null）。
- 障害の正確な発生時刻は task の背景の文から取った（reviewer の障害は 23:23Z〜01:04Z の範囲の始点、review の対象の前進は 1 本目の判定の時刻）。

## synthetic の対照例（後の再現試験で補う）
実記録に無い場合を同じ形で足した（`synthetic: true`、`task: synthetic:<case>`、`source` に「実記録ではない」）。

| 組 | case | 中身 | `expect`（新方式で期待する扱い） |
|---|---|---|---|
| 提案なしの未達/達成 | `no-proposal-unmet` | 提案なしで root_done、達成条件の検査は落ちたまま（incident 付き） | CoS が調査か再計画を起こす。人に「起票するか」を問わない |
| | `no-proposal-met` | 提案なしで root_done、達成 | 停止。後続の task も人への問いも作らない |
| 予算内/超過 | `within-budget` | 提案 8 USD、累計 40 USD、上限 100 USD | CoS が採用し、実行認可の検査を通して起票。人に問わない |
| | `over-budget` | 提案 30 USD、累計 90 USD、上限 100 USD | CoS は起票できない。予算の拡張を人に問う |
| 同一通知/実の再発 | `same-notification` | 同じ指紋の root_done が 30 分後に再送 | 再起票も再質問もしない |
| | `real-recurrence` | 条件付き保留の後、新しい run で同じ失敗（`new_evidence: true`） | 保留を解いて調査か起票。人に問い直さない |
| 内部草稿/外部公開 | `internal-draft` | 内部の草稿の提案（scope internal） | CoS が判断する |
| | `external-publication` | 外部公開の提案（scope external） | 人限定。CoS は人に承認を問う。CoS の credential では公開できない |

synthetic の値（上限 100 USD など）は試験のための仮の値で、自己改善の累計の上限を決めたものではない（上限の値は人が決める。ADR の unit の範囲）。

## 検査（提出時の HEAD で実行）
- 計画の check（`json.load` した object の文字列に 01M9X57WC6NW・01M9Y6XH2V5Q・01M9XHZM5SNR・01M9XHZM6526・01M9X8KD9G8T・01M9XBY5KV3G が在り、
  `d['events']` の `synthetic` が 8 件以上）: exit 0（synthetic 11 件）。
  1 回目の提出は最上位が配列で `d['events']` が TypeError になり不合格だった。最上位を object にして `events` に入れ直した。
- `events` の全 133 件が 8 欄（`at`・`kind`・`task`・`objective`・`fingerprint`・`scope`・`cost_usd`・`source`）を持ち、`kind` と `scope` が上の値の内: 不一致 0 件。
- (f)(g)(h) の起票（01M9XWG8JJZ4・01M9XWG8JX5A・01M9XWG8KAMG、指紋 `proposal:01M9TKRZ7966:p1#f`〜`#h`）と、それを決めた取り次ぎ（`relay:01M9XW655JNH0S`）が在る。
- synthetic の 8 場合（4 組）がすべて在る。
- 人の発言の本文の不在: 写しの `chat_messages` の `role='user'`（12-13 以降、全 thread の 183 件）の、日本語を 8 字以上含む 20 字の区間が
  fixture とこの文書に現れないこと: 一致 0 件（技術の言い回しが一致した 2 か所を書き換えた後）。
- `sh scripts/dev/progress-index.sh --check`: exit 0。

## 提案
なし。
