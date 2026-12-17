---
title: pivot-fix8 stub-e2e — stub の手順で、書き手が返された理由と PATH の strategy check で v2 を直し、試行 2 まで止まらないことを確かめる
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
completed: 2026-12-17
updated: 2026-12-17
---
# pivot-fix8 stub-e2e（WU、付記 pivot-fix8 の D1〜D3・D5 を stub の手順で通す）

完了日: 2026-12-17。stub の手順（LLM 0）に knob `LONG_HORIZON_PILOT_STUB_PIVOT=returned-reasons` を足し、3 つの knob で
`test-strategy-pivot-stub.sh` が exit 0・end=achieved になることを確かめた。driver.py から celerisctl を build して stub に path を
渡す経路を消し、stub の書き手はどの knob でも run の PATH の celerisctl で検査する。基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: 8 回目の止まり (a)〜(d) は先行の unit が直した。stub の手順はそれを通っていなかった: (a) stub の書き手は driver が
   build した celerisctl の path を直に使い、run の PATH を通らない。(b) 書き手は返した理由を読まず、正しい版を自分で知っている。
   (d) 返されている間に controller が判断する場面が無く、文書が serde で読めない形（rejected_by が文字列）なので旧 root の trigger も
   立たない。
2. 責務 owner: stub の台本（`stub_harness.py` の `write_strategy_next`）、driver の試験の knob（`driver.py`）、launcher の knob の解釈
   （`long-horizon-pilot-llm.sh`）、手順の assert（`test-strategy-pivot-stub.sh`）。
3. 既存の再利用先: 書き手の knob（pivot-fix4）、op `stub_v2_type_rejected`・`stub_v2_check`（`note_stub_v2_writer`）、`returned_facts`、
   `APPROVAL_SUBJECT`、op `open_waits_at_end`（unit open-waits）、run の文脈 `previous_run.returned`（unit retry-reason）。
4. 選択肢: 欠けた欄を serde の必須の欄（`observed_at` など）にする案は、文書が読めず `parent_checkpoint::read_document` が数えないので、
   返されている間の旧 root の due が立たない。serde では省けて意味の検査に落ちる 3 欄（`change_reason`・`source`・反証の証拠の
   `references`）を採った（8 回目の seed 2 の 3 回目の返し `actor.id` と同じく、型としては読める文書が返された形）。serde の欠けの全部を
   1 回で返すことは Rust の `returned_reason_next_run_all_violations_*` が見る。場面は controller の判断の間隔（30 秒）を待たず
   決定的に作るため、driver が返しの 1 行を見てから wake を 1 回入れ、書き手の次の run はその判断が出るまで待つ（出来事待ち。負荷なし）。
5. 新しい状態・分岐・fallback・port: knob の値 `returned-reasons`（stub の `--returned-reasons`）、driver の
   `stage_old_root_checkpoint`・`scene_decision`・op `stub_old_root_checkpoint`。試験の knob だけで使い、本番の経路には無い。
6. 撤去対象: driver の celerisctl の build の関数・引数・`strategy_check_cmd`、stub の引数 `--strategy-check`、その試験
   （`test_strategy_rewrite_check_command_reads_the_trial_db_and_roots`・`…_pivot_without_the_check_command_is_refused`）。
7. 不変条件: 書き手の検査は PATH の celerisctl（daemon と同じ build）。返した理由が読めなければ書き手は決定を出さない。返されている間に
   controller が判断しても旧 root を評価に出さず、phase は試行 2 の root まで blocked にならない。代役の照合（`APPROVAL_SUBJECT` と
   答える条件）と保護する file は変えない。

## 変えたもの

