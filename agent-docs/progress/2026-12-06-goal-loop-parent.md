---
title: goal-loop 親 戦略実行基盤の実用化（Strategy Layer v1 の未達の解消、Goal-driven closed loop）
tasks: [01M9297Q5X48W0KRTP7Q02MFMS]
status: running
updated: 2026-12-06
---
# goal-loop 親 戦略実行基盤の実用化

完了日: 未完了（親の計画 v1 の段 sync を終えた時点。親の完了は最終レビューが決める）

親 01M9297Q5X48W0KRTP7Q02MFMS は子の取りまとめ。この file は親の計画 v1（人が 2026-12-06 16:07Z ごろ承認）の現在地・未達の Outcome・待ちと再開条件・担当を書く。
基準は `git merge-base HEAD main`（WU では `$CELERIS_WU_BASE`）。DB の値は本番 DB を `sqlite3 'file:/local/celeris/data/db/celeris.sqlite3?mode=ro'` で読んだもの
（2026-12-06 16:2xZ 時点、書き込みなし）。

## 結論

- 子 1〜8 は全て `done`。task の done は Outcome の到達ではない。
- 案件の Roadmap は版 1 が `proposed`（人の承認なし）。Outcome の到達の記録（`project_roadmap_outcome_events`）は 0 件。o1〜o4 は全て未達。
- 親の計画 v1 の決定 `item5-real-llm`・`item6-soak`・`item7-shadow` は、人が 3 件とも案 a を選んだ（2026-12-06T16:07:43Z、外部の運用者が取り次ぎ）。
  後の子は決定ではなく、先行の子の done と人の操作（Roadmap 版 1 の承認・本番 config の変更・unit の起動）を待つ。
- 段 sync で、この branch に main を取り込んだ（`git merge --no-edit main` は fast-forward。子 8 の closeout の commit
  「goal-loop 8 closeout: 進捗を仕上げる（範囲 7 項目・弱点と観測の扱い・LoC・費用・壁時計・未解決）」を含む）。code は変えていない。

## 子 1〜8 の終端

| 子 | task | 終端 | 終端の時刻（`tasks.updated_at`） | 進捗 |
|---|---|---|---|---|
| 1 現状監査・失敗の再現・戦略の文書 v1 と承認の一覧 | 01M9297Q66MS329DFNS1R0QBN4 | done | 2026-12-05T23:29Z | [2026-12-05-goal-loop-1.md](2026-12-05-goal-loop-1.md) |
| 2 既知の不具合の修復 | 01M9297Q6DFJ8AMHNJ404ZJTH4 | done | 2026-12-05T15:26Z | [2026-12-05-goal-loop-repair.md](2026-12-05-goal-loop-repair.md) |
| 3 評価の土台（LLM 0） | 01M9297Q6M1VDC601S2WPFB1CV | done | 2026-12-06T02:51Z | [2026-12-05-goal-loop-eval.md](2026-12-05-goal-loop-eval.md) |
| 4 木の節点でない task の worker の決定の記録 | 01M92GVGVFVPG1SH43Y73MEJ1Q | done | 2026-12-05T13:20Z | [2026-12-05-goal-loop-nontree-decisions.md](2026-12-05-goal-loop-nontree-decisions.md) |
| 5 識別実験 A controller-holder | 01M948W2SXTVQHJQ8Z946QMG8G | done（support） | 2026-12-06T03:17Z | [2026-12-06-goal-loop-exp-a.md](2026-12-06-goal-loop-exp-a.md) |
| 6 識別実験 B tree-holder | 01M948W2WMVP9H76CT6W5VHRE7 | done（support） | 2026-12-06T03:57Z | [2026-12-06-goal-loop-exp-tree-holder.md](2026-12-06-goal-loop-exp-tree-holder.md) |
| 7 戦略の文書 v3（selected controller-holder） | 01M94P3J06WCCJG70G4E7XTGDR | done | 2026-12-06T04:05Z | [2026-12-06-goal-loop-v3.md](2026-12-06-goal-loop-v3.md) |
| 8 本実装 controller-holder | 01M94RJWH9PB5WQJCKZ2NXWCDQ | done | 2026-12-06T15:50Z | [2026-12-06-goal-loop-impl.md](2026-12-06-goal-loop-impl.md) |

