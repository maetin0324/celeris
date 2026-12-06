---
title: goal-loop 8 本実装 controller-holder（案件 controller が目標を持ち、検証済みの grader の判定を到達の入力にする）
tasks: [01M94RJWH9PB5WQJCKZ2NXWCDQ]
status: running
updated: 2026-12-06
---
# goal-loop 8 本実装 controller-holder

親 01M9297Q5X48W0KRTP7Q02MFMS（戦略実行基盤の実用化）の手順 4 の本実装。正本は `strategy/goal-loop/v3.json`（task 01M94P3J06WCCJG70G4E7XTGDR の成果物、
sha256 `b7ae34dad6ba35e34c5f12e3f74f4eae5429352307ffb1315db4ce3559172e8c`）の selected の候補 controller-holder。人は 2026-12-06T03:53:32Z に決定
`strategy-approve-v3` を approve と答えた（human:web）。契約は [ADR 2026-12-06-goal-loop-controller-holder](../adr/2026-12-06-goal-loop-controller-holder.md)。
基準は `git merge-base HEAD main`（WU では `$CELERIS_WU_BASE`）。

この file は WU adr が作った骨組み。各 unit が自分の行を埋め、unit closeout が仕上げる。

## 範囲 7 項目（v3 の本実装の範囲。approvals 項目 5〜8 は含まない）

| 項目 | ADR の節 | unit | 試験の接頭辞 | 変えた code | 試験の名前 | commit（件名） | 結果 |
|---|---|---|---|---|---|---|---|
| 1 到達の条件を 1 か所にする | D1 | snapshot-reach | `goal_loop_reach_` | 未 | 未 | 未 | 未 |
| 2 grader の判定を check-verdict で検証して到達の入力にする | D2 | grader-review | `goal_grader_` | 未 | 未 | 未 | 未 |
| 3 grader 未達なら試行を重ねず replan か escalate | D3 | ts-decider・effects | `goal_loop_` | 未 | 未 | 未 | 未 |
| 4 答えた問いの後は次の行動へ、同じ問いを繰り返さない | D4 | ts-decider・effects | `goal_loop_` | 未 | 未 | 未 | 未 |
| 5 grader の無い Outcome は到達にしない | D5 | snapshot-reach・ts-decider | `goal_loop_reach_`・`goal_loop_` | 未 | 未 | 未 | 未 |
| 6 controller は reached を書かず人に到達の記録を求める | D6 | effects・ts-decider | `goal_loop_` | 未 | 未 | 未 | 未 |
| 7 本物の tick の E2E（非本番、実 LLM なし） | D7 | e2e-a・e2e-b（と pilot-fixes） | `goal_loop_impl_e2e_a_`・`goal_loop_impl_e2e_b_` | 未 | 未 | 未 | 未 |

v3 cost.note の受け入れの検査:

| 検査 | 対応する節・unit | 結果 |
|---|---|---|
| (i) `python3 -I scripts/dev/goal-loop-eval/negative.py run` が exit 0 | D7・e2e-b | 未 |
| (ii) 実験 A の 4 入力と B の 2 組を本物の tick で流し、未達は achieved にも reached にもならず理由・次の行動・再開条件が残る。合格は人への到達の記録の要求になる | D7・e2e-a・e2e-b | 未 |
| (iii) `attempts_exhausted`・`root_failed`・`no_progress`・`r1_stall` に人が答えた後、同じ key の待ちが続かない | D4・e2e-a | 未 |
| (iv) 再起動 2 回の後、効果の重複 0 | D7・e2e-a | 未 |
| (v) `crates/task-core/migrations/` の差分 0 | 共通・e2e-a | 未 |
| (vi) 新方式の E2E の trace を `negative.py` と `patterns.py` の 6 種に通して違反 0 | D7・e2e-b | 未 |
| (vii) test-affected・clippy・fmt が exit 0。production LoC・試験 LoC・重複の差分と理由 | closeout | 未 |

## 実験 A の弱点 7 件の扱い

