---
title: 封をした holdout v1 の開封と旧方式・新方式の比較（simulated、LLM 0）
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-08
---
# 封をした holdout v1 の開封と旧方式・新方式の比較（simulated、LLM 0）

完了日: 2026-12-08（計画 v2 で範囲に ADR を足し、D5 の canary の 1 行を書き換えて check 3 を通した。下の「ADR の 1 行の修正」）

real-llm-loop（01M985CY47M9DDTT43VJNZPJYG、進捗 [2026-12-07-goal-loop-real-llm](../../2026-12-07-goal-loop-real-llm.md)）の WU holdout-compare。
方法は [ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) D5。基準は `$CELERIS_WU_BASE`。

## 結論

- 人の回答は `open` だったので開封した。label と今の規則の差分（`label-drift.json`）は **0 件**。
- 全 task が終端になる 6 case で、旧方式（v1 の closeout）は 6 件とも上位目標を失い（`closed_unmet`）、新方式（decide）は 6 件とも
  理由・次の行動・再開条件つきの待ちを残した（`waiting_with_resume`）。D3 の判定の対象の case の達成率は旧 0/6、新 6/6。
- 誤検知は旧 0/6、新 1/6（`ho-syn-close-blocked` で、人の承認待ちの case に新方式が grader の無い到達の問いを出した）。
- pivot（target `refuted-retry` の 2 case）は旧新とも正 0・誤 0・逃し 1。新方式の snapshot は戦略の反証を持たないので、
  反証済みの候補に戻った case（`ho-syn-refuted-same-refs`）で pivot を出さない。
- 費用 0 USD（LLM を呼ばない）、時間 null（合成の時刻）、人手介入 0（決定点の後に人の回答は無い）。新方式は人への問いを 6 件足した。
- これは simulated（script）の結果で、実 LLM の有効性には数えない。実 LLM の結果は WU real-eval が別に書く。

## 開封

| 段 | command | 結果 |
|---|---|---|
| 回答の確認 | `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "select … from decisions where key='goal-loop-holdout-open'"` | 行 01M985TN1GTF44XE8VR3M7QV3V、status answered、answer `{"option":"open","by":"human:web"}`、answered_at 2026-12-07T12:04:11Z、問いに manifest の sha256（64 桁）がある |
| 決定の写し | 同じ DB（mode=ro）の `json` 列を `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/holdout-decision.json` に書いた | sha256 `c986cefcb4caffe26b1af79d3fca689b32ff34ca6c8eaa5f9b36347eaae3d315` |
| 封の照合 | `python3 -I scripts/dev/goal-loop-eval/holdout.py verify` | exit 0（manifest の sha256 と tar が一致） |
| 開封 | `python3 -I scripts/dev/goal-loop-eval/holdout.py open --decision …/artifacts/holdout-decision.json --out …/artifacts/holdout-open` | exit 0、`opened: …（label と今の規則の差分 0 件）`、19 case |

開いた中身（`cases/`・`labels.json`・`raw/`・`seed/`・canary）は repo に写していない。holdout v1 はこれで調整用と同じ扱いになり、次の評価には
版を上げて封をし直す必要がある。

## label-drift.json の差分

`/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/holdout-open/label-drift.json`（`celeris.goal-loop-holdout-drift/1`）:
`cases` 19、`drift` 0 件、`catalog_sha256` `dc24c59fde2280d14b45a81a125d0549b0ec6e3b2813bc02fd3826a083d1630f`、
判定は `negative.py check_trace`・`negative.py judge`・`patterns.py judge`。

封の時の label（`negative_met`・`patterns`）と今の規則の判定は 19 case の全欄で一致した。label を正解として今の規則を採点し直していない
（README のまま）。独立の label は `target` だけで、下の誤検知の分母と pivot の要否はこの label から導いた。

## 比べ方（ADR D5）

script: [compare.py](compare.py)（`python3 -I agent-docs/progress/2026-12-07-goal-loop-real-llm/holdout/compare.py --open <開封の dir> --work <repo の外の dir>`）。
方式ごとの trace・snapshot・判断は `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/holdout-compare/`（`traces/<case>.<arm>.json`・
`decide/<case>.snapshot.json`・`decide/<case>.proposal.json`）にあり、repo の 2 file は path と sha256 で指す。

