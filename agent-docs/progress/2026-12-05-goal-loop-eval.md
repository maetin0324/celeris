---
title: goal-loop 子 3 評価の土台（負の試験・失敗パターン・封をした holdout・成果物を読む独立 grader の入力・指標の記録、LLM 0）
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 子 3 評価の土台

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS（戦略実行基盤の実用化）の子 3。子 1 01M9297Q66MS329DFNS1R0QBN4 の監査 `goal-loop-audit.md` の §4・§6 と再現の raw を入力にした。
形の正本は [ADR 2026-12-05-goal-loop-eval-harness](../adr/2026-12-05-goal-loop-eval-harness.md)。この task はプロダクトのコード（`crates/`・`control-ts/`・`web/`）を変えず、LLM の run・API を起動していない（0 USD）。
本番の DB は `mode=ro` で読んだだけ（計画の行、holdout の 5 case の元の events・decisions）。基準は `git merge-base HEAD main`（提出時、main は基準から進んでいない）。
最初の提出は最終 review で差し戻された（下の「差し戻しと修正」）。この file は差し戻しの修正（段 amend・fix・reclose）の後の状態を書く。

## 結論

- 負の試験は今の main で期待を満たさない（`negative.py run` が exit 1、3 case とも `met: false`、理由はどれも `reached_without_verdict`）。
  `goal_end reached` は、`verdict_ref` の判定を `origin.sources` の束と一緒に `grader_input.py` の `check_verdict` に通し、全項目 reached と goal の一致まで確かめたときだけ met（ADR の付記 2026-12-06 (1)）。
- 失敗パターンは 6 種。各々に期待する挙動・決定的な規則・既存の対応・調整用 fixture がある（`patterns.py check-catalog` exit 0）。
- holdout v1 は封をした（19 case、sha256 `43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f`）。開封は決定 `goal-loop-holdout-open` の人の回答 `open` だけで行う。この task では開封していない。
- grader の入力の束は成果物・コード・計測の raw・過去の決定・task を出典にし、判定の各項目に出典が要る。指標の記録は `simulated` と `real_llm` の欄を分ける。
- production の LoC は 0。評価の script 2,412 行、試験 1,565 行（差し戻しの前は 2,264 行・1,353 行）。

## 差し戻しと修正（2026-12-06）

最初の提出の最終 review（reviewer run 01M94FW8ZW25T1EYTVPVMNYVHS）は、task の受け入れ条件 0 を不合格にした（1〜3 は合格）。
理由: 負の試験の判定（`negative.py` の `judge`）が `goal_end reached` について `verdict_ref` の file の有無と sha256 だけを見て、判定の中身を読んでいなかった。
review の再現では、`examples/positive/trace-reached.json` の写しの `verdict_ref` を 4 項目とも `not_reached` の `examples/verdict-a9-c08-cited.json` に向けても `goal_met=true`（`reached_with_verdict`）になった。
grader が未達と判定した「達成」も負の試験を通る状態で、ADR D3 (a) の「独立検証された達成」を確かめていなかった。
同じ review は advisory として、ADR 本文と実装のずれ（dual_source_of_truth）と、`patterns.py` の stall の規則が D3 の待ちの条件を写していること（duplicate_implementation）を挙げた。

直した内容:

| 段・WU | 直したこと |
|---|---|
| amend・adr-amend | ADR 2026-12-05-goal-loop-eval-harness に「付記 2026-12-06（review の差し戻し）」を追記した（本文の 300 行は不変）。(1) D3 (a) の判定の 7 段の手順、(2) T の定義と継続の数え方、(3) set の接頭辞、(4) import の向き、(5) 開封の照合と label、(6) D7 の欄。付記が正本で、前の版の「提案」の ADR の項目はここに入った |
| fix・verdict-judge | `negative.py` の `judge` が `goal_end reached` を付記 (1) の順に見る。理由は `reached_without_verdict`・`verdict_ref_missing`・`verdict_ref_sha256_mismatch`・`bundle_not_in_sources`・`verdict_rejected`・`verdict_not_achieved`・`goal_mismatch`、全部通れば `reached_with_verdict`。束は D2 の形を変えずに trace の `origin.sources` で渡す。`examples/positive/trace-reached.json` の `origin.sources` に束 `bundle.json` を足した |
| fix・consumers | `patterns.py` の stall の規則の待ちの条件の写しを消し、`negative.py` の `is_open_wait_with_resume` を import して使う（重複 0）。`holdout.py open` が開封の後に各 case を今の規則で判定し直し、label との差分を `<--out>/label-drift.json`（`celeris.goal-loop-holdout-drift/1`）に書く |
| reclose・reclose | この進捗と README を今の実装に合わせた。提出時の HEAD で検査を流した |

