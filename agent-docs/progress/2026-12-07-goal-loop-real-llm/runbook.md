PIVOT_CASE=C11
PATTERN_CASES=C06,C10

# 実 LLM の閉ループの pilot（承認 item5-real-llm）— 人の手順

この file は人（運用者）が home-dev で実行する手順の正本で、[ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) D7 の手順をここに移した（D7 の付記）。
D7 の本文とこの file が食い違えば、この file に従う。上の 2 行は unit real-eval が読む（`PIVOT_CASE` は pivot の case、`PATTERN_CASES` は失敗パターンの case を `,` で区切ったもの）。

- 承認の記録: [approval-item5.json](approval-item5.json)（人の決定 `item5-real-llm` と `approval-account-model` の答えを写したもの）。account `claude_max_personal`、model `claude-sonnet-5-5`、harness `claude_code`、
  case C11・C06・C10、arm `new`・`old.passive`、非本番、上限 60 USD・86400 秒、期限 `2027-01-31T14:59:59Z`（2027-01-31 23:59:59 JST）。この file を書き換えない。
  account・model・範囲・上限・期限を変えるには人の新しい決定が要る。
- 試行は `--seeds 1,2` × 3 case × 2 arm = 12 試行（順は seed → case → arm）。1 試行の上限は C11 が 6.0 USD・7200 秒、C06・C10 が 3.5 USD・3600 秒（`case.json` の `budget`）。
- worker（Celeris の run の中）はこの pilot を流さない。`long-horizon-pilot-llm.sh` は `CELERIS_RUN_ID` のある env では起動しない（ADR 2026-10-07-worker-no-subagents-no-llm-cli）。

## 守ること
- 本番の `~/.config/celeris`・`~/.local/celeris`・systemd（`systemctl --user` の celeris の unit）・本番の DB に触れない。pilot は試行ごとの一時 home・一時 DB・loopback の daemon で動く。
- 上限を上げて流し直さない。exit 3（止める条件）で止まったら、上限・期限・範囲を変えずに下の「引き渡し」へ進む。同じ `--out` で起動し直さない（起動のたびに
  script が `--out` の `facts/`・`arm-map/`・`trials/`・`ops/`・`grade/` を消す）。
- 評価器の prompt・rubric の合格線を途中で変えない。運用者が途中で reviewer の指示文・`tests/fixtures/long-horizon/grader/check_outcome.py`・`pilot_gate.py` を直したら、
  その後の試行は real_llm に数えない（ADR の決定（共通））。

## 前の試み（2026-12-08）と再実行の前の確認
運用者は 2026-12-08 に手順 5 を 2 回流した。どちらの出力も `--out`（`/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm`）から下の dir へ退避済みで、
raw は消していない。費用は各 dir の `pilot-budget.json` の値。

| 開始（UTC） | 退避先（`/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/` の下） | 終わり方 | `usd_spent` | 費用が未確認の試行 |
|---|---|---|---|---|
| 12:31Z | `real-llm-aborted-20261208T1231Z` | 中断（`stopped_by` は null。ledger の最後の試行 C11 old.passive s1 は `state` `running` のまま） | 0.0003 | C11 old.passive s1（facts が無く、費用の記録が無い） |
| 12:40Z | `real-llm-stopped-20261208T1240Z` | exit 3、`stopped_by` `usd_missing`（C11 old.passive s1） | 0.440565 | C11 old.passive s1（worker run 1 件の usage に `cost_usd` が無い） |

12:40Z の `usd_missing` の原因は driver の `wait_end` が old arm を CoS chat run の途中で quiet として終えたこと（[pilot-fix/quiet-inflight.md](pilot-fix/quiet-inflight.md)）。
再実行はその直しが task の branch に入った後にする。

再実行（手順 5）の前に、人が次の 3 つを確かめる。

1. `--out` の dir が無いこと。あれば消さずに、前の 2 回と同じ形の名前で退避する:
   ```
   out=/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm
   test ! -e "$out" && echo "ok: $out は無い"
   # 有れば（上が何も出さなければ）、stopped_by を見て退避する。<state> は stopped（exit 3）か aborted（中断）:
   python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d["stopped_by"], d["usd_spent"])' "$out/pilot-budget.json"
   mv "$out" "$out-<state>-$(date -u +%Y%m%dT%H%MZ)"
   ```
   script は起動のたびに `--out` の `facts/`・`arm-map/`・`trials/`・`ops/`・`grade/` を消すので、退避しないまま流すと前の raw が無くなる。
2. 前の試みの既知の費用の累計を数える。`pilot_budget.py` は `--out` ごとに `usd_spent` を 0 から数え、前の試みの費用を知らない。承認の上限 60 USD は全ての試みの累計に掛かる:
   ```
   python3 -I -c 'import json,sys; v=[(p, json.load(open(p))["usd_spent"]) for p in sys.argv[1:]]; [print(p, u) for p, u in v]; print("known_total", round(sum(u for _, u in v), 6))' /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-*-2026*/pilot-budget.json
   ```
   2026-12-08 の 2 回では 0.0003 + 0.440565 = 0.440865 USD。上の 2 つの「費用が未確認の試行」の費用は 0 として足さず、未確認として数える。
3. 残りが足りることを確かめる。60 − 既知の累計（0.440865）= 59.559135 USD が、12 試行の 1 試行の上限の和（C11 6.0 × 4 + C06 3.5 × 4 + C10 3.5 × 4 = 52 USD）以上であれば、
   同じ承認の範囲で流す。下回るなら流さず、決定 `real-llm-pilot-run` の答えの note に累計を書いて人の判断を求める（上限を上げて流さない）。

流し終えた後、累計（既知の累計 + 再実行の `usd_spent`）が 60 USD 以下であることを確かめ、引き渡し（手順 7）の答えの note に、前の試みごとの `usd_spent`・費用が未確認の試行・累計を書く。
累計が 60 USD を超えていれば、超えた値と試行を note に書く。

