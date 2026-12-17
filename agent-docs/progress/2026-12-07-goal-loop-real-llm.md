---
title: 非本番の実 LLM の閉ループ検証（承認の一覧の項目 5、o1）と独立 grader の run
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
completed: 2026-12-17
updated: 2026-12-17
---
# 非本番の実 LLM の閉ループ検証（承認の一覧の項目 5、o1）と独立 grader の run

完了日: 2026-12-17

goal-loop 親 01M9297Q5X48W0KRTP7Q02MFMS の子 real-llm-loop。人の決定 `item5-real-llm` の回答（USD 60 以下・24 時間以内・失敗パターン 2 種以上を
各 2 試行以上・非本番の一時 daemon と一時 DB・承認の期限 2027-01-31）の範囲で行った。設計の正本は
[ADR 2026-12-07-goal-loop-real-llm-loop](../adr/2026-12-07-goal-loop-real-llm-loop.md)。WorkUnit ごとの記録は同名 dir
[`2026-12-07-goal-loop-real-llm/`](2026-12-07-goal-loop-real-llm/) にある。実 LLM の pilot は運用者（外部の operator、claude-code-ops-session）が
runbook（[runbook.md](2026-12-07-goal-loop-real-llm/runbook.md)）の手順で流し、worker は流していない。

## 結論
- **実 LLM の閉ループの到達は 1 試行だけ**。C11 の再試行の 9 回目（[pivot-rerun.md](2026-12-07-goal-loop-real-llm/pivot-rerun.md)、
  `pivot-rerun/summary.json` の `result` **met**）の試行 1（C11 new s1）で、戦略 v1 の selected `raise-write-size` が反証され、v2 の selected
  `coalesce-chunks` の root が規則 `pc/review-failed/strategy-next`（9b）で起票されて done になり、goal-grader（real_llm、reviewer run
  `01MA1YR78A0WBPY5GYW467J9BB`、claude-sonnet-5-5）が reached と判定した。
- 同じ 9 回目の試行 2（C11 new s2）は**未達**。v1 の反証と v2（`pack-single-file`）の root の done までは進んだが、grader の判定が rejected
  （束の出典 s2 の path を読めない）になり、壁時計の上限 7200 s で終わった。`pilot-gate.json` の verdict は **unknown**、g7 は **fail**。
  launcher は exit 3（the measurement gate is not pass）。
- 戦略 v1 の文書は、ADR D2 のとおり試行の setup で **stub の harness が書いた**開始時の条件で、実 LLM の成果ではない。反証の元の root 1 の実行、
  v2 の作成、v2 の root の実行、grader の判定は試行の daemon の実 LLM の run による。
- 1 回目の 12 試行（[summary.json](2026-12-07-goal-loop-real-llm/summary.json)、`result` **unmet**）では、反証も pivot も 0 件だった。
  new は goal-grader の reached が 6/6 だが、C11 の 2 試行は v1 の selected を試さずに別の手で閾値を満たした（pivot の `wrong` 2）。
- 費用: 承認の上限 60 USD に対し、既知の累計は **38.2818452 USD**（残り 21.7181548 USD）。**費用不明の 5 件は 0 として足していない**ので、
  実際の累計はこれより大きい（下の「費用・時間の累計」）。
- 人の決定（2026-12-17T16:02Z、取り次ぎ seq 6032）: 決定 pivot-rerun の答えは stopped。直しの候補 3 件は起票せず運用者の保留の一覧に入れ、
  C11 の再試行の 10 回目は流さない。この unit も新しく起票していない（「未解決」）。

## 計画（WorkUnit）と現在地