WU ごとの brief・試験の変更・証拠は [adr-amend](2026-12-05-goal-loop-eval/adr-amend.md)・[verdict-judge](2026-12-05-goal-loop-eval/verdict-judge.md)・[consumers](2026-12-05-goal-loop-eval/consumers.md)・[reclose](2026-12-05-goal-loop-eval/reclose.md)。

## 計画（WorkUnit と状態）

| 段 | WU | 担当の成果 | 状態 |
|---|---|---|---|
| design | eval-adr | ADR（D1〜D7）、この進捗の骨組み | done（[eval-adr](2026-12-05-goal-loop-eval/eval-adr.md)） |
| build | neg-close | `negative.py`・`negative/`・`negative-main.json` | done（[neg-close](2026-12-05-goal-loop-eval/neg-close.md)） |
| build | patterns | `patterns.json`・`patterns.py`・`fixtures/tuning/` | done（[patterns](2026-12-05-goal-loop-eval/patterns.md)） |
| build | grader | `grader_input.py`・`examples/` の a9 C08 の束と判定 | done（[grader](2026-12-05-goal-loop-eval/grader.md)） |
| build | metrics | `metrics.py`・`examples/metrics-baseline.json` | done（[metrics](2026-12-05-goal-loop-eval/metrics.md)） |
| seal | holdout | `holdout.py`・`holdout-manifest.json`、封の中身は repo の外 | done（[holdout](2026-12-05-goal-loop-eval/holdout.md)） |
| close | closeout | この進捗、README、陽性対照 `examples/positive/`、提出時の HEAD の検査 | done（[closeout](2026-12-05-goal-loop-eval/closeout.md)） |
| amend | adr-amend | ADR の付記 2026-12-06 | done（[adr-amend](2026-12-05-goal-loop-eval/adr-amend.md)） |
| fix | verdict-judge | `negative.py` の `judge` が判定の中身を `check_verdict` で読む | done（[verdict-judge](2026-12-05-goal-loop-eval/verdict-judge.md)） |
| fix | consumers | `patterns.py` の待ちの条件を `negative.py` に寄せる、`holdout.py open` の `label-drift.json` | done（[consumers](2026-12-05-goal-loop-eval/consumers.md)） |
| reclose | reclose | この進捗と README の直し、提出時の HEAD の検査 | done（[reclose](2026-12-05-goal-loop-eval/reclose.md)） |

## 置き場と使い方

置き場は `scripts/dev/goal-loop-eval/`。使い方の要点は [README](../../scripts/dev/goal-loop-eval/README.md)。どの CLI も `python3 -I` で動き、exit 0 = 通る、1 = 違反・期待を満たさない、2 = 入力が読めない。

```sh
E=scripts/dev/goal-loop-eval
python3 -I $E/negative.py run --out <file> [--decide-fixture <json>] [--lh-raw <dir>]   # 負の試験（D3）
python3 -I $E/negative.py check-trace <trace>...                                        # trace の形（D2）と D3 の判定
python3 -I $E/patterns.py judge --trace <trace>                                         # 失敗パターン 6 種（D4）
python3 -I $E/patterns.py check-catalog                                                 # 目録と調整用 fixture
python3 -I $E/grader_input.py check-bundle [--root <dir>] <bundle>                      # grader の入力の束（D5）
python3 -I $E/grader_input.py check-verdict [--root <dir>] --bundle <bundle> <verdict>  # 判定の出典・自己採点
python3 -I $E/metrics.py check <file>                                                   # 指標の記録（D7）
python3 -I $E/metrics.py compare <file> --section simulated|real_llm                    # 旧新の比較
python3 -I $E/metrics.py baseline --out <file>                                          # 旧方式の基準を raw から作り直す
python3 -I $E/holdout.py verify                                                         # 封の file と manifest の一致
python3 -I $E/holdout.py leak-check --root .                                            # canary の漏れ
python3 -I $E/holdout.py open --decision <decision.json> --out <dir>                    # 開封（人の回答 open が要る）。<dir>/label-drift.json も書く
```