- `scripts/dev/long-horizon-pilot/stub_harness.py`:
  - `strategy_check(path)`: `celerisctl strategy check <file> --json` を run の環境のまま流し、`shutil.which` の path を `celerisctl` に残す。
    PATH に無ければ exit は null で、書き手は決定を出さず run を失敗にする。`--strategy-check` を消した。
  - `--returned-reasons`: 1 回目は `missing_paths` の 3 欄を消した v2 を出し（記録の `shape` は `missing_fields`、`refutes` は
    v1 に無い反証の証拠の id）、2 回目は request の `context.previous_run.returned` から違反の path を読み（`VIOLATION_PATH`）、
    名指された欄だけを埋める。理由が無い・3 欄のどれかが無い・場面の wake の判断が 60 秒で来ないときは run を失敗にする（`returned_fix`・
    `wait_wake`。`wait_wake` は run の DB を読み取り専用で読む）。途中評価の run には `ask_human` を書く（評価が起きれば blocked になる）。
- `scripts/dev/long-horizon-pilot/driver.py`（2000 行のまま）: `--stub-pivot` の値に `returned-reasons` を足し、値を stub の knob の名で
  渡す。`stage_old_root_checkpoint` が返しの 1 行を見てから `POST /controller/wake`（external_ref `pilot-stub-returned`、key は返された
  run の id）を送り、その wake を評価した判断を op `stub_old_root_checkpoint`（root・task・run・sha256・refutes・decision・phase）に 1 回写す。
  `stub_v2_check` に `returned_reason`・`named`・`scene_decision` を写す。celerisctl の build・引数・path の受け渡しは消した。
