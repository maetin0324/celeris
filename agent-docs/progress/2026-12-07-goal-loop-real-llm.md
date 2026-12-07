---
title: 非本番の実 LLM の閉ループ検証（承認の一覧の項目 5、o1）と独立 grader の run
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: running
updated: 2026-12-07
---
# 非本番の実 LLM の閉ループ検証（承認の一覧の項目 5、o1）と独立 grader の run

完了日: 未（running）

goal-loop 親 01M9297Q5X48W0KRTP7Q02MFMS の子 real-llm-loop。人の決定 `item5-real-llm` の回答（USD 60 以下・24 時間以内・失敗パターン 2 種以上を
各 2 試行以上・非本番の一時 daemon と一時 DB・承認の期限 2027-01-31）の範囲で行う。設計の正本は
[ADR 2026-12-07-goal-loop-real-llm-loop](../adr/2026-12-07-goal-loop-real-llm-loop.md)。実 LLM の raw の取り込み先は同名 dir の `raw/`（unit real-eval が作る）。

## 計画（WorkUnit）と現在地

| unit | 内容 | 状態 |
|---|---|---|
| adr | ADR（D1〜D7）とこの進捗 file | 済（この WU） |
| integrate-design | 段の統合 | 未 |
| grader-run | ADR D1: reviewer run が `goal-grader/<o>/` に束と判定を書き、goal_grader が reviewer run id で照合する | 未 |
| pilot-loop | ADR D2・D3・D4・D7: C11（pivot）・`--seeds`・累計の上限と止める条件・raw の形・runbook・決定 `real-llm-pilot-run`（LLM 0 で確かめる） | 未 |
| integrate-build | 段の統合 | 未 |
| holdout-compare | ADR D5: holdout v1 の開封（決定 `goal-loop-holdout-open`）と旧新比較（simulated） | blocked（開封の人の答え待ち） |
| real-eval | ADR D4・D6: 人が流した実 LLM の raw の取り込み・`summary.json`・指標・case (b) の取り直し | 未（人の pilot の後） |
| integrate-eval・closeout・integrate-close | 統合と仕上げ | 未 |

実 LLM の pilot は人（運用者）が ADR D7 の手順で流す。worker は流さない（ADR D7 の理由）。

## 変更
- ADR `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` を足した（WU adr）。見出しは D1 独立 grader の run、D2 実 LLM の case と試行、
  D3 予算と止める条件、D4 raw と指標、D5 holdout の旧新比較、D6 負の試験 case (b) の取り直し、D7 人の手順。code は変えていない。
- 要点:
  - D1: grader の主体は root の final review の既存の reviewer run。束 `bundle.json` と判定 `verdict.json` は reviewer run が書く（dispatcher は束を組まない）。
    全ての grader の kind で束の `bundle_id` を `review:<reviewer run id>:<outcome id>` にし、real_llm は `grader.run_id` も reviewer run id にする。
    goal_grader は外れを `grader_run_mismatch`・`no_reviewer_run` で `rejected` にする。`check-verdict` の規則は変えない。判定の `grader.usd` は 0 と書き、
    費用は reviewer run の `WorkerFinished.usage.cost_usd` から取る。
  - D2: 12 試行 = case `C11`（新規の pivot の case）・`C06`（wait-after-answer）・`C10`（refuted-retry）× arm `new`・`old.passive` × seed 1・2。
  - D3: 1 試行の上限 C11 6.0 USD・7200 秒、C06・C10 3.5 USD・3600 秒。上限の和 52.0 USD、累計 60 USD で止める。費用の欠測で止める。
    壁時計は最初の試行から 82800 秒。承認の json の `expires_at` は `2027-01-31T14:59:59Z`。
  - D4: `--out` は `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm`。`summary.json`（`celeris.goal-loop-real-llm-summary/1`）と
    `metrics-real-llm.json`・`metrics-simulated.json` を分ける。
  - D5: holdout v1（19 case、sha256 `43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f`）を、時点 T で切った trace に旧方式（`closed_unmet` の close）と
    新方式（control-ts の `decide`）を当てて比べる。
  - D6: 取り込んだ raw の new の arm だけを `raw/lh-new/` に分け、`negative.py run --lh-raw` で case (b) を取り直す（期待 exit 0）。old.passive は対照。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- この WU は文書だけを足した。検査の結果は報告（result.json の summary）に書く。

## 未解決
- 実 LLM の raw はまだ無い。受け入れ条件 1（反証・pivot・独立 grader の到達・費用・時間・人手介入）は、人が ADR D7 の手順で pilot を流し、unit real-eval が
  取り込むまで未達。担当: 人（運用者）が pilot、unit real-eval が評価。再開の条件: unit pilot-loop が出す決定 `real-llm-pilot-run` への人の答え。
- ADR D3 の run の種類ごとの USD の内訳は見込みで、未計測。実測は raw の `usd_by_role` に出る。見込みを超えても、試行の上限と累計 60 USD で止まる。
- 承認の json の `account`・`model`・`--llm-config` の中身は人が決める（未決）。
- holdout-compare は開封の決定 `goal-loop-holdout-open` への人の答えを待つ（blocked）。
- C11 の seed の具体（計測の対象・A と B の手）は unit pilot-loop が決める。ADR D2 は「B を public の材料に書かない」「A は計測で反証される」だけを決めた。
- reviewer run の grader の指示文で実 LLM の reviewer が形どおりの束を書けるかは未確認（stub でしか通していない状態で pilot に入る）。書けなければ
  goal_grader が `rejected` にし、達成にならない（成功に数えない）。

## 提案
- 失敗パターン `duplicate-create`（C07）は今回の 12 試行に入れなかった。再起動・再配送の重複は E2E（controller-holder D7）で確かめている。
  実 LLM でも確かめるなら、人の別の承認で C07 × 2 arm × 2 seed を足す。
- 実 LLM の reviewer が束を書けなかった場合（上の未解決の最後）の次の戦略として、dispatcher が goal と task の出典だけを決定的に書き、reviewer は根拠の出典だけを
  足す形を候補に残す（ADR D1 の却下した案「dispatcher が束を全部組む」とは別。採るなら ADR の付記で決める）。