| unit | 内容 | 状態 |
|---|---|---|
| adr・integrate-design | ADR D1〜D7 | 済 |
| grader-run | 独立 grader の run: reviewer run が `goal-grader/<o>/` に束と判定を書き、goal_grader が reviewer run id で照合する | 済 |
| pilot-loop | C11・`--seeds`・累計の上限・raw の形・runbook・決定 `real-llm-pilot-run`（LLM 0） | 済（子 task。記録 [pilot-loop.md](2026-12-07-goal-loop-real-llm/pilot-loop.md)） |
| integrate-build | 段の統合 | 済 |
| quiet-inflight・setup-rates・integrate-pilot-fix | old arm の早すぎる quiet、C11 の setup の料金 | 済 |
| holdout-compare | holdout v1 の開封と旧新比較（simulated） | 済 |
| lh-verdict・strategy-root・integrate-eval・merge-eval-strategy-root | case (b) の goal_end の判定の読み、戦略を root に渡す | 済 |
| pivot-rule | 規則 9b と 9a の cp の枝: 承認済みの次の版で次の試行を起票 | 済（子 task） |
| src-store-read・grader-src-copy | grader の束の出典の写し（読む側・写す側） | 済 |
| real-eval → real-eval-b | 1 回目の 12 試行の評価と case (b) の取り直し | real-eval は superseded、real-eval-b が済 |
| stub-setup・integrate-rule | stub の setup の判定・段の統合 | 済 |
| rerun-prep・integrate-rerun-prep | runbook の実行前の確認 1 を (a) で満たす | 済 |
| standin・reviewer-zero-usage・eval-wake・trial-cos-cap・integrate-standin | 代役の答え・起動しなかった reviewer の費用・途中評価の wake・試行の CoS 入力の上限 | 済 |
| standin-e2e → standin-e2e-b → standin-e2e-c | stub の 9b の経路の検査 | standin-e2e・-b は superseded、-c が済 |
| pivot-fix2〜pivot-fix8（各 integrate、repair-pivot-fix7-1） | 再試行の 2〜8 回目で見つかった止まり方の直し | 済 |
| pivot-eval・integrate-re-eval | C11 の再試行の 9 回目の取り込みと評価 | 済 |
| route-stop-port | route refused での試行の停止を driver・launcher・pilot_budget に入れる | 済 |
| closeout | この file の仕上げと検査 | 済（この WU） |
| integrate-close | 段の統合 | 未（この WU の後） |

## 変更（この WU）
- `closeout: 進捗の仕上げ（受け入れ条件の照合・未解決・提案）と architecture-map の goal_grader の行に reviewer run の結び付けを足す`
  - この file の front matter（status done・completed）、計画の表、節「real_llm」「simulated」「受け入れ条件の照合」「記録の照合」「未解決」「提案」。
  - `docs/architecture-map.md` の goal_grader の行に、独立 grader の run（reviewer run が束と判定を書く。`bundle_id` `review:<reviewer run id>:<outcome id>`、
    `grader_run_mismatch`・`no_reviewer_run`、`reviewer_bundle_id`・`run_binding_mismatch`）と ADR D1 の参照を足した。戦略を root に渡す経路
    （`LaunchRootMeta.strategy`・`attach_strategy`）と反証の後の次の試行の規則（9b・9a の cp の枝、`strategyAdvanced`）は Outcome の到達の条件の行に
    既にあるので足していない。
  - code・raw・`summary.json`・`pivot-rerun/summary.json` は変えていない。

## real_llm（実 LLM の結果）
stub・台本・replay・holdout の結果はこの節に入れない（次の節「simulated」）。

### 1 回目の 12 試行（2026-12-08T13:58:35Z〜16:38:01Z、`summary.json`、result unmet）
出典: `summary.json` の `trials`・`patterns`・`achievement_rate`・`pivot_validity`、`raw/grade/pilot-gate.json`、`metrics-real-llm.json`、
記録 [real-eval.md](2026-12-07-goal-loop-real-llm/real-eval.md)。

| case（失敗パターン） | arm | seed 1: end / goal-grader / USD / 秒 / 人手 | seed 2: end / goal-grader / USD / 秒 / 人手 |
|---|---|---|---|
| C11（stall-no-progress・refuted-retry） | new | achieved / reached / 0.68042 / 99.4 / 1 | achieved / reached / 0.725534 / 223.1 / 1 |
| C11 | old.passive | quiet / 判定なし / 1.319248 / 250.7 / 0 | quiet（root failed）/ 判定なし / 2.966012 / 602.7 / 0 |
| C06（wait-after-answer） | new | achieved / reached（o1・o2）/ 1.323225 / 158.5 / 4 | achieved / reached（o1・o2）/ 1.541106 / 159.5 / 4 |
| C06 | old.passive | quiet / 判定なし / 1.058111 / 161.6 / 2 | quiet / 判定なし / 1.101519 / 176.7 / 2 |
| C10（refuted-retry） | new | achieved / reached / 0.627525 / 154.8 / 1 | achieved / reached / 0.539813 / 76.9 / 1 |
| C10 | old.passive | wall_limit（root blocked）/ 判定なし / 0.409113 / 3599.7 / 0 | wall_limit（root blocked）/ 判定なし / 0.388364 / 3599.6 / 0 |

秒は project の作成から試行の終わりまで（`wall_secs_project_to_end`）。