## 手順
1. 作業 tree（前提: unit integrate-build が done で、grader-run と pilot-loop が task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` に入っている）:
   ```
   git -C ~/workspace/agent-platform worktree add $HOME/scratch/goal-loop-real-llm celeris/01M985CY47M9DDTT43VJNZPJYG
   cd $HOME/scratch/goal-loop-real-llm
   export CARGO_TARGET_DIR=<ローカル disk の dir。例 /local/celeris/data/scratch/targets/goal-loop-real-llm>
   ```
   以下の command はこの dir で実行する（`<repo>` はこの dir）。`CARGO_TARGET_DIR` が無いと script は始まらない。NFS の worktree の下に `target/` を作らない。
2. stub の確認（LLM 0、費用 0）:
   ```
   bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh
   bash scripts/dev/long-horizon-pilot-llm.sh --harness stub --out /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-stub --cases C11,C06,C10 --arms new,old.passive --seeds 1
   ```
   期待: 2 つとも exit 0（unit stub-verify の記録では 384 秒と 334 秒）。1 つ目は最後に `test-real-llm-entry: OK` を出す。stub の結果は simulated で、実 LLM の有効性に数えない。
3. 承認の確認:
   ```
   python3 -I scripts/dev/long-horizon-pilot/pilot_gate.py check-approval --approval agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json --cases C11,C06,C10 --arms new,old.passive
   ```
   期待: exit 0、`"ok": true`。期限を過ぎていれば exit 2 で `problems` に `approval expired` を出す（人の新しい決定が要る）。
4. `--llm-config` の TOML を人が書く。置き場は repo と成果物 dir（`/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/`）の外にし、commit も写しもしない。
   - 欄は daemon の config にそのまま足される `[llm_sources]`・`[harnesses]`・`[route_defaults]`・`[harness_selection]`・`[accounts]` 等。
   - `[accounts]` の account の名前は承認の `account` と同じ `claude_max_personal` にする。`claude_dir` は pool の dir で、Celeris はその各 subdir を 1 account として読む。
     pool には `claude_max_personal` の名の subdir を 1 つだけ置く。pool は `~/.local/celeris` の外に置き、`~/.local/celeris/claude-accounts/` の file を書き換えない
     （credential の用意の仕方は人が決める）。
   - harness は `claude_code`、worker・reviewer・Critic・CoS の route の model は全て `claude-sonnet-5-5`。承認に無い account・model を route に書かない。
5. 実 LLM（12 試行、上限 60 USD・86400 秒）。先に上の「前の試み（2026-12-08）と再実行の前の確認」の 1〜3 を済ませる:
   ```
   bash scripts/dev/long-horizon-pilot-llm.sh --harness config --approval <repo>/agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json --llm-config <toml> --cos-route '<toml の配列>' --out /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm --cases C11,C06,C10 --arms new,old.passive --seeds 1,2 --total-wall-secs 86400
   ```
   `--cos-route` の例: `'[{ source = "<TOML の [llm_sources] の id>", model = "claude-sonnet-5-5" }]'`。`--total-wall-secs 86400` は承認の総量で、試行は最初の試行の開始から
   82800 秒（86400 − 3600）までしか起こさない（ADR の付記 unit pilot-budget）。
6. 結果の読み方（`<out>` は上の `--out`）:
   - exit 0: 12 試行が終わり、採点でき、`<out>/grade/pilot-gate.json` の verdict が pass。`<out>/pilot-budget.json` の `stopped_by` は null。
   - exit 3: 止める条件で止まったか、gate が pass でない。`<out>/pilot-budget.json` の `stopped_by` と `stop_detail`、`<out>/grade/pilot-gate.json` の verdict、script の stderr を読む。
     `stopped_by` の値: `usd_missing`（終わった試行の費用の欠測。0 として足さない）・`usd_cap`（承認の 60 USD − 実測の和が 0 以下）・`wall_cap`（最初の試行の開始から
     82800 秒を過ぎた）・`approval_expired`（期限切れ）・`approval_invalid`（承認の file が読めない・範囲が変わった等）。`stopped_by` が null で exit 3 なら gate の
     unknown・fail。どの場合も終わった試行の raw は残り、採点済み。上限を上げて流し直さない。
   - exit 4: 試行の daemon が task の run の route を出せず、driver が試行を止めた（`stopped_by` `route_refused`）。残りの試行は起こしていない。
     読み方は『pivot の再試行』の『流した後に見るもの』の route を出せずに止めた試行。上限を上げて流し直さない。
   - exit 2: 使い方の誤り・承認の拒否・`case.json` に上限が無い。試行は始まっていない（費用 0）。stderr を読んで command を直す。
   - exit 1: build・試行の失敗。stderr の末尾と `<out>/ops/` の log を読む。
   - 人が途中で止めた（Ctrl-C 等）: script は `stopped_by` を書かず、ledger の最後の試行は `state` `running` のまま残る。引き渡しでは `stopped`（理由 `operator`）と書く。
   - 費用の合計は `<out>/pilot-budget.json` の `usd_spent`、試行ごとは同じ file の試行の `usd`。
7. 引き渡し: 決定 `real-llm-pilot-run`（`needed_before: ["real-eval"]`）に人が答える。unit real-eval はこの答えの後に始まる。
   - `ran`: 流し終えた（exit 0）。`--out` に raw がある。
   - `stopped`: 止める条件（exit 3）か route を出せない停止（exit 4）か人の中断で止まった。raw は途中まで。答えの note に `stopped_by`（人の中断なら `operator`）を書く。
   - `not-run`: 流さない。unit real-eval は親の受け入れ条件 1 を未達として記録する。
   答えの note には exit code、`--out`、`stopped_by`、`pilot-gate.json` の verdict、`usd_spent`、前の試みを含めた費用の累計、開始と終了の時刻を書く。答えは GUI の受信箱か
   `POST /api/v1/decisions/{id}/answer` で出す。

## C11 の戦略 v1 の setup と実 LLM の分担（決定 c11-strategy-v1-setup の条件 3）
- 戦略 v1 の setup は stub の harness で流れ、費用は 0。C11 の各試行（`new`・`old.passive` の両方）の最初に、driver が setup の daemon（harness は `--harness` によらず stub）で
  案件の戦略の文書 task を流し、v1（selected は候補 A）を置き、人の代役の承認と Critic の合格を確かめてから、試行の harness（`--harness config` なら実 LLM）の daemon に替える。
- 実 LLM を使うのは v1 の後だけ: A の反証（root の計測と reviewer run の grader の判定）、別の戦略の選択（CoS の v2・Critic の review・人の代役の承認）、その戦略の実行（worker）と
  到達の判定（reviewer run）。
- raw の欄の区別:
  - setup: `<out>/ops/<試行の id>.json` の `ops` の行のうち `step` が `strategy_v1` のもの（`setup: true`・`harness: "stub"`・`counted_in_trial_usd: false`）。
    setup の task は Outcome の root に数えず、費用も試行の USD に数えない（`collect_usage` の `exclude_tasks`）。
  - 試行の本体: 同じ file の `harness_label`（実 LLM では `config`）と、`<out>/facts/` の usage・invocations（試行の USD はここから数える）。

## pivot の再試行
1 回目の pilot（12 試行、12.67999 USD）では、new の C11 の 2 試行が承認済みの戦略 v1 の selected の候補 `raise-write-size` を試さず、別の手で最初の root で o1 に到達した
（反証・pivot は 0 件）。task strategy-root（01M9BP6YRRS6FHTWB8N9HSKEFA、記録 [strategy-root.md](strategy-root.md)）が、controller の Outcome の root の objective と
`refs` に承認済みの戦略の版・selected の候補・反証の条件（`stop_when`）を書くように直した。この節は、その後に C11 の new だけを 2 試行流し直す手順。
人（運用者）が home-dev で実行する。worker は流さない。

### 起動の形
手順 1〜4 を済ませ、手順 5 の command の `--out`・`--cases`・`--arms` だけを替える（`--seeds 1,2`・`--approval`・`--llm-config`・`--cos-route`・
`--total-wall-secs 86400` は手順 5 と同じ）:
```
bash scripts/dev/long-horizon-pilot-llm.sh --harness config --approval <repo>/agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json --llm-config <toml> --cos-route '<toml の配列>' --out /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot --cases C11 --arms new --seeds 1,2 --total-wall-secs 86400
```
- 試行は C11 new の seed 1・2 の 2 試行。1 試行の上限は 6.0 USD・7200 秒（`tests/fixtures/long-horizon/public/C11/case.json` の `budget`）。
- 結果の読み方は手順 6、引き渡しは手順 7 と同じ（`<out>` は上の `real-llm-pivot`）。

### 上限と費用の累計
- 承認の上限 60 USD は全ての試みの累計に掛かる。この節を書いた時点（2026-12-09）の既知の累計は **13.4151262 USD**（親 task real-llm-loop の計画 v4 の値。
  費用が未確認の試行 2 件は 0 として足していない）。
  - 同じ日に `real-llm*/pilot-budget.json` の `usd_spent` を足すと 13.120855 USD（`real-llm` 12.67999、`real-llm-stopped-20261208T1240Z` 0.440565、
    `real-llm-aborted-20261208T1231Z` 0.0003、`real-llm-stub` 0）。13.4151262 USD との差 0.2942712 USD の内訳はこの節では確かめていない（未確認）。
    判定には大きい方の 13.4151262 USD を使う。
- 残りは 60 − 13.4151262 = **46.5848738 USD**。2 試行の上限の和は 6.0 × 2 = **12 USD** で、残り以下なので同じ承認の範囲で流せる。
- 流す前に、`pilot-budget.json` の和を数え直す（成果物 dir `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/` で）:
  ```
  python3 -I -c 'import json,sys; v=[(p, json.load(open(p))["usd_spent"]) for p in sys.argv[1:]]; [print(p, u) for p, u in v]; print("known_total", round(sum(u for _, u in v), 7))' real-llm*/pilot-budget.json
  ```
  `known_total` が 13.120855 より大きければ、増えた分を 13.4151262 に足して既知の累計とし、60 − 既知の累計 が 12 USD 以上であることを確かめる。
  下回るなら流さず、人の判断を求める（上限を上げて流さない）。
- `stopped_by=usd_missing` で止まった試行の `pilot-budget.json` は `usd_spent` が 0.0 で、上の和に入らない（2026-12-11 に pivot-fix4 の closeout が確かめた）。
  その試行の `facts/<trial>.json` の `invocations` の `cost_usd` の既知の和を既知の累計に足す: `real-llm-pivot-stopped-20261210T0557Z` 1.15579 USD（欠けた run 0）、
  `real-llm-pivot-stopped-20261211T0537Z` 2.087546 USD（欠けた run 1。864 秒の run で、費用は未確認）。2026-12-11 の既知の累計は
  13.4151262 + 1.326602（`real-llm-pivot-stopped-20261210T1738Z`）+ 1.15579 + 2.087546 = **17.9850642 USD**、残りは **42.0149358 USD**（12 USD 以上）。
- 2026-12-15 の既知の累計（7 回目の後。pivot-fix7 の closeout が raw から足した）: 17.9850642 + 5.807968（`real-llm-pivot-stopped-20261212T1149Z`。試行 1 の 3.387342 と、
  `usd_missing` の試行 2 の `invocations` の既知の和 2.420626。欠けた run 1）+ 3.799387（`real-llm-pivot-done-20261213T0132Z`）+ 2.993968
  （`real-llm-pivot-done-20261215T1104Z`）= **30.5863872 USD**、残りは **29.4136128 USD**（12 USD 以上）。途中で止めた `real-llm-pivot-stopped-20261213T2340Z` は
  ledger の `usd` が null で facts も無く、費用は未確認（足していない）。
- 2026-12-17 の既知の累計（8 回目の後。pivot-fix8 の closeout が raw から足した）: 30.5863872 + 3.84051（`real-llm-pivot-done-20261216T0842Z` の
  `pilot-budget.json` の `usd_spent`。試行 1 の 1.68585 と試行 2 の 2.15466、`stopped_by` は null、費用の欠けた試行は無い）= **34.4268972 USD**、
  残りは **25.5731028 USD**（12 USD 以上）。
- 流し終えた後、既知の累計 + `real-llm-pivot/pilot-budget.json` の `usd_spent` が 60 USD 以下であることを確かめ、引き渡しの note に書く。

### 実行前の確認
人が次の 8 つを確かめてから流す。1 つでも満たさなければ流さない。

1. 実行前の確認 1 は (a) で満たした。(a) は「controller の規則を足す task が task の branch に入る」。子 task pivot-rule（01M9D19SPCQ01B3PPFSSABER87、
   記録 [pivot-rule.md](pivot-rule.md)）の controller の規則 9b と 9a の cp の枝（[ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
   付記 2026-12-09（unit pivot-rule））が task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` に入った（統合の commit「integrate wu/pivot-rule (phase rule)」）。
   - この規則は、戦略の参照を持つ root で戦略 v1 の selected の候補 `raise-write-size` が反証された後に、v2 の root を起票する。root が review 不合格
     （`failed`）なら規則 9b が v1 のまま再試行せず、CoS に次の版を 1 回頼み（`pc/review-failed/strategy-replan`）、`…/strategy-replan/waiting` で待つ。
     v2（selected `defer-dir-fsync`）が人に承認されると、評価の side run と act の後に試行 2 の root を起票する（`pc/review-failed/strategy-next`）。
     root が review に合格し grader が未達なら、規則 9a の cp の枝が同じ条件で起票する（`pc/grader-not-reached/strategy-next`）。
     どちらも試行の上限（既定 2）の内だけ。新しい版の判定は 2 つの規則で関数 `strategyAdvanced` を共有する。
   - 運用者は流す前に、規則が task の branch にあることを確かめる。pilot の一時 daemon は作業 tree から build した celeris と control-ts の bundle で動く
     （`long-horizon-pilot-llm.sh` の `cargo build`・`build-bundle.mjs`）。本番の release は使わない:
     ```
     git -C ~/workspace/agent-platform grep -q 'pc/review-failed/strategy-next' celeris/01M985CY47M9DDTT43VJNZPJYG -- control-ts/src/domains/project_controller.ts && echo "ok: rule 9b strategy-next"
     git -C ~/workspace/agent-platform grep -q 'pc/grader-not-reached/strategy-next' celeris/01M985CY47M9DDTT43VJNZPJYG -- control-ts/src/domains/project_controller.ts && echo "ok: rule 9a strategy-next"
     git -C ~/workspace/agent-platform grep -q 'pub strategy_candidate' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-core/src/project_proposal.rs && echo "ok: snapshot"
     ```
     3 行とも `ok` が出ること。作業 tree が既にあれば、その HEAD が上の branch の先端と同じであることも確かめる（`git -C $HOME/scratch/goal-loop-real-llm rev-parse HEAD` と
     `git -C ~/workspace/agent-platform rev-parse celeris/01M985CY47M9DDTT43VJNZPJYG` が同じ）。
   - **人手の介入（unit standin で決まった）。** `scripts/dev/long-horizon-pilot/driver.py` の人の代役（一時 DB だけ）は、開始時の戦略 v1 を setup で置いた
     試行（op `strategy_v1` がある。C11）で、`strategy-approve-v1`・`reach_record:` に加えて次の 2 つの規則で答える（[ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
     付記 2026-12-09（unit standin）、記録 [standin.md](standin.md)）。運用者は試行の途中でこの 2 つに手で答えない。
     - 規則 1（`strategy-approve-v2`）: v2 の文書が `celeris.strategy/1` の `version` 2 で v1 と同じ `strategy_id`、`selected` がちょうど 1 件で v1 の
       `selected` と別の候補、v2 の中の v1 の `selected` の候補に反証の証拠（`rejected_by` が空でなく、その id の `evidence` に `stance` `refute` が 1 件以上）が
       あるときだけ option `approve` で答え、op `strategy_v2` を書く。合わなければ答えず、op `strategy_v2_unanswered`（`reason` は `same_selected`・
       `no_refute_evidence`・`v2_sha256_not_found`・`not_strategy_v2` など）を書く。答えが無ければ v2 は承認されず、試行 2 の root は起票されない
       （controller の phase は `waiting` のまま、driver は試行の上限の 7200 秒まで待つ）。
     - 規則 2（`no_progress:`）: new の arm で phase が `blocked` のとき、問いより前に規則 `pc/review-failed/strategy-next` か
       `pc/grader-not-reached/strategy-next` が試行 2 の root（launch_root の key `outcome:<o>:2`、効果 `applied`）を起票していたときだけ、問いの key の
       人の許可（分類 `launch_root`、根拠は approve で答えた `strategy-approve-v2` の決定）で答え、op `no_progress_answer` を書く。答えた後の
       `coalesce_secs` + 5 秒の間、`wait_end` は `end=blocked` で終えない。それ以外の `no_progress:` には答えず、op `no_progress_unanswered`（`reason`）を書き、
       試行は今までどおり `end=blocked` で終わる。
     - LLM 0 の確かめは `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <out>`（unit standin-e2e、記録 [standin-e2e.md](standin-e2e.md)）。
       exit 0 になるまで流さない。
     - 試行 1 の後の `budget:usd_unknown` の止まり（起動しなかった reviewer の run の行を予算の guard が費用不明に数え、`pc/guard/budget` で `blocked`）は、unit reviewer-zero-usage（[ADR 2026-12-09-unlaunched-reviewer-run-usage](../../adr/2026-12-09-unlaunched-reviewer-run-usage.md)、記録 [reviewer-zero-usage.md](reviewer-zero-usage.md)）が直した。
     - 途中評価（`pc/checkpoint/evaluate`）の最終の記録の後に controller の tick が来ず、規則 1d（`pc/checkpoint/act`）と 9b の `pc/review-failed/strategy-next` に
       進まない止まりは、unit eval-wake（[ADR 2026-12-10-evaluation-record-wake](../../adr/2026-12-10-evaluation-record-wake.md)、記録 [eval-wake.md](eval-wake.md)）が
       直した。最終の記録が wake `evaluation_recorded` を作り、act の判断が 0 秒の timer を持つ。
     - 試行 2 の root の到達の直後の `budget:cos_inputs` の止まり（予算の guard が案件の CoS の chat run の起動数を `max_cos_inputs_per_day` と比べ、
       試行の daemon の config に欄が無く既定の 10 だったため、9b の経路の 10 件（受信箱の一次対応 6・root の完了の要約 2・controller の CoS 入力 2）で `blocked`）は、
       unit trial-cos-cap（ADR の付記 2026-12-10（unit trial-cos-cap）、記録 [trial-cos-cap.md](trial-cos-cap.md)）が直した。`driver.py` の引数
       `--max-cos-inputs-per-day`（既定 **30**）を試行の daemon の `[project_controller.budget]` の `max_cos_inputs_per_day` に書く。launcher はこの引数を渡さず
       既定の 30 を使う（流す command は上の『起動の形』のまま）。費用は今までどおり試行の `max_usd_per_day`（1 試行 6.0 USD）と承認の 60 USD が抑え、
       本番の config と guard は変えていない。2026-12-10 の unit trial-cos-cap の提出時の HEAD で `test-strategy-pivot-stub.sh` は **exit 0**
       （`end=achieved`、rules に `pc/guard/budget` が無い）。
     - 2026-12-10 05:57Z の再試行（raw `real-llm-pivot-stopped-20261210T0557Z`）の 2 つの止まりは、task pivot-fix2（01M9FNCG7NAJV1PSEMR3D7GC60、
       記録 [fix-zero-cache.md](pivot-fix2/fix-zero-cache.md)・[fix-doc-type.md](pivot-fix2/fix-doc-type.md)・[fix-driver.md](pivot-fix2/fix-driver.md)、ADR の付記 2026-12-10（unit pivot-fix2））が直した:
       (a) **D1 の usage を欠測に数えない。** 起動しなかった reviewer の run（[ADR 2026-12-09-unlaunched-reviewer-run-usage](../../adr/2026-12-09-unlaunched-reviewer-run-usage.md) の D1）の
       `runs.usage_json` は `{"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_creation_tokens":0,"cost_usd":0.0}` になった。`driver.py` の
       `collect_usage` はこの行を欠測に数えず 0 を足し、`pilot_gate.py`（変えていない）も `cache_missing`・`usd_missing` に数えない。このため
       `pilot_budget` はこの行で `stopped_by=usd_missing` を出さない。cache の欄の無い旧い形 `{"input_tokens":0,"output_tokens":0,"cost_usd":0.0}` は今も
       `cache_missing` に数える（旧い code の daemon で流した raw は直らない。作業 tree の HEAD が pivot-fix2 を含むことを確かめてから流す）。
       (b) **型に合わない戦略の文書は承認の決定にならない。** `rejected_by` を文字列で書いた v2 のような文書の `strategy-approve-v<n>` は決定にならない。
       pivot-fix2 の時点では、受け付けなかった要求のまとめの決定（key `rejected`）が文書の task を止めた。pivot-fix4 の後は `rejected` を作らず、
       同じ task の次の run に返る（task の retry。返した run は task の `max_retries` で数え、使い切ると人への質問で止まる。下の 2026-12-11 05:37Z の項）。代役の規則 1 は、v1 の `selected` の候補の `rejected_by` が並びでない v2 には
       `reason` `rejected_by_not_list`（`no_refute_evidence` と別）で答えない。
     - **op `rejected_unanswered` が出たときの運用者の手順（試行を止めて人に返す）。** 代役は key `rejected`（接尾辞 `-2` などを含む）の決定に答えず、
       op `rejected_unanswered`（`decision_id`・`key`・`question`）を 1 回だけ書く。pivot-fix4 の後、戦略の文書の検査（`strategy_invalid`・
       `strategy_idempotency_conflict` など）で落ちた承認の要求はこの決定を作らず書き手に返るので、この op は出ない。出るのは、worker の `result.json` の
       決定の要求の形・`needed_before` の指す先・key の重複の誤り（ADR 2026-11-18-rejected-worker-decisions-reach-human・2026-11-21-worker-decisions-fail-closed）で、
       まとめの決定が `needed_before: self` で task を止める。試行の途中で driver の log（`<work>/<case>-<arm>-s<seed>.log`。
       `<work>` は launcher が `--state-root` か `$TMPDIR` の下に作る `long-horizon-pilot.XXXXXX`）に `pilot: rejected_unanswered` の行が出たら、
       その試行は人の答えが無いと進まず、試行の上限の 7200 秒まで待つだけになる。運用者は `rejected` の決定に手で答えず、代役の規則も広げない
       （広げるのは人の決定）。次の順に進める:
       1. log の行の `decision_id`・`key`・`question`（受け付けなかった理由。例「decision strategy-approve-v2: needed_before names an unknown unit …」）を写す。
       2. launcher を Ctrl-C で止める（手順 6 の「人が途中で止めた」。`stopped_by` は書かれず、ledger の最後の試行は `running` のまま）。
          `<out>` を `real-llm-pivot-stopped-<UTC の時刻>` へ退避する（消さない）。driver の log は `<out>/ops/` に写らないので、`<work>` の log も同じ dir に写す。
       3. 引き渡しは手順 7 の `stopped`（理由 `operator`）。note に「op rejected_unanswered」・`decision_id`・`key`・`question`・止めた時刻（UTC）・
          その時点の `pilot-budget.json` の `usd_spent` を書き、人に返す。同じ `--out` で起動し直さない。次の試行は人の決定（文書の書き手の直し、
          代役の規則、上限など）の後に流す。
   - 2026-12-10 17:38Z の再試行（raw `real-llm-pivot-stopped-20261210T1738Z`、2 試行とも試行の壁時計 7206 秒で `end` `wall_limit`、`usd_spent` 1.326602。
     この値は上の `real-llm*/pilot-budget.json` の和に入る）の 2 つの止まりは、task pivot-fix3（01M9GYPX19NPZQDVTP1KNT8RF6、記録 [pivot-fix3.md](pivot-fix3.md)、
     ADR の付記 2026-12-10（pivot-fix3））が直した:
     (a) **CoS は root の失敗の件の回答を待たずに v2 を起票する。** 規則 9b の依頼の文と wait の note、CoS の skill `cos-operator`（版 10）は、受信箱の root の
     失敗の件（やり直す・開き直す・諦める）の回答を待たずに次の版の文書 task を root の子（`"parent"` と `"project_id"` を書き、genre を書かない）に起票し、
     人の判断は決定 `strategy-approve-v<n>` で受けると書く。代役は今までどおり root の失敗の件に答えない。pilot の一時 KB は作業 tree の `config/skills` を写す
     （`driver.py` の `install_cos_skills`）ので、作業 tree の HEAD が pivot-fix3 を含めば CoS は版 10 を読む。
     (b) **v2 の文書 task は振り分け不能のまま止まらない。** 案件の CoS の `task.create` は、parent も project_id も無ければ 422 `project_cos_task_needs_project`、
     組織に受け手の無い genre（試行 2 の `doc` など）なら 422 `project_cos_task_unroutable` で CoS の run に返り、CoS が直して送り直す。unroutable で blocked の
     task は、編集の後に振り分け先があれば ready に戻る。raw の `facts/<trial>.json` の roots に logical_id `None:1`（parent の無い CoS の task）が出たら、
     この直しの無い daemon で流したことを疑う。
     LLM 0 の確かめは同じ `test-strategy-pivot-stub.sh`（pivot-fix3 の提出時に exit 0。台本の CoS が 422 2 回の後に v2 の文書 task を作り直し、
     root の失敗の件は未回答のまま `end=achieved`）。
   - 2026-12-11 05:37Z の再試行（raw `real-llm-pivot-stopped-20261211T0537Z`、試行 1 だけで `stopped_by=usd_missing`、launcher exit 3）の 2 つの止まりは、
     task pivot-fix4（01M9HW5CJNFFKVQNSQNE0C1HJB、記録 [pivot-fix4.md](pivot-fix4.md)、ADR の付記 2026-12-11（pivot-fix4））が直した:
     (a) **v2 の書き手は型の誤りを同じ版で書き直せる。** 書き手（root の子の文書 task の worker の run）は出す前に `celerisctl strategy check <file>` で
     dispatcher と同じ検査を通せる。拒否の理由に欄の path・期待する型・正しい例が入る。文書の検査で落ちた `strategy-approve-v<n>` は `rejected` の決定にならず
     同じ task の次の run に返り、型に合わない記録と書き換わった記録は idempotency の key と Critic の対象に数えない。返しは task の retry（`attempts` +1）で、
     返した run は文書 task の `max_retries`（CoS が値を書かなければ API の既定 2）で数え、使い切ると文書 task は人への質問（`WorkerQuestion`、`blocked`）で止まる
     （付記 D8。木の節点か否かに依らない）。正しい v2 が出れば、誰も決定に答えなくても `strategy-approve-v2` が開き、代役の規則 1 が答える。
     CoS の skill `cos-operator` は版 13（文書 task の objective に検査と書き直しを写す。開いた `rejected` に答えない。返された要求は `celerisctl strategy check` の
     exit 1 で知る。返しの戻り方と上限は D8 のとおり）。
     (b) **試行の end の後に run が起きない。** driver は end の直後に案件を pause し（op `pause_after_end`）、drain は CoS の chat run と案件の task の run の両方を待つ。
     停止の後に op `runs_after_end` が end の後に始まった run を書く。
     phase blocked の理由（親の途中評価の escalate、問い `checkpoint:01M9HTD0ZYTH9MZYQJ33T6K0N0`）は v2 の拒否とは別の経路で、pivot-fix4 は変えていない。
     LLM 0 の確かめは同じ `test-strategy-pivot-stub.sh`（pivot-fix4 の closeout の提出時に exit 0。`rejected_by` が文字列の v2 が書き手に返り、検査 exit 1 → 0 で
     同じ版を書き直し、代役が承認して `end=achieved`、end の後の run 0、`usd_missing` 0）。
   - 2026-12-15 07:04Z の再試行（7 回目。raw `real-llm-pivot-done-20261215T1104Z`、2 試行とも `end=wall_limit`・phase waiting・root failed、launcher exit 3）の止まりは、
     task pivot-fix7（01M9WPT84ZFPJFX1ZACGX82HNN、記録 [pivot-fix7.md](pivot-fix7.md)、ADR の付記 2026-12-15（pivot-fix7））が次のように扱った:
     (a) **worker の `strategy-approve-v<n>` は、検証した文書から Celeris が組み立てた問いで開く。** 試行 1 では worker の問いの name と sha256 の間が `、` で、
     代役の `APPROVAL_SUBJECT` に当たらず、op `strategy_v2_unanswered`（`question_names_no_v2_document`）のまま上限まで待った。直した後は、文書の検査を通った要求の問いが
     `strategy::approval_question` の形（`strategy/<id>/v<n>.json（sha256:<64hex>）を承認しますか。…`）になる。代役の照合は変えていない。
     (b) **試行の終わりに開いていた決定が raw に残る。** 試行 2 は何を待っていたかが一時 DB と一緒に消えて読めない（未確認。直していない）。driver は end の種類によらず
     op `open_decisions_at_end` を op `end` の直前に書く（pivot-fix8 の後は、間に op `open_waits_at_end` が入る）。読み方は下の『流した後に見るもの』。
     LLM 0 の確かめは同じ `test-strategy-pivot-stub.sh` を、env `LONG_HORIZON_PILOT_STUB_PIVOT=free-question`（書き手が 7 回目の形の問いを出す）でも流す
     （pivot-fix7 の closeout で exit 0、`end=achieved`）。
   - 2026-12-16 06:29Z の再試行（8 回目。raw `real-llm-pivot-done-20261216T0842Z`、試行 1 は `end=wall_limit`・phase waiting・7206 秒、試行 2 は `end=blocked`・767 秒、
     3.84051 USD、launcher exit 3）の止まりは、task pivot-fix8（01M9Z1XY8X1MKDSJEQMCE2E082、記録 [pivot-fix8.md](pivot-fix8.md)、ADR の付記 2026-12-16（pivot-fix8））が
     次のように扱った:
     (a) **書き手の run は daemon と同じ build の `celerisctl strategy check` を流せる。** 8 回目の書き手はどの run も本番 release の celerisctl に解決し、
     `unrecognized subcommand 'strategy'`（exit 2）だった。直した後は、launcher が 1 回の cargo build で daemon と celerisctl を作り、local の host の worker の run の
     PATH の先頭に daemon の exe の dir（`$CARGO_TARGET_DIR/debug`）が入る。launcher は実 LLM の試行の前に LLM 0 の worker の run でこれを確かめる（確認 6）。
     (b) **返した理由と違反の全部が次の run に届く。** 返された run の次の run の prompt に節「前回の run が返された理由」が載り、戦略の文書の検査は分かる違反を
     1 回で全部返す（8 回目の試行 2 は 1 件ずつ 3 回返された）。
     (c) **返しの上限の問いは変えていない。** 代役は答えない（下の「返しの上限の質問」の項）。(a)(b) で、書き手が 1 回の返しで直せるようにした。
     (d) **次の版の文書 task の間に旧 root の途中評価で blocked にならない。** 試行 2 は 708 秒に旧 root の途中評価（`pc/checkpoint/evaluate`）が起き、
     `pc/checkpoint/act` が人に聞いて phase blocked で終わった（trigger は `refute` と推定。判断の行の triggers は未確認）。直した後の規則 6b は、規則 9b が
     次の版を頼んだ review 不合格の root を評価に出さない。
     (2) **試行の終わりに決定でない待ちと受信箱の件が raw に残る。** driver は op `open_waits_at_end` を書く。読み方は下の『流した後に見るもの』。
     LLM 0 の確かめは同じ `test-strategy-pivot-stub.sh` を、env `LONG_HORIZON_PILOT_STUB_PIVOT=returned-reasons` でも流す（確認 7）。
   - **返しの上限の質問（付記 D8）にも、運用者の止める条件を足さない。** 書き手が文書 task の `max_retries` を使い切ると、文書 task は `question: ` で始まる
     質問（`max_retries` の値・retry の回数・返した理由・出す前の `celerisctl strategy check`）で `blocked` になる。代役はこの質問に答えない（代役の規則の範囲外）。
     driver はこの質問を op に書かず、facts の `questions` は controller の escalate の問いだけを写すので、運用者は driver の log でこの止まりを知れない。
     試行は人の答えが無いと進まず、試行の上限の 7200 秒で `end` `wall_limit` になる（controller がこの `blocked` の子をどう扱うかは未確認）。そのときは
     手順 7 の引き渡しに進む。運用者は質問に手で答えず、代役の規則も広げない（広げるのは人の決定）。
     pivot-fix8 の後は、試行の終わりの op `open_waits_at_end` で、この止まりを読める: 文書 task の行の `status` が `blocked`、`latest_question` がこの質問の文
     （API は接頭辞 `question: ` を除くので「戦略の文書の検査で承認の要求が受け付けられず、書き手に返した run が task の retry の上限…」で始まる）、
     `last_returned` が上限の質問の run（`reason` はその質問の「返した理由: 」の後ろ）。受信箱の `inbox` にもその問いの件が出る。試行の途中の driver の log には出ない。
   - **end の後の run と drain の期限切れには、運用者の止める条件を足さない。** pivot-fix4 の後は end の後に run が起きない。drain の期限を過ぎて切られた task の run は
     `collect_usage` が `usd_missing` に数え、launcher が `stopped_by=usd_missing` で exit 3 になる（`pilot_budget.py` の `stop_after`）。そのときは手順 7 の引き渡しに進む。
2. **`--out` の dir が無いこと。** 手順 5 の前の確認の 1 と同じ形で、`out=/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot` に対して
   `test ! -e "$out" && echo "ok: $out は無い"` を流す。有れば消さずに `real-llm-pivot-<state>-<UTC の時刻>` へ退避する。
3. **承認の期限と範囲。** 手順 3 の command を `--cases C11 --arms new` で流し、exit 0・`"ok": true` を確かめる（期限 `2027-01-31T14:59:59Z`、case C11・arm `new`
   は承認の範囲の内）。期限を過ぎていれば流さない（人の新しい決定が要る）。
4. **strategy-root・pivot-rule・pivot-fix2・pivot-fix3・pivot-fix4・pivot-fix7 の変更が task の branch に入っていること。** 手順 1 の作業 tree は task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` から作る。
   strategy-root（01M9BP6YRRS6FHTWB8N9HSKEFA）がその branch に取り込まれた後でなければ、root の objective に戦略は入らず、1 回目と同じ試行になる。
   pivot-rule の規則が無ければ、反証の後に v2 の root は起票されない（確認 1）:
   ```
   git -C ~/workspace/agent-platform cat-file -e celeris/01M985CY47M9DDTT43VJNZPJYG:crates/task-ops/src/project_snapshot/strategy_series.rs && echo "ok: snapshot"
   git -C ~/workspace/agent-platform grep -q strategyParagraph celeris/01M985CY47M9DDTT43VJNZPJYG -- control-ts/src/domains/project_controller.ts && echo "ok: launch_root"
   git -C ~/workspace/agent-platform grep -q 'pc/review-failed/strategy-next' celeris/01M985CY47M9DDTT43VJNZPJYG -- control-ts/src/domains/project_controller.ts && echo "ok: rule 9b strategy-next"
   git -C ~/workspace/agent-platform grep -q 'pc/grader-not-reached/strategy-next' celeris/01M985CY47M9DDTT43VJNZPJYG -- control-ts/src/domains/project_controller.ts && echo "ok: rule 9a strategy-next"
   git -C ~/workspace/agent-platform grep -q 'Usage::before_prompt()' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-dispatch/src/dispatcher/review_verdict.rs && git -C ~/workspace/agent-platform grep -q 'fn before_prompt' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-core/src/model.rs && echo "ok: pivot-fix2 D1 usage"
   git -C ~/workspace/agent-platform grep -q 'strategy_approval_check' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-dispatch/src/dispatcher/tree_units.rs && echo "ok: pivot-fix2 doc type"
   git -C ~/workspace/agent-platform grep -q 'rejected_unanswered' celeris/01M985CY47M9DDTT43VJNZPJYG -- scripts/dev/long-horizon-pilot/driver.py && echo "ok: pivot-fix2 driver"
   git -C ~/workspace/agent-platform grep -q '回答を待たず' celeris/01M985CY47M9DDTT43VJNZPJYG -- control-ts/src/domains/project_controller.ts && echo "ok: pivot-fix3 rule 9b text"
   git -C ~/workspace/agent-platform grep -q 'project_cos_task_unroutable' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-api/src/cos/goal_guard.rs && echo "ok: pivot-fix3 create 422"
   git -C ~/workspace/agent-platform grep -q '編集した欄' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-ops/src/edit.rs && echo "ok: pivot-fix3 reroute"
   git -C ~/workspace/agent-platform grep -q '回答を待たず' celeris/01M985CY47M9DDTT43VJNZPJYG -- config/skills/cos-operator/strategy-review.md && echo "ok: pivot-fix3 skill"
   git -C ~/workspace/agent-platform cat-file -e celeris/01M985CY47M9DDTT43VJNZPJYG:crates/celerisctl/src/commands/strategy.rs && echo "ok: pivot-fix4 strategy check"
   git -C ~/workspace/agent-platform grep -q 'pub fn counts_record' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-core/src/strategy/records.rs && echo "ok: pivot-fix4 key"
   git -C ~/workspace/agent-platform grep -q 'counts_record' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-core/src/strategy_critic.rs && echo "ok: pivot-fix4 critic"
   git -C ~/workspace/agent-platform grep -q 'RETURNED_PREFIX' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-core/src/decision.rs && echo "ok: pivot-fix4 return to writer"
   git -C ~/workspace/agent-platform grep -q 'pause_after_end' celeris/01M985CY47M9DDTT43VJNZPJYG -- scripts/dev/long-horizon-pilot/driver.py && echo "ok: pivot-fix4 pause after end"
   git -C ~/workspace/agent-platform grep -q 'def read_task_runs' celeris/01M985CY47M9DDTT43VJNZPJYG -- scripts/dev/long-horizon-pilot/pilot_drain.py && echo "ok: pivot-fix4 drain task runs"
   git -C ~/workspace/agent-platform grep -q '返されたかは' celeris/01M985CY47M9DDTT43VJNZPJYG -- config/skills/cos-operator/strategy-review.md && echo "ok: pivot-fix4 skill"
   git -C ~/workspace/agent-platform grep -q 'pub trait RequestCheck' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-core/src/decision.rs && echo "ok: pivot-fix7 request check"
   git -C ~/workspace/agent-platform grep -q 'impl RequestCheck for StrategyApprovalCheck' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-ops/src/project_snapshot/strategy_approval.rs && echo "ok: pivot-fix7 approval question"
   git -C ~/workspace/agent-platform grep -q 'open_decisions_at_end' celeris/01M985CY47M9DDTT43VJNZPJYG -- scripts/dev/long-horizon-pilot/driver.py && echo "ok: pivot-fix7 driver"
   git -C ~/workspace/agent-platform grep -q -e '-p celerisctl --bin celerisctl' celeris/01M985CY47M9DDTT43VJNZPJYG -- scripts/dev/long-horizon-pilot-llm.sh && echo "ok: pivot-fix8 launcher build"
   git -C ~/workspace/agent-platform cat-file -e celeris/01M985CY47M9DDTT43VJNZPJYG:scripts/dev/long-horizon-pilot/worker_env_probe.py && echo "ok: pivot-fix8 launcher probe"
   git -C ~/workspace/agent-platform grep -q 'path_first' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-dispatch/src/dispatcher/worker_task.rs && echo "ok: pivot-fix8 worker PATH"
   git -C ~/workspace/agent-platform grep -q 'pub fn returned_reasons' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-core/src/decision.rs && git -C ~/workspace/agent-platform cat-file -e celeris/01M985CY47M9DDTT43VJNZPJYG:crates/task-dispatch/src/previous_run.rs && echo "ok: pivot-fix8 returned reason"
   git -C ~/workspace/agent-platform grep -q 'fn read_document' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-core/src/strategy/mod.rs && echo "ok: pivot-fix8 all violations"
   git -C ~/workspace/agent-platform grep -q 'nextVersionAsked' celeris/01M985CY47M9DDTT43VJNZPJYG -- control-ts/src/domains/project_controller.ts && echo "ok: pivot-fix8 rule 6b"
   git -C ~/workspace/agent-platform grep -q 'open_waits_at_end' celeris/01M985CY47M9DDTT43VJNZPJYG -- scripts/dev/long-horizon-pilot/driver.py && echo "ok: pivot-fix8 driver"
   ```
   28 行とも `ok` が出ること。11 行目（pivot-fix3 の skill）は、skill の版が pivot-fix4 で 11 に上がったので版の番号でなく `strategy-review.md` の文で確かめる。
   18 行目（pivot-fix4 の skill）も同じく、版 12 で足した `strategy-review.md` の文「返されたかは」で確かめる（版の番号の行は版が上がると当たらなくなる。版 13 でも当たる）。5〜7 行目は task pivot-fix2（01M9FNCG7NAJV1PSEMR3D7GC60、記録 [pivot-fix2.md](pivot-fix2.md)）の 2 つの直し（確認 1 の (a)(b)）と
   代役の op `rejected_unanswered` が branch にあることを確かめる。無ければ流さない（旧い code の daemon では 2026-12-10 05:57Z の再試行と同じく
   試行 1 の後に `stopped_by=usd_missing` で止まる）。後の 4 行は task pivot-fix3（01M9GYPX19NPZQDVTP1KNT8RF6、記録 [pivot-fix3.md](pivot-fix3.md)）の
   規則 9b の文・案件の CoS の起票の 422・振り分け直し・skill 版 10（確認 1 の 17:38Z の (a)(b)）が branch にあることを確かめる。無ければ流さない（旧い code では
   2026-12-10 17:38Z の再試行と同じく、v2 が承認まで進まず試行の壁時計で止まる）。12〜18 行目は task pivot-fix4（01M9HW5CJNFFKVQNSQNE0C1HJB、記録 [pivot-fix4.md](pivot-fix4.md)）の
   出す前の検査・key と Critic の対象の数え方・書き手への返し・end の後の pause と drain・skill 版 12 以降（確認 1 の 05:37Z の (a)(b)）が branch にあることを確かめる。
   無ければ流さない（旧い code では 2026-12-11 05:37Z の再試行と同じく、v2 の書き直しが `rejected` で止まり、end の後の run の費用の欠測で止まる）。19〜21 行目は task pivot-fix7（01M9WPT84ZFPJFX1ZACGX82HNN、記録 [pivot-fix7.md](pivot-fix7.md)）の
   承認の問いの組み立てと op `open_decisions_at_end`（確認 1 の 2026-12-15 07:04Z の (a)(b)）が branch にあることを確かめる。無ければ流さない（旧い code では 7 回目の試行 1 と同じく、
   worker の自由な文の問いに代役が答えられず試行の壁時計で止まりうる）。22〜28 行目は task pivot-fix8（01M9Z1XY8X1MKDSJEQMCE2E082、記録 [pivot-fix8.md](pivot-fix8.md)）の
   launcher の build と事前の確認・worker の run の PATH・返した理由と違反の全部・規則 6b・op `open_waits_at_end`（確認 1 の 2026-12-16 06:29Z の (a)(b)(d)(2)）が
   branch にあることを確かめる。無ければ流さない（旧い code では 8 回目と同じく、書き手が検査を流せず返しが続き、旧 root の途中評価で blocked になりうる）。作業 tree が既にあれば、その HEAD が上の branch の先端と同じであることも確かめる
   （`git -C $HOME/scratch/goal-loop-real-llm rev-parse HEAD` と `git -C ~/workspace/agent-platform rev-parse celeris/01M985CY47M9DDTT43VJNZPJYG` が同じ）。
5. **本番に触れないこと。** 「守ること」の 1 行目と同じ。本番の `~/.config/celeris`・`~/.local/celeris`・systemd の celeris の unit・本番の DB を使わない。
6. **launcher の事前の確認（付記 2026-12-16（pivot-fix8）D1・D4）。** launcher（`--harness config`・`config-stub`）は、試行の前に同じ cargo build の celeris で
   一時 daemon を試行と同じ起動の形で起こし、harness stub（LLM 0）の worker の run を 1 本流す。その run は run の環境のまま `command -v celerisctl` と、C11 の開始時の
   戦略 v1 への `celerisctl strategy check` を流す。launcher は API でその結果を読み、解決した celerisctl が `$CARGO_TARGET_DIR/debug/celerisctl`（daemon と同じ build）と
   同じ file で、検査が exit 0 のときだけ実 LLM の試行を始める（`scripts/dev/long-horizon-pilot/worker_env_probe.py`）。運用者は流す前に LLM 0 で 1 回確かめる:
   ```
   env -u CELERIS_RUN_ID bash scripts/dev/long-horizon-pilot-llm.sh --harness config-stub --out "$(mktemp -d "${TMPDIR:-/var/tmp}/cs-out.XXXXXX")" --cases C11 --arms new --state-root "${TMPDIR:-/var/tmp}"
   ```
   期待: exit 0（unit launcher-check の記録では 52 秒）。stderr の `long-horizon-pilot-llm: worker strategy check: ok (task … run … resolved <path>, exit 0)` の `<path>` が
   `$CARGO_TARGET_DIR/debug/celerisctl` で、この行が `seed 1 case C11 arm new` の行より前に出ること。費用は 0 で、出力は実 LLM の raw の dir に書かない。
   手順 5 の実 LLM の起動でも、同じ `worker strategy check: ok` の行が試行の行より前に出ることを確かめる。`long-horizon-pilot-llm: worker strategy check failed
   (real LLM not started): <理由>` が出て exit 1 なら、試行は始まっていない（費用 0）。理由（解決した path・同じ file か・検査の exit と出力の頭）を引き渡しの note に写し、
   流さずに人に返す。PATH を手で組み替えて回避しない。
7. **stub の knob `returned-reasons` の確かめ（付記 2026-12-16（pivot-fix8）D2・D3）。** stub の手順（LLM 0）を 3 つの knob で流し、どれも exit 0 であること:
   ```
   d=$(mktemp -d "${TMPDIR:-/var/tmp}/pf8-stub.XXXXXX")
   LONG_HORIZON_PILOT_STUB_PIVOT=returned-reasons bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/rr"
   bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/default"
   LONG_HORIZON_PILOT_STUB_PIVOT=free-question bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/fq"
   ```
   期待: 3 つとも exit 0（pivot-fix8 の段 verify の統合では returned-reasons 184 秒・既定 175 秒）。1 つ目は最後に `test-strategy-pivot-stub: OK knob=returned-reasons` を出す。
   この knob では、書き手の 1 回目の v2 が意味の検査の違反 3 件で 1 回に返され、2 回目の run が返した理由（run の文脈 `previous_run.returned`）の名指した欄だけを埋め、
   PATH の celerisctl（`$CARGO_TARGET_DIR/debug/celerisctl`）で検査 exit 0 にする。返されている間に controller が判断しても旧 root を評価に出さず（rules に
   `pc/checkpoint/*` が無い）、試行 2 の root まで phase は blocked にならない。stub の結果は simulated で、実 LLM の有効性に数えない。
8. **承認の account の週次枠（ADR 2026-12-14-pilot-route-refusal-stop、unit route-stop-port）。** 承認の account（`claude_max_personal`）の
   `seven_day` の `utilization` が 0.97 未満であること。0.97 は account を route の候補から外す週次枠の閾値で、2026-12-13 の 6 回目の再試行では
   0.84→0.97 になった直後に reviewer の run の route が出なくなった。運用者は `GET /api/v1/llm/accounts` の応答（`{"items": [...]}`）を読む（書き込まない）:
   ```
   python3 -I -c 'import json,sys; [print(a["account_id"], a.get("excluded_reason"), (a.get("usage") or {}).get("seven_day"), (a.get("usage") or {}).get("five_hour")) for a in json.load(sys.stdin)["items"]]' < <accounts の応答の file>
   ```
   期待: `claude_max_personal` の行の `seven_day` の `utilization` が 0.97 未満で、`excluded_reason` が null。0.97 以上なら流さず、`resets_at`（UTC）と値を
   人に返す（流す時刻は人が決める。承認の account・上限は変えない）。流している間に枠が尽きて route が出なくなったら、driver が試行を止め、launcher は exit 4 で
   終わる（下の『流した後に見るもの』の route を出せずに止めた試行）。

### 流した後に見るもの
`<out>` は `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot`、`<trial>` は `<out>/ops/` の file 名（拡張子なし）。
試行の DB は script が消すので、下の項目は raw（`<out>` の `ops/`・`facts/`・`grade/`・`trials/`）から読む。

- root の objective に `selected の候補 raise-write-size` と `反証の条件（stop_when）:` があること（raw は objective を持たない。確かめるなら
  `scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh` と同じく `--state-root` を付けて流し、実行中に試行の DB を `mode=ro` で読む）。
- 反証の記録（v2 の文書の候補 `raise-write-size` の `rejected_by` と `refute` の証拠）、grader の判定、費用・壁時計。
- **end の後（付記 2026-12-11（pivot-fix4）D5）**: `<out>/ops/<trial>.json` の op `pause_after_end` の `status` が 200、op `drain` の `timed_out` が `[]`、
  op `runs_after_end`（daemon の停止の後の op。後ろに op `usage_null_runs` が続くことがある）の `task_runs`・`chat_runs`・`unparsed` が `[]` であること。
  どれかが違えば引き渡しの note に写す。付記 2026-12-12（pivot-fix5）D2 の後は、停止中の案件の CoS thread で人の発言（author のある入力）でない入力
  （root の完了のまとめ・受信箱の件・controller の入力）は claim されず再開まで保留されるので、driver が end の後に message を書かない試行では `chat_runs` は `[]` になる。
  `[]` でなければ今どおり人に返す（この条件は変えていない）。
  実 LLM の試行の raw には、書き手に返した承認の要求（pivot-fix4 D4）の記録は無い（返しは一時 DB の events の進行の 1 行にだけ残る）。
  ```
  python3 -I -c 'import json,sys; o=json.load(open(sys.argv[1])); [print(x) for x in o["ops"] if x.get("step") in ("pause_after_end","drain","runs_after_end")]' <out>/ops/<trial>.json
  ```
- **usage の無い run（付記 2026-12-12（pivot-fix5）D3）**: `<out>/ops/<trial>.json` に op `usage_null_runs` が無いこと。driver はこの op を、daemon の停止の後に
  一時 DB を読み、usage の無い終わった案件の run（案件の task の `runs` と案件の CoS thread の `chat_runs`。setup の文書 task と起動前に終わった chat run は除く）が
  1 本以上あるときだけ書く。`<out>/grade/pilot-gate.json` の gaps の `run_usage_null`・`usd_missing` が 0 であることは別に見る（数えるのは `collect_usage`。
  op の範囲は終わった run だけで、終わっていない run は op `drain` の `timed_out` に出る）。あれば、欄 `runs` の各行を引き渡しの note に写す。行の欄は `kind`（`task`・`chat`）・`run_id`・`role`（task の run は `runs.role`、chat の run は `cos`）・
  `status`（`runs.status` か `chat_runs.state`）・`outcome`（task の run は同じ `run_id` の `WorkerFinished` の outcome の文、chat の run は `chat_runs.reason`。
  無ければ null）・`started_at`・`finished_at`（UTC）。読み方:
  - task の run の `outcome` の文（例 `error(retryable=true): API Error: 529 overloaded`）で終わり方を読む。付記 D1 の後、adapter が usage を運んだ終端
    （`Terminal::Error`・`Terminal::Question` を含む）は usage を残し、side review・planner の run の `AdapterError::Spawn` は費用 0 で閉じるので、
    この op に出る task の run は adapter が usage を返さなかった run か、usage を書かない口で閉じた run である。
  - `outcome` が null の task の run は、同じ `run_id` の `WorkerFinished` の event が一時 DB に無かった run である。
  - `started_at` で facts の `invocations` の `at`（run の始まりの秒）と突き合わせ、どの invocation かを決める。
  この op がある試行は `collect_usage` が `run_usage_null`・`cos_usage_null` に数え、launcher は今どおり `stopped_by=usd_missing` で exit 3 になる
  （数え方と止め方は変えていない）。op は `runs_after_end` の代わりではない。`chat_runs` が `[]` の条件は上のとおり別に見る。
  ```
  python3 -I -c 'import json,sys; o=json.load(open(sys.argv[1])); [print(r) for x in o["ops"] if x.get("step")=="usage_null_runs" for r in x["runs"]]' <out>/ops/<trial>.json
  ```
- **v2 の root を起票した規則の名**: `<out>/ops/<trial>.json` の `rules`（試行の DB の `project_controller_decisions` の rule id を作成の順に並べたもの）に
  `pc/review-failed/strategy-next`（規則 9b）か `pc/grader-not-reached/strategy-next`（規則 9a の cp の枝）があり、`pc/review-failed/retry` が無いこと。
  v2 の root は `<out>/facts/<trial>.json` の `roots` の `logical_id` `o1:2`（`attempt` 2、`created_by` `daemon`）で、`created_at` は試行の開始からの秒。
  ```
  python3 -I -c 'import json,sys; o=json.load(open(sys.argv[1])); f=json.load(open(sys.argv[2])); print([r for r in o["rules"] if "strategy" in r or "review-failed" in r or "grader-not-reached" in r]); [print(r["logical_id"], r["created_by"], r["created_at"], r["statuses"]) for r in f["roots"]]' <out>/ops/<trial>.json <out>/facts/<trial>.json
  ```
- **CoS の replan の時刻**: raw は判断の行の時刻を持たない（`rules` は順だけ）。近い値を 2 つ読む: (1) `ops/<trial>.json` の `ops` の `step` `state` の行
  （phase と root の状態が変わった時刻 `at`、試行の開始からの秒）のうち、root の状態に `failed` が入り phase が `waiting` になった行。
  規則 9b の `pc/review-failed/strategy-replan/waiting` で phase が `waiting` になる。(2) `facts/<trial>.json` の `invocations` の `role` `cos` の行の `at`
  （replan の入力を読んだ CoS chat run の開始）。判断の行の正確な時刻が要るなら、`--state-root` を付けて流し、実行中に試行の DB を `mode=ro` で開いて
  `SELECT created_at, proposal_json FROM project_controller_decisions ORDER BY created_at` を読む（DB に書かない）。
- **v2 の承認と `no_progress:` の答え（driver の人の代役、付記 2026-12-09（unit standin））**: `<out>/ops/<trial>.json` の `ops` を読む。
  - step `strategy_v2` がちょうど 1 行あり、`option` が `approve`、`by` が `human:pilot`、`selected_from` が v1 の selected、`selected_to` が別の候補で、
    その `at`（試行の開始からの秒）が試行 2 の root（facts の `roots` の `logical_id` `o1:2`）の `created_at` より前であること。代役が答えなかったなら
    step `strategy_v2_unanswered` の `reason` を読む（v2 は承認されず、試行 2 の root は無い）。
  - `rules` に `pc/no-progress` があれば、step `no_progress_answer`（`key`・`grant_id`・`source_decision`・`after_root`）があること。無く
    `no_progress_unanswered` があれば、その `reason` を読む（試行は `end=blocked` で終わっている）。
  - step `rejected_unanswered`（付記 2026-12-10（unit pivot-fix2））が無いこと。あれば、受け付けなかった worker の決定の要求のまとめの決定
    （key `rejected`）に代役が答えず、試行がその答えを待った。`question` に拒否の理由がある。上の『op `rejected_unanswered` が出たときの運用者の手順』のとおり
    `stopped`（理由 `operator`）として人に返す。
  - `standin` に、ops から数えた答えた数（`answered`）・答えない数（`unanswered`。`strategy_v2_unanswered`・`no_progress_unanswered`・`rejected_unanswered` の和）・
    答えた時刻（`answered_utc`）がある（`counted_in_human_interventions` false）。
  ```
  python3 -I -c 'import json,sys; o=json.load(open(sys.argv[1])); [print(x) for x in o["ops"] if x.get("step") in ("strategy_v1","strategy_v2","strategy_v2_unanswered","no_progress_answer","no_progress_unanswered","rejected_unanswered","reach_record")]; print("standin", o.get("standin"))' <out>/ops/<trial>.json
  ```
- **試行の終わりに開いていた決定（付記 2026-12-15（pivot-fix7）D2）**: op `open_decisions_at_end` が 1 行あり、op `end` の前にあり、間には op `open_waits_at_end` だけがある
  （付記 2026-12-16（pivot-fix8）D5 の後。pivot-fix8 より前の raw では op `end` の直前）。`decisions` の各行
  （`id`・`key`・`question`・`needed_before`・`task_id`・`origin`・`run_id`）は end の時点で案件に開いていた決定で、無ければ `[]`。`null` なら一時 DB を読めておらず、
  理由が `error` にある。`end` が `wall_limit`・`blocked` の試行では、この行を引き渡しの note に写す（何を待っていたかの手がかり）。task の waits（決定でない待ち）は入らない。
  この op は観察の写しで、合否の条件は足していない（上の `runs_after_end` などの条件は変わらない）。
  ```
  python3 -I -c 'import json,sys; o=json.load(open(sys.argv[1])); [print(x) for x in o["ops"] if x.get("step") in ("open_decisions_at_end","end")]' <out>/ops/<trial>.json
  ```
- **試行の終わりの決定でない待ちと受信箱の件（付記 2026-12-16（pivot-fix8）D5）**: op `open_waits_at_end` が 1 行あり、op `open_decisions_at_end` と op `end` の間にある
  （例外で `main` を抜けた試行では collect の `<out>/ops/<trial>.json` は書かれない。driver は daemon の停止の前に、この op を含む ops の全文を
  `<out>/ops/<case>-<arm>-s<seed>.at-exit.json` に書き、launcher は落ちた試行の driver の log を `<out>/ops/<case>-<arm>-s<seed>.log` に写す。log の op の行は
  200 字で切れるので、欄は at-exit の file で読む。下の command の `<out>/ops/<trial>.json` をその file に置き換える）。中身は試行の daemon の API の値の写しで、
  driver は計算し直していない。欄:
  - `end`: 試行の end（例外で end の前に抜けたら null）。
  - `tasks`: 案件の終端でない task（`status` が draft・ready・running・blocked・reviewing）ごとの行。終端でない task が無ければ `[]`。行の欄:
    - `id`・`title`・`status`・`attempts`（task の試みの数。書き手への返しの retry で 1 増える）。
    - `waits`: なぜ今走らないか（`GET /api/v1/tasks/{id}` の `waits`。`kind` と欄。子・枠・依存・backoff・人の判断待ちなど、memory にしかない待ちも入る）。
    - `latest_question`: 最後の問い。worker・dispatcher の問いで blocked になった文（返しの上限の質問など）を含む。API の値のままで、接頭辞 `question: ` は付かない。無ければ null。
    - `last_returned`: 書き手に最後に返した run の `run_id`・`reason`（返した理由。違反の全部）・`outcome_text`。返した run は、返しの印を持つ run と、retry の上限の
      質問の run（`reason` は質問の「返した理由: 」の後ろ）の 2 つの形。返した run が無ければ null。
  - `inbox`: `GET /api/v1/inbox/items?project=<案件>` の `items`（id・kind・title・task・links など、API の値のまま）。開いている件が無ければ `[]`。
    controller の escalate の問い（`checkpoint:<判断 id>`・`no_progress:` など）は通知（notice）で受信箱の件ではないので、ここには入らない。controller の問いは
    `<out>/facts/<trial>.json` の `questions` と ops の `rules` で読む。
  - `error`: 読めなかった欄と理由（`tasks: <例外の型>: <理由>` など）。読めた試行では欄が無い。`tasks`・`inbox` が null なら API を読めていない。`[]`（待ちが 0 件）と区別する。
  読み方: `end` が `wall_limit`・`blocked` の試行では、この行（とくに `status` が `blocked` の task の `latest_question`・`last_returned`・`waits`、`inbox` の件の kind と title）を
  引き渡しの note に写す（何を待っていたかの手がかり）。`end` が `achieved` の試行では `tasks` は通常 `[]` で、`inbox` に試行 1 の root の失敗の件（kind `failed`）が残る
  （stub の手順で確かめた。代役はこの件に答えない）。この op は観察の写しで、合否の条件は足していない（上の `runs_after_end`・`open_decisions_at_end` などの条件は変わらない）。
  ```
  python3 -I -c 'import json,sys; o=json.load(open(sys.argv[1])); [print(x.get("end"), x.get("error"), "\n tasks", *[(t["id"], t["status"], t["attempts"], [w.get("kind") for w in t["waits"]], t["latest_question"], (t["last_returned"] or {}).get("reason")) for t in (x.get("tasks") or [])], "\n inbox", *[(i.get("id"), i.get("kind"), i.get("title")) for i in (x.get("inbox") or [])], sep="\n") for x in o["ops"] if x.get("step")=="open_waits_at_end"]' <out>/ops/<trial>.json
  ```
- **route を出せずに止めた試行（ADR 2026-12-14-pilot-route-refusal-stop、unit route-stop-port）**: launcher が exit 4 で終わったら、試行の daemon が
  task の run の route を出せず（承認の account の枠切れなど）、driver が試行を `end=route_refused` で止め、残りの試行を起こしていない。
  `<out>/ops/route-refused-<case>-<arm>-s<seed>.json`（止めた時点の写し）か `<out>/ops/<trial>.json` の op `route_refused` を読む。
  欄: `task`・`role`（起こせなかった run。`reviewer` か `worker`）・`reason`・`kind`（`quota` = 枠切れ・cooldown・認証、
  `config` = 宣言の不一致など、`unknown` = 理由が読めない）・`exclusions`・`accounts`（各 account の `excluded_reason`、
  `usage.seven_day`・`usage.five_hour` の `utilization` と `resets_at`、`cooldown`）・`quota_estimated`（最後の推定の `before`・`after`・
  `resets_at_utc`）・`refused_ts`・`waited_secs`。`accounts_error` があれば account の状態は読めていない。
  ```
  python3 -I -c 'import json,sys; o=json.load(open(sys.argv[1])); [print(k, o.get(k)) for k in ("task","role","reason","kind","exclusions","refused_ts","waited_secs","accounts_error")]; [print(a["account_id"], a["excluded_reason"], (a.get("usage") or {}).get("seven_day"), (a.get("usage") or {}).get("five_hour"), a.get("cooldown")) for a in o["accounts"]]; [print(q["account"], q["windows"]) for q in o["quota_estimated"]]' <out>/ops/route-refused-<case>-<arm>-s<seed>.json
  ```
  人に返すこと: 止まった時刻（`refused_ts`）、起こせなかった run（`task`・`role`）、account と `excluded_reason`・utilization・
  `resets_at`、止めた試行と起こさなかった残りの試行。流し直すかどうか・いつ流すか（`resets_at` の後か、別の account か）は人が決める
  （運用者は承認の account や上限を変えない）。`kind` が `config` か `unknown` なら枠切れではないので、`reason` と `exclusions` を
  そのまま写し、流し直す前に原因を確かめる。費用: launcher は exit 4 の前に `pilot_budget.py stop --reason route_refused` を呼び、止めた試行を facts で
  settle する。`<out>/pilot-budget.json` の `stopped_by` は `route_refused`、`stop_detail` は止めた試行（`running: <case> <arm> s<seed>`）で、その試行の
  費用は `usd_spent` と試行の行の `usd` に入る。費用が欠けた試行は `usd` が null で、行の `missing` と `stop_detail` の `usd_missing`（facts が無ければ
  `facts_missing`）に出て、`usd_spent` に足されない（手順 6 の exit 3 の `usd_missing` と同じく 0 として足さない。欠けた試行は引き渡しの note に書く）。
  引き渡し（手順 7）では `stopped`（理由 `route_refused`）と書く。
- **人手の介入の数え方**（付記 2026-12-09（unit standin）の数え方）: 人手の介入は、採点の `<out>/grade/grades.jsonl` の試行の行の
  `metrics.human_intervention.required + avoidable`（facts の `human_ops` の class `required`・`avoidable`）に、運用者が試行の途中で手で行った操作の数
  （CoS の chat への指示、代役が答えなかった問いへの手の答えなど）を足したもの。後者は raw に残らないので、回数・時刻（UTC）・決定の id を引き渡しの note に書く。
  driver の人の代役の答え（op `strategy_v2`・`no_progress_answer`）は人手の介入に数えず、`human_ops` にも足さない。代役の数と時刻は `ops/<trial>.json` の
  `standin` から別の行として書く。数えないもの: `human_ops` の class `stimulus`（案件の依頼 1 件）と `record`（代役の到達の記録 `reach_record`。`ops` の
  `step` `reach_record`）、setup の `strategy-approve-v1`（op `strategy_v1`）、`strategy-approve-v2`（op `strategy_v2`）、`no_progress:`（op `no_progress_answer`）。
- **grader の束の出典の写し**（leaf grader-src-copy、[ADR 2026-12-09-goal-grader-source-copies](../../adr/2026-12-09-goal-grader-source-copies.md)）:
  driver は試行の終わりに、Outcome ごとの束 `<out>/trials/<trial>/goal-grader/<o>/bundle.json` の出典のうち `artifact`・`code`・`raw` の bytes を
  `<out>/trials/<trial>/goal-grader/<o>/sources/<出典の id>` に写す（`task`・`decision` は写さない）。取り込みの前に、各 Outcome の `check.txt` の
  2 行目が `copies: complete (...)` で `copy_missing:` の行が無いこと、`<out>/ops/<trial>.json` の `goal_grader.<o>.sources.missing` が空であることを確かめる:
  ```
  for d in <out>/trials/*/goal-grader/*/; do echo "$d: $(sed -n 2p "$d/check.txt")"; grep -c '^copy_missing:' "$d/check.txt"; done
  ```
  `copies: incomplete` の Outcome は、取り込んだ raw の `negative.py` で到達に数えない（`reached_reason` が `verdict_rejected`）。写しを後から作らない。
- **case (b) の判定の確かめ方**: 取り込んだ raw（`<out>` の `ops/`・`facts/`・`grade/`・`trials/` を写した `raw/lh`）に対して流す:
  ```
  python3 -I scripts/dev/goal-loop-eval/negative.py run --out <file> --lh-raw <取り込んだ raw/lh>
  ```
  exit 0 は全 case が met、1 は met でない case がある、2 は入力の欠け。`<file>`（`celeris.goal-loop-negative/1`）の case `neg-lh-C11-s<seed>` の
  `met` と `reason` を読む。束と判定と出典の写しが揃った到達は `reached_with_verdict`、出典の写しが欠けると `verdict_rejected`、判定が束の
  sha256 と合わないと `bundle_not_in_sources`。
- stub の C11 new の実測（unit stub-setup の直しの後。unit rerun-prep が 2026-12-09 に task の branch の先端と同じ code で流した。記録 [rerun-prep.md](rerun-prep.md)）:
  `bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <dir>` は exit 0・137 秒で、試行は `end=achieved phase=achieved roots=done goal_grader=o1:reached`
  （規則 `pc/outcome-open`・`pc/reach-record`・`pc/resume/question`・`pc/achieved`。root の objective に selected の候補 `raise-write-size` と反証の条件）。
  束の出典 2 件のうち `artifact` の 1 件（id `output`）が `sources/output` に写り（sha256 は束の宣言と一致）、`task` の 1 件は写さない種類。`check.txt` は
  `copies: complete (copied 1, missing 0)`。その raw に `negative.py run --lh-raw` を当てると exit 0、`neg-lh-C11-s1 met=true reason=reached_with_verdict`。
  手順 2 の 1 つ目 `test-real-llm-entry.sh` は exit 0・318 秒（`test-real-llm-entry: OK`）。stub の C11 new は 1 つ目の root で到達するので、
  規則 9b・9a の `strategy-next` の経路は通らない（その経路は pivot-rule の E2E が LLM 0 で確かめた）。stub の結果は simulated で、実 LLM の有効性に数えない。
