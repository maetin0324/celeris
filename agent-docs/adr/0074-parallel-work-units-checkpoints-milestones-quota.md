# ADR-0074: WorkUnit の並列実行・工程ごとの途中確認・案件レベルの計画（マイルストーン Task の DAG）・quota を主にした費用指標

- 日付: 2026-09-26
- 状態: **Partially implemented (2026-09-28)**。F1〜F4 と F5-fix〜F5-fix5 は実装・本番反映済み（最終報告
  `docs/execution-parallel-report-2026-09-28.md` §2）。部分のもの: D1.3（並列数を Task・CoS・profile で狭める経路が無い）、
  D2.1（`PUT /tasks/{id}/execution/pause-after` が無い）、D3.4（起点 (c) の自動 replan が無い）、D3.8（CoS の `create_task` が
  案件直下に作る Task の draft 化を確認できない）、D6.2（配送の repair の `RepairScheduled` を出さない）。F5b の案件計画と途中確認の
  dogfood は未実施。
  - 経緯: Accepted（Phase F0 = 設計）。Phase F1（WU ごとの lane、planner の lane とサイズ、replan の差分、
    repair の分類、成果物の登録）着手・完了、2026-09-26。Phase F3 の quota 側（(g)〜(k)）着手・完了、
    2026-09-26。Phase F2（WU の並列。(a)(b) と (c)〜(l)）着手・完了、2026-09-26（F2b）。F3 の途中確認（(a)〜(f)）
    着手・完了、2026-09-27。F4a / F4b 完了、2026-09-27。F5-1 dogfood 1〜4 回目と F5-fix〜F5-fix5、2026-09-26〜28
- **Superseded in part by ADR-0079（R0 で決定、Phase R5a で撤去, 2026-09-29）**: D3（案件計画・マイルストーン Task・Go・`auto_advance`・案件 replan・DAG・D3.8 の自動作成）は廃止。`POST /projects/{id}/plan` / `…/project-plan/{version}/decide` は 410、`auto_advance` の書き込みは 422。D1（工程と統合）・D2（途中確認）は再帰の各段で維持。
- 関連:
  - ADR-0072（Task / ExecutionPlan / WorkUnit / Run。本 ADR はその D6 の直列規則・D13・D14・D16・D17・D18・D19・D21・D22 と §7 U3 / U4 を改める）
  - `docs/execution-decomposition-report-2026-09-25.md`（E6 dogfood の分析。以下「E6 報告」）
  - ADR-0069（routing の 4 層。lane は policy が決め、LLM は features だけ書く）
  - ADR-0053（LLM source。アカウントの残量スコア、`GET /llm/sources`）、ADR-0024 / 0025（アカウントプールと rate limit の観測）
  - ADR-0046（組織 = profile の継承木。budget は最も厳しい値が勝つ）
  - ADR-0043（worktree。`<workspace_root>/<task_id>/repos/<name>/`、ブランチ `celeris/<task_id>`）、ADR-0066（build cache の共有）
  - ADR-0033（案件・途中目標 `milestones`・報告）、ADR-0038（途中目標の判定 ok / 議論 / ng）、ADR-0044 D6（途中目標の一時停止・中止）
  - ADR-0016（委譲）、ADR-0067（成果物の置き場と未申告の成果物）、ADR-0070（失敗の可視化と通知）
- 人の決定: 2026-09-25（本 ADR の §1.2。以下「人の決定 1〜4」）

## 1. 文脈

### 1.1 E6 で分かった事実（E6 報告と本番の JSON コピーから。コードの位置は本 ADR の執筆時に確かめた）

| # | 事実 | 根拠 |
|---|---|---|
| E6-1 | dogfood の worker 8 run はすべて `standard/default`（gpt-6-sol）。どの frontier / cheap 規則にも当たらない | E6 報告 §2・§3。規則表は `crates/task-core/src/model_policy.rs:553-593` |
| E6-2 | planner は WU ごとの `features` を書かない。型としては既に `WorkUnitSpec.features: Option<serde_json::Value>` があり（`execution_plan.rs:118-120`）、`decide_for_work_unit` も読む（`model_policy.rs:728-745`）。しかし planner プロンプトの JSON 例に `features` が無く（`claude_code.rs:747-758`）、読めない値は `.ok()` で黙って捨てる。結果として WU の lane は Task の hints の焼き直しになる | 同左 |
| E6-3 | WU の view は `done_when` を `Check::Human` に写す（`model_policy.rs:684-693`）。`checks` の無い WU は verifiability が上がらず、機械的な `pricing` も cheap に落ちない | 同左 |
| E6-4 | planner は frontier 固定（`dispatcher.rs:6359`、`rule_id = planner/system-frontier`、`dispatcher.rs:6513-6530`）。3 run の出力は 44k / 37k / 14k トークン、時間は 13m46s / 9m47s / 3m20s（壁時計の 11%） | E6 報告 §3・問題 6 |
| E6-5 | replan は「新しい版の全体」を出させ、done の WU を**そのまま書き写す**ことを要求する（`claude_code.rs:844-850`）。出力が大きく、写し間違いは検証で拒否される | 同左 |
| E6-6 | codex は毎ターン全 context を再送する。入力 65.1M トークン（99.9% が codex の 8 run、cache の欄を持たない）。定価換算 11.21 USD は Claude 系 6 run だけの値で、しかも ChatGPT / Max は定額なので実支出ではない | E6 報告 問題 4・5 |
| E6-7 | 最終レビューの不合格 2 回（検査のタイムアウト、main の先行による merge-base のずれ）はどちらも D16 の 5 分類に当たらず、`ReviewFail`（attempts+1）+ replan を通った。replan が作った repair WU は class を復元できず `repairs_by_class: unknown` | E6 報告 問題 1、`execution_metrics.rs:79-81`、`execution.rs:716` |
| E6-8 | `GET /tasks/{id}/artifacts` が空。`artifact_views` は `ArtifactProduced` だけを見る（`crates/task-api/src/files.rs:246`）。ADR-0067 D3 の未申告成果物の走査は git worktree でない local の作業場所だけ（`undeclared_artifacts.rs:1-11`） | E6 報告 問題 2 |
| E6-9 | 3 つの成果は依存グラフ上独立（`depends_on: []`）なのに直列で、壁時計 4h06m。並列なら WU の区間は理論上 64 分程度 | E6 報告 問題 7 |
| E6-10 | reviewer run の `runs` 索引に `finished_at` / `usage` が欠ける経路が 1 件あった | E6 報告 問題 3 |

### 1.2 人の決定（2026-09-25）

1. **WU の並列実行**: 「WU ごとの worktree + 工程（phase）末尾の統合 WU」。計画に `phases` を持たせ、同じ工程内で依存の無い WU を並列に走らせる。
   並列数は Task ごとの `max_parallel_work_units`（既定 3）と provider の枠で抑える。統合 WU は scheduler が決定論的に `git merge` し、
   衝突は repair WU（LLM）へ。lease と running の鍵を (task, WU) にする。
2. **途中確認（phase 停止）**: 人が `pause_after`（工程）を指定したら、そこまで進んだところで Task を `blocked(awaiting_human)` にし、途中報告を
   受信箱に出す。操作は「続ける」「replan（指示つき）」「取り下げ」。通知は既存の失敗通知の経路。CoS が `pause_after` を含めることも許す。
   既定は全工程自動。
3. **案件レベルの計画**: 案件の途中目標 = 案件に直接紐づく top-level の「マイルストーン Task」。マイルストーン Task の DAG を CoS が起こし、
   人が承認する（HUMAN GATE の流儀）。案件の replan も同じ承認を通す。構造は 3 層に固定:
   案件 → マイルストーン Task（DAG、人の関門、報告の単位）→ ExecutionPlan → WU（平坦）→ Run。大きすぎる WU は planner が「子 Task への分割」を
   提案し、既存の委譲に乗せる。WU の中で再帰しない。
4. **費用の主指標は quota の消費**（定価 USD ではない）。アカウントの残量（ADR-0053）を metrics に載せ、Task / WU / run ごとに「どのアカウントの
   quota をどれだけ使ったか」を推定して記録する。定価 USD は参考値として残す（`cost_usd_complete` 付き）。

### 1.3 既にあるもの（設計の前提として確かめたこと）

- 並列の単位は今 Task だけ。`running: HashMap<TaskId, RunEntry>`（`dispatcher.rs:1514`、`RunEntry` は `dispatcher.rs:719`）、
  `dispatch_ready` は `running.contains_key(&task.id)` で同じ Task を二重に走らせない（`dispatcher.rs:6303`）。lease は `tasks` 行に 1 つで、
  `acquire_lease` が Ready → Running の遷移と同じトランザクションで取る（`store.rs:2891`）。
- WU の scheduler は `next_work_unit` が 1 つだけ返す（`execution_plan.rs:826-860`。`running` の WU があれば `Stuck`）。
- 並列度の会計は `workers_in_flight`（`dispatcher.rs:5713`）と `provider_in_use`（`dispatcher.rs:5722`）、クラスタの `concurrency`、
  アカウントの `max_concurrent_per_account`（`llm-proxy/src/selection.rs:22-28` と同じ規律を dispatcher も持つ）。
- worktree はタスクごと 1 つ（ADR-0043 D2）。build cache は同じリポジトリの worktree 間で `CARGO_TARGET_DIR=<build_cache_dir>/cargo/<repo-key>` を
  共有する（ADR-0066、`crates/celeris/src/config.rs:307-313`）。
- **途中目標は既にある**: `milestones`（ADR-0033 D2。`proposed / approved / in_progress / reached / redesigned / paused / cancelled`、
  `crates/task-core/src/org.rs:391-402, 475-492`）。判定は ADR-0038 の「秘書のまとめ → ok / 議論 / ng」（`task_ops::milestone_review`）、
  通知は `NotificationKind::MilestoneReady`（`celeris/src/notify.rs:255`）。ただし**直列の 1 本の鎖**（`ok` で次の `proposed` を 1 件 `approved` にする）で、
  DAG と前もっての全体計画は無い。分解は `POST /projects/{id}/plan` の `kind = plan` タスクが子を `draft` で作り、人が受け入れる
  （`crates/task-api/src/project_plan.rs`、受信箱の `DraftGroup`、`task-ops/src/inbox.rs:94-99`）。
- 残量の観測: `RateLimitObservation{five_hour, seven_day, observed_at}`（`task-core/src/accounts.rs:63-87`）を claude-code の
  `rate_limit_event` と codex の `token_count` / `account/rateLimits/read` から取り、`AccountBook` に置く。`GET /llm/sources` は
  `remaining`（厳しい方）/ `remaining_short` / `remaining_long` を返す（`llm-proxy/src/sources_view.rs:13-45, 174-207`。300 秒より古い観測は `null`）。
  `WorkerStarted.account` に run のアカウントが残る（`model.rs:889-892`）。
- 通知: 失敗は `scan_task_failed`（`notify.rs:609`）、`blocked` は `scan_question_blocked`（`notify.rs:340`。未決の認可が無い blocked を全部拾う）。
  受信箱の `AttentionItem`（`inbox.rs:103`）は `failed / requeue_limit_near / unroutable / cluster_unavailable`。
- CLAUDE.md の禁止に「予算管理の実装（別プロジェクト）」がある。**本 ADR の quota は観測と記録だけで、quota を理由に dispatch を止めたり
  選択を変えたりはしない**（D4、§5）。

---

## 2. 構造（3 層に固定）

```
Project（案件）
└─ マイルストーン Task（top-level。DAG = depends_on。人の関門・報告・途中目標の判定の単位）   ← D3
   ├─ 子 Task（任意。planner の分割提案 → 既存の委譲。見える別の deliverable）          ← D3.7
   └─ ExecutionPlan v1, v2 …（schema execution-plan/2 は phases を持つ）                 ← D1
      ├─ phase "build"
      │  ├─ WU a（worktree wu/a） ─┐  並列（max_parallel_work_units、provider の枠）
      │  ├─ WU b（worktree wu/b） ─┤
      │  └─ integrate-build（system WU。決定的な git merge + 検査。衝突は repair WU） ← D1.4
      ├─ phase "finish" …                         ← pause_after なら blocked(awaiting_human)  ← D2
      └─ Run（harness の 1 session。checkpoint / continuation は WU 単位のまま）
```

- WU は平坦（WU は計画を持たない。ADR-0072 D14 `max_planning_depth = 1` のまま）。phase は WU の**束**で、入れ子ではない。
- 子 Task は「別の deliverable」で、自分の ExecutionPlan を持てる（それは子 Task という Task の計画で、WU の再帰ではない）。子 Task の子は
  既存の委譲の深さ上限（ADR-0016 D2、深さ 5）に従う。**マイルストーン Task になるのは案件直下だけ**（D3.1）。

---

## 3. 決定

### D1. WU の並列実行（WU ごとの worktree、工程末尾の統合 WU、鍵 (task, WU)）

#### D1.1 schema `celeris.execution-plan/2`

```json
{
  "schema": "celeris.execution-plan/2",
  "rationale": "3 つの独立した成果を並列に作り、最後に仕上げる",          // ≤ 1,500 文字（D5.4）
  "phases": [
    {"key": "build",  "kind": "implement", "title": "3 成果の実装"},
    {"key": "verify", "kind": "test",      "title": "e2e と集計 API"},
    {"key": "finish", "kind": "release",   "title": "fmt・test・clippy・報告"}
  ],
  "work_units": [
    {"key": "delivery-impl", "phase": "build", "kind": "implement", "title": "…", "objective": "…",
     "depends_on": [], "done_when": ["…"], "checks": [{"cmd": "cargo test -p celeris delivery", "expect_exit": 0}],
     "features": {"judgment": "medium", "ambiguity": "low", "verifiability": "high", "reversibility": "high", "consequence": "medium"},
     "context": {"paths": ["crates/celeris/src/delivery.rs"]}, "budget": {"max_turns": 40}, "outputs": []},
    {"key": "delivery-e2e", "phase": "build", "depends_on": ["delivery-impl"], "…": "…"},
    {"key": "pricing", "phase": "build", "depends_on": [], "…": "…"},
    {"key": "metrics-api", "phase": "verify", "depends_on": ["metrics-store"], "…": "…"}
  ],
  "children": []                                                           // D3.7（F4 まで空のみ許す）
}
```

- `phases`: 1..=`max_phases`（既定 5）。`key` は `[a-z0-9-]{1,32}`、`kind` は WU と同じ語彙（investigate / design / implement / test / release /
  repair / other）。配列の順が実行順。**`pause_after` は計画には書かない**（誰が書けるかは D2.1。planner は書けない）。
- 各 WU は `phase`（必須）を持つ。`depends_on` の規則（`validate` で拒否。決定的）:
  1. 依存先は**同じ工程か前の工程**の WU。後の工程は拒否。
  2. 同じ工程の中の依存は **高々 1 つ**（鎖か木）。同じ工程で 2 つ以上に依存するなら、後の工程に置く（D1.3 の「積み上げ」の都合）。
  3. 前の工程への依存はいくつでもよい（工程の境で統合済みなので、Task ブランチに入っている）。
- `features` は `TaskFeatureHints` の形で**型として**検証する（D5.1）。`assignee` / `tier` / `model` / `lane` は持たない（`deny_unknown_fields`）。
- **後方互換**: `celeris.execution-plan/1` はそのまま受け付け、「1 工程・並列 1・WU 用 worktree なし（Task の worktree を共有）」として
  走らせる（ADR-0072 の E2〜E6 の挙動と 1 バイトも変えない）。DB に保存済みの v1 計画も同じ。planner に v2 を出させるのは
  `[execution] parallel = true` のときだけ（F2 の既定は `false`、F5 の結果で人が切り替える）。
- `ExecutionPlanSpec` は `schema` の値で v1 / v2 を分ける 1 つの型にする（`phases: Vec<PhaseSpec>` は `serde(default)`。v1 で `phases` や
  WU の `phase` があれば拒否、v2 で無ければ拒否）。`docs/protocol/execution-plan.schema.json` は v2 を含む形に再生成する（既存の
  schema 一致テストを保つ）。

#### D1.2 WU ごとの worktree（ADR-0043 の流儀）

- 置き場: `<workspace_root>/<task_id>/wu/<key>/repos/<name>/`（git の repo ごとの worktree）と `<workspace_root>/<task_id>/wu/<key>/artifacts/`
  （その WU の `checkpoint.json`・`result.json` など。並列の WU が同じ `artifacts/checkpoint.json` を上書きしないため）。`runs/` は Task の
  ものを共有する（`run_id` は一意）。
- ブランチ: **`celeris-wu/<task_id>/<key>`**。人の決定の `wu/<key>` を Task の名前空間に入れた形。`celeris/<task_id>/wu/<key>` にしないのは、
  git の ref が `refs/heads/celeris/<task_id>`（ファイル）と `refs/heads/celeris/<task_id>/…`（ディレクトリ）を同時に持てないため
  （D/F 衝突）。
- 基点: 工程の最初の WU は「その工程が始まった時点の Task ブランチの HEAD」（前の工程の統合の結果）。同じ工程の依存を持つ WU は
  **その依存先の WU ブランチの HEAD**から切る（積み上げ。依存先が done になってから作る）。基点の sha を `work_units.base_commit` に残す。
- WU の完了時の commit（ADR-0072 §7 U4 を v2 で解消）: WU の run が done になったら、daemon が WU の worktree で
  `git add -A && git commit -m "wu/<key>: <title>"`（作者は celeris の固定値、未変更なら何もしない）を決定的に行い、HEAD を
  `work_units.head_commit` と `Event::WorkUnitCommitted` に残す。ワーカーのプロンプトにも「自分のブランチに commit してよい。push はしない」と書く。
- build cache: WU の worktree も ADR-0066 の共有 `CARGO_TARGET_DIR` を使う（依存 crate は再利用、同時ビルドは cargo のロックで直列になる。
  正しさは変わらない）。レビューと統合の検査は Task の worktree で走るので、E6-1 の「別 target で cold compile」は起きにくくなる。
- **並列 1 に倒す条件**（決定的。`work_units` の行に理由を残し、GUI に出す）: Task の workspace が remote（ADR-0072 §7 U9 と同じく
  mechanical checkpoint と worktree の複製が無い）、書き込み可能な `dir`（git でない、シンボリックリンクで共有）の repo を持つ、
  `workspace_mode = Shared`。このとき v2 の計画でも工程の中は直列で走り、WU は Task の worktree を共有する（統合 WU は no-op）。
- 後片付け: WU の worktree は統合が済んだら消す（ブランチは Task の終端まで残す。監査と差分の確認のため）。Task の中止・取り込みでは
  ADR-0043 D2 の規則で Task の worktree と一緒に消す。

#### D1.3 scheduler: 工程の中の並列

- `next_work_unit(&[WorkUnitRow]) -> NextStep` を `runnable_work_units(&[WorkUnitRow], in_flight: usize, limit: usize) -> Vec<id>` に一般化する
  （純粋関数）。選び方:
  - 対象は**現在の工程**（統合が済んでいない最初の工程）の WU だけ。
  - `needs_continuation` を先に、次に `ready` を `seq` 順。
  - `limit - in_flight` 件まで。v1 と「並列 1 に倒す条件」では `limit = 1`（今と同じ）。
  - 工程の中で `failed` / `blocked` の WU があれば、**新しい WU は起こさない**（走っている WU とその continuation だけは続ける）。
- `pending → ready` の依存解決は今と同じ（`newly_ready`）。ただし「前の工程の統合が done」を追加の条件にする（工程の境は障壁）。
- 並列数の上限（上から順にすべて効く。最も厳しいものが勝つ）:
  1. `max_parallel_work_units`: Task ごと。既定は `[execution] max_parallel_work_units = 3`、上限 6。`NewTaskSpec.execution.max_parallel_work_units`
     （人・CoS）で狭められる（広げるのは人だけ）。組織の profile の `budget.max_parallel_work_units`（ADR-0046 / ADR-0069 D2 の規則。最も厳しい値）
     でも狭められる。
  2. 既存の全体の `max_concurrency`、provider の `concurrency`（`select_provider` の `full`）、アカウントの `max_concurrent_per_account`、
     クラスタの `concurrency`。WU の run は 1 本ずつ `select_provider` を通るので、同じ Task の並列 WU は別のアカウントに散りうる
     （`in_use` の少ない順。ADR-0024 D3-4）。
  3. **公平性**: `dispatch_ready` は、まず従来どおり `ready_tasks` を順位順に見て各 Task の**1 本目**を起こし、その後で残りの枠を
     「Running で、現在の工程に runnable な WU を持つ Task」（新設の `store.running_tasks_with_runnable_work_units(limit)`）の 2 本目以降に
     回す（作成順）。並列の WU が Ready の別の Task の枠を奪わない。

#### D1.4 統合 WU（工程末尾。決定的な merge、衝突は repair WU、検査の再実行）

- 計画の採用時に、v2 の工程ごとに **system WU** `integrate-<phase>`（`kind = integrate`、`runs = 0`、LLM run を起こさない）を daemon が足す。
  依存は「その工程のすべての WU」。`max_work_units` には数えない。GUI の WU の表に出る（何が起きたかを見せるため）。
- 工程のすべての WU が `done` になったら、scheduler は統合を**spawn したタスクの中で**実行する（git の I/O は tick を止めない。E4 (g) の
  `spawn_work_unit_checks` → `on_work_unit_checks_finished` と同じ非同期の形）。Task は Running のまま（lease は D1.5 の工程の lease）。
  1. Task の worktree（ブランチ `celeris/<task_id>`）で、工程の**葉の WU**（同じ工程の他の WU に依存されていない WU）を `seq` 順に
     `git merge --no-ff --no-edit celeris-wu/<task_id>/<key>`（メッセージは固定 `integrate wu/<key> (phase <p>)`）。積み上げた依存先は葉に含まれる。
  2. 既に入っている WU（`git merge-base --is-ancestor`）は飛ばす（再起動後のやり直しを冪等にする）。`MERGE_HEAD` が残っていれば
     `git merge --abort` してからやり直す。
  3. **衝突**したら `git merge --abort`。その WU で止め、repair WU `merge-<phase>-<key>`（`kind = repair`、class `merge_conflict`、
     Task の worktree で走る、D16 の最小 context: 衝突したファイルの一覧・両側の WU の objective と最終 checkpoint の `decisions`・
     `git diff --stat`、目的は「`celeris-wu/…` を merge し衝突だけを解消せよ。設計は変えるな」）を作る。repair が done になったら
     統合を続きから再開する（2 の冪等性で、済んだ merge は飛ばす）。
  4. すべて入ったら**検査の再実行**: その工程の WU の `checks`（重複を除く）と、`.config/celeris/workspace.toml` の check（ADR-0043 D4）を
     Task の worktree で順に実行する（`review::run_work_unit_checks` を再利用、`command_timeout` も同じ）。失敗したら D16 の分類
     （`classify_review_failure`。format / lint / test_small / review_timeout）で repair WU を Task の worktree に作る。分類に当たらなければ
     replan（D17。起こした理由は「phase <p> の統合後の検査が失敗」）。
  5. 成功したら `Event::PhaseIntegrated{phase, merged: [{key, commit}], head, checks: [{cmd, exit, summary}]}` を残し、`integrate-<phase>` を
     `done` にし、WU の worktree を消す（D1.2）。次の工程の WU が `ready` になる。