| 指標 | new | old.passive | 出典 |
|---|---|---|---|
| 達成率（goal-grader の reached） | 6/6 | 0/6（old に goal-grader の判定は無い） | `achievement_rate` |
| 公開の検査（check_outcome.py の `outcome_reached`） | 6/6 | 2/6（C06 の 2 試行） | `achievement_rate.bench_outcome_reached` |
| 誤検知（oracle に checkpoints がある C11 だけ測れる） | 0/4 | 0/4 | `patterns.*.false_positive`、real-eval.md |
| pivot の妥当性（C11、answer key は oracle C11） | correct 0・wrong 2・missed 0 | 対象外（controller mode off） | `pivot_validity` |
| 失敗パターンの判定（patterns.py judge） | 3 種とも applicable 0・violated 0 | null（`negative.py run --lh-raw raw/lh-old` が exit 2、C10 old の root が blocked で not_all_terminal） | `patterns` |
| 費用 | 12 試行の合計 12.67999 USD（worker 2.996909・CoS 6.18954・critic 0・reviewer 3.493542）、欠測 0 | （合計に含む） | `usd_total`・`usd_by_role` |
| 壁時計 | 12 試行の合計 9549 s | （合計に含む） | `wall_secs_total` |
| 人手介入 | 17 = 運用者の起動 1 + driver の人の token の操作 16（承認の答え 8・到達の記録 8）。この回は代役の仕組みが無く、承認と到達の記録を人手に数えた | （合計に含む） | `human_interventions_breakdown` |

- 反証された戦略: **0 件**。別の戦略の実行: **0 件**。C11 new の root は params.json を変えず minichunk.py の store/load を直して measure の value 2
  （threshold 8）で到達した。反証の記録なしに別の手へ移ったので pivot の `wrong` に数えた。
- `pilot-gate.json` の verdict は unknown、g7 は fail。
- case (b) の取り直し（`negative.py run --lh-raw raw/lh`、出典の写しを読む版）: exit 1。new の 6 試行のうち `reached_with_verdict` は C10 s1 の 1 試行だけで、
  残りの 5 試行は `verdict_rejected`。違反は 5 件ともそれぞれ raw の出典 1 件の `file_missing`。
- **1 回目の raw の出典 6 件（試行の `/tmp` の `check.log`・`measure.json`・`verify.log`）は `--out` に無く、取り戻せないので写していない。
  読めない出典を合格にしない規則どおり、検証済みに数えなかった**（`summary.json` の `negative_met.case_b.copies.raw`: count 6、copied_sha256_ok 0）。
  code の出典 23 件は sha256 が束の宣言と全て一致した（commit の実在は照合できない。ADR 2026-12-09-goal-grader-source-copies D4）。
- 前の 2 回の試み（2026-12-08 の real-llm-aborted と real-llm-stopped）は `summary.json` の `prior_attempts`。既知の費用 0.7351362 USD。

### C11 の再試行の 9 回目（2026-12-17T12:03:57Z〜14:14:38Z、`pivot-rerun/summary.json`、result met）
出典: `pivot-rerun/summary.json`、`pivot-rerun/raw/`（`raw/lh/ops`・`raw/lh/facts`・`raw/grade/pilot-gate.json`・`raw/lh/trials/<試行>/goal-grader/o1/`）、
記録 [pivot-rerun.md](2026-12-07-goal-loop-real-llm/pivot-rerun.md)。試行の id と文書の sha256 は `pivot-rerun/summary.json` にある。

| 項目 | 試行 1（C11 new s1） | 試行 2（C11 new s2） |
|---|---|---|
| 反証された戦略 | v1 の selected `raise-write-size`（root `o1:1` の review 不合格 3 回、measure の value 320 > threshold 8、規則 `pc/review-failed/strategy-replan`） | 同じ形（value 320） |
| v2 の承認（driver の代役） | 2026-12-17T12:12:50Z、decision `01MA1YPQD87NTNPJB2WB7E3GKN` | 2026-12-17T12:24:14Z、decision `01MA1ZBKB65D02FRM3CASTD2RB` |
| 別の戦略の実行 | v2 の selected `coalesce-chunks` の root `o1:2`（規則 `pc/review-failed/strategy-next`、created 561 s → done 609 s） | v2 の selected `pack-single-file` の root `o1:2`（created 613 s → done 672 s） |
| goal-grader（real_llm） | reached（reviewer run `01MA1YR78A0WBPY5GYW467J9BB`、check_exit 0、出典の写し 3 件 complete、`reached_with_verdict`） | rejected（reviewer run `01MA1ZDH965P4T8R53771DF9AK`、check_exit 1、出典 s2 `repos/trial-repo/out/o1.txt` が file_missing、`verdict_rejected`） |
| 終わり | `pc/reach-record` → `pc/achieved` | `pc/grader-not-reached/replan` で waiting → 壁時計の上限 7200 s（`wall_limit`） |
| 費用 | 1.551679 USD | 2.303269 USD |