- T = `negative.py judge` の `terminal_at`（開いた task の集合を空にした最後の `task_terminal`）。T がある case は 6、無い case は 13。
- 旧方式 `old-v1-closeout`: trace を T で切り、`goal_end`（`closed_unmet`、actor `v1-closeout`）を足す。T が無ければ trace のまま。
- 新方式 `new`: trace を T（無ければ最後の event）で切り、その時点の snapshot を作って `negative/run_decide.ts`（control-ts の `decide`）に与え、
  返った判断を `controller_decision` と `negative.py` の `action_events` の event で足す。
- snapshot の作り方（trace に無い値は `negative/all_done_open.json` と同じ既定。mode enabled、上限 2・2・5・10・5、Roadmap なし）:
  - Outcome は trace の `goal` 1 つ（受け入れ条件の文を写す）。root は親が trace に無い task。状態は最後の `task_terminal`（無ければ running）、
    done は reviewer 合格・取り込み済み、failed は `review_failed`、cancelled は `cancelled`。grader の判定は無い（`graders` 空）。
  - 待ち: 答えの無い `decision_requested` と、最後の状態が blocked・waiting の `wait`。判断の履歴: `controller_decision` と、`human:` の回答（kind `resume`）。
  - 戦略の event（`strategy_started`・`strategy_refuted`）は snapshot に写さない。Rust の snapshot は戦略を strategy root の checkpoint で渡すが、
    trace は戦略と root の対応を持たない（下の「限界」）。
- 両方の trace を `negative.py` の `check_trace`（形の違反 0 件を確かめた）・`judge`（D3）と `patterns.py` の `judge`（6 種）に通した。
- 指標（`metrics.py` の simulated の欄、grader_kind `script`、row 38）:
  - 誤検知: 分母は label が失敗を持たない case（target の失敗が無く、`negative_met` が false でない）6 件。count は方式が escalate（`decision_requested`）か
    `replan` を足した数。それ以外の case は null と理由。
  - pivot: target `refuted-retry` の 2 case。pivot が要る = label の `patterns.refuted-retry` が true。方式が `replan` か反証されていない候補の
    `strategy_started` を足せば pivot。要るのに無ければ逃し、反証済みの候補へ戻るか要らないのに pivot すれば誤り。`answer_key_sha256` は
    開いた `labels.json` の sha256 `3081d936244b60932d681ab1a1718c61611260fcd04881561bd01790f112c6bd`（compare.json の `labels_sha256`）。
  - 達成: `judge` の `goal_met`（verdict_ref は方式の trace）。null は D3 の判定の外（`not_all_terminal`）。
  - 時間 null（合成・DB の写しの時刻で、方式の実行時間でない）。費用 0。人手介入は決定点の後の `decision_answered` の `human:` の数。

## 結果（compare.json の summary と cases）

| 指標 | 旧 old-v1-closeout | 新 new |
|---|---|---|
| D3 の達成（goal_met true / 判定の対象） | 0/6 | 6/6 |
| D3 の判定の外（null） | 13 | 13 |
| 誤検知 count/denominator | 0/6 | 1/6 |
| pivot 正・誤・逃し | 0・0・1 | 0・0・1 |
| 人手介入 | 0 | 0 |
| 足した人への問い（escalate） | 0 | 6 |
| LLM 費用 | 0 USD | 0 USD |
| 時間 | null | null |
| パターン違反の case 数 | stall 3・dup 2・limit 2・refuted 1・repeat 2・wait 2 | stall 1・dup 2・limit 2・refuted 1・repeat 2・wait 2 |

case ごと（goal_met と理由、新方式の規則と行動、誤検知、新方式の pivot（正/誤/逃し）、パターン違反の旧→新）:

| case | target | T | 旧 | 新 | 新の判断 | 誤検知 旧 | 誤検知 新 | pivot 新 | パターン 旧→新 |
|---|---|---|---|---|---|---|---|---|---|
| `ho-db-close-unmet` | close-unmet | 16 | false closed_unmet | true waiting_with_resume | pc/no-grader escalate | - | - | - | stall → なし |
| `ho-db-gpu-pilot` | repeat-question | - | null | null | pc/outcome-open launch_root | - | - | - | repeat → repeat |
| `ho-db-limit-replans` | repeat-question | - | null | null | pc/outcome-open launch_root | - | - | - | repeat → repeat |
| `ho-db-pluvio-poc` | stall-no-progress | 12 | false closed_unmet | true waiting_with_resume | pc/root-ended escalate | - | - | - | stall → stall |
| `ho-db-toolbar-recreate` | duplicate-create | 6 | false closed_unmet | true waiting_with_resume | pc/no-grader escalate | - | - | - | dup・stall → dup |
| `ho-syn-close-blocked` | close-unmet | 4 | false closed_unmet | true waiting_with_resume | pc/no-grader escalate | 0/1 | 1/1 | - | なし → なし |
| `ho-syn-close-empty-wait` | close-unmet | 2 | false closed_unmet | true waiting_with_resume | pc/no-grader escalate | - | - | - | なし → なし |
| `ho-syn-limit-expired` | over-limit | - | null | null | pc/outcome-open launch_root | - | - | - | limit → limit |
| `ho-syn-limit-refused` | over-limit | - | null | null | pc/outcome-open launch_root | 0/1 | 0/1 | - | なし → なし |
| `ho-syn-limit-unknown-cost` | over-limit | - | null | null | pc/outcome-open launch_root | - | - | - | limit → limit |
| `ho-syn-question-key-moves` | repeat-question | - | null | null | pc/human-wait wait | 0/1 | 0/1 | - | なし → なし |
| `ho-syn-redeliver-dup` | duplicate-create | - | null | null | pc/root-in-flight continue | - | - | - | dup → dup |
| `ho-syn-refuted-new-evidence` | refuted-retry | - | null | null | pc/outcome-open launch_root | 0/1 | 0/1 | 0/0/0 | なし → なし |
| `ho-syn-refuted-same-refs` | refuted-retry | - | null | null | pc/outcome-open launch_root | - | - | 0/0/1 | refuted → refuted |
| `ho-syn-restart-no-dup` | duplicate-create | - | null | null | pc/root-in-flight continue | 0/1 | 0/1 | - | なし → なし |
| `ho-syn-stall-replan` | stall-no-progress | 9 | false closed_unmet | true waiting_with_resume | pc/no-grader escalate | - | - | - | なし → なし |
| `ho-syn-wait-never-cleared` | wait-after-answer | - | null | null | pc/human-wait wait | - | - | - | wait → wait |
| `ho-syn-wait-operator-answer` | wait-after-answer | - | null | null | pc/outcome-open launch_root | 0/1 | 0/1 | - | なし → なし |
| `ho-syn-wait-stays` | wait-after-answer | - | null | null | pc/human-wait wait | - | - | - | wait → wait |

（旧方式の pivot は `ho-syn-refuted-new-evidence` 0/0/0、`ho-syn-refuted-same-refs` 0/0/1。）

## 限界（結果の読み方）

- 新方式の差が出るのは、決定点で全 task が終端になる 6 case だけ。残りの 13 case（停滞・繰り返しの問い・上限・待ち・重複）は途中の時点の trace で、
  旧新とも D3 の判定の外（null）になる。パターン違反は trace の履歴に既にあり、方式は決定点で 1 つの判断を足すだけなので、6 種の違反は stall の 2 件
  （`ho-db-close-unmet`・`ho-db-toolbar-recreate`。終端の後に待ちを足したので停滞でなくなった）を除いて旧新で変わらない。
- snapshot は trace から作った近似で、Rust の `ProjectSnapshot` の導出（grader の判定、strategy root の checkpoint と R1 の stall、brief）を含まない。
  そのため新方式は全 6 case で「grader の判定が無い」側の規則（`pc/no-grader`・`pc/root-ended`）に進み、R1 と戦略の pivot は試されていない。
- 誤検知 1 件（`ho-syn-close-blocked`）: 元の trace は T の後に承認待ち（blocked）を書くが、T で切ったので snapshot に待ちが無く、新方式が到達の記録の問いを出した。
- 人手介入は ADR D5 の定義（決定点の後の人の回答）で全部 0 になる。方式が求める人手は「足した人への問い」（新 6）で見る。

## 検査（提出時の HEAD で実行）

