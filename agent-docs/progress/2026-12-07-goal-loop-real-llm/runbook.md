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
   - exit 2: 使い方の誤り・承認の拒否・`case.json` に上限が無い。試行は始まっていない（費用 0）。stderr を読んで command を直す。
   - exit 1: build・試行の失敗。stderr の末尾と `<out>/ops/` の log を読む。
   - 人が途中で止めた（Ctrl-C 等）: script は `stopped_by` を書かず、ledger の最後の試行は `state` `running` のまま残る。引き渡しでは `stopped`（理由 `operator`）と書く。
   - 費用の合計は `<out>/pilot-budget.json` の `usd_spent`、試行ごとは同じ file の試行の `usd`。
7. 引き渡し: 決定 `real-llm-pilot-run`（`needed_before: ["real-eval"]`）に人が答える。unit real-eval はこの答えの後に始まる。
   - `ran`: 流し終えた（exit 0）。`--out` に raw がある。
   - `stopped`: 止める条件（exit 3）か人の中断で止まった。raw は途中まで。答えの note に `stopped_by`（人の中断なら `operator`）を書く。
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
