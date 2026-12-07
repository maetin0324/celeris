---
title: goal-loop ui-gap-fill controller-panel（再開の条件の表示・Outcome の行の verdict の link・案件で絞った受信箱への link）
tasks: [01M986524ETY7WJGNZVBB27CE8]
status: done
updated: 2026-12-07
---
# goal-loop ui-gap-fill controller-panel（WorkUnit controller-panel）

完了日: 2026-12-07（監査の欠け G2・G3 の表示・G5。親の表は `agent-docs/progress/2026-12-07-goal-loop-ui-path.md` の『9 項目の辿り方』）

## 結論
- G3（行 6 (a)）: 「自動運営」の「待機と人の要件」の待機の理由（`controller-wait-reason`）の下に、段 core（WU wait-resume-api）で足した
  `summary.waiting.resume_note` を「再開の条件: <文>」として出す（`data-testid="controller-wait-resume"`）。`null`・空なら出さない。
  panel の手書きの型 `ControllerSummary.waiting` に `resume_note?: string | null` を足した。文は API の応答のまま（画面で作らない）。
- G2（行 3・行 9）: 「途中目標の到達」の Outcome の行で、`evidence_root_ids` の各 root について、既存の `GET /tasks/{root}/artifacts`
  （`taskArtifactsQuery`、key は `['artifacts', {task}]` で `artifact_produced` の無効化に乗る）の一覧の `artifact.name` に
  `goal-grader/<outcome id>/verdict.json` があるときだけ、`/tasks/<root>?tab=artifacts` への link を出す
  （`data-testid="controller-outcome-verdict"`、`data-verdict-root=<root>`、文は「判定の成果物 goal-grader/<o>/verdict.json（root <root>）」）。
  画面は verdict の中身を読まず、判定もしない。一覧を根拠の root ごとに 1 回だけ取る（`outcomeEvidenceRoots` で重複を除く）。
- G5（行 7 (a)）: 案件の画面の 2 つの「判断待ち」link（panel の「受信箱の判断待ち N 件」〈`data-testid="controller-inbox-link"`〉と
  「途中目標と仕事」の `tree-task-pending`）に `search={{ project: <案件 id> }}` を付けた。数は元から
  `inboxItemsQuery({ project })` で数えているので、移った先の受信箱の絞り込みと数が揃う。
- `crates/` は変えていない。API の欄は足していない（`resume_note` は段 core で入った）ので `docs/api/v1`・`web/api/generated` の更新は無い。

## 実装前 brief
1. 根本原因: (G3) API が返す `summary.waiting.resume_note` を panel の手書きの型が持たず、描いていない。(G2) Outcome の行は根拠の
   root の id の文だけで、goal-grader の判定の成果物へ辿る link が無い。(G5) 2 つの link が `to="/inbox"` だけで、数の絞り込み
   （案件）と移った先の絞り込みが食い違う。
2. 責務 owner: `web/features/projects/project-controller-panel.tsx`（`ProjectControllerPanel` が表示、`ProjectControllerSection` が取得）と
   `web/features/projects/project-detail-view.tsx` の `WorkTree`。
3. 既存の再利用先: `taskArtifactsQuery`（`web/features/artifacts/task-artifacts-view.tsx`）、task 詳細の `?tab=artifacts`
   （`project-overview-panel.tsx` の成果物 link と同じ形）、受信箱の route の `?project=`（案件一覧の link と同じ形）、
   試験の Link の mock（`project-overview-panel.test.tsx` と同じ href の組み方）。
4. 選択肢: (G2) (a) Section で `useQueries` により根拠の root の一覧を取り、名前の一覧を panel の props で渡す（採用。panel は
   props だけで描け、vitest は QueryClient 無しで書ける）、(b) Outcome の行の中で root ごとに `useQuery`（不採用。panel が取得を
   持ち、試験に QueryClient が要る）、(c) API の summary に verdict の有無の欄を足す（不採用。objective が既存の GET を使うと決め、
   `crates/` を変えない）。
5. 新しい状態・分岐・fallback・port: 無し（panel の props `rootArtifactNames` は取得結果をそのまま渡すだけ）。
6. 撤去対象: 無し（旧い経路は無い）。e2e `parity/projects.spec.ts` の `tree-task-pending` の href の期待（`/inbox`）は旧挙動の
   試験なので `/inbox?project=P1` に直した。
7. 不変条件: 再開の条件の文は API の文のまま・`null` なら出さない／判定の名前が一覧にある root だけに link を出し、中身は読まない／
   判断待ちの link は数と同じ案件の絞り込みの受信箱を指す。試験は下の「足した試験」。

## 変更
- `goal-loop gap-fill controller-panel: 再開の条件・verdict の link・案件で絞った受信箱の link を足す` —
  - `web/features/projects/project-controller-panel.tsx`: 型 `waiting.resume_note`、`goalGraderVerdictName`（正本は task-dispatch の
    `review::goal_grader::grader_artifact_name`。web は Rust を読めないので名前の組み方だけを持つ）、`outcomeEvidenceRoots`、
    `verdictRoots`、props `rootArtifactNames`、`controller-wait-resume`・`controller-outcome-verdict`・`controller-inbox-link`。
  - `web/features/projects/project-detail-view.tsx`: `WorkTree` を export し、`tree-task-pending` に `search={{ project }}`。
  - `web/features/projects/project-controller-panel.test.tsx`: Link の mock を href を組む形にし、試験 4 本を足した。
  - `web/features/projects/project-detail-view.test.tsx`（新規）: `WorkTree` の判断待ちの link の試験 1 本。
  - `web/e2e/parity/projects.spec.ts`: `tree-task-pending` の href の期待を `/inbox?project=P1` に直した。

