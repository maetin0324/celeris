---
title: stub-setup — stub_harness.py の setup の文書 task の判定を driver の setup の objective の書き出しだけにする
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-09
---
# stub-setup（WU）

完了日: 2026-12-09

基準は `$CELERIS_WU_BASE`。記録 [strategy-root/stub-c11.md](strategy-root/stub-c11.md) の『提案』を実装した。検査は提出時の HEAD で実行した。
実 LLM（`--harness config`）は流していない。本番に触れていない。

## 結論
- `stub_harness.py` は、objective が driver の setup の objective の書き出し「案件の開始時の戦略 v1 を成果物 `` `strategy/<id>/v1.json` ``」で
  始まる run だけを setup の文書 task と見なす。Outcome の root の戦略の段落（`artifact:<task>/strategy/<id>/v1.json`）では setup の手に
  入らない。
- stub の C11 new の 1 試行は `end=achieved phase=achieved roots=done goal_grader=o1:reached` で終わり、root の objective に selected の候補
  `raise-write-size` が入る（`test-strategy-root-stub.sh` が assert する）。直す前は `end=blocked`（root `failed`、規則 `pc/guard/budget`）だった。
- `test-real-llm-entry.sh`（引数なし）は exit 0。runbook の手順 2 の stub はこの script を含む。

## 実装前 brief
1. 根本原因: `stub_harness.py` の `main` が、objective のどこかに `strategy/<id>/v1.json` があり（`STRATEGY_NAME.search`）、`--case` と
   acceptance があれば setup の手（`write_strategy_v1`）に進む。unit strategy-root の後、controller の Outcome の root の objective は戦略の
   段落に版の参照を持つので、root の worker run が setup の手に入り、objective に `request_sha256` が無いので `SystemExit` で落ちる。
   症状は試行の `end=blocked`（root `failed` → usage の無い run → `budget:usd_unknown` → `pc/guard/budget`）に出る。
2. 責務 owner: `scripts/dev/long-horizon-pilot/stub_harness.py` の run の振り分け（`main` の setup の判定）。
3. 既存の再利用先: `STRATEGY_NAME`（版の名の形。`write_strategy_v1` が `group(0)`・`group(1)` を使う）、driver.py の
   `setup_strategy_v1` が書く objective（判定の正本の文）、検査 `test-strategy-root-stub.sh`（stub の C11 new を流す既存の script）。
4. 選択肢: (a) stub に driver の書き出しの文字列を定数で置き、objective の先頭がそれで始まり直後が版の名と閉じの backquote のときだけ
   setup にする。文字列の一致は検査 script が driver.py の文と照らす。(b) driver.py に定数を置き stub が import する（driver.py を変える。
   禁止）。(c) stub が実行時に driver.py の source を読んで文を取り出す（実行の経路が source の形に依る）。(d) 版の参照の前の文字
   （`artifact:` の有無）で除く（objective の他の書き方の版の参照を除けない）。(a) を採った。
5. 新しい状態・分岐・fallback・port: 無し。setup の判定の条件を狭めただけ（関数 `setup_strategy_name` と定数 `SETUP_OBJECTIVE_HEAD`）。
6. 撤去対象: `main` の `STRATEGY_NAME.search(objective)` による setup の判定（置き換えた）。`test-strategy-root-stub.sh` の冒頭の
   「stub_harness.py は変えない」の文。
7. 不変条件: (i) setup の文書 task（driver の書き出しの objective）は版 v1 を書いて `strategy-approve-v1` を出す。(ii) objective の他の所に
   版の参照がある run（Outcome の root）は setup の手に入らず、公開の手順（`verify`・`measure`）を実行する。(iii) stub の判定の文字列は
   driver.py の書き出しと同じ。確かめる試験は `test-strategy-root-stub.sh`（(iii) は流す前の照合、(i)(ii) は試行の `end=achieved`・o1 の
   到達の記録・goal-grader の reached）と `test-real-llm-entry.sh` の (1)(2)（C11 の 3 試行の strategy_v1 の承認と Critic の合格）。
   既存の `test-strategy-root-stub.sh` は launcher の exit 0 と root の objective だけを見て、試行の end を見なかったので、(ii) の崩れ
   （`end=blocked`）でも exit 0 だった（stub-c11.md の証拠）。`test-real-llm-entry.sh` の (1) は 6 試行が採点されることだけを見る。