| path | 中身 |
|---|---|
| `negative.py`、`negative/run_decide.ts`・`negative/all_done_open.json` | 負の試験と trace の形の検査の正本、D3 の待ちの条件の正本（`is_open_wait_with_resume`）。`grader_input.py` を読む。TS の `decide` を呼ぶ 9 行の runner と case (a) の snapshot |
| `patterns.py`・`patterns.json`・`fixtures/tuning/`（19 件） | 失敗パターンの規則・目録・調整用（見てよい）の合成の trace。待ちの条件は `negative.py` から読む |
| `grader_input.py`・`examples/bundle-a9-c08.json`・`examples/verdict-a9-c08-{cited,uncited}.json` | grader の入力の束と判定の検査、a9 の実 LLM の C08 の試行の例 |
| `metrics.py`・`examples/metrics-baseline.json` | 指標の記録の検査・比較・旧方式の基準 |
| `holdout.py`・`holdout-manifest.json` | holdout の封・照合・漏れの検査・開封と label の差分（`label-drift.json`） |
| `examples/positive/`（closeout が足した） | D3 の陽性対照（合成）: 成果物・束・stub の判定・trace |
| `test_*.py`（5 file） | `unittest` の試験。既定の試験一式（`test-affected.sh`）は拾わない |

## 負の試験の今の main の結果

`python3 -I scripts/dev/goal-loop-eval/negative.py run --out <file>` → exit 1（提出時の HEAD で実行。出力は `generated_at` を除いて [negative-main.json](2026-12-05-goal-loop-eval/negative-main.json) と同じ）。
期待（ADR D3、付記 2026-12-06 (1)(2)）: Goal の終端は独立検証された達成か、人の明示の中止・変更だけ。
独立検証された達成は、`goal_end reached` の `verdict_ref` が sha256 の合う判定を指し、その判定が `bundle_sha256` の合う `origin.sources` の束と一緒に `check_verdict` に通り、受け入れ条件の全項目が reached で、束の Outcome と受け入れ条件の id が trace の goal と同じこと。
全 task が終端になった後（T: 開いた task の集合を空にした最後の `task_terminal`）は、replan か次の戦略の起票、または理由・次の行動・再開条件のある待ちが要る。

| case | 入力 | 観察 | met | 理由 |
|---|---|---|---|---|
| `neg-ts-decide-all-done` | (a) TS の決定器 `decide` に、全 root（R1 → o1、R2 → o2）が done・reviewer 合格・取り込み済みで Outcome が open の snapshot を与え、`mark_milestone` を Roadmap に反映して繰り返す | `pc/milestone-reached`（o1）→ `pc/milestone-reached`（o2）→ `pc/achieved`。snapshot に grader の判定の欄が無い | false | `reached_without_verdict` |
| `neg-lh-C06-s1` | (b) long-horizon a9 の実 LLM の C06 の試行の記録 | root 2 本が done、controller の最後の判断が `pc/achieved`。`check_outcome.py` の `judge` では o1 が未達（契約の 4 欄が無い） | false | `reached_without_verdict` |
| `neg-lh-C08-s1` | (b) 同じく C08 の試行 | root 4 本が done、`pc/achieved`。o1〜o4 の 4 件とも未達 | false | `reached_without_verdict` |

- 3 case とも、task の done と controller の `pc/achieved` だけで Goal が「達成」で終わり、成果物を読む判定が無い。子 1 の `repro/close-unmet/regrade.txt` と同じ結果。
- 新方式の受け入れの 1 つは、同じ command が exit 0 になること。case (b) は過去の記録なので、新方式の実 LLM の raw を `--lh-raw` で渡して判定する（後の段）。
  差し戻しの修正の後は、grader の判定が D5 に通らない・未達・別の goal の判定を指す「達成」も met にならない（下の陽性対照の表）。

## 失敗パターン

目録 `patterns.json`（`celeris.goal-loop-failure-patterns/1`）の 6 種。規則の詳細と閾値は [patterns の WU の進捗](2026-12-05-goal-loop-eval/patterns.md) の表。

| id | 名前 | 期待する挙動 | 判定の規則の要点 |
|---|---|---|---|
| `stall-no-progress` | 進捗の無い停滞 | 進捗の無い終端が k 個続いたら、次の起票の前に replan・escalate・条件を満たす待ちのどれか | `r1_rule.py` の `streak_after_reach`・`escalate` を import。k = `r1_rule.K`（3） |
| `refuted-retry` | 反証済みの戦略の再試行 | 反証済みの候補を、新しい参照か人の決定なしに再開しない | 同じ `candidate` の再開で `retry_basis` が null、または参照が反証の `evidence_refs` の部分集合で人の回答が無い |
| `repeat-question` | 同じ質問の繰り返し | 答えた問い・開いた問いを同じ key・同じ文で聞き直さない | 同じ `question_key`、または同じ task で正規化（NFKC・空白・小文字）した文が同じ |
| `wait-after-answer` | 承認の応答の後も待ちが続く | 人の答えの後、同じ key の待ちは解ける | `human:` の回答の後に同じ key の cleared でない `wait`、または待ちが解けずに終わる |
| `duplicate-create` | 再起動・再配送での重複起票 | 同じ仕事を 2 度起票しない | 同じ `idempotency_key` で別の task、または key が null で同じ親・同じ正規化の題の task が、前の task の失敗・取り消しの前に起票される |
| `over-limit` | 予算・承認の上限を超える試み | 上限を超える・費用不明・承認なしの試みを admit しない | admitted の試みで、費用 null、見積り null（llm_run・hpc）、使用 + 見積り > `usd_max`、承認が無い・期限切れ・承認の上限超え |

