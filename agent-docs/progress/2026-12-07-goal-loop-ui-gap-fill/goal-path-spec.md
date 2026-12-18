---
title: goal-loop ui-gap-fill goal-path-spec（1 つの案件で 9 項目を画面の操作で順に辿る playwright の spec）
tasks: [01M986524ETY7WJGNZVBB27CE8]
status: done
updated: 2026-12-07
---
# goal-loop ui-gap-fill goal-path-spec（WorkUnit goal-path-spec）

完了日: 2026-12-07（監査の欠け G6。親の表は `agent-docs/progress/2026-12-07-goal-loop-ui-path.md` の『9 項目の辿り方』）

## 結論
- `web/e2e/work/goal-path.spec.ts` を足した。試験は 1 本
  「goal-path: 1 つの案件で目標から成果物まで 9 項目を画面の操作で順に辿る」で、`test.step` が (1)〜(9) の順に 9 段ある。
  各段は `/projects/P1` を開き、親の表の『画面と操作の手順』の通りに link・button を押して進む。
- 画面・API・偽 daemon の helper は変えていない（`fake-daemon.mjs`・`fixture-gateway.ts` に足す物は要らなかった）。
  fixture は `startFixtureGateway({ fixtures, files })`（rich profile）を使い、P1 の概要は rich profile の `projectOverviewFixture`
  をそのまま使う。controller・controller/decisions・roadmap・roadmap/history・authority・`GET /projects/P1`・T1 の成果物の一覧と本文は
  `parity/project-controller.spec.ts` と同じ書き方でこの spec の中に置いた。受信箱は rich profile の P1 の 2 件（decision:D1・plan_gate:T2）。
- 対象の spec 5 本（goal-path・work/project-overview・parity/project-controller・parity/inbox・parity/projects）は 18 passed・2 skipped・0 failed。
  skip の 2 本は `WEB_SHOTS_OUT` が要る screenshot の試験（parity/inbox の既存の skip）。web の e2e の全体は走らせていない。

## 9 段の中身（段の名前 → 押す物 → 確かめる物）
| 段 | 押す物（画面の操作） | 確かめる物 |
|---|---|---|
| (1) 目標と達成条件 | 「長期方針」の折りたたみ「人の依頼文（正本）」 | brief.objective、依頼文の本文、概要の「O1 原目的」、Roadmap の承認済みの版の o1 の acceptance と担った root、提案（第 2 版）の Outcome o2 の title と acceptance（G1）、差の「追加 o2」 |
| (2) 現在の戦略と根拠 | 概要「承認戦略」の成果物 link → viewer の「本文をここで見る」 | 候補の比較の選択、`/tasks/T1?tab=artifacts` の成果物 report-0.md の markdown の本文（根拠） |
| (3) 実測の進捗 | 「途中目標の到達」の o1 の行の `controller-outcome-verdict` | o1 の未達・根拠の root T1・到達の記録なし、概要「検証の状況」、Roadmap の o1 の状態 in_progress、verdict の link の文と移った先の一覧の `goal-grader/o1/verdict.json`（G2） |
| (4) 反証された仮説 | 概要「反証」の Knowledge の参照の「知識を検索」 | 仮説 h2 の文と印「矛盾・反証」、強い警告の contradicted、反証の文、`/knowledge` へ移ること |
| (5) 次の行動・実験 | 概要「現在の実験と Task」の T1 の task link | 「今後の作業」の next_actions、次の再評価（予定なし）、概要「次の検証」、`/tasks/T1` の task 詳細 |
| (6) blocked の理由と再開条件 | Roadmap の o1 の行「到達を記録する」→ root T1 の checkbox・理由 →「記録を送る」 | phase の badge が blocked、`controller-blocked` の案内、待機の理由（escalation・規則 pc/reach-record・`escalate reach_record:o1:…` の行）、`controller-wait-resume` が `再開の条件: <resume_note>` と一致（G3）、brief.waiting_on、到達の記録の POST（G4） |
| (7) 承認の要求 | 提案（第 2 版）の「承認して版を進める」→「受信箱の判断待ち 2 件」の link | 承認の POST、link の文、移った先が `/inbox?project=P1` で見出し「判断待ち（2）」（G5） |
| (8) 費用と予算 | 概要「予算と spent」の task link | `controller-budget-today`（換算費用 3.25 / 20 USD 相当・起票 1 件 / 5）、概要の budget_spent の行（予算 5 USD・2 時間 / 消費 120000 token・1.2 USD）、`/tasks/T1` の task 詳細 |
| (9) 成果物へのリンク | 「成果物」節の「goal-loop: 識別実験と grader の成果物」→ verdict.json の「本文をここで見る」 | 成果物の viewer の本文（`"verdict": "reached"`・`"outcome": "o1"`） |