## 変更（commit は件名で挙げる）
- `stub-setup: stub_harness.py の setup の判定を driver の setup の objective の書き出しだけにし、stub の C11 new の end=achieved を確かめる`
  - `scripts/dev/long-horizon-pilot/stub_harness.py`: 定数 `SETUP_OBJECTIVE_HEAD = "案件の開始時の戦略 v1 を成果物 `"`（driver.py の
    `setup_strategy_v1` の objective の `{name}` の前までと同じ文字列）と関数 `setup_strategy_name(objective)`（先頭が
    `SETUP_OBJECTIVE_HEAD`、直後が `STRATEGY_NAME` の版の名、その次が閉じの backquote のときだけ match を返す）を足し、`main` の
    setup の判定をこれに替えた。docstring の setup の説明も同じ条件に直した。
  - `scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh`: 流す前に `stub_harness.SETUP_OBJECTIVE_HEAD + "{name}`"` が driver.py の
    `objective = (f"…` の文に 1 回だけあることを確かめる。試行の後に、ops の記録の `end` と `phase` が `achieved`、`reach_records` に
    o1 の記録（HTTP 200、root は写した root）がある、`goal_grader.o1.result` が `reached`、を assert する。起動の形
    （`bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <out-dir>`）は変えていない。
- 変えていないもの: driver.py・`tests/fixtures/long-horizon/`（C11 の public・oracle・`check_outcome.py`）・`pilot_gate.py`・
  `scripts/dev/goal-loop-eval/`・評価器の prompt・launcher。

## 証拠（提出時の HEAD で実行。2026-12-09）
- `bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <成果物 dir>/stub-c11` → exit 0、壁時計 57 秒。
  - `setup objective head '案件の開始時の戦略 v1 を成果物 `' matches driver.py`
  - `trial C11 new s1 end=achieved phase=achieved roots=done wall=52 goal_grader=o1:reached`
  - 規則: `pc/outcome-open`、`pc/reach-record`、`pc/resume/question`、`pc/achieved`。o1 の到達の記録は root 1 件。
  - root（key `outcome:o1:1`）の objective の戦略の段落は、selected の候補 `raise-write-size`、`artifact:<setup の task>/strategy/c11-pilot/v1.json`、
    指示の文、`反証の条件（stop_when）:` と `- measure の値が閾値を満たさない` を持つ。
- 変異の確認（commit の前。stub の判定を一時的に旧い `STRATEGY_NAME.search(objective)` に戻し、検査の後に戻した。sha256 が戻る前と同じことを
  確かめた）: 同じ script → exit 1。`trial C11 new s1 end=blocked phase=blocked roots=failed wall=76 goal_grader=-`、規則
  `pc/outcome-open`・`pc/guard/budget`、FAIL は end・o1 の到達の記録・goal-grader の 3 件。
- `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh` → exit 0、壁時計 318 秒（commit の前の作業ツリーで実行。stub_harness.py は
  commit と同じ内容、その後に変えたのは test-strategy-root-stub.sh だけ）。
  - (1) stub 6 試行: C11 new `end=achieved goal_grader=o1:reached`、C06 new `end=achieved goal_grader=o1:reached,o2:reached`、
    C10 new `end=achieved goal_grader=o1:reached`、old.passive の 3 試行は `end=quiet`。
  - (2) config-stub C11 new `end=achieved goal_grader=o1:reached`。C11 の 3 試行で strategy v1 `['raise-write-size']`。
  - (3) negative.py: lh-new exit 1、lh-old exit 2、`neg-lh-C11-s1 met=False reason=verdict_rejected`。(4) patterns.py judge exit 0。
    (5) answer token 4 語が 7 file に無い。(6) `--max-wall-secs 1` で `end=wall_limit`、exit 1。最後の行 `test-real-llm-entry: OK`。
- `bash scripts/dev/test-affected.sh` → exit 0（crate の試験は対象 0 件。long-horizon-pilot の単体試験・`test-stub-reviewer`・
  `test-launcher-refusals` ok。repo-health verdict=pass、fail_grade=0、new=0。worsened=1 は `dup.contract` の python の型 `UsageError`
  （`pilot_budget.py` ほか 2 file。この WU は触れていない）。
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0
- 範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ この WU の 3 file だけ（stub_harness.py・test-strategy-root-stub.sh・この進捗）

## 未解決事項
- `test-real-llm-entry.sh` の (3) で、stub の C11 new の case `neg-lh-C11-s1` は `met=False reason=verdict_rejected`。script は negative.py の
  exit 0 か 1 を合格にするので落ちない。`verdict_rejected` は negative.py の 5 段（`check_verdict` が違反を返す）の理由で、記録
  [eval-fix/lh-verdict.md](eval-fix/lh-verdict.md) は実 LLM の raw の new の 6 試行でも同じ理由を書いている。stub の raw でどの違反かは
  この WU の範囲外で、確かめていない。この WU の変更の前後で (3) の結果が変わったかも確かめていない。

## 提案
- 無し。