### 足した試験（規約 10）
- `project-controller-panel.test.tsx` ›「G3: summary.waiting.resume_note の文を待機の理由の下にそのまま出し、null なら出さない」:
  文がそのまま待機の理由の後に出ること、`null`・欄なしで `controller-wait-resume` が無いこと。
- 同 ›「G2: verdict.json が成果物の一覧にある root だけ、Outcome の行に成果物の viewer への link を出す」: R1 だけが
  `goal-grader/o1/verdict.json` を持つとき link は 1 本で `href="/tasks/R1?tab=artifacts"`、束（bundle.json）だけの root・別の
  Outcome の判定・一覧未取得の root には出ないこと。
- 同 ›「G5: 受信箱の判断待ちの link は案件で絞った受信箱（?project=<id>）を指す」: `href="/inbox?project=01P"`。
- 同 ›「判定の成果物の名前と根拠の root の重複除き」: `goalGraderVerdictName`・`outcomeEvidenceRoots`・`verdictRoots` の単体。
- `project-detail-view.test.tsx` › WorkTree ›「G5: 判断待ちの link は案件で絞った受信箱（?project=<id>）を指す」。
- 既存の試験で検出できなかった理由: panel の試験は Link を `href="#x"` に潰しており href を見られず、待機の理由は kind・規則・
  details しか見ていなかった。`WorkTree` の vitest は無く、e2e は旧い href（`/inbox`）を期待していた（release gate だけで走る）。
- 試験が不具合を検出することの確認: `search={{ project }}` の 2 行と `resume_note` の描画を一時的に外すと、G3・G5 の 3 本が落ちた
  （3 failed | 10 passed）。戻した後は全部通る。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `corepack pnpm@12.6.0 -C web exec vitest run features/projects/` → 9 file・50 passed
- `tsc -b`（web/）→ exit 0
- `biome check`（変えた 5 file）→ 0 error
- `corepack pnpm@12.6.0 exec playwright test e2e/parity/projects.spec.ts e2e/parity/project-controller.spec.ts`（web/）→ 10 passed
- `sh "$CELERIS_WU_SCOPE_PATHS"` → `web/features/projects/` の 4 file・`web/e2e/parity/projects.spec.ts`・本記録の 6 path だけ（`crates/` なし）
- `cargo fmt --all -- --check`・`cargo clippy --workspace -- -D warnings`・`bash scripts/dev/test-affected.sh` は下の「repo の検査」。

## repo の検査（提出時の HEAD で実行）
- `bash scripts/dev/test-affected.sh` → exit 0（対象は web の typecheck+unit だけ。repo_health_gate は all checks passed、
  tsc -b は通り、vitest は 109 file・787 passed、gateway の node 試験は 110 pass・0 fail）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0

## 範囲の検査の不合格と replan（計画 v2）
- 計画 v1 の範囲の検査（check の 3 番目）が `out of scope: web/e2e/parity/projects.spec.ts` で exit 1 になった。
- 原因: base の `web/e2e/parity/projects.spec.ts` は `tree-task-pending` の href を文字列 `"/inbox"` と完全一致で確かめている。
  この WU の受け入れ条件（判断待ちの link が `/inbox?project=<id>` へ移る）を満たすと、この期待は必ず外れる。v1 の範囲の正規表現は
  `web/features/projects/…`・`web/api/queries/`・`agent-docs/progress/` だけを許し、この spec を許さなかった。
- spec を base に戻せば範囲の検査は通るが、release gate の e2e の全体で `parity/projects.spec.ts` が落ちる。壊れた試験を残すことに
  なるので戻さず、run の結果で計画の問題（plan_issue）を申告した。
- planner が計画 v2 を作り、`web/e2e/parity/projects.spec.ts` をこの WU の範囲に入れ、同じ WU でその spec を playwright で走らせる
  形にした（段 e2e の対象の spec にも parity/projects が入った）。spec の期待は `/inbox?project=P1` で、試験は弱めていない
  （案件の id まで完全一致で確かめる）。
- 計画 v2 の下の run（この節を書いた run）で、tsc -b・vitest・対象の e2e・範囲・repo の検査を提出時の HEAD でやり直した（上の「証拠」と「repo の検査」）。

## 未解決
- 行 7 (b)（受信箱の種類に controller の問いと許可の提案を足すか）はこの WU の範囲外（計画どおり提案に残る）。
- 9 項目を画面の操作で辿る e2e（`web/e2e/work/goal-path.spec.ts`）は WU goal-path-spec が置く。Outcome の行の verdict の link
  （`controller-outcome-verdict`）と再開の条件（`controller-wait-resume`）を辿る手順はそこで使える。

## 提案
- 無し。
