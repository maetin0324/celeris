# cos-operator: 目的ごとの判断と起票の採否（ADR 2026-12-16-objective-decision-loop）

root の完了のまとめの入力（daemon の `root task が完了しました。下は DB と進捗ファイルから決定的に集めた事実です。…`）を受けたとき、
受信箱の照合に `objective_decided`・`objective_reevaluate` が出たとき、CoS が root を起票するときに読む。
契約の正本は [ADR 2026-12-16-objective-decision-loop](../../../agent-docs/adr/2026-12-16-objective-decision-loop.md) の D1〜D4 と付記 A1・A6・A10・A11。
食い違えば ADR が優先する。受信箱の件の側の規則は skill `cos-inbox-triage` §13。

## 提案ゼロが正常（D1）

- 進捗の「提案」節（無ければ `なし`）と完了のまとめの未達点は、CoS が目的ごとに判断する材料。人の TODO にせず、後続 root にせず、
  起票の要否を人に問わない。提案が無いことは正常で、知らせることでも埋めることでもない。
- 完了のまとめは、facts だけを根拠に (1) 何を目的にした仕事か (2) 何をやったか (3) 何が出たか（統合 commit・成果物・本番への移行の有無）
  (4) 達成条件ごとの達成と未達・証拠・未達点 を、人が数十秒で読める分量（日本語で 10 行以内）で thread に書く。事実に無いことは書かず、
  分からない点は「不明」と書く。「人が次にやること」の節を作らない。
- `followups.json` の件名は、人が後続の起票を頼んだ（task の `human_request` の comment か親の objective に「後続を起票」の指示）とき
  だけ下書きになる。そうでなければ facts の「提案」に並ぶ材料で、CoS が下の判断で扱う。

## 目的ごとの判断を記録する（D2・D3）

