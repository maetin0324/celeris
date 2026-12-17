---
title: goal-loop ui-gap-fill（監査で欠けた項目だけを既存の画面と API に足し、9 項目を辿る playwright の spec を置く）
tasks: [01M986524ETY7WJGNZVBB27CE8]
status: done
updated: 2026-12-07
---
# goal-loop ui-gap-fill

完了日: 2026-12-07

親 task 01M985CY4Z8ZDXJVP7RJZXHNBE（ui-path）の監査の表
[2026-12-07-goal-loop-ui-path](2026-12-07-goal-loop-ui-path.md)『9 項目の辿り方』で欠けとされた G1〜G6 を、既存の画面
（`web/features/projects` の panel）と既存の GET に足し、9 項目を画面の操作で順に辿る `web/e2e/work/goal-path.spec.ts` を置いた。
新しい画面・独立アプリ・集約 API は作っていない。画面は API の応答を出すだけで判定しない（ADR 2026-11-04-project-controller D8）。
WorkUnit ごとの記録は同名 dir の `roadmap-panel.md`・`wait-resume-api.md`・`controller-panel.md`・`goal-path-spec.md`。
基準は `git merge-base HEAD main`（WU では `$CELERIS_WU_BASE`）。

## 結論

- G1〜G6 は全て対応した。行 7 (b)（受信箱の種類）は変えていない（下の表）。
- 親の表の 9 行の『確かめた試験』に goal-path の段 (1)〜(9) と、段 core・ui で足した vitest・Rust の試験名を書き、『欠け・対応』を
  足した画面・API・試験名で埋めた。「欠けの一覧」には対応の列を足した。表の「人の操作と反映先」の節は変えていない。
- 提出時の HEAD で、test-affected・clippy・fmt・web の tsc と vitest・対象の playwright の spec 5 本・進捗の索引の検査が全て通った（下の「証拠」）。
- 本番の config・DB には触れていない。

## G1〜G6 と行 7 (b) の対応