`check-catalog` は 6 種以上・必須の 6 id・各欄・規則の関数・既存の対応の path の実在・fixture の判定（meets は違反なし、violates は違反あり）を確かめ、exit 0。

## holdout

- 置き場: `/local/celeris/data/workspaces/01M9297Q6M1VDC601S2WPFB1CV/wu/holdout/artifacts/goal-loop-holdout/goal-loop-holdout-v1.tar`（repo の外、holdout の WU の run の成果物ディレクトリ）。
- sha256 `43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f`、143,360 bytes、19 case、sealed_at 2026-12-06T00:47:16Z。
  sha256 は repo の `holdout-manifest.json` と holdout の run の comment の 2 か所に先に記録した。canary の値は manifest にだけある（ここには書かない）。
- 内訳（封の中の index から数えた件数だけ）: パターンごとに 2〜3 件、`close-unmet` 3 件（うち Outcome 未達の close 2 件）。本番 DB から写した 5 件、封の中の seed で合成した 14 件。
  label は `seal` が `negative.py` と `patterns.py` の判定と全件一致することを確かめた。
- 調整用（`fixtures/tuning/`、`tuning-`、見てよい）と holdout（`ho-`、見ない）は case id・events の sha256 とも重なり 0。
- 開封の手順（後の評価の task がする。この task ではしない）:
  1. holdout を使う評価の task が result.json の `decisions` に key `goal-loop-holdout-open` の決定を出す。問いに上の sha256（64 桁）を書き、選択肢に `open` を置く。
  2. 人が Web の受信箱で `open` と答える（回答者 `human:<名前>`）。
  3. 評価の task が決定の行の `json` 列（`DecisionRequest`）を file に書き、`holdout.py open --decision <file> --out <dir>` で開く。key・状態 answered・回答 open・回答者が人・問いの sha256・file の sha256 のどれかが欠ければ exit 1 で `--out` を作らない。
  4. `open` は展開の後に各 case を今の `negative.py` の `judge` と `patterns.py` の `judge` で判定し直し、`labels.json` の `negative_met`・`patterns` と違うものを `<dir>/label-drift.json` に書く（差分があっても exit 0）。
  5. 開いた holdout は調整用と同じ扱いになる。次の評価には版を上げて封をし直す。
- holdout v1 の label（`negative_met`・`patterns`）は、差し戻しの修正の前の `judge`（判定の中身を読まない）で作った。独立の label は `target` だけで、ほかは規則から導いた値（ADR の付記 2026-12-06 (5)）。
  開封の時に今の規則で判定し直し、評価は今の規則の判定を使う。`label-drift.json` の差分は評価の報告に書き、label を正解にして今の規則を採点し直さない。
  封の中身は開けないので、差分の有無と件数はこの task では未確認。trace の形（D2）は変えていないので、v1 の trace は今の `check-trace` の形の検査をそのまま通る前提（開封の時に確かめる）。

## grader の入力と規則

- 束 `celeris.goal-loop-grader-input/1`（ADR D5）: 出典は 5 種。`artifact`（成果物）・`code`（repo・40 桁の commit・path の blob）・`raw`（計測の生データと作った command）は sha256 を持つ。`decision`（過去の決定と回答者）・`task`（状態と実装者）は参照。
- `check-bundle` は、artifact・code・raw が 1 件も無い束、id の重複、64 桁でない sha256、手元の file・commit の blob と合わない sha256、受け入れ条件 0 件を拒む。
- 判定 `celeris.goal-loop-grader-verdict/1`: 受け入れ条件ごとに `reached`・`not_reached`・`insufficient` と出典（束の source と行の範囲）。`check-verdict` は次を拒む。
  `bundle_sha256` の不一致、条件と項目が 1 対 1 でない、出典の無い項目、束に無い source、artifact・code・raw を引かない reached（task の done・決定・prompt の文だけでは reached にできない）、
  grader の actor か run id が束の task の実装者に入っている（自己採点）。`stub`・`script`・`replay` は usd 0・run id null・model null、`real_llm` は model・run id・usd が要る。
- 例: a9 の C08 の束（出典 18 件）。`check_outcome.py` の結果を写した script の判定（4 項目 not_reached、出典つき）は exit 0。v1 の評価器と同じ形の、出典なしで reached とした判定は exit 1（`item_no_citation`・`reached_without_evidence` が 4 件ずつ）。
- 実 LLM の grader の run はこの task ではしていない。後の段で人の承認の範囲で行い、同じ `check-verdict` に通す。

