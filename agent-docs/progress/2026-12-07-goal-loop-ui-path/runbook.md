---
title: goal-loop ui-path runbook（docs/ops/project-controller.md に goal-loop の runbook と最小構成を足す）
tasks: [01M985CY4Z8ZDXJVP7RJZXHNBE]
status: done
updated: 2026-12-08
---
# goal-loop ui-path runbook（WorkUnit runbook）

完了日: 2026-12-08（task の表は `agent-docs/progress/2026-12-07-goal-loop-ui-path.md`。基準は `$CELERIS_WU_BASE`）

## 結論
- `docs/ops/project-controller.md` の末尾に節「goal-loop の実用の runbook と最小構成」を足した。小節は 5 つ: 「最小構成（config の欄）」
  「Roadmap の承認」「controller の mode」「rollback」「画面での辿り方」。
- 最小構成の欄は、非本番の一時 daemon と本番の shadow に要る欄だけ: `[project_controller] enabled`・`allowed_project_ids`、
  `[project_controller.budget] max_usd_per_day`・`max_roots_per_day`・`max_cos_inputs_per_day`、`[script] state_dir`、
  `[review] goal_grader_script`、`[cos] enabled`・`route_candidates`、`[api] listen`。欄ごとに `crates/celeris/src/config` の struct の欄
  （`ProjectControllerConfig`・`ProjectBudgetConfig`・`ScriptConfig`・`ReviewConfig`・`CosConfig`・`ApiConfig`）を書いた。
  本番の shadow では `goal_grader_script` を書かない（ADR 2026-12-06-goal-loop-controller-holder D2「本番 config には書かない」）。
- 本番の操作（config の書き換え・再起動・mode の変更・rollback）は人が実行する手順（コマンドと確認方法）として書いただけで、実行していない。
  本番の controller は `shadow` までに限る（2026-11-27 の人の決定 after-r1 b）と節の頭に書いた。
- 既存の節と重なる手順（領域の上げ方、`pc_rollout.py` の段、rollback の確認、schema の戻し方、Roadmap の API の表）は写さず、その節を指した。
- 「6. まだ済んでいないこと」から P0-F（実 LLM の縮小 pilot の再試験）の行を消した。同じ文書の「4a」が、2026-11-07 の 2 回目の pilot
  （承認 `n1-g7-20261107-1`）で G7 が pass になったと書いている。見出しに消した日を書いた。
- `docs/ops/web-operation.md`・`docs/ops/cos-chat.md` に新しい節への 1 行の参照を足した。

## 変更
- `docs/ops/project-controller.md`: 節「goal-loop の実用の runbook と最小構成」を追加、「6.」の P0-F の行を削除、front matter に task id。
- `docs/ops/web-operation.md`・`docs/ops/cos-chat.md`: 1 行の参照。
- この file。

## 証拠（提出時の HEAD で実行）
- 欄名の照合: 節「最小構成」の表の `<Struct>.<欄>` と toml の例の欄を、`crates/celeris/src/config` の struct の `pub <欄>:` と照合する
  python（`python3 -I -` で実行、file は置いていない）→ 18 件すべて一致、不一致 0。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → `docs/ops/` の 3 file とこの file だけ。
- repo の検査の結果は下の「検査」。

## 検査
提出時の HEAD で実行:
- `bash scripts/dev/test-affected.sh --list` → exit 0、対象なし。`bash scripts/dev/test-affected.sh` → exit 0（「試験対象の変更なし（docs のみ等）」、repo_health_gate: all checks passed）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0、差分なし。
- `sh scripts/dev/progress-index.sh --check` → exit 0（ok）。

## 未解決
- 「6.」の「上の 1〜5 の本番の操作: どれも未実施」の行は消していない。controller の code を含む release の昇格と migration（1・2）は済んでいる（`agent-docs/progress/2026-11-27-strategy-v1.md` の closeout-2 が本番 DB を `mode=ro` で読み、controller の表が 0 件であると記録した）が、
  3（CoS の KB skill の版）を本番で取り込んだかは未確認で、4・5 は未実施のため、行全体は済んでいない。
- 「6.」の残りの行（24〜72 時間の非本番の実稼働、retention の本番での有効化、本番 1 案件の shadow）は 2026-12-08 時点でも済んだ記録が無い（未確認のまま残した）。

## 提案
- 「6.」の「上の 1〜5 の本番の操作」の行を、段ごとの状態（1・2 済み、3 未確認、4・5 未実施）に分けて書き直す。本番の skill の版は人が確かめる。
