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
- 送信は `roadmapDecideAction` と同じ `useActionResult` の流れで、panel の中の `RoadmapOutcomes` が持つ。key は呼び出し元
  （`ProjectControllerSection`）と同じ `projectKeys.detail(project_id)` なので、成功すると Roadmap と履歴を読み直す。送信中
  （記録の送信中、または呼び出し元の操作の `pending` の間）は button が disabled で、submit も送らない。結果（403・422 の
  `detail` を含む）は Outcome の表の下の `ActionResultView` にそのまま出す。
- 画面は到達を判定しない（D8）。root を選ばない `reached` もそのまま送り、Rust の 422（`roadmap_evidence_*`）を出す。

## 範囲の検査の不合格と直し方（attempt 1）
- 前回の run は送信の結線のために `web/features/projects/project-controller-panel.tsx` に props を 2 つ足し、計画の範囲の検査
  （許すのは `project-roadmap-panel(.test).tsx` と `agent-docs/progress/` だけ）に落ちた。
- 直し方: `project-controller-panel.tsx` を WU の base に戻し、送信を panel の中に移した。`ProjectRoadmapPanel` の props は base と
  同じ（`roadmap`・`history`・`pending`・`onDecide`）で、呼び出し元は変えていない。

## 実装前 brief
1. 根本原因: Roadmap panel が提案の版の Outcome の中身を描かず（差の id だけ）、到達の記録の API（ADR 2026-12-06-goal-loop-controller-holder
   D6 の唯一の経路）を呼ぶ画面が無かった。症状は監査の行 1（目標と達成条件が提案の段階で読めない）と行 6 (c)（`pc/reach-record` の
   待ちを人が画面から解けない）。
2. 責務 owner: `web/features/projects/project-roadmap-panel.tsx`（Roadmap の表示と人の操作。到達の記録の送信もここ）。
3. 既存の再利用先: `GET …/roadmap/history`（提案の版の Outcome）、`POST …/roadmap/outcomes/{oid}/status`、`useActionResult`・
   `ActionResultView`、`projectKeys.detail`、`roadmapDecideAction` と同じ `ActionTarget` の形、既存の試験 file `project-roadmap-panel.test.tsx`。
4. 選択肢: (a) panel の中の component（`RoadmapOutcomes`）が `useActionResult` を持って送る、(b) panel は form と `ActionTarget` を作るだけにし、
   送信は呼び出し元の `actions.run` に渡す。前回は (b) を採ったが、呼び出し元の file が WU の範囲の外で検査に落ちた。今回は (a) を採った。
   hook も key も decide と同じなので、invalidate・誤りの本文の出し方・二重送信の防止は同じ実装を使う。
5. 新しい状態・分岐・fallback・port: 無し（`useActionResult` の instance を 1 つ panel の中に置いた。API の欄・props は足していない）。
6. 撤去対象: 無し（置き換えた仕組みは無い）。
7. 不変条件: 到達の記録は人の操作でだけ、正しい path と 3 欄の本文で 1 回送る／送信中（記録・呼び出し元の操作のどちらでも）は送らない／
   画面は到達を判定しない（API の誤りをそのまま出す）／提案の行には記録の操作を置かない。下の試験で確かめる。

## 変えた file
- `web/features/projects/project-roadmap-panel.tsx`: `roadmapOutcomeStatusAction`・`outcomeStatusInput`・`OutcomeStatusInput`・
  `ROADMAP_OUTCOME_STATUS_ACTION_ID`、form（`OutcomeStatusForm`）、Outcome の表と送信を持つ `RoadmapOutcomes`、提案の Outcome の一覧。
- `web/features/projects/project-roadmap-panel.test.tsx`: 既存の 4 件はそのまま通し、試験を 5 件足した。
- `web/features/projects/project-controller-panel.tsx` は変えていない（base と差分 0）。

## 足した試験（`project-roadmap-panel.test.tsx`）
既存の 4 件は提案の差の id と決定の POST だけを見ていて、提案の Outcome の中身と到達の記録の送信を検出できない。node 環境の vitest には
DOM が無く React の hook を描画の外で動かせないので、`useActionResult` だけを `vi.mock` で偽物に替え（`ActionResultView` などは本物）、
panel が `run` に渡す送信先・key・pending・結果の表示を確かめる。
- 「提案の行に提案の版の Outcome の id・title・acceptance を出し、差の id も残す」（G1。提案の行に記録の操作が無いことも見る）
- 「承認済みの版の Outcome の行に記録の form を置き、担った root を候補に出す」（承認済みでない版・取り下げの Outcome には置かない。描画だけでは送らない）
- 「人の操作で 1 回だけ、roadmap.rs の契約の path と本文 {status, evidence_refs, reason} を送る」（form の submit で `run` が 1 回、
  target は `POST /api/projects/01P/roadmap/outcomes/o1/status` と 3 欄の本文、key は `["projects","detail","01P"]`、id の URL encode、
  root 未選択でも画面が止めないこと）
- 「送信中は記録の button を押せず、submit しても送らない」（記録の送信中と、呼び出し元の操作の送信中の両方）
- 「API の誤り（403・422）の本文をそのまま出す」（`results[ROADMAP_OUTCOME_STATUS_ACTION_ID]` を `role="alert"` で出す）

## 証拠（提出時の HEAD で実行）
- `corepack pnpm@12.6.0 -C web exec vitest run features/projects/` → exit 0、8 files・45 tests passed（roadmap panel は 9 件）
- `corepack pnpm@12.6.0 -C web exec tsc -b` → exit 0
- `corepack pnpm@12.6.0 -C web exec biome check features/projects/` → exit 0（22 files）
- 計画の範囲の検査（`sh "$CELERIS_WU_SCOPE_PATHS"` の path から許す path を除く）→ exit 0。変更は
  `agent-docs/progress/…/roadmap-panel.md`・`project-roadmap-panel.tsx`・`project-roadmap-panel.test.tsx` の 3 file。`crates/` の変更は無い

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
- decide の送信は呼び出し元（`ProjectControllerSection` の `actions`）、到達の記録の送信は panel の中の `useActionResult` で、
  instance が 2 つある（結果の表示も decide は panel の下、記録は Outcome の表の下）。呼び出し元の file を範囲に持つ WU（controller-panel）で、
  decide の送信も panel に寄せて 1 つにするかを判断できる。この WU では範囲の外なので変えていない。