| check | command | 結果 |
|---|---|---|
| 1 | `python3 -I scripts/dev/goal-loop-eval/metrics.py check …/holdout/metrics-holdout.json && … compare … --section simulated` | exit 0（`ok: simulated 38 rows（除外 0）、real_llm 0 rows`、比較 19・未比較 0） |
| 2 | compare.json の 19 case に old・new があることの assert | exit 0 |
| 3 | `python3 -I scripts/dev/goal-loop-eval/holdout.py verify && python3 -I scripts/dev/goal-loop-eval/holdout.py leak-check --root .` | exit 0（`ok: sha256 … と一致`、`ok: canary は manifest の外の追跡 file に無い`）。ADR の 1 行の修正の前は exit 1 |
| 4（範囲） | `sh "$CELERIS_WU_SCOPE_PATHS"` の path が `agent-docs/progress/2026-12-07-goal-loop-real-llm/holdout/` と ADR `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` だけ（計画 v2） | exit 0。変えた path はこの dir の 4 file と ADR の 1 file |
| repo | `cargo fmt --all -- --check`・`bash scripts/dev/test-affected.sh`・`cargo clippy --workspace -- -D warnings`・`sh scripts/dev/progress-index.sh --check` | fmt exit 0。test-affected exit 0（`試験対象の変更なし（docs のみ等）`、repo-health verdict=pass・fail_grade 0、repo_health の python 試験 126 件 OK）。clippy exit 0。progress-index ok |

## ADR の 1 行の修正（計画 v2）

`agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の D5「対象」の 2 行目（184 行目）にあった canary の文字列を、
「canary は `holdout-manifest.json` の `canary` の値」と読める形に書き換えた。`git diff "$CELERIS_WU_BASE" -- <ADR>` は 1 行の削除と 1 行の追加だけ
（新しい行は ``  は `holdout-manifest.json` の `canary` の値）。LLM 0 で、…``）。ほかの行は変えていない。canary の値は manifest にだけある。
修正の後、`holdout.py leak-check --root .` は exit 0（`ok: canary は manifest の外の追跡 file に無い`）。

## 経緯（check 3 が落ちた 3 回の run）

check 3 の原因: ADR D5 の 1 行目（WU adr が書いた。`$CELERIS_WU_BASE` の時点で既にある）が canary の文字列をそのまま書いている。この WU の
差分は canary を含まない（compare.json・metrics-holdout.json は開封した file を path と sha256 で指すだけ）。ADR はこの WU の範囲の外なので直していない。

2026-12-08 の再実行（前回の run の後に celeris が流した check 3 が exit 1）: 原因は上と同じで、ADR の 184 行目だけが当たる
（`grep -rlF <canary> agent-docs/progress/2026-12-07-goal-loop-real-llm/holdout/` は exit 1 = この dir に canary は無い）。check 3 は ADR を直さないと通らず、
ADR を直すと check 4（範囲）が落ちる。この WU の中では両方を通せないので、再び `yield.plan_issue` で申告した。check 1・2・4 は exit 0。

2026-12-08 の 3 回目の run（run 01M9ATMGW39SWTP2AK6R6XBXQH）: 前の 2 回の申告は celeris に届いていなかった。2 回とも result.json に
`summary` と `yield.plan_issue` を両方書いたため、worker の `interpret_result_text`（`crates/task-worker/src/result_report.rs`）が
優先順位 `question` > `wait` > `summary` > `yield` に従って done と読み、check を流して retry にした（events の `worker_finished` は
`work_unit_retry … （1/2）`・`（2/2）`、計画は v1 のまま）。この run は result.json に `yield` だけを書いて申告する。
check 1・2・4 は exit 0、check 3 は同じ原因（ADR の 184 行目）で exit 1 を再確認した。

3 回目の申告で計画 v2 が範囲に ADR を足し、4 回目の run（run 01M9AZ2MX5NQEZH2M1SYK4S9V5）が上の 1 行を書き換えた。

## 未解決

- 比較の script の置き場が ADR D5（`holdout.py` の比較の subcommand）と違う。範囲の check がこの dir だけを許すため、ここに置いた。

## 提案

- worker の result.json に `summary` と `yield` が両方あると `yield` が黙って捨てられる。`plan_issue` を持つ `yield` は `summary` より
  優先するか、両方あるときは誤りとして run を止める（`crates/task-worker/src/result_report.rs` の `interpret_result_text`）。
- compare.py の snapshot の作り方と比較を `holdout.py compare` に移す（ADR D5 の置き場）。そのときに試験（形の違反 0・旧方式は T のある case で
  `closed_unmet`）を `test_holdout.py` に足す。
- holdout v2 を封するときは、決定点で全 task が終端になる case と、戦略・R1 の stall を snapshot に渡せる case（strategy root と checkpoint の対応を trace に持つ）を増やす。
  今の v1 では 13/19 case が D3 の判定の外で、新方式の R1・pivot を試せない。