## 未達の Outcome

Roadmap 版 1（案件 01M2WTS3DKNZBSZ2JMVB4CZMBW、`proposed`、提案は CoS 2026-12-05T05:01Z、`decided_by` は空）の Outcome。到達の記録は人だけが付ける。

| Outcome | 内容 | 状態 | 扱う子 |
|---|---|---|---|
| o1 | 上位目標を保持した閉ループが、非本番の実 LLM で失敗→pivot→達成に到る | 未達（実 LLM の run 0。子 8 の E2E は LLM 0） | real-llm-loop |
| o2 | 人が既存の Web・Chat・overview で目標と戦略を辿り、議論・修正・採否ができ、結果が実行に反映される | 未達 | ui-path |
| o3 | 隔離環境での長時間実行と復旧を評価した | 未達（2026-11-06 の soak は 9.6h で中断） | soak |
| o4 | 本番 shadow の観察と、限定 canary の提案・観察 | 未達（本番のこの案件の controller の mode は off） | shadow |

## 決定と後の子の再開条件・担当

決定 3 件は回答済み（`decisions.status = answered`、回答は案 a、`answer.by` は `operator:claude-code`、note に人 rmaeda の決定の取り次ぎと書かれている）。
後の子の担当の選び方は celeris が決める（ADR-0069）。下の「担当」は再開に要る操作をする主体。

| 子（unit） | 待つ決定と回答 | 再開（開始）の条件 | 担当 |
|---|---|---|---|
| repair-decider | なし | 段 sync の統合（integrate-sync） | 計画の子（worker）。失敗の root の扱いは ADR 2026-12-06-goal-loop-controller-holder の付記で決めてから実装 |
| repair-runtime | なし | 段 sync の統合 | 計画の子（worker） |
| real-llm-loop | `item5-real-llm` = a: USD 60 以下・24 時間以内・失敗パターン 2 種以上を各 2 試行以上・非本番の一時 daemon と一時 DB・承認の期限 2027-01-31 | repair-decider が done。上限に達するか費用が不明になったら止まる | 計画の子（worker）。期限 2027-01-31 を過ぎたら人に承認を取り直す |
| ui-path | なし | repair-decider が done | 計画の子（worker） |
| soak | `item6-soak` = a: 24 時間・USD 40 以下（stub 中心）・home-dev 上の別 uid か専用の systemd unit・HPC なし・本番に触れない | 段 verify の統合の後、repair-runtime が done。専用の unit の起動と停止は人が行う（計画では人の check） | 人（unit の起動・停止）と計画の子（評価と raw） |
| shadow | `item7-shadow` = a: この案件だけ・7〜14 日・shadow で起きる評価の run に USD 5 の上限・期限は開始から 14 日 | real-llm-loop が done。さらに人が (1) Web で Roadmap 版 1 を承認し、(2) 本番 config に `[project_controller] enabled = true` とこの案件の mode shadow を足し、(3) daemon を再起動する。回答 a は Roadmap 版 1 の承認でも config の変更でもない。config の変更と再起動は、始める時点で運用者が人にもう一度確かめる | 人（Roadmap の承認・config・再起動）と計画の子（preflight・観察・canary の提案）。canary の効果は別の決定で聞き、有効にしない |
| closeout | なし | 段 rollout の統合 | 計画の子（worker）。未達があれば反証された戦略・次の戦略・再開条件・担当を書き、人の決定を求めて止まる |

Roadmap 版 1 の承認の影響: 子 7 の進捗（[2026-12-06-goal-loop-v3.md](2026-12-06-goal-loop-v3.md)）は「人が版 1 を承認すると v3 は実行の入口で `strategy_stale` になり、
版 1 に合わせた v4 が要る（CoS が起票する）」と書いている。v3 の本実装（子 8）は版 1 の承認より前に起票済みで done。shadow のために人が版 1 を承認した後に v3 を
参照する起票が要るなら、CoS が v4 を起票する。

## 子 8 の『未解決』の各行の担当

子 8 の進捗 [2026-12-06-goal-loop-impl.md](2026-12-06-goal-loop-impl.md) の「未解決」の表の 11 行を、この計画の子に割り当てた。

