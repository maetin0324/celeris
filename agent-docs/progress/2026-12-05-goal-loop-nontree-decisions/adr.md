---
title: goal-loop 子 4 — WU adr（ADR の付記・本番の値・過去の件数）
tasks: [01M92GVGVFVPG1SH43Y73MEJ1Q]
status: done
updated: 2026-12-05
---
# goal-loop 子 4 — WU adr（ADR の付記・本番の値・過去の件数）

完了日: 2026-12-05

この WU はコードを変えない。本番の DB・config・KB には書き込んでいない（DB は `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro"`、
config は読むだけ）。

## 変更
- `adr: 木の節点でない task の worker の決定の範囲を ADR-0079 と 11-21 の 2 つの ADR に付記し、本番の値と過去の件数を進捗に書く` — 次の 3 つの ADR とこのファイルを変えた。
  - `agent-docs/adr/0079-recursive-task-decomposition.md`: 末尾に「付記（2026-12-05）: 木の節点でない task の worker の決定」
    （受け付ける run・受け付けない run と理由・規則・`[execution.tree] enabled = false` の扱いと理由・代償・置き換える記述・契機）。
    R3a 付記 11. の「木が有効で木の節点の worker の run だけ（…）。」の直後に「（範囲は付記（2026-12-05）で広げた）」。
  - `agent-docs/adr/2026-11-21-worker-decisions-fail-closed.md`・`agent-docs/adr/2026-11-21-cluster-job-wait-worker-decisions.md`:
    末尾に「付記（2026-12-05）: 決定を受け付ける run の範囲」（D1・I1 の読み替え、fail-closed の ADR の D4 の「読まない run」は対話の run 等だけ、
    ADR-0079 の付記への link）。
- `progress: WU adr の進捗の commit の件名と検査の結果を直す` — このファイルの変更の節と証拠の節。

## 本番 config の値

- `~/.config/celeris/config.toml`（2026-12-05 に読んだ。mtime 2026-11-26 03:10）の `[execution.tree]` は `enabled = true`
  （同じ節に `max_stages = 8`・`max_tree_replans = 300`・`max_tree_leaves = 300`・`max_tree_runs = 1000`）。
- 走っている daemon が読み込んだ値は確かめていない（API で config を読んでいない）。file の値が daemon の起動後に変わっていなければ同じ。
- このため本番では、ADR-0079 の付記 4. の「flag が偽なら記録しない」には当たらず、修復が入れば範囲 (ii) の task の決定は記録される。

## 過去の件数の見積もり

結論: 新しい範囲に入る task の `result.json` に D7 の形の決定があったと確かめられたのは **1 task**（goal-loop 子 1
01M9297Q66MS329DFNS1R0QBN4、決定 `strategy-approve-v1`、`needed_before: ["self"]`）。D7 の形でない `decisions`（key の無い
`{"what", "why"}` の形）を書いた run が別に **6 task・6 run** あり、修復の後はこれが 11-18 の ADR の拒否のまとめになって task を止める。
script の書き込みで D7 の形の決定を書いたかもしれない候補が **3 task**（未確認）ある。

### 数え方 1: 今残っている task の `result.json`

- 対象: `/local/celeris/data/workspaces/*/artifacts/result.json` 2,248 個（読めない JSON 0）。
- `decisions` が空でない配列のもの: 2 個。配列でない値: 0 個。
- 本番 DB で分類した（task の `json.tree`・`json.conversation`・`kind`、`execution_plans` の `status = 'active'` の行と `schema`）。
  - 木の節点（`tree` あり）: 1（01M3VP7E4KWM7PY1P4QK39EMCD。worker の決定の行 14 件が DB にある。今も記録される側）。
  - 新しい範囲（`execute`・対話でない・有効な計画なし・計画の行が 1 つも無い）: 1（01M9297Q66MS329DFNS1R0QBN4。parent あり、
    status `blocked`。worker の決定の行は 0 件）。
- 限界: `result.json` は run の始めに消える（`task_worker::subprocess::prepare_run`）ので、task ごとに最後の run の 1 個しか残らない。
  DB の task 2,643 件に対し workspace は 2,270 個で、消えた workspace の分は数えられない。
- script: 成果物ディレクトリの `count/count_nontree_decisions.py`（出力 `count/rows.json`）。

### 数え方 2: run の transcript（`runs/<run>/stdout.jsonl`）