| 弱点 | 扱い | ADR の節 | 確かめる試験（unit） |
|---|---|---|---|
| A-1 待ちの理由に grader の未達が無い | 直す: evidence_refs・context_refs に `verdict_ref`、理由の先頭に判定の sha256・result・`not_reached` | D3 | ts-decider（`goal_loop_`）、e2e-a |
| A-2 未達の Outcome ごとに余分な root を 1 本起票 | 直す: grader 未達・grader 無しの done の root では次の試行を起票しない | D3・D5 | ts-decider、e2e-a（root は Outcome ごとに 1 本） |
| A-3 人が答えても `pc/attempts-exhausted/waiting` が続く | 直す: 全ての問いの key で答えた key を待たず、key ごとの次の行動へ | D4 | ts-decider・effects、e2e-a |
| A-4 checkpoint の replan は未確認 | 直す: strategy root の grader 未達を `pc/grader-not-reached/replan` に結び、E2E で通す | D3・D7 | e2e-b |
| A-5 grader の無い Outcome は到達しない | 一部を直す: 到達にしないまま `pc/no-grader` で人に記録を求め、wait の理由に「grader が無い」。o1〜o4 の採点器は作らない（人が記録する） | D5 | snapshot-reach・ts-decider、e2e-a（旧 v1 の木） |
| A-6 到達の条件が Rust と TS の 2 か所 | 直す: `root_delivers`・`root_satisfies` を Rust に置き、TS は導出の欄を読むだけ | D1 | snapshot-reach（一致の試験） |
| A-7 snapshot が check-verdict を写さない | 直す: final review の `goal_grader` が check-verdict と goal の一致を通し、snapshot は review の記録だけを読む | D2 | grader-review |

## 実験 B の観測 3 件の扱い

| 観測 | 扱い | ADR の節 | 確かめる試験（unit） |
|---|---|---|---|
| B-1 未達の root が blocked の間 親は抜けず、root を取り消すと親は reviewer の合格で done | B の機構（`ReviewBlocked`）は取り込まない。root・親が終端でも Outcome は open のまま controller が持ち、取り消された root は `root_failed` の問いになる | D2・D3・D7 | e2e-b |
| B-2 次の版なしで答えると同じ質問で止まり直す | 直す: grader に関わる key に判定の sha256 の先頭 16 桁を入れ、同じ判定のままでは聞き直さない | D4 | ts-decider、e2e-b |
| B-3 今の経路で root failed・親 done・受信箱 0 件（v1 の close の再現） | 直す: Outcome が open のまま受信箱に理由と再開条件つきの行が残ることを E2E で確かめる。`negative.py run` が exit 0 | D7 | e2e-b |
| （参考）B §8 束の goal と root の目標の一致 | 直す: `goal_mismatch` と同じ条件（文の集合で比較） | D2 | grader-review |
| （参考）再起動ごとに待っている親の reviewer run が 1 件増える | 残す（範囲の外）。隔離環境の長時間実行の前に CoS が修復 task を起票する | — | — |

## 子 2 の未解決 (a)〜(e) の扱い

| 未解決 | 扱い | 担当 unit |
|---|---|---|
| (a) R1 以外の key に答えた後も `escalateOnce` が待ちを返す | 直す（範囲 4） | ts-decider・effects、e2e-a |
| (b) 行の無い案件の見送りが warn だけ | 残す（範囲の外。E2E に要らない）。理由と担当は「未解決」 | — |
| (c) 途中評価の tick の試験が起動口の直接呼び出しまで | 直す: e2e-b が本物の tick で途中評価と replan を通す | e2e-b |
| (d) `scripts/dev/long-horizon-pilot/test-git-seed.sh` が exit 1 | 直す（E2E の土台の道具） | pilot-fixes |
| (e) test-affected の long-horizon-pilot の一覧に 2 driver の試験が無い | 直す | pilot-fixes |

## v3 との違い

ADR の「v3 との違い」に書いた 3 点（導出の欄を `graders` と `satisfied_outcome_ids` に分けた、goal_grader を controller の root にも付ける、人の根拠の検査を
`root_delivers` にした）。どれも v3 の approach の細部の決め方で、selected の候補・範囲・費用の上限は変えていない。

## 変更（commit の件名）

- `goal-loop 8 adr: controller-holder の本実装の契約の ADR と進捗の骨組み`（WU adr）

## 費用と壁時計

上限 USD 100・壁時計 30 時間（子の work unit の費用の合計）。各 unit の後に本番 DB の runs の usage（読み取り専用）で集計して書く。

| unit | USD | 壁時計 |
|---|---|---|
| adr | 未集計 | 未集計 |

## 未解決

| 事項 | 担当 | 再開の条件 |
|---|---|---|
| 本物の root で grader の判定を作る主体（独立した grader の run）が無い。E2E は判定を置く | approvals 項目 5 の検証の task | 人が項目 5 を承認したとき |
| 子 2 の (b) 行の無い案件の見送りが warn だけ | 親の取りまとめ（CoS） | 本番の log にこの warn が出たとき |
| 子の終端を待つ親の reviewer run が再起動ごとに 1 件増える | 親の取りまとめ（CoS）が修復 task を起票 | 隔離環境の長時間実行（approvals 項目 6）の起票の前 |
| Roadmap の無い案件では到達を記録できない（D6） | 人（Roadmap の提案と承認） | 案件で controller を enabled にするとき |

## 提案

- 無し（WU adr の時点）。