- 上限: 工程ごとの merge の repair は 2 回まで、統合後の検査の repair は D16 の `max_repairs`（Task ごと）に数える。超えたら replan、replan の
  上限なら blocked（D12 の「失敗にしないもの」）。
- 統合は daemon の中の git 操作だけで、LLM を呼ばない（DESIGN 原則 1）。ADR-0072 D4 の「daemon がやること」に「工程の統合（決定的な merge と
  検査）」を足す。

#### D1.5 running / lease の鍵を (task, WU) にする

- `running: HashMap<RunKey, RunEntry>`、`RunKey { task: TaskId, work_unit: Option<String> }`（`None` = atomic・planner・v1 の WU）。
  `run_id → RunKey` の索引を持つ。`Completion` は今どおり `run_id` を運ぶので、終わった run の鍵はこの索引で引く。
  `workers_in_flight` / `provider_in_use` / `cluster_in_use` / アカウントの `in_use` は `values()` を数えるだけなので意味は変わらない。
  Task 単位の問い（「この Task は走っているか」）は `running_for_task(task_id)`（その Task の鍵を持つ entry の集合）にする。
  `reviewing: HashMap<TaskId, ReviewEntry>` は変えない（最終レビューは Task の単位）。
- **WU の lease**: `work_units.lease_run_id` / `lease_expires_at`（migration 0027）。`store.acquire_work_unit_lease(task_id, wu_id, run_id, ttl)` が
  1 トランザクションで「Task が Running」「WU が ready / needs_continuation」を確かめ、WU を running にし（`WorkUnitTransitioned{to: running, run_id}`）、
  WU の lease を取り、**Task の lease の期限を WU の lease の最大値まで延ばす**。
- **Task の lease（工程の lease）**: v2 の Task では、Task の lease の保持者を run ではなく `phase:<plan_id>:<phase>:<ulid>` にする。
  - 工程の最初の WU を起こすときは、従来の `acquire_lease`（Ready → Running、`Trigger::Dispatch`）を工程の保持者で取り、続けて
    `acquire_work_unit_lease`。
  - 2 本目以降は `acquire_work_unit_lease` だけ（Task は既に Running）。
  - 統合の間も工程の保持者のまま、統合の wall の上限で延ばす。
  - 期限は常に「生きている WU の lease と統合の期限の最大値」なので、**Task の lease が切れるのは全部が死んだとき（デーモンの停止）だけ**。
    そのとき既存の `reclaim_expired_leases` → `InfraRequeue` がそのまま効く。
- WU の run の結果が古いか（lease を失った run の結果を捨てる判定）は、Task の lease ではなく **WU の `lease_run_id`** と比べる。
- v1 と atomic の Task は今と同じ（Task の lease の保持者は run_id、WU の lease 列は使わない）。

#### D1.6 Task の遷移（並列のとき）

| 起きたこと | 他に走っている WU / 統合 | Task の遷移 | WU の遷移 |
|---|---|---|---|
| WU の run が done / budget_exhausted / yielded / failed(retry 可) | ある | **なし**（Running のまま） | ADR-0072 D6 の表のとおり |
| 同上 | ない、現在の工程に runnable な WU がある | `Continue{advance}`（Running → Ready。今と同じ） | 同上 |
| 同上 | ない、工程の WU がすべて done | なし（統合を始める） | `integrate-<phase>` を running |
| 統合が done | — | 次の工程があれば `Continue{advance}`。`pause_after` に当たれば D2 の `PhaseGate`。最後の工程なら `WorkerDone`（→ Reviewing） | — |
| WU の question | ある | なし | blocked（question）。この工程で新しい WU は起こさない |
| 同上 | ない | `WorkerQuestion`（→ Blocked。今と同じ） | — |
| WU が failed（retry の上限）・進捗なし・`plan_issue` | ある | なし。**兄弟は止めない**（完走させる。途中の成果は checkpoint とブランチに残る） | failed / blocked |
| 同上 | ない | 今と同じ（replan できれば `Continue{replan}`、できなければ D12） | — |
| Task の Cancel / 取り下げ | — | `Cancel` | 走っている WU の run をすべて止め（`stop_run` を鍵ごと）、未完了の WU を `cancelled`（ADR-0072 E2 で未実装だった D6 のカスケードをここで入れる） |

- replan は**工程の中の in-flight が 0 になってから**起こす（走っている WU の結果を捨てないため）。replan は done の WU と統合済みの工程を不変で持ち越す。
  未統合の工程の done の WU は「done（未統合）」として持ち越し、新しい版の同じ key の WU として統合される。
- continuation / checkpoint は WU 単位のまま（ADR-0072 D8 / D9）。checkpoint の mechanical な欄（`repo_state`・`files_changed`）は WU の worktree で、
  base を WU の `base_commit` として取る。依存する WU への引き継ぎ（`dependency_checkpoints`）も今のまま。

#### D1.7 再起動後の照合

tick の最初に、v2 の Task について次を決定的に行う（`WorkUnitTransitioned{reason: "restart_reconcile"}`）:

- WU が running で、WU の lease が切れている、または `lease_run_id` の run が `running` に無い → lease を外し、checkpoint があれば
  needs_continuation、無ければ ready。WU の worktree はそのまま（続きから再開できる）。
- `integrate-<phase>` が running で、統合を走らせている spawn が無い → pending に戻す。次の tick で D1.4 の 2 の冪等な手順でやり直す。
- Task が Running で、どの WU も running でなく、統合も走っていない → `Continue{advance}`（Ready に戻して通常の経路に乗せる）。
- ADR-0072 E2 の逸脱節が挙げた「`abort_stale_runs` / Cancel / Interrupt の後に WU が running のまま残る」穴も、この照合で塞ぐ。

#### D1.8 reviewer との関係

- **最終レビューは Task の単位で 1 回**（今のまま）。工程ごとに LLM の reviewer は起こさない。工程の品質は統合後の決定的な検査（D1.4 の 4）で見る。
- 理由: reviewer run は 1 回 2〜14 分・frontier / standard の費用がかかり（E6 報告 §3）、工程の数だけ増やすと並列で縮めた壁時計を食う。
  人が工程ごとに見たいときは D2 の途中確認を使う（人の判断は reviewer より強い）。

### D2. 途中確認（工程の後で止まる）

#### D2.1 `pause_after` を誰がどこに書くか

- `NewTaskSpec.execution.pause_after: PausePolicy`（`serde(default)`、既定 `none`）:
  - `{"mode": "none"}`（既定。全工程自動）
  - `{"mode": "each_phase"}`（最後の工程を除くすべての工程の後）
  - `{"mode": "after", "phases": ["design", "build"]}`（工程の `key` か `kind` に一致する工程の後。計画の前に書けるよう `kind` でも当てる）
- 書ける者: **人**（API・GUI の「工程ごとに確認する」、または計画採用後の `PUT /tasks/{id}/execution/pause-after`）と **CoS**（`create_task` の
  `execution.pause_after`、および D3 の案件計画のマイルストーンの `pause_after`）。出自は `SpecOrigin`（ADR-0069 D1）で記録する。
  CoS の値も採用する（止まる方向は安全側で、担当やモデルの選択ではないため。ADR-0069 D1 が LLM の `assignee` / `tier` を捨てるのとは扱いを
  分ける）。**planner は書けない**（execution-plan の schema に欄が無い）。
- 採用時の解決: 計画（v2）の採用のときに `PausePolicy` を工程の key の集合に解決し、`ExecutionPlanned` と同じトランザクションで
  `Event::PausePointsResolved{plan_id, phases: [key], source}` を残す。replan の採用のたびに解決し直す（済んだ工程の分は変えない）。
- v1 の計画と atomic の Task では「工程」が 1 つなので、`pause_after` は効かない（最後の工程の後は最終レビューがある）。受け付けたうえで
  `PausePointsResolved{phases: []}` を残し、GUI に「この Task は工程を持たないため途中確認はありません」と出す。

#### D2.2 遷移: `blocked(awaiting_human)`

- 新しい `Trigger::PhaseGate { phase: String }`: Running → Blocked、`Transitioned.reason = "awaiting_human"`。attempts を変えない
  （`replay` の attempts の集合に入らない）。統合 WU が done になり、その工程が停止点なら、次の工程の WU を `ready` にする**前に**適用する
  （次の工程は pending のまま）。
- 新しい `Trigger::PhaseResume { mode: Continue | Replan }`: Blocked → Ready、reason `phase_continue` / `phase_replan`。attempts を変えない。
- `Status` は増やさない（ADR-0072 R3 と同じ理由）。`ExecutionPhase`（表示の導出値）に `awaiting_human` を足す（Blocked で、直前の遷移の
  reason が `awaiting_human`）。
- `Trigger::Answer` は awaiting_human の Task には 409 で拒否する（「続ける」と「質問への回答」を混ぜない。GUI は 3 つのボタンだけを出す）。

#### D2.3 途中報告（決定的に作る。LLM は使わない）

`Event::PhaseReported{phase, report: PhaseReport}`（16 KiB 上限、ADR-0072 D8 と同じ決定的な切り詰め）と、同じ内容の
`artifacts/phase-reports/<n>-<phase>.md`（`ArtifactProduced`、GUI で読める。ADR-0067）:

- 済んだ工程の一覧（工程ごとに 1 行: WU の数・run の数・壁時計）
- この工程の WU ごとの要約: title、最終 checkpoint の `completed`（上位 5 件）と `decisions`、`known_failures`
- 統合の結果: merge した WU と commit、衝突と repair、検査の cmd / exit / summary（`PhaseIntegrated` から）
- Task ブランチの差分: `git diff --stat <base>..HEAD` の要約（最大 30 行）
- 次の工程: key / title / WU の title の一覧
- 使った quota と参考の定価（D4。ここまでの合計）
- 成果物へのリンク（その工程の run の `ArtifactProduced`）

SPEC §3.5「上に行くほど圧縮」の 1 段目として、ワーカーの checkpoint を機械的に束ねたものにする。CoS の要約は付けない（必要なら
D3 のマイルストーンの判定で CoS がまとめる）。

#### D2.4 受信箱と操作

- 受信箱: `AttentionItem::PhaseCheckpoint { task, phase, phase_title, phases_done, phases_total, report_idx, next_phase, at }`（新種別）。
  `questions` には出さない（`QuestionRaised` も approvals の行も作らない。これは認可 SPEC §3.6 ではなく進捗の確認）。
- 操作（管理系 = 人だけ。`require_admin`）: `POST /tasks/{id}/execution/phase-gate`、本文 `{"action": "continue" | "replan" | "withdraw", "note": "…"}`
  - `continue`: `PhaseResume{Continue}`。`note` があれば次の工程の WU の run に「人の指示」として渡す（`answers` の節と同じ形）。
  - `replan`: `note` 必須（空なら 422）。`PhaseResume{Replan}` の後、次の run を planner（replan、D5.3 の差分出力）にする。起こした理由 =
    「人の指示: <note>」。`max_replans` に数える。
  - `withdraw`: 既存の `Cancel`（`Transitioned.reason = "withdrawn"`）。後片付けは ADR-0043 D2 の中止のまま。部分成果を残したいときは
    取り下げる前に intake（merge / pr）する、と GUI に書く。
  - Task が awaiting_human でなければ 409。
- 通知: 失敗通知と同じ経路（`celeris::notify` の scan。`scan_task_failed` と同じ形の `scan_phase_checkpoint`）で `NotificationKind::PhaseCheckpoint`、
  `key = task_id:遷移番号`。本文は「『<Task>』が工程『<phase>』まで進みました。続ける / replan / 取り下げ → <link>」。
  `scan_question_blocked` は reason が `awaiting_human` の Blocked を**除外**する（二重に鳴らさない）。
- 待つ間: 期限を設けない（人の判断を待つ）。WU の worktree と Task の worktree は残る。quota は消費しない。

### D3. 案件レベルの計画（マイルストーン Task の DAG）

#### D3.1 マイルストーン Task の定義: **案件直下という位置で決める**

`task_core::is_milestone_task(&Task) -> bool` =
`project_id.is_some() && parent_id.is_none() && kind == Execute && conversation.is_none() && support_kind.is_none()`。
`milestone: true` のようなフラグは持たない。理由:

1. **構造と一致して崩れない**: 3 層を固定したので、マイルストーンは「案件の直下」以外にありえない。フラグだと、入れ子の Task に
   `milestone: true` が立つ・直下の Task に立たない、という食い違いが作れてしまい、関門・報告・判定の単位が曖昧になる。
2. **追加の列が要らない**: `tasks.project_id` / `parent_id`（ADR-0033 D2）で決まる。仕事の木（SPEC §3.3、GUI）の最上段がそのままマイルストーンの DAG になる。
3. **委譲の子は自動的にマイルストーンにならない**: 子 Task は `parent_id` を持つので、planner の分割提案（D3.7）で子が増えても
   案件の DAG は増えない（人が見る単位が増えない。ADR-0072 D2 と同じ考え方）。
4. **報告の圧縮の単位になる**: 子 → マイルストーン → 案件の順に上がる（SPEC §3.5）。

欠点と対処: 案件直下には今、対話（`conversation`）・`kind = plan` の分解タスク・support-task もいる。上の述語の除外でそれらを外す。
既存の案件の「`kind = plan` の子」（`parent_id` = plan タスク）はマイルストーンにならない（旧い案件は旧い見え方のまま。D3.8）。

**既存の `milestones`（途中目標）との関係**: マイルストーン Task と `milestones` の行を **1:1** にする。`milestones` は「人の判定の台帳」
（proposed / approved / in_progress / reached / redesigned / paused / cancelled、ADR-0038 の ok / 議論 / ng、ADR-0044 D6 の一時停止・中止）として残し、
マイルストーン Task は「その途中目標を実行する Task」。`tasks.milestone_id` が両者を結ぶ（子 Task は今どおり親の `milestone_id` を継ぐ。
ADR-0033 D2 監査 D-3）。新しい案件計画（D3.3）はマイルストーンごとに行と Task を 1 つずつ作る。

#### D3.2 DAG の依存: 既存の `depends_on` を使う

- マイルストーン Task 同士の依存は `tasks.depends_on`（`ready_tasks` が「依存がすべて Done」を見る。変えない）。
- 追加の規則（**途中目標の Go**）: 依存先のマイルストーンが `done` でも、その `milestones.status` が `reached` になるまで、依存する
  マイルストーン Task は dispatch しない（SPEC §7「いい感じだったら承認し次の途中目標までの Go サインを出す」）。判定は ADR-0044 D6 の
  「paused の途中目標に属するタスクは dispatch しない」と同じ場所に置く（決定的、LLM なし）。
- 依存の無いマイルストーン（agent-platform の自己改善に多い）は、承認されたら同時に進む（Task をまたぐ並列は従来どおり `max_concurrency`）。
  直列が多い案件（BenchFS）では、前のマイルストーンの reached が次の Go になる。
- 案件ごとの設定 `projects.auto_advance`（F4 で `Project` の JSON に `serde(default)`、既定 `false`）が `true` なら、依存先の Task が
  `done` になった時点で `reached` を待たずに進める（判定のレビューは後から行う）。

#### D3.3 CoS が起こす計画: schema `celeris.project-plan/1`

入口は既存の `POST /projects/{id}/plan`（`kind = plan`、担当 = 秘書）に `mode: "milestones"` を足したもの。計画の run は
`<artifacts>/project-plan.json` を書く:

```json
{
  "schema": "celeris.project-plan/1",
  "rationale": "…",                                        // ≤ 2,000 文字
  "milestones": [
    {"key": "survey", "title": "関連研究の調査", "objective": "…",
     "reach_criteria": "何が示せたら途中目標の達成か（人の判定の材料。SPEC §7「検証の合格線」）",
     "acceptance": [{"text": "…", "check": {"type": "human"}}],
     "depends_on": [], "genre": "literature", "skills": ["…"], "repos": ["pluvio"],
     "features": {"judgment": "high"}, "execution": "atomic",
     "pause_after": {"mode": "none"}},
    {"key": "poc", "depends_on": ["survey"], "…": "…"}
  ]
}
```

- `deny_unknown_fields`。`assignee` / `tier` / `model` は持たない（ADR-0069 D1。担当は matching が決める）。`execution` は ADR-0072 D13 のヒント（+2）。
- 検証（純粋関数 `task_core::project_plan::validate`）: 1..=12 件、key は一意、`depends_on` は既知の key で循環なし（トポロジカル順）、
  既存のマイルストーンの key と衝突しない、文字数の上限。不正なら 1 回だけ再試行し、それでも不正なら**何も作らず**秘書の返事として
  「計画を作れなかった: <理由>」を案件の対話に残す（DESIGN §5.6 の Plan kind の規則に近い扱い。Task は作らない）。
- 採用の前は**提案**: `Event::ProjectPlanProposed{version, supersedes, plan}` を plan タスクの events に残し（案件の計画の正本 = plan タスクの列）、
  マイルストーンごとに `milestones`（`proposed`）と top-level の Task（`draft`、`milestone_id` 付き、`depends_on` は key から解決）を作る。
- **人の承認 = HUMAN GATE**: 受信箱の `drafts`（`DraftGroup`、`plan_summary` = rationale と DAG の 1 行ずつ）に 1 つのまとまりとして出す。
  `POST /projects/{id}/project-plan/{version}/decide {decision: "approve" | "reject", note}`（管理系）:
  - `approve`: 1 トランザクションで、全マイルストーンの `proposed → approved`、全 Task の `draft → ready`（既存の `Accept`）、
    `ProjectPlanDecided{version, approved}`。依存の無いものから dispatch される。
  - `reject`: `note` 必須。行と Task を `redesigned` / `cancelled` にし、`note` を秘書への対話として送る（ADR-0038 の ng と同じ）。
  - 個々の draft を 1 件ずつ Accept する既存の操作は、案件計画の draft には使わせない（まとまりで承認する）。

#### D3.4 案件の replan

- 起点: (a) マイルストーンの判定で人が `ng` / `discuss`（ADR-0038）、(b) 人の依頼（GUI の「計画を見直す」）、(c) マイルストーン Task が
  failed / 取り下げ。いずれも秘書の計画 run（`mode: "milestones"`、replan）を起こす。
- 出力は**差分** `celeris.project-plan-delta/1`: `{base_version, rationale, add: [...], modify: [{key, …変える欄だけ}], remove: [key]}`。
  変えてよいのは**まだ dispatch されていない**マイルストーン（Task が draft / ready で run が 0）だけ。走っている・終わったものを変えたいときは
  `remove` ではなく `cancel: [key]` を明示し、承認で `Cancel` を適用する。
- 承認は D3.3 と同じ `decide`。承認までは現行の計画のまま動く（止めない）。承認で `ProjectPlanDecided{version: n+1}`、差分を適用する。

#### D3.5 GUI の案件ページ

- マイルストーンの DAG（節点 = マイルストーン Task、辺 = `depends_on`）。節点に: 途中目標の状態（proposed / approved / in_progress / reached …）、
  Task の状態、進み具合（WU の done / total、子 Task の done / total）、使った quota、止まっている理由（awaiting_human、question、failed）。
- 途中目標の達成判定: 節点を選ぶと ADR-0038 の「秘書のまとめ → ok / 議論 / ng」をその場で出す（今の途中目標カードを DAG の節点に移す）。
- 提案中の計画（draft）は破線で重ねて出し、「承認 / 却下」を置く。モバイル幅（ADR-0055）は DAG をトポロジカル順の縦の一覧に折り返す。

#### D3.6 途中目標の達成（SPEC §7 との整合）

- マイルストーン Task が `done` になると、既存の `ready_milestones`（`notify.rs:255` の `MilestoneReady`）の条件「途中目標に属する仕事がすべて終端」
  が満たされ、秘書の判定 run → 人の ok / 議論 / ng が起きる（ADR-0038 をそのまま使う）。
- DAG のときの `ok` の意味を改める: 「この途中目標を `reached`、**依存するマイルストーンの Go を開く**（D3.2）」。次の途中目標を `approved` にして
  計画 run を起こす旧い意味は、案件計画を持たない案件（D3.8）にだけ残す。
- `ng`: `redesigned`。案件の replan（D3.4）を起こす。依存するマイルストーンは dispatch されないまま（Go が開かない）。

#### D3.7 子 Task への分割（planner の提案 → 既存の委譲）

- execution-plan/2 の `children: [{key, title, objective, acceptance, genre, skills, repos, features, depends_on}]`（`delegate` メッセージ
  （ADR-0016 D2）と同じ中身。`assignee` は持たない）。planner は「この部分は別の deliverable（別の部署の skill・別のリポジトリ・人が個別に
  承認したい）」と判断したときだけ書く。
- daemon は計画の採用と同じトランザクションで、既存の委譲の検証（`delegate::materialize`、深さ・件数・木の run 数の上限、ADR-0069 D1 の担当の破棄、
  ADR-0033 の部をまたぐ提案は秘書への質問）を通して子 Task を作り、`Event::Delegated{run_id: <planner run>, task_ids}` を残す。
- 親の WU は `depends_on: ["child:<key>"]` で子の完了（`done`）を待てる（scheduler は子 Task の状態を外部の依存として決定的に読む）。
  子が failed なら、その WU は blocked（dependency_failed）→ D17 の replan。親の最終レビューは今どおり子が終わるまで待つ（ADR-0016 D2）。
- ADR-0072 D22「委譲を使う Task は atomic」を改める: **WU の run の中からの委譲**は今どおり禁止（WU の run に `available_genres` を渡さない）。
  planner の `children` だけが委譲の入口。
- 大きすぎる WU を WU の中で再分割することはしない（3 層固定）。planner が「WU に収まらない」と判断したら children にする。

#### D3.8 互換

