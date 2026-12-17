---
title: goal-loop real-llm pilot-loop launcher-gate-order — launcher の承認の拒否を --llm-config・--cos-route の検査より前に戻す
tasks: [01M991CERW11MWV2QSNN4GF27X]
status: done
updated: 2026-12-08
---
# pilot-loop launcher-gate-order（WU）

基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行。

## commit（件名）
- pilot-loop launcher-gate-order: launcher の承認の拒否を --llm-config・--cos-route の検査と build より前に戻し、拒否の検査を test-launcher-refusals.sh に移して test-affected から走らせる

## 原因
commit「pilot-budget: --seeds と試行の上限・止める条件を pilot_budget.py に置き、pilot の script は呼ぶだけにする」で、承認の判定
（`pilot_budget.py init` → `pilot_gate.check_approval`）が `scripts/dev/long-horizon-pilot-llm.sh` の `[ -f "$llm_config" ]` と
`--cos-route` の検査より後ろに移った。期限切れの承認と `--llm-config /dev/null` で launcher は『--llm-config <toml> is required』を出し、
test-long-horizon-pilot.sh の手順 3 が exit 1 になった。

## 直した順（owner: launcher）
python3 の有無 → `$out` の作成と検査（ledger の置き場） → `pilot_budget.py init`（承認の門。判定はここ 1 か所） →
`--llm-config`・`--cos-route`（config だけ） → node・CARGO_TARGET_DIR → cargo build。pilot_gate.py・pilot_budget.py は変えていない。

## 試験を移した理由
守る不変条件: 承認の門は他の設定の検査と cargo build より先に断る。既存の検出は test-long-horizon-pilot.sh の手順 3 だけで、
その script（一時 daemon・約 1050 秒）は test-affected も release gate も走らせない。新しい
`scripts/dev/long-horizon-pilot/test-launcher-refusals.sh`（daemon・cargo build なし、約 0.4 秒）が 7 件（CELERIS_RUN_ID・承認なし・
期限切れ・範囲外・人でない approved_by・有効な承認で --llm-config /dev/null・--cos-route 空）を exit 2 と文言で確かめ、偽の cargo で
build が起きないことも確かめる。test-long-horizon-pilot.sh の手順 3 はそれを呼ぶだけ（I14 の import の grep は残した）。
test-affected.sh は `scripts/dev/long-horizon-pilot-llm.sh` か `scripts/dev/long-horizon-pilot/` の変更でこの script を走らせる。
直す前の launcher（HEAD の版）でこの script は exit 1（expired で『--llm-config <toml> is required』）になることを確かめた。

## check の結果（提出時の HEAD）
- `bash scripts/dev/long-horizon-pilot/test-launcher-refusals.sh`: exit 0（7 refusals, cargo not started）
- `bash scripts/dev/test-long-horizon-pilot.sh`: exit 0（1154 秒）
- `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh`: exit 0（300 秒）
- `bash scripts/dev/test-affected.sh`: exit 100。4190 件中 4189 passed、1 failed（celeris-campaign::dagbench_process
  recovery_notice_continuation_celeris_after_wait、保険 240 秒切れ。他の重い検査と同時の高負荷下）。同じ 1 件を
  `cargo nextest run --workspace -E 'package(=celeris-campaign) & test(=recovery_notice_continuation_celeris_after_wait)'` で
  流し直して exit 0（6.5 秒）。この WU は script だけを変え、campaign crate に触れていない。test-launcher-refusals.sh は test-affected から走って ok。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0
- `git diff --quiet $CELERIS_WU_BASE -- pilot_gate.py pilot_budget.py tests/fixtures/long-horizon/grader patterns.py grader_input.py`: exit 0

## 未解決事項
- 有効な承認で --llm-config・--cos-route が欠けると、断る前に ledger `<out>/pilot-budget.json` が書かれる（次の init が上書きする。試行は起きない）。