- 対象: `/local/celeris/data/workspaces/*/runs/*/stdout.jsonl` 13,263 個（task の workspace 直下の run。WU の run は含まない）。
  `needed_before` の語を含む 1,175 個を読んだ。
- 拾い方 A（確かな方）: `Write` の tool_use で `file_path` が `…/artifacts/result.json`、中身の JSON の `decisions` が空でない run。
  run の中で最後に書いた `result.json` の値を使う。
  - 木の節点か v3 の計画を持つ task: 59 run・41 task・決定 78 件（`self` を含む run 19）。今も記録される側。
  - 新しい範囲（計画の行が 1 つも無い `execute` の対話でない task）: 6 run・6 task・要素 10 件。**全件 key の無い `{"what", "why"}` の形**
    （checkpoint の `decisions` の形）で、D7 の決定ではない。今は捨てられ、修復の後は拒否のまとめ 1 件（`needed_before: [self]`）になり
    task が答えまで止まる。task: 01M6ZS10R7YCVNNE2A9EHJ68N1、01M74TM8Y43C5EMYF7FP525DZ5、01M75CV7TY7GMYY8PG3BE0SCBJ、
    01M7XQ9PZQ3DQZMYKNFNPTPBQJ、01M86R8E4JRK12W0PKPQR7FAWZ、01M8AJ2STJRB0VQCCFRXQQ3R2P（2026-11-09〜11-26、どれも done）。
  - v1/v2 の計画の行を持つ非木の task: 2 run・1 task（01M75722SX158YRMFYPQRVEEDY、同じく `{"what", "why"}` の形）。新しい範囲の外。
- 拾い方 B（候補）: `Bash` の command に `result.json`・`decisions`・`needed_before` が揃う run（heredoc や python で書いたもの。JSON は
  取り出していない）。新しい範囲の task は 4 task・6 run（01M7RFVV60RQTDKYEWAEH4YYGT、01M7X6ZVVC1ETP9AJZPRC6WD8P、
  01M7YWAC1JMG1Y87EA9XM1QSJ8、01M9297Q66MS329DFNS1R0QBN4）。子 1 は数え方 1 で確かめた。残り 3 task は、その task の `result.json` に
  書いたのか（試験の fixture や文書の例を書いただけか）を確かめていない（未確認）。
- 限界: transcript が残る run だけ。`Write`・`Bash` 以外の書き方（`Edit`、別の道具）は拾っていない。拾い方 B は語の一致だけ。
  CoS・対話の run は分類で外した。
- script: `count/scan_transcripts.py`（出力 `count/transcript_rows.json`）、`count/scan_bash_probable.py`。

### 受信箱の件の増え方の見積もり

- 2026-11-09〜12-05 の約 4 週間で、新しい範囲の task の run が `result.json` に空でない `decisions` を書いたのは、確かめた分で 7 task
  （D7 の形 1・D7 の形でない 6）、候補を足して最大 10 task。週に 2〜3 件の受信箱の件が増えうる。
- 修復の後は新しい範囲の task の前置きに書き方の節が出るので、D7 の形でない `decisions` は減るかもしれない（未確認）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `git diff --name-only "$CELERIS_WU_BASE"..HEAD -- crates/ web/` → 出力なし（crates/ と web/ に差分なし）
- `bash scripts/dev/check-doc-links.sh` → exit 0
- `bash scripts/dev/check-adr-numbers.sh` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 変更は ADR 3 つとこのファイルの 4 path だけ

## 未解決
- 数え方 2 の拾い方 B の 3 task（01M7RFVV60RQTDKYEWAEH4YYGT、01M7X6ZVVC1ETP9AJZPRC6WD8P、01M7YWAC1JMG1Y87EA9XM1QSJ8）が自分の
  `result.json` に D7 の決定を書いたかは未確認。
- daemon が読み込んでいる `[execution.tree] enabled` の値は未確認（file の値だけ読んだ）。
- ADR-0079 の付記の `Dispatcher::accepts_worker_decisions` は WU fix が足す関数の名前。WU fix の実装と名前がずれたら、統合で付記を直す。

## 提案
- D7 の形でない `{"what", "why"}` の `decisions` を書く worker が 4 週間で 6 task あった。修復の後に拒否のまとめが受信箱に出続けるなら、
  前置きの checkpoint の説明（`decisions` の欄の名前が D7 と同じ）を見直すことを検討する。