- 案件計画を持たない既存の案件は、今の途中目標（直列）・`kind = plan` の子・ADR-0038 の `ok` の意味のまま。GUI は DAG の代わりに今の途中目標の一覧を出す。
- 案件直下に人が直接作った Task（`POST /tasks` に `project_id`）は、位置の定義でマイルストーンになる。`milestone_id` が無ければ、`task_ops::add` が
  同じトランザクションで途中目標の行（`approved`、title = Task の title）を作って結ぶ（1:1 の不変条件を保つ）。CoS の `create_task` が
  案件直下に作るものは draft にし、人の承認（D3.3 と同じまとまり）を通す。

### D4. 費用の主指標を quota の消費にする

#### D4.1 残量の取り方

- 情報源は既存の `AccountBook` の `RateLimitObservation`（claude-code の `rate_limit_event`、codex の `token_count` の `rate_limits` と
  `account/rateLimits/read`）。新しい外部 API は叩かない。
- `sources_view.rs:32-45` の `window_remaining` を `task_dispatch::accounts` に移して pub にし（llm-proxy は task-dispatch に依存している）、
  dispatcher と `GET /llm/sources` の両方が同じ関数で読む（値を捏造しない規律を 1 か所にする）。
- **run の前後の観測を残す**: dispatcher は WU / atomic の run の開始と終了で、その run のアカウントの観測を読み、
  `Event::QuotaEstimated`（D4.3）の `before` / `after` に入れる。
  - `after` は run の終わりに取った観測（run の中で `rate_limit_event` / `token_count` が来ていれば新しい）。
  - `before` の有効性: 「観測の時刻より後に、そのアカウントを使った消費（celeris の run・プロキシの要求）が無く、枠がリセットされていない」なら、
    300 秒より古くても基準として使う（消費が無ければ値は変わらないため）。そうでなければ `None`。

#### D4.2 run ごとの quota 消費の推定式

- **重み付きトークン** `W = in_uncached + 0.1·cache_read + 1.25·cache_creation + r_out·output`。`r_out` は model の定価の出力 / 入力比
  （`pricing.rs` に単価があればそれ。無ければ provider の既定: claude 5、codex 4）。`weights_version = "quota-weights/1"`。
  定額プランの quota は概ね計算量（≒定価）に比例する、という仮定の初期値で、後の較正で直す（U-F4）。
- 窓 w ∈ {five_hour, seven_day} ごとに、消費 `q_w`（パーセントポイント、0〜100）を次の順で決める（`method` に残す）:
  1. `measured`: `before` と `after` が有効で、同じ窓（`resets_at` が同じ）で、run の間にそのアカウントを使った他の run が無い →
     `q_w = 100·(u_after − u_before)`（負なら 0）。
  2. `apportioned`: 同じアカウントで重なった run の集合について、集合の最初の開始前と最後の終了後の観測が有効 →
     `Δu` を各 run の `W` の比で按分する。集合の最後の run が終わった時点で決まる（それまでは `pending`）。
  3. `estimated`: 上のどちらも無い → `q_w = k_w(source)·W`。`k_w` は同じ source の直近 14 日の `measured` の run（最大 20 件）の
     `Σq / ΣW`（比の和。外れ値に強い）。`measured` が 3 件未満なら 4 へ。
  4. `unknown`: `q_w = None`（0 にしない）。
  5. `free`: Qwen など定額でも従量でもない供給元（`openai-compatible`）は `q = 0`、`method = free`。
- **既知の限界**: 人が同じ Max / ChatGPT のアカウントを celeris の外で使うと、`measured` にその消費が混ざる（上に偏る）。celeris からは
  区別できない。`measured` は「その区間にそのアカウントで起きた消費」であって、run だけの消費の上限と読む（U-F3）。

#### D4.3 記録と集計

- `Event::QuotaEstimated { run_id, work_unit_id: Option<String>, source, account: Option<String>, windows: [{window, before, after, resets_at, used_pct}],
  weighted_tokens, method, calibration: Option<{k, samples}>, weights_version, list_price_usd: Option<f64> }`（新しい Event。
  `WorkerFinished` には足さない。ADR-0072 E1/E2 の逸脱節と同じく、struct literal の多数の箇所を避けるため）。`apportioned` は後から
  同じ `run_id` の Event をもう 1 件出す（最後の Event が有効）。
- `ExecutionMetrics` に追加（`serde(default)`）:
  - `quota: Vec<QuotaUse { source, account, window, used_pct, runs, method_counts }>`（アカウント × 窓の合計）
  - `quota_unknown_runs: u32`
  - `cost_usd_complete: bool`（run の中に単価の無いモデル・usage の無い run が 1 件でもあれば `false`）。`cost_usd` は参考値として残す。
- WU ごとの集計: `TaskExecutionView` の WU に `quota`（その WU の run の合計）を足す。
- `GET /metrics/execution`: グループごとに `quota`（source × 窓の合計と method の内訳）と `cost_usd_complete` を足し、応答の最上位に
  `accounts_now`（`GET /llm/sources` の accounts と同じ値: `remaining_short` / `remaining_long` / `cooldown_until`）を足す。集計は E6 で入った
  `execution_metrics_task_rows` の索引を使い、`QuotaEstimated` を持つタスクだけ events に落ちる（既存の `needs_events` と同じ形）。
- GUI（Execution 節と案件の DAG）: 主表示は「claude-a 5h 3.2pt / 7d 0.6pt（実測）· codex-b 7d 4.1pt（推定）」、定価は小さく
  「参考 $11.21（一部のモデルの単価が不明なため過小）」。`unknown` は「不明」と書き、0 と書かない。
- **quota は観測と記録だけ**。quota の値で dispatch を止めたり、lane・アカウントの選択を変えたりしない（それは ADR-0049 / 0053 の既存の
  残量スコアの仕事で、予算管理は別プロジェクト。CLAUDE.md の禁止）。

### D5. WU ごとの lane と planner のコスト

#### D5.1 planner の出力に WU ごとの `features`

- planner プロンプトの JSON 例と説明に `features`（`TaskFeatureHints` の 9 軸、`low | medium | high`）を足し、**各 WU に少なくとも
  judgment / ambiguity / verifiability / reversibility / consequence の 5 軸を書け**と指示する。軸ごとの 1 行の定義と、例
  （「単価表の更新は judgment=low, ambiguity=low, verifiability=high（checks がある）, reversibility=high」）を載せる。
- lane は書かせない（書けば schema 違反。ADR-0069 D1）。担当・モデル ID も同じ。
- 検証: `features` が `TaskFeatureHints` として読めなければ**計画の検証エラー**にする（今の `.ok()` で黙って捨てるのをやめる。v1 の保存済みの
  計画は読み取り時には今どおり寛容に読む）。5 軸が欠けた WU は拒否しない（欠けた軸は Task から推定した値のまま）が、`RoutingDecided` の
  `reasons` に `features_source: work_unit(partial)` を残す。
- `checks` を持つ WU は view の acceptance が `Check::Command` になり verifiability が上がる（今の `work_unit_view` のまま）。planner に
  「機械的に確かめられる WU には実行できる `checks` を書け」と明記する（E6-3）。

#### D5.2 gate の再利用と lane の上限

- lane は今どおり `decide_for_work_unit`（WU の view + WU の features → `ModelPolicy` → 組織の天井）。新しい規則表は作らない。
- **WU の lane の上限**: `WU の lane ≤ max(Task の lane, standard)`。WU の features で frontier に上がれるのは、Task 自身の判定が frontier
  （または人の明示）のときだけ。planner（LLM）が全 WU に judgment=high を書いて費用を膨らませるのを防ぐ。下げる方向（cheap）は制限しない。
  `[execution] work_unit_lane_cap = "task" | "none"`（既定 `task`）。丸めたら `clamped_by: "work-unit lane cap (task lane <l>)"`。
- 計画 1 つの lane の分布（frontier / standard / cheap の件数）を `ExecutionPlanned` の採用時に `RoutingDecided` とは別に計算し、
  GUI の計画の見出しに出す（膨らみを人が見て分かるように）。

#### D5.3 planner 自身の lane とサイズ

- `[execution.planner] tier`（新設、既定 **`standard`**）。planner run の `LaneDecision` は `rule_id = planner/system-standard`、
  `source = System`（組織の天井で丸めない扱いは今と同じ）。人の明示（Task の `tier:frontier`）があればそれに従う。
- `[execution.planner] max_turns` 既定 40 → **24**、`max_wall_secs` 1,200 → **900**。プロンプトに「計画 run はコードの調査をしない。
  調査が要るなら investigate の WU にせよ」と書く（E6-4 の時間の多くは探索）。
  - 付記（2026-11-09）: 既定は ADR 2026-11-09-planner-turn-limit-and-comment-interrupt D3 で 40 turn / 1,200 秒に戻した（G2 の後に 24 turn で
    13 件が `error_max_turns`）。lane・prompt・計画のサイズの上限はこの節のまま。
- **計画のサイズの上限**（`validate` で拒否。1 回だけ再試行 → それでも駄目なら ADR-0072 D14 のとおり atomic に倒す / replan なら blocked）:
  `rationale` ≤ 1,500 文字、WU の `objective` ≤ 2,000 文字、`title` ≤ 120 文字、`done_when` ≤ 8 件 × 300 文字、`checks` ≤ 6 件、
  計画の JSON 全体 ≤ 24 KiB。
- **replan は差分だけを出す**: schema `celeris.execution-plan-delta/1`
  `{base_version, rationale, add: [WorkUnitSpec], modify: [{key, …変える欄だけ}], remove: [key], phases?: [PhaseSpec]}`。
  done の WU・統合済みの工程は書かない（daemon が持ち越す）。daemon は旧版に差分を当てて新しい版の全体を作り、その全体を v1 / v2 の検証に
  通す（done の不変は構造上守られる）。`ExecutionPlanned` には今どおり**全体**を残す（監査と replay は変えない）。
  差分の件数（added / changed / removed）を `ExecutionPlanned.reason` の後ろに決定的な形で足す（E5 の未実装「版の差分の件数」も解消）。
  旧形式（全体）の replan 出力も受け付ける（移行期間）。

### D6. repair の分類の追加と成果物の登録

#### D6.1 `review_timeout`

- 条件（決定的）: 不合格の `Check::Command`（または workspace の check）の reason が `command timed out after` で始まる
  （`crates/task-dispatch/src/review.rs:295, 407, 531` の固定文言）。
- 処置: まず **daemon が同じコマンドを 1 回だけ、timeout を 2 倍（上限 1,800 秒）にして再実行する**（LLM なし。cold compile など環境の遅さなら
  これで通る）。通れば判定を差し替えて続ける（`ReviewVerdict` を追記。attempts は変えない）。
- それでも timeout なら repair WU（class `review_timeout`、max_turns 20、wall 1,200、lane cheap）: 目的は「コードを変えずに、この検査が時間内に
  終わる状態を作れ（同じ環境でビルドを温める等）。コードを変える必要があると判断したら `plan_issue` を書け」。

#### D6.2 `merge_base`（Task 内部の最終レビュー）

- 条件: 不合格の `Check::Command` の cmd が `merge-base --is-ancestor` を含む（E6 の criterion 5 の形）、または配送前の検査で
  base が先行している。
- 処置: daemon が Task の worktree で base を決定的に merge する（D1.4 の統合と同じ手順・同じ冪等性）。衝突が無ければ再レビュー。
  衝突があれば repair WU（class `merge_base`、D1.4 の 3 と同じ最小 context）。配送の `[delivery-repair]`（E6）はそのまま。
- repair の class は `Event::RepairScheduled{work_unit_id, key, class, origin: review|integration|delivery|planner}` として残す。
  `execution_metrics` は title の接頭辞ではなくこの Event を読む（`unknown` を無くす。planner が replan で書いた `kind = repair` は `planner`）。

#### D6.3 成果物の登録: **daemon の run 後の走査**（worker のプリアンブルでも API の走査でもない）

- ADR-0067 D3 の未申告成果物の走査を、git worktree の Task にも広げる: run の後に、その run の **`artifacts_dir` の中**
  （WU なら WU の artifacts）を走査し、人が読む成果物（`*.md`、`*.html`、`*.pdf`、`*.csv`、`*.png`。`checkpoint.json` / `result.json` /
  `request.json` / `prompt.txt` / `execution-plan*.json` / `project-plan*.json` と `phase-reports/` の重複は除く）で未登録のものを
  `ArtifactProduced{declared: false}` として記録する（上限は ADR-0067 D3 と同じ 20 件・1 MiB）。
- 採らない案: (a) プリアンブルで登録を促すだけ — LLM の遵守に頼り、E6 でも守られなかった。指示は足すが、登録は走査で保証する。
  (b) `GET /tasks/{id}/artifacts` がディスクを走査する — events が正本という原則（DESIGN 原則 6）に反し、run への帰属も失う。

#### D6.4 小さな修正（F1 に入れる）

- reviewer run の `runs` 索引の `finished_at` / `usage` 欠落（E6-10）: `on_review_finished` の「不合格 → replan」経路の `run_index_finish` を
  確かめ、`celerisctl replay --check` の fixture で再現してから直す。

---

## 4. 上限（ADR-0072 D18 の改訂）

| 設定 | 既定 | 変更 | 超えたとき |
|---|---|---|---|
| `parallel` | `false` | 新設。`true` で planner に v2 を出させる | — |
| `max_parallel_work_units` | 3（上限 6） | 新設。Task・CoS・人・profile で狭められる | 起こさない（待つ） |
| `max_phases` | 5 | 新設 | 計画の検証で拒否 |
| `max_work_units` | 8 → **10**（v2 のみ。v1 は 8 のまま） | 統合 WU・repair は数えない | 計画の検証で拒否 |
| `max_total_work_units` | 16 → **24**（統合 WU を除く） | 並列で repair が増えるため | replan を拒否 → blocked |
| merge の repair / 工程 | 2 | 新設 | replan |
| `max_repairs` / 同じ class | 3 / 2 | class に `review_timeout` / `merge_conflict` を追加 | 従来の `ReviewFail` |
| `max_replans` | 3 | phase-gate の replan も数える | blocked |
| `max_runs_per_task` | 24 | 変えない（並列は run の数を増やさない） | blocked |
| `[execution.planner] tier / max_turns / max_wall_secs` | standard / 24 / 900 | 変更（D5.3） | — |
| 計画のサイズ | D5.3 の表 | 新設 | 拒否 → 1 回再試行 |
| `work_unit_lane_cap` | `task` | 新設 | 丸めて記録 |
| 案件計画のマイルストーン数 | 12 | 新設 | 拒否 → 1 回再試行 |
| `max_task_tokens` | 無し | 変えない。**quota の上限は作らない**（D4.3） | — |

> **注意（Phase F5-fix で追記）: 並列数 × target の容量。** 自分の worktree で走る v2 の WU は `CARGO_TARGET_DIR` を WU ごと
> （`<build_cache_dir>/cargo/<repo-key>/wu-<work_unit_id>`）に持つ。Rust のリポジトリでは 1 つの target が数 GB〜十数 GB になるので、
> ビルドキャッシュのディスクには最悪「`max_parallel_work_units` × 並列に走る Task の数 × 1 target の大きさ」が同時に要る
> （本番は 252G）。daemon は WU が終端（done / cancelled / superseded）になった時点でその target を消すが、並列に走っている間の
> 分は消せない。`min_free_disk_mb` の検査（`build_cache_dir` を含む）が新しい run を止める最後の砦になる。大きなリポジトリで
> 並列数を上げるときはこの容量を見積もってからにする。

## 5. 監査・互換・SPEC との関係

### 5.1 監査（events が正本）

新しい Event（すべて追加のみ、Task の状態を変えるのは `Transitioned` だけ）: `WorkUnitCommitted`、`PhaseIntegrated`、`PausePointsResolved`、
`PhaseReported`、`QuotaEstimated`、`RepairScheduled`、`ProjectPlanProposed`、`ProjectPlanDecided`。新しい `Trigger`: `PhaseGate`、`PhaseResume`
（どちらも attempts を変えない。`attempt_history` / `replay` / `classify_task_failure` の集合に入れない。遷移の全列挙テストに足す）。
`RoutingRecord` は既存の `work_unit_id` を実際に埋める。

### 5.2 migration 0027（`SCHEMA_VERSION` 26 → 27。F2 で入れる）

```sql
-- ADR-0074 D1。すべて events の派生（lease は tasks の lease と同じく揮発で、replay の比較から外す）。
ALTER TABLE work_units ADD COLUMN phase TEXT;               -- v2 の工程の key（v1 は NULL）
ALTER TABLE work_units ADD COLUMN lease_run_id TEXT;
ALTER TABLE work_units ADD COLUMN lease_expires_at TEXT;
ALTER TABLE work_units ADD COLUMN branch TEXT;              -- celeris-wu/<task_id>/<key>
ALTER TABLE work_units ADD COLUMN base_commit TEXT;
ALTER TABLE work_units ADD COLUMN head_commit TEXT;         -- WorkUnitCommitted
ALTER TABLE work_units ADD COLUMN integrated_commit TEXT;   -- PhaseIntegrated
CREATE INDEX IF NOT EXISTS idx_work_units_lease ON work_units (lease_expires_at) WHERE lease_run_id IS NOT NULL;
```

- `kind` は TEXT なので `integrate` を足しても CHECK の変更は要らない（`WorkUnitKind::parse` に足す）。
- F1 / F3 / F4 は migration を持たない（F3 の quota は Event と既存の索引のフォールバック、F4 の案件計画は plan タスクの events と既存の
  `milestones` / `tasks` の列）。F4 で `Project.auto_advance` は `projects` の JSON の中（ある場合）か列の追加が要るかを F4 の着手時に確かめ、
  列が要るなら migration 0028 にする。
- `SchemaTooNew`（ADR-0013 D5）どおり旧いバイナリは 27 を開けない。ロールバックは ADR-0040 D2。追加の列は落としても events から作り直せる
  （`rebuild_work_units_and_runs` に phase / branch / commit の復元を足す。lease は比較しない）。
- API / GUI は追加だけ（`TaskExecutionView` の WU に phase / branch / quota、`ExecutionMetrics` の quota 欄、`AttentionItem::PhaseCheckpoint`、
  新しいエンドポイント 3 つ）。`api-v1.schema.json` / `event.schema.json` / `execution-plan.schema.json` を再生成し、新しく
  `project-plan.schema.json` を足す。

### 5.3 SPEC との関係（SPEC.md は編集しない）

- §3.3 仕事の木: 案件の最上段 = マイルストーンの DAG になる。WU は今どおり木に出さない（ADR-0072 D2）。子 Task は木に出る。
- §3.5 報告: 工程の途中報告（D2.3、機械的な束ね）→ マイルストーンの判定（ADR-0038、秘書のまとめ）→ 案件、の順で上ほど圧縮される。
  通知は「数時間単位」: 途中確認は既定で無効、止まるのは人・CoS が頼んだ工程だけ。
- §3.6 認可: 途中確認は認可（今回だけ / 今後ずっと）ではない。approvals の行を作らない。
- §5「部をまたぐ連携は秘書が認める」: planner の children が別の部に当たれば既存の秘書への質問（ADR-0033）。WU は今どおり部をまたがない。
- §7 途中目標: 「予め大まかに決めておいて、適宜再設計する」= 案件計画（D3.3）と案件 replan（D3.4）。「途中目標の達成ごとに判定」=
  マイルストーンごとの ADR-0038。**差分**: §7 は途中目標を「次の 1 つ」ずつ出す読み方もでき、今の実装（直列の鎖）はそれに合わせていた。
  本 ADR は「全体を大まかに DAG で出し、Go は 1 つずつ（依存ごと）」にする。人の決定 3 に基づく拡張で、SPEC の文言とは矛盾しない。
- §8（追記）「登録済みアカウントの予算とのバランス」: D4 は観測と記録だけ。バランスを取る選択は ADR-0049 / 0053 の既存の残量スコアのまま。
- DESIGN 原則 1（協調に LLM を使わない）: 統合の merge・途中報告・quota の推定・案件計画の検証と採用はすべて決定的。LLM は planner / worker /
  reviewer / 秘書の計画 run と repair WU だけ。

## 6. 採らない（代替案と却下の理由）

- **R1: 同じ worktree で WU を並列に走らせる**。同じファイルの同時編集、`.git/index.lock` の奪い合い、checkpoint の上書き。
- **R2: 並列の WU を子 Task にする**。ADR-0072 R1 と同じ（worktree・レビュー・配送が複製され、GUI が実行の雑音で埋まる）。
- **R3: 統合を常に LLM にさせる**。衝突の無い merge は決定的にできる。LLM は衝突の解消だけ（repair WU）。
- **R4: 工程ごとに LLM の reviewer**。費用と壁時計が工程の数だけ増える。工程では決定的な検査、人が見たいときは途中確認（D1.8）。
- **R5: 同じ工程の中で複数の依存を許す（多親の積み上げ）**。WU の基点を作るのに工程の中の小さな統合が要り、統合が 2 か所になる。後の工程に置けば足りる。
- **R6: 兄弟の WU が失敗したら走っている WU を止める**。途中の成果を捨てる。replan は done の WU を持ち越すので、完走させた方が得。
- **R7: `Status` に `awaiting_human` を足す**。ADR-0072 R3 と同じ。`Blocked` + reason + `ExecutionPhase` で足りる。
- **R8: マイルストーンを `milestone: true` のフラグで決める**。D3.1 の 1〜4。
- **R9: 途中目標を Task だけで表し `milestones` を捨てる**。reached / redesigned / paused（ADR-0044 D6）と ADR-0038 の判定の台帳が消え、
  今の GUI・通知（`MilestoneReady`）を作り直すことになる。1:1 で結べば両方を活かせる。
- **R10: 案件計画を人の承認なしで採用する**。SPEC §7 と人の決定 3（HUMAN GATE）に反する。
- **R11: 費用の主指標を定価 USD のままにする**。定額プランでは実支出ではなく、単価の無いモデルが 0 に見える（E6-6）。
- **R12: quota で dispatch を止める・選択を変える**。予算管理は別プロジェクト（CLAUDE.md）。選択は既存の残量スコア。
- **R13: planner に lane を書かせる**。ADR-0069 D1。features だけ書かせ、lane は policy と天井と上限（D5.2）で決める。
- **R14: replan で全体を書き直させる**。done の WU の写しで出力が膨らみ、写し間違いで拒否される（E6-5）。
- **R15: WU の中での再分割（再帰）**。3 層固定（人の決定 3）。大きすぎれば children。
- **R16: 成果物を API がディスクから拾う**。D6.3 (b)。
- **R17: 残量を外部の新しい API で取りに行く**。既存の観測（stream の rate limit と codex の rateLimits）で足りる。足りない分は `unknown` と書く。