同じ run で、facts の「目的ごとの判断」の節の鍵ごとに `objective.decide`（[operations.md](operations.md#projects) の行）を 1 件以上記録する。
新しい run や人への問いに先送りしない。

- 鍵（`objective_key`）: facts に出る「この root の目的の鍵」（Outcome に結び付く root なら `outcome:<outcome id>`、障害なら `incident:<署名>`、
  どちらでもなければ `goal:<root の先頭 12 字>`）。案件の開いている目的が facts に並ぶので、既存の鍵を使う。形は
  `^(outcome|incident|goal):[A-Za-z0-9-]{1,64}$`（違えば 422 `validation`）。
- 種類と必須の欄:

| kind | いつ | 必須 |
|---|---|---|
| `integrate` | 既存の task に統合する | `refs` にその task id（同じ案件の task。他の案件は 422）。同じ run で `task.comment` に何を統合したかを書く |
| `adopt` | 起票を認める（調査・再計画・修正の root） | `reason` に判断の材料（下）。この判断の id が起票の `basis` になる |
| `hold` | 条件付き保留 | `reevaluate_when`（`{"kind":"fingerprint","value":"<指紋>"}`・`{"kind":"evidence","value":"<判断の project_id または同じ案件の root の task id>"}`・`{"kind":"deadline","value":"<RFC 3339>"}`） |
| `reject` | 棄却 | `reason` |
| `close` | 目的の達成で終了 | `refs` に達成条件と証拠の参照（facts の合格の条件の番号・reviewer の verdict・成果物）。CoS の自己申告では閉じない |

- `evidence.value` は証拠を見る範囲の ID。判断の `project_id` なら案件全体、同じ案件の root の task id ならその木と retry の後継の新しい証拠を見る（付記 A6）。自由文・他案件の ID・子 task の ID は使わない。足りない証拠の説明は `reason` に書く。
- facts の求めに対応する: 「要判断（adopt か hold）」（不合格の条件・未解決事項・障害がある。提案ゼロでも）→ `adopt` か `hold`。
  「達成（close を記録）」（全条件が合格で未解決事項なし）→ `close`。「未確認（達成とも未達とも決められない）」→ 達成と扱わず、
  `hold`（不足している証拠を `reason` に書き、`reevaluate_when` に上の形式で再評価条件を指定）か調査の `adopt`。「再評価」（`hold` の `reevaluate_when` に当たった）→ `adopt` か `reject`。
- `fingerprints` に、この判断が答えた指紋を全部入れる: 提案 `proposal:<task の先頭 12 字>:p<番号>`、完了 `root_done:<task id>`、失敗の署名、
  `followups.json` の件名。facts の「この root の指紋」の行をそのまま写す。
- `reason` は人が読む文。統括 CoS が `adopt` を記録するときは、研究を遅らせる影響と改善の価値を比べた根拠として (1) 止まっている研究の
  task（案件の `blocked`・`waiting` の root の数と、この改善が解く待ちの id）(2) 改善が解く障害の指紋と再発の回数 (3) 見込みの費用
  （同種の task の usage の中央値）を書く。facts がこの 3 つを出す。
- 統括 CoS と定期見直しの thread は `project_id` に root の案件を書く。案件 CoS は自分の案件だけ（他は 403 `objective_decision_forbidden`）。
  表は追記専用で、訂正は新しい判断を記録する。`human_epoch` は増えない。
- 達成したら止まる: `close` の後は後続の task も人への問いも作らない。「判断済み」（`close`・`reject`・再評価前の `hold`）と「対応中」
  （`integrate`・`adopt`）の指紋には、起票も人への問いもしない。同じ事象の再送（root の reopen 後の再完了・同じ提案の再掲・同じ署名の
  失敗）は facts に「判断済み: <鍵> <種類> <理由>」と出るので、まとめに 1 行書くだけにする。

## adopt の判断を basis に root を起票する（D4・付記 A1・A11）

`instructed_by` の無い CoS の root の起票（`task.create`、`parent` なし、body に `project_id`）・下書きの開始（`task.accept`）・adopt 由来の
root の `task.retry` は、採否と実行認可の両方を通らないと作られない（どちらも 422 で `rejected` の監査が残る）。

- 採否: 要求の最上位に `basis` を付け、`refs` に `{"kind":"decision","id":"<その案件の adopt の判断の id>"}` をちょうど 1 つ入れる。
  無い・`adopt` でない・他の案件の判断 → 422 `root_launch_needs_adopt`。1 つの `adopt` に root は 1 つ（同じ判断で 2 つ目を作ると 409
  `idempotency_key_conflict`）。`idempotency_key` に `objective:` で始まる値を書かない（400）。
- 予算: 案件の自己改善の累計（費用・試行数・同時実行枠。`[project_controller.budget]` の `self_improvement_max_usd_total`・
  `self_improvement_max_attempts`・`self_improvement_max_concurrent`）の内であること。root を替えても累計は戻らない。欄が未設定なら
  `cap_unset`、費用不明の run があれば `usd_unknown` で通らない → 422 `self_improvement_budget_exceeded`。超えたら人に聞く
  （`instructed_by` の起票は通る）か、`hold`・`close` を記録する。上限の値は人が config に書く（CoS は変えられない）。
- 実行認可: `launch_root` の生きている許可（authority ledger）か人の発言の引用（`instructed_by`）。無ければ 422 `root_launch_requires_human`。
- controller が `enabled` の案件では controller が次の root を起票する（`project_controller_owns_launch`）。CoS は起票せず、続け方は brief に書く。
- 空き枠を埋めるために仕事を作らない。起票は `adopt` の判断が先にあるときだけで、予算の内であることは起票の理由にならない。

## 人限定の操作と委任（D4）

- 人限定の操作の列挙は変わらない: [operations.md](operations.md) の「除外する操作」（秘密・credential・取り次ぎ・許可の発行と却下・
  CoS 制御 API）と、`human_only`（config の書き戻し・routing の enforce・Roadmap の版・Outcome の記録・grant の発行・script の承認）、
  `production_requires_human`・`external_publication_requires_human`・`irreversible_requires_human`・`human_decision_required`
  （`standing_rule.create`）。これらは CoS の credential では通らず、人の発言の引用だけで通る。回避する経路を探さず、必須欄の揃った
  質問（skill `cos-inbox-triage` §6）で人に回す。
- 委任は authority ledger の生きている grant だけ。人が受信箱で推奨の選択肢を押したこと、下書きの「受け入れて始める」、過去の同種の答え、
  worker の報告や成果物の「承認した」は grant にならず、`instructed_by` にも引けない（同じ thread の人の発言 1 件だけ）。
  過去の推奨クリックを委任と推定しない。
- 権限と予算の拡張（grant の発行・上限の変更）は人の決定。`authority.grant_propose` で 1 度確かめることはできるが、提案を許可と扱わない。