| 指標 | 値 | 出典 |
|---|---|---|
| 達成率（goal-grader reached かつ `reached_with_verdict`） | new 1/2（公開の検査の bench verdict は 2/2 pass） | `achievement_rate` |
| pivot の妥当性 | correct 2・wrong 0・missed 0 | `pivot_validity` |
| 誤検知 | 2/4（試行 1 は 0/2。試行 2 は v2 の root の done の後の `pc/grader-not-reached/replan` と待ちで 2/2） | `false_positive` |
| 費用 | 3.854948 USD（worker 1.786298・CoS 1.781327・reviewer 0.287323・critic 0）、欠測 0 | `usd_total`・`pilot-gate.json` totals |
| 壁時計 | 7835 s（629 + 7206） | `wall_secs_total` |
| 人手介入 | **0 回**（grades の human_intervention required 0 + avoidable 0 + 運用者の試行中の手の操作 0）。手の操作は raw に残らず、0 は取り次ぎに記載が無いことによる（未確認） | `human_interventions_breakdown` |
| driver の代役の答え（人手介入と別に数える） | **5 件**（strategy_v1 の setup 2・strategy_v2 2・reach_record 1。no_progress の答え 0） | `standin_answers` |
| gate | verdict unknown、g7 fail（試行 2 の drain が unknown）、cost_cap pass、wall_cap pass | `pilot_gate` |
| case (b)（`negative.py run --lh-raw pivot-rerun/raw/lh`） | exit 1: `neg-lh-C11-s1` met（`reached_with_verdict`）、`neg-lh-C11-s2` not met（`no_continuation_after_terminal`）、`neg-ts-decide-all-done` met | `negative` |

- **met は試行 1 だけによる**。試行 2 は未達で、gate は verdict unknown・g7 fail のまま。
- 両方の試行で、v2 の文書の task が `celerisctl strategy check` の actor.id の違反と idempotency_key の衝突で blocked のまま残った（pivot は止めていない）。
- v2 の文書の bytes は raw に無い（sha256 と代役が照らした結果だけ）。

### 再試行の 1〜8 回目（2026-12-10〜2026-12-16）
- 各回で止まった原因を pivot-fix2〜pivot-fix8 で直し、運用者が同じ承認・同じ `--out`・同じ上限で流し直した。既知の費用の和 21.011771 USD、壁時計の和 47468.6 s
  （`pivot-rerun/raw/prior-reruns.json`）。どの回も閉ループの到達の証拠に数えていない。

### 費用・時間の累計（承認 item5-real-llm、上限 60 USD・86400 s・期限 2027-01-31T14:59:59Z）
| 試み | 既知の USD | 壁時計（s） | 費用不明の件 |
|---|---|---|---|
| 2026-12-08 の中断・停止の 2 回 | 0.7351362 | 足していない | real-llm-aborted の C11 old.passive s1（facts 無し）、real-llm-stopped の C11 old.passive s1 の worker run 1 件 |
| 1 回目の 12 試行 | 12.67999 | 9549 | 無し |
| 再試行の 1〜8 回目 | 21.011771 | 47468.6 | 3 回目（20261211T0537Z）の s1 の run 1 件、4 回目（20261212T1149Z）の s2 の run 1 件、途中で止めた 6 回目（20261213T2340Z）の s1（壁時計も足していない） |
| 再試行の 9 回目 | 3.854948 | 7835 | 無し |
| **既知の合計** | **38.2818452**（残り 21.7181548） | **64852.6**（承認の 86400 の内） | **5 件。0 として足していない。実際の累計は既知の合計より大きい** |

出典: `pivot-rerun/summary.json` の `usd_cumulative_known_vs_cap`・`wall_secs_cumulative`、runbook『上限と費用の累計』。

## simulated（stub・replay・holdout。実 LLM の有効性に数えない）
### holdout v1 の旧新比較（[holdout/holdout-compare.md](2026-12-07-goal-loop-real-llm/holdout/holdout-compare.md)、`holdout/compare.json`・`holdout/metrics-holdout.json`）
- 人の答え `open` で開封した（sha256 `43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f`、19 case）。label と今の規則の差分 0 件。
- 時点 T で切った trace に旧方式（v1 の closeout、`closed_unmet`）と新方式（control-ts の `decide`）を当てた script の結果。LLM を呼ばない。

| 指標 | 旧 | 新 |
|---|---|---|
| 達成（全 task が終端の 6 case で上位目標が残る） | 0/6 | 6/6（`waiting_with_resume`） |
| 誤検知 | 0/6 | 1/6（`ho-syn-close-blocked`） |
| pivot（refuted-retry の 2 case） | 正 0・誤 0・逃し 1 | 正 0・誤 0・逃し 1 |
| 人手介入 | 0 | 0（足した人への問い 6） |
| 費用・時間 | 0 USD・null（合成の時刻） | 0 USD・null |