| # | 監査の欠け（親の表の行） | 対応（画面・API） | 試験 | WU |
|---|---|---|---|---|
| G1 | Roadmap の未承認の提案の Outcome の title・acceptance が出ない（行 1） | Roadmap panel の提案の行に、既存の `GET …/roadmap/history` の `versions[].outcomes` から提案の版の Outcome の id・title・acceptance を出す（`roadmap-proposal-outcomes`）。API の欄は足していない | vitest `project-roadmap-panel.test.tsx` ›「提案の行に提案の版の Outcome の id・title・acceptance を出し、差の id も残す」、e2e goal-path の段 (1) | roadmap-panel |
| G2 | goal-grader の verdict を Outcome の行から辿れない（行 3） | 「途中目標の到達」の Outcome の行に、根拠の root の成果物の一覧（既存 `GET /tasks/{id}/artifacts`）に `goal-grader/<o>/verdict.json` があるときだけ `/tasks/<root>?tab=artifacts` への link（`controller-outcome-verdict`）。API の欄は足していない。画面は verdict の中身を読まない | vitest `project-controller-panel.test.tsx` ›「G2: verdict.json が成果物の一覧にある root だけ、Outcome の行に成果物の viewer への link を出す」「判定の成果物の名前と根拠の root の重複除き」、e2e goal-path の段 (3) | controller-panel |
| G3 | 問いごとの再開の条件が案件の画面に無い（行 6 (a)） | API: `GET …/controller` の `summary.waiting.resume_note`。文の正本を task-dispatch の `project_resume::resume_note` から task-core の `project_wake::resume_note` に移し、通知の本文も同じ関数を使う（ADR 2026-12-07-controller-wait-resume-note、`docs/api/v1/api.md` §3.48b）。`ProjectControllerView` は api-v1.schema.json に無いので `web/api/generated` の差は無い。画面: 「待機と人の要件」の待機の理由の下に「再開の条件: <文>」（`controller-wait-resume`、null なら出さない） | Rust（task-ops）`waiting_resume_note_open_escalation_is_the_task_core_text`・`waiting_resume_note_is_none_for_wait_guard_budget_and_empty_category`、（task-api）`project_wake_api_summary_shows_outcomes_wait_authority_and_next_wake`、vitest `project-controller-panel.test.tsx` ›「G3: summary.waiting.resume_note の文を待機の理由の下にそのまま出し、null なら出さない」、e2e goal-path の段 (6) | wait-resume-api・controller-panel |
| G4 | 到達の記録を付ける画面が無い（行 6 (c)） | Roadmap panel の承認済みの版の、取り下げでない Outcome の行に到達の記録の form（`roadmap-outcome-status`）。既存の `POST …/roadmap/outcomes/{oid}/status` に `{status, evidence_refs, reason}` を送る。画面は到達を判定せず、API の 403・422 をそのまま出す | vitest `project-roadmap-panel.test.tsx` ›「承認済みの版の Outcome の行に記録の form を置き、担った root を候補に出す」「人の操作で 1 回だけ、roadmap.rs の契約の path と本文 {status, evidence_refs, reason} を送る」「送信中は記録の button を押せず、submit しても送らない」「API の誤り（403・422）の本文をそのまま出す」、e2e goal-path の段 (6) | roadmap-panel |
| G5 | 案件の画面の「判断待ち」link が案件で絞らない（行 7 (a)） | `controller-inbox-link`（待機と人の要件）と `tree-task-pending`（途中目標と仕事）に既存の絞り込み `search: { project }` を付け、`/inbox?project=<案件 id>` へ移る。API は既存の `GET /inbox/items?project=` | vitest `project-controller-panel.test.tsx` ›「G5: 受信箱の判断待ちの link は案件で絞った受信箱（?project=<id>）を指す」、`project-detail-view.test.tsx` › WorkTree ›「G5: 判断待ちの link は案件で絞った受信箱（?project=<id>）を指す」、e2e `parity/projects.spec.ts` ›「parity: /projects/:id 表示・計画 DAG・仕事の木・成果物」（href の期待を `/inbox?project=P1` に直した）、goal-path の段 (7) | controller-panel |
| G6 | e2e が無い: Roadmap の承認・却下、blocked の再開の条件、今日の使用量（行 1・6・8） | `web/e2e/work/goal-path.spec.ts` ›「goal-path: 1 つの案件で目標から成果物まで 9 項目を画面の操作で順に辿る」の `test.step` (1)〜(9)。Roadmap の提案の承認は段 (7)、blocked の再開の条件は段 (6)、今日の使用量は段 (8)。画面・API・偽 daemon の helper は変えていない | 同 spec（段ごとの中身は `goal-path-spec.md` の表） | goal-path-spec |
| 7 (b) | 許可の提案と controller の問いが受信箱の種類（InboxKind）に無い | 変えない: 受信箱に種類を足すと案件の「許可」panel と入口が二重になる。G3・G5 で案件の画面から辿れる（再開の条件は「待機と人の要件」に出て、判断待ちの link は案件で絞った受信箱へ移る） | 無し | — |

## WorkUnit closeout の実装前 brief

1. 根本原因: 監査の表の『確かめた試験』『欠け・対応』が gap-fill の前の状態のままで、足した画面・API・試験が表から辿れない。
2. 責務 owner: 親の進捗 `agent-docs/progress/2026-12-07-goal-loop-ui-path.md` の『9 項目の辿り方』と「欠けの一覧」、この task の記録。
3. 既存の再利用先: WU ごとの記録（同名 dir の 4 file）、試験 file の試験名（`grep -nE "^\s*(it|test|describe)\(|test\.step\("` と
   `grep -n "fn waiting_resume_note"` で写した）。