## 7. Phase F1〜F5 の実施計画

各 Phase の完了時に `cargo fmt --all -- --check` / `cargo test --workspace` / `cargo clippy --workspace --all-targets -- -D warnings` を通す。
GUI を触る Phase では `pnpm typecheck` / `lint` / `test` / `gen:types` の差分ゼロ（2 回）/ `mobile-audit` の違反 0 / `pnpm build`。
テストは偽のアダプタとスタブの CLI・一時ディレクトリの git リポジトリだけを使い、外部ネットワークに出ない。

### F1: WU ごとの lane、planner の lane とサイズ、replan の差分、repair の分類、成果物の登録（小さく、費用に直結）

- **受け入れ条件**:
  - (a) planner プロンプトに WU ごとの `features` の説明と例があり、`build_execution_plan_prompt` のスナップショットで確かめる。
  - (b) `features` が `TaskFeatureHints` として読めない計画は検証エラー（1 回再試行 → atomic）。保存済みの v1 計画（任意の JSON）は読める。
  - (c) `judgment=low, ambiguity=low, verifiability=high, reversibility=high` と `checks` を持つ WU が cheap、features の無い WU は Task の lane、
    Task が standard のとき WU の features が frontier を示しても standard に丸まる（`clamped_by` に記録）。
  - (d) planner run が `standard`（`rule_id = planner/system-standard`）、`max_turns` 24 / `max_wall_secs` 900。人の明示 `tier:frontier` の Task では frontier。
  - (e) サイズ上限を超えた計画が拒否され、再試行の後に atomic に倒れる。
  - (f) replan の差分出力（add / modify / remove）が旧版に当てられ、done の WU を書かなくても v(n+1) が採用される。全体形式の replan も受け付ける。
    `ExecutionPlanned.reason` に差分の件数。
  - (g) `command timed out after` の不合格で、daemon が 2 倍の timeout で 1 回再実行し、通れば attempts 不変で合格に進む。通らなければ
    `review_timeout` の repair WU。
  - (h) `merge-base --is-ancestor` の不合格で、衝突なしなら daemon の merge → 再レビュー、衝突ありなら `merge_base` の repair WU。
  - (i) `RepairScheduled` が残り、`repairs_by_class` に `unknown` が出ない（planner の repair は `planner`）。
  - (j) git worktree の Task で `artifacts/report.md` が `ArtifactProduced{declared:false}` として登録され、`GET /tasks/{id}/artifacts` に出る。
  - (k) reviewer run の `runs` 索引の欠落が直る（`replay --check` の fixture）。
- **触るファイル**: `crates/task-core/src/{execution_plan.rs, model_policy.rs, execution.rs, execution_metrics.rs, model.rs}`、
  `crates/task-worker/src/claude_code.rs`（planner プロンプト）、`crates/task-dispatch/src/{dispatcher.rs, review.rs, undeclared_artifacts.rs}`、
  `crates/task-ops/src/execution.rs`（差分の適用）、`crates/celeris/src/config.rs`（`[execution.planner] tier`、`work_unit_lane_cap`）、
  `docs/protocol/execution-plan-delta.schema.json`（新規）。
- **テスト（名前は目安）**: `execution_plan::tests::features_must_parse_as_task_feature_hints`、`plan_size_limits_reject_oversized_rationale`、
  `model_policy::tests::work_unit_features_lower_a_mechanical_unit_to_cheap`、`work_unit_lane_is_capped_by_the_task_lane`、
  `dispatcher::tests::planner_run_uses_the_standard_lane_by_default`、`replan_delta_carries_done_units_without_restating_them`、
  `review_timeout_reruns_once_with_double_timeout_before_repair`、`merge_base_failure_merges_base_deterministically`、
  `repair_scheduled_event_names_the_class`、`git_worktree_task_registers_report_md_as_an_artifact`、
  `claude_code::tests::execution_plan_prompt_asks_for_per_unit_features`。
- **並行**: F1 は単独（F2 / F3 と `dispatcher.rs` を共有するので先に入れる）。

### F2: WU の並列（schema v2、WU の worktree、統合 WU、鍵 (task, WU)）

- **受け入れ条件**:
  - (a) execution-plan/2 の検証（工程の順、同じ工程の依存は 1 つまで、後の工程への依存の拒否、`children` は空だけ許す）。v1 の計画の挙動・プロンプトが変わらない。
  - (b) migration 0027 と旧い DB からの移行テスト。
  - (c) 3 つの独立した WU（同じ工程）が `max_parallel_work_units = 3` で同時に走り、それぞれ `celeris-wu/<task>/<key>` の worktree で commit し、
    統合 WU が決定的に merge して `PhaseIntegrated` を残す。`max_parallel_work_units = 2` なら 2 本ずつ。provider の `concurrency = 1` なら 1 本ずつ。
  - (d) 積み上げ: 同じ工程の `b depends_on a` は a の完了後に a のブランチから切られ、統合は葉（b）だけを merge する。
  - (e) 衝突する 2 つの WU で `merge-<phase>-<key>` の repair WU ができ、done の後に統合が続きから再開される（済んだ merge を飛ばす）。
  - (f) 統合後の検査の失敗が repair（分類に当たる）か replan（当たらない）になる。
  - (g) 兄弟が走っている間の WU の failed / question で Task が遷移せず、in-flight が 0 になってから replan / `WorkerQuestion` になる。
  - (h) 再起動の照合: WU の run の途中でデーモンを作り直すと、WU が needs_continuation / ready に戻り、統合の途中なら冪等にやり直す。
    全部が死んだ Task は既存の `reclaim_expired_leases` → `InfraRequeue`。
  - (i) Cancel で走っている全 WU の run が止まり、未完了の WU が cancelled。
  - (j) 公平性: Ready の別の Task がいるとき、並列 WU の 2 本目より先にその Task の 1 本目が起きる。
  - (k) remote / `dir` の repo / Shared の Task では並列 1 に倒れ、理由が記録される。
  - (l) GUI: WU の表に工程の列（見出しで工程ごとにまとめる）・同時に走っている run・ブランチ。`gen:types` の差分ゼロ、`mobile-audit` の違反 0。
- **触るファイル**: `crates/task-core/{migrations/0027_parallel_work_units.sql, src/store.rs, src/execution_plan.rs, src/model.rs, src/transition.rs}`、
  `crates/task-dispatch/src/{dispatcher.rs, execution_scheduler.rs, checkpoint.rs}`、新規 `crates/task-dispatch/src/integration.rs`（git の merge と冪等性。
  daemon 側の git 操作だけ）、`crates/task-worker/src/{protocol.rs, preamble.rs}`（WU の worktree と commit の指示）、`crates/task-ops/src/{execution.rs, replay.rs, view.rs}`、
  `crates/task-api`（types / schema）、`crates/celeris/src/config.rs`、`gui/app/components/ExecutionSection.tsx`、`gui/app/lib/task-execution.ts`。
- **テスト**: `execution_plan::tests::v2_rejects_two_intra_phase_dependencies`、`runnable_work_units_respects_the_parallel_limit`、
  `dispatcher::tests::three_independent_units_run_in_parallel_and_integrate`、`stacked_unit_branches_from_its_dependency`、
  `integration_conflict_creates_a_merge_repair_and_resumes`、`sibling_failure_waits_for_in_flight_units_before_replan`、
  `parallel_units_survive_dispatcher_restart`、`cancel_stops_every_work_unit_run`、`ready_task_first_run_beats_a_second_parallel_unit`、
  `remote_workspace_falls_back_to_serial`、`store::tests::migration_27_adds_work_unit_lease_columns`、`integration::tests::merge_is_idempotent_after_restart`（一時 git リポジトリ）。
- **並行**: F1 の後。(a) の schema の commit を最初に入れれば、F3 の途中確認はその上で並行できる。

### F3: 途中確認と quota 指標（2 つは独立。quota は F1 の後すぐ並行可、途中確認は F2 (a) の後に並行可）

- **受け入れ条件（途中確認）**:
  - (a) `PausePolicy`（none / each_phase / after）を人と CoS が書け、採用時に `PausePointsResolved` へ解決される。planner の出力には欄が無い。
  - (b) 停止点の工程の統合の後で `PhaseGate`（→ Blocked、reason `awaiting_human`、attempts 不変）、`PhaseReported` と `phase-reports/<n>-<phase>.md`。
  - (c) 受信箱に `PhaseCheckpoint`、questions には出ない。`NotificationKind::PhaseCheckpoint` が 1 回だけ鳴り、`QuestionBlocked` は鳴らない。
  - (d) `continue` / `replan`（note 必須）/ `withdraw` がそれぞれ `PhaseResume{Continue}` / `PhaseResume{Replan}` → planner / `Cancel` になる。awaiting_human 以外は 409。`Answer` は 409。
  - (e) v1 / atomic の Task で `pause_after` が無害に受け付けられる。
  - (f) GUI: Task 詳細に途中報告と 3 つのボタン、受信箱の新しい項目。
- **受け入れ条件（quota）**:
  - (g) run の前後の観測から `QuotaEstimated` が measured / apportioned / estimated / unknown / free を決定的に出す（表のテスト）。
  - (h) `before` の有効性（消費の無い古い観測は使う、枠のリセットや他の消費があれば使わない）。
  - (i) `ExecutionMetrics.quota` と `cost_usd_complete`、WU ごとの quota、`GET /metrics/execution` の `quota` と `accounts_now`。
  - (j) GUI: quota が主、定価が参考（「不完全」の表示）、unknown は「不明」。
  - (k) quota の値で dispatch・lane・アカウントの選択が変わらないこと（同じ入力で同じ `RoutingDecided` になることを確かめる）。
- **触るファイル**: `crates/task-core/src/{model.rs, transition.rs, execution_metrics.rs, notify.rs}`、新規 `crates/task-core/src/quota.rs`（推定式の純粋関数）、
  `crates/task-dispatch/src/{dispatcher.rs, accounts.rs}`、`crates/llm-proxy/src/sources_view.rs`（関数の移動だけ）、`crates/task-ops/src/{inbox.rs, add.rs, view.rs}`、
  `crates/task-api`（phase-gate、metrics、types）、`crates/celeris/src/notify.rs`、`gui/app/components/ExecutionSection.tsx`、受信箱の画面。
- **テスト**: `quota::tests::measured_when_exclusive_and_fresh`、`apportioned_by_weighted_tokens_when_runs_overlap`、`estimated_uses_ratio_of_sums_calibration`、
  `unknown_is_never_zero`、`dispatcher::tests::pause_after_design_blocks_with_awaiting_human`、`phase_gate_continue_resumes_the_next_phase`、
  `phase_gate_replan_requires_a_note`、`notify::tests::phase_checkpoint_is_not_a_question`、`execution_metrics::tests::cost_usd_complete_is_false_with_an_unpriced_model`。
- **並行**: quota（(g)〜(k)）と途中確認（(a)〜(f)）は別の担当で並行できる。`dispatcher.rs` の衝突は、quota は run の開始・終了の記録だけ、
  途中確認は統合の後の分岐だけを触るよう分ける。

### F4: 案件レベルの計画（CoS の計画、人の承認、GUI の DAG、子 Task の分割）

- **受け入れ条件**:
  - (a) `is_milestone_task` の述語（対話・plan・support・子を除く）と、案件直下の Task と途中目標の 1:1（`task_ops::add` が行を作る）。
  - (b) `POST /projects/{id}/plan {mode: "milestones"}` の秘書 run（偽のアダプタ）が `project-plan/1` を出し、検証を通ると `ProjectPlanProposed`・
    途中目標（proposed）・top-level の draft Task（`depends_on` 付き）ができ、受信箱の `drafts` に 1 まとまりで出る。
  - (c) `decide approve` で全部が approved / ready になり、依存の無いものから dispatch される。`reject` で redesigned / cancelled と秘書への対話。
  - (d) 依存先が done でも reached までは依存する Task が dispatch されない。`ok` で reached → Go が開く。`auto_advance = true` なら done で進む。
  - (e) 案件 replan の差分（dispatch 前のものだけ変えられる、`cancel` は明示）が同じ承認を通る。承認までは現行の計画で動く。
  - (f) execution-plan/2 の `children` が既存の委譲の検証を通って子 Task になり、`child:<key>` の依存で WU が待つ。部またぎは秘書への質問。
  - (g) 案件計画の無い既存の案件の挙動（直列の途中目標、ADR-0038 の `ok` の旧い意味）が変わらない。
  - (h) GUI の案件ページに DAG（節点の状態・進み・quota・止まっている理由）、提案中の計画の承認 / 却下、節点ごとの ok / 議論 / ng。モバイル幅は縦の一覧。
- **触るファイル**: 新規 `crates/task-core/src/project_plan.rs`（schema・検証・差分）、`crates/task-core/src/{org.rs, model.rs, delegate.rs}`、
  `crates/task-ops/src/{project_plan.rs, milestone_review.rs, add.rs, inbox.rs}`、`crates/task-dispatch/src/dispatcher.rs`（Go の判定、children の採用）、
  `crates/task-worker/src/claude_code.rs`（秘書の案件計画プロンプト、planner の children の説明）、`crates/task-api/src/{project_plan.rs, types.rs, schema.rs}`、
  `gui/app/routes/projects.$id.tsx` ほか、`docs/protocol/project-plan.schema.json`。
- **テスト**: `project_plan::tests::rejects_cycles_and_unknown_keys`、`task_ops::project_plan::tests::approve_readies_the_whole_dag_in_one_transaction`、
  `dispatcher::tests::dependent_milestone_waits_for_reached_not_done`、`project_replan_delta_cannot_modify_a_started_milestone`、
  `planner_children_become_delegated_child_tasks`、`legacy_project_keeps_linear_milestones`。
- **並行**: F2 / F3 の後（`dispatcher.rs` と GUI の衝突を避ける）。ops / api / GUI は分けて並行できる。

### F5: dogfood（2 回）

- **F5a（F1 の後）**: gate = on（本番設定の切り替えは人の判断）で、E6 と同規模の自己改善のタスクを 1 件流す。E6 と並べる指標:
  WU の lane の分布（frontier / standard / cheap）と `rule_id`、planner の run の時間と出力トークン、replan の出力の大きさ、repair の class
  （`unknown` が 0 か）、成果物の一覧、attempts、壁時計、定価（参考）。
- **F5b（F4 の後）**: `parallel = true`、案件計画（2〜3 のマイルストーン、独立 / 直列を混ぜる）と `pause_after` を 1 か所で流す。E6 と F5a に並べる指標:
  壁時計（工程ごと・並列の効き目）、統合の衝突と repair、途中確認の往復、アカウント × 窓の quota（method の内訳）、`accounts_now` の推移。
- 実行: 認証が使える環境ではエージェントが実行して証跡を PROGRESS に残す（ADR-0009 P-34）。使えなければ手順を書いて人に頼む。
  `parallel` と `gate` の既定を変えるかは結果を見て人が決める。

## 8. 未解決事項（F0 時点。既定を選んで記録する）

- **U-F1**: 同じ工程の並列 WU が同じファイルを触る計画をどこまで planner に避けさせるか。既定は「衝突は統合で repair」。F5b の衝突率で、
  WU の `context.paths` の重なりを検証で警告するかを決める。
- **U-F2**: 並列の WU が ADR-0066 の共有 `CARGO_TARGET_DIR` のロックで実質直列になる可能性。F5b で WU の run の中のビルド待ちを測り、
  WU ごとの target dir（コピーから始める）にするかを決める。
- **U-F3**: 人が celeris の外で同じ Max / ChatGPT のアカウントを使うと `measured` が上に偏る。区別の手段は無い。GUI に注記する。
- **U-F4**: 重み付きトークンの係数（cache 0.1、書き込み 1.25、出力比）と、定額プランの quota が定価に比例するという仮定は未検証。
  `measured` が溜まったら source ごとに `W` と `q` の相関を見て直す（`weights_version` を上げる）。
- **U-F5**: codex の `token_count` の rate limits がどの頻度で来るか（run の中で `after` が新しくなるか）。来なければ codex の run は
  estimated / unknown に寄る。F3 で codex のスタブ・F5 の実機で確かめる。
- **U-F6**: 案件直下に CoS が `create_task` で作る Task を draft にする変更（D3.8）が、今の CoS の使い方（案件の中の小さな雑用）を重くしないか。
  F4 の着手時に本番の案件直下の Task の作られ方を数えて決める。
- **U-F7**: `Project.auto_advance` を列にするか JSON にするか（§5.2）。
- **U-F8**: 途中報告を秘書に要約させるか（SPEC §3.5 の圧縮をもう 1 段）。既定はしない（機械的な束ねだけ）。F5b で人の読みやすさを見て決める。
- **U-F9**: `review_timeout` の再実行は環境の遅さを前提にする。本当に遅いテスト（無限ループ）では 2 倍の時間を無駄にする。上限 1,800 秒で抑えた。
- ADR-0072 §7 の U1（context 超過の文言）・U2（codex の peak context）・U7（idle timeout）・U8（上限到達の質問のボタン）・U9（remote の
  mechanical checkpoint）・U10（gate の閾値）は本 ADR では扱わない（F5 で機会があれば記録する）。U3（WU 並列）は D1、U4（WU の commit）は
  D1.2 で v2 について解消する。U5（部をまたぐ WU）は D3.7 の children で「別の Task」にする既定を保つ。

## Phase F1 実装時の逸脱・明確化（2026-09-26）

実装しながら見つかった、D5・D6 の記述とコードの食い違い・簡略化・明確化。黙って逸脱せず、ここに記録する
（branch `worktree-agent-abdca7309a6944c0a`、commit は `docs/PROGRESS.md` の Phase F1 節を参照）。

- **環境修正**: 着手前に確認したところ、NFS 移行後の toolchain（cargo/rustc 1.98.1）で
  `crates/task-worker/src/codex_account.rs` の `clippy::result_large_err` は既に別コミット
  （`ad165d3`、`rpc`/`read_account_limits` への `#[allow(clippy::result_large_err)]` + 理由コメント）
  で解消済みだった。F1 の着手時点で `cargo clippy --workspace --all-targets -- -D warnings` は
  warning 0 を確認済み（このコミットへの追加変更はしていない）。
- **D5.1 の `deny_unknown_fields`**: ADR は「`features` が `TaskFeatureHints` として読めなければ
  検証エラー」とだけ書いていたが、`TaskFeatureHints` 自体に `#[serde(deny_unknown_fields)]` が
  無かった（他の欄と違って寛容に読む型のまま）。これでは `{"lane": "frontier"}` のような
  D5.1 が禁じたい欄も「空の `TaskFeatureHints` として読める」ことになってしまうため、
  `TaskFeatureHints` に `deny_unknown_fields` を追加した（`docs/api/v1/event.schema.json` の
  `TaskFeatureHints` に `additionalProperties: false` が付く。`NewTaskSpec.features` 等、
  他の呼び出し元も同じ型を使っているので、そちらも自動的に厳格になる。既存の呼び出し元は
  すべて既知の欄しか書いていないため後方互換は壊れない）。
- **D5.2 の WU lane 上限の実装位置**: ADR は「WU の lane ≤ max(Task の lane, standard)」とだけ
  決めていたが、「Task の lane」をどの時点のどの計算から取るかは明示していなかった。
  `model_policy::decide_for_work_unit` に `task_lane: Option<Tier>` 引数を追加し、呼び出し側
  （`Dispatcher::decide_lane_for_work_unit`）が `[execution] work_unit_lane_cap` の設定に応じて
  `decide_for_task(task, ceiling)`（**エスカレーション前**の policy の結果）を渡す、という形にした。
  リトライのエスカレーション（D6「WU の run はエスカレーションを行わない」）を Task の上限にも
  持ち込まない、という既存方針に合わせた選択。
- **D5.3 の replan プロンプト**: 「replan は差分だけを出す」という決定を、プロンプトにも反映した
  （`replan_context_section` が `celeris.execution-plan-delta/1` の形を示し、差分で書けなければ
  全体形式でもよいと明記）。ADR 本文はプロンプト文面までは指定していなかったため、これは実装上の
  補足（受け入れ条件は「差分を受け付ける」であって「プロンプトを変える」ではないが、D5.3 の
  「replan は差分だけを出す」という決定の趣旨に沿わせた）。
- **D5.3 の差分パッチの「欄を消す」制約**: `WorkUnitPatch` の各欄は `Option<T>`
  （`Some` = 上書き、欠落 = 変えない）にした。素の `serde`/`serde_json` は `Option<Option<T>>` で
  「欄が無い」と「明示的に `null`」を区別できない（`serde_with::rust::double_option` のような
  追加クレートが要る）ため、`harness`/`features`/`budget` のような既に `Option` 型の欄を
  **空に戻す**ことは差分ではできない（新しい値を書く、または `remove` + `add` で作り直す）、
  という制約を型コメントと `docs/protocol/execution-plan-delta.schema.json` の説明に明記した。
  ADR 本文はこの制約に触れていなかったので、Phase F1 の簡略化として記録する。F2/F3 で困る場面が
  出たら見直す（U 節に追記候補）。
- **D6.1/D6.2 の実装位置**: timeout の 2 倍再実行と merge-base の決定的な merge は、
  「daemon が判定を差し替えて続ける」という書き方だったので、`try_review_repair`
  （repair WU を作る層）ではなく、その手前の `review_task`/`run_work_unit_checks`
  （`crates/task-dispatch/src/review.rs` の `exec_check_with_repair_retries`）の中に実装した。
  結果として、1 回目の（失敗した）試行そのものは別の Event として残らず、**最終的な**
  `Event::ReviewVerdict` だけが記録される（「判定を差し替える」を文字どおり実装した形。
  1 回目の timeout の証跡が欲しい場合は `WorkerProgress` に足すことを F2/F3 の課題として残す）。
- **D6.2 の merge コマンド**: Task 内部の最終レビューでの決定的な merge は `git merge --no-edit <ref>`
  を使った（D1.4 の工程統合が使う `--no-ff` は付けない）。Task 内部では複数 WU の統合ではなく
  「base に追いついているか」だけを見ているため、fast-forward できるならそれでよい、という判断。
  F2 で D1.4 の統合を実装するときに、そちらは ADR どおり `--no-ff` を使う。