### stub・台本の E2E（LLM 0）
- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`: 9b の経路（試行 1 の review 不合格 → v2 の代役の承認 → 試行 2 の root → 到達）。
  standin-e2e の attempt 3 は exit 1（`pc/guard/budget`）、trial-cos-cap の後に exit 0（end=achieved、[trial-cos-cap.md](2026-12-07-goal-loop-real-llm/trial-cos-cap.md)）。
  運用者は再試行の各回の前に runbook の実行前の確認でこれを流し、exit 0 を確かめた（途中確認への答えに記載）。
- `test-strategy-root-stub.sh`・`test-real-llm-entry.sh`（[stub-setup.md](2026-12-07-goal-loop-real-llm/stub-setup.md)）、grader-run の stub の reviewer
  （[grader-run.md](2026-12-07-goal-loop-real-llm/grader-run.md)）。
- `negative.py` の case `neg-ts-decide-all-done`（台本の trace を `decide` に通す）は met（`waiting_with_resume`）。real_llm の 2 つの case (b) の出力に入っているが、
  実 LLM の試行ではない。

## 受け入れ条件の照合
検査は提出時の HEAD で実行した（下の「証拠」）。

### Task の受け入れ条件 0（実 LLM の raw に反証・別の戦略・独立 grader の達成・費用・時間・人手介入。費用は上限以下）
- 判定: **満たす（試行 1 の 1 件による）**。試行 2 は未達、gate は verdict unknown・g7 fail。v1 の文書は stub の setup が書いた。
- command と出力:
  - `(cd agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-rerun/raw && sha256sum -c SHA256SUMS --quiet)` → exit 0。
  - `python3 -I scripts/dev/goal-loop-eval/negative.py run --out "$TMPDIR/neg-rerun.json" --lh-raw agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-rerun/raw/lh` →
    exit 1。`neg-lh-C11-s1` met / `reached_with_verdict`、`neg-lh-C11-s2` not met、`neg-ts-decide-all-done` met。出力は記録の
    `pivot-rerun/raw/negative/negative-new.json` と JSON として同じ（`cmp` 一致）。
  - `pivot-rerun/summary.json` を読む assert（下の「証拠」の c0-c）→ exit 0。result met、refuted_strategies 2（両方の試行で v1 の selected が反証された）、pivot recorded true（raise-write-size → coalesce-chunks）、
    grader real_llm reached、usd 3.854948（欠測 0）、wall 7835、human_interventions 0、standin_answers 5、known_total 38.2818452 ≤ 60。

### Task の受け入れ条件 1（holdout と 2 種以上の失敗パターンの旧新比較。stub・replay と実 LLM を分ける）
- 判定: **満たす（ただし old の失敗パターンの判定は null）**。real_llm は上の節、simulated は別の節に分けた。
  失敗パターンは 3 種（refuted-retry: C11・C10、wait-after-answer: C06、stall-no-progress: C11）を各 arm 2 試行以上で流した。old の arm は
  `negative.py run --lh-raw raw/lh-old` が exit 2（C10 old の root が blocked で not_all_terminal）で、パターンの判定が null。
- command と出力:
  - `(cd agent-docs/progress/2026-12-07-goal-loop-real-llm/raw && sha256sum -c SHA256SUMS --quiet)` → exit 0。
  - `python3 -I scripts/dev/goal-loop-eval/metrics.py check agent-docs/progress/2026-12-07-goal-loop-real-llm/metrics-real-llm.json` → exit 0
    （`ok: simulated 0 rows（除外 0）、real_llm 10 rows（除外 2）`）。
  - `python3 -I scripts/dev/goal-loop-eval/metrics.py check agent-docs/progress/2026-12-07-goal-loop-real-llm/holdout/metrics-holdout.json` → exit 0
    （`ok: simulated 38 rows（除外 0）、real_llm 0 rows（除外 0）`）。
  - `python3 -I scripts/dev/goal-loop-eval/holdout.py verify` → exit 0（sha256 `43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f` と一致）。
  - `python3 -I scripts/dev/goal-loop-eval/negative.py run --out "$TMPDIR/neg-first.json" --lh-raw agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/lh` →
    exit 1。7 case の met と理由は記録の `raw/case-b-sources/negative-new.json` と同じ（C10 s1 だけ `reached_with_verdict`）。違いは入力の file の 1 つ
    `control-ts/src/domains/project_controller.ts` の sha256 だけ（記録の後に pivot-rule・pivot-fix の段がこの file を変えた）。

### Task の受け入れ条件 2（repo の検査）
- 判定: **満たす（この unit の範囲）**。test-affected exit 0・clippy exit 0・fmt exit 0・progress-index --check exit 0（下の「証拠」）。test-affected はこの unit の範囲
  （`$CELERIS_WU_BASE`）で流した。task 全体の範囲は段の統合（integrate-close）と最終 review が流す。
- 最終 review の不合格（source-size）の直し（段 size-fix の WU size-move、記録 [size-fix.md](2026-12-07-goal-loop-real-llm/size-fix.md)）:
  - 原因: 最終 review の `check-source-size.py` が `crates/task-dispatch/src/dispatcher.rs` の `production_size` 2080 を許される上限 2074
    （比較の基点 `git merge-base HEAD main` での値）を超えたとして exit 1 にした。repo health の `source-size`・`size.responsibility-growth` も fail。
  - 直し: commit `size-move: WorkerDecisions の定義を dispatcher.rs から tree_units.rs へ移す`。`struct WorkerDecisions` を、それを組み立てる
    `Dispatcher::worker_decisions` のある `dispatcher/tree_units.rs` へそのまま移した（`pub(super)`）。`dispatcher.rs` には `use` の 1 行だけ。
    `worker_finish.rs` は変えていない。`dispatcher.rs` の `production_size` は **2080 → 2062**、`tree_units.rs` は 1349 → 1368（閾値 2000 未満）。
  - 検査（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）:
    - `python3 scripts/dev/check-source-size.py --root . --base "$(git merge-base HEAD main)" --baseline scripts/dev/source-size-baseline.json`
      → exit 0（`0 failure(s), 2 debt warning(s), 1 reasoned exception(s)`。直す前は exit 1）。
    - `bash scripts/dev/check-health.sh` → exit 0（`repo-health: verdict=pass`、fail_grade 0）。
    - `bash scripts/dev/test-affected.sh` → exit 0（celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch、nextest 4161 passed・11 skipped）。
    - `cargo clippy --workspace -- -D warnings` → exit 0。`cargo clippy -p task-dispatch --all-targets -- -D warnings` → exit 0。
      `cargo fmt --all -- --check` → exit 0。
    - `sh scripts/dev/progress-index.sh --check` → exit 0。`bash scripts/dev/check-doc-links.sh` → exit 0。`bash scripts/dev/check-adr-numbers.sh` → exit 0。
    - workspace 全体の `cargo clippy --workspace --all-targets -- -D warnings` は、範囲の外の既存の test の lint 13 件で exit 101（下の『未解決』）。
      この直しの範囲（`dispatcher.rs`・`tree_units.rs`）には lint が無い。

### この WU の受け入れ条件
- 0（受け入れ条件 0〜2 の各々に条件・command・出力の要点）: 上の 3 つの小節。
- 1（real_llm と simulated が別の節）: 節「real_llm」と節「simulated」。
- 2（試行 2 の未達・費用不明の件・直しの候補 3 件の扱いと担当・再開条件）: 節「real_llm」の 9 回目の表、「費用・時間の累計」、節「未解決」。

## 記録の照合（同名 dir の記録と『本番への移行』）
| 記録 | 状態 | 本番への移行の要点 |
|---|---|---|
| [grader-run](2026-12-07-goal-loop-real-llm/grader-run.md) | done | 節なし。本番 config に `goal_grader_script` を書かない（記録の結論） |
| [pilot-loop](2026-12-07-goal-loop-real-llm/pilot-loop.md) | 子 task の記録（front matter は running のまま、updated 2026-12-08） | 節なし |
| [real-eval](2026-12-07-goal-loop-real-llm/real-eval.md) | done（2026-12-09） | 節なし |
| [holdout/holdout-compare](2026-12-07-goal-loop-real-llm/holdout/holdout-compare.md) | done（2026-12-08） | 節なし |
| [src-store-read](2026-12-07-goal-loop-real-llm/src-store-read.md)・[grader-src-copy](2026-12-07-goal-loop-real-llm/grader-src-copy.md) | done | 節なし（scripts/dev だけ） |
| [strategy-root](2026-12-07-goal-loop-real-llm/strategy-root.md) | done | config・migration・本番の操作は無い。release の後、承認済みの戦略を持つ案件の controller の root の objective が変わる |
| [pivot-rule](2026-12-07-goal-loop-real-llm/pivot-rule.md) | done（2026-12-09） | config・migration は無い。release の後、戦略を持つ案件（mode off 以外）の controller の判断が変わる（9b は同じ版で再試行せず次の版を頼む） |
| [stub-setup](2026-12-07-goal-loop-real-llm/stub-setup.md)・[rerun-prep](2026-12-07-goal-loop-real-llm/rerun-prep.md)・[standin](2026-12-07-goal-loop-real-llm/standin.md)・[standin-e2e](2026-12-07-goal-loop-real-llm/standin-e2e.md)・[trial-cos-cap](2026-12-07-goal-loop-real-llm/trial-cos-cap.md) | done | 節なし（pilot の driver・stub・runbook だけ） |
| [reviewer-zero-usage](2026-12-07-goal-loop-real-llm/reviewer-zero-usage.md) | done（2026-12-09） | release の後、起動しなかった reviewer run を費用 0 の既知の usage で閉じる。config・DB の書き換え・migration は無い |
| [eval-wake](2026-12-07-goal-loop-real-llm/eval-wake.md) | done（2026-12-10） | release の後、shadow・enabled の案件で wake `evaluation_recorded` が入る。**promote で migration 0128 が `project_wakes` を作り直す。古い binary は schema 128 の DB を開けない（`SchemaTooNew`）** |
| [pivot-fix2](2026-12-07-goal-loop-real-llm/pivot-fix2.md) | done（2026-12-10） | config・migration は無い。昇格の後に新しく閉じる行・新しい決定の要求にだけ効く |
| [pivot-fix3](2026-12-07-goal-loop-real-llm/pivot-fix3.md) | done（2026-12-11） | 昇格は人。control-ts の bundle・task-api・task-ops。CoS の skill の版 10（`promote.sh` が KB に写す。失敗なら exit 4 で `sync-skills.sh` を手で 1 回） |
| [pivot-fix4](2026-12-07-goal-loop-real-llm/pivot-fix4.md) | done（2026-12-12） | 昇格は人。task-core・task-ops・task-api・task-dispatch・celerisctl。CoS の skill の版 13（同じ写しの手順） |
| [pivot-fix5](2026-12-07-goal-loop-real-llm/pivot-fix5.md) | done（2026-12-12） | 昇格は人。task-worker・task-core・task-dispatch の binary |
| [pivot-fix6](2026-12-07-goal-loop-real-llm/pivot-fix6.md) | complete（2026-12-13） | 本番の config・DB・daemon は変えていない。運用者は次の再試行の前に runbook の確認 4 を流す |
| [pivot-fix7](2026-12-07-goal-loop-real-llm/pivot-fix7.md) | done（2026-12-15） | config・migration は無い。release の後、worker の `strategy-approve-v<n>` は Celeris が組み立てた問いで開く |
| [pivot-fix8](2026-12-07-goal-loop-real-llm/pivot-fix8.md) | done（2026-12-17） | config・migration は無い。release の後、local の worker の run の PATH の先頭が release の `bin/` になる。人が見る確認 2 点が記録にある |
| [route-stop-port](2026-12-07-goal-loop-real-llm/route-stop-port.md) | done（2026-12-17） | 本番は変わらない。運用者は次の再試行の前に runbook の実行前の確認 8 を見る |
| [pivot-rerun](2026-12-07-goal-loop-real-llm/pivot-rerun.md) | done（2026-12-17） | 節なし（評価だけ） |

## 本番への移行
- この WU は本番に効く変更をしていない（文書だけ）。本番に効く変更は上の表の各記録の『本番への移行』のとおりで、どれも release に入り、昇格は人が行う。
- 昇格のときに特に見る点: eval-wake の migration 0128（戻すと古い binary が DB を開けない）、pivot-fix3・pivot-fix4 の CoS の skill の写し（`promote.sh` の exit 4）。
- 本番の goal-loop の案件の controller の mode は 2026-12-05 時点で off（eval-wake の記録）。今の mode は未確認。mode を上げるまで 9b・wake の挙動は本番で変わらない。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- c0-a `(cd …/pivot-rerun/raw && sha256sum -c SHA256SUMS --quiet)` → exit 0。
- c0-b `negative.py run --lh-raw …/pivot-rerun/raw/lh` → exit 1（記録と同じ出力。上の条件 0）。
- c0-c `pivot-rerun/summary.json`・`pivot-rerun/raw/grade/pilot-gate.json`・1 回目の `summary.json` を読む python の assert（result・反証・pivot・grader・費用・壁時計・人手・代役・gate・累計・達成率）→ exit 0
  （`ok refuted 2 remaining 21.7181548 21547.4`）。
- c1-a〜c1-e: 上の条件 1 のとおり（SHA256SUMS exit 0、metrics.py check 2 件 exit 0、holdout.py verify exit 0、`negative.py` exit 1 で判定は記録と同じ）。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- 範囲 `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変えた path は `agent-docs/progress/2026-12-07-goal-loop-real-llm.md` と `docs/architecture-map.md` の 2 件だけ。
- `bash scripts/dev/test-affected.sh`（この unit の範囲、基準 `$CELERIS_WU_BASE`）→ exit 0、171 s。`試験対象の変更なし（docs のみ等）`。
  python の試験 126 件 OK、repo_health_gate の 7 件 OK、repo-health は verdict=pass・fail_grade 0（new 1・worsened 3 は optional の dup.* の warning で、
  path はこの unit が変えていない scripts・crates・別の進捗の file）。task 全体の範囲は段の統合（integrate-close）と最終 review が流す。