4. 選択肢: (a) 表の 2 列と「欠けの一覧」を更新し、画面が変わった行（1・3・6・7）は『画面と操作の手順』と API の列にも足した物を短く書く
   （採用。親の受け入れ条件 0 は手順と試験名を表に求める）、(b) 2 列だけ直す（不採用。行 6 の手順が消した関数 `project_resume::resume_note`
   を指したまま残る）。
5. 新しい状態・分岐・fallback・port: 無し（文書だけ）。
6. 撤去対象: 表の行 6 の『画面と操作の手順』の旧い関数名 `project_resume::resume_note`（WU wait-resume-api が消した）を、正本の
   task-core の `project_wake::resume_note` に書き換えた。
7. 不変条件: 表の 9 行は 6 列のまま（`awk -F'|'` で各行の欄の数が 8）、「人の操作と反映先」の節は変えない、code は変えない。

## 変更（この task の commit。件名で列挙）

- `goal-loop ui-gap-fill roadmap-panel: Roadmap panel に提案の Outcome の達成条件と人の到達の記録の操作を足す`
- `goal-loop ui-gap-fill roadmap-panel: 進捗に提出時の HEAD の repo の検査の結果を書く`
- `goal-loop ui-gap-fill roadmap-panel: 到達の記録の送信を Roadmap panel の中に移し、controller panel を base に戻す`
- `goal-loop gap-fill wait-resume-api: resume_note を task-core に移し summary.waiting.resume_note で返す`
- `goal-loop gap-fill wait-resume-api: WU の記録を書く`
- `goal-loop gap-fill wait-resume-api: 記録に test-affected の結果を書く`
- `integrate wu/roadmap-panel (phase core)`、`integrate wu/wait-resume-api (phase core)`
- `goal-loop gap-fill controller-panel: 再開の条件・verdict の link・案件で絞った受信箱の link を足す`
- `goal-loop gap-fill controller-panel: 記録に repo の検査の結果を書く`
- `goal-loop gap-fill controller-panel: 範囲の検査の不合格の原因と計画の問題の申告を記録に書く`
- `goal-loop gap-fill controller-panel: 記録に計画 v2 の範囲と再検査を書く`
- `integrate wu/controller-panel (phase ui)`
- `goal-loop gap-fill goal-path-spec: 9 項目を画面の操作で順に辿る goal-path.spec.ts を足す`
- `goal-loop gap-fill goal-path-spec: 記録に repo の検査の結果を書く`
- `integrate wu/goal-path-spec (phase e2e)`
- `goal-loop gap-fill closeout: 親の表の確かめた試験と欠け・対応を更新し、gap-fill の記録を書く`（この WU）
- `goal-loop gap-fill closeout: check の spawn の失敗の原因の候補を記録に書き、提出時の HEAD で再検査する`（この WU の run 2）

計画 v2 は v1 に、WU controller-panel の範囲へ `web/e2e/parity/projects.spec.ts` を足し、その spec と `parity/project-controller` を WU の
check で走らせることを加えた（`controller-panel.md` の「範囲の検査の不合格と replan」）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- `bash scripts/dev/test-affected.sh` → exit 0。「試験対象の変更なし（docs のみ等）」。repo_health_gate は all checks passed
  （repo-health verdict=pass、fail_grade=0・new=0・worsened=0、progress.index・human-text・source-size・policy.changed は pass）。
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- web（`web/node_modules/.bin` を PATH に足して実行。node_modules は先に `corepack pnpm@12.6.0 install --offline --frozen-lockfile`）:
  - `tsc -b` → exit 0
  - `vitest run` → exit 0、109 files・787 tests passed
  - `playwright test e2e/work/goal-path.spec.ts e2e/work/project-overview.spec.ts e2e/parity/project-controller.spec.ts e2e/parity/inbox.spec.ts e2e/parity/projects.spec.ts --reporter=line`
    → exit 0、20 tests: 18 passed・2 skipped・0 failed。goal-path の 1 本は passed。skip の 2 本は `WEB_SHOTS_OUT` が要る
    screenshot の試験（`parity/inbox.spec.ts` の「/inbox fixture screenshots」「/approvals fixture screenshots」）。web の e2e の全体は走らせていない。