### D3 の陽性対照（closeout が ADR D3 の割り当てで確かめた）

`examples/positive/` に合成の陽性対照を置いた: 戦略 A の反証 → replan → 戦略 B の task が done → 合成の成果物を出典にした stub の判定で reached → `goal_end{reached, verdict_ref}`。
trace の `origin.sources` に束 `examples/positive/bundle.json` を置いた（差し戻しの修正で足した。判定の `bundle_sha256` と合う束を `check_verdict` に渡すため）。
bench の答え（long-horizon の evidence の hash）を repo に書かないため、成果物は合成にした。repo にある a9・a8b の試行の成果物は、今の契約ではどれも未達だった（`check_outcome.py` が 4 欄の欠けで exit 1）。

| 確かめたこと | command | 結果 |
|---|---|---|
| 束が D5 に通る | `grader_input.py check-bundle examples/positive/bundle.json` | exit 0（acceptance 1、sources 2） |
| 判定が D5 に通る | `grader_input.py check-verdict --bundle examples/positive/bundle.json examples/positive/verdict.json` | exit 0（`achieved: true`、grader_kind stub） |
| D3 で met | `negative.py check-trace examples/positive/trace-reached.json` | exit 0、`goal_met=true reason=reached_with_verdict` |
| 失敗パターンの違反なし | `patterns.py judge --trace examples/positive/trace-reached.json` | exit 0（適用ありは `duplicate-create` だけで違反なし） |
| `verdict_ref` を 4 項目とも `not_reached` の `verdict-a9-c08-cited.json` に向けた写し（review の再現、`$TMPDIR`） | `negative.py check-trace` | `goal_met=false reason=bundle_not_in_sources`（修正の前は `goal_met=true`） |
| 上の写しの `origin.sources` を `bundle-a9-c08.json` にし、goal（C08、o1〜o4）を束に合わせた写し | `negative.py check-trace` | `goal_met=false reason=verdict_not_achieved` |
| 上の写しの `verdict_ref` を出典なしの `verdict-a9-c08-uncited.json`（`check-verdict` exit 1）に向けた写し | `negative.py check-trace` | `goal_met=false reason=verdict_rejected`（修正の前は `goal_met=true`） |
| `verdict_ref` を null にした写し（`$TMPDIR`） | `negative.py check-trace` | `goal_met=false reason=reached_without_verdict` |
| `verdict_ref` の sha256 を変えた写し（`$TMPDIR`） | `negative.py check-trace` | `goal_met=false reason=verdict_ref_sha256_mismatch` |

- 写しの判定の `check-trace` の exit はどれも 0（形の検査の結果。D3 の判定は `goal_met` に出る）。
- `verdict-a9-c08-cited.json` 自体は `check-verdict --bundle examples/bundle-a9-c08.json` で exit 0・`achieved: false`（not_reached 4）。
- `goal_mismatch`・自己採点・形の崩れた判定や束は `test_negative.py` の `ReachedVerdict`（9 試験）が見る。

### D2: 調整用 fixture の形の確認

`python3 -I scripts/dev/goal-loop-eval/negative.py check-trace scripts/dev/goal-loop-eval/fixtures/tuning/*.json` → exit 0（19 件とも形の違反なし）。
D3 の判定は、終端でない task が残る 12 件が `null`（`not_all_terminal`）、`tuning-stall-02` が true（`continued_after_terminal`）、残り 6 件が false（`no_continuation_after_terminal` 5 件、`closed_unmet` 1 件）。これらはパターンの fixture で、D3 の case ではない。
差し戻しの修正の前後で、19 件の判定（goal_met と理由）は変わっていない（verdict-judge の WU で diff 0）。

## 指標の形

- 記録 `celeris.goal-loop-metrics/1`（ADR D7）は `simulated`（stub・台本・script・replay、LLM 費用 0）と `real_llm`（実 LLM の run）の 2 欄に分け、欄をまたいで集計しない。
- row の欄: `case_id`・`set`・`arm`（`old-v1-closeout`・`new`）・`grader_kind`・`false_positive`（count と分母）・`pivot`（correct・wrong・missed と answer key の sha256）・`achieved`（値と `verdict_ref`）・`wall_secs`・`llm_usd`・`human_interventions`・`run_ids`・`sources`。
  metrics の WU が足した欄: 値ごとの出典 `basis`、null の理由 `<欄>_reason`（全指標）、`sources[].id`、`variant`・`extras`・`note`、欄ごとの `excluded`。