- `scripts/dev/long-horizon-pilot-llm.sh`: knob の case に `returned-reasons` を足し、知らない値は失敗にした（今までは黙って無視した）。
- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`: knob の検査に `returned-reasons`、assert (i) の knob ごとの形・PATH の
  celerisctl が `$CARGO_TARGET_DIR/debug/celerisctl` と同じ file、(ix) op `open_waits_at_end` が op `end` の直前、(x) 返した理由と場面、
  (xi) どの knob でも `pc/checkpoint/*` が無く、`stub_cos_v2` から試行 2 の root まで phase が blocked でない。試行の壁時計は
  `--max-wall-secs 600`（launcher の stub の既定 300 は変えない。host の負荷が高いとき returned-reasons の試行は 269 秒かかった）。
- `scripts/dev/long-horizon-pilot/test_stub_cos.py`: 代わりの celerisctl を PATH の先頭の dir に置く形にし、`returned_reasons_` の試験
  9 件（書き手 6・driver 3）と PATH に celerisctl が無いときの試験を足した。
- ADR 付記 pivot-fix8 の D1 と D3 に「実装（unit stub-e2e）」「stub の手順（unit stub-e2e）」を足した。

## 試験を足した理由（既存の試験で検出できないこと）

- 書き手は今まで正しい版を自分で知って書き直したので、返した理由が次の run に届かなくても、違反が 1 件ずつしか返らなくても通った。
  returned-reasons の 2 回目は理由が名指した欄だけを埋めるので、理由が欠けると検査が exit 0 にならず失敗する。
- 返されている間に controller が判断する場面が無く、旧 root の途中評価で blocked になる不具合（8 回目の seed 2）を stub の手順で
  検出できなかった。下の「場面の有効性」で、規則 6b の直しを外すと手順が落ちることを確かめた。

## 確かめた command と結果（提出時の HEAD で実行）

3 つの command（`d=$(mktemp -d "${TMPDIR:-/var/tmp}/pf8-stub.XXXXXX") && [LONG_HORIZON_PILOT_STUB_PIVOT=<knob>] bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"`）:

| knob | exit | 秒 | end | ops の要点 |
|---|---|---|---|---|
| returned-reasons | 0 | 174 | achieved | 1 回の返しに違反 3 件（`source`・`evidence[0].references`・`change_reason`）。`stub_old_root_checkpoint` の判断は `pc/review-failed/strategy-replan/waiting`・phase waiting・refutes 1 件。2 回目の run は理由を読んで 3 欄を名指し、その判断を待ってから検査 1 → 0（PATH の celerisctl）。`strategy_v2` approve、試行 2 の root、o1 reached |
| 既定（1） | 0 | 146 | achieved | 返しは `candidates[0].rejected_by`。検査 1 → 0（PATH の celerisctl）。`strategy_v2` approve |
| free-question | 0 | 147 | achieved | 既定と同じ流れで、書き手の問いは 7 回目の自由文、開いた決定の問いは `APPROVAL_SUBJECT` に当たる |

- どの knob も rules に `pc/checkpoint/*` が無い。`stub_cos_v2` から試行 2 の root まで phase は active・waiting だけで、blocked は試行 2 の
  root が done の後の到達の記録の要求（`pc/reach-record`）だけ。op `open_waits_at_end` は op `end` の直前（tasks 0 件、inbox は試行 1 の
  root の失敗の件 1 件）。
- 書き手の検査の celerisctl は 2 回とも `$CARGO_TARGET_DIR/debug/celerisctl`（launcher の 1 回の build、daemon の隣）。

### 場面の有効性（直しを外すと落ちる。commit していない）

control-ts の規則 6b の条件 `!nextVersionAsked(c) &&` を作業ツリーで `(nextVersionAsked(c) || true) &&` に替えて returned-reasons を流した:
exit 1、152 秒、end=blocked。rules は `pc/outcome-open`・`pc/review-failed/strategy-replan`・`pc/checkpoint/evaluate`・`pc/checkpoint/act`、
facts の questions は `checkpoint:<判断 id>` の 1 件、`stub_old_root_checkpoint` の判断は `pc/checkpoint/evaluate`（8 回目の seed 2 と
同じ止まり方）。手順の assert は 10 件落ちた（root が 1 本、end=blocked、場面の判断、`pc/checkpoint/*` など）。その後 `git checkout` で戻した。

### 計画のほかの check（提出時の HEAD）

- check 2（`test_driver_standin`・`test_driver_usage`・`test_stub_cos`・`test_pilot_daemon` と `test-launcher-refusals.sh`・
  `progress-index.sh --check`）: exit 0、51 秒（test_stub_cos 48 件・standin 38 件・usage 48 件・daemon 11 件 OK、refusals 7 件）。
  `test_worker_env_probe.py`: 4 件 OK。
- check 3（`APPROVAL_SUBJECT` の行と保護する file）: 行は base（`integrate wu/pivot-fix7 (phase pivot-fix7)`）と同じ、保護する file の変更 0。
- check 4（`! grep -nE 'build_celerisctl|--celerisctl' scripts/dev/long-horizon-pilot/driver.py`）: exit 0。driver.py は 2000 行。
- check 5（範囲）: 変更 path 7 件、範囲の外 0。
- `bash scripts/dev/test-affected.sh`: exit 0、305 秒（対象の crate 0 件。repo-health verdict=pass・fail_grade=0・new=0、worsened 3 件は
  この WU が変えていない file の重複の警告、pilot の単体試験・refusals・worker_env_probe は OK）。
- `cargo clippy --workspace -- -D warnings`: exit 0（68 秒）。`cargo fmt --all -- --check`: exit 0。`bash scripts/dev/check-doc-links.sh`: exit 0。

## commit（件名）

- pivot-fix8 stub-e2e: stub の手順に knob returned-reasons を足し、書き手は PATH の celerisctl で検査する（driver の celerisctl の build と path の受け渡しを消す）
- pivot-fix8 stub-e2e: 記録を done にし、3 つの knob と場面の有効性の結果を書く

## 本番への移行

無し。変えたのは非本番の pilot の script（stub・driver・launcher の試験の knob）と文書だけで、config・DB・release の変更は無い。

## 未解決事項

- 規則 6b を外した試行（上の「場面の有効性」）で、phase が blocked になった直後の op `open_waits_at_end` の inbox は試行 1 の root の失敗の件
  1 件だけで、controller の問い `checkpoint:<判断 id>` の件は無かった（facts の questions には有る）。end は blocked の state を見た直後
  （同じ秒）に書かれる。受信箱の一覧が controller の問いを案件で絞った一覧に出さないのか、件の作成が遅れただけかは未確認（unit open-waits・
  closeout で確かめる）。
- 2 回目の run の「prompt」は、fake の harness では prompt でなく request の `context.previous_run.returned` として届く（節
  「前回の run が返された理由」の材料と同じ値）。節の文に載ることは Rust の `returned_reason_next_run_*` が見る。

## 提案

- 無し。
