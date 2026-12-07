---
title: goal-loop ui-gap-fill roadmap-panel（Roadmap panel に提案の Outcome の達成条件と、人の到達の記録の操作を足す）
tasks: [01M986524ETY7WJGNZVBB27CE8]
status: done
updated: 2026-12-07
---
# goal-loop ui-gap-fill roadmap-panel（WorkUnit roadmap-panel）

完了日: 2026-12-07（監査の欠け G1・G4。親の表は `agent-docs/progress/2026-12-07-goal-loop-ui-path.md` の『9 項目の辿り方』）

## 結論
- G1（行 1）: Roadmap panel の未承認の提案の行（`data-proposal`）に、既存の `GET …/roadmap/history` の `versions[].outcomes` から
  提案の版の各 Outcome の id・title・acceptance の箇条を出す（`data-testid="roadmap-proposal-outcomes"`、各行は
  `data-proposal-outcome`。取り下げは「（取り下げ）」）。既存の差の id の表示（追加・取り下げ・条件の変更）は残した。
- G4（行 6 (c)・待ちの解除）: 承認済みの版（`roadmap.status === "approved"`）の、取り下げでない Outcome の行に、人の到達の記録の
  form（`data-testid="roadmap-outcome-status"`、`data-outcome-form=<oid>`）を置いた。送るのは既存の
  `POST /api/projects/{id}/roadmap/outcomes/{oid}/status` の `{status, evidence_refs, reason}`
  （`crates/task-ops/src/roadmap.rs` の `OutcomeStatusInput`、`deny_unknown_fields`）。状態は `reached`（既定）・`in_progress`・`open`
  （`dropped` は版で付けるので出さない）。根拠の root は人が選ぶ: Outcome の担った root（`root_task_ids`）を checkbox の候補に出し、
  候補に無い案件の root は空白区切りの欄に書ける。どちらも `task:<id>` にして送る。
- 送信は `roadmapDecideAction` と同じ `useActionResult` の流れ（`ProjectControllerSection` の `actions.run`）。送信中は button が
  disabled で submit も送らない。結果（403・422 の `detail` を含む）は panel の表の下の `ActionResultView` にそのまま出す。成功すると
  既存の key（`projectKeys.detail`）の invalidate で Roadmap と履歴を読み直す。
- 画面は到達を判定しない（D8）。root を選ばない `reached` もそのまま送り、Rust の 422（`roadmap_evidence_*`）を出す。

## 実装前 brief
1. 根本原因: Roadmap panel が提案の版の Outcome の中身を描かず（差の id だけ）、到達の記録の API（ADR 2026-12-06-goal-loop-controller-holder
   D6 の唯一の経路）を呼ぶ画面が無かった。症状は監査の行 1（目標と達成条件が提案の段階で読めない）と行 6 (c)（`pc/reach-record` の
   待ちを人が画面から解けない）。
2. 責務 owner: `web/features/projects/project-roadmap-panel.tsx`（Roadmap の表示と人の操作の target）。送信は
   `ProjectControllerSection`（`project-controller-panel.tsx`）の `useActionResult`。
3. 既存の再利用先: `GET …/roadmap/history`（提案の版の Outcome）、`POST …/roadmap/outcomes/{oid}/status`、`useActionResult`・
   `ActionResultView`、`roadmapDecideAction` と同じ `ActionTarget` の形、既存の試験 file `project-roadmap-panel.test.tsx`。
4. 選択肢: (a) panel に hook を持たせて自分で送る、(b) panel は form と `ActionTarget` を作るだけにし、送信は既存の
   `actions.run` に渡す。(b) を採った。decide と同じ流れ・同じ pending で二重送信を防げ、panel は hook を持たないので
   node 環境の vitest で handler を直接呼べる。
5. 新しい状態・分岐・fallback・port: 無し（panel の props に `onRecordStatus` と `statusResult` を足しただけ。API の欄は足していない）。
6. 撤去対象: 無し（置き換えた仕組みは無い）。
7. 不変条件: 到達の記録は人の操作でだけ、正しい path と 3 欄の本文で 1 回送る／送信中は送らない／画面は到達を判定しない
   （API の誤りをそのまま出す）／提案の行には記録の操作を置かない。下の試験で確かめる。

## 変えた file
- `web/features/projects/project-roadmap-panel.tsx`: `roadmapOutcomeStatusAction`・`outcomeStatusInput`・`OutcomeStatusInput`・
  `ROADMAP_OUTCOME_STATUS_ACTION_ID`、form（`OutcomeStatusForm`）、提案の Outcome の一覧、`statusResult` の表示。
- `web/features/projects/project-controller-panel.tsx`: `ProjectRoadmapPanel` に `onRecordStatus`（`actions.run([roadmapOutcomeStatusAction(…)])`）
  と `statusResult`（`actions.results[ROADMAP_OUTCOME_STATUS_ACTION_ID]`）を渡す 2 つの props だけ。Objective は
  project-roadmap-panel.tsx だけを変えるとしたが、decide と同じ `ActionResult` の流れに載せる送信の呼び出し元はこの file にしか
  無いため、結線の props だけを足した（範囲の検査の対象の `crates/` は変えていない）。
- `web/features/projects/project-roadmap-panel.test.tsx`: 既存の試験の props を合わせ、試験を 5 件足した。

## 足した試験（`project-roadmap-panel.test.tsx`）
既存の 4 件は提案の差の id と決定の POST だけを見ていて、提案の Outcome の中身と到達の記録の送信を検出できない。
- 「提案の行に提案の版の Outcome の id・title・acceptance を出し、差の id も残す」（G1。提案の行に記録の操作が無いことも見る）
- 「承認済みの版の Outcome の行に記録の form を置き、担った root を候補に出す」（承認済みでない版・取り下げの Outcome には置かない）
- 「人の操作で 1 回だけ、roadmap.rs の契約の path と本文 {status, evidence_refs, reason} を送る」（form の submit の handler を呼び、
  送信 1 回・path・本文の 3 欄・id の URL encode・root 未選択でも画面が止めないこと）
- 「送信中は記録の button を押せず、submit しても送らない」
- 「API の誤り（403・422）の本文をそのまま出す」

## 証拠（提出時の HEAD で実行）
- `corepack pnpm@12.6.0 -C web exec vitest run features/projects/` → exit 0、8 files・45 tests passed（roadmap panel は 9 件）
- `corepack pnpm@12.6.0 -C web exec tsc -b` → exit 0
- `corepack pnpm@12.6.0 -C web exec biome check features/projects/` → exit 0（22 files）
- `bash scripts/dev/test-affected.sh` / `cargo clippy --workspace -- -D warnings` / `cargo fmt --all -- --check` → 下の「repo の検査」
- 範囲: `git diff --name-only $CELERIS_WU_BASE` に `crates/` の path が無い

## repo の検査
提出時の HEAD で実行した。
- `bash scripts/dev/test-affected.sh` → exit 0（対象は web の typecheck+unit だけ。理由: web/ の変更。tsc -b 通過、vitest 108 files・
  782 tests passed、`node --test server/*.test.mjs` 110 pass・0 fail）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0

## 未解決
- goal-path.spec.ts（WU goal-path-spec）で、この form を画面の操作で使う経路（行 6 (c)）を辿る。
- 親の表『9 項目の辿り方』の行 1・行 6 の『確かめた試験』『欠け・対応』の更新は WU closeout が行う。

## 提案
- なし。