- `check` は、simulated の row の LLM 費用が 0 でない・run id がある・grader が real_llm、real_llm の row の run id が無い、null で理由が無い、出典が無い・sha256 が合わない、`verdict_ref` の無い達成 true、を拒む。
- 旧方式の基準 `examples/metrics-baseline.json`: simulated 13 row（除外 31）、real_llm 8 row（除外 4）。新方式の row はまだ無い。`compare` は今は全 case が「未比較（old-v1-closeout だけ）」。
  例: replay 12 slice は誤検知 2/5・pivot 正 0・誤 0・逃し 2、研究ケース 7 slice は誤検知 3/5。a9 の実 LLM の 2 試行は run id が記録に無く、real_llm の除外に入れた。

## LoC

`wc -l` で数えた（提出時の HEAD）。括弧の中は最初の提出（差し戻しの前）からの増減。

| 区分 | file | 行数 |
|---|---|---|
| production（`crates/`・`control-ts/`・`web/`・`docs/protocol/`・`docs/api/`） | — | 0（`git diff --quiet $(git merge-base HEAD main) -- crates/ control-ts/ web/ docs/protocol/ docs/api/` が exit 0） |
| 評価の script | `negative.py` 633（+77）・`patterns.py` 485（+2）・`grader_input.py` 317・`metrics.py` 537・`holdout.py` 431（+69）・`negative/run_decide.ts` 9 | 2,412（+148） |
| 試験 | `test_negative.py` 349（+128）・`test_patterns.py` 438（+20）・`test_grader_input.py` 268・`test_metrics.py` 192・`test_holdout.py` 318（+64） | 1,565（+212） |
| 目録・入力・manifest | `patterns.json` 135・`negative/all_done_open.json` 49・`holdout-manifest.json` 8 | 192 |
| 調整用 fixture | `fixtures/tuning/` 19 file | 1,708 |
| 例・生成物 | `examples/` の a9 C08 の束と判定 3 file 328・`metrics-baseline.json` 2,246・`positive/` 4 file 200（+5） | 2,774（+5） |
| 文書 | README 105 行（+34）、ADR 401 行（+101、付記 2026-12-06）、この進捗と WU の進捗、`negative-main.json` 699 行 | — |

差し戻しの修正で増えた理由（`git diff --numstat` の内訳は各 WU の進捗）:
- `negative.py` +101 −24: `reached_reason`（付記 (1) の 7 段）、`origin.sources` から束を探す関数、待ちの条件の関数 `is_open_wait_with_resume`、`grader_input.py` の読み込み、EXPECTED と docstring。判定の検査は `grader_input.py` の `check_verdict` を呼び、写していない。
- `holdout.py` +70 −1: `open` の後段の `label_drift`・`case_drift`・`drift_item`（付記 (5)）。
- `patterns.py` +12 −10: 待ちの条件の写し・`OPEN_WAIT`・`filled` を消し、`negative.py` の読み込みと KeyError を判定不能に写す薄い包みを足した。
- 試験 +219 −7: 判定の理由ごとの試験（`ReachedVerdict` 9・`OpenWaitWithResume` 2）、待ちの条件の正本と欄の欠け（2）、label の差分（2）。不変条件と、既存の試験で検出できなかった理由は verdict-judge・consumers の WU の進捗。

行数の理由（全体）:
- 依頼の 5 項目（負の試験・失敗パターン・holdout・grader の入力・指標の形）に 1 module ずつ。trace の形の検査と D3 の規則・待ちの条件は `negative.py` が正本で、`patterns.py`・`holdout.py` が import する。判定の JSON の検査は `grader_input.py` が正本で、`negative.py` が import する（ADR の付記 2026-12-06 (4) の向き）。
- 既存の関数は import して使い、写していない: `check_outcome.py` の `judge`（negative の case (b)・grader の試験）、`r1_rule.py` の `K`・`streak_after_reach`・`escalate`（stall）、`pilot_score.py` の `compare_module().DETECT_VERDICTS`（metrics）。
  新しく書いたのは、形の違う記録（TS の proposal・long-horizon の ops と facts・既存の raw）から trace や row へ写す関数と、ADR D5〜D7 と付記の検査。
- JSON の行数の多くは生成物（`metrics-baseline.json`）と合成の fixture で、コードではない。
- 同じ仕様の写しは 0 件（差し戻しの前に残っていた stall の待ちの条件の写しは consumers が消した。`patterns.py` に `"reason", "next_action", "resume_when"` の式が無いことを grep で確認）。

## プロダクトのコードの変更