- **D6.2 の origin の対応範囲**: `execution::RepairOrigin` に `Integration`/`Delivery` を型として
  用意したが、F1 では **`Review`（Task 内部の最終レビュー）と `Planner`（replan が自ら書いた
  repair WU）だけ**を実際に発行する。`Integration` は F2 の工程統合が無いと発生しない。
  `Delivery`（`crates/celeris/src/delivery.rs` の `[delivery-repair]`）は ADR-0074 §6 F1 の
  触るファイル一覧に無く、今回は変更していない（`Event::RepairScheduled` を出さない）。
  配送側の repair WU は Phase E6 の実装のとおり `"repair (<bucket>): …"` という題名の規約に
  従っているため、`execution_metrics::summarize` の**旧経路**（title の接頭辞からの復元）で
  今までどおり分類でき、`unknown` への退行は無い（F1 で新しく `unknown` になるのは、
  `RepairScheduled` も題名の規約も無い、既存の replan 由来 repair WU だけで、これは本 Phase の
  変更で解消済み）。配送側にも `RepairScheduled` を出すかは F2/F3 の課題として残す。
- **(k) で追加で見つかった不具合（本 Phase で修正）**: `Event::WorkerFinished.end` は reviewer
  run では常に `None` だった（`usage` だけでなく）ため、`task_ops::replay::rebuild_work_units_and_runs`
  はこれを常に `RunIndexStatus::HarnessError` として復元し、実際の判定（`completed`/`failed`）と
  食い違っていた。ADR の (k) は `finished_at`/`usage`/`end` の 3 つを挙げていたので、この
  `end` の食い違いも本 Phase の範囲内として直した（正常完了・実質的な不合格・供給側/インフラ都合の
  deferred・discarded の 4 経路それぞれで、`finish_reviewer_run_index` に渡す `RunIndexStatus` と
  同じ判定を `Event::WorkerFinished.end` にも書き戻す）。
- **(k) で見つかったが本 Phase では直していない別の不具合**: 上記の調査中、`dispatcher.rs` の
  「計画の無い Task（暗黙の WorkUnit）の worker run」の `runs` 索引書き込みが、
  `current_run_seq(&events) + 1` を呼んでいる箇所（Phase E2b で追加。`WorkerStarted` を追記した
  **あとに**呼んでいる）で `seq` が実際より 1 大きく記録される不具合を見つけた
  （`task_ops::derive::current_run_seq` の他の 2 箇所の呼び出しは「`WorkerStarted` が既に
  events に入っている前提で、その番号をそのまま返す」という契約で `+1` しておらず、この 1 箇所だけ
  契約を誤って `+1` している）。ADR-0074 §6 F1 の受け入れ条件にもテスト表にも無い、
  ADR-0072 Phase E2b 由来の別の欠陥のため、本 Phase では直さず、`docs/PROGRESS.md` の
  「提案」に記録する（`reviewer_run_usage_is_recorded_in_the_runs_index_and_survives_replay_check`
  テストは worker run の `seq` を比較対象から意図的に外している）。

## Phase F2 実装時の逸脱・明確化（2026-09-26、進行中）

実装しながら見つかった、D1・§4・§5.2 の記述とコードの食い違い・簡略化・明確化。区切り
（(a) → (b) → …）ごとに追記する（黙って逸脱しない）。branch は `docs/PROGRESS.md` の
「Phase F2」節を参照。

- **(a) `max_work_units` の v1/v2 分離**: ADR §4 は「`max_work_units` 8 → 10（v2 のみ。v1 は
  8 のまま）」とだけ書いていたが、既存の `ExecutionLimits` は 1 つの `max_work_units` しか
  持たない。celeris の設定（`[execution]`）がこの値を上書きする経路は F1 の時点でまだ無く
  （`dispatcher.rs` は常に `ExecutionLimits::default()` を渡す）、config 側の分岐を今つくると
  「今回の Phase だけをやる」から外れるため、`ExecutionLimits` に **`max_work_units_v2`**
  （既定 10）を新設し、`validate()` が `spec.schema` で参照するフィールドを切り替える形にした
  （`max_work_units` は v1 用のまま既定 8 で不変）。`max_phases`（既定 5）も同様に新設フィールド
  として追加した（config 経由の上書きは無し。他のサイズ上限フィールドと同じ扱い）。
- **(a) `children` の型**: D3.7 は `children: [{key, title, objective, acceptance, genre, skills,
  repos, features, depends_on}]`（F4 で使う形）を示しているが、F4 の schema をこの Phase で
  先取りしない（CLAUDE.md「次のPhaseの準備を先回りしない」）ため、`ExecutionPlanSpec.children`
  は **`Vec<serde_json::Value>`**（素の JSON 値の配列）にした。F2 の検証は「空の配列であること」
  だけを見る（`PlanValidationError::NonEmptyChildren`）。F4 で実際の型に差し替える。
- **(a) `kind = integrate` の予約**: ADR は「daemon が計画の採用時に足す system WU」とだけ書き、
  planner がこの kind を書いた場合の扱いを明示していなかった。`WorkUnitKind::Integrate` を
  型として追加したうえで、`validate()` に `PlanValidationError::ReservedKind`（v1/v2 共通）を足し、
  計画（planner・人）がこの kind を自分の WorkUnit に書くことを拒否するようにした（system WU
  専用の予約語という設計意図を検証で保証する）。
- **(a) `topo_sort` の tie-break**: D1.1 は「`phases` の配列の順が実行順」とだけ書いている。
  既存の `topo_sort`（トポロジカル順 = `work_units.seq`）は key 昇順だけで tie-break していたため、
  v2 で工程をまたいで依存の無い WU 同士がいると、後の工程の WU が `seq` の上で前の工程の WU より
  先に来てしまう場合があった（scheduler 自体は D1.3 で `phase` 列を見て絞り込むので実行順は
  壊れないが、`seq`・GUI の表示・監査が紛らわしくなる）。`topo_sort` に `phase_rank`
  （工程の key → `phases` の出現順。v1 は空 map で常に rank 0）を足し、`(phase_rank, key)` の
  順で tie-break するようにした。v1 は `phase_rank` が常に空なので挙動は 1 バイトも変わらない
  （`v2_topological_order_respects_phase_order_for_independent_units` で確認）。
- **(a) `apply_delta` と `phases`/`children`**: D5.3（Phase F1）の差分は `work_units` の
  add/modify/remove だけを扱う契約だったが、`ExecutionPlanSpec` に `phases`/`children` が
  増えたことで `apply_delta` の戻り値を組み立てる際にこの 2 欄を決める必要が生じた。
  replan は「工程構成そのものを作り直す」ことを D1 のどこにも要求していないため、
  **`base.phases`/`base.children` をそのまま持ち越す**（delta はまだ工程の再構成を表現できない）
  という最小の選択をした。v2 の replan で工程自体を変えたい場合の経路は F2 (e)/(f) 以降、
  または将来の課題として残る。
- **(b) migration 0027 は SQL 列の追加のみ、Rust の `WorkUnitRow` はまだ変えない**: ADR §5.2 は
  列の追加だけを migration の範囲として書いており、`WorkUnitRow`（Rust 型）・`store.rs` の
  読み書き・`replay::rebuild_work_units_and_runs` での復元は D1.2/D1.4/D1.5/D1.7 の実装
（(c)〜(h)）で使われる。migration 0027 の時点ではこれらの列を書く経路が daemon にまだ無い
  （`WorkUnitCommitted`/`PhaseIntegrated`/`acquire_work_unit_lease` はいずれも (c) 以降で実装）
  ため、`WorkUnitRow` に対応するフィールドを足すのは (c) 以降の区切りに送る、という意図的な
  順序（CLAUDE.md「巨大 1 セッションにしない」の区切りに合わせた）。(b) の受け入れ条件
  「migration 0027 と旧い DB からの移行テスト」はこの範囲で満たしている。
## Phase F3（quota）実装時の逸脱・明確化（2026-09-26）

D4・§6 F3 の quota 側（(g)〜(k)）を実装しながら見つかった、記述と実装の食い違い・簡略化・明確化。
branch `worktree-agent-aecde37d6476fb05a`、commit は `docs/PROGRESS.md` の Phase F3（quota）節を参照。
**途中確認（(a)〜(f)）は本 Phase の対象外**（別の担当。`crates/task-core/src/notify.rs` や
`Trigger::PhaseGate`/`PhaseResume` は今回触っていない）。

1. **`Event::QuotaEstimated` の `windows` に窓ごとの `method` を持たせた**: D4.3 の JSON 例は
   `windows: [{window, before, after, resets_at, used_pct}]`（窓ごとの method 無し）+ 事象全体の
   `method` という形だったが、5 時間枠と 7 日枠で「枠がリセットされたか」等の判定が食い違いうる
   （例: 7 日枠だけ `resets_at` を跨ぐ）ため、`QuotaWindowUse` に窓ごとの `method` も残した。
   事象の代表 `method`（`windows` を 1 つに畳み込んだ値。`task_core::quota::representative_method`、
   優先順位 measured > apportioned > estimated > free > unknown）は ADR どおり別に持つ。
2. **`before_is_valid` の `other_consumption_since` の実際の決め方**: ADR D4.1 は「観測の後に
   そのアカウントの他の消費が無ければ使う」とだけ書いていたが、`other_consumption_since` を
   決定的に判定する材料（過去の消費の履歴）を新しく保持するコストを避けるため、実装は
   `crates/task-dispatch/src/accounts.rs::QuotaActivity`（run の重なりを追跡する状態機械）で
   代替した: グループの `before` はグループが「空 → 非空」になった瞬間（= 最初の run の開始）に
   1 回だけ記録し、`before_is_valid` の純粋関数自体には常に `other_consumption_since = false`
   （celeris が追跡している他の run による消費は、重なりそのもの＝`ever_multi` で apportioned に
   倒すため別軸）を渡す。celeris の外（人が同じ Max/ChatGPT アカウントを直接使う）での消費は
   ADR 自身が「区別する手段が無い」（U-F3）と認めている既知の限界のまま。
3. **quota の bookkeeping（`QuotaActivity`/`QuotaCalibrationBook`）はプロセス内メモリのみ**:
   D4.2 は「同じ source の直近 14 日の measured run（最大 20 件）」と書いているが、events を
   横断して探す store 側の問い合わせは新設せず、dispatcher プロセスの寿命の間だけ保つ
   リングバッファ（件数の上限 20 だけを守る。日数の上限は無い）にした。再起動すれば較正も
   run の重なりの追跡もやり直しになり、しばらく `estimated`/`unknown` に倒れる（値を捏造しない、
   という規律の範囲内の劣化）。
4. **quota の対象は worker/WU の run だけ**: planner run・reviewer run は本 Phase では
   `Event::QuotaEstimated` を出さない（`Dispatcher::quota_begin` は `is_planner_dispatch` を除外し、
   reviewer 用の `spawn_review`/`on_review_finished` は変更していない）。ADR §6 F3 の「触るファイル」
   一覧が `dispatcher.rs` について「run の開始・終了で usage / アカウントを記録する部分だけ」と
   範囲を絞っていたことと、reviewer の完了経路が Phase F1 の逸脱節で扱った深さの調査を要すること
   （`finish_reviewer_run_index` の `usage` 欠落バグ等）を踏まえ、今回は最も run 数の多い経路
   （worker/WU）に絞った。次の一手として PROGRESS の「未解決事項」に残す。
5. **アカウントプールを使わない run は一律 `free`**: D4.2 手順 5 は「Qwen などローカル/従量でない
   供給元」を free としているが、実装は `account_adapter.is_none()`（= claude-oauth/codex-oauth の
   プールを使わない）を free の判定に使った。この codebase では account pool を持つ供給元が
   claude-oauth/codex-oauth の 2 つだけなので、両者は現状一致する（`source` は
   `provider.to_string()`）。将来アカウントプールを持たない有料の供給元を足す場合は、この判定を
   見直す必要がある。
6. **apportioned のグループ境界は「同じアカウントの busy period」**: D4.2 は「重なった run の集合」
   とだけ書いていたが、実装は「そのアカウントの使用中 run が 0 → 1 になってから 1 → 0 に戻るまで」
   を 1 グループとした（`QuotaActivity`。孤立した重なりのペアごとにグループを分けるのではなく、
   連鎖的に重なっていれば 1 つの busy period として扱う）。グループが閉じた時点で、按分した
   `Event::QuotaEstimated` を全メンバー（他の Task の run も含む）へ `store.append_event` で
   直接書く（「最後の Event が有効」を利用して、先に出した暫定の `unknown` を上書きする）。
7. **`ExecutionMetricsTaskRow` に `has_quota_events` を追加した**（`crates/task-core/src/store.rs`。
   ADR §6 F3 の「触るファイル」一覧に `store.rs` は無い）: `GET /metrics/execution` の索引ベースの
   集計（`crate::stats::execution_metrics_summary`）は、budget/transition の events が無ければ
   タスクごとの events を読まない（性能のための既存の最適化、ADR-0072 E6）。quota/cost_usd_complete
   は `summarize_execution_metrics` でしか求まらないため、既存の `has_execution_events`/
   `has_budget_events`/`has_transition_metrics` と同じ形で `has_quota_events`
   （`quota_estimated` イベントの有無）を足し、`needs_events` に足した。D4.3 の
   「`QuotaEstimated` を持つタスクだけ events に落ちる（既存の `needs_events` と同じ形）」という
   記述を素直に実装した結果であり、逸脱というより明確化（「触るファイル」一覧の抜け）。
   **性能への影響**: 本 Phase は worker/WU run のたびに `QuotaEstimated` を出すため、run のある
   タスクはほぼ確実に `has_quota_events = true` になり、`needs_events` の「索引だけで足りる」
   最適化の効果は縮む。ADR-0072 E6 の「2,000 タスク × 20 events」の合成計測はこの変化を
   織り込んでいない。実データでの再計測は行っていない（次の一手として残す）。

### F3（quota）の受け入れ条件との対応

- (g) `crates/task-core/src/quota.rs::decide_window`（`measured_used_pct` → `apportioned_used_pct` →
  `estimated_used_pct` → unknown の順、`free_window` は呼び出し側が先に判定）。21 件の表のテスト。
- (h) `crates/task-core/src/quota.rs::before_is_valid` + `crates/task-dispatch/src/accounts.rs::QuotaActivity`
  （観測の有効性と「重なり」の判定を分離。上記逸脱 2）。
- (i) `ExecutionMetrics.quota`/`quota_unknown_runs`/`cost_usd_complete`
  （`crates/task-core/src/execution_metrics.rs`）、`WorkUnitView.quota`
  （`crates/task-api/src/types.rs::ExecutionPlanView::with_quota`）、`GET /metrics/execution` の
  グループごとの `quota`/`cost_usd_complete` と最上位の `accounts_now`
  （`crates/task-api/src/{stats.rs,execution.rs}`）。
- (j) `gui/app/lib/task-execution.ts::{quotaSummaryLines, costReferenceLabel}`、
  `gui/app/components/ExecutionSection.tsx`（quota が主、定価は「参考」、unknown は「不明」）。
- (k) `dispatcher::tests::quota_bookkeeping_does_not_change_account_or_lane_selection`
  （quota の状態を変えても `WorkerStarted.account` と `routing_audit` の lane が変わらないことを確認）。

## Phase F2b 実装時の逸脱・明確化（2026-09-26）

F2 の (c)〜(l)（鍵 (task, WU)・WU の worktree・統合 WU・伝播・再起動・Cancel・公平性・並列 1・GUI）を実装しながら
見つかった、D1・§4・§5 の記述とコードの食い違い・簡略化・明確化。branch `worktree-agent-ac4722421a9ef87da`
（commit は `docs/PROGRESS.md` の「Phase F2b」節）。

**鍵と lease（D1.5）**
1. `run_id → RunKey` の索引は別の map を持たず、`running` の値を線形に探す（`take_running_by_run_id`）。
   並列度の上限（全体の `max_concurrency`）が小さいので、索引の同期ずれを持ち込むよりこちらを選んだ。
2. `acquire_work_unit_lease` は ADR の `(task_id, wu_id, run_id, ttl)` に `branch` / `base_commit`（`None` なら
   変えない）を足した。WU の worktree を切った事実を lease と同じトランザクションで行に書くため。
3. WU の run の heartbeat は `StoreSink` を変えずに、`renew_lease` を一般化して扱う（Task の lease の保持者と
   一致しなければ、その run が WU の lease を持っているかを見て、WU の lease と Task の lease〈短くしない〉を延ばす）。
   統合の間は `extend_task_lease`（新設）で延ばす。WU の checks の間も WU の lease を延ばす（照合で戻さないため）。
4. v2 の計画は、並列 1 に倒した Task でも工程の lease（`phase:<plan_id>:<phase>:<ulid>`）と WU の lease で走る
   （v1 と atomic だけが従来の「Task の lease = run」）。経路を 1 つにするため。

**Task の遷移（D1.6）**
5. 兄弟が走っている間に終わった WU の run は、`WorkerFinished` / `CheckpointSaved` / `WorkUnitCommitted` /
   `QuotaEstimated` を `append_event` で 1 件ずつ残し、Task は遷移させない（遷移のトランザクションが無いため）。
6. in-flight が 0 になったときの優先順（ADR の表は同時に起きた場合を決めていなかった）: **question → 失敗
   （failed を先に、次に limit / plan_issue / dependency_failed）→ 起こせる WU → 統合**。人の入力を replan で
   捨てないため question を先にする。先に止まっていた兄弟の WU の分は、その WU の行（状態・blocked_reason）と
   最後の `WorkerFinished.outcome` から trigger を作り直す（`deferred_work_unit_trigger`。replan の上限もその時点で見る）。
   純粋関数 `execution_scheduler::settle_phase` にまとめた。
7. `Continue{advance}` の代わりに、この run 自身の trigger が `Continue{…}` / `Requeue` / `InfraRequeue` /
   `WorkerError` なら、それを使う（WU の retry・continuation・供給側失敗の数え方を変えないため）。

**WU の worktree（D1.2）**
8. WU の worktree は **dispatch の時点で daemon が同期に切る**（tick の中で `git worktree add`。既存の
   checkpoint の git 読み取りと同じ扱い）。基点は、ブランチが既にあれば使い回し、無ければ同じ工程の依存先の WU
   ブランチの HEAD（積み上げ。依存先は done）か Task ブランチの HEAD。Task の worktree（基点）も先に用意する。
9. `runs/` は Task のものを共有し、成果物だけを `<task_dir>/wu/<key>/artifacts` に分ける
   （`RunExtras.artifacts_dir_override`）。`[commands] setup` は WU の worktree ごとに 1 回（`wu/<key>/runs/setup.log`）。
10. 統合の repair WU（`kind = repair`）は WU の worktree を持たず Task の worktree で走り、done のときの commit も
    Task の worktree で行う（`WorkUnitCommitted.branch` は Task のブランチ）。並列 1 に倒した Task では daemon は
    commit しない（Task の worktree を共有し、v1 と同じ）。
11. 並列 1 に倒した理由は `work_units` の列ではなく新しい Event **`WorkUnitsSerialized{plan_id, reason}`**
    （計画ごとに 1 回）に残す（migration 0027 に理由の列が無いため）。API（`ExecutionPlanView.serialized_reason`・
    `ExecutionPlanOverview.serialized_reason`）と GUI に出す。
12. 並列数の上限は `[execution] max_parallel_work_units`（既定 3、1..=6）だけを実装した。
    **Task（`NewTaskSpec.execution`）・CoS・profile の `budget.max_parallel_work_units` で狭める経路は未実装**
    （それらの型に欄がまだ無い。F4/F5 の申し送り）。

**統合 WU（D1.4）**
13. `integrate-<phase>` は計画の spec（`ExecutionPlanned.plan`）に入れず、採用時と replay の両方で同じ純粋関数
    `task_core::materialize_work_units` が工程の末尾に足す。v2 の計画では `integrate-` で始まる key を
    `PlanValidationError::ReservedKey` で拒否する。工程の障壁は `newly_ready` に入れた（前の工程の有効な行
    〈統合 WU を含む〉がすべて done になるまで上げない）。統合 WU は `ready` にも runnable にもならない。
14. `PhaseIntegrated.checks[]` は `{cmd, pass, summary}`（ADR は `{cmd, exit, summary}`）。
    `review::run_work_unit_checks` は exit code を返さず `(pass, reason)` を返すため。`merged[]` には
    冪等なやり直しで飛ばしたことを示す `skipped` を足した。
15. 衝突の repair の class は **`merge_conflict`**（`RepairClass::MergeConflict`、予算は merge_base と同じ 30/1800）、
    origin は `integration`。依頼文は class を `integration` と書いていたが、ADR D1.4 3. と §4 の表
    （`merge_conflict`）に合わせ、`integration` は origin の値にした。repair WU には決定的な検査
    `git merge-base --is-ancestor <WU ブランチ> HEAD` を付ける。
16. 統合後の検査の repair WU の key は `repair-<phase>-<n>`（ADR は名前を決めていなかった）。`max_repairs` と
    同じ class の上限は最終レビューの repair と同じ数え方（title の `repair (<class>)`）。
17. 統合を諦めるとき（merge の repair の上限・分類に当たらない検査の失敗・git の失敗）は、統合 WU を `failed`
    にして `Continue{replan}`（`settle_phase` が失敗として replan に回す。replan は統合 WU を pending に戻す）。
    replan の上限なら統合 WU を `blocked(question)` にして `WorkerQuestion`（人の回答で再開できる）。
18. 並列 1 に倒した Task の統合は no-op（`PhaseIntegrated{merged: [], head: ""}`、検査もしない）。

**再起動の照合（D1.7）**
19. 「WU の lease が切れていて、このインスタンスの run でもない」WU だけを戻す（ADR の「`lease_run_id` の run が
    `running` に無い」だけでは、引き継ぎ〈ADR-0040〉の最中に別インスタンスの run を奪うため）。
    「統合が running で spawn が無い」は Task の lease の失効（全部が死んだ）を待ち、既存の
    `reclaim_expired_leases` → `InfraRequeue` の中で `reconcile_integration` が pending に戻す。
    「Task が Running で何も走っていない」は、このインスタンスが何も持っていないときだけ `Continue{advance}`。
20. 統合をやり直すとき（Ready の Task で工程の WU がすべて done）は、`InfraRequeue` のバックオフを待たずに
    工程の lease を取って始める（LLM run ではなく、失敗していたのは統合ではないため）。

**Cancel・公平性**
21. Cancel は、この tick で run（または統合）を止めた Task について、未完了の WU を `cancelled` にし、WU の
    worktree とブランチを消す（ADR-0043 D2 の中止の規則）。**何も走っていない（Ready の）Task の Cancel では
    WU の行はそのまま**（従来どおり。Task が終端なので scheduler は触らない）。