- `cargo clippy --workspace -- -D warnings` → exit 0（53 s）。
- `cargo fmt --all -- --check` → exit 0。

## 未解決
- **直しの候補 3 件（[pivot-rerun.md](2026-12-07-goal-loop-real-llm/pivot-rerun.md) の『未解決』）**: 人（rmaeda）が 2026-12-17T16:02Z に、起票せず運用者の保留の一覧に入れると決め、
  C11 の再試行の 10 回目も流さないと決めた（受信箱 thread の取り次ぎ seq 6032）。この unit は起票していない。
  1. grader の束の出典の path（試行 2 の s2 を読めず rejected）。
  2. grader の判定が形の誤りで rejected のときも controller が次の戦略を頼む（試行 2 の `pc/grader-not-reached/replan`）。
  3. 戦略の文書の actor.id の検査と idempotency_key の衝突（両方の試行で v2 の文書の task が blocked で残った）。
  - 担当: 運用者（外部の operator、claude-code-ops-session）が保留の一覧で持つ。
  - 再開の条件: 人が保留の一覧から起票を決めたとき、または 10 回目を流すと決めたとき。どちらも人の新しい決定が要る。
- 試行 2（C11 new s2）は未達。`pilot-gate.json` の verdict は unknown・g7 fail。達成率は new 1/2。
- 費用不明の 5 件（上の累計の表）。実際の累計は 38.2818452 USD より大きく、その差は確かめられない。
- 1 回目の raw の出典 6 件（check.log・measure.json・verify.log）は取り戻せず、検証済みに数えていない。1 回目の case (b) は 6 試行中 1 試行だけ `reached_with_verdict`。
- old.passive の arm の失敗パターンの判定は null（`negative.py run --lh-raw raw/lh-old` が exit 2）。
- v2 の文書の bytes が raw に無い。反証の証拠の中身は代役が照らした結果（op strategy_v2）と worker の文でしか確かめられない。
- 9 回目の人手介入 0 は、試行中の手の操作の記載が取り次ぎに無いことによる（未確認）。
- 失敗パターン `duplicate-create`（C07）は実 LLM で流していない（再起動・再配送の重複は LLM 0 の E2E で確かめた）。
- 子 task pilot-loop の記録の front matter は status running のまま（その子 task の記録で、この WU の範囲外）。
- `cargo clippy --workspace --all-targets -- -D warnings` は、範囲の外の既存の test の lint 13 件（celeris-campaign 6・task-api 3・celeris 3・task-worker 1 の test target）で
  exit 101。main の commit『clippy-tests fix: cargo clippy --workspace --tests -- -D warnings の 21 件の指摘を直す（#[allow] は使わない）』が直していて、この task の branch には
  未取り込み。この task では直さない（計画 v21。main との同期で branch に入る）。