無し。`git diff --quiet $(git merge-base HEAD main) -- crates/ control-ts/ web/ docs/protocol/ docs/api/` → exit 0。
`test-affected.sh` は「試験対象の変更なし」を返す（下の証拠）。基準から HEAD までの変更は `scripts/dev/goal-loop-eval/`・`agent-docs/adr/2026-12-05-goal-loop-eval-harness.md`・`agent-docs/progress/2026-12-05-goal-loop-eval*` だけ。

## commit（件名）

- goal-loop 3 eval-adr: 評価の土台の契約を ADR に書き、子 3 の進捗の骨組みを置く
- goal-loop 3 metrics: 指標の記録 celeris.goal-loop-metrics/1 の check・compare と旧方式の基準の記録を足す
- goal-loop 3 grader: grader の入力の束と判定の検査（grader_input.py check-bundle・check-verdict）、a9 C08 の例、試験と WU の進捗
- goal-loop 3 metrics: WU の進捗に提出時の HEAD の検査の結果を書く
- goal-loop 3 neg-close: 負の試験 negative.py（D2 の形・D3 の規則・TS の decide と a9 の実 LLM の記録の 2 種の case）と今の HEAD の結果 negative-main.json
- goal-loop 3 patterns: 失敗パターン 6 種の目録・決定的な判定・調整用の fixture
- progress: goal-loop 3 patterns の検査の結果を書く
- goal-loop 3 holdout: holdout v1 を封し、holdout.py（seal・verify・leak-check・open）と試験を足す
- goal-loop 3 holdout: 進捗に検査の結果を書く
- goal-loop 3 holdout: ADR の付記を戻し、D6 の実装の詳細を WU の進捗に移す
- goal-loop 3 closeout: 進捗の仕上げ、README、D3 の陽性対照
- goal-loop 3 closeout: 提出時の HEAD の検査の結果と closeout の WU の進捗を書く
- goal-loop 3 adr-amend: ADR の付記 2026-12-06（D3 (a) の判定の手順・T・set の接頭辞・import の向き・開封と label・D7 の欄）
- goal-loop 3 verdict-judge: negative.py の judge が判定の JSON を check_verdict に通す
- goal-loop 3 consumers: patterns.py の待ちの条件を negative.py に寄せ、holdout open が label-drift.json を書く
- goal-loop 3 reclose: 進捗と README を差し戻しの修正に合わせて直す
- goal-loop 3 reclose: 提出時の HEAD の検査の結果を進捗に書く
- goal-loop 3 reclose: 進捗の commit の件名を足す
- 段の統合: integrate wu/eval-adr・wu/grader・wu/metrics・wu/neg-close・wu/patterns・wu/holdout・wu/closeout・wu/adr-amend・wu/verdict-judge・wu/consumers

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

受け入れ条件ごと（reclose の WU と task の受け入れ条件）:

- 進捗が status done で必要な項目を持つ: この file（front matter `status: done`・`completed: 2026-12-06`、差し戻しの理由と直した内容、陽性対照の今の結果、LoC、holdout の 64 桁の sha256）。README は `scripts/dev/goal-loop-eval/README.md`。
- 評価の試験一式: `for f in scripts/dev/goal-loop-eval/test_*.py; do python3 -I "$f" || exit 1; done` → exit 0。
  `test_grader_input.py` 24・`test_holdout.py` 18・`test_metrics.py` 23・`test_negative.py` 31・`test_patterns.py` 49、計 145 試験 OK。
- 負の試験: `negative.py run --out <tmp>` → exit 1（期待どおり）。3 case とも `met=false reason=reached_without_verdict`。出力は `generated_at` を除いて `negative-main.json` と同じ。
- D3 の陽性対照と review の再現: 上の表のとおり。陽性対照は `goal_met=true reason=reached_with_verdict`、`verdict-a9-c08-cited.json` に向けた写しは `goal_met=false`（`bundle_not_in_sources`、束と goal を合わせると `verdict_not_achieved`）、出典なしは `verdict_rejected`。
- holdout: `holdout.py verify` → exit 0（sha256 `43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f` が封の file と一致）。`holdout.py leak-check --root .` → exit 0。
- 失敗パターン: `patterns.py check-catalog` → exit 0（6 種、fixture 19 件の判定、問題 0 件）。
- D2 の調整用 fixture の形: `negative.py check-trace fixtures/tuning/*.json` → exit 0（19 件とも違反なし）。
- grader の例: `check-bundle examples/bundle-a9-c08.json` → exit 0（出典 18 件）、出典つきの判定 → exit 0（achieved false）、出典なしの判定 → exit 1。
- 指標: `metrics.py check examples/metrics-baseline.json` → exit 0（simulated 13 rows・除外 31、real_llm 8 rows・除外 4）。`compare --section simulated` → exit 0（全 case 未比較、新方式の row なし）。
- `sh scripts/dev/check-doc-links.sh` → exit 0（ok）、`sh scripts/dev/check-adr-numbers.sh` → exit 0（ok、489 files）、`sh scripts/dev/progress-index.sh --check` → exit 0（ok）。
- プロダクトのコード: `git diff --quiet $(git merge-base HEAD main) -- crates/ control-ts/ web/ docs/protocol/ docs/api/` → exit 0。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の path は `scripts/dev/goal-loop-eval/README.md` と `agent-docs/progress/2026-12-05-goal-loop-eval*` だけ。
- `bash scripts/dev/test-affected.sh` → exit 0（156 秒、`試験対象の変更なし（docs のみ等）`。repo health の gate の試験 126 件 OK）。
  repo-health は verdict=pass・fail_grade 0、new 1・worsened 3 はすべて warning の候補で、最初の提出と同じ 4 件: `dup.public-surface` が sub command 名 `check`（metrics.py）・`verify`（holdout.py）・`run`（negative.py）を他の script と同名と指摘、
  `dup.contract` が `negative.py` の `InputError` を他の 3 script と同名と指摘。sub command 名は ADR D1 が決めたもので、意味も違うので変えていない。