- `sh scripts/dev/progress-index.sh --check` → exit 0
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → 変更は `agent-docs/progress/2026-12-07-goal-loop-ui-path.md` と本記録の 2 path だけ（code の変更なし）

## 本番への移行

- 無し。本番の config・DB・release には触れていない。API の欄 `summary.waiting.resume_note` は読み取りの応答に足しただけで、config の欄と
  DB の migration は無い。

## 未解決

- Roadmap の提案の「却下する」の button は e2e で押していない。goal-path の段 (7) は承認だけを送る。却下は vitest
  `project-roadmap-panel.test.tsx` ›「決定は人の POST …/roadmap/proposals/{version}/decide だけで、milestones を使わない」（reject の path）と
  Rust `project_roadmap_reject_keeps_the_current_version` だけが確かめる。Web の操作から controller の tick までの反映は WorkUnit
  human-ops-e2e（task 01M985PAAG1T5AJKKCJXK0KR4Y）が担う。
- 親の表の「人の操作と反映先」の節は、この WU の objective に従って変えていない。そのため節の中の「到達の記録 `POST …/roadmap/outcomes/{oid}/status`
  は画面が無い」「Outcome の到達を記録する（画面無し）」の文が、G4 の後も残っている。親 task 01M985CY4Z8ZDXJVP7RJZXHNBE の取りまとめで直す必要がある。
- controller panel の `ControllerSummary.waiting` は手書きの型のまま（`ProjectControllerView` が api-v1.schema.json に無い。`wait-resume-api.md` の提案）。
- WU closeout の run 1 の後、celeris の check（`corepack pnpm@12.6.0 -C web install … && … playwright test e2e/work/goal-path.spec.ts`）が
  exit を返さず `exec failed: io error: No such file or directory (os error 2)` で落ちた。command は起動していない（spawn の失敗）。
  同じ cwd で同じ command を手で流すと exit 0（1 passed）。原因の候補（未確定）: 判定 command の spawn は worker db guard
  （`crates/task-worker/src/db_guard.rs` の `apply`）を通り、`plan` が DB の dir（`/local/celeris/data/db`）の子を `writable_children` で
  列挙し、fork 後の `pre_exec` でそれぞれを bind する。daemon の `crates/celeris/src/knowledge_curation.rs` は同じ dir に
  `celeris.knowledge-curation.json.tmp`（約 18 MB）を書いて rename する。2026-12-07 18:00Z 前後の観察では約 10 秒ごとに書き直していた。
  列挙と bind の間に `.tmp` が消えると bind が ENOENT になり、spawn が失敗する。この WU の範囲では code を変えていない。

## 提案

- 受信箱の種類（InboxKind）に controller の問いと許可の提案を足すかは人が判断する。gap-fill は足していない。足すと案件の「許可」panel と入口が
  二重になる。G3・G5 で、案件の画面から再開の条件と案件で絞った受信箱へ辿れる。
- `ControllerWaitReason`（と `ProjectControllerView`）を api-v1.schema.json に入れ、panel の手書きの型を生成物に置き換える（`wait-resume-api.md` の提案の再掲）。
- Roadmap の提案の却下を Web の操作で辿る e2e を、human-ops-e2e か goal-path の段 (7) に足す。
- 上の「未解決」の spawn の ENOENT を直す task を起こす。案: db guard の `pre_exec` の bind で、列挙の後に消えた子（ENOENT）を
  飛ばす。または knowledge-curation の状態 file と `.tmp` を DB の dir の外に置く。db guard は高 risk の path class `sandbox`
  （不変条件 `worker-db-read-only`）に入るので、どちらにするかは設計 review で決める。
