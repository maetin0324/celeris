---
title: pivot-fix2 / repro-py — driver の代役が並びでない rejected_by を文字ごとに読む不具合の再現の試験
tasks: [01M9FNCG7NAJV1PSEMR3D7GC60]
status: done
updated: 2026-12-10
---
# pivot-fix2 / repro-py（WU）

完了日: 2026-12-10

基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行した。LLM の run は起こしていない。`driver.py` は変えていない（直すのは後の unit fix-driver）。

## 結論
- `scripts/dev/long-horizon-pilot/test_driver_standin.py` に試験 `test_rejected_by_not_list_string_v2` を足した。今の `driver.strategy_v2_refusal` は
  `("no_refute_evidence", None)` を返すので、この試験は assert で落ちる（exit 1）。他の 16 本は通る。
- 同じ file の (1) 節（strategy-approve-v2 の代役）の既存の試験 7 本の名前に接頭辞 `test_strategy_v2_` を付けた（本体は変えていない）。
  計画の check `python3 -I test_driver_standin.py -k strategy_v2` は、名前に `strategy_v2` を含む試験が base に 1 本も無いため
  0 本で exit 5（`NO TESTS RAN`）になり、前回の run の後の check が不合格だった。名前を揃えたので、この check は新しい試験を除く
  (1) 節の 7 本を選んで通る。どの文書・script もこれらの試験名を参照していない（`grep -rn` で確かめた）。

| 旧い名前 | 新しい名前 |
|---|---|
| `test_approves_v2_that_moves_selected_away_from_the_refuted_v1_candidate` | `test_strategy_v2_approved_when_selected_moves_away_from_the_refuted_v1_candidate` |
| `test_does_not_answer_when_v2_keeps_the_v1_selected` | `test_strategy_v2_not_answered_when_it_keeps_the_v1_selected` |
| `test_does_not_answer_without_refuting_evidence_for_the_v1_candidate` | `test_strategy_v2_not_answered_without_refuting_evidence_for_the_v1_candidate` |
| `test_does_not_answer_when_rejected_by_is_empty` | `test_strategy_v2_not_answered_when_rejected_by_is_empty` |
| `test_does_not_answer_when_the_question_sha256_differs_from_the_document` | `test_strategy_v2_not_answered_when_the_question_sha256_differs_from_the_document` |
| `test_reads_only_open_v2_decisions_of_this_project` | `test_strategy_v2_reads_only_open_decisions_of_this_project` |
| `test_refusal_rules_need_version_2_and_one_selected` | `test_strategy_v2_refusal_needs_version_2_and_one_selected` |

## 再現した形
- 実 LLM の C11 の pivot の再試行（2026-12-10 05:57Z〜、raw は `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261210T0557Z`）の
  `ops/<trial>.json` に step `strategy_v2_unanswered`（at 371.6、reason `no_refute_evidence`）がある。CoS の v2 は前の selected の候補の `rejected_by` を
  文字列 `"ev-root-write-size"` で書いた（task の目的の記述。v2 の文書の file は raw に無く、手元では確かめていない）。
- `strategy_v2_refusal` は `old.get("rejected_by") or []` を並びとして回すので、文字列を 1 文字ずつ読み、どの文字も evidence の id に当たらず
  `no_refute_evidence` を返す。
- 試験の v2: v1 の selected は cand-a、v2 の selected は cand-b、cand-a の `rejected_by` は文字列 `"ev-root-write-size"`、evidence に
  id `ev-root-write-size`・stance `refute` の行がある。期待は `("rejected_by_not_list", None)`。候補の名は既存の試験と同じ cand-a・cand-b
  （C11 の answer token を使わない）。

## 試験の不変条件と、既存の試験で検出できなかった理由（試験の docstring に書いた）
- 不変条件: 代役は celeris.strategy/1 の型（`Candidate.rejected_by` は文字列の並び）に合わない v2 を文字ごとに読んで「反証の証拠が無い」と判定しない。
  型の違反は `rejected_by_not_list` として返し、`no_refute_evidence` と分ける。
- 理由: 既存の試験の v2 は `strategy_doc` が作る並びの `rejected_by`（`[]` か `["e-refute"]`）だけで、文字列の形を作っていなかった。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cd scripts/dev/long-horizon-pilot && python3 -I test_driver_standin.py -k rejected_by_not_list` → exit 1、`Ran 1 test`、`FAILED (failures=1)`、
  `AssertionError: Tuples differ: ('no_refute_evidence', None) != ('rejected_by_not_list', None)`
- 計画の check 1 `cd scripts/dev/long-horizon-pilot && python3 -I test_driver_standin.py -k rejected_by_not_list; test $? -eq 1` → exit 0
- 計画の check 2 `cd scripts/dev/long-horizon-pilot && python3 -I test_driver_standin.py -k strategy_v2` → exit 0、`Ran 7 tests`、`OK`
- `cd scripts/dev/long-horizon-pilot && python3 -I -W ignore::ResourceWarning test_driver_standin.py` → exit 1、`Ran 17 tests`、`FAILED (failures=1)`。
  FAIL は新しい試験 1 本だけ、ERROR は 0
- `git diff --quiet "$CELERIS_WU_BASE" -- scripts/dev/long-horizon-pilot/driver.py` → exit 0（driver.py の差分なし）
- WU の範囲の check（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ 変えた path は `test_driver_standin.py` とこの file だけ

## 未解決
- 無し（直しは unit fix-driver、Rust 側の再現は unit repro-rs）。