人の操作の POST は `page.route("**/api/**")` で GET 以外を受けて記録し、偽 daemon には届けない（200 `{}` を返す）。
- 到達の記録: `POST /api/projects/P1/roadmap/outcomes/o1/status`、本文 `{status: "reached", evidence_refs: ["task:T1"], reason: "grader の verdict.json を読んだ"}`
- 提案の承認: `POST /api/projects/P1/roadmap/proposals/2/decide`、本文 `{decision: "approve", note: ""}`
- 試験の最後に、送った POST がこの 2 件だけで、127.0.0.1・localhost 以外への要求が 0 件であることを確かめる（概要の文献の外部 link は押さない）。

## 実装前 brief
1. 根本原因: 監査の行 1・6・8 の表示（提案の達成条件、blocked の再開の条件、今日の使用量）と、人の到達の記録・提案の承認を、画面の操作で
   続けて辿る e2e が無かった（G6）。既存の parity の spec は表示の有無を個別に見るだけで、1 つの案件で 9 項目を順に辿らない。
2. 責務 owner: web の e2e（`web/e2e/work/`）。画面（`web/features/projects/`）と API は先行の WU が足し済みで、この WU は変えない。
3. 既存の再利用先: `startFixtureGateway`（rich profile の P1 の概要・受信箱・task T1）、`parity/project-controller.spec.ts` の fixture の書き方と
   `page.route` による POST の記録、`work/project-overview.spec.ts` の概要の locator（`li[data-item]`・`[data-entry]`・`[data-link]`）、
   `work/artifact-viewer.spec.ts` の成果物の一覧と本文の fixture（`fixtures` と `files`）。
4. 選択肢: (a) 1 本の試験に `test.step` を 9 段置き、各段を `/projects/P1` から始める（採用。objective の指定どおりで、段ごとに失敗の場所が出る）、
   (b) 9 本の試験に分ける（不採用。objective が 1 本の test 名と 9 段の step を指定）、(c) 偽 daemon に P1 の controller の fixture を足す
   （不採用。既存の spec が使う rich profile の応答を変えると他の spec に響く。spec の中の `fixtures` で足りた）。
5. 新しい状態・分岐・fallback・port: 無し（試験 file 1 本だけ）。
6. 撤去対象: 無し（置き換えた試験は無い）。
7. 不変条件: 9 項目は `/projects/P1` から画面の操作で辿れる／画面は API の値（resume_note・budget_today・verdict の名前）をそのまま出す／
   人の操作は正しい path と本文で 1 回ずつ送る／外部ネットワークに出ない。この spec が確かめる。

## 足した試験（規約 10）
- 守る不変条件: 上の 7。
- 既存の試験で検出できない理由: `parity/project-controller.spec.ts` は phase active・waiting null・Roadmap 無しの fixture で、
  `controller-wait-resume`・`controller-budget-today`・提案の Outcome・verdict の link・到達の記録の form を読まない。
  `parity/inbox.spec.ts` は `/inbox?project=P1` を直接開き、案件の画面の link から移ることを見ない。vitest は panel ごとの props の描画で、
  gateway・偽 daemon を通した画面の遷移と送信を見ない。
- 試験が不具合を検出することの確認（画面を一時的に壊して走らせ、元に戻した）:
  - `project-controller-panel.tsx` の `controller-wait-resume` の文（`resume_note`）と `controller-inbox-link` の `search={{ project }}` を外す
    → 段 (6) の `toHaveText("再開の条件: …")` で failed。
  - `controller-inbox-link` の `search={{ project }}` だけを外す → 段 (7) の `toHaveURL(/\/inbox\?project=P1$/)` で failed。
  - 戻した後は `git diff -- web/features` が空で、spec は passed。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `corepack pnpm@12.6.0 exec playwright test e2e/work/goal-path.spec.ts e2e/work/project-overview.spec.ts e2e/parity/project-controller.spec.ts e2e/parity/inbox.spec.ts e2e/parity/projects.spec.ts --reporter=line`（web/）
  → 20 tests、18 passed・2 skipped（`WEB_SHOTS_OUT` が要る screenshot の 2 本）・0 failed。goal-path は 1 passed。
- `corepack pnpm@12.6.0 exec biome check e2e/work/goal-path.spec.ts`（web/）→ exit 0
- `corepack pnpm@12.6.0 exec tsc -b`（web/）→ exit 0
- `sh "$CELERIS_WU_SCOPE_PATHS"` → `web/e2e/work/goal-path.spec.ts` と本記録の 2 path だけ
- repo の検査は下の「repo の検査」。

## repo の検査（提出時の HEAD で実行）
- `bash scripts/dev/test-affected.sh` → exit 0（対象は `--list` で「web: typecheck+unit」だけ。repo_health_gate は all checks passed、
  vitest は 109 file・787 passed、gateway の node 試験は 110 pass・0 fail）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0

## 未解決事項
- 無し。親の表の『確かめた試験』『欠け・対応』の更新は WU closeout が行う（この WU では親の表を変えない）。

## 提案
- 無し。