22. 2 本目以降（`running_tasks_with_runnable_work_units`）は、**このインスタンスが既に run を持っている Task
    だけ**を対象にする（工程の lease の持ち主。引き継ぎ中の別インスタンスの Task に手を出さない）。

**replan（D1.6）**
23. daemon が足した WU（統合 WU・統合の repair WU。計画の spec に無い）は done の不変条件の対象から外し、行はそのまま
    持ち越す。v2 の replan は、統合済み（done）の工程の統合 WU を持ち越し、未統合の工程の統合 WU を新しい版の
    工程の WU に依存し直して pending に戻し、工程の障壁つきで ready を決め直す（`seq` も materialize の順に振り直す）。

**監査・API・GUI（§5）**
24. replay（`rebuild_work_units_and_runs`）は統合 WU を足し、`WorkUnitCommitted` から `branch`/`base_commit`/
    `head_commit`、`PhaseIntegrated` から `integrated_commit` を復元する。突き合わせ（`diff_execution`）は
    `phase`・`head_commit`・`integrated_commit` を比べる（`branch`/`base_commit` は WU の worktree を切った時点で
    行に入り、events には commit のときに初めて出るので比べない。lease は揮発）。統合の repair WU の行は
    （最終レビューの repair WU と同じく）spec が events に無いので作り直せない（既知の限界、未解決に記録）。
25. API: `WorkUnitView` と `ExecutionWorkUnitView` に `phase`/`branch`/`head_commit`/`integrated_commit`/
    `running_run_id`（lease の保持者。running のときだけ）、`ExecutionPlanOverview` に `phases`/`serialized_reason`、
    `ExecutionPlanView` に `serialized_reason`。すべて追加のみ。
26. planner の v2 の書き方は `ExecutionPlannerContext.parallel`（`[execution] parallel = true` のときだけ `true`）の
    ときだけプロンプトに足す（v1 のプロンプトは不変）。worker への「WU のブランチに commit してよい・他の WU の
    ファイルに触らない」は `preamble::work_unit_branch_section`（`WorkUnitPromptContext.branch` があるときだけ）。

## Phase F5-1 dogfood: codex cache usage（2026-09-26）