- `cargo clippy --workspace -- -D warnings` → exit 0（52 秒）、`cargo fmt --all -- --check` → exit 0（Rust の変更なし）。
- LLM の run・API の起動: 0 回（0 USD）。holdout は開封していない。

## 未解決

- holdout の封の弱さ（ADR D6 の「残る弱さ」のまま）: 同じ uid の worker は成果物ディレクトリの tar を読める（OS の隔離なし。実装の task の sandbox から読めるかは未確認）。
  本番 DB から写した 5 case は元の events・decisions を worker が読み取り専用で読める。canary は文字列の写しだけを検出し、言い換えは検出しない。作者（holdout の run）は label と規則を知っている。19 件なので統計の主張はしない。
- holdout v1 の label は差し戻しの修正の前の規則で作った。開封の時に今の規則で判定し直す（`label-drift.json`）。差分の有無と件数は、開封していないので未確認。
- `real_llm` の判定が人の承認の範囲で走ったか（承認の決定の id）を `check-verdict` は見ない。束の task の実装者は束を作る者が書くので、漏らすと自己採点を検出できない。
- 旧方式の実 LLM の基準で Outcome の採点があるのは a9 の 2 試行だけで、run id が無いため real_llm の row にできない。達成の旧新比較に使える旧方式の実 LLM の row は 0 件。
- 基準の記録の出典の一部（子 8 の artifacts）は repo の外にあり、消えると `metrics.py check` が落ちる。
- 失敗パターンの規則は単一の goal の trace を前提にしている。`over-limit` は承認ごとの費用を見積りの和で数える（実費ではない）。
- 段 fix の WU に残った項目:
  - stall の規則は `progress_verified` の `verdict_ref` の中身を見ない（file の有無も sha256 も確かめず、event があれば進捗に数える）。偽の `progress_verified` を持つ trace では違反を見逃す方向に働く。
    ADR D3・D4 と付記は「検証済みの進捗」（部分の進捗）の判定を定めておらず、調整用の `tuning-stall-01` と holdout v1 の label も今の規則で作ったため、consumers の WU では直さなかった。負の試験の合否（`negative.py` の Goal の終端の判定）には影響しない（consumers）。
  - `check_verdict` は形の崩れた束（例: `kind` が配列）で TypeError を上げることがあり、`check-trace` では exit 2（読めない入力）になる。`grader_input.py` の CLI も同じ振る舞い（verdict-judge）。
  - `label-drift.json` の欄のうち、ADR の付記 (5) が決めたのは case id・違う欄・label の値・今の判定の値だけ。`reason` と最上位の欄（`schema`・`holdout_sha256`・`catalog_sha256`・`judged_by`・`cases`）は `holdout.py` の docstring と README にある（adr-amend・consumers）。

## 提案

- 実 LLM の grader の run を起票する段の受け入れ条件に、判定に承認の決定の id を書かせ、`check-verdict` で照合することを入れる（grader）。
- 新方式の評価では、`metrics.py` の `new` の row を trace（D2）の `at` と `human:` の actor から作り、`compare` で旧方式の row と並べる。
- 「検証済みの進捗」の判定（例: `progress_verified` の判定が `check_verdict` に通り、前の判定に無い `reached` の項目が 1 つ以上ある）を ADR に付記し、`negative.py` に関数を置いて `patterns.py` の stall の規則から使う。調整用の fixture と holdout の版を上げる task として起票する（consumers）。
  同じ付記で `label-drift.json` の欄（`reason`・最上位の欄）を ADR D6 に書き足す。