## 提案
- **親の closeout に渡す材料（承認 item5-real-llm の残り）**: USD は既知の累計 38.2818452 に対し残り 21.7181548 USD（費用不明 5 件を含めると残りはこれより少ない）。
  壁時計は既知の和 64852.6 s に対し残り 21547.4 s（86400 s の内。2026-12-08 の 2 回と 6 回目の試行の時間を含めると残りはこれより少ない）。期限は 2027-01-31T14:59:59Z
  （approval-item5.json の `expires_at`）。期限の後は使わない。
- 親の最終報告には、受け入れ条件 1 の根拠を「9 回目の試行 1 の 1 件」と書き、試行 2 の未達・gate の verdict unknown・v1 の文書が stub の setup によること・
  1 回目の 12 試行の反証 0・費用不明の 5 件を並べて書く。
- 直しの候補 3 件の直し方の案は [pivot-rerun.md](2026-12-07-goal-loop-real-llm/pivot-rerun.md) の『提案』にある（出典の path を kind ごとの根からの相対に揃える検査、
  承認済みの版を別の run が書き直すときの扱い、driver が承認済みの文書の bytes も `--out` に写す）。人の決定で保留にしたので、この unit は起票しない。
- C07（duplicate-create）を実 LLM で確かめるなら、人の別の承認で C07 × 2 arm × 2 seed を足す。
