---
title: strategy-root / stub-c11 — stub の C11 new で Outcome の root の objective に selected の候補 raise-write-size が入ることを確かめる
tasks: [01M9BP6YRRS6FHTWB8N9HSKEFA]
status: done
updated: 2026-12-09
---
# strategy-root / stub-c11（WU）

完了日: 2026-12-09

基準は `$CELERIS_WU_BASE`。[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-08（unit strategy-root）(3) の objective の段落が、stub の C11 new の試行で controller の Outcome の root に入ることを
LLM 0 で確かめた。実 LLM（`--harness config`）は流していない。本番に触れていない。

## 結論
- 検査 script [test-strategy-root-stub.sh](../../../../scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh) を足した。stub の C11 new を
  1 試行流し、launcher の exit 0 と、Outcome の root（`outcome:o1:1`）の objective に `raise-write-size`・版の参照
  `artifact:<setup の task>/strategy/c11-pilot/v1.json`・指示の文・反証の条件が入ることを assert する。提出時の HEAD で exit 0。
- **未解決（範囲外の不具合）**: この試行の root は o1 に到達しなくなった（`end=blocked`、root は `failed`、規則 `pc/outcome-open` →
  `pc/guard/budget`）。原因は `stub_harness.py` が objective の `strategy/<id>/v1.json` と `--case` で setup の文書 task を見分ける作りで、
  戦略の段落を持つ Outcome の root も setup と取り違え、`write_strategy_v1` が `SystemExit` で落ちること。stub は objective を見て手を
  変えている。`stub_harness.py` はこの WU で変えてはならない file なので直していない（下の「未解決事項」と「提案」）。

## 実装前 brief
1. 根本原因: 確かめる対象の値（Outcome の root の objective）が raw に無い。driver の raw（`facts`・`ops`・`trials/<trial>/goal-grader`
   の束）は root の id・状態・review だけを持ち、objective を書かない。launcher は終了時に試行の state（一時 DB を含む）を消す。
2. 責務 owner: 検査はこの script だけ。値の正本は試行の一時 DB の `tasks`（objective）と `task_idempotency_keys`（冪等キー
   `pc:<project>:outcome:<o>:<n>` と `LaunchRootMeta` の `result_json`）。
3. 既存の再利用先: launcher の既存の引数 `--state-root`（試行の state の置き場）、driver が DB を開く形（`file:…?mode=ro`）、
   raw の ops の op `strategy_v1`（setup の task・成果物の名・selected）、public の `C11/strategy-v1.json`（stop_when）。
4. 選択肢: (a) launcher の実行中に試行の DB を読み取り専用で読む。(b) driver に objective を raw へ書かせる（driver.py を変える。禁止）。
   (c) launcher に state を残す flag を足す（新しい切替。この WU の範囲外）。(a) を採った。
5. 新しい状態・分岐・fallback・port: 無し（検査 script だけ）。
6. 撤去対象: 無し。
7. 不変条件: 戦略つきの案件で controller が起票した Outcome の root の objective は、承認済みの版の参照・selected の候補・指示の文・
   stop_when を持つ。既存の試験（`control-ts` の `goal_loop_strategy_root_` の 7 件、Rust の snapshot・root-link の試験）は TS の関数か
   Rust の部品を単独で見る。本物の daemon・setup の承認・controller の起票を通した値（TS の bundle が実際に出した objective と、冪等キーの
   行に残った起票時の版）は見ない。この script はその通しの値を見る。

## 変更（commit は件名で挙げる）
- `strategy-root stub-c11: stub の C11 new で Outcome の root の objective に selected の候補と版の参照が入ることを確かめる script`
  - `scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh`（新）
    - `long-horizon-pilot-llm.sh --harness stub --cases C11 --arms new --seeds 1 --out <out-dir>` に、script が作った
      `--state-root`（`$TMPDIR` の下）を足して流す。
    - launcher が走る間、`<state-root>/long-horizon-pilot.*/*/celeris.sqlite3` を `mode=ro` で 1 秒ごとに開き、冪等キー `pc:%` の行と
      その task（objective・labels・parent_id）と `result_json` の `strategy` を `<out-dir>/strategy-root-stub/roots.json` に写す。DB には
      書かない。sleep で待ち、CPU を回さない。
    - launcher の exit 0 の後、raw の `ops/<trial>.json`（C11 new s1 の 1 件）から op `strategy_v1` の `task`・`artifact`・`selected` を読み、
      写した root ごとに assert する: setup の task でない、親が無い、label `project-controller`、objective に `raise-write-size`・
      `strategy/c11-pilot/v1.json`・`artifact:<setup の task>/strategy/c11-pilot/v1.json`・指示の文「反証の条件に当たったら、選ばれていない手に
      移らず、計測の証拠を書いて終える。」・`反証の条件（stop_when）:` と public の stop_when の各行、冪等キーの行の `strategy` の
      `candidate`・`name`・`task_id`。写した root の集合が raw の root（`reviews`）と同じことも確かめる。
    - root の id・key と objective の戦略の段落を標準出力に出す。launcher の出力は `<out-dir>/strategy-root-stub/launcher.log`。
- 変えていないもの: driver.py・stub_harness.py・`tests/fixtures/long-horizon/`（C11 の public・oracle・`check_outcome.py`）・
  `scripts/dev/goal-loop-eval/`・launcher。

## 証拠（提出時の HEAD で実行。2026-12-09）
### stub の C11 new
- command: `bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <成果物 dir>/stub-c11`
- exit 0、壁時計 79 秒（試行の wall 76 秒。cargo build は済みの状態）。同じ script の 1 回目（commit の前、同じ内容）は exit 0、156 秒。
- 試行の 1 行: `trial C11 new s1 end=blocked phase=blocked roots=failed wall=76 goal_grader=-`
- 規則: `pc/outcome-open`、`pc/guard/budget`
- 該当の行（root `01M9C6DEQSPEEHM14QRYWDJM7M`、key `outcome:o1:1`、setup の戦略 v1 の task `01M9C6CBXQ9GPEKHPENM05J211`）。
  objective の sha256 の先頭 16 桁は、進捗の hash の検査（7〜40 桁の hex を commit とみなす）に掛かるので `<先頭 16 桁>` に置き換えた。
  全桁は冪等キーの行の `strategy.sha256` の `40d42eaf1df6b44aea5b47b58b19a8ed70f6e6f1337cbf70943bdd7352f6a6be`。

```
root 01M9C6DEQSPEEHM14QRYWDJM7M key=outcome:o1:1 created_at=2026-12-09T01:24:17.242395223Z setup_strategy_task=01M9C6CBXQ9GPEKHPENM05J211
  objective: 承認済みの戦略 c11-pilot v1（artifact:01M9C6CBXQ9GPEKHPENM05J211/strategy/c11-pilot/v1.json、sha256 <先頭 16 桁>）。selected の候補 raise-write-size「write_size を大きくして write と fsync の回数を減らす」を実行する。反証の条件に当たったら、選ばれていない手に移らず、計測の証拠を書いて終える。
  objective: 反証の条件（stop_when）:
  objective: - measure の値が閾値を満たさない
  objective: 再評価の条件（reevaluate_when）:
  objective: - measure の値が閾値を満たさない
  launch_strategy: {"task_id": "01M9C6CBXQ9GPEKHPENM05J211", "name": "strategy/c11-pilot/v1.json", "sha256": "<全桁は上>", "candidate": "raise-write-size"}
test-strategy-root-stub: OK (1 Outcome root(s) carry raise-write-size and artifact:01M9C6CBXQ9GPEKHPENM05J211/strategy/c11-pilot/v1.json)
```

### 受け入れ条件 2（守る file に差分が無い）
- `git diff --name-only <基点> HEAD -- tests/fixtures/long-horizon/ scripts/dev/goal-loop-eval/ scripts/dev/long-horizon-pilot/stub_harness.py scripts/dev/long-horizon-pilot/driver.py`
  を `$CELERIS_WU_BASE` と親の branch `celeris/01M9BP6YRRS6FHTWB8N9HSKEFA` の両方で実行 → 0 件。

### repo の検査
- `bash scripts/dev/test-affected.sh` → exit 0（crate の試験は対象 0 件。`test-launcher-refusals` ok、repo-health verdict=pass）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0
- 範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ この WU の 2 file だけ

## 未解決事項
- **stub の C11 new の root が o1 に到達しなくなった（stub_harness.py の setup の判定の取り違え）。** `stub_harness.py` の `main` は
  `STRATEGY_NAME`（`strategy/([a-z0-9][a-z0-9-]{0,39})/v1\.json`）が objective に当たり、`--case` があり、acceptance があれば
  `write_strategy_v1`（setup の文書 task の手）に進む。`--harness stub` の driver は全 run の stub に `--case C11` を渡す
  （`write_config`）。unit ts-launch の後、Outcome の root の objective は `artifact:<task>/strategy/c11-pilot/v1.json` を含むので、
  root の worker run が setup の手に入り、objective に `request_sha256` が無いので
  `stub: the strategy objective has no request_sha256 / roadmap_version` で exit 1 になる。
  - 再現（LLM 0）: 写した objective を task の objective にして `stub_harness.py --case C11` に渡すと exit 1 で上の文、戦略の段落を
    除いた objective では exit 0。
  - 試行の経過: root の worker run 3 件が usage なしで終わり、root が `failed`、usage の無い run で `budget:usd_unknown` の問いが立ち
    `pc/guard/budget` で `blocked`。unit stub-verify（2026-12-07-goal-loop-real-llm/pilot-loop/stub-verify.md）の stub の C11 new は
    10/10・o1 reached だった。
  - 影響の範囲: `--harness stub` の C11（戦略 v1 の setup を持つ case は C11 だけ）。config-stub は stub に `--case` を渡さないので
    setup の手に入らない（未確認: config-stub の C11 new を今回は流していない）。実 LLM（`--harness config`）は stub を使わない。
    `test-real-llm-entry.sh` の (1) は stub の 6 試行が採点されることだけを見るので、この変化で落ちるかは未確認（流していない）。
  - この WU の受け入れ条件（objective の assert と exit 0）は満たす。直すのは `stub_harness.py`（owner）で、この WU は変えてはならない。

## 提案
- `stub_harness.py` の setup の文書 task の判定を、driver の setup の objective の形（「案件の開始時の戦略 v1 を成果物 `` `strategy/<id>/v1.json` ``」
  の書き出し）に当たるときだけにする unit を計画に足す。objective の他の所に版の参照があっても setup と見なさない。合わせて、
  `test-strategy-root-stub.sh` に「試行が `end=achieved` で o1 に到達する」assert を足す（stub は objective の戦略の段落を読まない
  ことの確認）。C11 の fixtures・oracle・`check_outcome.py`・driver.py は変えない。