E6 の fixture `crates/task-worker/tests/fixtures/codex-stream.jsonl` は従来 `turn.completed.usage` に `input_tokens` / `output_tokens` しか含まず、cache の欄は無かった。Codex CLI 0.157.0 の `codex exec --help` は `--json` stream の各 usage field を列挙しないが、[Codex の `exec_events.rs`](https://github.com/openai/codex/blob/main/codex-rs/exec/src/exec_events.rs) は `turn.completed.usage.cached_input_tokens` と `cache_write_input_tokens` を公開する。したがって fixture に両欄を追加し、codex アダプタが `Usage.cache_read_tokens` / `cache_creation_tokens` に写す試験を追加した。`WorkerFinished.usage` は既存の終端経路でその `Usage` を保存し、`ExecutionMetrics.total_cache_read_tokens` は観測できた run の cache read を合計する。欄が無い旧 stream は `None` のままとし、`input_tokens_uncached_estimate` は追加しない。

## Phase F3（途中確認）実装時の逸脱・明確化（2026-09-26〜27）

1. **shadow でも人の明示 compound を採用**（区切り 0。ADR-0072 の同名節に対応）: `[execution] gate = "shadow"` で
   `ExecutionGateDecision.source = Human` の compound だけは planner run に進む。
2. **D2.2「次の工程は pending のまま」の明確化**: `finish_phase_integration` は従来どおり工程の障壁が外れた次の工程の
   WU を `ready` にしてから、同じ関数の最後で `Continue{advance}` の代わりに `PhaseGate` を適用する。Task が
   `blocked` の間は scheduler も `dispatch_one` も WU を拾わないので、次の工程の WU は実質止まっている
   （`pause_after_design_blocks_with_awaiting_human` で run 0 を確認）。`continue` はそのまま `Ready → Running` で
   続きを拾い、`replan` は既存の replan の射影（ready を一度 pending に戻して障壁つきで決め直す）で整合する。
   pending に留めて `continue` で ready にし直す経路を別に作るより、既存の `Continue{advance}` と同じ WU の状態に
   揃える方が replay・照合の規則を増やさずに済むため。
3. **途中報告の `ArtifactProduced.run_id`**: daemon が決定的に書く成果物で、ワーカー run に属さないため
   `daemon:phase-gate:<phase>` という合成の値にする。`<n>` は解決済みの停止点の中での 1 始まりの順番。
4. **`PhaseReport` の形**: 各欄は人が読める 1 行（または 1 段落）の文字列の配列にした（型を増やさず、16 KiB の
   決定的な切り詰め〈落とす順: diff_stat → integration → phases_done → work_units → next_phase_work_units →
   artifact_paths〉と Markdown の描画を単純にするため）。壁時計は WU 行の `created_at`〜`updated_at` から求める。
   `Trigger` は `PhaseGate { phase: String }` を持つため `Copy` を外した（呼び出し側 3 箇所に `.clone()`）。
5. **`continue` / `replan` の `note` の運び方**（区切り 3）: 新しい event は足さず、既存の `Event::Answered{question:
   "途中確認: 工程『<phase>』の後", answer: note}` を `PhaseResume` と同じトランザクションで残す（`answers` の節として
   次のすべての run のプロンプトに出る。D2.4「`answers` の節と同じ形」）。replan の planner run の起こした理由は、
   直前の遷移が `phase_replan` のとき `人の指示: <note>`（`replan_trigger_reason`）。
6. **replan の起こし方**: `wu_dispatch_gate` の先頭で、直前の遷移が `phase_replan` なら `replan_gate`（`max_replans`
   に数える）を返す。**上限を使い切っていれば**人の指示は `answers` に残したまま次の工程へ進める（`tracing::warn`）。
   Blocked に戻す専用の遷移を増やさないための割り切りで、未解決に記録する。
7. **`withdraw` の reason**: D2.4 は `Transitioned.reason = "withdrawn"` と書くが、既存の `Trigger::Cancel`
   （reason `cancel`）をそのまま使う（取り消しの伝播・後片付け・replay の規則を増やさない）。
8. **409 / 422 の順**: awaiting_human でなければ（`replan` で `note` が空でも）先に 409。awaiting_human で `replan` の
   `note` が空なら 422（`errors[0].field = "note"`）。`Trigger::Answer`（`POST /tasks/{id}/answer` と
   `approvals` の決定経由）は awaiting_human の Task に 409。
9. **受信箱・操作の表示**: `AttentionItem::PhaseCheckpoint.phases_done` は止まった工程を含む数、`report_idx` は
   `ArtifactProduced`（run_id `daemon:phase-gate:<phase>`）の出現順の添字。`TaskRef.actions` は awaiting_human の間
   `answer` を外し、新しい `Action::PhaseGate`（`phase_gate`）を出す。`ExecutionView`/`TaskExecutionView` に
   `phase_checkpoint`（途中報告と `report_idx`）、`ExecutionPhase::AwaitingHuman` を足した（すべて追加のみ）。
10. **通知**: `scan_phase_checkpoint` は `scan_question_blocked` と同じく状態で判定する（`started_at` の下限を使わない）。
    本文は「『<Task>』が工程『<phase_title>』まで進みました。続ける / replan / 取り下げ」と改行つきのリンク。
    `key` = `task_id:<awaiting_human の遷移の seq>`。
11. **`celerisctl execution phase-gate <task> continue|replan|withdraw [--note]`** を足した（API と同じ
    `task_ops::phase_gate::phase_gate`）。

## Phase F4a 実装時の逸脱・明確化（2026-09-27）

- **D3.3 の 1 トランザクション**: 新しい `TaskStore::project_plan_decide_apply` が、全途中目標の状態・全 Task の
  遷移（`Accept` / `Cancel`）・`ProjectPlanDecided`（提案元の plan タスクの events）を 1 つの `IMMEDIATE` トランザクションで書く。
  `Cancel` は後続へ `DependencyFailed` でカスケードする（ADR-0010 D2）ので、既に `draft` でない Task は飛ばす
  （reject で依存先の Task は兄弟の `Cancel` のカスケードで先に `cancelled` になる。遷移理由が `dependency_failed` になるだけで状態は同じ）。
- **reject の秘書への対話**は、トランザクションの commit 後に `conversation::start`（ADR-0038 の `ng` と同じ経路）で送る。
  秘書が居ない構成は書き込み前に 422 で弾くので「決定だけ残って対話が無い」状態は生じない（対話の作成自体の失敗は残りうる）。
- **個別の Accept の禁止**: `task_ops::gate::{accept, approve_as}` が、`is_milestone_task` かつ途中目標が `proposed` の draft を
  `OpsError::Validation`（422）で拒む。途中目標が `approved` なら従来どおり。
- **CLI**: `celerisctl projects plan approve <project> [version]` / `celerisctl projects plan reject <project> [version] --note …`
  （`projects` に `project` の別名。版の既定は 1）。DB に直接書く既存の celerisctl の書き込み操作と同じ流儀で、
  `CONVERSATION_READONLY_CELERISCTL` には入れない（CoS の対話 run からは押せない HUMAN GATE のまま）。
- **API の状態コード**: 成功は 202（`ProjectPlanDecided{decision, plan_task_id, milestones, tasks}`）、reject で note 空は 422、
  無い版は 404、決定済みの版は 409、トークン無しは 401。

## Phase F4b 実装時の逸脱・明確化（2026-09-27）

1. **Go の判定の対象（D3.2 / D3.8）**: 「依存先のマイルストーンが done でも reached まで待つ」は、依存先の途中目標が**案件計画から
   作られたもの**（新しい列 `milestones.plan_key` が `Some`）のときだけ。`task_ops::add` が自動で作る途中目標・手で作った途中目標
   （`plan_key` が NULL）への依存は旧い意味（done で開く）のまま。同じ途中目標の中の依存も待たない。判定は ADR-0044 D6 と同じ
   `SqliteStore::ready_tasks` の中（`milestones_awaiting_go_locked`）。
2. **migration 0028（`SCHEMA_VERSION` 27 → 28）**: `projects.auto_advance INTEGER NOT NULL DEFAULT 0`、`milestones.plan_key TEXT`。
   `auto_advance` は `PATCH /projects/{id}` で書く。
3. **`ok` / `ng` の新しい意味（D3.6）**: `plan_key` のある途中目標だけ。`ok` = `reached` のみ（次の承認・分解 run なし）、`ng` =
   `redesigned` + `start_replan`（理由を goal に入れた replan の計画 run）、`discuss` は旧いまま。案件計画の途中目標のレビューの返事の
   `milestone_proposal` は記録しない。`latest_proposal` / `record_proposal` は `plan_key` のある途中目標を対象にしない。
4. **差分の提案の形（D3.4）**: `Event::ProjectPlanProposed` に `delta: Option<ProjectPlanDelta>` を足し、差分でも `plan` / `milestones`
   は**当てた後の計画全体**を入れる（現行の版 = 最新の承認済みの版の `plan` をそのまま読めるように）。`propose_delta` は `add` の分だけ
   `proposed` の途中目標と draft の Task を作り、modify / remove / cancel は承認まで何もしない。承認時に**今の状態で検証し直す**
   （提案の後に対象が dispatch されていれば `ProjectPlanStale` 409 で何も書かない）。`remove` / `cancel` の途中目標は `cancelled`。
   却下は `add` の分だけを片付ける。適用は新しい `TaskStore::project_plan_apply`（1 トランザクション）。
5. **replan の入口**: 新しい `mode` は足さず、承認済みの計画がある案件への `POST /plan {mode: "milestones"}` を replan にする（GUI の
   「計画を見直す」も同じ）。replan の run は `MILESTONES_REPLAN_LABEL` で見分け、差分を同じ `project-plan.json` に書く。
   動いている（まだ提案を出していない）案件計画 run か未決の提案がある案件への依頼は `ProjectPlanInFlight` 409。
   D3.4 の起点 (c)（マイルストーン Task の失敗で自動的に replan）は入れていない（F5 で要否を判断）。
6. **children（D3.7）**: `ExecutionChildSpec` に `repos` は入れない（子は既存の委譲と同じく 親 > 案件の primary を継ぐ）。子 Task の
   `child:<key>` との対応は子の `labels` の `child-<key>`（`Event::Created` に残る）で引く。部またぎの判定は、担当になるはずのノード
   （`matching::decide` の決定的な結果）の部と親の担当の部の比較。未認可なら計画を採用せず `WorkerQuestion` + `approvals`（認可後に
   planner をもう一度走らせ、同じ子が認可済みとして通る）。replan で新しい子を足すことはしない（既存の key だけ許す）。
   `children` は v2 のみ（v1 は従来どおり空）。
7. **GUI の DAG（D3.5）**: 辺は線ではなく節点の「← 依存先」で示し、層（依存の最長経路）ごとにデスクトップで横に並べる。モバイル幅は
   同じ DOM の縦の一覧（トポロジカル順）。案件計画の途中目標は DAG 側で判定し、下の「途中目標」の一覧には `plan_key` の無いものだけ。
   `GET /projects/{id}` に `project_plan`（`ProjectPlanDagView`。止まっている理由 `stop_reason` は celeris が決める）、受信箱の
   `DraftGroup` に `project_plan{project_id, version, supersedes}`（F4a の提案）。

## Phase F5-fix 実装時の逸脱・明確化（2026-09-28）

F5-1 dogfood（3 回目、タスク 01M3HS2E19BRC021ZXMDZANP5B）で見つかった 2 つの不具合の修正。

1. **replan の done の不変条件と daemon が足した WU（D1.4 / D5.3、F2b の逸脱節の実装漏れ）**: F2b は `task_ops::execution::replan`
   の中でだけ daemon が足した WU（`kind = integrate` の統合 WU、v2 で `phase` を持ち計画の spec に無い統合の repair WU）を done の
   不変条件から外していた。planner run の出力を検証する dispatcher 側（`validate` の手前）は done の WU をすべて渡していたので、
   差分（`execution-plan-delta/1`）を当てた計画（daemon の WU を含まない）に対して「done work unit integrate-<phase> must not change
   on replan」が必ず出た。判定を `task_core::{is_daemon_added_work_unit, replan_done_work_units}` に移し、両方が同じ関数を使う。
   daemon が足した WU は base から不変のまま持ち越す（`replan` の削除の段で superseded にしない。統合の repair WU は、その工程が
   新しい版から消えたときだけ superseded）。全体形式の replan でも planner は統合 WU を書かなくてよい（daemon が補う。書けば従来
   どおり予約語として拒否）。`DoneWorkUnitChanged` / `ReservedKind` / `ReservedKey` の文言に「daemon が足した WU は書かなくてよい」
   を足す（`DAEMON_ADDED_HINT`）。
2. **WU ごとの `CARGO_TARGET_DIR`（ADR-0066 D1 の明確化）**: 自分の worktree で走る v2 の WU（`prepare_work_unit_workspace` が
   worktree を切ったもの）の run は `CARGO_TARGET_DIR=<build_cache_dir>/cargo/<repo-key>/wu-<work_unit_id>`。`<key>` には WU の
   **行の id**（ULID）を使う（WU の key は Task の中でだけ一意で、同じリポジトリの別 Task が同じ key を持ちうるため）。replan で
   持ち越した WU は行の id が変わらないので、やり直しでも同じ target を使い回す。Task 単位の run（暗黙 WU・v1・並列 1 に倒した
   Task・Task の worktree を共有する統合の repair WU）は従来どおり `<repo-key>`。
3. **daemon の検査にも同じ target**: 以前は daemon が走らせる判定コマンド（`LocalWorkspace::exec`）は `CARGO_TARGET_DIR` を与えず
   daemon の環境を継いでいた。WU の checks は run と同じ値（自分の worktree があれば `wu-<id>`、無ければ `<repo-key>`）、統合 WU の
   検査と reviewer の checks は Task の worktree で走るので `<repo-key>` を与える（`LocalWorkspace::with_env`）。条件は run と同じ
   （共有ビルドキャッシュが有効、ローカルの git の作業場所。remote は対象外）。
4. **監査**: `RunRequest.cargo_target_dir`（`Option`、`request.json` に出る）に daemon が実際に与えた値を残す（`with_env` を持たない
   アダプタでは `None`）。worker-protocol の schema が 1 欄増える（追加のみ）。
5. **終端の WU の target の削除**: tick ごとに `<build_cache_dir>/cargo/*/wu-*` を見て、行が終端（done / cancelled / superseded）なら
   同じ親の中で `.deleting-wu-<id>` に rename（その tick のうちに元のパスから消える）してから別スレッドで `remove_dir_all` する
   （数 GB を tick の中で消さない。同時に 1 本）。途中で残った `.deleting-*` も次の掃除で消す。`failed` / `blocked` は replan で同じ
   行がやり直しうるので残す。行が見つからない target（別の DB、消えた Task）には触れない。

## Phase F5-fix2 実装時の逸脱・明確化（2026-09-28）

F5-1 dogfood 4 回目で、`gate` WU の run が result.json（done）を残して終わったのに完了が記録されず、2 時間後に
`infra_requeue: lease expired` で捨てられた（2 回）。原因は、run の後に daemon が走らせる WU の `checks`（D1.2・ADR-0072 D14/D6）が
`running` から外れた後に spawn され、`Dispatcher::in_flight()`（ADR-0040 D4 の drain の判定）に数えられていなかったこと。ライブ
切替で draining になった旧デーモンは、検査を spawn した直後に「手元が 0」と判断して exit し、検査の完了ごと失った。新しい active は
その run を持たず、検査前に延ばした lease（`review_timeout × (2n+1) + lease_grace`）が切れるまで何もしなかった。

1. **検査・統合も in-flight**: `in_flight()` は `running + reviewing + checking + integrating`。`checking`（run id → spawn の handle）は
   `spawn_work_unit_checks` が入れ、`Completion::WorkUnitChecks` を受けたとき・Task が Running でなくなったとき・drain の打ち切り
   （`abort_all_runs`）で外す。lease の照合（`reclaim_expired_leases`・D1.7 の `reconcile_parallel_tasks`）は `checking` の run を
   「生きている run」とみなし、lease が切れても回収せずに延ばす。
2. **lease が切れた run の result.json**（P-F5-3 の一部）: lease（または WU の lease）が切れた run で、このインスタンスが抱えて
   いないもののうち、`runs/<run_id>/result.json` に終端（done / question / yielded / budget_exhausted / 供給側の失敗でない error）が
   残っているものは、requeue せずに `on_worker_finished` と同じ経路でその内容から確定させる（checks があれば走らせ直す）。
   result.json が無ければ従来どおり `InfraRequeue`。
3. **確定の失敗は記録する**: `drain_completions` は `on_worker_finished` / `on_work_unit_checks_finished` のエラーで tick ごと抜けず、
   その run を `WorkerFinished{outcome: "infra_requeue: finalisation failed: …", end: harness_error(infra)}`・`runs` の
   `harness_error` として閉じる。Task の lease を持つ run は `InfraRequeue`（`max_infra_retries` を超えたら `infra failure ×N`）、
   工程の lease（v2）の WU の run は Task を遷移させずにその WU だけを戻し（reason `finalise_failed`）、同じ WU で上限を超えたら
   WU を failed にする（D12/D17 の replan / 失敗へ）。

## Phase F5-fix3 実装時の逸脱・明確化（2026-09-28）

F5-1 dogfood 4 回目で、replan の planner が WU の checks の上限（6）を知らずに 8 本書き、再試行も同じ計画を再提出して `blocked` に
なった。また lease 失効で requeue した run の `runs` 行が `running` のまま残った。

1. **計画の上限は 1 か所から**（§4・ADR-0072 D18 の明確化）: dispatcher の `ExecutionConfig.limits`（既定 `ExecutionLimits::default()`、
   config.toml の欄は作らない）を planner の出力の検証・採用・replan と planner のプロンプトが共有する。プロンプトは検証が拒否する上限を
   すべて（WU 数、phases、children、WU ごとの title / objective / done_when / checks、rationale、JSON の大きさ）と budget の丸めを、
   計画の形の説明の直後に出す。
2. **再試行には前の拒否理由を渡す**（ADR-0072 D14「1 回だけ再試行」の明確化）: 同じ計画の回（直近の `ExecutionPlanned` の後）で
   daemon が拒否した理由を `ExecutionPlannerContext.previous_attempt_errors` に入れ、プロンプトはそれをそのまま示して「その点だけ直す」
   よう求める。拒否した `artifacts/execution-plan.json` は `execution-plan.rejected.json` に移す（残すと次の試行が再提出する）。
3. **決定的な正規化はしない**（検討の結果、採らない）: 上限を超えた checks を `sh -c "a && b"` の 1 本に畳む等の自動修正は入れない。
   理由: (i) checks は 1 本ずつ `expect_exit` を持ち（0 以外もある）、`&&` で連結すると意味が変わる（非 0 を期待する check は連結できず、
   どの check が落ちたかの evidence・repair の分類の粒度も失う）。(ii) planner の出力を daemon が黙って書き換えると、計画は planner が
   書いたものではなくなり（D5.1「読めない features を黙って捨てない」と同じ原則）、人が見る計画と planner の意図がずれる。
   (iii) 上限ごとに別の正規化（title の切り詰め、done_when の併合、WU の分割…）が要り、どれも意味を持つ判断で LLM を使わずに決め
   られない。(iv) 本件の原因は「上限を知らされていない」「拒否理由が次の試行に届かない」「拒否したファイルが残る」の 3 つで、
   1.・2. で直接塞いだ。再試行 1 回の費用は正規化の誤りの費用より小さい。
4. **run の行は `WorkerFinished` と一緒に閉じる**（D5 の `runs` 索引の明確化。schema 変更なし）: ストアは `WorkerFinished` を書く
   同じトランザクションで、その run の `runs` 行がまだ `running` なら `end` から終端にする（無ければ `harness_error`。
   `rebuild_work_units_and_runs` と同じ規則）。既に閉じた行は変えない。誰も `WorkerFinished` を書かない経路（cancel 等で止めた run、
   止めた Reviewer run、drain の打ち切りの Reviewer run）は dispatcher が `WorkerFinished{outcome: "interrupted: …", end: cancelled}` を
   足す。drain の打ち切りの worker run は従来どおり DB を変えず、新しい active の lease 失効の経路で閉じる（ADR-0040 D4 のまま）。

## Phase F5-fix4 実装時の逸脱・明確化（2026-09-28）

F5-1 dogfood（タスク 01M3JXB3DHVBWKWKPW04DTG6SJ）の repair WU `sync-main` で、codex の `workspace-write` sandbox が worktree の
git 管理領域（`<登録元>/.git/worktrees/<name>/ORIG_HEAD`）を read-only にし、`git merge main` が 2 回続けて落ちた。

1. **sandbox 付きアダプタの書き込み許可に、その run のリポジトリの git 管理領域を含める**（D1.2 の WU worktree・ADR-0043 D2 の
   task worktree の明確化）: codex の fresh `exec` は `--add-dir <artifacts_dir>` に加えて、cwd・cwd の兄弟（親が `repos/` のとき）・
   `<workspace>/repos/*` のうち**作業ツリーの最上位**であるものについて `git rev-parse --absolute-git-dir` と `--git-common-dir` を
   `--add-dir` で渡す（重複なし）。決定的（`git` を起こすだけ）。`git` でない・起動できない・サブディレクトリなら何も足さない。
   `repos/` の兄弟がシンボリックリンク（`kind = dir` / `mode = shared`）なら足さない。
2. **広げない範囲**: read-only の CoS run（ADR-0054 D2）には足さない。sandbox mode の既定は変えない。ホームや登録元の作業ツリー
   そのものは足さない（足すのは `.git` 配下だけ。登録元の `.git` は共通の objects / refs / packed-refs のため避けられない）。
3. **resume は変えない**（ADR-0054 Phase 68b/68c のまま）: `exec resume` は `--add-dir` を受け付けないので、最初の fresh `exec` で
   与えた許可を継ぐ前提を維持する。claude-code（`--permission-mode`、OS の sandbox なし）・acp には同じ概念が無いので変えない。

## Phase F5-fix7 実装時の明確化（2026-09-28）

本番（task 01M3MFS5T52FXA63W4V10XGC4S、replan 後の plan v2 01M3MMTCWK98A11E6HAJ1YS0CN）で、planner が書いた kind `repair` の WU
`remerge`（main を Task ブランチに merge する）が Task の worktree で走って Task ブランチに commit し、同じ工程の `reship`
（depends_on: remerge）が `celeris-wu/<task>/remerge` を探して見つからず、20 分間 tick ごとに WARN を出すだけで Task は `ready` の
まま止まった（イベントなし）。

1. **WU ブランチを持たない WU がある**（D1.2 の明確化）: `WorkUnitRow.branch == None` は「Task の worktree で走った」の印で、
   kind `repair` の WU（統合の repair WU に限らず、planner が書いた repair WU も kind で決まる）・統合 WU・並列 1 に倒した Task の
   WU が当たる。これらの成果（`WorkUnitCommitted.branch` は Task ブランチ）は Task ブランチにある。**`celeris-wu/<task>/<key>` を
   後から作ることはしない**（`branch == None` の意味、`celeris-wu/*` の一覧 = WU の worktree を切った WU、という対応を崩さない。
   統合の merge 対象は `WorkUnitRow.branch` から決まるので、ref を足しても統合は変わらないが、ref と行の食い違いを増やすだけ）。
2. **依存先の基点**（D1.2「積み上げ」の明確化。`integration::dependency_base`、決定的、ref も行も書き換えない）: 同じ工程の依存先
   `dep` の上に WU を切るとき、(i) `celeris-wu/<task>/<dep>` があればその HEAD。(ii) 依存先が WU ブランチを持たなかった
   （`branch == None`）なら `head_commit` → `integrated_commit`（統合 WU）→ `base_commit` のうちこのリポジトリで解決できる最初のもの、
   どれも無ければ Task ブランチの HEAD（commit しなかった repair WU = 依存先の基点 = Task ブランチ）。(iii) WU ブランチを持っていたのに
   ref が消えている: `head_commit` → `base_commit`（commit の無い done は `head_commit == base_commit`）。どれも解決できなければ
   「時間では直らない失敗」。複数 repo では `head_commit` は最初の repo の値なので、他の repo では解決できずに (ii) の Task ブランチの
   HEAD に落ちる（Task の worktree で走った WU の成果はそこにある）。
3. **WU の準備の失敗で黙って止まらない**（D1.3 / ADR-0072 D18 の明確化）: WU の worktree を用意できなかったとき、
   - 時間では直らない失敗（2. で解決できない、Task ブランチが無い）は 1 回目で、一時的な失敗（git の錠・EBUSY・DB の一時的な失敗、
     worktree の作成の失敗など、それ以外すべて）は連続 5 回目（間に 2 s / 4 s / 8 s / 16 s の待ち。プロセス内メモリ）で、WU を
     `blocked(question)` にする（`WorkUnitTransitioned{reason: "prepare_failed"}`。replay は `prepare_failed → Question` と読む）。
     理由の本文は `worker_progress`（`prepare_failed: work unit <key>: <error>`）と質問に残す（`blocked_reason` 列は enum なので
     文字列は入れない。schema 変更なし）。
   - Task が Ready（1 本目の dispatch）なら `approvals` に 1 件作り、`QuestionRaised` と `Trigger::Unroutable`（`ready → blocked`）で
     人に聞く。ADR-0062 B1 の「担当が cluster の道具を持たない」と同じ出口（`WorkerQuestion` は `running → blocked` だけなので使えない）。
     `Transitioned.reason` は `unroutable` になるが、質問の本文と `worker_progress` が理由を示す。
   - 並列の 2 本目以降（Task は Running）は WU だけを blocked にし、兄弟の run が終わったときの `settle_phase` → `Question` が
     Task を blocked にする（D1.6 のまま。質問の本文は既定の「WorkUnit <key> が質問しています」）。
   - 人が直して回答すると、D18 の `answer` の経路（`resume_after_answer`）でこの WU が ready に戻り、もう一度用意を試す。
   「ready のまま理由を見せる」は採らない: ready の Task は GUI の inbox に出ず、人が気づかない（本件の 20 分がそれ）。

## ADR-0079 による置き換え（2026-09-28）

人の決定（2026-09-28）により、**§2「3 層に固定」と D3 全体（D3.1〜D3.8: 案件直下のマイルストーン Task、途中目標の Go、`auto_advance`、
`celeris.project-plan/1`・`POST /projects/{id}/plan {mode: milestones}`・`project-plan/{version}/decide`、案件の replan、案件ページの DAG）は廃止**する
（ADR-0079 D13。本番で採用された案件計画は 0 件）。案件は粗い方向と常設の文脈だけを持ち、依存は root task の木の中にだけある。**D3.7 の
`children`** は plan/3 の kind task の unit に置き換わり、/2 の互換としてだけ残る。§4 の「案件計画のマイルストーン数」の行と §6 R15 の
「大きすぎれば children」も同様。**D1（工程・統合 WU・鍵 (task, WU)）と D2（途中確認）は維持**し、再帰の各段で使う（統合 WU は子 task の
ブランチも merge する。段階の `review: human` は D2 の停止点と同じ）。本文は書き換えない。

## F5-fix9 実装時の明確化: 空の replan と完了済み計画の進行（2026-09-29）

本番（task 01M3MZKB3DFYJNBH015MJGQ0BT、/2、gate=on、`max_replans = 3`）で、最終レビューの不合格（02:26:45Z）の後の replan の planner が
「done の WU だけで上限（10）いっぱいなので WU は足せない。指摘はもう解消している」として空の差分（added=0, changed=0, removed=0）を出し、
plan v4 が採用された（有効な WU 10 がすべて done。行は元の版の `plan_id` のまま持ち越されるので v4 の `plan_id` の行は 0）。採用の時点で
版は 4 = replan 3 回で `max_replans` を使い切っていた。以後 Task は `ready` のまま 30 分以上、run・event・review が 1 つも起きなかった。

1. **仕事の残っていない計画の次の一手**（ADR-0072 D17 4. の明確化）: 有効な計画の WU がすべて `done`（統合 WU・repair WU を含む）、
   または有効な WU が 1 つも無い（すべて superseded / cancelled）`ready` の Task は、
   - その版の採用（`ExecutionPlanned{plan_id}`）の後に最終レビューの判定（`reviewing` を `review_pass` / `review_fail` /
     `review_repair` で出た遷移）がまだ無ければ、**次の tick で run を起こさずに最終レビューに出す**（新しい trigger
     `PlanComplete`: `ready → reviewing`、Execute kind のみ、attempts 不変、`reason = "plan_complete"`）。レビューの主題は完了した WU の
     要約の前に今の版の `rationale`（何も足さなかった理由）を置く。
   - 判定の後（不合格で `ready` に戻った）なら従来どおり replan（`replan_gate`）。
   v1 / v2 / v3 に共通（v1 の「有効な WU が無い = `Stuck`」も同じ扱い。黙って `Skip` しない）。人の replan の依頼・途中確認の replan・
   不正な試行の後の再試行はこれより先に見る（余地があれば planner）。
2. **空の差分は拒否しない**（採用して 1. で進める）: review_fail の後の空の差分は「審査の指摘に対処していない」とも読めるが、F5-fix3 の
   ような拒否の往復にはしない。理由: (a) 本件のように done の WU が `max_work_units` を埋めていると、planner は WU を 1 つも足せない
   （拒否すれば planner の試行を使い切って止まるだけ）。(b) planner が「指摘はもう解消している」と判断したなら、その判断の当否を
   決めるのは最終レビューであって daemon ではない（DESIGN 原則: 判定はレビュー）。(c) 採用して審査に出せば、不合格なら attempts を
   1 つ使い（`ReviewFail`）、`max_retries` を使い切れば `failed` になるので、空の replan の繰り返しは有限。
3. **木でない Task の生存確認**（ADR-0079 D10 の拡張）: 生存確認（30 秒ごと、`liveness_timeout_secs` = 600 秒）の対象を、木の節点に加えて
   **有効な計画を持つ `ready` の Task すべて**（木が無効でも）に広げる（計画を持たない atomic の Task は対象外）。規則は D10 と同じ
   （`task_core::tree::liveness`）で、次の 3 点を足す: (i) unit がすべて終わった節点は、未審査なら「走れる: completion」、審査の後で replan
   の余地があれば「走れる: replan」、無ければ「理由なし: replans_exhausted」（以前は常に「走れる: completion」で、本件を見逃す）。
   (ii) 人の replan の依頼・途中確認の replan は `max_replans` の余地があるときだけ「走れる: planner」。(iii) `pending` で `child:<key>`
   の依存（D3.7）を待つ unit は「名指しの待ち: children」。木でない Task の障害通知の key は `stall:<task_id>:<StallDetected の seq>`
   （木の節点は従来どおり `tree-stall:`）。
4. schema・migration の変更は無い（`PlanComplete` は `Transitioned.reason` の新しい値だけ。replay は `to` を読むので変わらない）。

## R7-11 実装時の明確化: planner / WU の予算をワーカーに渡す写しに載せる（2026-10-01）

本番（root task 01M3PAX6RVE7AX8Z6118KADME3、/3、task の予算 `{max_turns: 10, max_wall_secs: 600}`、`[execution.planner]` は既定 24 / 900）で、
review_fail の後の replan と、`plan_invalid` の決定に `replan` で答えた後の planner run（01M3VK4Q…、01M3VKM1…、01M3VKPD…、それ以前の 01M3T6XR…）が
`budget_exhausted(Turns): error_max_turns` で落ちた。`request.json` の `task.budget.max_turns` は 10、claude には `--max-turns 10` が渡っていた。
調べると、この木の **planner run はすべて**（最初の計画を含む）、**WU の run もすべて** `request.json` の予算が task の予算のままだった。

原因: `dispatch_ready_task` は D5.3 / ADR-0072 D14 の planner 予算（と D18 の WU 予算、ADR-0052 の知識整理のフォールバック予算）を
**手元の `task` の写し**に書くが、`spawn_worker` には `task_id` しか渡さず、`run_worker` が DB から task を読み直す。その写しに戻すのは
知識整理のフォールバック予算（`RunExtras.knowledge_fallback.budget`）だけだった。手元の予算が効いていたのは `RunLimits.wall_clock`
（`max_wall_secs`）だけで、`max_turns`（アダプタが `--max-turns` にする `RunRequest.task.budget`）には届いていなかった。
replan の経路（review_fail・人の decompose・`plan_invalid` の `replan` の回答・不正な計画の後の再試行・R2b の子の失敗の後の replan・
途中確認の replan）は、どれも `WuDispatchGate::RunPlanner` → `is_planner_dispatch` の同じ分岐を通っており、分岐の判定は正しかった。

決定:
1. `RunExtras` に `budget: Option<Budget>` を足し、`dispatch_ready_task` は spawn の直前に**この run の実効の予算**（planner なら
   `[execution.planner] max_turns / max_wall_secs`、WU なら D18 の値、知識整理のフォールバックなら ADR-0052 の値、それ以外は task の予算）
   を必ず入れる。`run_worker` は DB から読み直した写しの `budget` をこの値で置き換える（DB の task は変えない。ADR-0052 D2 と同じ
   「ワーカーに渡す写しだけ」）。知識整理のフォールバックの上書きはその後に従来どおり掛かる（同じ値）。
2. tier（`execution_tier` として既に渡している）と adapter（dispatcher が選んだ `Arc<dyn WorkerAdapter>` を渡している）は従来どおり効いて
   おり変えない。人の `tier:frontier` の上書き（D5.3）もそのまま。
3. 回帰テストは `RunRequest.task.budget` そのもの（＝ `--max-turns` の元）を確かめる: 最初の計画、review_fail の後の replan、
   `plan_invalid` の決定への `replan` の回答の後の planner、WU の run（D18 の既定と `WorkUnitSpec.budget`）。
4. schema・migration・設定の変更は無い。WU の run の `max_turns` も D18 の意図どおり（`max(task, 30)` か WU の明示）になる（従来は
   task の値のまま）。

## 付記: repair の objective に許可範囲と範囲外差分の check を渡す（2026-10-02）

### 発端

web の木（root 01M3QE4D330YESFT6FY8G50R12）で、web/ だけを変える task なのに段階の統合の check `cargo test --workspace` が
crates/ の flaky / 環境依存のテストで落ち、自動 repair（`test_small`）が crates/ のテストを直し、その差分が範囲外差分の check
（`git diff --name-only <base> -- ':!web'` が空であること等）に当たって段階が差し戻され、範囲外差分を戻すための葉を replan で足す、
という連鎖が 4 回起きた（Phase 4 v3 / v4 / v5、P6-03 v4）。

原因: `task_core::build_repair_objective`（`crates/task-core/src/execution.rs`）は失敗した検査の一覧・分類・`git diff --stat` と、
task の objective の**先頭 600 文字**だけを渡す。task / 段階の許可範囲（変更してよいパス）も、範囲外差分の check も repair に届かない。
repair は「失敗を直すことだけをせよ」とだけ言われ、失敗の原因が範囲の外にあっても範囲の外を直す。

### 決定

1. **`RepairScope` を任意引数で渡す**: `task_core::RepairScope { allowed_paths: Vec<String>, scope_checks: Vec<String> }`
   （許可パスの一覧と、範囲外差分の check の cmd の一覧）を `build_repair_objective` の任意引数（`Option<&RepairScope>`）に足す。
   範囲が与えられ、かつ空でなければ objective に次の 2 節を出す:
   - `## 変更してよい範囲` — 許可パスを 1 行 1 件で並べる。
   - `## 範囲外差分の検査` — 範囲外差分の check の cmd を 1 行 1 件で並べ、「直した後にこれも実行して exit を確かめよ」と書く。
2. **範囲の集め方**（dispatcher が決定的に集める。LLM は使わない）:
   - **段階統合の repair**（`phase_integration.rs` の `repair_scope_from_units`）: その段階（`unit.phase` が対象の phase と一致）の
     unit のうち、`kind` が `Repair` でも `Integrate` でもないものの `context.paths` の和を許可パスとし、それらの unit の `checks` のうち
     cmd に `git diff` を含むものを範囲外差分の check とする。
   - **final review の repair**（`review_verdict.rs`）: task の全 unit（`kind` によるフィルタなし。既存の repair unit・`Integrate` unit も含む）の
     `context.paths` の和を許可パスとし、それらの unit の `checks` のうち cmd に `git diff` を含むもの、**および** task の acceptance の
     command check のうち cmd に `git diff` を含むものを合わせて範囲外差分の check とする。
   - 許可パスも check も空でも `RepairScope`（`Some(&scope)`）は渡す。`build_repair_objective` 側が空の `RepairScope` では
     2 節を出さないので、objective は従来とバイト単位で同じになる（「`None` を渡す」ではない）。
   - 許可パス・check とも `BTreeSet` に集めて重複を除き、辞書順に並べる（unit の順・出現順ではない）。
3. **範囲外が原因の失敗の指示文**: 範囲を渡したときは次の趣旨を objective に書く —「失敗の原因が許可範囲の外にある
   （例: web/ だけの task での crates/ の flaky test・環境依存のテスト）なら、範囲外のファイルを変えるな。
   `result.json` に `{"yield":{"plan_issue":"<何が範囲外のどこで落ちたか>"}}` を書いて終えよ」。`plan_issue` は既存の
   `yield.plan_issue`（`WorkerYield.plan_issue`）をそのまま使い、replan / 人の判断に上げる経路（ADR-0072 D17）に乗る。
   範囲外の失敗を repair が黙って直して範囲外差分の check で差し戻される往復をなくすのが目的で、flaky test そのものの修正は
   別の task（範囲に crates/ を含むもの）で行う。
4. **配送（`crates/celeris/src/delivery.rs`）の repair は範囲を渡さない**（`None`）: 配送の repair は main との merge-base のずれ等を直すもので、
   task の許可範囲の概念が無い。従来どおり。

### 残したもの

- schema・migration・設定の変更は無い（`RepairScope` は objective の文字列を作るための引数だけで、保存しない）。
- `context.paths` を書いていない計画では範囲が空になり、従来どおり（決定 2）。範囲外差分の check を書いていない計画も同じ。
- repair が指示に従わず範囲外を変えた場合は、従来どおり範囲外差分の check（段階の統合の check / acceptance）が落として差し戻す。

## 付記: 途中確認の continue のメモを続く段の WU と子 task に届ける（2026-10-02）

### 発端

`POST /tasks/{id}/execution/phase-gate` の `continue` に付けた人のメモ（`note`）は `Event::Answered{question:"途中確認: 工程『<phase>』の後"}`
として残るだけで、続く段の leaf（WU）の前置きでは他の答えに紛れ、続く段の kind task の unit から作る子 task には届かなかった
（子は親の events を読まない）。BenchFS S5 では人が子の objective を PATCH して補い、docs 再構成 task では continue の代わりに
replan で返す回避をした。

### 決定

1. **届け方は ADR-0079 D7 の決定の回答と同じ**。leaf は `WorkUnitPromptContext.human_decisions`（前置きの「人の決定」節）、子 task は
   生成時の `objective` 末尾の `## 人の決定（ADR-0079 D7）` 節（`task_ops::tree::child_objective`）。新しい節・欄・保存先は作らない。
2. 行の形は D7 の回答行に揃える: `- 途中確認: 工程『<phase>』の後: 続ける — <note>`（`task_ops::phase_gate::continue_note_lines`）。
3. 届け先は「その段より後の段」の unit だけ。段の順は同じ計画（`plan_id`）の unit の `seq` の最小値で決める。メモを付けた段が
   今の計画に無い（replan で段が変わった）ときは届けない。メモの無い continue と replan のメモ（従来どおり planner の「人の指示」）は
   何も足さない。
4. 材料は親の events（`PhaseResume{Continue}` の `Transitioned` と同じトランザクションの `Answered`）と `work_units` だけ。
   LLM は使わない。tree が無効でも leaf には届ける（途中確認は ADR-0074 の機能で tree に依存しない）。

### 残したもの

- schema・migration・API の変更は無い。既に作られた子には届けない（continue は次の段の子が作られる前にしか返せない）。

## 付記: 統合開始と ready 戻しの競合・Ready の孤立統合の回収（2026-10-05）

本番 `33774b6a` で、最後の葉の Done 記録と統合開始の間に task が `Continue{advance}` で Ready へ戻り、
古い `PhaseSettle::Integrate` の判定から統合 WU だけが Running になる順序を観測した。
`abort_stale_runs` はその spawn を止めるが、従来の F5-fix6 は Running かつ有効な工程 lease がある task しか
見なかった。Ready は lease を失い、dispatch gate も Running の統合 WU を見て Skip するため、回復できなかった。

### 決定と実装

1. `TaskStore::try_start_work_unit_integration` は writer の `IMMEDIATE` transaction 内で、task が Running、
   統合 WU が読み取り時と同じ Pending / Ready（status と updated_at が一致）であることを確認する。
   一致したときだけ WU を Running にし、既存の `WorkUnitTransitioned{reason: integrate}` を残す。
   `Dispatcher::start_integration` は成功したときだけ統合を実行する。Ready 戻しが先なら Pending のまま次の dispatch に委ねる。
2. `Continue{advance}` は同じ writer transaction 内で Running の工程統合 WU を検査する。
   統合開始が先なら `InvalidTransition{trigger: integration_running}` とし、task の状態・lease・event を変更しない。
   手元の `integrating` だけを調べる場合と違い、WU の Running 記録から spawn 登録までの隙間も保護される。
   `Interrupt` / `Cancel` 等の人の操作はこのガードに含めない。
3. `reconcile_parallel_tasks` は Running に加えて Ready の task の工程統合 WU も調べる。
   回収は task lease の有無・期限の判定より前に行い、`phase` のある Running の統合 WU を Pending に戻す。
   reason は F5-fix6 と同じ `orphan_takeover`。再照合で重複 event を作らない。
4. 対象 task の手元の worker・検査・統合・レビュー・子待ちがある間は回収しない。
   既存の `lease_holders_gone` を使い、生きている他の active / draining instance がある場合、
   instance 表を読めない場合、孤児回収の設定が無い場合、自分が draining / standby の場合も回収しない。
   verify 等の task 対象フィルタを守る。Ready の追加走査は新規受付中かつ孤児回収が有効な場合に限る。

### 検証

`dispatcher/tests/integration_ready_race.rs` の一回フックで、最後の葉が Done、統合は Pending の隙間に
`reconcile_parallel_tasks` を呼び、Ready 戻しを決定的に先行させる。修正前は abort 後も統合 WU が Running で残り、
修正後は Pending を維持し通常 dispatch で Done まで進む。逆順、Ready / Running の孤立回収、冪等性、
生きた持ち主と対象範囲の保護、人の割り込み、古い WU・二重開始の拒否も試験する。CPU 負荷・実 LLM は使わない。
検査結果は [進捗](../progress/2026-10-05-integration-ready-race.md)、昇格後の確認手順は [統合の Ready 残留の回収を確かめる手順](../../docs/ops/integration-ready-recovery.md) に記録する。

## 付記: 範囲 check は WU の作業時だけ流す（`WorkUnitCheck.scope`、2026-10-05）

### 背景

2026-10-04〜05 の本番で同じ形の誤検出が 4 回あった（01M440S16A の受け入れ条件 3、01M44FP87W、01M4577C94 の
dispatch-context、01M44C029S の fix-r2）。いずれも WU の「範囲 check」（`git diff --name-only <基点>` が許可範囲の外の
path を出していないかを見る check）が、**段の統合後**（`start_integration` が D1.4 の 4 でその段の WU の checks を
Task の worktree で流し直す）や **final review の機械的再評価**（leaf を子 task に上げた `promote_to_task` が checks を
command の acceptance に写す）で再び流れ、他の WU・main の変更を拾って必ず落ちた。範囲 check は「その WU の変更が
担当範囲に収まるか」を見るもので、WU の作業ツリーで WU の base と比べるときにだけ意味がある。統合後に落ちた check は
repair → replan → 人の対処を招き、木の replan 上限（45）に達する一因になった。同じ check が `test -z "$(…)"` の形で
無言で非 0 になり、ログが空のまま failed になった例もある（01M4577C94）。

### 決定

1. **check に種類を持たせる**: `WorkUnitCheck` に `scope: bool`（既定 `false`。`false` は JSON に書かない）を足す。
   `scope: true` の check は「範囲 check」— WU 自身の変更が許可範囲に収まるかを見る検査で、**WU の作業時
   （`spawn_work_unit_checks`、WU の作業ツリー）だけで流す**。`Check::Command`（task の acceptance）には足さない
   （237 箇所の pattern に波及し、task の acceptance の範囲 check は最初から final review でしか流れないため。
   task の acceptance に範囲 check を書くこと自体をやめ、leaf の `scope: true` に置く — planner 指示と docs で揃える）。
2. **統合後・再評価では流さない**:
   - `start_integration`（D1.4 の 4）は `scope: true` の check を統合の検査の一覧に入れない。統合後の範囲は見ない
     （統合は first-parent の merge で、各 WU の commit は WU の作業時に検査済み）。
   - `promote_to_task`（ADR-0079 D4 (3)）は `scope: true` の check を子 task の acceptance に写さない。子 task 自身の
     leaf が範囲 check を持つ。残る check が無ければ従来どおり `done_when` → reviewer に倒す。
   - repair に渡す範囲（`repair_scope_from_units`・`review_repair_scope`、付記 2026-10-02）は `scope: true` の check を
     範囲外差分の check として集める（従来の `cmd` に `git diff` を含むという推定は互換のため残す）。
3. **基点を環境変数で渡す**: WU の checks（と WU の run）の環境に `CELERIS_WU_BASE`（WU の `base_commit`）と
   `CELERIS_WU_TARGET`（統合先 = Task のブランチ `celeris/<task_id>`）を足す。planner は計画時に base の sha を知らないので、
   既定の範囲 check はこれを使う形に揃える:
   `out=$({ git diff --name-only "${CELERIS_WU_BASE:-HEAD}"; git ls-files --others --exclude-standard; } | sort -u | grep -vE '^(<許可 path の正規表現>)'); [ -z "$out" ] || { echo "out of scope:"; echo "$out"; exit 1; }`
   （checks は WU の commit より前に走るので、commit 済みの差分だけでなく作業ツリーの差分と未追跡 file も見る。
   commit だけを見るなら `git log --format= --name-only "$CELERIS_WU_BASE..HEAD" --not "$CELERIS_WU_TARGET"`。）
4. **落ちるときは path を出す**: 範囲 check は範囲外の path を標準出力に出してから非 0 で終える（上の形）。
   `test -z "$(…)"` の無言の形は書かない。dispatcher 側は `scope: true` の check が非 0 で stdout・stderr とも空なら、
   不合格の判定文に「範囲 check が範囲外の path を出していない」旨の一文を足す（原因の特定を速くする。判定は変えない）。
5. **互換**: `scope` の無い既存の計画は従来どおり（全 check が統合でも流れる）。（2026-10-22 置き換え: `cmd` が
   `CELERIS_WU_` を含む check は `scope` が無くても統合の検査に入れない。[ADR](2026-10-22-wu-env-checks-skip-integration.md)）planner 指示（`PLANNER_CHECK_GUIDANCE`・
   /1 と /3 の形の説明）と docs に `scope: true` と上の既定の形を載せる。LLM は dispatcher・store に入れない。

### 検証

一時 repository で決定的に確かめる（CPU 焼き負荷・実 LLM なし）: 2 つの WU が別の範囲（`a/`・`b/`）を変え、それぞれ
`scope: true` の範囲 check を持つ。(a) 段の統合後の統合の検査に範囲 check が含まれず、task が done になる。
(b) WU の作業時に範囲外の file を書くと従来どおり `WorkUnitChecksFailed` になり、判定文に範囲外の path が載る。
`promote_to_task` が scope check を acceptance に写さないこと、schema（`docs/protocol/*.schema.json`・`docs/api/v1`）
の再生成も検査に含める。結果は [進捗](../progress/2026-10-05-scope-check-work-unit-only.md)。

### 付記の実装突き合わせ（2026-10-05）

- `WorkUnitCheck.scope` は `crates/task-core/src/execution_plan.rs`。環境変数名の定数 `WU_BASE_ENV` / `WU_TARGET_ENV` も同じ module。
  schema（`docs/protocol/execution-plan*.schema.json`・`docs/api/v1/*.schema.json`）と gui/web の生成型は再生成した。
- 統合の検査の一覧は `phase_integration::integration_checks_for_phase`（純粋関数）。repair の範囲は `is_repair_scope_check`
  （`scope || cmd に git diff`）。`promote_to_task` は `scope` の check を acceptance に写さない。
- `CELERIS_WU_TARGET` の値は Task の作業場所で最初の git の worktree のブランチ（`<worktree_branch_prefix><task_id>`、既定で
  `celeris/<task_id>`）。git の worktree が無ければ設定しない。`CELERIS_WU_BASE` は checks では `wu.base_commit`、run では WU の
  worktree を用意したときの base（無ければ `wu.base_commit`）。Task の worktree を共有する WU（repair・並列 1）は base が無いことが
  あり、そのときは設定しない — 既定の形は `"${CELERIS_WU_BASE:-HEAD}"` と書き、base が無ければ作業ツリーの未 commit の差分だけを見る。
- run の環境への受け渡しは `RunExtras.work_unit_env` → `RunAdapterPrep.work_unit_env`（followups の env の後、コンテナの前）。
  `with_env` を持たない adapter には渡らず debug ログだけ出す（`CARGO_TARGET_DIR` と同じ扱い）。
- D4 の一文（`SILENT_SCOPE_CHECK_HINT`）は判定文に `stdout_tail="" stderr_tail=""` がそのまま含まれるときだけ足す。timeout・exec 失敗には足さない。
- task の acceptance（`Check::Command`）は `scope` を持たないので、`review_repair_scope` の acceptance 側は従来の `git diff` 推定のまま。
- 試験: `crates/task-dispatch/src/dispatcher/tests/scope_checks.rs`（一時 repository・偽 adapter、(a)(b)(c) と純粋関数の試験）、
  `crates/task-core/src/tree/tests.rs`（`promote_to_task_drops_scope_checks_from_acceptance`）、`crates/task-worker/src/claude_code/tests.rs`（planner 指示の文言）。
  使い方は [`agent-docs/guides/work-unit-checks.md`](../guides/work-unit-checks.md)。

## 付記: Ready task に残った通常 WU の孤児回収（2026-10-06）

[ADR-0070 の同日付記](0070-task-failure-visibility-and-handoff-safe-runs.md) の run/WU の不変条件を
v1・v2 の通常 WU に適用する。10-05 の統合 WU 修復だけでは、コメント割り込みで工程 lease を失った
通常 WU は回復しなかった。

1. **中断時**: `dispatcher/leases.rs::close_aborted_run` は、run を Cancelled に閉じた後に
   `reconcile_work_unit_run` を呼ぶ。WorkerFinished が既にある場合も WU の回収は省略しない。
   `ownerless_runs` から閉じる場合の reason は `orphan_takeover`、その他の abort は `aborted`。
   lease 回収・shutdown の既存経路も同じ store の回復処理へ到達する。
   検査中のコメント/Cancel は `abort_stale_runs` が検査を止め、WU を回収する（完了済み run の結果は保持）。
2. **起動時・定期照合**: `reconcile_ownerless_runs` の後半で Running / Ready / Blocked task の
   Running WU を調べる。Task lease の存在や期限、phase の有無、pause の有無に依存しない。
   `last_run_id` と `lease_run_id` が指す run がどちらも終端または欠落し、手元に task の
   run・検査・統合・レビュー・子待ちが無く、他の生きた保持可能 daemon も無ければ回収する。
   run ID 自体が無い WU も同じ。reason は `restart_reconcile`。Running の run 索引が残る場合は
   既存の lease/ownerless run 回収で先に閉じる。run 索引だけの判断で検査中の WU を戻さない。
3. **戻し先**: その WU の run 履歴に checkpoint があれば NeedsContinuation、なければ Ready。
   lease を外し、`last_run_id` と履歴・カウンタは保持する。`WorkUnitTransitioned` と行更新は同じ
   transaction にする。統合 WU は既存の Pending 回収、kind=task の WU は子 task 状態の投影に任せる。
4. **競合と冪等性**: `TaskStore::recover_work_unit` は IMMEDIATE transaction 内で読み取り時の
   Running 状態・plan・kind・last/lease run ID・updated_at を照合し、終端 task を除く。
   一致しない場合は更新も event も書かない。回復先は SQL で必要な列だけ更新し、再照合は重複 event を作らない。
   run と WU の更新間のクラッシュは 2 の回収で修復する。Task の人待ち・pause は解除しない。
5. **実装範囲**: `store/execution/work_units.rs`、`dispatcher/leases.rs`、`phase_integration.rs`、
   `ownerless_runs.rs`。schema・migration・API 変更は無い。dispatcher / store に LLM は導入しない。

### 検証

`dispatcher/tests/orphan_work_units.rs` は一時 SQLite DB と偽 worker の開始通知で順序を固定する。
コメント→孤児回収（v1/v2）、run 終端後かつ WU 回収前の停止、run 索引/ID の消失と DB 再オープン、
pause→comment→回収→resume / comment→pause→resume→回収 / comment→pause→回収→resume、
checkpoint 継続、Cancel、新 run・replan に対する古い回収の拒否、他 daemon・対象外 task・kind=task・
手元の run・検査の保護、検査中の Interrupt/Cancel を検査する。差し替えた時計で定期回収の境界も確認する。
回収後は実際の dispatch で新 run の開始通知を待ち、WU が新しい run ID を
持つことを確認する。固定時間の sleep・CPU 焼き負荷・実 LLM は使わない。

検査結果は [進捗](../progress/2026-10-06-orphan-work-unit-recovery.md) に記録する。

## 付記: replay が daemon の足した repair の行を作る（`RepairScheduled.unit`、2026-12-12）

task 01M9KX271JWQ2J70GVM3FYBFHW。D6.2 の `RepairScheduled` に、daemon が計画の版の外で足した repair WU の行を運ぶ欄を足し、replay
（`task_ops::replay::rebuild_work_units_and_runs`）がその欄から行を作る。記録は
[進捗](../progress/2026-12-12-replay-daemon-repair-rows.md)。

### 発端

- replay は行を計画の版（`ExecutionPlanned`）と、版から導く統合 WU からしか作らない。daemon が版の外で足す repair WU の行は、spec
  （title・objective・budget・checks・phase）を運ぶ event が無く、replay は行を作らずにその行の `WorkUnitTransitioned` を飛ばしていた
  （`presence` の差。ADR-0079 R7-12「残したもの」と付記〈2026-12-12〉7. の既知の差）。repair の run の行も replay では `work_unit_id` が空だった。
- 版の外の行を書く writer は 3 つ（`work_units` の行を `WorkUnitRow::new` で作る経路は他に版の採用と replan だけ）:
  1. review の repair と ADR-0120 の統合の repair（`Dispatcher::apply_review_repair` → `SqliteStore::review_repair_apply`）。
  2. 配送の局所修復（celeris `delivery::make_repair` → `SqliteStore::delivery_repair_apply`）。
  3. 段の統合の repair（`Dispatcher::add_integration_repair` → `task_ops::execution::integration_repair::integration_repair_build`）。
  1・2 は計画を持つ task では行を版の外に足す（計画を持たない task では `repair_unit_rows` が版 v1・出どころ `repair` を作り、行は版にある）。
- `celerisctl replay --apply` は作り直した行で `work_units` を置き換えるので、版の外の repair の行を消していた。

### 決定

1. `Event::RepairScheduled` に省略できる欄 `unit`（`task_core::execution_plan::RepairUnit` = 行の `plan_id`・`seq`・`spec`）を足す。
   `RepairScheduled` は 1 つの関数 `Event::repair_scheduled(row, class, origin)` で作り、origin が `planner` 以外（daemon の repair）なら書く行から
   `RepairUnit::of(row)` で作った値を入れる。planner の repair（行は版の unit）は `None`。上の 3 つの writer と planner の replan はこの関数で作り、
   行と同じ transaction で積む。serde は `default`・`skip_serializing_if = "Option::is_none"` で、欄の無い既存の event はそのまま読める
   （既存の event の形は変えない）。`RepairUnit` は `WorkUnitRow` と同じ module に置く（`execution` に置くと、既存の module の循環の内部に
   `execution -> execution_plan` の依存が増える）。
   - 新しい event の種類にしない理由: `RepairScheduled` は repair WU を起こしたことの event（D6.2）で、運ぶ行はその WU そのもの（同じ意味）。
     種類を分けると `work_unit_id`・`key` を 2 つの event に持つ。
   - `WorkUnitTransitioned` に足さない理由: 全 unit の遷移が使う共通の event に、repair の行を作るときだけの欄を足すことになる。
   - `unit` に状態を入れない理由: writer は行を `ready` で書き、`pending → ready` の遷移を同じ書き込みに積む（止めがあれば口が後ろに積む）。
     状態は遷移の event が運ぶ。
2. 配送の局所修復も `RepairScheduled{origin: delivery, class: RepairClass::bucket()}` を積む。D6.2 は origin に `delivery` を定めていたが、
   `make_repair` は積んでいなかったので、計画を持つ task の配送の repair の行を作る材料が events に無かった。行の作り方（`repair_unit_rows`・
   `delivery_repair_apply`）と待ちの判定は変えない。副作用: `execution_metrics::summarize` の `repairs_by_class` は計画を持つ task の配送の
   repair も数える（計画を持たない task では、repair を書いた版の title から既に数えていた）。`health_review::limits` は origin `review`・
   `integration` だけを数えるので変わらない。
3. replay は `RepairScheduled.unit` を先に集め、その `work_unit_id` が初めて出る event（writer が積む `pending → ready` の遷移。遷移が無ければ
   `RepairScheduled` 自身）の時点で、同じ key の行がまだ無ければ `WorkUnitRow::new(work_unit_id, task, unit.plan_id, unit.seq, unit.spec,
   pending, ts)` で行を作る。その後の遷移（`ready`・止め・解放・dispatch・done・replan の superseded）とカウンタ・run の結び付きは既存の規則で
   当てる。
   - 作った行は、その時点で最後に畳み込んだ版で現れた行として扱う（`introduced`）。replan の `apply_replan_step` は daemon の足した行
     （`is_daemon_added_work_unit`）として spec を書き換えず、止まった repair を superseded にする（ADR-0134 D1）。`stage_reopened` の判定
     （`stale_stage_integrations`）にも入る。live の writer が見る行の集合と同じにするため。
   - 計画を持たない task（版 v1・出どころ `repair`）では repair の行は版から作られている（同じ key の行がある）ので、欄からは作らない。
4. 欄を足す前に作られた repair の行（欄の無い `RepairScheduled`、または `RepairScheduled` の無い配送の repair）の扱い: events から spec を
   復元できないので、replay はこれまでどおりその行を作らず、`replay --check` は `presence`（replayed `<missing>`）の差として出し続ける。
   events は書き換えず、後から足さない（追記専用。本番の DB を変えない）。`replay --apply` はその task の行を消すので（この付記の前と同じ）、
   その差が出る task には `--apply` を使わない。
   （2026-12-12: ADR-0072 の付記「`replay --apply` は events から作れない行を持つ task を書き直さない」で、`--apply` はその task を
   書き直さず、差と `APPLY_HELD` を出すようにした。）

### 変えないもの

- repair の行の書き込み（`repair_unit_rows`・`integration_repair_build` の行、`review_repair_apply`・`delivery_repair_apply`・
  `work_units_judge_node_tx`）と待ちの規則（ADR-0079 付記〈2026-12-10〉、`task_ops::decision::hold`）。
- 計画を持たない task で `repair_unit_rows` が書く暗黙の unit main の replay の差（replayed `ready`、stored `done`）。repair の行ではなく、replay の
  他の行の結果を変えないため残す（celeris `delivery/tests.rs` の `assert_replay_is_clean_but_implicit_main`）。
  （2026-12-12: 下の付記「replay が計画を持たない task の repair の暗黙の unit main を done で作る」で解き、その helper を消した。）

### 検証

直す前の commit で落ち、直した後に通る試験（コマンドと出力は進捗）:

- review: `needed_before_hold_review_repair`（`needed_before_hold_writers.rs`。例外の `assert_replay_is_clean_but_repair` を消し、
  `tree::assert_replay_is_clean` にした）、`replay_rebuilds_the_review_repair_row_and_its_run`（`replay_repair_rows.rs`。repair の run まで
  走らせ、run の行も突き合わせる）。
- 配送: celeris `replay_rebuilds_the_delivery_repair_row_of_a_planned_task`（計画を持つ task）。
- 段の統合: `needed_before_hold_integration_repair`、`replay_rebuilds_the_integration_repair_row_and_its_run`、task-ops
  `needed_before_hold_race_replan_integration_repair`（replan の読みと書きの間に足した repair の行。replay の例外を外した）。

## 付記: replay が計画を持たない task の repair の暗黙の unit main を done で作る（2026-12-12）

task 01M9MYR730YAR9NKZCNBY25ZX7。上の付記（`RepairScheduled.unit`）の「変えないもの」に残した暗黙の unit main の差を解く。記録は
[進捗](../progress/2026-12-12-replay-implicit-main-done.md)。

### 発端

- 計画を持たない task に repair を足す writer（review の repair・ADR-0120 の統合の repair〈`Dispatcher::apply_review_repair`〉、配送の局所修復
  〈celeris `delivery::make_repair`〉）は `task_dispatch::review::repair_unit_rows` で、task の暗黙の WorkUnit を unit main として実体化した計画
  （版 v1・出どころ `repair`、事象は `ExecutionPlanned`）を作る。行は main（`seq` 0、`done`）と repair（`seq` 1、`ready`）で、main には遷移の
  event が無い。段の統合の repair は計画を持つ task だけに起きるので当てはまらない。
- replay（`task_ops::replay::rebuild_work_units_and_runs`）は版の unit を採用の規則（`materialize_work_units`）で組むので、main は
  `ready` になる（replayed `ready`、stored `done`）。`seq` も採用の規則の並び（依存の無い unit は key の順）になり、統合の repair
  （key `integration-repair-1` は `main` より前）では main と repair の `seq` が入れ替わる（replayed 1・0、stored 0・1）。

### 決定

1. 規則は版と出どころで決める。出どころ `repair` の版 v1 は `repair_unit_rows` だけが作る（`PlanOrigin::Repair` を書く writer は他に無く、
   版は 1 に固定）。task-core の `execution_plan::is_implicit_main_plan(origin, version)` がこの判定を、`execution_plan::IMPLICIT_MAIN_KEY`
   （`"main"`）が unit main の key を持つ。writer（`repair_unit_rows`）は key をこの定数から作る（書く行は変わらない）。
2. replay は `ExecutionPlanned` がこの計画のとき、その版の行（版の採用と同時に畳み込んだ行）の `seq` を spec の順（writer と同じ。main が 0、
   repair が 1）にし、unit main を `done` にする。カウンタ（`runs`・`continuations`・`retries`）と `last_run_id` は採用の規則のまま 0・無しで、
   writer の行（`WorkUnitRow::new(…, Done, …)`）と同じ。repair の前の task の run は DB でも replay でも main に属さない（`work_unit_id` 無し）。
   当てる場所は、版の外の repair の行を作る `DaemonRepairs`（daemon の repair が書き、採用の規則からは作れない行）にまとめた。
3. event・欄・DB の列は足さない。必要な材料（`ExecutionPlanned` の `version`・`origin`・`plan`）は既存の event にあるので、この付記の前に
   作られた行にも同じ規則が当たる（events は書き換えない）。
4. main の id は遷移の event が無いので replay では `rebuilt-<task_id>-main` の仮の id のまま（`diff_execution` は id を比べない。`replay --apply`
   で書き直された task の main の id はこの仮の id になる。この付記の前と同じ）。

### 変えないもの

- repair の行の書き込み（`repair_unit_rows` の行〈key・`seq`・状態・spec〉と `review_repair_apply`・`delivery_repair_apply`）と待ちの規則
  （ADR-0079 付記〈2026-12-10〉、`task_ops::decision::hold`）。
- 他の計画の replay（出どころ `repair` の版 v1 でない版は今までどおり採用の規則で組む）。
- 計画を持たない task の worker run の `seq` の既知の差（DB が replay より 1 大きい。`dispatch_run` の `run_index_start` は `WorkerStarted` を
  積んだ後の `current_run_seq` に 1 を足す。暗黙の main と関係しない）。

### 検証

直す前の commit で落ち、直した後に通る試験（コマンドと出力は進捗）: task-ops `replay/tests/implicit_main.rs`（版と出どころの規則、統合の repair の
key の並び）、task-dispatch `replay_rebuilds_the_implicit_main_of_an_unplanned_review_repair`・
`replay_rebuilds_the_implicit_main_of_an_unplanned_integration_repair`（`replay_repair_rows.rs`）、celeris `needed_before_hold_delivery_repair`
（例外の `assert_replay_is_clean_but_implicit_main` を消し、run を含めて例外なしの `assert_replay_is_clean` にした）。