| 子 8 の未解決 | 扱う子 | 備考 |
|---|---|---|
| 本物の root で grader の判定を作る主体（独立した grader の run）が無い。負の試験の case (b) を新方式で取り直す | real-llm-loop | 既存の goal_grader と check-verdict の上に置く |
| 子 2 の (b) 行の無い案件の見送りが warn だけ | 残すもの | 担当は親の取りまとめ（CoS）。再開の条件は本番の log にこの warn が出たとき。見送りを event にすると高 risk の class `events` の設計 review が要る |
| 子の終端を待つ親の reviewer run が再起動ごとに 1 件増える（実験 B） | repair-runtime (1) | soak の前提 |
| Roadmap の無い案件では到達を記録できない（D6） | 残すもの | 担当は人（Roadmap 版 1 の承認）。shadow の開始の前提に入れた（上の表） |
| infra に分類された failed の root で `pc/infra-wait` が来ない retry を待ち続ける（受信箱 0 件） | repair-decider (1) | ADR の付記の後に実装。real-llm-loop の前提 |
| strategy root の grader 未達は受信箱に出ず、CoS 入力と待ちの note だけ（ADR D3 の設計どおり） | 残すもの | 担当は CoS。再開の条件は CoS が次の版を作らない待ちが観察されたとき（real-llm-loop・shadow の観察で見る） |
| TS の規則 7（`pc/root-in-flight`）が規則 9a（`pc/no-grader`）より先に当たる順が ADR D5 に無い | repair-decider (2) | ADR の付記と試験で順を固定。shadow の前提 |
| `SnapshotDecision.outcome_id` が常に `None` の欄として残る | repair-decider (3) | snapshot の形・TS・Rust の効果の変更は同じ段の鎖に置く |
| `long-horizon-pilot/driver.py` が撤去済みの project の `auto_integrate` を PATCH して HTTP 422 | repair-runtime (2) | `PATCH /api/v1/repos/{id}` に替える |
| test-affected の一覧に無い pilot の試験 6 件の合否が未確認 | repair-runtime (2) | 通して一覧に足すか、通らない理由を書く |
| `no_progress:<epoch>:1` を E2E で出していない（Rust・TS の単体が見る） | 残すもの | 担当なし。単体の試験が守る。E2E に足す計画は無い |

計画にあって子 8 の未解決に無いもの: 2026-11-06 の 24h soak が別 task の worker の `pkill -f daemon_soak` で中断した件は repair-runtime (3) が扱う（戦略層 v1 から継承した未達）。

## 変更

- 「goal-loop 親 sync-main: 親の進捗に子 1〜8 の終端・未達の Outcome・決定と再開条件・子 8 の未解決の担当を書く」 — この file を足した。main の取り込みは fast-forward
  で、merge の commit は無い。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

main の取り込みの後、この file の commit の後に実行した。main との差分はこの file だけ（`git diff --name-only $(git merge-base HEAD main) HEAD` が 1 行）。
子 8 の code は main 側で子 8 の closeout が検査している（[2026-12-06-goal-loop-impl.md](2026-12-06-goal-loop-impl.md) の「証拠」）。

- `git log --format=%s HEAD | grep -q '^goal-loop 8 closeout: 進捗を仕上げる'` → exit 0。
- `git diff --quiet $(git merge-base HEAD main) HEAD -- . ':(exclude)agent-docs/progress/'` → exit 0。
- `sh scripts/dev/check-doc-links.sh` → exit 0。`sh scripts/dev/progress-index.sh --check` → exit 0。
- `CELERIS_WU_BASE=$(git merge-base HEAD main) bash scripts/dev/test-affected.sh` → exit 0（「試験対象の変更なし（docs のみ等）」、repo-health verdict pass・新規 0・悪化 0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。

## 未解決

- o1〜o4 は未達（上の表）。親の closeout は、後の子が全て終端になった後に依頼の原文の「最重要の完了条件」を証拠で照合する。
- Roadmap 版 1 の承認は人が Web で行う（shadow の前提）。案件の brief の next_actions・waiting_on はこの WU では確かめていない（未確認。closeout が読み取り専用で確かめる）。

## 提案
