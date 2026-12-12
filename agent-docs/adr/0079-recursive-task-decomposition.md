# ADR-0079: task の分解を再帰にする（task / 計画 / 段階 / unit = leaf | 子 task）。案件は方向と常設の文脈だけを持つ

- 日付: 2026-09-28
- 状態: **Accepted（R0 = 設計）**。人の決定（2026-09-28、§1.2）に基づく。実装は §7 の R1a〜R5b
- 関連:
  - ADR-0072（Task / ExecutionPlan / WorkUnit / Run、Complexity Gate、planner、repair、replan、上限）。本 ADR は D2・D13・D14・D18 の
    `max_planning_depth = 1（固定 2 層）`・D22・D24 を改める
  - ADR-0074（WU の並列・工程末尾の統合 WU・途中確認・案件計画・quota）。本 ADR は §2（3 層固定）と **D3 全体（案件計画）を廃止**し、
    D1（工程と統合）と D2（途中確認）を再帰の各段で使う
  - ADR-0044（タスク管理。D1 の `milestone_id`、D6 の途中目標の 3 階層）、ADR-0048（Console。CoS の `create_task` / `add_milestone`）、
    ADR-0062 D5（`create_task` の remote 検証。子 task にも同じ規則を当てる）、ADR-0038（途中目標の判定）、ADR-0077（途中目標の自動 reached）
  - ADR-0016 / 0021（委譲と子の失敗）、ADR-0043（worktree と取り込み）、ADR-0051（部署レビューから取り込み・配送）、ADR-0069（routing の 4 層）、
    ADR-0037 / 0070（通知・失敗の可視化）、ADR-0078（browser capability。Phase 1〜4 の分解が今日の事象の発端）
- 人の決定: 2026-09-28（§1.2。`docs/progress/phase-R.md` の R0 に原文を残す）

## 1. 文脈

### 1.1 今日（2026-09-28）起きたこと

| # | 事実 | 根拠 |
|---|---|---|
| T1 | ChatGPT（RDC、MCP `console_instruct`）からの「browser capability を足す。Phase 1〜4」という依頼を、CoS が **1 つの task**（01M3MBV3AKXZGEG5RXR60XC62J → retry 01M3MFS5T52FXA63W4V10XGC4S、題名「…の設計と Phase 1 MVP 実装」）にした。CoS は `create_task` と `add_milestone` の両方を持つが、複数 Phase の依頼をどう表すかの規則が無い（`crates/task-worker/src/preamble.rs` の `actions_instructions`。目安は「1 時間以内・承認不要なら `create_task` 1 つ」「人が儀式を求めれば `add_milestone`」だけ） | 本番 DB（read-only）、preamble.rs L983-1021 |
| T2 | その task の ExecutionPlan の「工程」（adopt / harden / ship）は**実行の段取り**であって製品の Phase ではない。Phase 2〜4 の依存付きの小タスク（P2-A〜P4-C）と人の決定点 H1〜H7 は、WU `design-gap` の成果物 `phases-and-decisions.md` に表として書かれ、**行き場が無い**（起票されず、受信箱にも出ない） | `/var/lib/celeris/workspaces/01M3MFS5T52FXA63W4V10XGC4S/wu/design-gap/artifacts/phases-and-decisions.md` |
| T3 | 案件に付く「案件計画」（ADR-0074 D3、`POST /projects/{id}/plan {mode: milestones}`、`celeris.project-plan/1`）は本番で一度も採用されていない（`project_plan_proposed` 0 件）。F6 で GUI に入口を足した後、17:51Z の案件の計画 run（01M3MJ94BXAJXW2XEX11PEB345、kind plan）は Qwen の API 不達で `failed` になった（基盤の失敗が「計画の失敗」として残った） | 本番 DB、`docs/execution-parallel-report-2026-09-28.md` §3 F4 |
| T4 | 案件「agent-platform の自己改善」は root の task が 109 件、途中目標が 21 行（`task_ops::add` が案件直下の task ごとに自動で作った 1:1 の行。ADR-0074 D3.8）。実態は粗い入れ物で、途中目標は「task の写し」にすぎない。BenchFS は `kind = plan` の分解 task の子（Phase0 / Phase1）が走り、framing 候補（HUMAN GATE 1 の決定材料）が done のまま、次の判断が記録されずに止まっている | 本番 DB |
| T5 | browser task の最終レビュー中に main が進み、merge-base のずれを直すための replan（`remerge` / `reship`）が要った。`remerge` は Task ブランチに直接 commit し、依存する `reship` の WU 準備が 20 分間無音で失敗し続けた（F5-fix7 で修正） | `docs/progress/phase-F.md` F5-fix7・本番確認節 |

人（2026-09-28）の結論: 案件と task の責務がずれた。直し方は**新しい中間層を足すことではなく、task の構造を再帰にすること**。

### 1.2 人の決定（2026-09-28。固定。これに合わせて設計する）

1. **節点の種類は task だけ**。task は目的・受け入れ条件・決定点を持ち、任意で計画 = 順序付きの**段階**を持つ。段階の unit は **leaf**（今の
   WorkUnit: 1 回の run で終わる）か **子 task**（自分の計画を持つ）。製品の「Phase N」は root task の段階の名前にすぎない。
   「取り組み / 途中目標 / 案件計画」はすべてこの構造で表し、専用の中間層は作らない。
2. **抽象度は自動で管理する**: Complexity Gate はすべての節点で走る（子 task は自分で gate をやり直す。atomic → 1 run、compound → 自分の計画）。
   planner は深さと残りの深さを受け取り、明示的な leaf の基準（1 run で終わる: 有界の turn、1 つの領域・リポジトリ、機械的な検査）に照らして
   各 unit を leaf / task と宣言する。最終判断は gate で、食い違いは記録する。上限: **max_depth = 3**（root → 子 task → leaf）、段階あたりの
   unit 数、木あたりの leaf の総数と費用。深いほど atomic に寄せる。上限に収まらない unit は**人への決定の要求**にし、黙って leaf に押し込まない。
3. root の計画の人の承認は、その計画が**決定点を含むか上限に近いとき**だけ。それ以外は通知して進める。決定の要求はどの深さからでも出せ、
   木の中の位置（path）を持ち、受信箱と通知（cluster_login_needed で使っている Discord の経路が既にある）に出る。答えの無い決定は、
   それに依存しない unit を止めない。子の失敗は親の replan（repair）で上限の中で吸収する。人に届くのは上限の超過だけ。
   **基盤の失敗は「質問」として人に届けない**（自動で回復し、回復できなければ障害通知）。
4. 子 task は**親のブランチに**成果を取り込む。main に取り込むのは root だけ（これで今日の「task の最終レビュー中に main が進んで
   merge_base がずれる」も消える）。
5. 案件（project）が持つのは**ごく粗い方向**（「BenchFS に取り組む」「celeris を良くする」「hoge クラスタの維持管理」）と常設の文脈
   （組織の既定、リポジトリ、知識の置き場 `projects/<slug>`、quota の枠、常設の認可、報告の集約）だけ。**案件に付く計画（ADR-0074 D3、
   `POST /projects/{id}/plan`、project-plan/1、途中目標の `auto_advance`、F6 の GUI「案件計画を提案させる」）は廃止**する。案件には依存の無い
   独立した root task が並列に付くだけ。依存は root task の木の中にだけある。

### 1.3 既にあるもの（設計の前提として確かめたこと）

- `celeris.execution-plan/2`（`crates/task-core/src/execution_plan.rs`）は `phases`（工程）・`work_units`・`children`（ADR-0074 D3.7。
  子 Task の提案を既存の委譲 `delegate::materialize` に通し、WU は `depends_on: ["child:<key>"]` で子の `done` を待つ）を持つ。本番の `delegated` は 5 件。
  **再帰の芽は既にある**: 足りないのは (a) 子が自分で gate / 計画をやり直すこと、(b) 子の成果が親のブランチに入ること、(c) 深さと木の上限、
  (d) 決定点の置き場。
- 工程末尾の統合 WU（ADR-0074 D1.4）は `celeris-wu/<task>/<key>` を Task ブランチへ決定的に `git merge --no-ff` し、検査を再実行する。
  WU ブランチを持たない WU の基点の規則（F5-fix7 の `integration::dependency_base`）もある。**子 task のブランチも同じ統合で入れられる**。
- 途中確認（ADR-0074 D2）: `Trigger::PhaseGate` / `PhaseResume`、`blocked(awaiting_human)`、`POST /tasks/{id}/execution/phase-gate`、
  `NotificationKind::PhaseCheckpoint`。本番では未通過（`awaiting_human` 0 件）だがテスト済み。
- 委譲の上限 `DelegationLimits { max_delegate_per_run: 8, max_tree_depth: 5, max_tree_runs: 100 }`（ADR-0016 D2）。
- 子待ちの親の扱いは 2 通りある: 委譲の親は `Reviewing` + `awaiting_children`（メモリ）、plan/2 の `child:<key>` 待ちは「Task は ready のまま待つ」
  （`WuDispatchGate::Skip`）。後者は GUI に理由が出ない（F5-fix7 と同じ「ready に見えて動かない」の形）。
- 通知の種類（`task_core::notify::NotificationKind`）: `QuestionBlocked`・`ClusterLoginNeeded`・`TaskFailed`・`PhaseCheckpoint` ほか。
  Discord の webhook（ADR-0037）は全種類で共通。
- 最新の migration は 0029（K-1 の `projects.slug`）、`SCHEMA_VERSION = 29`。

## 2. 用語と構造

```
Project（案件）… 粗い方向と常設の文脈だけ。計画を持たない。root task が並列に付く（互いに依存しない）
└─ root task（depth 1）… 人の依頼 1 件 = 1 つ。main に取り込む唯一の節点
   └─ 計画 plan/3（任意。gate が compound のとき）
      ├─ 段階 "phase-1"（stage。順序付き。末尾に統合 WU）
      │  ├─ unit p1   kind=task → 子 task（depth 2）… 自分で gate。compound なら自分の計画（leaf だけ）
      │  │                          └─ 段階 … leaf（depth 3 = 最下段。今の WorkUnit）→ Run
      │  ├─ unit doc  leaf       → WorkUnit → Run（continuation / retry / repair は今どおり）
      │  └─ integrate-phase-1（system WU。leaf のブランチと子 task のブランチを親ブランチへ merge）
      ├─ 段階 "phase-2" …（review: human なら段階の後で人の確認）
      └─ 決定 decisions[]（H1…。needed_before で依存する unit / 段階を指す）
```

| 語 | 意味 | 実体 |
|---|---|---|
| **task** | 唯一の節点。目的・受け入れ条件・決定点・（任意で）計画。担当・worktree・ブランチ・最終レビューを持つ | `tasks`（従来どおり） |
| **root task** | 親を持たない task。案件に直接付く。人の依頼の単位で、main に取り込む | `tasks.parent_id IS NULL` |
| **子 task** | 親の計画の unit（kind task）から daemon が作った task。親のブランチに取り込む | `tasks.parent_id` + `Task.tree.parent_unit` |
| **計画** | task の中の段階と unit と決定の集合。版を持つ（replan） | `execution_plans`（従来どおり） |
| **段階（stage）** | unit の束。配列の順に進む。末尾で統合する。製品の「Phase N」も実行の「調査 / 実装」もこれ | plan/3 の `stages`（= plan/2 の `phases`。DB の列名は `work_units.phase` のまま） |
| **unit** | 段階の中の仕事の単位。**leaf** か **task** | `work_units` の行（kind `task` は子 task の代理の行） |
| **leaf** | 1 回の run で終わる unit（今の WorkUnit。continuation は許す） | `work_units`（kind が task 以外） |
| **決定の要求** | 人に選んでもらう点。構造化され、木の中の位置を持つ | `decisions`（新設、§3 D7） |
| **深さ（depth）** | root = 1、子 task = 2、leaf はその task の深さ + 1 | `Task.tree.depth` |

---

## 3. 決定

### D1. 再帰のモデルと語彙

- 節点は task だけ。計画の unit は **leaf か子 task** のどちらかで、leaf は計画を持たない（ADR-0072 の「WU は計画を持たない」はそのまま）。
  **再帰は子 task を通してだけ起きる**。WorkUnit の中で再分割はしない（ADR-0074 R15 の考え方を保つ）。
- 「取り組み」「途中目標」「案件計画」「Phase N」は語として残してよいが、**実体はすべて task / 段階**:
  - 取り組み = root task。途中目標 = root task（または子 task）の段階で、人が確認したいものは `review: human`（D5）。
  - 案件計画 = 無い（案件には root task が並ぶだけ。D13）。
- **ADR-0072 D2（WorkUnit を子 Task にしない）は leaf について保つ**。子 task にするのは「別に受け入れ・レビュー・判断されるまとまり」か
  「1 run に収まらないまとまり」だけで、それは gate と planner が決める（D4）。context の都合の分割は今どおり leaf の continuation。
- task に付くもの（worktree・ブランチ・受け入れ条件・最終レビュー・担当・events）は子 task にもすべて付く。**違うのは取り込み先だけ**（D6）。

### D2. schema `celeris.execution-plan/3`

```json
{
  "schema": "celeris.execution-plan/3",
  "rationale": "製品の Phase 1〜4 を段階にし、各 Phase は独立に受け入れられるので子 task にする",
  "stages": [
    {"key": "phase-1", "kind": "implement", "title": "Phase 1 MVP"},
    {"key": "phase-2", "kind": "implement", "title": "Phase 2 policy・credential・durable wait", "review": "human"},
    {"key": "phase-3", "kind": "implement", "title": "Phase 3 identity・live proxy・takeover"},
    {"key": "phase-4", "kind": "implement", "title": "Phase 4 isolated runtime・注入・backend routing"}
  ],
  "units": [
    {"key": "p1", "stage": "phase-1", "kind": "task", "title": "…", "objective": "…",
     "acceptance": [{"text": "…", "check": {"type": "reviewer"}}],
     "depends_on": [], "needs_decisions": [], "genre": "coding", "skills": ["rust"],
     "features": {"judgment": "medium"}, "repos": ["agent-platform"]},
    {"key": "p2-a", "stage": "phase-2", "kind": "task", "title": "policy 契約", "objective": "…",
     "acceptance": [{"text": "…"}], "depends_on": ["p1"], "needs_decisions": ["h2", "h6"]},
    {"key": "p2-note", "stage": "phase-2", "kind": "design", "title": "…", "objective": "…",
     "done_when": ["…"], "checks": [{"cmd": "test -s artifacts/p2-note.md", "expect_exit": 0}],
     "context": {"paths": ["docs/"], "repo": "agent-platform"}, "budget": {"max_turns": 30}}
  ],
  "decisions": [
    {"key": "h1", "question": "credential backend をどれにするか",
     "options": [{"key": "org-vault", "label": "既存の組織 vault"}, {"key": "1password", "label": "専用 1Password vault"},
                 {"key": "manual", "label": "専用の手動登録（試験用）"}],
     "recommended": "org-vault", "cost_of_reversal": "medium",
     "cost_note": "項目 ID / policy の移行と権限の再承認が要る", "needed_before": ["p2-b"]}
  ]
}
```

- **unit**: `kind` の語彙に **`task`** を足す（`WorkUnitKind::Task`）。`kind = task` の unit は `acceptance`（1 件以上、`Criterion`）を必須にし、
  `genre` / `skills` / `features` / `repos`（親の repos の部分集合）/ `needs_decisions` を持てる。`checks` / `budget` / `harness` / `context.paths` は
  持たない（子 task が自分で決める。書けば検証で拒否）。kind が task 以外の unit が **leaf** で、今の WorkUnit の欄（`done_when` / `checks` /
  `context` / `harness` / `features` / `budget` / `outputs`）に加えて `needs_decisions` を持てる。unit 側の `decisions`（その unit が持ち込む決定）は
  書いてもよく、計画の `decisions` に `needed_before: [<その unit>]` を付けて移したものとして読む（同じ意味の糖衣）。
  kind task の unit の `adopt: <task_id>`（既存の task をその unit の子として採用する。D15）は**人の計画（origin human）にだけ**書ける
  （planner の出力にあれば拒否）。
- **stages**: plan/2 の `phases` と同じ形に `review: "none" | "human"`（既定 none）を足す。`review: human` は ADR-0074 D2 の `pause_after` の
  その段階への指定と同じ意味（D5）。planner が書いてよい（人の決定 3 の「決定点」の一種として扱い、D8 の承認の条件に数える）。
- **依存**: `depends_on` は unit の key（leaf・task を問わない）。plan/2 の規則（同じ段階か前の段階、同じ段階の中は高々 1 つ）はそのまま。
  plan/2 の `child:<key>` 接頭辞と `children` 配列は **plan/3 では書けない**（kind task の unit が置き換える）。
- **decisions**: `{key, question, options: [{key, label, consequence?}] (2..=5), recommended (options の key), cost_of_reversal: low|medium|high,
  cost_note?, needed_before: [unit key | "stage:<key>"]}`。`needed_before` が空の決定は許さない（何を止めるかを書かせる）。
- `deny_unknown_fields`。`assignee` / `tier` / `model` / `lane` は持たない（ADR-0069 D1 のまま）。
- **型**: `ExecutionPlanSpec` は `schema` の値で /1・/2・/3 を分ける 1 つの型のまま（ADR-0074 D1.1 の方針）。/3 の `stages` / `units` は
  内部で /2 の `phases` / `work_units` と同じ行に写す（DB の列は増やさず `work_units.phase` に段階の key）。`docs/protocol/execution-plan.schema.json`
  を再生成する。
- **後方互換**: /1・/2 の計画は受け付け、今と 1 バイトも変えずに走る（/2 の `children` も ADR-0074 D3.7 のまま）。planner に /3 を出させるのは
  `[execution.tree] enabled = true` のときだけ。ADR-0074 §4.4 観察 1（`parallel` がプロンプトにしか効かず採用の関門でなかった）を繰り返さない
  ため、**/3 の採用も同じ設定で関門にする**（`enabled = false` なら /3 は検証で拒否、人の `PUT` も 422）。

### D3. 深さと上限

`[execution.tree]`（すべて任意。組織の profile の `budget` で狭められるのは `max_tree_runs` / `max_tree_tokens` だけ。最も厳しい値。ADR-0069 D2）:

| 設定 | 既定 | 意味 | 超えたとき |
|---|---|---|---|
| `enabled` | `false`（R5b で人が `true` に） | plan/3 と子 task の生成を有効にする | — |
| `max_depth` | **3**（1..=3 だけ。広げるには ADR） | root = 1。深さ d の task が子 task を持てるのは `d + 1 < max_depth` のとき（既定では root だけ）。leaf は常に最下段 | 検証で拒否 → D4 の決定の要求 |
| `max_units_per_stage` | 6（leaf + task、統合 WU と repair は数えない） | 1 段階の生きた unit 数（replan で持ち越す done の unit と `adopt` を除く。failed / running を残せば数える。R7-3） | 検証で拒否 |
| `max_stages` | 5（= `max_phases`） | 1 計画の段階の数 | 検証で拒否 |
| `max_child_tasks_per_plan` | 6 | 1 計画で子を作る kind task の unit 数（`adopt` と replan で持ち越す done の unit を除く。R7-2。failed / running の子の unit を残せば数える。R7-3） | 検証で拒否 |
| `max_parallel_child_tasks` | 2 | 1 つの親で同時に非終端の子 task の数 | 作らずに待つ（`pending` のまま） |
| `max_tree_leaves` | **120**（R6-2 で 40 から） | 木の生涯で作る leaf（repair・統合を除く） | 決定の要求（limit） |
| `max_tree_runs` | **400**（R6-2 で 120 から） | 木全体の worker / planner / repair の run（reviewer を除く。ADR-0016 の 100 を置き換える） | 決定の要求（limit） |
| `max_tree_replans` | **30**（R6-2 で 10 から） | 木全体で採用した replan の版 | 決定の要求（limit） |
| `max_tree_tokens` | 無し | 木全体の input + output（設定したときだけ） | 決定の要求（limit） |
| `max_open_decisions` | 12 / 木、8 / 計画 | 未回答の決定の数 | 計画の検証で拒否 / 新しい要求を束ねる（D7） |
| `gate_depth_step` | 2 | 深さ d の gate の閾値 = `5 + step × (d − 1)`（depth 2 は 7） | — |
| `approval_near_limit_ratio` | 0.8 | D8 の「上限に近い」 | — |

- 節点ごとの上限（`max_runs_per_task` 24、`max_replans` 5〈R6-2 で 3 から。`[execution]` の既定〉、`max_repairs` 3 など、ADR-0072 D18 / ADR-0074 §4）は**そのまま各 task に効く**。
  木の上限はその上に重なる（どちらか先に当たった方）。
- **費用の上限は「止めて聞く」上限だけ**（run 数とトークン）。金額・quota の配分や dispatch の選択には使わない（CLAUDE.md の「予算管理は
  別プロジェクト」、ADR-0074 R12）。
- **超えたとき**: 黙って打ち切らず、黙って leaf に押し込まず、黙って atomic に倒さない。超えた節点に決定の要求（`kind: limit`、D7）を出し、
  その節点の新しい run だけを止める（兄弟・他の subtree は続く）。選択肢は「今回だけ上限を上げて続ける / この subtree を replan で小さくする /
  この subtree を取り下げる」。

### D4. 節点ごとの gate と、計画の unit から子 task を作ること

**(1) 節点ごとの gate**: 子 task も最初の dispatch で Complexity Gate（ADR-0072 D13）を通る。違いは 2 つ:
- 閾値を深さで上げる（`gate_depth_step`。深いほど atomic に寄る）。`ExecutionGateDecision` に `depth` と `threshold` を残す。
- 木の節点では gate の判定を**常に採用する**（`gate = "shadow"` でも子 task の compound は planner に進む）。root が compound で採用された時点で
  人の明示（F3 の例外）か `gate = "on"` を通っているので、その下で shadow にすると「分けると決めた木が途中で 1 run に潰れる」ことになる。
  root の gate は従来どおり `[execution] gate` に従う。

**(2) planner の入力と leaf の基準**: planner run（ADR-0072 D14 / ADR-0074 D5.3）に `depth`・`remaining_depth`（= `max_depth − depth − 1`、
子 task を書けるのは 1 以上のとき）・木の残りの上限（leaf・run・未回答の決定）・祖先の path と各祖先の目的の先頭 300 文字を渡す。プロンプトに
**leaf の基準**を明記し、planner は unit ごとに leaf / task を宣言する:
- leaf の基準（3 つすべて）: (a) 1 回の run で終わる（`budget.max_turns ≤ 80`、壁時計 ≤ 3,600 秒。continuation は保険であって前提にしない）、
  (b) 1 つの領域・1 つのリポジトリ（`context.repo` は高々 1、`context.paths` は 1 つの部分木が目安）、(c) 機械的な検査がある（`checks` が 1 本以上）。
- task にする理由: leaf の基準のどれかを満たさない、別に受け入れ・レビューされるまとまり、人の確認（human の acceptance・`needs_decisions`）を持つ、
  別の部署の skill が要る。
- 決定的な検証: leaf で `checks` が空、`context.repo` が 2 以上、`budget` が上限超過 → 拒否（「task にするか検査を足せ」の文言）。

**(3) gate の最終判断（unit の gate）**: 計画の採用のとき、daemon は各 unit の **view**（ADR-0072 D21 と同じく Task を複製し目的・受け入れ・予算・genre を
unit の spec に差し替えたもの）に深さ `d + 1` の閾値で gate をかける（純粋関数 `task_core::tree::unit_gate(view, depth, limits) -> UnitGate`）:

| planner の宣言 | unit の gate | 結果 | 記録 |
|---|---|---|---|
| leaf | atomic | leaf | — |
| leaf | compound、子 task を持てる深さ | **task に上げる** | `UnitGateOverridden{declared: leaf, gate: compound, action: promoted}` |
| leaf | compound、持てない深さ | **決定の要求**（`kind: leaf_too_large`）。その unit は `blocked(decision)`、他は進む | 同上（action: decision） |
| task | compound | task | — |
| task | atomic、構造上の理由（human の acceptance・`needs_decisions`・親と違う repo / genre / 部署）がある | task（子は自分の gate で atomic → 1 run） | `UnitGateOverridden{…, action: kept_task}` |
| task | atomic、構造上の理由なし、leaf の基準を満たす | **leaf に下げる** | `UnitGateOverridden{…, action: demoted}` |
| task | 子 task を持てない深さ | 検証で拒否 → 再試行 → それでも同じなら決定の要求 | — |

食い違いは `Event::UnitGateOverridden` で残し、`GET /metrics/execution` に「planner と gate の不一致」の件数として出す（閾値の調整の材料。ADR-0072 U10）。

**(4) 子 task の生成**（daemon、決定的、LLM なし）: kind task の unit が **ready になったとき**（依存がすべて done、`needs_decisions` がすべて回答済み、
段階が現在の段階、`max_parallel_child_tasks` に空き）に、1 トランザクションで:
- 子 task を作る: `parent_id` = 親、`project_id` = 親の案件、`kind = execute`、`title` / `objective` / `acceptance` = unit の spec、`objective` の末尾に
  回答済みの関係する決定（D7）と祖先の path（題名の列）を固定の書式で足す、`genre` / `skills` = unit（無ければ親）、`repos` = unit（親の部分集合。
  無ければ親と同じ）、`workspace` = 親（ADR-0039 D2 / ADR-0062 D5 の検証を同じく通す。`cluster:<id>` を持たない担当への remote は落とす）、
  `budget` = 親の `budget`、`status = ready`（親の計画が承認・採用済みなので draft を挟まない）、`labels` に `child-<key>`（F4b と同じ引き方）。
- 担当は matching が決める（ADR-0069 D1。unit は担当を書けない）。部署をまたぐ子は ADR-0074 F4b の規則のまま（未認可なら計画を採用せず
  approvals で聞く。SPEC §3.1）。
- `TaskFeatures` は子の目的・受け入れから `infer_with_hints` で推定し、unit の `features` をヒント（出自 `planner`）として重ねる。
- `Task.tree = {root_id, depth, parent_unit: {task_id, plan_id, unit_key, stage}, base_commit}`（Task の JSON）と列 `tasks.root_id`（索引。migration 0031）。
- 親の unit の行を `running`、`child_task_id` を書き、親の events に `Event::ChildTaskCreated{unit_key, child_task_id, depth}`、子の `Created` に
  `origin: plan_unit`。
- 子の中からの委譲（`delegate.json`）は使えない（木の節点の run には `available_genres` を渡さない。子を作る入口は計画の unit だけ）。

**(5) 子の状態の写し**: 親の unit の状態は子 task の状態から決定的に決まる（tick の照合と子の遷移の同じトランザクション）:
子が非終端 → unit `running`、子が `done` → unit `done`（統合待ち）、子が `failed`（work の失敗）→ unit `failed`（D9）、子が `cancelled` → unit
`cancelled`（人が子だけを止めたときは親の replan を起こす）、子が `blocked` → unit はそのまま `running`（子の質問・決定は子の path で受信箱に出る）。

### D5. 段階の完了

- **段階 S が完了した** ⇔ S の unit（superseded・取り下げを除く）がすべて次を満たし、かつ `integrate-S` が done（ADR-0074 D1.4 の検査の再実行まで通った）:
  leaf は `done`、子 task は **`done` で、かつ `integrate-S` がそのブランチを親ブランチに merge した**（`PhaseIntegrated.merged` に子の key と commit がある）。
- 統合の順: 段階の葉（同じ段階の他の unit に依存されていない unit）を `seq` 順に merge する規則はそのまま。子 task は `celeris/<child_id>` を merge する
  （WU ブランチ `celeris-wu/…` と同じ扱い）。子が `workspace_mode = shared` か remote でブランチを持たなければ merge しない（今の「並列 1 に倒す条件」と同じ）。
- `blocked(decision)` の unit がある段階は完了しない（次の段階は pending のまま）。**同じ段階の他の unit は止めない**（人の決定 3）。
- `review: human` の段階は、統合の後で `Trigger::PhaseGate`（ADR-0074 D2.2）を当て、途中報告（D2.3。子 task の要約を 1 行ずつ足す）を出す。
  操作は D2.4 の「続ける / replan（指示つき）/ 取り下げ」。これが SPEC §7「途中目標の達成ごとに判定」の新しい置き場になる（ADR-0038 の ok = 続ける、
  議論・ng = replan）。
- **親の待ち方**: 段階の中で走れる自分の leaf が無く、子 task だけを待っている親は `Ready` のまま dispatch されない（`WuDispatchGate::Skip`、今の plan/2 と同じ）。
  ただし表示用の導出値 `ExecutionPhase::AwaitingChildren`（待っている子の題名と状態）を足し、GUI と `GET /tasks/{id}/tree` に理由を出す。親は lease を持たない
  （子が何日走っても親の lease は要らない）。子が終わったら次の tick の照合で unit を done にし、段階が揃えば統合のために親を dispatch する。

### D6. 親のブランチへの取り込み（各段の「配送」の意味）

| 段 | 成果の置き場 | 取り込み先 | 誰が取り込むか |
|---|---|---|---|
| leaf | WU ブランチ `celeris-wu/<task>/<key>`（または Task の worktree） | その task のブランチ | 段階末尾の統合 WU（ADR-0074 D1.4。変えない） |
| 子 task | `celeris/<child_id>`（基点は親の段階の基点） | **親のブランチ `celeris/<parent_id>`** | 親の段階末尾の統合 WU（D5） |
| root task | `celeris/<root_id>` | main（既定ブランチ） | ADR-0051 の部署レビュー後の取り込み（selfdeploy 案件）か ADR-0043 D5 の人の取り込み（merge / PR / 破棄）。変えない |

- **子の基点**: 子の worktree は `Task.tree.base_commit` から切る。値は unit の `base_commit`（段階の最初の unit は「段階が始まった時点の親ブランチの HEAD」、
  同じ段階の依存を持つ unit は依存先の HEAD。F5-fix7 の `dependency_base` を子 task のブランチにも広げる）。`Dispatcher::worktree_base` は木の子について
  既定ブランチの代わりにこの値を返す。
- **子の最終レビュー**は子の単位で今どおり走る（受け入れ条件・reviewer・決定的な検査）。差分の基点は `base_commit`、merge-base の検査の相手は**親のブランチ**。
  親のブランチは段階の途中では動かない（動くのは段階末尾の統合だけ）ので、**子の最終レビュー中に基点がずれることは起きない**（人の決定 4）。
- 子 task には ADR-0051 の取り込み（`deliveries`）も ADR-0043 D5 の取り込みボタンも無い。子の `done` は「親の段階で取り込まれる準備ができた」を意味し、
  `TaskReady` 通知は鳴らさない（root の `done` だけが鳴る。D11）。
- root だけが main と比べる。root の最終レビューの merge-base のずれは今どおり ADR-0072 D16 / ADR-0074 D6.2 の `merge_base` repair で直す。
- 後片付け: 子の worktree は親の統合が済んだら消す。ブランチは root の終端まで残す（監査のため）。root の中止・取り込みで木のブランチをまとめて消す
  （ADR-0043 D2 の規則を木に広げる）。
- **GUI の語**: 「配送」を**「成果の取り込み」**に改める。root は「成果の取り込み（main へ）」、子は「成果の取り込み（親『<題名>』の段階『<段階>』へ）」と
  取り込み済みの commit。ADR-0051 の release / 昇格の語（「配送済み（release …）」）は「main に取り込み済み（release …）」にする。API の欄名（`delivered_release`
  など）は変えない（互換）。

### D7. 決定の要求

**形**（`task_core::decision::DecisionRequest`、`docs/protocol/decision.schema.json`）:

```json
{
  "id": "01M…",                        // daemon が振る ULID（木の中で一意）
  "key": "h1",                         // 出した者が付けた key（計画・run の中で一意）
  "kind": "choice",                    // choice | leaf_too_large | limit | plan_invalid
  "question": "credential backend をどれにするか",
  "options": [{"key": "org-vault", "label": "既存の組織 vault", "consequence": "…"}, …],
  "recommended": "org-vault",
  "cost_of_reversal": "medium",       // low | medium | high
  "cost_note": "項目 ID / policy の移行と権限の再承認",
  "needed_before": ["p2-b"],           // <unit key> | stage:<key> | self（self は worker が出すときだけ）
  "path": [{"task_id": "01M…root", "title": "browser capability", "stage": "phase-2"},
           {"task_id": "01M…p2b", "title": "broker / provider 1 種", "unit": "p2-b"}],
  "raised_by": {"task_id": "…", "run_id": "…", "origin": "planner | worker | daemon"},
  "status": "open"                     // open | answered | withdrawn
}
```

- **出どころ**: (a) planner の計画の `decisions`（D2）、(b) worker の `result.json` / `checkpoint.json` の `decisions`（同じ形。`needed_before: self` は
  その unit を `blocked(decision)` にする。それ以外は run の完了を妨げない）、(c) daemon（`leaf_too_large` / `limit` / `plan_invalid`。D3・D4・D9）。
  `path` と `id` は daemon が付ける（LLM に書かせない）。
- **置き場**: `Event::DecisionRequested{decision}` / `DecisionAnswered{id, option, note, by}` / `DecisionWithdrawn{id, reason}` を出した節点の events に積み、
  派生の表 `decisions(id, root_id, task_id, key, kind, status, needed_before_json, json, created_at, answered_at)`（migration 0031）に同じトランザクションで書く。
  `approvals`（SPEC §3.6 の「今回だけ / 今後ずっと」の認可）とも `QuestionRaised`（task を止める自由文の質問）とも別物にする。
- **待つもの・待たないもの**: `needs_decisions` を持つ unit と、`needed_before` が指す unit / 段階だけが pending のまま待つ。他の unit・兄弟の subtree は進む。
  `needed_before` に指された子 task はまだ作られない（D4 (4)）。
- **答えの流れ**: `POST /decisions/{id}/answer {option, note?}`（管理系）/ MCP `decision_answer`（scope `tasks:interact`、`task_answer` と同じ重さ）/ GUI。
  1 トランザクションで `DecisionAnswered`、表の更新、待っていた unit の再評価（ready にする）。回答は依存する unit の入力に**固定の書式**で入る:
  leaf は前置きの「人の決定」節、子 task は生成時の `objective` の末尾（`## 人の決定（ADR-0079 D7）` の下に `- <key> <question>: <label>（推奨どおり / 推奨と異なる）— <note>`）。
  子孫は祖先の objective を通して回答を継ぐ。回答済みの決定を変えたいときは `POST /decisions/{id}/revise`（新しい `DecisionAnswered`。既に作られた子には
  人のコメント〈ADR-0044 D2〉として届け、作り直しはしない）。
- **通知**: `NotificationKind::DecisionRequested`（key = `decision:<id>`。計画の採用で同時に出た複数は key = `plan:<plan_id>:decisions` の 1 通に束ねる）。
  Discord の経路は既存（ADR-0037。`ClusterLoginNeeded` と同じ webhook）。本文は「『<root>』› <段階> › <unit>: <question>（推奨: <label>、後戻り: 中）→ <link>」。
  未回答のまま 24 時間たったら 1 回だけ再通知（SPEC §3.5 の「数時間単位」）。受信箱に `AttentionItem::Decision{id, path, question, recommended, needed_before, age}`。
- **上限**: 未回答の決定は計画あたり 8、木あたり 12（D3）。超える出力は計画なら検証で拒否、worker の出力なら超えた分を 1 件の「決定が多すぎる」決定に束ねる。

### D8. root 計画の承認の規則

- 計画の採用（`ExecutionPlanned`）は今どおり daemon の検証で決まる。**root の計画**（depth 1、/3）について、採用と同じトランザクションで
  `approval_required = has_decisions || has_review_human_stage || near_limits` を決定的に計算する。`near_limits` は、段階数・unit 数・子 task 数・
  見込みの leaf 数（leaf + 子 task × 既定 4）・木の run の見込みのどれかが上限 × `approval_near_limit_ratio` 以上。
- `approval_required` なら `Trigger::PlanGate`（Running → Blocked、reason `awaiting_plan_approval`、attempts を変えない）と
  `Event::PlanApprovalRequested{plan_id, reasons}`。受信箱の `AttentionItem::PlanApproval`（計画の木の見取り図・決定の一覧・上限の使用率）と通知
  （`NotificationKind::PlanApproval`）。操作は `POST /tasks/{id}/execution/plan-gate {action: approve | replan | withdraw, note}`（D2.4 と同じ形。replan は note 必須）。
  承認までは unit を 1 つも起こさない。**決定への回答は承認と別**（承認した後も、答えの無い決定に依存しない unit は進む）。
- そうでなければ承認を挟まずに進め、報告の流れ（ADR-0034）に「計画を採用して進めます: <段階の一覧>」を 1 件残す（Discord は鳴らさない）。
- 子 task の計画は承認を求めない（決定の要求は出せる）。root の replan の版にも同じ規則を当てる（replan で決定や上限の近さが生じたら承認を求める）。
- ADR-0074 D2 の途中確認（`pause_after` / `review: human`）は承認とは別に今どおり効く。

### D9. replan / repair の再帰と、人に届くもの・届かないもの

- **子の中の失敗は子が先に吸収する**: continuation・retry・repair・replan は各 task の中で今どおり（ADR-0072 D11 / D16 / D17）。
  repair には段階 / task の許可範囲と範囲外差分の check を渡し、範囲外が原因の失敗は直さず `plan_issue` で上げる（ADR-0074 付記 2026-10-02）。
- **子が `failed` になったら親が吸収する**: 親の unit は `failed` → 親の replan（ADR-0072 D17 の起点 1。起こした理由は「子 task <題名> が失敗: <分類と理由>」、
  planner の入力に子の最後の checkpoint の要約と最終レビューの不合格の理由を足す）。親の planner は子をやり直す（新しい key の task unit、目的を直して）・
  分ける・落とす、のどれかを新しい版で出す。子の done の成果（ブランチ）は捨てない。
- **予算は subtree ごと**: 節点の `max_replans` 等に加えて木の `max_tree_replans` / `max_tree_runs` / `max_tree_leaves`。**人に届くのは上限を超えたときだけ**で、
  そのときは超えた節点の path を持つ `kind: limit` の決定の要求（D3）。`WorkerQuestion` による「分割し直す / 中止」の自由文の質問（ADR-0072 D12）は、
  木の節点では構造化した決定の要求に置き換える。
- **plan/3 の計画が 2 回不正だったとき**は atomic に倒さない（ADR-0072 D14 の倒し方を /3 では採らない。倒すと「分けると決めた仕事が黙って 1 run に潰れる」）。
  `kind: plan_invalid` の決定の要求（選択肢: 人が計画を書く〈`PUT /tasks/{id}/execution-plan`〉/ atomic で試す / 取り下げ）。/1・/2 は今どおり。
- **基盤の失敗は質問にしない**: supply / infra / lease の失効は `Requeue` / `InfraRequeue`（ADR-0010 / 0070）で自動回復する。子 task が基盤の分類
  （`classify_task_failure` の class が infra / supply）で `failed` になったら、親は replan ではなく**子を 1 回だけ複製して再試行**（`task_ops::retry`、
  `max_child_infra_retries = 1`）。それでも失敗したら**障害通知**（`TaskFailed` を基盤の分類で、報告は悪い知らせ `BadNews`）を出し、unit は `blocked(infra)`
  （GUI の「再試行」だけを出す。決定の要求にはしない）。T3 の「Qwen 不達が計画の失敗に見える」はこの経路になる。

### D10. 黙って止まらない（木の生存確認）

- 木の非終端の節点は、常に次のどれか 1 つに分類できなければならない: **走っている**（run・検査・統合が in-flight）/ **走れる**（次の tick で dispatch される）/
  **名指しの待ち**（子 task・決定・人の確認・承認・依存先・基盤の回復のどれかを、対象の id 付きで待つ）。純粋関数 `task_core::tree::liveness(&TreeSnapshot) -> Vec<NodeLiveness>`。
- どれにも当たらない節点が `stall_secs`（既定 600 秒）続いたら `Event::StallDetected{task_id, detail}` と障害通知（`BadNews`、基盤の扱い）を出し、GUI の
  節点に「理由なく止まっています」を出す。F5-fix7 の 20 分の無音（準備の失敗が ready に見えた）、plan/2 の「子待ちの ready」、T3 の計画 run の失敗の後に
  何も起きない、を同じ網で捕まえる。判定は決定的（store の読み取りだけ）、LLM を使わない。

### D11. 報告と metrics の roll-up

- `task_core::tree_metrics::rollup(&TreeSnapshot) -> Vec<SubtreeMetrics>`（純粋関数、`runs` の索引と events から）。節点ごとに**自分と subtree の合計**:
  run 数（role ごと）、トークン、定価 `cost_usd` と `cost_usd_complete`、quota（アカウント × 窓の point と method。ADR-0074 D4）、壁時計（subtree の最初の
  dispatch から最後の終端まで、と実働時間）、leaf の done / total、子 task の done / total、未回答の決定、人を待った時間。
- API: `GET /tasks/{id}/tree`（節点・段階・unit・子を再帰で、roll-up 付き）。`GET /tasks/{id}/execution` の `metrics` は自分の分のまま（互換）。
  `GET /projects/{id}` は root task ごとの roll-up の和。`GET /metrics/execution?group_by=depth` を足す。
- **報告**（SPEC §3.5 の圧縮）: leaf の checkpoint → 段階の途中報告（ADR-0074 D2.3、機械的な束ね）→ 子 task の完了の要約（決定的な 1 段落。LLM なし）が
  親の段階の途中報告に入る → root の完了の報告が案件に上がる。通知は root の `done` / `failed`・決定・承認・障害だけ（子の完了・子の失敗〈親が吸収するもの〉は鳴らさない）。

### D12. CoS の指針

- **1 つの依頼は 1 つの `create_task`**（root task）。大きさ・段階の数の判断を CoS はしない（gate と planner の仕事）。依頼の範囲を狭めない:
  人が「Phase 1〜4」と言ったら、目的と受け入れ条件に Phase 1〜4 のすべてを書く。人が段階を名指ししたときだけ、その名前と範囲を任意の
  `stages_hint: [{"title": "Phase 1", "scope": "…"}]` にそのまま写す（planner への入力。構造の強制ではない）。
- 互いに独立な依頼（「A を直して、ついでに無関係な B も」）は root task を 2 つ（依存は書けない）。一方が他方に依存するなら 1 つの root task にまとめる
  （依存は木の中にだけある。人の決定 5）。
- `execution: compound` のヒントは CoS の指示から消す（CoS は大きさを判断しない。欄は互換のため読むが、プロンプトでは求めない）。`pause_after` は
  人が段階ごとの確認を頼んだときだけ写す。
- `project` は既存の案件（方向）から選ぶ。`propose_project` は人が新しい方向を名指ししたときだけ。**`add_milestone` は廃止**（action の検証で
  「途中目標は root task の段階で表す（ADR-0079）」として落とし、人に理由が見える。ADR-0048 D3 の他の action は変えない）。
- RDC / console の経路（MCP `console_instruct` → CoS の対話 run → `actions`）は変えない。変わるのは preamble の文面（`actions_instructions` と秘書の対話の節）だけ。

### D13. 案件モデルの変更

**案件が持ち続けるもの**: `title`（方向）、`request`（方向の説明。F6 の編集のまま）、`slug`（K-1。知識の置き場 `projects/<slug>` と文書リポジトリ）、
`status` と中止・一時停止・アーカイブ（ADR-0044 D6。中止は root task の木ごと連鎖）、`project_repos`、`workspace`、組織の既定（担当の既定・profile の継承）、
常設の認可（`standing_rules`）、quota の枠（観測と表示だけ）、報告の集約、対話（秘書との案件の会話）。

**案件が失うもの**（API・GUI・CLI から外す。行は消さない）:

| 対象 | 扱い |
|---|---|
| `POST /projects/{id}/plan`（`mode: decompose` / `milestones` とも） | **410 Gone**（`{"detail": "ADR-0079: 案件は計画を持たない。root task を作る"}`）。`task_ops::project_plan::{start, start_milestones, propose, propose_delta}` を外す |
| `POST /projects/{id}/project-plan/{version}/decide` と `celerisctl projects plan approve / reject` | 410 / サブコマンド削除 |
| `POST /projects/{id}/milestones`、`PATCH /milestones/{id}`、`POST /milestones/{id}/{cancel,pause,resume}` | 410（`GET` は履歴として残す） |
| `PATCH /projects/{id} {auto_advance}` | 422（列 `projects.auto_advance` は残し読まない） |
| `task_ops::add` の案件直下の task への途中目標の自動作成（ADR-0074 D3.8）と `is_milestone_task` | やめる。述語は `is_root_task`（案件直下・execute・対話でも support でもない）に改名 |
| 途中目標の Go（`milestones_awaiting_go_locked`、ADR-0074 D3.2）・dispatch での `in_progress` / 自動 `reached`（ADR-0077）・途中目標の判定 run（ADR-0038 の `milestone_review::schedule`）・`MilestoneReady` 通知 | やめる（本番に `plan_key` のある途中目標は 0 行なので Go の判定が効いている行は無い）。root の `done` は `TaskReady` で鳴る |
| GUI: 案件ページの DAG・「案件計画を提案させる」「計画を見直す」「この方針で進める」・途中目標カードの作成 / 判定 | 外す。案件ページは root task の一覧（並列、roll-up 付き）と「root task を作る」（`POST /tasks` + `project_id`）と秘書との対話 |
| `kind = plan` の案件の分解 task（ADR-0028 / ADR-0033 D4） | 新しく作らない。既存の行・子はそのまま読める |

**既存の行の扱い**（migration は行を書き換えない。凍結）:
- 途中目標の行（本番 25 行）は状態のまま凍結し、GUI の案件ページの下に「以前の途中目標（読み取り専用）」として出す。`tasks.milestone_id` は履歴として残す。
  paused の途中目標に属する task の dispatch 抑止（ADR-0044 D6）は既存の行に対してだけ残す（新しく paused にする入口は無い）。
- **既存の「マイルストーン Task」（案件直下の task）は普通の root task になる**（合成の root は作らない。互いに依存しないものが大半で、並列に付く root task の
  定義にそのまま合う）。例外は人が木にまとめたいもの（browser・BenchFS）で、それは R5b で root task を作って**採用**（adopt、D15）する。
- ADR-0074 D3.7 の plan/2 の `children` で作られた子（本番 5 件）はそのまま（親の plan/2 の `child:<key>` 待ちで動く）。

### D14. GUI

- **task の木**（task 詳細の新しいタブ「木」と、root task の概要）: 節点 = task（root / 子）、段階ごとにまとめ、leaf は折りたたんだ行。節点に状態・ExecutionPhase
  （`awaiting_children` / `awaiting_plan_approval` / `awaiting_human` を含む）・leaf の done / total・未回答の決定・roll-up（run・quota・定価・壁時計）・
  止まっている理由（D10 の分類）。子を選ぶとその task の詳細へ。モバイル幅は深さで字下げした縦の一覧（ADR-0055、`mobile-audit` 違反 0）。
- **決定の受信箱**: 受信箱に「決定」の節。path のパンくず（「browser capability › Phase 2 › P2-B」）、問い、選択肢（推奨に印）、後戻りの大きさ、待っている unit、
  経過時間。その場で答える（note 任意）。root 計画の承認（D8）も同じ受信箱に「計画の承認」として出す。
- **案件ページ**: root task の一覧（状態・roll-up・未回答の決定の数）、「root task を作る」、秘書との対話、以前の途中目標（読み取り専用）。DAG は出さない。
- **語**: 「配送」→「成果の取り込み」（D6）。「途中目標」は新しい画面では使わず「段階」。
- 表示の判定は GUI の純粋関数（`~/lib/tree.ts`）、押せるかどうかは celeris が決める（409 / 422 の文言を出す。F6 の P7 と同じ流儀）。

### D15. 後方互換

- `tree` を持たない既存の task は深さ 1 の節点として扱う（`root_id` は NULL のまま。埋め戻さない）。/1・/2 の計画・既存の WU（すべて leaf）・委譲の子・
  plan/2 の children は今と同じに走る。`[execution.tree] enabled = false`（既定）では挙動が 1 バイトも変わらない（新しい API は 404 ではなく空を返す）。
- **採用（adopt）**: 既存の task を木の子として取り込む入口 `POST /tasks/{root}/tree/adopt {task_id, stage, unit_key}`（管理系）と `celerisctl tree adopt`。
  条件: 対象は同じ案件、祖先ではない、他の木に属さない、root の計画にその unit が kind task で `adopt: <task_id>` として書かれている。対象が終端（`done`）なら
  unit は `done`、成果が既に main か親ブランチに入っていれば（`merge-base --is-ancestor`）統合は飛ばす（ADR-0074 D1.4 の冪等の規則）。対象の `parent_id` が
  NULL なら親を書き、NULL でなければ（BenchFS の `kind = plan` の子）`parent_id` は書き換えずに unit の `child_task_id` だけで結ぶ（履歴を変えない）。
  `Event::ChildAdopted` を root に残す。
- API / GUI は追加（`Task.tree`、`TaskDetail.tree`、`GET /tasks/{id}/tree`、`/decisions`、`plan-gate`）と D13 の削除（410 / 422）。`api-v1.schema.json` /
  `event.schema.json` / `execution-plan.schema.json` を再生成し、`decision.schema.json` を足す。
- migration 0031（`SCHEMA_VERSION` 30 → 31）: `ALTER TABLE tasks ADD COLUMN root_id TEXT`（+ 索引）、`ALTER TABLE work_units ADD COLUMN child_task_id TEXT`、
  `ALTER TABLE work_units ADD COLUMN needs_decisions_json TEXT NOT NULL DEFAULT '[]'`、`CREATE TABLE decisions …`。すべて events の派生（replay で作り直せる）。
  `SchemaTooNew` の規則どおり旧いバイナリは 30 を開けない。ロールバックは ADR-0040 D2。

### D16. 安全と上限

- **daemon と store に LLM を入れない**（DESIGN 原則 1、CLAUDE.md）: gate・unit の gate・計画の検証・子 task の生成・状態の写し・統合・承認の要否・決定の待ち・
  生存確認・roll-up はすべて決定的な関数と store の読み書き。LLM は planner / worker / reviewer / 秘書の対話 run だけ。
- **循環と暴走の拒否**: unit の依存はトポロジカルソートで循環を拒否。子を作れるのは親の計画の unit からだけで、子は祖先を unit に持てない（採用の検証も同じ）。
  深さは作るときに `root_id` の鎖で数えて `max_depth` を超えたら作らない。同じ unit key の子の作り直しは replan の新しい key を通す（`max_tree_replans` に数える）。
- **費用の上限は木ごと**（`max_tree_runs` / `max_tree_tokens`、D3）。超えたら止めて聞く。dispatch の選択には使わない。
- 子 task の remote / cluster の検証（ADR-0062 D5）、部をまたぐ認可（ADR-0033 / ADR-0074 F4b）、human の acceptance の成果物の参照（ADR-0067 D2）は、
  CoS の `create_task` と同じ検証を子の生成にも通す（抜け道を作らない）。

### D17. SPEC / DESIGN との関係（SPEC.md・DESIGN.md は編集しない）

- SPEC §3.3「案件と、仕事の木（DAG）」: 仕事の木 = **root task の木**。案件の中の依存は root task の中にだけあり、案件の最上段は並列の root task になる。
  §2.3「種々の仕事に分解され、実行される」「どの粒度にも口を出す」= 木のどの節点にもコメント（ADR-0044 D2）・決定・replan ができる。
- SPEC §7「途中目標は予め大まかに決めておいて、適宜再設計する」「途中目標の達成ごとに判定」= root task の段階（`review: human`）と replan。
- SPEC §3.5 / §5「通知は数時間単位」: 鳴るのは root の完了・失敗、決定、承認、障害だけ（D11）。
- **SPEC への提案**（人が判断する。本 ADR は SPEC を変えない）: §3.3 に「案件はごく粗い方向と常設の文脈。仕事の木は案件の中の root task ごとにあり、
  依存はその中にだけある」を、§7 に「途中目標 = root task の段階。人の確認を求める段階だけ止まる」を 1 文ずつ足す。
- DESIGN §5.6（計画が不正なら 1 回だけ再試行、それでも不正なら failed）: /3 では failed でも atomic でもなく決定の要求（D9）。PROGRESS の「提案」に注記を置く。

## 4. 置き換える既存の決定

| ADR | 決定 | 本 ADR での扱い |
|---|---|---|
| ADR-0072 | D14「入れ子の計画は禁止（固定 2 層）」、D18 `max_planning_depth = 1（固定）` | **置き換え**: 子 task を通した再帰、`max_depth = 3`（D1・D3） |
| ADR-0072 | D14「不正な計画は 1 回再試行、それでも不正なら atomic に倒す」 | /3 では**置き換え**（決定の要求、D9）。/1・/2 は維持 |
| ADR-0072 | D13「Task の最初の dispatch で 1 回」 | 各節点で 1 回（子も）、深さで閾値を上げる、木では shadow でも採用（D4）。規則表は維持 |
| ADR-0072 | D22（子 Task は Plan / 委譲だけ、委譲を使う Task は atomic）、D24 | **置き換え**: 子を作る入口は計画の kind task の unit。木の節点では委譲を使わない（D4） |
| ADR-0072 | D2（WorkUnit を子 Task にしない） | leaf について**維持**。子 task にする条件を D4 で明示 |
| ADR-0072 | D12 の「分割し直す / 中止」の自由文の質問 | 木の節点では構造化した決定の要求（D9） |
| ADR-0074 | §2「3 層に固定」、D3.1〜D3.8（案件計画・マイルストーン Task・Go・`auto_advance`・案件 replan・案件ページの DAG・children・互換）、§4 の案件計画の行、§6 R15 の「大きすぎれば children」 | **廃止・置き換え**（D1・D2・D13）。D3.7 の children は /2 の互換としてだけ残る |
| ADR-0074 | D1（工程・統合 WU・鍵 (task, WU)）、D2（途中確認） | **維持し再帰の各段で使う**（統合は子のブランチも merge、D5・D6） |
| ADR-0077 | 途中目標の dispatch での `in_progress`、`auto_advance` の自動 `reached` | **廃止**（D13） |
| ADR-0044 | D1 の `milestone_id` の指定・「途中目標カードにタスクを追加」、D6 の途中目標の中止・一時停止（3 階層） | 新しい途中目標は作らない。中止・一時停止は task の subtree と案件の 2 階層に（D13、R5a） |
| ADR-0048 | D3 の `add_milestone`、`create_task` の目安（1 時間以内なら 1 つ、儀式なら途中目標） | **置き換え**（D12） |
| ADR-0038 | 途中目標の判定の対話（ok / 議論 / ng） | 新しい仕事では段階の `review: human`（続ける / replan / 取り下げ）に移る。既存の行は凍結（D5・D13） |
| ADR-0062 | D5（`create_task` と plan.json の remote の検証） | **維持**し、子 task の生成にも当てる（D4・D16） |
| ADR-0016 | D2 の `max_tree_depth = 5` / `max_tree_runs = 100` | 木の節点では D3 の `max_depth` / `max_tree_runs` が効く（委譲の上限は木でない task の委譲にだけ残る） |

## 5. 今日の事象との対応

| 起きたこと | 何が防ぐか |
|---|---|
| CoS が「Phase 1〜4」を「設計 + Phase 1 MVP」の 1 task に狭めた（T1） | D12: 1 依頼 = 1 root task、CoS は範囲を狭めず大きさを判断しない、人が名指しした段階は `stages_hint` に写す。D4: 大きさは root の gate と planner が決め、Phase は root の段階になる。`add_milestone` という第 2 の選択肢を消す |
| 実行の工程（adopt / harden / ship）と製品の Phase が同じ「phase」に混ざった（T2） | D1・D2: 段階は 1 種類で、製品の Phase は root の段階、実行の工程は子 task の中の段階。深さが違うので混ざらない |
| Phase 2〜4 と H1〜H7 が設計の成果物の表に落ちて行き場が無かった（T2） | D2: planner は kind task の unit と `decisions` を計画に書ける。D7: 決定は path 付きで受信箱と Discord に出て、答えが依存する unit の目的に入る。D8: 決定を含む root 計画は人が承認する |
| 案件計画が一度も使われず、案件が粗い入れ物になっていた（T3・T4） | D13: 案件計画を廃止し、案件は方向と常設の文脈だけと定義し直す（実態に定義を合わせる）。途中目標の 1:1 の自動作成をやめる |
| 最終レビュー中に main が進んで merge_base の repair と replan が要った（T5） | D6: 子は親のブランチに取り込み、親のブランチは段階の途中で動かない。main と比べるのは root だけ |
| 依存 WU の準備の失敗が 20 分無音、案件計画 run の基盤の失敗の後に何も起きない（T3・T5） | D10: 木の生存確認（走っている / 走れる / 名指しの待ち のどれでもなければ障害通知）。D9: 基盤の失敗は自動回復し、回復できなければ障害通知で、質問にしない。D5: 子待ちの親に `awaiting_children` の理由を出す |

## 6. 採らない（代替案と却下の理由）

- **R1: 案件と task の間に「取り組み」「計画」などの専用の中間層を足す**。人の決定 1。層ごとに状態・承認・報告・GUI が要り、今日の「案件計画が使われない」の再演になる。
- **R2: WorkUnit に計画を持たせて再帰する（leaf の再分割）**。worktree・レビュー・取り込みを WU ごとに持たせることになり ADR-0072 R1 に戻る。再帰は task で行う。
- **R3: 子 task も main に直接取り込む**。子ごとに main と比べて merge-base がずれ、兄弟の成果が main 経由でしか見えない。人の決定 4。
- **R4: 上限を超えた unit を leaf として走らせる / atomic に倒す**。黙って範囲が縮む（T1 の形）。人の決定 2。
- **R5: 決定点を `approvals` に入れる**。approvals は「今回だけ / 今後ずっと」の認可（SPEC §3.6）で、選択肢・推奨・後戻りの大きさ・待つ unit を持たない。
- **R6: 決定を `QuestionRaised`（自由文の質問）で出す**。task 全体を止める。答えの無い決定が関係の無い unit を止めないこと（人の決定 3）が満たせない。
- **R7: CoS に大きさを判断させて複数の task / 途中目標に分けさせる**。T1 の原因そのもの。判断は決定的な gate と task-local の planner に置く（ADR-0072 R5 と同じ理由）。
- **R8: 既存のマイルストーン Task を合成の root の下にまとめる**。互いに独立なものが大半で、合成の root は目的も受け入れ条件も持てない。木にしたいものだけを人が採用する（D13・D15）。
- **R9: `max_depth` を大きくする（委譲の 5 に揃える）**。深い木は人が見て方針の異常に気づけない（SPEC §3.3）。3 で足りない依頼は決定の要求で人に見せる。
- **R10: 子待ちの親を `Blocked` にする**。受信箱が「人が何かすべき」で埋まる。`Ready` + 導出の `awaiting_children` と生存確認で足りる（D5・D10）。
- **R11: 費用の上限を金額・quota で持ち dispatch を変える**。予算管理は別プロジェクト（CLAUDE.md、ADR-0074 R12）。

## 7. 実装計画（R1a〜R5b）

各 Phase の完了時に `cargo fmt --all -- --check` / `cargo test --workspace` / `cargo clippy --workspace --all-targets -- -D warnings` を通す。GUI を触る Phase は
`pnpm typecheck` / `lint` / `test` / `gen:types` の差分ゼロ / `mobile-audit` 違反 0 / `pnpm build`。テストは偽のアダプタ・一時ディレクトリの git・スタブの CLI
だけで、外部ネットワークに出ない。**1 Phase = 1 セッション**に収まる大きさにする（人の常設の規則）。`[execution.tree] enabled` は R5b まで既定 `false`。

| Phase | 範囲 | 大きさ | 依存 |
|---|---|---|---|
| R1a | plan/3 の型と検証（純粋関数）、`Task.tree`、migration 0031、新しい Event、`[execution.tree]` の設定 | M | — |
| R1b | daemon: unit から子 task を作る、子の状態の写し、段階の完了（子を含む）、`awaiting_children`、subtree の中止の連鎖、木での委譲の禁止 | M | R1a |
| R1c | 親ブランチへの取り込み: 子の基点、統合 WU が子のブランチを merge、子の最終レビューの基点、子の取り込み（配送）の抑止、root だけ main | M | R1b |
| R2a | 再帰の gate: 深さの閾値、木では shadow でも採用、unit の gate（上げる / 下げる / 決定）と不一致の記録、木の上限と超過の決定の要求 | M | R1b |
| R2b | planner のプロンプト（深さ・残りの深さ・leaf の基準・/3・木の残りの上限）、/3 の不正 2 回で決定の要求、子の失敗 → 親の replan、子の基盤の失敗の再試行と障害通知 | M | R2a |
| R3a | 決定の要求: 回答 API・MCP・revise、答え → 待つ unit と目的への注入、worker の `decisions`、受信箱、Discord 通知（束ね・再通知） | M | R1a、R2a |
| R3b | root 計画の承認の規則（`PlanGate`・plan-gate API・通知）、木の生存確認（`StallDetected`・障害通知）、子の完了・失敗の通知の抑止 | M | R3a |
| R4a | API: `GET /tasks/{id}/tree`・roll-up の純粋関数・`GET /projects/{id}` の和・`metrics/execution?group_by=depth`・報告の束ね（子の要約） | S〜M | R1c、R3a |
| R4b | GUI: 木のタブ、決定と承認の受信箱、案件ページ（root の一覧）、語（配送 → 成果の取り込み）、モバイル | M | R4a、R3b |
| R5a | 案件モデル: project-plan API・GUI・celerisctl の削除（410 / 422）、途中目標の自動作成と Go / ADR-0077 / 判定 run の停止、`is_root_task`、subtree の一時停止、CoS の preamble（D12）と `add_milestone` の廃止 | M | R1b（CoS 文面は R2b の後） |
| R5b | 本番の移行と dogfood: `tree adopt`、browser の root（Phase 1 = 既存の done task を採用、Phase 2〜4 = 子 task、H1〜H7 = 決定）、BenchFS の root（「国際会議フルペーパー化」、止まっている framing を決定に）、`enabled = true`、Phase 2 の子を 1 本通す | M（実機） | すべて |

### R1a: plan/3 とデータモデル（migration 0031）

- **範囲**: `task_core::execution_plan` に `celeris.execution-plan/3`（`stages` / `units` / `decisions`、`WorkUnitKind::Task`、leaf の基準の検証、kind task の
  必須欄と禁止欄、`child:` / `children` の拒否、決定の形と上限）。`task_core::tree`（`TreeInfo`、`TreeLimits`、深さの計算）、`task_core::decision`（型と検証）。
  `Task.tree`（serde(default)）。Event: `ChildTaskCreated` / `ChildAdopted` / `UnitGateOverridden` / `DecisionRequested` / `DecisionAnswered` / `DecisionWithdrawn` /
  `PlanApprovalRequested` / `StallDetected`（型と replay の読みだけ。発行は後の Phase）。migration 0031。`[execution.tree]` の設定（R5b まで `enabled = false`）。
  schema の再生成。
- **受け入れ条件**:
  - (a) /3 の fixture が通り、/1・/2 の既存 fixture の検証結果と出力 JSON が変わらない（`plan_v1_and_v2_fixtures_are_byte_identical`）。
  - (b) 拒否: leaf に `checks` が無い / `context.repo` が 2 / kind task に `checks` / kind task に `acceptance` 無し / `child:` 依存 / `children` / 循環 / 未知の
    `needed_before` / `needs_decisions` が未知の key / 段階あたり 7 unit / 決定 9 件（`rejects_*` のテスト 10 本）。
  - (c) `enabled = false` で /3 は `TreeDisabled` で拒否される（`v3_is_rejected_when_tree_is_disabled`）。
  - (d) migration 0031 が 30 の DB に当たり、`rebuild_work_units_and_runs` と `decisions` の再構築で events から同じ行ができる（`replay_rebuilds_decisions_and_child_links`）。
  - (e) `event.schema.json` / `execution-plan.schema.json` / `decision.schema.json` の一致テスト。
- **テスト**: 上記。**触るファイル**: `crates/task-core/src/{execution_plan.rs, tree.rs(新), decision.rs(新), model.rs, event.rs, store.rs}`、`crates/task-core/migrations/0031_task_tree.sql`、
  `crates/celeris/src/config.rs`、`docs/protocol/*.schema.json`。

### R1b: 子 task の生成と段階の完了

- **範囲**: dispatcher の WU の段で kind task の unit を扱う: ready になったら子 task を作る（D4 (4) の 1 トランザクション）、子の状態を unit に写す（D4 (5)）、
  段階の完了の条件に子を含める（統合は R1c まで「子の done で完了」の仮の規則、R1c で merge に置き換える）、親の `Skip` と `ExecutionPhase::AwaitingChildren`、
  `max_parallel_child_tasks`、root の中止で subtree を連鎖して中止（worktree とブランチの削除は ADR-0043 D2）、木の節点の run に `available_genres` を渡さない。
- **受け入れ条件**:
  - (a) 偽の planner が /3（leaf 1 + task 1）を出すと、leaf が走り、task の unit が ready で子 task（`parent_id`・`tree.depth = 2`・`root_id`・`labels: child-<key>`・
    `status: ready`・親の repos / workspace を継ぐ）が 1 トランザクションで作られる（`v3_task_unit_creates_child_when_ready`）。
  - (b) 依存・`needs_decisions` が満たされるまで子は作られない（`child_waits_for_dependencies_and_decisions`）。
  - (c) 子が done → unit done、子が failed → unit failed、子が cancelled → unit cancelled（`unit_mirrors_child_status`）。
  - (d) 親が子だけを待つ間は `Ready` のまま dispatch されず、`GET /tasks/{id}/execution` の phase が `awaiting_children`（`parent_waits_without_lease`）。
  - (e) root の Cancel で子・孫の非終端 task が `cancelled`（reason `parent_cancelled`）になり、走っている run が止まる（`cancel_cascades_to_subtree`）。
  - (f) 木の節点の run の `RunContext.available_genres` が空（`tree_runs_cannot_delegate`）。
  - (g) `enabled = false` と /2 の children の既存テストが変わらない。
- **触るファイル**: `crates/task-dispatch/src/dispatcher.rs`（WU の段）、`crates/task-ops/src/{tree.rs(新), add.rs, cancel.rs}`、`crates/task-core/src/execution.rs`（phase）。

### R1c: 親ブランチへの取り込み

- **範囲**: 子の `base_commit` の決定（段階の基点、同じ段階の依存は依存先の HEAD。`dependency_base` を子のブランチに広げる）、`worktree_base` の木の子の分岐、
  統合 WU が `celeris/<child_id>` を merge（冪等、既に入っていれば飛ばす）、子の最終レビューの差分の基点と merge-base の相手を親のブランチに、子の `deliveries`・
  intake の抑止、子の worktree の後片付け、`TaskReady` を root だけに。
- **受け入れ条件**:
  - (a) 一時 git で: 段階 S に leaf a と子 c。c のブランチは S の基点から切られ、`integrate-S` が a と c を親ブランチに merge し、`PhaseIntegrated.merged` に c と commit が残る（`integration_merges_child_task_branch`）。
  - (b) 同じ段階で c に依存する leaf は c の HEAD から切られる（`same_stage_dependency_on_child_bases_on_child_head`）。
  - (c) 子の最終レビュー中に main が進んでも子の merge-base の検査は落ちない（親ブランチと比べる）（`child_review_ignores_main_moving`）。
  - (d) 子の done で `deliveries` の行も取り込みの通知も作られず、root の done だけが ADR-0051 の取り込みに進む（`only_root_delivers_to_main`）。
  - (e) 採用した done の子の成果が既に main にあるとき統合は merge を飛ばす（`adopted_child_already_in_base_is_skipped`）。
- **触るファイル**: `crates/task-dispatch/src/{integration.rs, dispatcher.rs}`、`crates/celeris/src/delivery.rs`、`crates/task-worker/src/review.rs`（基点）、`crates/celeris/src/notify.rs`。

### R2a: 再帰の gate と木の上限

- **範囲**: `execution_gate::decide` に深さの閾値、木の節点で shadow を採用に、`task_core::tree::unit_gate` と採用時の適用（上げる / 下げる / 決定）、
  `UnitGateOverridden`、木の上限（`max_tree_leaves` / `max_tree_runs` / `max_tree_replans` / `max_tree_tokens`）の決定的な数え上げ、超過で `kind: limit` の決定の要求と
  その節点の新しい run の停止（兄弟は続く）。
- **受け入れ条件**:
  - (a) 深さ 2 の子の閾値が 7 になり、score 6 の子は atomic、score 7 は compound（`gate_threshold_rises_with_depth`）。
  - (b) `gate = "shadow"` でも木の子の compound は planner に進み、root の compound（規則表）は shadow のまま記録だけ（`tree_nodes_adopt_gate_even_in_shadow`）。
  - (c) unit の gate の表（D4 (3)）の 7 行がそれぞれ期待どおり（`unit_gate_table`）。深さ 2 の compound の leaf は決定の要求になり、他の unit は進む（`leaf_too_large_at_max_depth_raises_decision`）。
  - (d) `max_tree_runs` を超えた subtree は新しい run を起こさず `kind: limit` の決定が 1 件出る。兄弟の subtree は走る（`tree_limit_breach_stops_only_that_subtree`）。
  - (e) 回答「今回だけ上げる」で同じ subtree が続きから走る（`limit_raise_answer_resumes_subtree`）。
- **触るファイル**: `crates/task-core/src/{execution_gate.rs, tree.rs}`、`crates/task-dispatch/src/dispatcher.rs`。

### R2b: planner と replan の再帰

- **範囲**: planner のプロンプト（/3 の形、深さ・残りの深さ・leaf の基準・木の残りの上限・祖先の path・`stages_hint`）と検証の上限の共有（F5-fix3 と同じ 1 か所）、
  /3 の計画が 2 回不正なら `kind: plan_invalid` の決定、子の failed（work）→ 親の replan（理由と子の要約を planner の入力に）、子の failed（infra / supply）→ 子を 1 回複製して再試行、
  それでも失敗なら障害通知と unit `blocked(infra)`。
- **受け入れ条件**:
  - (a) プロンプトのスナップショットに深さ・残りの深さ・leaf の基準・上限が出て、`remaining_depth = 0` では kind task を書くなと出る（`planner_prompt_carries_depth_and_leaf_criteria`）。
  - (b) 偽の planner が 2 回不正な /3 を出すと atomic に倒れず `plan_invalid` の決定が出る。/2 は従来どおり atomic に倒れる（`v3_invalid_plan_asks_instead_of_atomic`）。
  - (c) 子が work で failed → 親の planner（replan）が起き、その入力に子の失敗の要約がある。新しい版の子が作られ、元の子のブランチは残る（`child_failure_triggers_parent_replan`）。
  - (d) 子が infra で failed → 1 回だけ複製され、2 回目の失敗で `TaskFailed`（基盤の分類）と unit `blocked(infra)`、決定の要求は作られない（`child_infra_failure_is_not_a_question`）。
- **触るファイル**: `crates/task-worker/src/claude_code.rs`（planner のプロンプト）、`crates/task-dispatch/src/dispatcher.rs`、`crates/task-ops/src/retry.rs`。

### R3a: 決定の要求の流れ

- **範囲**: `POST /decisions/{id}/answer`・`revise`・`GET /decisions?status=&root=`、MCP `decision_answer`（`tasks:interact`）、worker の `result.json` / `checkpoint.json` の
  `decisions`（`needed_before: self` はその unit を blocked）、回答 → 待つ unit の ready と objective / 前置きへの固定の書式での注入、受信箱の `AttentionItem::Decision`、
  `NotificationKind::DecisionRequested`（束ね・24 時間後の再通知 1 回）。
- **受け入れ条件**:
  - (a) 計画の決定 2 件（h1 は p2-b、h2 は stage:phase-2）で、決定に依存しない unit は走り、p2-b と phase-2 は待つ（`unanswered_decision_blocks_only_dependents`）。
  - (b) 回答で p2-b が ready になり、作られた子の objective の末尾に固定の書式で回答が入る（`answer_flows_into_child_objective`）。leaf では前置きの「人の決定」節に入る。
  - (c) worker の `decisions` が path 付きで記録され、`self` だけがその unit を止める（`worker_declared_decisions`）。
  - (d) 計画の採用で出た 3 件は通知 1 通に束ねられ、Discord への送信本文に path と推奨がある（偽の webhook。`decisions_are_notified_once_per_plan`）。
  - (e) API: トークン無し 401、無い id 404、回答済み 409、未知の option 422。MCP の scope 違反 403。
- **触るファイル**: `crates/task-api/src/{decisions.rs(新), inbox.rs}`、`crates/celeris-mcp/src/*`、`crates/task-ops/src/decision.rs(新)`、`crates/task-worker/src/{result_report.rs, preamble.rs}`、
  `crates/task-core/src/notify.rs`、`crates/celeris/src/notify.rs`。

### R3b: root 計画の承認と生存確認

- **範囲**: `approval_required` の計算（D8）、`Trigger::PlanGate` と `PhaseResume` の再利用、`POST /tasks/{id}/execution/plan-gate`、`AttentionItem::PlanApproval`、
  `NotificationKind::PlanApproval`、承認不要のときの報告 1 件、`task_core::tree::liveness` と `StallDetected`・障害通知、子の完了・子の失敗（親が吸収するもの）の通知の抑止。
- **受け入れ条件**:
  - (a) 決定を含む root の /3 は `awaiting_plan_approval` で止まり、approve で unit が起き、replan（note）で planner、withdraw で Cancel（`root_plan_with_decisions_needs_approval`）。
  - (b) 決定も `review: human` も無く上限の 0.8 未満の root の /3 は承認なしで進み、報告が 1 件だけ残る（`small_root_plan_proceeds_with_notice`）。子の計画は決定を含んでも承認を求めない。
  - (c) 生存確認: 準備の失敗を繰り返す unit・子待ちで子が消えた親・計画 run が基盤の失敗で終わった後に何も起きない task を、偽の時計で 600 秒後に `StallDetected` と
    障害通知 1 件にする。名指しの待ち（決定・承認・子）は検出しない（`liveness_flags_only_unexplained_stalls`）。
  - (d) 子の done・親が replan で吸収した子の failed では通知が鳴らない（`child_events_do_not_notify`）。
- **触るファイル**: `crates/task-core/src/{transition.rs, tree.rs, notify.rs}`、`crates/task-dispatch/src/dispatcher.rs`、`crates/task-api/src/execution.rs`、`crates/celeris/src/notify.rs`。

### R4a: 木と roll-up の API

- **範囲**: `task_core::tree_metrics::rollup`、`GET /tasks/{id}/tree`、`TaskDetail.tree`、`GET /projects/{id}` の root ごとの和、`GET /metrics/execution?group_by=depth`、
  段階の途中報告への子の要約の行。
- **受け入れ条件**:
  - (a) 3 段の fixture で、各節点の subtree の run・トークン・定価（`cost_usd_complete` の伝播）・quota・壁時計・leaf の done / total・未回答の決定が手計算と一致（`rollup_matches_hand_computed_fixture`）。
  - (b) `GET /tasks/{id}/tree` が木を返し、`enabled = false` の旧い task は 1 節点の木（`legacy_task_is_a_single_node_tree`）。
  - (c) 途中報告に子の要約の行があり、16 KiB の切り詰め（SD-3 の実装）を通る。
  - (d) `api-v1.schema.json` の差分が追加だけ。
- **触るファイル**: `crates/task-core/src/tree_metrics.rs(新)`、`crates/task-api/src/{execution.rs, types.rs, projects.rs}`、`crates/task-ops/src/phase_report.rs`。

### R4b: GUI

- **範囲**: task 詳細の「木」タブ、root の概要の木の要約、受信箱の「決定」「計画の承認」、案件ページ（root の一覧・「root task を作る」・以前の途中目標）、
  「配送」→「成果の取り込み」、`~/lib/tree.ts`、モバイル。
- **受け入れ条件**:
  - (a) `tree.ts` の単体テスト（止まっている理由の文言、パンくず、押せるボタンの出し分け）。
  - (b) 画面のテスト: 決定に答えると API に `option` と `note` が送られ、409 / 422 の文言が出る。計画の承認の 3 ボタン。
  - (c) `gen:types` の差分ゼロ（2 回）、`mobile-audit` 違反 0、`pnpm build`。
  - (d) GUI に「配送」の語が残らない（`help.tsx` を含む。テストで grep）。
- **触るファイル**: `gui/app/routes/{tasks.$id.tsx, projects.$id.tsx, inbox*.tsx, help.tsx}`、`gui/app/lib/tree.ts(新)`、`gui/app/components/*`。

### R5a: 案件モデルの変更と CoS の指針

- **範囲**: D13 の削除（410 / 422、`task_ops::project_plan` の撤去、celerisctl の `projects plan`、GUI の案件計画の入口と DAG）、`task_ops::add` の途中目標の自動作成の停止と
  `is_root_task`、途中目標の Go・ADR-0077・判定 run・`MilestoneReady` の停止、subtree の `POST /tasks/{id}/pause|resume`（root の木ごと、`ready_tasks` が `root_id` の一時停止を見る）、
  CoS の preamble（D12）、`add_milestone` を検証で落とす、`stages_hint` を `create_task` に足す。
- **受け入れ条件**:
  - (a) 消した API がすべて 410 / 422 を返し、`GET /projects/{id}` と `GET /milestones` は読める（`project_plan_endpoints_are_gone`）。
  - (b) 案件直下に作った task に途中目標の行ができない。既存の途中目標の行は状態が変わらない（`no_milestone_rows_for_new_root_tasks`）。
  - (c) root の pause で子孫が dispatch されず、resume で戻る（`subtree_pause_stops_descendants`）。
  - (d) CoS の preamble のスナップショット: 1 依頼 = 1 `create_task`、範囲を狭めない、`stages_hint`、`add_milestone` と `execution: compound` の記述が無い。`add_milestone` の action は
    理由付きで落ち、人に見える（`add_milestone_is_retired`）。
  - (e) 既存の案件（Pluvio の 2 件）の GUI が壊れない（以前の途中目標が読み取り専用で出る）。
- **触るファイル**: `crates/task-api/src/{project_plan.rs, handlers.rs, lifecycle.rs}`、`crates/task-ops/src/{project_plan.rs, add.rs, actions.rs, milestone_review.rs}`、
  `crates/task-core/src/{store.rs(ready_tasks), console_action.rs}`、`crates/task-worker/src/preamble.rs`、`crates/celerisctl/src/*`、`gui/app/routes/projects.$id.tsx`。

### R5b: 本番の移行と dogfood

- **範囲**（本番の DB と設定を変えるので、**各手順の実行は人の Go の後**。エージェントは手順・計画の JSON・確認の SQL を用意し、人の指示で実行して証跡を残す）:
  1. release を昇格し、`[execution.tree] enabled = true`（idle のときに再起動。P-F-1 と同じ手順）。
  2. **browser**: root task「browser capability（Phase 1〜4）」を案件 agent-platform に作り、人（origin human）の /3 の計画を `PUT` する: 段階 phase-1〜4。phase-1 の unit p1 は
     `adopt: 01M3MFS5T52FXA63W4V10XGC4S`（done、成果は main 09a6b0c に取り込み済み → 統合は飛ばす）。phase-2〜4 はそれぞれ**1 つの子 task**（p2 / p3 / p4）にし、
     その目的に `phases-and-decisions.md` の P2-A〜C・P3-A〜C・P4-A〜C の表（依存・検査・現在の扱い）をそのまま写す。子の中の P2-A〜C は子の planner が
     leaf として作る（`max_depth = 3` なので孫 task は無い。leaf に収まらないものは D4 の決定の要求になる）。
     決定 h1〜h7 を `phases-and-decisions.md` の表から写す（`needed_before`: h1 → p2、h2 → p2、h3 → p2、h4 → p3、h5 → p3、h6 → p2、h7 → p4）。`review: human` は phase-2 の後。
     決定を含むので D8 の承認に出る。人が承認し、決定のうち答えられるものに答える。
  3. **BenchFS**: root task「国際会議フルペーパー化」を案件 BenchFS に作り、/3 の計画: 段階「棚卸しと関連研究」（既存の done の Phase0 / Phase1 の task を採用。`parent_id` は
     `kind = plan` の 01M35X04345ZNDM09VE6FT168Z のまま）、段階「framing の選択」（決定 `framing`: 選択肢は採用する task 01M35X86XTK84F97QW0CN5PGMR の framing 候補の成果物から、
     推奨はその成果物の推奨）、以後の段階（実験計画 → 実装 → 実験 → 執筆）は子 task（決定 `framing` に依存）。
  4. dogfood: browser の phase-2 の子を 1 本 done まで通す（子の gate・子の計画・leaf・親ブランチへの取り込み・決定の回答の注入・roll-up を実機で観測）。
  5. 途中目標の行・案件計画の GUI が本番で見えないこと、`POST /projects/{id}/plan` が 410 であることを確かめる。
- **受け入れ条件**:
  - (a) 本番の `GET /tasks/<browser root>/tree` に 4 段階、phase-1 が done（採用、統合は skip）、未回答の決定が受信箱と Discord に path 付きで出た証跡。
  - (b) phase-2 の子が親ブランチ `celeris/<browser root>` に取り込まれ（`phase_integrated.merged` に子）、子の `deliveries` が無く、main は動いていない。
  - (c) roll-up の run・quota・壁時計が子の値の和と一致（SQL の照会の出力）。
  - (d) 人に届いたものの内訳（決定・承認・障害）と、基盤の失敗が質問として届かなかったことの events の照会。
  - (e) BenchFS の root の決定 `framing` が受信箱に出ている。
- **大きさ**: M（実機の待ち時間を含む。コードの変更は採用の入口の不具合修正だけの想定）。

## 8. 未解決事項（R0 時点。既定を選んで記録する）

- **U-R1（max_depth の数え方）**: 「max_depth = 3（root → 子 task → leaf）」を、task の段が 2（root と子）で leaf が 3 段目と読んだ。したがって既定では**子 task は子 task を持てない**
  （孫 task は無い）。browser の P2-A〜C は Phase 2 の子の leaf になる。「task の段が 3（孫 task まで）」の意味なら `max_depth` の定義を 1 つずらす（R1a の前に確認したい）。
- **U-R2（部をまたぐ子の認可）**: 子 task が別の部署に当たるとき、ADR-0074 F4b の approvals（人に聞く）を残すか、root 計画の承認（D8）に含めて一度で済ませるか。既定は前者（SPEC §3.1）。
- **U-R3（承認不要の計画の通知）**: 承認を挟まない root の計画を報告の流れに残すだけ（Discord は鳴らさない）で良いか。
- **U-R4（上限の既定値）**: `max_tree_leaves = 40`・`max_tree_runs = 120`・`max_units_per_stage = 6`・`max_parallel_child_tasks = 2` は推測の初期値。R5b の dogfood の後に見直す。
- **U-R5（`gate` の既定）**: 木の子は shadow でも gate を採用する（D4）が、root は `[execution] gate` のまま。本番は 17:06Z から `gate = "on"`。root を常に gate するかは人の判断。
- **U-R6（`POST /plans` と `kind = plan`）**: ADR-0028 の `POST /plans`（Plan kind の分解）は本 ADR では消さない（案件に付かない経路のため）。一本化するなら R5a で 410 にする。
- **U-R7（子の最終レビューの費用）**: 子ごとに reviewer run が 1 本増える。子の数 × reviewer の費用が大きければ、子の最終レビューを決定的な検査だけにする選択肢がある（既定は reviewer あり）。
- **U-R8（既存の途中目標の非終端の行）**: agent-platform の approved / in_progress の行は凍結のまま表示する。人が一括で `cancelled` にしたいなら R5b の手順に入れる。

## 付記: R0 の未決点への人の決定（2026-09-28）

- **U-R1 深さの数え方**: `max_depth` は **task の層数**で数える（根 = 1、子 = 2、孫 = 3。葉はどの層にもぶら下がり、深さに数えない）。D3 の「根 → 子 task → 葉」は「根 → 子 → 孫 → 各層に葉」に改める。
- **U-R2**: 部署をまたぐ子 task の認可は当面今のまま（根の計画承認に畳まない）。
- **U-R3**: 承認不要の計画は通知しない（report stream への記録のみ）。
- **U-R4**: 上限の既定値は草案どおり（葉 40 / run 120 / 段階あたり単位 6 / 同時実行の子 2）。dogfood（R5b）で調整する。
- **U-R5**: 根の gate は `[execution] gate` の設定に従う。
- **U-R6**: ADR-0028 の `POST /plans` も 410 にする（R5a）。
- **U-R7**: 子 task ごとの reviewer run は当面許容。ただし review 数が増えすぎる恐れがあるので、**深さ別・部分木別の review run 数と費用を指標として出す**（R4a の集約に含める）。本格的な Prometheus metrics の導入は将来課題として棚上げ。
- **U-R8**: agent-platform の未終了の途中目標行は凍結し、将来的に GUI から見えないようにする（R5a で凍結 + 既定非表示）。
- **追加: R6 回収フェーズ**: 仕様変更に伴い、既存の案件・task の中身（案件の方向性文、途中目標、親子関係、知識の置き場）を新モデルの実情に合わせて整える回収フェーズを R5b の後に置く。

## 付記: R1a 実装時の逸脱・明確化（2026-09-28）

R1a（plan/3 の型と検証、`Task.tree`、migration 0031、Event、`[execution.tree]`）で決めたこと。本文の決定は変えていない。

1. **U-R1 の数え方に合わせた式の読み替え**: `max_depth` は task の層数（root 1 / 子 2 / 孫 3）。深さ `d` の task の計画が kind task の unit を
   持てるのは **`d < max_depth`**（D3 の表の「`d + 1 < max_depth`」を置き換える）。planner に渡す `remaining_depth` は **`max_depth − d`**
   （D4 (2) の「`max_depth − depth − 1`」を置き換える。1 以上なら kind task を書ける）。gate の閾値 `5 + step × (d − 1)` は変えない。
   実装は `task_core::tree::{can_have_child_tasks, remaining_depth, gate_threshold}`。検証は `validate_with(.., PlanContext{origin, depth})` の
   `depth`（`tree::depth_of(task)`、`tree` の無い task は 1）で見る（`ChildTaskTooDeep`）。
2. **`tasks.root_id` は埋め戻さない**: migration 0031 は列・表・索引を足すだけで既存の行を書き換えない（D13「凍結」、D15「root_id は NULL のまま」）。
   列は `Task.tree.root_id` の写しで、`tree` を持つ task（R1b で作る子と、その root）にだけ入る。root の `tree` を誰がいつ書くか（root 自身の
   `root_id = id`）は R1b が子を作るときに決める。
3. **型**: /3 は `ExecutionPlanSpec` の同じ型に `stages` / `units` / `decisions` を足した（空なら出力しない。/1・/2 の JSON は 1 バイトも変わらない）。
   `work_units` は `serde(default)` にした（/3 は書かない）。そのため /1・/2 で `work_units` を省いた JSON は、parse の失敗ではなく検証の
   `NoWorkUnits` で拒否される（拒否されることは変わらない）。/3 を直列化すると空の `phases` / `work_units` / `children` が付く（読み戻しは同じ値）。
   unit は /2 の `WorkUnitSpec` とは別の型 `PlanUnitSpec`（`stage`・kind task の欄・leaf の欄・`needs_decisions`・`decisions`・`adopt`）で、
   `internal_view` が /2 の形（`phases` / `work_units`、`work_units.phase` = 段階の key）に写す。統合 WU・工程の障壁・replay はこの写しを使う。
   leaf の `context.repo` は文字列か配列（`RepoSelector`。2 つ以上なら `LeafMultipleRepos`）。
4. **検証の細部**: kind task の unit は `checks` / `budget` / `harness` / `context.paths` を拒否（D2 の列挙どおり。`done_when` / `outputs` は拒否しない）。
   leaf は kind task 専用の欄（`acceptance` / `genre` / `skills` / `repos` / `adopt`）を拒否。/3 の leaf の予算は **丸めずに拒否**（D4 (2) の
   「上限超過 → 拒否」。/1・/2 は従来どおり丸める）。段階の kind に `task` / `integrate` は使えない。unit の `decisions` は `needed_before` に
   その unit を足して計画の決定に並べる（`normalized_decisions`）。決定の上限（計画あたり 8）は unit 側を含めた総数で数える。`needed_before` に
   `self` は計画では書けない（worker 専用。R3a）。`repos` が親の repos の部分集合かは R1b（子の生成で親を知るとき）に検査する。
5. **`[execution.tree]` の値の持ち方**: `ExecutionLimits.tree: TreeLimits`（/3 の検証だけが見る）。`approval_near_limit_ratio`（設定は 0 < r ≤ 1）は
   `ExecutionLimits` を `Eq` のまま保つため千分率 `approval_near_limit_permille` で持つ。`max_open_decisions`（木あたり）と
   `max_open_decisions_per_plan` を別の欄にした（D3 の「12 / 木、8 / 計画」）。`max_depth` は `1..=3` 以外なら設定エラー。
   daemon（dispatcher の planner 検証）は設定の値を使うが、**API の `PUT/POST /tasks/{id}/execution-plan` と `celerisctl execution` は従来どおり
   `ExecutionLimits::default()`（tree 無効）**で検証する。R5b で人が /3 を `PUT` する前に、この 2 つの入口へ設定を配線する（R1b〜R5b のどこかで。
   `enabled = false` の間は挙動が同じなので R1a では変えない）。
6. **Event の欄**: `ChildTaskCreated` / `ChildAdopted` に `plan_id` を足した（`work_units` の行を events だけから結び付けるため）。
   `UnitGateOverridden` は `{plan_id, unit_key, declared, gate, action, depth, threshold}`。`DecisionRequest` に `answer` / `withdrawn_reason`
   （表の `json` に回答・取り下げを残すため。どちらも省略可）と `DecisionOrigin::Human`（人の計画の決定）を足した。`decisions.root_id` は
   `path` の先頭（空なら出した節点）。`Created{origin: plan_unit}`（D4 (4)）は子の生成と一緒に R1b で足す。
7. **派生の書き込みの場所**: `work_units.child_task_id` と `decisions` は、store が Event を追記するのと同じトランザクションで書く
   （`append_event_tx` と遷移の `extra_events` の両方から `apply_tree_event_tx`。F5-fix3 の `close_run_row_for_event_tx` と同じ形）。畳み込みは
   `task_core::DecisionRow::{from_request, apply_answer, apply_withdrawal}` を store と `task_ops::replay::rebuild_decisions` が共有する。
   `celerisctl replay --check/--apply` は `decisions` も突き合わせる（`DECISION_MISMATCH`）。`work_units.needs_decisions_json` は採用時に
   `effective_needs_decisions`（`needs_decisions` と、その unit か `stage:<その段階>` を `needed_before` に持つ決定）で決まる。
8. **daemon の挙動は変えない**: `enabled = false`（既定）では /3 は `TreeDisabled` の 1 件だけで拒否され（planner の出力・人の PUT とも）、他は
   何も変わらない。保険として、scheduler（`runnable_work_units`）は kind task の行を LLM run の候補にしない（子の生成は R1b）。
   `review: human` の段階を途中確認（`pause_after`）に解決するのは R1b 以降（R1a の採用では `PausePointsResolved` は段階を拾わない）。

## 付記: R1b 実装時の逸脱・明確化（2026-09-28）

R1b（kind task の unit からの子 task の生成、状態の写し、段階の完了、`awaiting_children`、subtree の中止の連鎖、木での委譲の禁止、
`review: human` の段階の途中確認）で決めたこと。migration は足していない（schema 31 のまま）。

1. **照合の場所**: 子の生成と状態の写しは dispatcher の tick の照合 `reconcile_tree_units`（`drain_completions` の後、dispatch の前）で行う。
   終わっていない kind task の unit を持つ task だけを `TaskStore::tasks_with_open_task_units` で引く（木が無ければ空で何もしない）。
   子の生成は `TaskStore::tree_child_create` の 1 トランザクション（子の挿入 + `Created{origin: plan_unit}`、unit の行を `running`・
   `child_task_id` に、親の events に `WorkUnitTransitioned{reason: child_created}` と `ChildTaskCreated`。unit が今も `ready` で子を持たない
   ことを同じトランザクションで確かめる〈冪等〉）。写しは子の遷移と同じトランザクションではなく次の tick の照合で、unit の遷移 1 件ごとに
   `WorkUnitTransitioned`（reason `child_done` / `child_failed` / `child_cancelled`）を積む（replay は events だけから同じ行を作る）。
2. **子の `cancelled` は unit を `failed` にする**（D4 (5)・§7 R1b (c) の「unit `cancelled`」からの逸脱）。`cancelled` の unit は計画の実行から
   外れる（`WorkUnitStatus::is_active` でない）ので、段階の完了の判定（`settle_phase`）から消え、**段階が黙って完了してしまう**。D4 (5) の
   「人が子だけを止めたときは親の replan を起こす」を満たすため、unit は `failed`（reason `child_cancelled`）にして既存の失敗の経路
   （`PhaseSettle::Failure` → replan）に乗せる。親を中止したときの unit は従来どおり `cancelled`（下の 5.）。
3. **子が `blocked`（質問・決定・人の確認）なら unit は `running` のまま**（D4 (5) のとおり）。その段階は完了しないが、同じ段階の他の unit・
   兄弟の子は止めない。
4. **段階の完了と統合 WU（R1c まで）**: 段階は leaf がすべて `done`・kind task の unit がすべて `done`（= 子が `done`）で揃い、統合 WU
   `integrate-<stage>` が done になったら完了する。R1b の統合 WU は**子のブランチを merge しない**（kind task の unit は WU ブランチを持たないので
   `phase_leaves` の merge の対象から外れ、検査にも `checks` を足さない）。leaf のブランチの merge と検査の再実行は今どおり。
   `PhaseIntegrated.merged` に子の key はまだ出ない。子の成果を親ブランチに入れるのは R1c（D5・D6）。
5. **subtree の中止の連鎖**: 親が `cancelled` **または `failed`** で終端になったら、store の遷移と同じトランザクションで、親の計画の unit から
   作った子（`parent_id = 親` かつ `root_id` を持つ task）を新しい `Trigger::ParentCancelled`（遷移は `Cancel` と同じ、reason
   `parent_cancelled`）で中止する。子の遷移がさらに孫へ連鎖する。親の失敗も含めたのは、親が終わった後に子の subtree が誰にも取り込まれずに
   走り続けないため（D10）。走っている run は既存の `abort_stale_runs` が止める。子だけを待っていた親（run を持たない Ready）の unit は tick の照合が
   `cancel_open_work_units`（reason `cancel`）で閉じ、`done` / `failed` の親に残った kind task の unit は reason `parent_terminal` で閉じる。
   `TransitionResult.cascaded` は `parent_cancelled` も拾う。一時停止（subtree の pause）は R5a。
6. **root の `tree` は書かない**: 子の `tree.root_id` は `task_core::tree::root_id_of(親)`（`tree` の無い root なら親の id）。root 自身は
   `tree = None`・`tasks.root_id = NULL` のまま（R1a 付記 2. の未決を「書かない」で閉じる。D15「埋め戻さない」と同じ考え方で、既存の root の行を
   書き換えない）。したがって `tasks.root_id = X` は X の子孫だけを返し、X 自身は含まない。
7. **子の組み立て**（`task_ops::tree::build_child_task`）: 委譲の子と同じ `task_core::materialize_delegated_logging`（ADR-0062 B2 / D5: 担当が
   `cluster:<id>` を持たなければ継いだ remote を local に落とす）を 1 件で通し、その上で `status = ready`・`budget = 親`・`labels = [child-<key>]`・
   `skills`（unit、無ければ親）・`genre`（unit、無ければ親）・`repos`（unit の名前で親の repos を選ぶ。無ければ親と同じ）・`routing.features`
   （unit の `features` をヒントに）・`tree = {root_id, depth + 1, parent_unit}` を書く。**workspace は親**（案件の workspace で上書きしない。D4 (4)）。
   `execution_hint` は持たせない（子は最初の dispatch で自分の Complexity Gate を通る。深さの閾値と shadow の採用は R2a）。
   `objective` の末尾に固定の書式で「## 木の中の位置（ADR-0079 D4）」（深さごとの祖先の題名と段階、この task の unit）と、回答済みの決定が
   あれば「## 人の決定（ADR-0079 D7）」（`- <key> <question>: <label>（推奨どおり | 推奨と異なる） — <note>`）を足す。委譲の上限
   （ADR-0016 D2 の `max_tree_depth` / `max_tree_runs`）は木の子には当てない（木の上限は R2a）。
8. **採用前の検査**（planner の /3、`tree_plan_checks`）: kind task の unit の `repos` ⊆ 親の repos（親が持たなければ案件の primary）を検証し、
   外れれば不正な試行（理由は進行に残り、planner の再試行へ）。部をまたぐ子は、組み立てた子で matching を引いて ADR-0074 F4b と同じ
   `cross_department_questions`（`plan_children` から切り出した共通の関数）に通し、未認可なら計画を採用せず approvals で聞く（U-R2 のまま）。
   子の生成の時点でも repos を見直し、外れていれば unit を `failed`（reason `child_create_failed`）にして理由を進行に残す。
9. **`needs_decisions` の待ち**: unit の `needs_decisions` の決定が、親の節点が出した `decisions` の行（`task_id = 親`、`key`）で `answered` に
   なるまで子を作らない（兄弟は止めない）。**計画の採用時に `DecisionRequested` を出すのは R3a**（R1b では出さない）ので、R1b の時点で
   `needs_decisions` を持つ unit は R3a の回答の入口ができるまで待ち続ける。leaf の `needs_decisions` の待ちも R3a。
10. **`max_parallel_child_tasks`**: 同じ親で `running` の kind task の unit の数が上限に達していれば、`ready` の unit は子を作らずに待つ
    （`seq` 順に空いた分だけ作る）。
11. **子だけを待つ親**: `settle_phase` と `reconcile_parallel_tasks` は kind task の unit の `running` を in-flight に数えない（子の写しであって
    親の run ではない）。親の leaf の run が終わって残りが子だけなら `Continue{advance}` で `ready` に戻り、gate は `Skip`（lease なし）。
    表示用の導出値 `ExecutionPhase::AwaitingChildren`（`ready` で、leaf に走れる・走っているものが無く、`ready` / `running` の kind task の
    unit がある）と `ExecutionView.awaiting_children` / `TaskExecutionView.awaiting_children`（unit の key・子の id・題名・状態）を足した。
    `WorkUnitView` / `ExecutionWorkUnitView` に `child_task_id`。GUI は `EXECUTION_PHASE_LABEL` に「子 task の完了待ち」を足しただけ（木のタブは R4b）。
12. **/3 の scheduler**: dispatcher の `wu_dispatch_gate` と `parallel_mode` の「/2 か」の判定を `is_phased_schema`（/2・/3）に広げた
    （/3 の段階は `internal_view` で /2 の工程と同じ行）。`running_tasks_with_runnable_work_units` は kind task の行を拾わない。/1・/2 は変わらない。
13. **`review: human` の段階**: 採用（新規・replan）で `task_core::resolve_plan_pause_points`（/1・/2 は `resolve_pause_points` と同じ結果。/3 は
    `pause_after` の解決に `review: human` の段階を足す）で `PausePointsResolved` に解決し、ADR-0074 D2.2 の `PhaseGate` にそのまま乗る。
    **最後の段階の `review: human` は止めない**（統合の後は最終レビュー。ADR-0074 D1.6 の表と同じ）。途中報告の工程の題名は `internal_view` で
    段階の題名を引く（子の要約の行は R4a）。
14. **木での委譲の禁止**: `Task.tree` を持つ task の run には `available_genres` を渡さず、`delegate` の受け口も「木の節点では委譲できない」で拒む。
    root（`tree` を持たない）の WU の run は ADR-0072 D22 のまま元から委譲できない。
15. **`Event::Created.origin`**（`CreatedOrigin::PlanUnit`）を足した（省略可、`None` は出力しない。既存の JSON は 1 バイトも変わらない）。
    `event.schema.json` / `api-v1.schema.json` / `gui/app/celeris/types.ts` を再生成。
16. **replay**: 子の結び付き（`ChildTaskCreated` → `work_units.child_task_id`、R1a）と unit の写し（`WorkUnitTransitioned`）は events だけから
    作り直せる（`celerisctl replay --check` の `work_units` 差分 0。壊した索引は `--apply` で戻る）。ただし `runs` の表は、偽のアダプタで走らせた
    /2・/3 の計画で planner run の role と並列 WU の run の `work_unit_id` / `seq` が events から復元しきれない差が **R1b 以前から**ある
    （木と無関係。R1b では直していない）。

## 付記: R1c 実装時の逸脱・明確化（2026-09-28）

R1c（子のブランチの基点、統合 WU での子のブランチの merge、子の最終レビューの基点、子の取り込みの抑止、root だけが main）で決めたこと。
本文の決定は変えていない。migration は足していない（schema 31 のまま）。

1. **子の作業場所は task の作業場所の規則のまま**: 子は親の作業場所の下に入れ子にせず、普通の task と同じ
   `<workspace_root>/<child_id>/repos/<name>`（1 リポジトリの旧い形は `<workspace_root>/<child_id>/tree`）に worktree を持ち、ブランチは
   `celeris/<child_id>`（`worktree_branch_prefix`）。成果物・`runs/`・目印・レビューの錠・中止の後片付け（ADR-0043 D2）・生成物の刈り取り
   （ADR-0066 D2）など task id で引く経路がすべてそのまま効くため。違うのは worktree の base だけ（下の 2.）。子が compound なら、子の WU は
   今どおり `<child_dir>/wu/<key>`・`celeris-wu/<child_id>/<key>` で、子のブランチに対して統合される（孫も同じ）。
2. **base の決め方**（`Dispatcher::worktree_base_for`）: 木の子（`tree.parent_unit` を持つ task）の worktree は `BaseKind::Parent`
   （前置きの base の出どころは `parent`）で、`tree.base_commit` から切る。`base_commit` は**親の先頭の git リポジトリの sha 1 つ**
   （`TreeInfo` の形を変えないため）。子の repos の 2 つ目以降のように、その sha がリポジトリで解決できなければ、そのリポジトリの親のブランチ
   `celeris/<parent_id>` の HEAD（親のブランチは段階の途中では動かない。D6）。どちらも無ければ WARN を出して従来の規則（main）に倒す。
   木でない task・root は今どおり（1 バイトも変わらない）。
3. **`base_commit` を決める時点**: 子を作るとき（unit が ready になった tick、`Dispatcher::child_base_commit`）に、葉と同じ規則で決めて子の
   `tree.base_commit` に書く（`Created` の Task の JSON に入るので replay は同じ値）: 同じ段階の依存先があれば `integration::dependency_base`、
   無ければ親の task ブランチの HEAD（= 段階の基点。段階の unit が子だけのときは親の worktree を先に用意する）。親が並列 1 に倒れている
   （remote / `shared` / git でない。`parallel_mode` の fallback）なら `None`（子もブランチを持たず、統合は子を merge しない。D5）。基点が
   決まらなければ unit を `failed`（reason `child_create_failed`、理由は進行に残す）にし、既存の失敗の経路に乗せる（黙って待たない。D10）。
4. **`dependency_base` を子に広げた**: 引数に `branch_prefix` を足し、依存先が kind task の unit なら子のブランチ `<prefix><child_id>` の HEAD →
   記録した `head_commit` → 親の task ブランチの HEAD の順（子がブランチを持たなかったとき）。葉が子に依存しても、子が子に依存しても同じ関数。
5. **子の done の記録**: 子が `done` になり unit を `done` に写す tick で、daemon が子の worktree に残った変更を決定的に commit し（WU の完了時と
   同じ `integration::commit_all`、メッセージ `task/<child_id>: <title>`、変更が無ければ commit しない）、unit の行に `head_commit`（子のブランチの
   HEAD）と `base_commit`（子の基点）を書き、`WorkUnitTransitioned{child_done}` と `Event::WorkUnitCommitted{branch: celeris/<child_id>, base, commit}`
   を 1 トランザクションで積む（`work_units_apply`）。unit の行の `branch` は書かない（「WU の worktree を持たない」の印のまま）。replay は
   `WorkUnitCommitted` の `branch` が `celeris-wu/` でなく unit が kind task なら `base_commit` も写す（`head_commit` は従来どおり）。
6. **統合**: 段階の統合 WU が merge するのは、葉の WU のブランチ（`phase_leaves`、従来どおり）に、その段階の `done` の kind task の unit の子の
   ブランチを足したもの（**葉かどうかに関わらず**入れる。子に依存する同じ段階の葉があっても子の commit は 1 度だけ入り、`merged` には子と葉の
   両方が残る）。順は `seq`。子のブランチは `MergeItem::child_task`（**リポジトリに無ければ飛ばす**。子の repos は親の部分集合なので）で、
   2 つ目以降のリポジトリの `merged` も和を取る。子が `base_commit` を持つ（= ブランチを切った）のにどのリポジトリにもブランチが無ければ
   統合の失敗（`integration_gives_up`、replan）。既に入っている子は `skipped`（冪等。採用した done の子の成果が既に親ブランチにある場合も同じ）。
   衝突は既存の `merge-<stage>-<key>` の repair、検査の再実行と失敗は既存の repair / replan のまま。統合が済んだら子の worktree を消す
   （ブランチは残す）。
7. **子の最終レビュー**（`review::tree_child_review_view`、レビューに渡す task の view だけを変え、保存した task は変えない）: `Check::Command` の
   `merge-base --is-ancestor <ref>` の `<ref>` が既定のブランチ（`main` / `master` / `origin/main` / `origin/master` / `refs/heads/main` /
   `refs/heads/master` / `origin/HEAD`）なら親のブランチに置き換える（条件の数と順は変えない）。したがって merge-base の不成立で daemon が
   決定的に merge するのも親のブランチになり、main の commit が子に入らない。reviewer run の前置き（目的）の末尾に「## 取り込み先（ADR-0079 D6）」
   （親のブランチ、差分の基点 `base_commit`、main が進んでいても不合格にしない）を固定の書式で足す。checkpoint の差分の基点も `base_commit`。
8. **取り込みの抑止**: 子には ADR-0051 の部署の取り込み判定（`task_ops::delivery::begin` が `None`。`deliveries` の行・merge の条件・release を
   作らない）も、ADR-0043 D5 の人の取り込み（`POST /tasks/{id}/changes/{repo}/integrate` の merge / pr / discard はすべて 409 `tree_child`、
   文言は「成果の取り込み」）も無い。`celeris` の delivery の tick も木の子の行は進めない（保険）。`TaskReady` は木の子では鳴らさない（root の done
   だけ）。**子の `TaskFailed` は R3b まで今どおり鳴る**（D11 の「子の失敗は鳴らさない」は R3b の範囲）。
9. **後片付けの範囲**: 子の worktree は親の統合の後で消す。中止の連鎖で `cancelled` になった子は既存の `cleanup_cancelled_worktrees` が
   worktree とブランチを消す（ADR-0043 D2 のまま）。**root の取り込み・中止で木の done の子のブランチをまとめて消すのは R1c ではやっていない**
   （done の子のブランチは root の終端の後も残る。R4b 以降で木の後片付けとして扱う）。
10. **受け入れ条件 (e)**（採用した done の子の成果が既に main にあるとき統合は飛ばす）は、採用（adopt）が R5b なので、統合の冪等性
    （`integration::tests::child_task_branches_are_optional_and_idempotent`: 既に入っている子のブランチは `skipped`）で確かめた。採用の入口の
    試験は R5b。

## 付記: R2a 実装時の逸脱・明確化（2026-09-29）

R2a（深さの gate の閾値、木の子は shadow でも採用、計画の採用時の unit の gate、木の上限の数え上げと超過の決定の要求）で決めたこと。
migration は足していない（schema 31 のまま。`work_units.blocked_reason` は制約の無い TEXT なので新しい値 `decision` を足すだけ）。

1. **閾値と記録**: `task_core::execution_gate::decide_at(.., GateThreshold)`（`decide` は `GateThreshold::ROOT` = 閾値 5・深さなしで呼ぶ同じ関数）。
   閾値は `task_core::tree::gate_threshold(depth, [execution.tree] gate_depth_step)`（`5 + step × (d − 1)`。設定は 0..=10、既定 2）。
   `ExecutionGateDecision` に `depth: Option<u32>` を足した（木の子だけ `Some`。root・木でない task は `None` で出力しない = 既存の JSON は 1 バイトも
   変わらない）。**木の子**は `tree.parent_unit` を持つ task（`task_core::tree::is_tree_child`）。root の gate は `[execution] gate` のまま（U-R5）。
2. **木の子は shadow でも採用**（D4 (1)）: 木の子の判定は `shadow = false`・`depth = Some(d)` で記録し、compound なら `[execution] gate` に関わらず
   planner に進む（`dispatch_one` の `tree_child_compound`）。**`gate = "off"` でも木の子は判定して採用する**（D4 の理由〈分けると決めた木を途中で
   1 run に潰さない〉は off でも同じ。root は off なら従来どおり判定しない）。GUI は `depth` で見分けて「木の子: 深さ d・閾値 t、常に採用」を出す
   （`~/lib/execution-mode.ts` の `gateDecisionLine` / `~/lib/task-execution.ts` の `gateModeLabel`）。
3. **unit の view**（D4 (3)、`task_core::tree::unit_view`）: 親の Task を複製し、題名・目的・受け入れ（leaf は `done_when` を reviewer・`checks` を
   command の条件に写す）・予算（leaf は unit の `budget`、無ければ D18 の既定 `max(親, 30 turns / 1,800 秒)`、kind task は親の予算 = 子が継ぐ予算）・
   genre（leaf は `harness`、kind task は unit の `genre`、無ければ親）を差し替える。**`routing` は unit の `features` のヒントだけ**（親のヒント・人の
   明示・CoS のヒントは継がない。継ぐと root の compound の理由がすべての unit に写る）、印（labels）は持たない。判定は深さ `d + 1` の閾値、
   `shadow = false`。
4. **表の読み方**（`task_core::tree::unit_gate` / `apply_unit_gates`）:
   - 構造上の理由（表の 5 行目、`structural_reasons`）= human の acceptance・実効の `needs_decisions`（unit か `stage:<段階>` を `needed_before` に持つ
     決定を含む）・`adopt`・親と違う `genre`・親の実効の repos と違う `repos` の集合・**親の skills に無い skill（「別の部署の skill が要る」の決定的な
     代わり。matching を引かない）**。
   - 下げる（表の 6 行目）の leaf の基準は kind task の unit について (a) 子が継ぐ予算（親の予算）が leaf の 1 run の上限（`work_unit_max_turns` 80 /
     `work_unit_max_wall_secs` 3,600）以内、(b) `repos` が高々 1、(c) `Check::Command` の acceptance が 1 本以上（gate の atomic は 1 run の見込み）。
     **基準を満たさなければ task のまま（`kept_task`、理由に「leaf criteria not met」）**。表は「構造上の理由なし・基準を満たす → 下げる」だけを
     書いているので、満たさないときは宣言どおりにした（黙って leaf に押し込まない）。
   - 上げた leaf（`promote_to_task`）: `checks` を command の acceptance に、`done_when` と `context.paths` は目的の末尾に固定の書式
     （`## 完了の条件（計画の leaf から引き継ぎ。ADR-0079 D4 (3)）`・`対象のパス（計画の leaf から引き継ぎ）:`）で移す。**`done_when` を reviewer の
     acceptance にはしない**（子の最終レビューに reviewer run を足さない。U-R7）。`context.repo` → `repos`。
   - 下げた task（`demote_to_leaf`）: kind は段階の kind、acceptance の文 → `done_when`、command の条件 → `checks`、`repos`（高々 1）→ `context.repo`。
   - 上げる・下げるを当てた spec を**採用する計画の spec**にする（`ExecutionPlanned` に入るので replay は同じ行を作る）。当てた spec が上限以外の
     理由で検証に落ちたら（通常起きない）planner の宣言どおりに採用し、上げる・下げるは当てない（警告）。replan で持ち越す done の unit には
     gate をかけない（D17 の不変条件）。
   - **人の計画（`PUT`、origin human）には unit の gate をかけない**（入口の API は R1a 付記 5. のとおりまだ tree 無効で検証する。R5b で配線するとき
     に決める）。
5. **`UnitGateOverridden` の欄**: `score`（view の gate のスコア）と `reason`（規則 id・閾値・構造上の理由・基準の不足の 1 行）を足した
   （`serde(default)`。R1a の Event は本番で未発行）。宣言と食い違った unit（`promoted` / `demoted` / `kept_task` / `decision`）ごとに 1 件、
   採用の**直後の 1 トランザクション**（`Dispatcher::apply_tree_plan_holds`、`work_units_apply`）で決定の要求・unit の止めと一緒に積む
   （採用〈`ExecutionPlanned`〉と同じトランザクションではない。子の生成〈R1b 付記 1.〉と同じく tick の中の続きの書き込み）。
6. **止め方 = `blocked(decision)`**: `WorkUnitBlockedReason::Decision`（`"decision"`）を足した。止めるのは `pending` / `ready` の行だけ
   （`WorkUnitTransitioned{reason: "decision"}`。replay は reason から同じ値を作る）。scheduler は `blocked(decision)` を**工程の失敗にも質問にも
   数えず**（`settle_phase`）、**同じ段階の他の unit を止めない**（`runnable_work_units` の「失敗・blocked があれば ready を起こさない」から外した。
   /1・/2 にこの理由は無いので従来どおり）。段階はその unit が done にならないので完了しない（D5）。親は `ready` のまま run を起こさない
   （`WuDispatchGate::Skip`、子待ちと同じ）。回答で `ready` に戻すのは R3a。
7. **計画の上限（段階の数・段階あたりの unit・計画あたりの子 task・`max_depth`）**: D3 の「検証で拒否」と D4 (3) の表の 7 行目「検証で拒否 → 再試行 →
   それでも同じなら決定の要求」を合わせて、**1 回目の試行は従来どおり不正な試行**（planner に理由を渡して再試行）、**最後の試行**（ADR-0072 D14 の
   2 回目）で違反がこの 4 つだけなら、その 4 つを外した上限（`relaxed_tree_plan_limits`）で採用し、超えた分の unit を `kind: limit` の決定で止める
   （atomic に倒さない・黙って切らない。計画の unit は 1 つも消さない）。どれを止めるかは `task_core::tree::plan_limit_holds`（純粋関数、計画の順で
   上限の内に入るものを残す）: 段階の数 → `max_stages` 番目より後の段階の unit、段階あたり → 段階ごとに先頭から上限個より後、子 task → 先頭から
   上限個より後、`max_depth` → 子 task を持てない深さの kind task の unit すべて。1 つの unit は 1 件の決定で止まる。unit の gate の上げる
   （子 task の数を増やしうる）も同じ規則で止める。他の不正（形・依存・予算…）が混じれば従来の経路（/3 の 2 回不正の `plan_invalid` は R2b）。
8. **木の leaf**（`max_tree_leaves`）: 計画の採用のとき、木（root とその子孫）の生涯の leaf の数（`work_units` の行のうち kind task・統合・repair と
   `blocked(decision)` を除く）に、この計画で新しく作る leaf（既存の key に無い leaf）を足して超える分を計画の順で止める（`limit:max_tree_leaves`）。
9. **木の run・トークン・replan**（`max_tree_runs` / `max_tree_tokens` / `max_tree_replans`）: dispatch が run（worker・planner・repair・atomic の
   子の run。統合と「何もしない」は数えない）を起こす直前に `Dispatcher::tree_run_limit_hold` が木の数（`task_ops::tree::tree_counters`）を
   `task_core::tree::run_limit_breach` に照らす（runs → tokens → replan の planner run の replans の順。reviewer の run は数えない）。超えるなら
   **run を起こさず**（Task の状態は変えない。`ready` のまま、並列の 2 本目以降なら走っている兄弟はそのまま）、`kind: limit` の決定を**木に 1 件だけ**
   出す（同じ key〈`limit:max_tree_runs` など〉の未回答の決定が木にあれば出さない = tick ごとに増やさない）。決定は超えようとした節点の events に
   積み、`needed_before: ["self"]`（D7 の `self` を daemon の節点の止めにも使う）、`path` は root からその節点まで。木全体の数なので、超えた後は
   木のどの節点も新しい run を起こさない（走っている run・判定・統合は止めない）。§7 R2a (d) の「兄弟の subtree は走る」は、先に走り出した兄弟と
   in-flight の仕事が続くことで満たす（受け入れの試験 `tree_limit_breach_stops_only_that_subtree`）。木の節点 = 木の子、または /3 の計画を持つ root。
   `[execution.tree] enabled = false` なら何もしない。
10. **`max_parallel_child_tasks` は決定の要求にしない**: D3 の表のとおり「作らずに待つ（pending / ready のまま）」（R1b の実装のまま）。上限は
    同時の数で、仕事は落ちず、空きができれば作られる（人に聞くことが無い）。依頼の「同時の子も limit の決定」は D3 と食い違うので D3 に従った
    （`concurrent_children_limit_waits_without_a_decision` で待つだけで決定・質問が出ないことを確かめた）。
11. **数え上げ**（`task_core::tree::{TreeCounters, DepthCounters, TreeNodeFacts, tree_counters}`、store の読み取りは `task_ops::tree::tree_counters` と
    新しい `TaskStore::tree_tasks(root_id)`〈`id = root OR root_id = root`〉）: 節点数、leaf、run（reviewer を除く）、reviewer の run、replan（節点ごとの
    `計画の版 − 1` の和）、トークン（input + output、cache は含めない）、定価（`cost_usd_complete`）と、**深さごとの run（role ごと）・reviewer の run と
    reviewer の定価・トークン・定価**（U-R7 の指標の元。API に出すのは R4a）。
12. **決定の形**（`task_core::tree::{limit_decision, leaf_too_large_decision}`）: id は daemon の ULID、key は daemon が振る `limit:<設定名>[:<段階>]` /
    `leaf_too_large:<unit>`（計画の key の書式 `[a-z0-9-]` とは別。計画の決定と衝突しない）、`origin: daemon`、`raised_by.run_id` は planner run
    （計画の採用のとき）か無し（dispatch のとき）。選択肢は limit が「今回だけ上限を上げて続ける（`raise-once`）/ この subtree を replan で小さく
    する（`replan`）/ この subtree を取り下げる（`withdraw`）」、leaf_too_large が「leaf のまま 1 run で試す / replan で小さな leaf に分ける /
    取り下げる」。推奨はどちらも `replan`。通知・受信箱・回答の API と回答の効き目（止めた unit を `ready` に戻す、`raise-once` で上限を足す）は R3a。
13. **既存の試験の fixture**: R1b / R1c の試験の kind task の unit は小さく atomic なので、R2a の unit の gate で leaf に下げられる。子 task のまま
    残す構造上の理由として fixture に `skills: ["tree-fixture"]`（親に無い skill）を足した（孫の unit は別の skill）。試験の意図は変えていない。
14. **idle**: 決定を待って止めた仕事を持つ木は `ready` の task を残すので、`--until-idle` の idle にならない（子待ちの親〈R1b〉と同じ扱い。本番の
    daemon は `until_idle` を使わない）。黙って止まっていないことの検出（D10）は R3b。

## 付記: R2b 実装時の逸脱・明確化（2026-09-29）

R2b（planner への深さ・leaf の基準・木の残りの上限、/3 の 2 回不正 → `plan_invalid`、子の失敗 → 親の replan、子の基盤の失敗の
再試行と障害通知）で決めたこと。migration は足していない（schema 31 のまま。`work_units.blocked_reason` に値 `infra` を足すだけ）。

1. **/3 を書かせる planner**: `[execution.tree] enabled` で、計画が無いか今の計画が /3 の task（`Dispatcher::is_tree_planner`）。
   root も木の子も同じ（root も /3 を使える）。/1・/2 の計画の replan は木が有効でも従来どおり（/2 の形と差分）。
   planner の文脈は `ExecutionPlannerContext.tree: Option<TreePlannerContext>`（深さ・`max_depth`・残りの深さ・計画の上限〈段階・
   段階あたり・子 task・決定〉・同時の子・木の残り〈leaf・run・replan・節点の replan・トークン・未回答の決定〉・祖先の題名と段階と
   目的の先頭 300 文字・`stages_hint`）。値は検証と同じ `ExecutionLimits.tree` と `task_ops::tree::tree_counters` から埋める
   （F5-fix3 と同じ「1 か所」。プロンプトの `### Plan limits` も /3 のときは同じ値で段階・unit・決定の上限と「leaf の予算は丸めずに
   拒否」を出す）。`tree = None` のプロンプトは 1 バイトも変わらない。
2. **`stages_hint` の置き場**: `Task.routing.stages_hint: [{title, scope}]`（`pause_after` と同じ理由で `TaskRouting` に置く。空なら
   出力しない）。書く入口（CoS の `create_task.stages_hint`、API）は R5a。planner は root の値だけを受け取る（子は継がない）。
3. **/3 の 2 回不正の止め方**: `blocked(decision)` を Task の状態には持ち込まず、R2a の木の上限と同じく **Task は `ready` に戻し
   （`Continue{planned}`）、未回答の `kind: plan_invalid` の決定（key `plan_invalid`、`needed_before: ["self"]`、選択肢
   「人が計画を書く（推奨）/ atomic で試す / 取り下げる」、`cost_note` に試行ごとの検証の理由）がある間は run を起こさない**
   （`Dispatcher::plan_invalid_hold`）。`blocked` にしないのは、`blocked` が質問（`QuestionBlocked` の通知・`Answer` で再開）の意味を
   持つため。「2 回」は /3 を書かせた planner の試行の窓（ADR-0072 D14）で数え、計画を書かなかった・/3 でない形を書いた試行も
   不正な試行に含む。**replan の planner（/3 の計画を持つ節点）の 2 回不正も、D12 の自由文の質問の代わりに同じ決定**にした
   （D9「木の節点では構造化した決定の要求に置き換える」）。回答の効き目は R3a。
4. **/3 の replan は計画の全体**: 差分（`execution-plan-delta/1`）は /2 の形しか持たないので /3 の計画の replan では拒否する（理由は
   planner に返る）。planner が done の unit を省いた・書き写し損ねたときは、daemon が今の版の（unit の gate を当てた）spec のまま
   持ち越す（`task_core::execution_plan::carry_done_units_v3`。段階・待つ決定も）。あわせて `task_ops::execution::replan` を /3 に
   対応させた（**R1b〜R2a では /3 の replan は `validated.spec.work_units` が空のため未完了の unit をすべて superseded にし、新しい行を
   作らなかった**。`internal_view` で /2 と同じ行に写し、統合 WU・工程の障壁・`needs_decisions` も同じ規則）。
5. **子の work の失敗 → 親の replan**（D9）: 子の `failed`（work）・`cancelled` は R1b のとおり unit `failed` → 段階の失敗 → replan。
   replan の planner の `replan_reason` は `child task "<題名>" (unit <key>, attempt n, <id>) failed (<分類>): <理由>; the child's last
   checkpoint: …`（理由は `classify_task_failure`。最終レビューの不合格の理由を含む）、unit の要約の行は kind task の unit について
   子の id・題名・状態・分類と理由・checkpoint の要約。**やり直しは同じ key でよい**（D9 の「新しい key の task unit」からの逸脱。
   新しい key も使える）: 失敗した子の unit を新しい版に残すと、replan が unit の子の結び付き（`child_task_id`）を外し、次の照合で
   同じ unit から新しい子（`Task.tree.parent_unit.attempt = n + 1`。`attempt` は 1 なら出力しない）を作る。元の子の task とブランチは
   残る。**子が走っている kind task の unit は replan で `running` のまま持ち越す**（R1b では兄弟の失敗の replan で走っている子の unit が
   `ready` に戻り、子を持ったまま二度と写されなかった）。やり直しの回数の上限は unit ごとには置かず、replan の上限
   （節点の `max_replans`、木の `max_tree_replans`、D16）で抑える。
6. **節点の replan の上限**: 木の節点で replan が要るのに `[execution] max_replans` を使い切っていたら、従来の `Skip`（黙って止まる）の
   代わりに `kind: limit`（key `limit:max_replans`、`TreeLimitKind::NodeReplans`、節点ごとに 1 件、`needed_before: ["self"]`）の決定の
   要求を出す。**leaf の失敗で replan を使い切ったときの ADR-0072 D12 の質問（run の終わりの経路）は変えていない**（R3a 以降）。
7. **子の基盤の失敗**（D9）: 基盤の分類は `classify_task_failure` の infra（`InfraRequeue` を使い切った harness_error・lease の失効〈orphan
   の引き取りを含む〉・準備の失敗、供給側の requeue の上限。ディスク不足）。`max_child_infra_retries` は設定にせず定数
   `task_core::tree::MAX_CHILD_INFRA_RETRIES = 1`。作り直しは `task_ops::retry`（失敗した task の複製）ではなく**同じ unit の spec から
   `build_child_task` で新しい子**（attempt + 1、基点は元の子と同じ `base_commit`）を作る（R1b の子の生成と同じ組み立て・検証を通す）。
   unit は `running` のまま `WorkUnitTransitioned{running → running, child_infra_retry}` と `ChildTaskCreated` を 1 トランザクション
   （`tree_child_create(.., replaces: Some(<元の子>))`）。回数の窓は直近の `ExecutionPlanned` から（replan で作り直す）。
   2 回目も基盤の失敗なら unit を `blocked(infra)`（`WorkUnitBlockedReason::Infra`、reason `child_infra_failed`）にし、
   **障害通知を dispatcher が `NotificationKind::TaskFailed`（key `tree-infra:<unit id>:<子 id>`、本文に「障害（infra）」・子の題名・
   理由・止まった段階）で 1 件**出す（決定の要求・質問にはしない）。`blocked(infra)` は `blocked(decision)` と同じく工程の失敗に数えず、
   同じ段階の他の unit・兄弟の子を止めず、段階は完了しない（親は `ready` のまま待つ）。子自身の `TaskFailed`（`scan_task_failed`）も
   今どおり鳴る（子の失敗の通知の抑止は R3b）。人の「再試行」の入口（`blocked(infra)` の unit から新しい子）は R3b / R4b。
8. **replay**: `rebuild_work_units_and_runs` は版ごとの `ExecutionPlanned` で「done でない行を新しい版の `plan_id` / `seq` にする」を
   畳み込む（`replan` が done の行に触れないのと同じ。**/2 の replan で done の WU があると `plan_id` が食い違っていた既存の差**も
   これで消える）。`replan v<n>` の遷移で `ready` / `pending` に戻った kind task の unit は子の結び付きを外し、`child_infra_failed` は
   `blocked(infra)` に写す。

## 付記: R3a 実装時の逸脱・明確化（2026-09-29）

R3a（決定の要求の回答 API / MCP、回答の効き目と入力への注入、worker の `decisions`、受信箱、Discord 通知）で決めたこと。
migration は足していない（schema 31 のまま。`decisions` の表・`work_units.blocked_reason` の値 `decision` は R1a / R2a のまま）。
Event の形も変えていない（`DecisionRequested` / `DecisionAnswered` / `DecisionWithdrawn` は R1a の定義のまま発行する）。

1. **置き場**: 判断と書き込みは `task_ops::decision`（`list` / `for_subtree` / `answer` / `withdraw` / `revise` / `inbox_items` /
   `open_count` / `leaf_decision_lines` / `limit_allowances`）。API（`crates/task-api/src/decisions.rs`）と MCP（`decision_list` /
   `decision_answer`、scope `tasks:interact`）は同じ関数を呼ぶ。回答の主体（`DecisionAnswered.by`）は API が `human`、MCP が
   `mcp:<client_id>`。純粋な部分（回答の検証 `validate_answer`、選択肢 → 効き目 `answer_effect`、注入の書式 `answer_line`、worker の
   決定の検証と束ね `prepare_worker_decisions`）は `task_core::decision`。
2. **1 トランザクション**: 新しい `TaskStore::decision_resolve_apply(task_id, decision_id, expect, rows, events)` が、決定の行が今も
   `expect`（回答・取り下げは `open`、revise は `answered`）であることを同じトランザクションで確かめてから、`DecisionAnswered` /
   `DecisionWithdrawn`・unit の遷移・効き目の event を積む（競合した 2 つ目の回答は何も書かず 409）。**節点の中止**（下の表の
   `self` の取り下げ）だけは続けて既存の `gate::cancel`（別の書き込み）。決定を出した節点が終端なら回答は 409。
3. **計画の決定の発行**（R1b 付記 9. の「R3a で出す」）: /3 の採用（新規・replan）の直後の書き込み（`apply_tree_plan_holds`、R2a の
   止めと同じトランザクション）で、`normalized_decisions` のうちこの節点にまだ同じ key の行（取り下げ済みを除く）が無いものを
   `DecisionRequested`（origin `planner`、`raised_by.run_id` = planner run、path = root からこの節点まで）にする。replan で計画から
   消えた planner / human の未回答の決定は `DecisionWithdrawn`（reason `replan v<n>: …`）。**人の計画（`PUT`）の決定はまだ発行しない**
   （その入口は R1a 付記 5. のとおり tree 無効で検証する。R5b で配線するときに同じ関数を通す）。
4. **待ち方**: 答えの無い決定を待つ leaf（実効の `needs_decisions` = `needs_decisions` と `needed_before` の unit / `stage:<段階>`）は
   採用の直後に `blocked(decision)`（R2a の止め方。同じ段階の他の unit・兄弟を止めない）。kind task の unit は R1b のまま `ready` で
   子を作らずに待つ（照合 `reconcile_tree_units` が `answered_decisions` を見る）。回答の再評価（`release_rows`）: `blocked(decision)` の
   unit を、(a) それを名指しする決定（`needed_before` に key か `stage:<段階>`）が「まだ止めている」ものが無く、(b) `needs_decisions` が
   すべて回答済みなら `pending` に戻し、依存と段階の障壁が満たされていれば同じ書き込みで `ready`（reason `decision_answered`）。
   「まだ止めている」= 未回答、または `replan` と答えて、その回答の後に計画がまだ採用されていないもの。`needed_before: [self]` の
   決定のうち `plan_invalid` と atomic の run の worker の `self` は、R2b の `plan_invalid_hold` を一般化した `decision_self_hold`（その節点が
   出した未回答の `self` の決定がある間は run を起こさない）で待つ。`kind: limit` の `self`（run 時の木の上限・節点の replan の上限）は
   従来どおり run を起こすときに `tree_run_limit_hold` / `replan_gate` が回答の余裕込みで見直す（R2a 付記 9. の「走っている run・判定・
   統合は止めない」を保つ）。
5. **選択肢 → 効き目の表**（`task_core::decision::answer_effect`。決定の種類と選択肢の key だけで決まる。決定的、LLM なし）:

   | kind | option | 効き目 | 具体的に起きること |
   |---|---|---|---|
   | choice（計画・worker・束ね） | どれでも（自由記述 `other` を含む） | resume | 待っていた unit を 4. の規則で戻す。子は生成時の objective の末尾、leaf は前置きの「人の決定」節に答えが入る。atomic の run の `self` なら節点の止めが外れ、答えは次の run の `answers` に入る（`Event::Answered`、問いの接頭辞 `人の決定（ADR-0079 D7）: `） |
   | leaf_too_large | `run-as-leaf` | resume | 止めた leaf を戻す（leaf のまま 1 run で走る） |
   | leaf_too_large / limit | `replan` | replan | 節点が計画を持てば `ExecutionHintSet{replan: true, source: "<by> (decision <id>)", note}` を積む（次の dispatch で replan の planner run。`replan_reason` に「決定 <key>「…」への回答で replan: <note>」）。止めた unit は replan が置き換えるまで止めたまま。run 時の上限なら余裕も 1 回分足す（下の 6.） |
   | leaf_too_large / limit | `withdraw` | withdraw | 止めた unit と、それに（推移的に）依存する未着手の unit を `cancelled`（reason `decision_withdrawn`。段階はそれ抜きで完了する）。`needed_before: [self]` なら節点を中止 |
   | limit | `raise-once` | raise_once | 計画の採用時の上限（段階の数・段階あたり・子 task・`max_depth`・木の leaf）は止めた unit を戻すだけ。run 時の上限（`max_tree_runs` / `max_tree_tokens` / `max_tree_replans` / 節点の `max_replans`）は上限に余裕を足す（6.） |
   | plan_invalid | `replan`（R2b の `human-plan` も同じ） | replan | 止めが外れ、planner の試行の窓（`planner_attempts_in_window`）を回答の位置から数え直す（もう 2 回試せる）。人の note は planner の `previous_attempt_errors` の末尾に「人の指示（…）」の 1 行で渡る。計画を持つ節点（replan の 2 回不正）なら `ExecutionHintSet{replan: true}` も積み、`replan_reason` にも note が入る |
   | plan_invalid | `atomic`（初回の計画のときだけ選択肢に出る） | atomic | 次の dispatch で daemon が gate の判定を `atomic`（規則 id `atomic/decision`、信号 `plan_invalid_answered_atomic`）に書き換え（`ExecutionGated`）、計画を作らずに 1 run で走らせる |
   | plan_invalid | `cancel`（R2b の `withdraw` も同じ） | withdraw | 節点を中止 |

   人の取り下げ（`POST /decisions/{id}/withdraw`、`DecisionWithdrawn`）の効き目は `withdraw` と同じ。**節点の中止**は、木の子なら先に
   親の unit を `cancelled`（reason `decision_withdrawn`）にしてから子を `Cancel` する（子の中止を R1b 付記 2. の「子の cancelled → unit
   failed → 親の replan」に乗せない。取り下げは「その仕事をしない」）。root なら root の `Cancel`（subtree に連鎖）。
6. **`raise-once` の余裕**（run 時の上限）: 木の上限は、木の中の回答済みの `limit:<名前>` の決定のうち `raise-once` / `replan` の件数 ×
   `task_core::tree::limit_allowance_step`（設定の上限の半分、切り上げ・最低 1）を上限に足す（`limits_with_allowances`。`tree_run_limit_hold` と
   planner の「木の残り」が同じ値を使う）。節点の `max_replans` は、その節点の `limit:max_replans` への回答 1 件ごとに +1（`effective_max_replans`。
   replan の要否・`replan_gate`・統合の失敗の replan の判定で同じ値）。run 時の上限の `replan` にも余裕を足すのは、replan 自体が run を要するため
   （余裕が無いと replan の planner run がまた上限で止まる）。計画を持たない節点（atomic の子）への `replan` は余裕を足すだけ（replan する計画が無い）。
   「今回だけ」は回答 1 件 = 1 回分で、使い切ればまた `kind: limit` の決定が出る。
7. **`plan_invalid` の選択肢を改めた**（R2b の「人が計画を書く / atomic / 取り下げる」→「note を添えて replan（推奨）/ atomic / cancel」）。
   人が計画を書く道（`PUT`）は `replan` の選択肢の説明に残す。atomic は計画がまだ無いときだけ出す（採用済みの計画の WU を宙に浮かせない。
   `task_ops::regate` の「計画を持つ Task を atomic に戻さない」と同じ）。本番の DB に `plan_invalid` の行は無い（木が無効）。
8. **自由記述**: `option` を省いた回答は `kind = choice` で `note` が空でないときだけ受け付け、`option = "other"` と記録する（注入の書式の
   ラベルは「自由記述」、推奨と異なる扱い）。daemon の決定は効き目が選択肢で決まるので `option` 必須（422）。`note` は 2,000 文字まで。
9. **revise**（`POST /decisions/{id}/revise`）: 回答済みの `choice` だけ（daemon の決定は回答の時点で効き目を当てたので 409）。新しい
   `DecisionAnswered` を積むだけで unit の状態は変えない。これから作る子・これから走る leaf は最後の回答を読む。既に作られた非終端の子には
   node のコメント（人を起こさない。見出し「人の決定（ADR-0079 D7）」と新しい 1 行）で届け、作り直さない（D7 のとおり）。
10. **注入の書式**: 子の objective の末尾（R1b）と leaf の前置きは同じ `task_core::decision::answer_line`（`- <key> <question>: <label>（推奨どおり |
    推奨と異なる） — <note>`）と同じ見出し `## 人の決定（ADR-0079 D7）`。leaf は `WorkUnitPromptContext.human_decisions`（その leaf の
    `needs_decisions` と、その leaf を名指しした決定〈worker の `self` を含む〉の回答）。
11. **worker の決定**（D7 (b)）: 読むのは `result.json` の `decisions` だけ（**`checkpoint.json` は読まない**。yield の続きの checkpoint に決定を
    書く経路は使われていないため。必要になれば同じ関数を足す）。木が有効で木の節点の worker の run だけ（`RunContext.decision_requests = true`
    のとき前置きに書き方の節が出る。無効なら 1 バイトも変わらない）。（範囲は付記（2026-12-05）で広げた）検証（`prepare_worker_decisions`）: D7 の形、`needed_before` は `self`・
    計画の unit の key・`stage:<key>` だけ（atomic の run は `self` だけ）、この節点で使われている key は捨てる（同じ `result.json` を読み直しても
    二重に出ない）。捨てた要素は進行の 1 行に理由を残し、run は失敗させない。
    - leaf の run: `self` はその leaf の key に書き換える。`self` の決定があれば leaf を done にせず `blocked(decision)`（reason `decision`。
      WU の commit はしない。worktree は残るので答えの後の run が続きをする）、それを待つ unit を ready にしない。他の unit を指した決定は
      その unit（`pending` / `ready`）を `blocked(decision)` にし、この run の完了は妨げない（§7 R3a (c)）。path は節点の path の最後の段に
      leaf の段階を書き、leaf の段（題名・unit key）を足す（パンくず「root › 段階 › leaf」）。
    - atomic の run（木の子）: `self` のまま節点の止めになり、run の完了を最終レビューに進めず `advance` で `ready` に戻す（答えの後の run で
      続きをする。答えは `answers`）。
    - **上限と束ね**: 新しく開ける数 = min(`max_open_decisions_per_plan` − この節点の未回答, `max_open_decisions_per_tree` − 木の未回答)。
      超えれば先頭 `残り − 1` 件を残し、残りを 1 件の `choice`（key `bundle`〈衝突すれば `bundle-2` …〉、選択肢「すべて推奨どおりに進める
      〈`all-recommended`、推奨〉/ note に書いた答えで進める〈`see-note`〉」、問いに元の問い・選択肢・推奨を列挙、`needed_before` は和、
      後戻りは最大）に束ねる。**新しい kind は足さない**（`bundle` は choice。残りが 0 でも 1 件には束ねる）。
12. **受信箱**: D7 の `AttentionItem::Decision` の代わりに、受信箱に独立の節 `decisions: DecisionInboxItem[]` と `counts.decisions` を足した
    （`attention` は task に紐づく「注意」の節で、決定は path・選択肢・推奨を持つ別の形のため。D14 の GUI の「決定」の節にそのまま対応する）。
    未回答で、決定を出した節点が終端でないものだけ（節点の中止で決定を自動で取り下げることはまだしない。終端の節点の決定は受信箱・通知・
    `DaemonSnapshot.decisions_open` から外すだけ）。
13. **通知**（`NotificationKind::DecisionRequested`、`celeris::notify::scan_decisions`）: 同じ run で出た決定を 1 通に束ねる。key は
    `plan:<plan_id>:decisions`（その run が planner run として採用した計画）/ `run:<run_id>:decisions`（worker の run・採用に至らなかった
    run）/ `decision:<id>`（run を持たない daemon の決定）。本文は 1 件なら「人の決定が必要: 『<root>』› <段階> › … : <question>（推奨: <label>、
    後戻り: 小|中|大）→ <link>」、複数なら件数と 1 行ずつ。初回は走査の下限（backfill 禁止）より後に出た決定を含む束だけ。束の最古の決定が
    24 時間未回答なら `reminder:<key>` で 1 回だけ再通知（重複排除は `notifications` の `(kind, key)`）。回答・取り下げ・終端の節点の決定は
    鳴らさない。GUI の通知の種類の語は「人の決定を待っている」。
14. **replay**: 回答・取り下げ・revise は既存の `DecisionRow::{apply_answer, apply_withdrawal}` の畳み込みのまま（revise は最後の回答で上書き）。
    unit の戻し（`decision_answered`）・取り下げ（`decision_withdrawn`）は普通の `WorkUnitTransitioned` なので replay は同じ行を作る。
    **R3a より前からある replay の差**: /3 の replan で計画から消えた unit（superseded の行）は最後の版の計画から作り直せない（`work_units` の
    presence の差。R3a の試験 `plan_invalid_replan_feeds_the_note_and_adopts_plan_v2` で見つけた。直していない）。
15. **R3a の試験で見つけた既存の挙動**（直していない）: 人の replan の依頼（`ExecutionHintSet{replan: true}`）で起きた replan の planner run が
    1 回目に不正だと、依頼は `Transitioned{to: running}` で消費済みなので 2 回目の試行が起きない（失敗が起点の replan は起点が残るので
    再試行される）。R3b 以降の生存確認（D10）で「理由なく止まっている」として見つかる形。

## 付記: R3b 実装時の逸脱・明確化（2026-09-29）

R3b（root の計画の承認〈`PlanGate`〉、木の生存確認〈`StallDetected`〉、子の通知の抑止、R3a 付記 15. の修正）で決めたこと。
migration は足していない（schema 31 のまま。`notifications.kind` は制約の無い TEXT なので新しい値 `plan_approval` を足すだけ）。

1. **入口の形**: D8 の `POST /tasks/{id}/execution/plan-gate {action: approve | replan | withdraw, note}`（ADR-0074 D2.4 の phase-gate と
   同じ形、管理系、主体 `human`）。依頼文の `{decision: …}` は `action` の別名として受け付ける（`#[serde(alias)]`）。MCP は
   `task_plan_gate {task_id, action, note?}`（scope `tasks:interact`、主体 `mcp:<client_id>`）。R3a 付記 1. は「節点の中止を伴いうる
   取り下げは MCP に出さない」としたが、計画の承認の `withdraw` は承認待ちの root の上でしか効かない人の判断なので、依頼どおり
   3 つとも `tasks:interact` に置いた。判断と書き込みは `task_ops::plan_gate`（API と MCP が同じ関数を呼ぶ）。
2. **遷移**: `Trigger::PlanGate{plan_id}`（Running → Blocked、reason `awaiting_plan_approval`、attempts 不変）。再開は D8 の
   「`PhaseResume` の再利用」を `PhaseResumeMode` の値を 2 つ足す形にした: `PlanApprove`（reason `plan_approved`）・`PlanReplan`
   （reason `plan_replan`）。途中確認の `phase_continue` / `phase_replan` と reason を分け、途中確認の replan の経路
   （`phase_replan_instruction`）に紛れないようにした。replan は R3a の `plan_invalid` → replan と同じ
   `ExecutionHintSet{replan: true, source: "<by> (plan-gate)", note: "計画の承認で replan: <note>"}` を同じトランザクションで積み、
   次の dispatch が replan の planner run（`max_replans` に数える。note は `replan_reason` に入る）。withdraw は既存の `Cancel`
   （subtree に連鎖）。approve の note は `Answered{question: "計画の承認（ADR-0079 D8）"}` で次の run に渡る。どの操作も
   `worker_progress` に主体と計画 id を 1 行残す。承認待ちの task への `Answer`（`POST /tasks/{id}/answer`・approvals の decide）は 409。
3. **判定の時点**: D8 は「採用と同じトランザクション」だが、R2a / R3a の止め（`apply_tree_plan_holds`）が採用の直後の書き込みなので、
   承認の要否はその後で計算し、`PlanGate` の遷移と `PlanApprovalRequested{plan_id, reasons}` を 1 トランザクションで積む
   （`Continue{planned}` の代わり）。計算に失敗したら安全側に倒して承認を求める（reason `evaluation_failed:…`）。
4. **条件の読み方**（`task_core::tree::plan_approval`、純粋関数。材料は `task_ops::plan_gate::approval_facts` が store から集める）:
   - `has_decisions` = 採用の後にこの節点が出した**未回答の**決定（計画の決定と、採用時の `limit` / `leaf_too_large`）。replan の版では
     回答済みで持ち越した決定は数えない（D8「replan で決定が生じたら」）。
   - `has_review_human_stage` = `review: human` の段階のうち、まだ done でない unit を持つもの（最後の段階の `review: human` は
     途中確認では止まらない〈R1b 付記 13.〉が、D8 の字面どおり承認の条件には数える）。
   - `near_limits` = 段階数・最も多い段階の unit 数・計画の子 task 数・見込みの leaf（木で作った leaf + 決定を待つ leaf + 終わって
     いない子 task × 4）・見込みの木の run（ここまでの run + 終わっていない leaf + 終わっていない子 task × 5〈planner 1 + leaf 4〉）の
     どれかが上限 × `approval_near_limit_ratio` 以上（整数の千分率で比べる。上限は回答の余裕を当てた木の上限）。
   - 理由の文字列は `decisions:<key>,…` / `review_human:<stage>` / `near_limit:<設定名>:<値>/<上限>`（機械が読める。人の文は
     `plan_gate::describe_reasons`）。
   - 対象は `[execution.tree] enabled` で、/3 の計画を採用した root（`tree.parent_unit` を持たない task）だけ。子の計画・/1・/2・
     木が無効なら今までどおり（報告も残さない）。
5. **承認まで何も起こさない**: task は `blocked` なので dispatch されず、`reconcile_tree_units` は承認待ちの親の kind task の unit から
   子を作らない。replan の版で持ち越した走っている子はそのまま走る（止めない。写しは続く）。
6. **承認の要らない計画**: 進めたうえで報告の流れに `kind: progress` の「計画を採用して進めます: <段階の題名を → でつないだもの>」
   （本文は段階ごとの unit）を 1 件だけ書く（`task_core::report::report_for_plan_notice`、報告するノードは担当〈組織にあるとき〉、
   無ければ秘書。組織が無い DB では書かない）。bad_news でないので複製も Discord も無い（U-R3）。
7. **受信箱と表示**: D8 の `AttentionItem::PlanApproval` をそのまま `attention` に足した（`counts.attention` に数える。R3a の
   `decisions` の節とは別。承認は task に紐づく「注意」で、決定は path と選択肢を持つ別の形のため）。要素は `task`・`plan_id`・
   `plan_version`・`reasons`・`summary`・`stages[]`（`key`・`title`・`review_human`・`units[]`）・`decision_ids[]`（同じ節点の未回答の
   決定。`decisions` の節にも出る）・`at`。`ExecutionPhase::AwaitingPlanApproval`、`ExecutionView.plan_approval` /
   `TaskExecutionView.plan_approval`（`plan_id`・`reasons`・`summary`）、`Action::PlanGate`（`Answer` を出さない）。
   GUI は語（「計画の承認待ち」「計画の承認」、通知の種類「計画の承認を待っている」）だけを足した（3 つのボタンは R4b）。
8. **通知**: `NotificationKind::PlanApproval`（`celeris::notify::scan_plan_approvals`、key `plan:<plan_id>:approval`。状態で判定
   するので backfill の下限は使わない）。本文は段階の一覧・理由・その節点の未回答の決定の 1 行ずつ（R3a の `decision_line`）。
   承認待ちの計画の `plan:<plan_id>:decisions` の束は `scan_decisions` が鳴らさない（承認の 1 通に束ねる）。承認の再通知は
   作っていない。承認待ちは質問ではない（`scan_question_blocked` は `task_ops::plan_gate::is_human_gate` で外す）。
9. **生存確認**（D10、`task_core::tree::liveness`）: 見るのは `ready` の木の節点（木の子と /3 の計画を持つ root）だけ。`running` /
   `reviewing` は in-flight、`blocked` は人の質問・途中確認・計画の承認、`draft` は人の受け入れで、いずれも名指しの状態だから。
   `ready` の節点の分類（優先は 走っている > 走れる > 名指しの待ち > 理由なし）:
   - 名指しの待ち: `ready_tasks` に返らない（依存先・一時停止・中止の案件）、この節点の未回答の `self` の決定（種類を問わない）、
     木全体の run 時の上限の決定、答えの無い決定を待つ unit、`blocked(infra)`、非終端の子を待つ unit、同時の子の空き待ち。
   - 走れる: 計画が無い（gate・planner・atomic）、planner が次に走る（人の replan の依頼・途中確認の replan・下の 11. の再試行）、
     leaf が `ready` / `needs_continuation`、子の終端の写し待ち、子の生成待ち、replan の余地のある失敗、unit がすべて終わった。
     「走れる」は信じる（容量・quota 待ちは止まりではない）。準備の失敗の繰り返しは F5-fix7 が task を blocked にする。
   - 理由なし: 子の無い / 見つからない子を待つ unit（`child_missing`）、止めている決定も次の planner も無い `blocked(decision)`
     （`decision_released`。R3a 付記 15. の形）、task が ready なのに `blocked(question)` 等の unit、replan の余地の無い失敗、
     pending の unit だけ（`nothing_runnable`）。
   - 時間の数え方: daemon のメモリに「理由なしと最初に見た時刻」と節点の最後の event の seq を持ち、seq が変われば数え直す
     （再起動でも数え直す = 安全側）。確認は 30 秒ごと（`LIVENESS_CHECK_INTERVAL_SECS`）なので、検出は `liveness_timeout_secs`
     の後の最初の確認（600〜630 秒）。
   - 1 回だけ: `Event::StallDetected` を節点に積み、節点の最後の event が `StallDetected` の間は繰り返さない（何か起きて理由なしに
     戻ったら、また数える）。障害通知は R2b の `tree-infra:` と同じ経路（dispatcher が `NotificationKind::TaskFailed` を key
     `tree-stall:<task_id>:<StallDetected の seq>` で 1 件、本文「障害（stall）: …」と path）。D10 の「`BadNews`」の報告は作らない
     （R2b と同じ。人に届く経路は 1 つにする）。
   - `Event::StallDetected` に `reason`・`since`（RFC 3339）・`path` を足した（`serde(default)`。R1a の Event は本番で未発行）。
     D10 の `stall_secs` は設定名 `[execution.tree] liveness_timeout_secs`（既定 600、60 以上）。GUI の「理由なく止まっています」は R4b。
10. **子の通知の抑止**（D11）: `scan_task_failed` は木の子を鳴らさない（work の失敗は親の replan、基盤の失敗は作り直しと `tree-infra:`
    の障害通知が引き受ける）。子の run の悪い知らせ（`record_run_report` の bad_news の秘書への複製）も `scan_bad_news` が鳴らさない
    （報告の流れには残る）。子の `TaskReady`（R1c）・取り込み（R1c）は元から無い。子の質問・途中確認・決定は人が要るので鳴る。
    key の形はどれも変えていない。
11. **R3a 付記 15. の修正**: planner の試行が拒否されて「もう一度だけ試します」（`task_ops::tree::PLANNER_RETRY_PREFIX`）が残り、
    その後に planner run が始まっていなければ（`task_ops::tree::planner_retry_pending`）、`wu_dispatch_gate` は起点を問わず
    `RunPlanner{replan: true}` を返す（1 回目で `replan_gate` を通っている replan の続きなので上限は見直さない）。人の依頼
    （`ExecutionHintSet`）・途中確認の replan・計画の承認の replan は 1 回目の `Transitioned{to: running}` で消費されるので、以前は
    2 回目が起きず、`blocked(decision)` の unit が回答済みの決定の後ろで理由なく止まった。生存確認はこの印を「走れる: planner」と読み、
    印の無い同じ形を `decision_released` として捕まえる（回帰の試験で両方を確かめた）。
12. **replay**: 新しい reason（`awaiting_plan_approval` / `plan_approved` / `plan_replan`）は attempts を動かさない。計画の承認の
    replan で /3 の計画を同じ key で書き直した試験で、`work_units` の replay の差（runs / seq / phase / 統合 WU の presence）が出た。
    R2b / R3a 付記 14. と同じ「/3 の replan の行を events だけから作り直しきれない」系統で R3b では直していない（R4a）。

## 付記: R4a 実装時の逸脱・明確化（2026-09-29）

R4a（木と roll-up の API、roll-up の純粋関数、案件の root の合計、`metrics/execution?group_by=depth`、段階の途中報告の子の要約、
R3a / R3b から持ち越した replay の差）で決めたこと。migration は足していない（schema 31 のまま）。本文の決定は変えていない。

1. **パスは `GET /tasks/{id}/task-tree`**（D11・§7 R4a の `GET /tasks/{id}/tree` からの逸脱）: `GET /tasks/{id}/tree?repo=&path=` は
   ADR-0043 D6（Phase 52）の作業ツリーの閲覧（`TreeView`）が既に使っていて、GUI のファイルタブが叩いている。同じパスに別の形を返すと
   既存のクライアントが壊れるので、木は別名にした。クエリは `root`（真偽値。既定 `false` = 問い合わせた task の subtree、`true` = 木の
   root から）だけ。作業ツリーの閲覧は変えていない（試験 `legacy_task_is_a_single_node_tree` の末尾で 404 のままを確かめた）。
2. **置き場**: 純粋関数は D11 の名前どおり `task_core::tree_metrics::{rollup, node_metrics, by_depth}`（`RollupMetrics` /
   `RollupNodeFacts` / `SubtreeMetrics` / `DepthRollup`）。入力は D11 の `&TreeSnapshot`（R3b で生存確認の事実の型として使った名前）では
   なく節点ごとの `RollupNodeFacts`（`runs` の索引の行・`work_units` の行・`quota`〈events の `QuotaEstimated` を
   `execution_metrics::summarize` と同じ規則で畳んだもの〉・未回答の決定の数・木の親・深さ）。store から集めるのは
   `task_ops::tree_view`（§7 R4a の「触るファイル」の `task-api/src/projects.rs`・`task-ops/src/phase_report.rs` は存在しないので、
   API・案件の合計・深さ別の指標・途中報告が同じモジュールを呼ぶ形にした）。
3. **数の定義**（D11 の列挙の読み方）:
   - run は `runs` の索引の role（`worker` / `planner` / `reviewer` / `wrap_up`）で数える。`runs` は reviewer を除く（`max_tree_runs` と
     同じ）、`reviewer_runs` と `reviewer_cost_usd` は U-R7 の指標。repair の run は worker に入る（R2a の `TreeCounters` と同じ）。
   - トークンは input + output（cache を含めない。`TreeCounters.tokens` と同じ）。定価は `Usage.cost_usd` の和、token を持つのに定価の無い
     run が 1 件でもあれば `cost_usd_complete = false`（和では論理積。D11 の「`cost_usd_complete` の伝播」）。
   - 壁時計は **「最初の run の開始 → 最後に終わった run の終わり」**（D11 の「最初の dispatch から最後の終端まで」を、events に時刻が無い
     ADR-0072 E5 の逸脱と同じ理由で run の索引の時刻で読んだ）。和では最小の開始と最大の終わり、`wall_ms` はその差。実働時間は `busy_ms`
     （終わった run の長さの和）。走っている run は `runs_in_flight`。
   - leaf は `work_units` の行のうち統合・repair・kind task を除き、superseded / cancelled も除いたもの（done / total）。子 task は kind task の
     unit（同じく superseded / cancelled を除く）。木の上限の `leaves`（生涯で作った数、R2a）とは別の数で、上限の使用率は `limits` に
     `TreeCounters` の値のまま出す。
   - 未回答の決定は、その節点が出した `decisions` の行（`status = open`）。
   - **D11 の「人を待った時間」は出していない**（途中確認・承認・質問で `blocked` だった区間の長さは events の時刻〈`EventRow.ts`〉から
     作れるが、R4a の範囲の API で使う場面が無いので見送った。R4b で GUI が要るなら同じ `RollupMetrics` に足す）。
4. **節点の表示用の導出値 `TreeNodePhase`**: Execution 節の `ExecutionPhase`（計画・実行・修復・検証・途中確認・承認待ち）があればそれ、
   無ければ 節点の `self` の未回答の決定（`held_on_decision`）→ `blocked(infra)` の unit（`blocked_infra`）→ 子待ち（`awaiting_children`）→
   `blocked(decision)` の unit（`held_on_decision`）の順。終端は無し。状態機械には足さない（R1b の `AwaitingChildren` と同じ扱い）。
   `ExecutionPhase` を引くために `task_ops::view::execution_phase_of` を足した（Execution 節の組み立てと同じ関数）。
5. **木の上限の使用**（`limits`）は view の根が木の root のときだけ（`?root=true`、または root を問い合わせたとき）。`max_*` は
   `raise-once` / `replan` の回答の余裕を当てた値（`limits_with_allowances`）。API は `[execution.tree]` を知らなかったので
   `ApiSettings.tree_limits`（celeris が設定から渡す。既定は無効）を足した。挙動には効かない（`tree_enabled` と上限の表示だけ）。
6. **`TaskDetail.tree` は足していない**（§7 R4a の範囲の列挙からの逸脱）: `TaskDetail.task.tree`（`TreeInfo`）は R1a から既に出ていて、
   木の全体は新しい endpoint で引ける。詳細の応答を重くしないため（節点ごとに `events` を読む）、R4b で GUI が要ると分かってから決める。
7. **案件の合計**（`GET /projects/{id}` の `root_totals`）: root task = `parent_id` が無く、木の子でも対話でも裏方（`support_kind`）でもない
   task（R5a の `is_root_task` の読み。R5a で述語を置き換えるときに揃える）。数は `root_tasks` と状態ごとの `by_status`、合計は root task
   ごとの subtree（`tree_tasks(root)`）の `own` の和。**quota は数えない**（案件のページは頻繁に開かれるので events を読まない。quota は
   `task-tree` と `metrics/execution` で見る）。範囲は `tasks[]` と同じ上限（2,000 件）。
8. **`group_by=depth`**: 深さは `tree::depth_of`（木の無い task は 1）。各 group に `rollup`（その深さの task の自分の分の和）を付ける。他の
   `group_by` には付けない（互換。`api-v1.schema.json` は追加だけ）。索引の集計とイベントからの参照実装の一致の試験
   （`indexed_summary_matches_event_reference_for_all_groups_and_since`）に `depth` も入る。
9. **子の要約（D5 / D11「子 task の完了の要約が親の段階の途中報告に入る」）**: `PhaseReport.child_units`（1 行ずつ、固定の書式
   `<key> <子の題名>: <子の状態> / <n> run（reviewer <m>）/ $<定価>[（不完全）] — <子の最新の報告の見出し | 報告なし>`、未作成の unit は
   `<key> <unit の題名>: 未作成（<unit の状態>）`）。run と定価は子の subtree（孫を含む）の合計、見出しは報告の流れ（ADR-0034）の子の
   最新の `headline`（LLM なし）。途中報告（`PhaseReported`）は ADR-0074 D2.3 のとおり**停止点の段階**（`review: human` / `pause_after`）で
   しか作られないので、子の要約もそこにだけ入る（停止点でない段階の完了に新しい報告は足していない）。16 KiB の切り詰め（SD-3）の
   落とす順は `diff_stat` → `integration` → `phases_done` → `work_units` → **`child_units`** → `next_phase_work_units` → `artifact_paths`
   （子の要約は WU の段落より後まで残る）。Markdown の成果物にも「## この段階の子 task」の節を足した。dispatcher の変更は
   `build_phase_report` で `task_ops::tree_view::stage_child_summaries` を呼ぶ数行と Markdown の節だけ。
10. **replay の /3 replan の差の修正**（R2b 付記 8.・R3a 付記 14.・R3b 付記 12.）: `rebuild_work_units_and_runs` は最後の版の計画だけから
    行を作っていたので、replan で計画から消えた unit と統合 WU（superseded の行）が無く、同じ key で書き直した unit の `runs` / `seq` /
    `phase` が食い違っていた。すべての版を畳み込むようにした: 行はその key が初めて現れた版の形で作り、2 版目以降の `ExecutionPlanned`
    で `task_ops::execution::replan` と同じ書き換え（`apply_replan_step`: 残る未完了の行の `plan_id` / `depends_on` / spec /
    `needs_decisions` と `runs` / `continuations` / `retries` / `last_run_id` の 0 戻し、子の結び付きの解除、統合 WU の依存の持ち越し、
    新しい行の初期状態）を当てる。**`seq` / `kind` / `phase` は書き換えない**: store の `update_work_unit_tx` は `seq` と `kind` の列を書かず、
    replan は既存の行の `phase` を変えないので、行は最初に作った版の値のまま（R2b の replay は `seq` を新しい版の並びにしていたが、それが
    一致していたのは試験の並びがたまたま同じだったから）。変更は `task_ops::replay` の中だけ。R3a / R3b が外していた 2 つの試験
    （`plan_invalid_replan_feeds_the_note_and_adopts_plan_v2`・`approve_replan_and_withdraw_have_their_effects`）は `assert_replay_is_clean`
    （`work_units` を含む差分 0）にし、/2 の replan で工程と unit が消え、unit が別の工程へ移り、新しい unit が足される純粋な回帰
    （`replay_rebuilds_units_dropped_or_rewritten_by_a_phased_replan`。superseded の行を消した索引が `--apply` で戻る）を足した。
11. **見つけた既存の不具合（直していない。F5-fix8 が同じファイルを直している最中のため）**: `task_ops::execution::replan` は残る unit の
    行の `phase` を新しい版の段階に書き換えない。replan で unit が別の段階へ移ると、行の `phase` は古い段階のまま（上の 10. の replay は
    この実際の値に合わせた）。R3b の試験（`approve_replan_and_withdraw_have_their_effects`: b を s2 → s1 へ移す replan）では、b の行は
    `phase = s2`・spec の段階は s1 で、`integrate-s1`（依存 [a, b]）は b が done になる前に統合を終え、`integrate-s2` は superseded になった。
    git の作業場所では **b の WU ブランチがどの統合にも merge されない**（成果が Task ブランチに入らない）形になる。直し方の提案: replan の
    `Some(existing)` の枝で `row.phase = wu_spec.phase.clone()`（/2・/3）にし、replay の `apply_replan_step` も同じく `phase` を新しい版に
    する（`seq` は列が書かれないので今のまま）。

## 付記: R4b 実装時の逸脱・明確化（2026-09-29）

R4b（GUI: 「木」タブ、受信箱の「決定」「計画の承認」、タスク詳細の止まっている理由と計画の承認、案件ページの root task の一覧、
語の変更）で決めたこと。migration なし（schema 31 のまま）。本文の決定は変えていない。

1. **API の追加（1 欄だけ）**: `TaskTreeNode.stall?`（`TreeNodeStall`: `reason`・`since?`・`detail`）。R4a の木の節点には D10 の
   「理由なく止まっている」を知る欄が無く、GUI が節点ごとに events を引き直すことになるため、`task_ops::tree_view` が既に読んでいる
   節点の events から決める純粋関数 `tree_view::current_stall`（R3b 付記 9. と同じ読み: 最後の event が `StallDetected` で終端でない間。
   何か event が積まれれば消える）を足した。`api-v1.schema.json` は追加だけ（35 行）。タスク詳細（木を引かない）は同じ読みを
   `GET /tasks/{id}/timeline`（既に引いている）の最後の event で行う（`~/lib/tree.ts::currentStallFromTimeline`）。
2. **「木」タブ**（D14）: タブ名は「木」。**木の無い task でも出す**（隠さない）: R4a の API は 1 節点の木を返し、自分の run・reviewer・
   定価・壁時計の roll-up はどの task にも意味があるため。タブを開いたときだけ `GET /tasks/{id}/task-tree?root=true` を引き（節点ごとに
   events を読むので他のタブでは叩かない）、root から木全体を出して今の task に印を付ける（子から開いても文脈が見える。上限の使用は
   root を含む view にだけ出る）。節点は前順の縦の一覧を深さで字下げ（モバイルでも同じ。字下げは 3 段で止める）、leaf は段階ごとに
   `<details>` へ折りたたむ（統合 unit は出さない）。子は `/tasks/<id>?tab=tree` へのリンク。**本体は `React.lazy`**（ADR-0055 の
   task 系ルートの初回 JS 532 KB の予算。R4b の前 528.6 KB → 後 528.9 KB）。`TaskDetail.tree` の要約（R4a 付記 6.）は足していない。
   §7 R4b の「root の概要の木の要約」は、概要に木を引かせない（重い）ため、止まっている理由の帯（下の 4.）と案件ページの root の
   roll-up（5.）で代える。D11 の「人を待った時間」は API に無いので出していない。
3. **受信箱**: 「決定」（`decisions[]`）と「計画の承認」（`attention[]` の `plan_approval`）を独立の節にした（承認は `counts.attention`
   に数えられたまま「注意」の節からは外す。3 つのボタンと計画の見取り図を持つため）。決定は パンくず（`decisionBreadcrumb`: root の
   題名から各段の段階・子の題名・unit を `›` でつなぐ）・問い・選択肢（推奨に印を付け、既定で推奨を選択）・後戻り・待っているもの・
   経過時間と、その場で「答える」（`option` + 任意の `note`）/「取り下げる」（`note` を `reason` に）。**自由記述は `kind = choice` だけ**
   選べる（daemon の決定は `option` 必須。R3a 付記 8.）。`revise` の入口は GUI に出していない（回答済みは受信箱から消えるため。
   必要なら R5）。**2026-10-09 web 付記**: `web/` のタスク詳細「概要 → 判断 → 決定」に、回答済みの choice を確認付きで
   変更する入口を追加した。受信箱・チャットの決定カードから同じ詳細へ移れる。回答者・日時・選択肢と、ページ取得した
   `decision_answered` イベントの記録順による回答履歴（最後が有効）を表示する。結果は `effect` と `notified_children` から表示し、
   通知先の子タスクへリンクする。非 choice・未回答・取り下げ済みは変更不可の理由を表示し、終端タスク等の 409 は API の拒否を表示する。
   既存の `gui/` の入口は変更していない。計画の承認は「この計画で進める / 計画を立て直す（指示が必須）/ 取り下げる」で、送り先はタスク詳細と同じ
   `/tasks/:id` の action（`intent=plan_gate`）。ボタンは celeris が `actions` に `plan_gate` を入れたときだけ出す。409 / 422 は
   celeris の文言をそのまま出す（`ErrorFlash`。422 の欄の誤りは欄の下）。
4. **タスク詳細**: どのタブからも見える位置に「止まっている理由」の帯（`TaskHoldBanner`、lazy）: 理由なし（stall。daemon の分類の語と
   `detail`）→ 計画の承認待ち → `blocked(infra)` の unit → `blocked(decision)` の unit の順（R4a 付記 4. の `node_phase` と同じ優先）。
   決定は受信箱へ、承認は「実行の形」へ、どれも「木で見る」へのリンク。F6 の「実行の形」カードは `plan_approval` があれば
   gate の対象外の形でも出し、承認の理由と同じ 3 つのボタンを出す（その間は分解の操作を隠す）。`blocked(infra)` の unit の人の
   「再試行」の入口は API が無いので出していない（R5 以降。R2b / R3b の未解決のまま）。
5. **案件ページ**（D13 / D14）: root task（`parent_id` が無く、対話でも裏方〈`support`〉でもない。R4a 付記 7. と同じ読み）の一覧を
   依頼の直後に置き、状態・導出値・止まっている理由・未回答の決定と、root ごとの `GET /tasks/{root}/task-tree` の subtree の roll-up
   （先頭 20 件まで。超えた分・失敗した分は状態だけ）、見出しの下に `root_totals`。「root task を作る」は既存の「タスクを足す」
   （`POST /tasks` + `project_id`。親の無い task = root task）をそのまま使う。**案件計画の DAG・「計画を見直す」・「案件計画を
   提案させる」・途中目標の指定は出さない**（「この方針で進める」は `mode = decompose` 固定）。途中目標は「以前の途中目標
   （読み取り専用）」として題名・状態・説明だけを出す（作成・Go / 再設計・一時停止 / 再開 / 中止・判定・途中目標へのタスクの追加を
   外した。途中目標が 0 件の案件では節ごと出さない）。action の milestone 系の intent と `projects-admin.server.ts` は残した（API の
   410 化と一緒に R5a で外す）。
6. **語**（D6）: 画面の「配送」をすべて改めた（対応は下表）。`gui/app/celeris/types.ts` は celeris の doc コメントから生成した注釈で
   画面に出ないので対象外（API の欄名 `delivered_release` も互換のため変えない）。試験 `gui/test/unit/wording.test.ts` が `app/`
   （`help.tsx` を含む）と画面用の fixture を grep して 0 件を確かめる。

   | 以前 | R4b |
   |---|---|
   | 成果は配送済み（release …）だがレビューで不合格 | 成果は main に取り込み済み（release …）だがレビューで不合格 |
   | 配送済み（release に昇格済み） | main に取り込み済み（release に昇格済み） |
   | （無し） | 成果の取り込み（main へ）/ 成果の取り込み（親『<題名>』の段階『<段階>』へ）（「木」タブの見出しの下） |

   Discord の失敗通知の本文（`crates/celeris/src/notify.rs` の `task_failed` の文面）も同じ語に改めた（試験 `crates/celeris/tests/notify.rs`
   の期待も）。ADR-0051 の部署レビューの取り込み（`crates/celeris/src/delivery.rs`）が作る repair task の題名「配送の局所修復」は
   task のデータで GUI の語ではなく、repair の照合にも使われうるので変えていない（R5 で ADR-0051 の語と一緒に見直す）。
7. **mobile-audit の検査の直し**: タスク詳細のタブが 6 つになって 393px で横にはみ出すようになり、`touch-scroll` の検査が「Tab 歩行で
   末尾のタブへフォーカス → ブラウザがタブの行を右端までスクロールしたまま → 右→左のスワイプではもう動かない」を違反にした。
   検査は文書全体を先頭へ戻してから払う作りなので、同じ理由でコンテナ自身も `scrollLeft = 0` に戻してから払い、判定後に元へ戻す
   ようにした（タブの行そのものは指で両方向に払える）。1 文字の「木」のタブは幅 44 を満たすよう `min-w-11` を足した。
## 付記: R5a 実装時の逸脱・明確化（2026-09-29）

R5a（案件計画の撤去、途中目標の凍結、`is_root_task`、subtree の一時停止、CoS の指針、`stages_hint` の書き込み口）で決めたこと。
**migration は足していない（schema 33 のまま。次の空きは 0034）**。行は 1 つも書き換えない（凍結）。

1. **410 の形**: 撤去した入口は `ApiProblem::gone` の 410（`type: urn:celeris:problem:removed_by_adr_0079`、`code: removed_by_adr_0079`、
   `adr: "ADR-0079"`、代わりの入口の `instead`）。**本文も id も読まない**（知らない案件・途中目標でも 404 ではなく 410。ULID でない id も 410）。
   管理系のままなのでトークンが無ければ先に 401。対象: `POST /projects/{id}/plan`（両 mode。detail は D13 の文言）、
   `POST /projects/{id}/project-plan/{version}/decide`、`POST /projects/{id}/milestones`、`PATCH /milestones/{id}`、
   `POST /milestones/{id}/{cancel,pause,resume}`、`POST /plans`（U-R6）。**`POST /milestones/{id}/decide`（ADR-0038 の判定）も 410**
   （D13 の表に無いが、判定 run と `MilestoneReady` をやめるので入口だけ残すと人の `ok` が計画 run〈`kind = plan`〉を起こしてしまう）。
   `PATCH /projects/{id}` の `auto_advance` は値に関わらず 422（`field: auto_advance`。他の欄と一緒でも全体を拒む）。
2. **型は schema に残す**: 撤去した入口の要求・応答の型（`ProjectPlanBody` / `ProjectPlanAccepted` / `ProjectPlanDecideBody` /
   `ProjectPlanDecided` / `MilestoneCreateBody` / `MilestonePatchBody` / `MilestoneDecideBody` / `MilestoneDecided` / `MilestoneLifecycle` /
   `NewPlanSpec`）は `api-v1.schema.json` から消していない（GUI の生成型と、並行して入る R4b の画面のコードを壊さないため）。
   `MilestoneLifecycle` は `task_ops::lifecycle` から消したので、同じ形の schema 用の型を `task_api::lifecycle` に置いた。R5b 以降で外す。
3. **「途中目標の一覧」の既定非表示（U-R8）**: 途中目標を一覧で返す API は `GET /projects/{id}` の `milestones` だけ（`GET /milestones` は
   存在しない。D13 の「`GET` は履歴として残す」はこれ）。R5a 以降は途中目標の行はどれも書けない（凍結）ので、**凍結 = 全行**とし、
   `?include_frozen=true` のときだけ全行（と、案件計画の版があれば `project_plan` の DAG）を返す。既定は `milestones: []` と
   `milestones_frozen`（行の数）。R0 の「21 行が非終端」は本番の読み取りで確かめると**行の総数**で、非終端は agent-platform の 7 行
   （approved 5・in_progress 1・proposed 1）、pluvio-jp572bat の 4 行はすべて終端（reached 3・redesigned 1）。`GET /tasks?milestone=` と
   `tasks.milestone_id` はそのまま読める。
4. **`is_root_task`**: `task_core::is_root_task` = `project_id` あり・`parent_id` なし・木の子でない（`tree.parent_unit` なし。採用で
   `parent_id` を書き換えない子も除く）・対話でも裏方（`support_kind`）でもない。R4a の `tree_view::is_project_root_task` はこれに一本化した
   （結果は同じ）。D13 の「execute」は、`kind = plan`（既存の案件の分解 task）・`approval`・`review` を `support_kind` が裏方として除くので
   別の条件にしていない。`ProjectTaskView` / `TaskSummary` / `TaskDetail` に `is_root_task`。旧 `is_milestone_task` の他の使い道（途中目標の
   自動作成・Go・inbox の提案の束ね）はこの述語か削除に置き換えた。
5. **subtree の一時停止の置き場**: `Task.paused_at`（`json` 列の中。migration なし）と `Event::Edited{fields: ["paused_at"], by: "human"}`
   （新しい Event の型は足していない。replay は状態と attempts しか見ないので差分 0）。**子孫には書かない**: `ready_tasks` が
   祖先（`parent_id`、無ければ `tree.parent_unit.task_id`。32 段・循環で打ち切り）を辿り、自分か祖先が `paused_at` を持つ、または祖先が
   止まっている案件（paused / cancelled / archived）に属するなら返さない。一時停止の後に作られた子（計画の unit から daemon が作る子 task・
   委譲の子）も止まる。`running` の task の並列 WU の 2 本目以降も同じ判定（`TaskStore::halted_by_pause`）で起こさない。
   **走っている run は終わるまで走る**（ADR-0044 D6 の案件の一時停止と同じ意味。worker を止めたいなら中止）。`reviewing` の最終レビューと人の
   操作は止めない。対話 task は一時停止できない（409。止まっている案件でも対話を起こす ADR-0044 D6 と同じ理由）。子を個別に `resume` しても
   祖先が止めていれば止まったまま（子自身は `paused_at` を持たないので 409）。`TaskDetail.paused_by` で止めている task を示す。
   Action（`Action::Pause` など）は足していない（GUI の押せるかどうかは R4b が `paused` / `paused_by` と 409 で決める）。
6. **案件の停止は子孫にも効く**: 上の祖先の判定で、`project_id` を持たない子孫も祖先の案件が止まっていれば dispatch されない（以前は
   `project_id` だけを見ていた）。並列 WU の 2 本目以降も案件の一時停止で起きなくなった（以前は走っている task の 2 本目は起きていた）。
   案件の中止は従来どおり属する task を `project_cancelled` で中止し、木の子へは R1b の `parent_cancelled` で連鎖する。**案件の中止は
   非終端の途中目標の行も `cancelled` にする**（凍結の唯一の例外。案件ごと終わるため。本番の非終端 7 行は案件 agent-platform が active の
   間は動かない）。
7. **既存の paused / cancelled の途中目標の行**による dispatch の抑止（ADR-0044 D6）は残る（D13。新しく paused にする入口は無い）。
   Go（`milestones_awaiting_go_locked`）と ADR-0077（`mark_milestone_dispatched` / `auto_reach_done_milestones` と store の
   `milestones_auto_reach_candidates`）は削除。`task_ops::add` の途中目標の自動作成と store の `create_task_with_milestone`、
   `project_set_auto_advance` も削除。
8. **判定 run と通知**: celeris の `milestone_review::schedule`（モジュールごと）・dispatcher の `absorb_milestone_proposal`・
   `notify::scan_milestone_ready` を削除。`NotificationKind::MilestoneReady` は既存の行を読むためだけに残す。秘書の返事の通知
   （`secretary_reply`）が「`milestone_id` を持つ task の返事は `milestone_ready` が知らせる」として黙っていたのをやめた（知らせる側が無い）。
   dispatcher の案件計画 run の取り込み（`finish_project_plan_run`）も削除: 残っていた案件計画 run が review を通っても Plan kind の
   「計画が読めない」と同じ `ReviewFail` になり、提案は作られない（本番の案件計画 run は 1 件で `failed`）。
9. **読み取りとして残したもの**（R5b / R6 の回収で外す）: `task_ops::project_plan::{plan_state, dag_view}`（凍結した DAG を
   `include_frozen=true` で読む）、`task_ops::milestone_review::{find, latest_proposal, review_state}`（案件ページと Console）、既存の
   レビューの対話 task のための `run_extras` の途中目標の文脈、worker の案件計画 run のプロンプト（`claude_code.rs`。作る入口が無い）、
   `task_core::project_plan` の型、inbox の未決の提案の束ね（本番は 0 件）。gate の「未決の案件計画の draft は個別に accept させない」は
   外した（一括の決定が 410 なので、残っていても取り残さない）。
10. **CoS（D12）**: preamble の `actions_instructions` と秘書の対話の節を書き換えた（1 依頼 = 1 `create_task`、大きさ・段階の数を判断しない、
    範囲を狭めない〈Phase 1〜4 はすべて書く〉、人が名指しした段階だけ `stages_hint`、独立な依頼は 2 つ・依存するなら 1 つ、`project` は既存の
    方向から・`propose_project` は新しい方向を名指ししたときだけ、`pause_after` は人が頼んだときだけ、途中目標は作らない）。
    `execution: compound` のヒントの説明と「1 時間以内なら 1 つ」の目安を消した（`execution` 欄は互換のため読む）。
    **ADR-0063 Phase 109c A の「調査の対象が 5 を超えたら対象ごとにタスクを分ける」は D12 と矛盾するので**「依頼が 1 つなら `create_task` は
    1 つのまま、対象ごとの分割は planner」に書き換えた（受け入れ条件の書き方〈対象ごと・「未確認」〉の案内は残す）。
11. **`add_milestone` と `create_task.milestone`**: `ConsoleAction::AddMilestone` を型から外し、`task_worker::result_report` が
    `type: "add_milestone"` を `malformed` に「add_milestone は廃止（ADR-0079）: 途中目標は root task の段階で表す。依頼は create_task 1 つにし、
    人が名指しした段階は create_task.stages_hint に書く」（`ADD_MILESTONE_RETIRED`）で落とす（`ActionsOutcome.failed` の kind は既存の
    malformed と同じ `unknown`。対話の返事の「実行できなかった action」に出て人に見える。同じ結果の他の action は実行される）。
    **`create_task.milestone` も外した**（CoS には途中目標を見せないので書けない値。旧い結果ファイルの `"milestone"` は未知の欄として読み飛ばし、
    action は落とさない。`stages_hint` を足すと `clippy::large_enum_variant` に掛かったのもある）。CoS の文脈 `active_projects[].milestones` は
    常に空（protocol の欄は互換のため残す）。
12. **`stages_hint` の書き込み口**: `NewTaskSpec.stages_hint`（`POST /tasks`・`celerisctl add` の JSON）と CoS の `create_task.stages_hint`。
    `Task.routing.stages_hint` にそのまま写る（人でも CoS でも同じ。出自は `routing` の他の欄が持つ）。形の検証だけ（16 件まで、`title` は
    空白以外の 1〜120 文字、`scope` は 2,000 文字まで。違反は 422。CoS なら action が理由付きで落ちる）。`retry` の複製は `routing` ごと
    引き継ぐ既存の規則のままなので、`stages_hint` も引き継ぐ。
13. **CLI**: `celerisctl projects plan approve|reject` を削除。**`celerisctl plan`（DB に直接 `kind = plan` を作る運用の道具）は残した**
    （U-R6 は HTTP の `POST /plans`。一本化するかは人の判断。R5b の未解決に書く）。
14. **GUI（R4b と並行のため最小）**: `projects-admin.server.ts` の撤去した API の中継（`createMilestone` / `patchMilestoneStatus` /
    `decideMilestone` / `decideProjectPlan` / `startProjectPlan` / `cancelMilestone` / `pauseMilestone` / `resumeMilestone`）と
    `projects.$id.tsx` の action の対応する `intent` を外した（来れば 400 `unknown intent`）。画面は変えていない（R4b が案件計画の UI を隠す）。
    案件ページの loader は `include_frozen` を付けないので、凍結した途中目標は既定で出ない（U-R8）。R4b の「以前の途中目標（読み取り専用）」は
    `?include_frozen=true` で読むこと（件数は `milestones_frozen`）。`/plans/new`（`POST /plans` の画面）は nav・help と並んでいて R4b と
    衝突しやすいので残した（celeris の 410 の文言がそのまま出る）。R5b で外す。

## 付記: R5b-prep 実装時の逸脱・明確化（2026-09-29）

R5b（本番の移行と dogfood）が要るコードの入口（人の /3 計画の API・CLI、`tree adopt`、R5a の後片付け）で決めたこと。
**migration は足していない（schema 33 のまま。次の空きは 0034）**。本番の DB・設定・サービスには触れていない。

1. **人の計画の入口**（R1a 付記 5.・R2a 付記 4.・R3a 付記 3. の「R5b で配線するときに決める」を閉じる）:
   `PUT /tasks/{id}/execution-plan` を足した（`POST` と同じ操作。どちらも新規だけ）。検証の上限は **daemon の実効の上限**
   （`ExecutionLimits { tree: ApiSettings.tree_limits, ..default }`。celeris の `dispatch_config` も `[execution.tree]` 以外は
   既定なので同じ値）。`celerisctl execution plan set`（別名 `put`）は `--config`（省略時は `CELERIS_CONFIG`）の
   `[execution.tree]` を読む。**既定の設定ファイルを暗黙に読まない**（試験や別の DB に対する操作が本番の設定を拾わないため）。
   設定が無ければ木は無効で、/3 は従来どおり `TreeDisabled`。判断は `task_ops::execution::adopt_human_plan` 1 か所。
2. **planner の計画と同じ経路**: unit の gate（`task_ops::tree_plan::unit_gate_plan`）と採用の直後の止め
   （`task_ops::tree_plan::plan_hold_writes`: `UnitGateOverridden`・`leaf_too_large` / `limit` の決定・計画の決定・答えの無い
   決定を待つ leaf の `blocked(decision)`）は dispatcher から task-ops に移し、**planner の経路（dispatcher）と人の経路が同じ
   関数を呼ぶ**。R2a 付記 4. の「人の計画には unit の gate をかけない」は改める（人の計画にもかける。`adopt` は構造上の理由なので
   `adopt` の unit は下げられない）。違いは 3 つだけ:
   - 計画の決定の出どころは `DecisionOrigin::Human`、`raised_by.run_id` は無し。通知は run を持たないので、`scan_decisions` が
     決定を持つ人の計画の版を引いて `plan:<plan_id>:decisions` に束ねる（1 件ずつ `decision:<id>` にしない）。
   - 計画の上限（段階の数・段階あたり・子 task・`max_depth`）の違反は **422**（planner の最後の試行のように緩めて採用し
     `kind: limit` で止める、はしない。人は計画を直せる）。unit の gate の上げる・下げるで上限を超える分は planner と同じく
     緩めて採用し止める。
   - **1 トランザクション**（新しい `TaskStore::execution_plan_adopt_tree`: 計画・行・`ExecutionPlanned` の後に止めと採用の
     event、採用する task の書き換え）。planner の経路は planner run の lease を持つ間に 2 つの書き込み（採用 → 止め）をするが、
     人の `PUT` は `ready` の task にも来るので、間に dispatcher が止める前の unit や `adopt` の unit を拾わないようにした。
3. **PlanGate（D8）を人の計画には当てない**（依頼の「決めること」）: 人が書いて `PUT` した計画は、書いた人がその場で承認した
   ものとみなす。`PlanApprovalRequested` も `blocked(awaiting_plan_approval)` も作らない。代わりに root の /3 なら報告の流れに
   「計画を採用して進めます: <段階>」を 1 件残し（`plan_gate::human_plan_notice`。U-R3 と同じく Discord は鳴らさない）、承認が
   要る形（`plan_approval` の理由: 決定・`review: human`・上限に近い）だったならその理由を本文に書く。**決定への回答は承認と別**
   なので、決定の要求は通知・受信箱に出る（答えの無い決定に依存する unit だけが待つ）。部をまたぐ子の認可の質問（ADR-0074 F4b /
   U-R2）も人の計画には出さない（書いた人が認可の主体。SPEC §3.1）。報告の組み立ては `task_ops::plan_gate::record_plan_notice`
   に移した（dispatcher と共有）。
4. **採用（adopt、D15）の条件と応答**（`task_ops::tree_adopt`）: 対象は同じ案件の execute の仕事の task（対話・裏方は 422
   `adopt_target_kind`）、計画を持つ task 自身でも祖先でもない（`tree.parent_unit` と `parent_id` を辿る。422 `adopt_ancestor`）、
   他の木に属さない（`tree` を持つ、または自分が木の root = `tasks.root_id` が自分の子孫がある。409 `adopt_target_in_tree`）、
   unit が kind task・同じ段階・`adopt` にこの id（422 `adopt_unit_not_task` / `adopt_stage_mismatch` / `adopt_id_mismatch` /
   `adopt_unit_not_found`）、unit の行が `pending` / `ready` で子を持たない（409 `adopt_unit_not_open`）。要求と計画の食い違いは
   422、状態の食い違いは 409（`OpsError::TreeAdopt{conflict, code}`）。
5. **終端でない task は採用しない**（依頼の「決めること」）: 採用できるのは **`done` か `failed`**（成果を持つ終端）だけ。
   - `failed` を含めたのは R5b の Phase 2（01M3MZKB3DFYJNBH015MJGQ0BT）が **`failed`（`review_fail`: main の祖先の検査だけが不合格）
     のまま、人が main に取り込んだ（ce5d768）** ため（本番の読み取りで確かめた。依頼文の「done via human delivery」は状態としては
     failed）。人が `adopt` を書いたことが「その成果を受け入れる」の意思表示で、unit は `done` になる。
   - `cancelled` は 409 `adopt_target_cancelled`。終端でない task は、人の計画（`PUT`）では unit を結ばずに待たせ（`adoptions[].adopted
     = false`。daemon の照合は `adopt` の unit から新しい子を**作らない**）、後からの採用 `POST /tasks/{id}/tree/adopt` は終端になる
     まで 409 `adopt_target_not_terminal`。**「ブランチが root の段階の基点の上にある非終端の task なら採用する」は実装していない**
     （API が git を読む必要があり、R5b の対象はすべて終端のため。要るようになったら別に決める）。
6. **採用した unit と統合**: unit は採用の時点で `done`（`WorkUnitTransitioned{reason: child_adopted}` と `ChildAdopted`。
   依存が満たされた unit は同じ書き込みで `ready`〈`dependency_ready`〉）。対象の `tree` は `{root_id, depth, parent_unit}` で
   **`base_commit` を持たない**（木がブランチを切っていない）ので、段階の統合は対象のブランチ `celeris/<id>` を R1c の任意の項目
   （`MergeItem::child_task`）として扱う: 既に親のブランチ（= main から切った root のブランチ）に入っていれば `skipped`、無ければ
   飛ばし、あって入っていなければ merge する（採用 = その成果をこの unit の成果として取り込む）。R5b の Phase 1 / 2 のブランチは
   どちらも main の祖先（読み取りで確かめた）なので `skipped` になる。採用した task の worktree は統合の後も**消さない**（木が作った
   ものではない。R1c 付記 6. の後片付けから外す）。子の done の写し（R1c 付記 5. の commit）も採用した unit には起きない（`running`
   を経ない）。
7. **見つけて直したもの**: 段階の unit が採用した task だけのとき、その段階では leaf も子も走らないので root の worktree がまだ無く、
   統合が `no HEAD` で失敗して replan に落ちた（`adopted_done_task_already_in_base_is_skipped_by_integration` の最初の実行）。
   `start_integration` が merge の前に task の worktree を用意する（`ensure_blocking`。既にあれば何もしない。子の生成の前の
   `child_base_commit` と同じ）。
8. **`adopt` の unit は `max_child_tasks_per_plan` に数えない**（検証と `plan_limit_holds`。`PlanUnitSpec::creates_child`）: 子を
   作らず run も費やさないため。段階あたりの unit 数（`max_units_per_stage`）には数える。R5b の BenchFS の計画（採用 6 + 新しい子 4）
   がこれで上限 6 に収まる。
9. **採用した task の書き換え**: `tree` と、`parent_id` が無ければ計画を持つ task（あれば書き換えない = BenchFS の `kind = plan` の
   子）。`Event::Edited{fields: ["tree"(, "parent_id")], by: "human"}` を対象に積む（新しい Event の型は足していない。状態・attempts・
   lease はトランザクションの中で読み直した値）。これで対象は `is_root_task` でなくなり、案件ページの root の一覧から消えて木の中に
   出る。`TreeAdoption` を store の型として足した。replay は `WorkUnitTransitioned` / `ChildAdopted` から同じ行を作る（試験で差分 0）。
10. **`celerisctl tree adopt`**（D15）を足した（API と同じ関数。`--config` の `[execution.tree]`）。MCP には出していない（依頼どおり）。
11. **後片付け（R5a 付記 13. / 14.）**: GUI の `/plans/new`（画面・ルート・ナビの「新規 Plan」・使い方のリンク・`createPlan` の中継・
    単体テスト・e2e の該当節）を外した（`/plans/new` は 404）。`celerisctl plan`（DB に直接 `kind = plan` を作る運用の道具）は残し、
    作るたびに ADR-0079 の注記を stderr に出す（stdout は従来どおり task id だけ）。案件ページの「以前の途中目標（読み取り専用）」は
    既定では件数（`milestones_frozen`）だけを出し、人が「表示する」を押すと `?frozen=1` の loader が `GET /projects/{id}?include_frozen=true`
    で行を読む（R5a 付記 14. の「開いたときだけ include_frozen」）。
12. **task-ops はログを出さない**（`tracing` に依存していない）ので、dispatcher から移した関数の `tracing` の行（unit の gate の
    上げ下げ・止めの warn）は落とした。判断は events（`UnitGateOverridden` / `DecisionRequested` / `WorkUnitTransitioned`）に残る。
13. **採用した task の履歴は木の数に入る**: 採用すると対象は `tasks.root_id` を持つので、roll-up（D11）と木の上限（D3 の
    `max_tree_runs` / `max_tree_leaves` / `max_tree_replans`）の数え上げに対象の過去の run・leaf・計画の版が入る（subtree の事実
    なので除かない）。R5b の browser では Phase 1（01M3MFS5…: worker 6・planner 2、leaf 5、版 2）と Phase 2（01M3MZKB3…: worker 15・
    planner 7、leaf 9、版 4）で、run 30 / 120・leaf 14 / 40・replan 4 / 10 を最初から使う（本番の読み取り）。足りなくなれば `kind: limit`
    の決定（`raise-once`）で人が上げる。


## 付記: R5b-fix2: remote workspace の run 後 push と reviewer への remote-exec 指示（2026-09-29）

本番の木の子 task 01M3PB68JKRED21E3QVG9TE6QZ（workspace `{"kind":"remote","cluster":"sirius","path":"/work/NBB/rmaeda/workspace/rust/benchfs"}`）で
見つかった 2 つの不具合への手当て。migration は足していない（schema 33 のまま）。

1. **run 後の push（D1、データ消失）**: `SshWorkspace::prepare` は毎回 `--delete` 付きで pull するが、手元 → クラスタの push は
   `exec`（`Check::Command` の判定）の前にしかなかった。reviewer の検査しか無い task は push されないまま次の run の prepare に進み、
   worker の編集が消えた。worker への指示文の「run の後にクラスタへ同期され」も守られていなかった。
   - 決定: `run_worker`（task-dispatch）が remote workspace の run の**後に毎回**（成否に関わらず、review と次の prepare の前に）
     `SshWorkspace::push_after_run` を呼ぶ（1 run につき 1 回）。結果は `WorkerProgress` に 1 行（成功 `pushed the workspace to cluster …`、
     失敗は `error: true` 付き）。push は rsync -a（`--delete` 無し。`delete_on_push` の既定）なので何度呼んでも同じ結果。
   - 失敗の扱い: push の前に手元の写しに印 `.celeris/push-pending` を置き、成功で消す。**印がある間の pull は `--delete` の前に push を
     やり直し、それも落ちたら pull しない**（prepare・collect・exec の後の pull のどれでも。手元の編集を消さない）。run が成功していても
     push が落ちたら run を失敗として返す（`Unreachable` は供給側失敗 = attempts を消費しない requeue。黙って review に進まない）。
   - 成果物: `artifacts/` は pull の `--delete` から **protect フィルタ（`--filter=P artifacts/`、`SYNC_PULL_PROTECTED`）** で守る。
     依頼は「`SYNC_ALWAYS_EXCLUDED` に `artifacts/` を足す」だったが、除外にすると成果物がクラスタへ送られず、クラスタで作られた成果物も
     手元に戻らない（P-46 の注記「成果物はクラスタで作られることがあり、受け入れ条件の照合に要る」と衝突し、`Check::Command` が
     `artifacts/` を見る task が落ちる）。protect は「受け取る・送るが、クラスタに無いことを理由に手元から消さない」で、依頼の目的
     （pull が成果物を消さない）をそのまま満たす。`.taskd/` は既に常時除外にある。
   - 他は変えない: ソースファイルの正はクラスタ側の worktree で、pull の `--delete` は残す（run 後の push で手元の編集は先にクラスタへ届く）。
2. **reviewer への remote-exec 指示（D2）**: 木の子の最終レビューの前置き（`review::tree_child_review_view`）は remote でも
   「成果は親のブランチ `celeris/<parent>` に…基点 `-`」を出し、reviewer run には `.celeris/remote-exec` の指示が無かった
   （worker の経路だけが足していた）。reviewer は手元の写し（`.git` はクラスタ側を指す gitfile）で `git status` し、
   `not a git repository` と報告した。
   - 決定: `review::review_view(task, prefix, remote)` を足し、dispatcher の最終レビューはこれを使う。remote（`SshSettings` がある
     か `workspace` が `Remote`）の木の子は、親のブランチ・基点の行の代わりに
     「remote workspace: ブランチ統合なし。検査はクラスタ側の worktree（remote-exec）で行う」を出し、`merge-base` の相手も書き換えない
     （クラスタ側に親のブランチは無い）。remote の task（木の子に限らない）の reviewer には
     `task_worker::remote_exec_reviewer_instructions` を足す。worker の `remote_exec_instructions` と頭（正はクラスタ…）・使い方の一文・
     worktree の注記を共有する関数に分けた（worker の文面はバイト単位で従来どおり）。reviewer の run の前にラッパも書き直す。
3. **残ること**: remote workspace の木の子の**ブランチ・親への統合は未対応のまま**（D5 の「remote はブランチを持たず merge しない」の
   とおり。子の成果はクラスタの同じ worktree に積まれる）。remote で親子のブランチを切って統合するかは別の決定にする。
   `exec_check_with_repair_retries` の `git merge --no-edit <ref>` の自動修復は remote でもクラスタ側で走りうるが、今回は触れていない。

## 付記: R5b-fix3: 子 task の workspace 継承・予算・gate（kind: task は compound の手掛かり）（2026-09-29）

R5b の dogfood（BenchFS の root 01M3PAZ4XG4QN1T8S98VNA6ABV と子 01M3PAZ89XXEF10B92Y0Z0T8V4 / 01M3PB68JKRED21E3QVG9TE6QZ、browser の子
01M3PBAVFAYPDWMQMDBXPTE2V8）で見つかった不具合の修正で決めたこと。**migration なし**。本番には触れていない。

1. **root の作業場所（P-R5b-2）**: `POST /tasks`（`task_ops::add::create_task_with_roles`）で案件に属し `cluster` も `workspace` も無い
   task は、選んだリポジトリ（明示 > 親 > 案件の primary）が**リモートにあれば、その置き場を継ぐ**（primary なら案件の workspace =
   `projects.workspace`、そうでなければそのリポジトリの `location`。`workspace_mode` を渡せば `Remote.mode` の上書き）。
   ローカルのリポジトリだけの案件は従来どおり `Local{<id>}`（リポジトリは `<root>/<id>/repos/<name>` に並ぶので、案件のパスを
   task の `Local.path` にすると `task_workspaces_for` が失敗したときに `runs/` をリポジトリに書いてしまう。ADR-0039 D2 の委譲の子
   〈案件の workspace を継ぐ〉とは違うが、ローカルでは結果の作業場所が同じなので既存の出力を変えない方を選んだ）。
   **明示の `Local` の作業場所とリモートのリポジトリの組み合わせは 422**（worker は手元に何も用意できず空のディレクトリで走っていた）。
2. **子の作業場所（R1c 付記 1. との食い違い）**: `task_ops::tree::build_child_task` は、継いだ `Local` の `path` が親自身の id
   （= 既定の `<root>/<parent_id>`）なら子の id に置き換える（`mode` は親のまま。`child_own_workspace`）。`Remote` と、リポジトリを
   指す `Local` の絶対パスはそのまま継ぐ（R1c の子の worktree は `<root>/<child_id>/…` に切られ、親のディレクトリを共有しない）。
3. **子の予算（決めた規則）**: 木の子 task の予算は **`max_turns = max(親, 30)`、`max_wall_secs = max(親, 1,800)`、`max_retries = 親`**
   （`task_core::tree::tree_child_budget`、`TREE_CHILD_MIN_MAX_TURNS` / `TREE_CHILD_MIN_MAX_WALL_SECS`）。30 / 1,800 は ADR-0072 D18 の
   **leaf（WU）1 run の既定**（planner が `budget` を書かなかった WU が受け取る値、`max(task, 30 / 1,800)`）と同じで、「子 task は leaf
   1 本より少ない予算では走らない」。`[execution] work_unit_max_turns` / `work_unit_max_wall_secs`（既定 80 / 3,600）は上限であって
   既定ではないので下限には使わない。`[execution.planner]` の予算（24 / 900）は planner run にだけ上書きで当たるので子の予算には
   関係しない。unit の gate の view（`unit_view` の kind task）と leaf に下げる基準（`task_unit_leaf_shortfalls` の「1 run」）も
   同じ値で見る。**人が案件の下に直接作った root task の予算は変えない**（`POST /tasks` の既定 10 / 600 のまま）。
4. **`atomic/small` は木の子に当てない**: `execution_gate::decide_at` の強制規則 `max_turns <= 10 && objective < 400` は
   `tree::is_tree_child`（`tree.parent_unit` を持つ）の task には当てない。子の目的は unit の 1 行と「木の中の位置」なので短く、
   kind task の unit は作られた時点で「小さくない」。規則表のスコアはそのまま評価する（`exec-gate/1` の版は変えない。root・木で
   ない task の判定は 1 バイトも変わらない）。
5. **kind task は compound の手掛かり**: `build_child_task` は子の `routing.execution_hint = {mode: compound, explicit: <計画が origin
   human>}` を書く（`tree::task_unit_execution_hint`）。人の計画の子は `human/explicit` の compound（規則表を評価しない）、planner の
   計画の子は signal `H`（+2、`source = hint`）が足されるだけで、スコアが閾値（深さ 2 なら 7）より十分低ければ atomic のまま。
   計画の版は `plan_id` で引く（見つからない採用前の仮の子は planner 扱い）。**unit の gate（`unit_gate`）も同じ値**を使う
   （`UnitGateContext.human_plan`。人の計画の kind task の unit は下げられない = 子の gate と食い違わない）。`regate`（人の
   decompose / retry）は `execution_hint` を明示で上書きするので従来どおり。
6. **人の計画の採用の gate 記録（P-R5b-1）**: `PUT/POST /tasks/{id}/execution-plan` と `celerisctl execution plan set` は採用の後に
   `task_ops::regate::record_human_plan_gate` を呼び、`routing.execution` を `{compound, source: human, rule_id: "human/plan"}`
   （閾値・深さは前の判定のまま）、`execution_hint = {compound, explicit: true}` にし `ExecutionGated` を残す（前の `atomic/small` を
   残さない）。`adopt_human_plan`（`task_ops::execution`）の中ではなく呼び出し側の別トランザクションにした（同時に編集中の
   ファイルを避けたため。書けなくても採用は失敗にしない）。
7. **持ち越し（D4）**: 人の `answer` や workspace の PATCH の後に `attempts` を 0 に戻すことは**しなかった**。`attempts` は event の
   replay で決まり（`transition.rs`: `Answer` は「据え置き」が規則）、戻すと過去の event 列の replay の結果が変わる。基盤の失敗で
   試行を使い切った子の再開は `retry`（attempts 0）で行う。規則を変えるなら別の ADR で。

## 付記: R5b-fix1: 人の replan は done WU の spec を上書きできる（2026-09-29）

replan の done の不変条件（ADR-0072 D14 / D17「replan で done の WU の key と spec は変わらない」。検証は
`task_core::execution_plan::validate_with` の中の 1 か所、/1・/2 と /3 で同じ関数 `done_carry_over_errors`）について、本番で見つかった 2 つの
行き詰まりを直す。ADR-0072 の末尾に相互参照の注記を足した（本文は変えていない）。

### 発端（本番の証拠）

- **1 つ目**（task 01M3MS2JRDJ4GM0D9VN9PJCB6B「web Phase 0」、/2）: done の WU `baseline` の check `git diff --quiet 06e9a03cffe8 -- gui` が、後の WU が
  正当に `gui/docs/adr/0002-frontend-stack.md` を変えたため、もう通らない。人は案 A（done の WU の check を
  `git diff --quiet 06e9a03cffe8 -- gui ":!gui/docs/adr/0002-frontend-stack.md"` に直す）を選んだが、planner の replan は
  `DoneWorkUnitChanged`（"done work unit baseline must not change on replan"）で拒否され、**人が done の WU の spec を直す入口がどこにも無かった**
  （`PUT /tasks/{id}/execution-plan` は R5b-prep の時点で「新規だけ、有効な計画があれば 409」）。task は `blocked`（worker_question）のまま。
- **2 つ目**（root task 01M3PAZ4XG4QN1T8S98VNA6ABV「BenchFS 国際会議フルペーパー化」、/3）: 人の計画の done の unit が `adopt` を持つ
  （phase1-framing・phase1-oss・phase1-related-work・phase0-validity など）。子の失敗で planner の replan が起き、planner は done の不変条件に
  従って done の unit をそのまま写した結果、写した unit ごとに `AdoptNotAllowed`（"adopt is only allowed in a plan written by a human"）で拒否された。
  **planner は、`adopt` の unit を持つ人の計画を replan できなかった**（不変条件が `adopt` の写しを強い、`adopt` の規則がそれを禁じる）。

### 決定

1. **人の replan は done の WU の spec を上書きできる**（`PlanContext.origin == Human` のときだけ）。
   - done の WU は新しい版に**同じ key で残す**（消すのは人でも `DoneWorkUnitChanged`）。
   - 構造の欄 **`kind` / `phase`（/3 は段階 = 内部の `phase`）/ `depends_on`** は変えられない（新しい `DoneWorkUnitStructureChanged { key, field }`）。
     依存や段階の付け替えは「済んだ仕事」の位置を変え、統合・障壁の前提（どの工程で統合済みか）を崩すため。上書きできるのはそれ以外の欄
     （`checks`・`title`・`objective`・`done_when`・`context`・`budget`・`outputs`・`features`・`harness`）で、典型は `checks` のコマンドの誤りの訂正。
   - 行は **`done` のまま**（人が「その仕事は済んだ」と言い、記録した spec を直す）。`work_units.spec` を新しい版の spec に置き換え、`updated_at` を
     新しくする。`plan_id` / `seq` / `depends_on` / 状態 / カウンタは元のまま（done の行は他の点では従来どおり触れない）。check は再実行しない。
   - planner / repair / fixture の計画は**従来どおり完全一致**（`DoneWorkUnitChanged`）。緩めるのは検証の 1 か所（`done_carry_over_errors`）の
     origin の分岐だけで、dispatcher（planner run の検証、`PlanOrigin::Planner`）は何も変えていない。
2. **planner は done の unit の `adopt` をそのまま写してよい**（2 つ目の規則）: /3 の unit が `adopt` を持っていても、その key が `done_work_units`
   にあり、内部の形（`PlanUnitSpec::to_work_unit_spec`）が done の spec と一致する（= 前の版からの写し）なら `AdoptNotAllowed` にしない。採用は
   前の版で済んでいて、replan は done の行に触れず `adopt` を当て直さないので無害。done の写しでない unit の新しい `adopt`（done が無い・spec が
   違う）は従来どおり planner には拒む。`AdoptNotAllowed` の文言に「(a done unit copied verbatim from the previous version may keep its adopt)」を足した。
3. **人の replan の入口**: `PUT /tasks/{id}/execution-plan` は、有効な計画が**無ければ**従来どおり新規の採用（201、`POST` と同じ）、**あれば**
   人の replan（`task_ops::execution::replan`、origin human、200）。本文は計画の**全体**（`ExecutionPlanSpec`。差分の形
   `execution-plan-delta/1` は planner の出力にしか無く、人の `PUT` では受け付けない）。`POST` は従来どおり新規だけ（有効な計画があれば 409）。
   `celerisctl execution plan replan <task> --file <json> [--reason] [--config]` も同じ関数を呼ぶ（`set|put` は従来どおり新規だけ。`put` の別名は
   HTTP の `PUT` と意味がずれるが、CLI の既存の意味を変えないため残した）。
4. **記録の形**:
   - `Event::WorkUnitSpecOverridden { work_unit_id, key, plan_id, plan_version, changed_fields }`（`type = "work_unit_spec_overridden"`。`plan_id` /
     `plan_version` は上書きした新しい版、`changed_fields` は `WorkUnitSpec` の JSON の最上位の欄の名前で変わったもの〈昇順〉）。replan と同じ
     トランザクションで、その版の `ExecutionPlanned` の前に積む。状態は変えない。`GET /events?types=work_unit_spec_overridden` で引ける。
   - `ReplanDiff.overridden_done: Vec<String>`（空なら JSON では省く）。`PUT` の replan の応答 `ExecutionPlanView.replan`（`added` / `changed` /
     `removed` / `overridden_done`）と `celerisctl execution plan replan` の出力に出る。版の履歴の `ExecutionPlanned.reason` は従来の
     `(added=…, changed=…, removed=…)` の後ろに、上書きがあるときだけ ` (overridden_done=<key,…>)` を足す（従来の形は変えない）。
   - replay（`rebuild_work_units_and_runs`）は `WorkUnitSpecOverridden` の `(plan_id, work_unit_id)` を見て、その版の `ExecutionPlanned` で done の行の
     spec だけを新しい版の spec にする（`replan` と同じ）。
5. **planner の拒否の文言**: `DoneWorkUnitChanged` の説明に「done の WU の spec（例: check のコマンド）の誤りを直す必要があるなら、planner は直さずに
   質問で人に伝える: 人は `PUT /tasks/{id}/execution-plan`（origin human の replan）で done の WU の spec を上書きできる」を足した（planner の再試行の
   入力にこの文言が入るので、次の planner run が正しい経路を人に示す）。

### 緩和の置き場所（検証の中か、`replan` で done を絞るか）

検証（`validate_with` の中の `done_carry_over_errors`）に置いた。`task_ops::execution::replan` で origin human のときに `done_work_units` を
絞る案は採らなかった。理由: (a) 絞ると done の WU の「消してはいけない」「構造を変えてはいけない」の検査まで外れる（人でも消せてしまう）、
(b) /3 の `adopt` の規則（2 つ目の規則）も同じ `done_work_units` を見る必要があり、不変条件とその例外が 1 か所に揃う、(c) dispatcher
（planner run）と `replan` と `tree_plan::unit_gate_plan`（done の unit は gate をかけ直さない。`done_work_units` の key だけを見る）は同じ
`done_work_units` をそのまま渡し続けるので、木の計画の振る舞いは変わらない（人の replan で上書きされた done の unit にも gate はかからない）。

### 制限

- 人の `PUT` の replan は `task_ops::execution::replan` をそのまま通す。/3 の新規の採用（`adopt_human_plan`）にある unit の gate・計画の決定・
  `adopt` の当て込みは replan の経路には無い（planner の replan と同じ: dispatcher は replan の後に止めを書くが、人の `PUT` の replan は書かない）。
  本件（/2 の done の check の訂正）には要らない。/3 の人の replan で新しい kind task の unit や `adopt` を足す使い方は未対応として残す。
- task の状態は変えない（`blocked` の task は `blocked` のまま）。未完了の WU は replan の規則どおり（D17）`ready` / `pending` に戻り窓を作り直す。
  task を動かすのは人の次の操作（質問への回答・再開）。

## 付記: R6-2: unit の gate 欄と kind task の既定（compound explicit）、木の上限の既定値（2026-09-29）

R6（回収）の 2 つ目。**migration なし**（plan/3 の JSON に任意の欄が 1 つ増えるだけ。既存の計画・events はそのまま読める）。本番には触れていない。

### 発端（本番の証拠）

- `kind: task` の unit から作った子が、すべて `atomic/score`（score 6 = 特徴量 4 + 手掛かり `H` 2、深さ 2 の閾値 7）で atomic になった:
  browser Phase 4 の子、P4-A、P4-C、web Phase 1。どれも atomic の試行が最終レビューで不合格か継続の上限に当たり、人が `decompose {compound}` を
  手で打った。R5b-fix3 の「planner の計画の kind task は signal `H`（+2）だけ」は、子の目的が unit の 1 行で短く特徴量が低く出るため、閾値に
  届かなかった。
- planner が compound を強制しようとしたが、plan/3 の unit に `gate` の欄が無く（`deny_unknown_fields` で計画全体が拒否される）、`features` を
  盛ることしかできなかった。「unit の gate の上書き」は daemon の `unit_gate_overridden {kept_task}` の記録だけだった。
- 木の上限: web GUI は leaf 約 55 が要り `max_tree_leaves 40` に当たる。browser は run 100 で `max_tree_runs 120` に迫った。web Phase 0 は
  `max_replans 3` を repair の自己言及の check（否定の grep が ADR 本文の説明行に当たった）で使い切って failed になった。

### 決定

1. **plan/3 の unit に `gate: "compound" | "atomic"`（任意）**（`PlanUnitSpec.gate: Option<ExecutionMode>`）。`kind: task` の unit だけ。leaf に
   書けば検証の誤り（`LeafFieldNotAllowed { field: "gate" }`）。人の計画（`PUT`）・planner の計画のどちらも書ける。
   - 子の生成（`task_ops::tree::build_child_task`）: `gate: compound` → `routing.execution_hint = {compound, explicit: true}`、`gate: atomic` →
     `{atomic, explicit: true}`（子は計画を持たない 1 つの節点として走る。worker run と子の最終レビュー）、省略 → 2.。子の dispatch の gate は
     `human/explicit` になる（固定パイプラインの genre〈`out_of_scope_rule`〉だけは従来どおりその前に atomic）。
   - 採用のときの unit の gate（`tree::unit_gate`）も同じ値を使う: `unit_view` が kind task の unit に子と同じ `execution_hint` を持たせ、
     `unit_gate` はそれを人の明示として `decide_at` に渡す。**明示の gate は上書きしない**: kind task の unit には `Demoted` / `KeptTask` を
     出さない（`UnitGateOverridden` は leaf の暗黙の判定〈`Promoted` / `Decision`〉だけ）。列挙子は過去の event を読むために残す。
2. **kind task の既定は明示の compound（書き手を問わない）**: `gate` の無い kind task の unit は `{compound, explicit: true}`
   （`tree::task_unit_execution_hint(None)`）。R5b-fix3 5. の「人の計画だけ明示、planner の計画は `H` +2」を改める。計画の書き手が「task」を
   選んだこと自体が「自分の計画が要る」の意味で、score の推定で覆すと本番のように atomic の失敗を人が拾うことになる。
   **1 run で済む子を望む planner は `gate: atomic` を書く**（プロンプトに書いた）。`UnitGateContext.human_plan` と
   `task_ops::tree::plan_is_human` は使い道が無くなったので消した。`atomic/small` を木の子に当てない（R5b-fix3 4.）はそのまま。
3. **planner のプロンプト**（`claude_code.rs` の `tree_plan_shape_section`）: 例の JSON の kind task の unit に `"gate":"compound"|"atomic"
   (optional)`、compound / atomic をそれぞれ 1 文で説明（省略は compound）、深さの節の「子は自分の gate で決まる」を「既定で自分の計画を持つ。
   1 run なら `gate: atomic`」に、「celeris は採用時にすべての unit を gate し直す」を「すべての leaf を」に改めた。leaf の基準 (c) に
   「否定の grep（`! grep …`）を check に書くときは、自分が書く説明文や ADR の本文に当たらないか確かめる（自己言及で落ちた実例あり）」を足した。
4. **木の上限の既定値**（U-R4 の見直し）: `max_tree_leaves` 40 → **120**、`max_tree_runs` 120 → **400**、`max_tree_replans` 10 → **30**
   （`TreeLimits::default()`、`[execution.tree]`）、節点ごとの `[execution] max_replans` 3 → **5**（`celeris::config` の既定。木でない task の
   /1・/2 の replan の上限も同じ設定なので 5 になる）。他の上限は変えない。D3 の表を直した。設定ファイルに値を書いていれば、そちらが効く。
5. **`near_limit:max_child_tasks_per_plan` の数え方**（BenchFS の「10/6」の齟齬）: 計算は `task_ops::plan_gate`（`child_task_units` が
   `kind == Task` をすべて数える）にあり、本フェーズの担当外なので直していない（`adopt` と done の unit を除くのは R6-1 の担当）。計画の検証
   （`max_child_tasks_per_plan` の拒否）は既に `creates_child()` で `adopt` を数えていない。

### 残したもの

- 人の `regate`（`decompose` / retry）は従来どおり `execution_hint` を明示で上書きする。
- 本番の既存の子の `execution_hint`（`explicit: false`）は直さない（新しく作る子から効く）。

## 付記: R6-4: replan は持ち越す unit の段階（`phase`）と並び（`seq`）を書き換える（2026-09-29）

- **規則**: `task_ops::execution::replan` は、新しい版にも残る未完了の unit（done でない行）の `work_units.phase` を新しい版の段階（/3 は
  `internal_view` の `phase` = 段階の key）に、`work_units.seq` を新しい版の並び（`materialized_order`: 段階ごとに unit → `integrate-<段階>`）に
  書き換える。未完了の統合 WU の `seq` も同じ並びに直す。done の行（R5b-fix1 の上書きを含む）と daemon が足した行は元のまま。
  store の `update_work_unit_tx` は `seq` の列も書く（他の書き手は読んだ行の値をそのまま渡すので変わらない）。
- **なぜ**: R4a から「replan は行の `phase` を書き換えない」が既知だった。本番 01M3QGRC542ZC23996DNCTHZF5（/3 の木の子）で planner の
  replan v2 が unit `restore-binding` を段階 `relay` から `verify` へ移し `prod-launch` に依存させた。行が `phase = relay`（と v1 の `seq`）の
  ままだったので、scheduler（`settle_phase`・`newly_ready` の障壁、今の段階 = seq 最小の未終端の行の段階）は `relay` を未完了と見て
  `integrate-relay` を走らせず、`restore-binding` は後の段階を待つ → `stall_detected{nothing_runnable}`。
- **記録**: `ReplanDiff.moved`（`<key>(<前>→<後>)`。空なら JSON では省く）。`ExecutionPlanned.reason` の後ろに、移動があるときだけ
  ` (phase: <key>(<前>→<後>),…)` を足す（タイムラインで見える）。新しい event は足していない。
- **replay**: `apply_replan_step` も同じ規則（持ち越す未完了の行の `phase` / `seq`、統合 WU の `seq`）を当てる。diff は 0
  （`replan_rewrites_the_phase_of_a_unit_moved_to_another_phase`、`replan_moving_a_unit_to_a_later_stage_does_not_strand_the_earlier_stage`）。
- **既存の DB**: R6-4 より前の replan で食い違った行は、`celerisctl replay --apply`（または `POST /replay`）が events から直す
  （replay は新しい規則で行を作り直すので、行の `phase` / `seq` の食い違いとして出る）。

## 付記: R6-1: 人の gate は unit を止める（PlanGate 未承認・段階 review）、上限超過は人に聞く、索引の回収（2026-09-30）

R6（回収）の 1 つ目。**migration なし**（schema 33 のまま）。新しい Event の型も足していない。本番には触れていない。

### 発端（本番の証拠。docs/progress/phase-R.md「昇格後の dogfood」「R6 統合の記録」）

- **P-R5b-4**: 承認待ちの v2 に人が `plan-gate {action: replan}` を送ると task は `ready` に戻り、同じ tick で**承認されていない** v2 の unit
  p3 から子 task ができた（17:13:04Z → 17:13:07Z）。21:22Z にも再現し、その replan 自体は `max_replans` 超過で黙って捨てられ（`limit:max_replans`）、
  未承認の v4 の p4a / p4c から子ができた。原因: 木の照合（`reconcile_tree_units`）の止めが「`blocked` かつ `awaiting_plan_approval`」だけで、
  `wu_dispatch_gate` は承認の状態を見ていなかった。
- **P-R5b-5**: 段階 phase-3 の `review: human` で root が `blocked(awaiting_human)` になった同じ tick に、次の段階の p4 が `dependency_ready` →
  子ができた（17:44:54Z）。原因: `finish_phase_integration` が途中確認で止める**前に**次の工程の unit を `ready` にし（ADR-0074 D2.2 の
  「ready にする前に適用する」と逆）、照合は `awaiting_human` の親を止めていなかった。
- web Phase 0（木でない /2）: `max_replans` を使い切った後の repair WU の失敗で、人に聞かずに `failed`（worker_error, retryable=false）（17:56Z）。
- failed の task 01M3PBAVFAYPDWMQMDBXPTE2V8 の reviewer run 01M3Q01QC6DQTG8XX62WJDC0M7 が `runs` 索引で `running` のまま。
- `plan_approval_requested.reasons` の `near_limit:max_child_tasks_per_plan:10/6` が採用済み（`adopt`）・done の unit を数えた（R6-2 付記 5.）。
- 統合の失敗の後の `worker_question` の本文が空（web Phase 1 の子、2026-09-30 04:57Z）。

### 決定

1. **D1 計画の版の承認の状態**（`task_ops::plan_gate::PlanGateState { Pending | Approved | Skipped }`、`plan_gate_state(plan, events)`）:
   events から決定的に導く（列は足さない）。origin human の版（人の `PUT`）は `skipped`（R5b-prep 付記 3.）、`PlanApprovalRequested{plan_id}` の
   無い planner の版（承認の理由が無い・子の計画・/1・/2・木が無効）は `approved`、要求の後に `plan_approved` の遷移が無ければ `pending`。
   承認待ちの版に人が `replan` を求めても、その版は `pending` のまま（次の版が採用され、その版の状態で決まる）。
   - **dispatcher は `pending` の版の unit を起こさない**: `wu_dispatch_gate` は人の replan の依頼（planner の run）を先に見て、その後
     `human_gate_hold` が `Some` なら `Skip`（leaf の run・段階の統合を起こさない）。`reconcile_tree_units` は子の終端の写しだけ行い、
     unit の `ready` への引き上げと子の生成をしない。走っている run・子（前の版から持ち越したもの）は止めない。
   - API の欄には出していない（`GET /tasks/{id}/execution` の `phase = awaiting_plan_approval` と `plan_approval` は従来どおり）。値は
     `plan_gate_state` で誰でも導ける。
2. **D2 段階の人の review は次の段階の unit を止める**: `finish_phase_integration` は途中確認（`PausePointsResolved` の工程 = `review: human` /
   `pause_after`）で止めるときは次の工程の unit を `pending` のまま残す（ADR-0074 D2.2 の字面どおり）。止めないときだけ `ready` に上げる。
   `human_gate_hold` は task が人の gate（`awaiting_human` / `awaiting_plan_approval`。`plan_gate::is_human_gate`）で止まっている間も `Some`
   を返すので、既に `ready` の unit も照合が子を作らない。「続ける」（`phase_continue`）の後の最初の dispatch で、`wu_dispatch_gate`（/2・/3）が
   依存と工程の障壁が満たされた `pending` の unit を `ready` に上げる（`promote_newly_ready`、reason `dependency_ready`）。
3. **D3 上限超過は人に聞く・人の replan は上限に数えない**:
   - replan を使い切った後に WU が `failed`（`on_worker_finished` と、兄弟を待った後の `deferred_work_unit_trigger`）は task を `failed` に
     しない（`replan_exhausted_ask`）。木の節点（木が有効）は `limit:max_replans` の決定（D9 / R2b の `raise_node_replan_limit`、`needed_before:
     self`）を出して `Continue{advance}`（`ready` に戻り `replan_gate` が決定を待つ `Skip`）。木でない task は `WorkerQuestion`（`blocked`、
     組織があれば承認の行）で、質問は `plan_gate::REPLAN_EXHAUSTED_QUESTION_PREFIX`「replan の上限を使い切りました」で始まる。**回答は人の
     replan の依頼**として次の dispatch で planner を起こす（`answered_replan_exhausted`。raise-once と同じ効き目）。やめるなら人が取り下げる
     （cancel）。進捗なし・continuation 上限・plan_issue の使い切りは元から質問なので変えない。
   - **`max_replans` に数える replan**（`plan_gate::counted_replans`、以前は版の数 − 1）: 2 版目以降の `ExecutionPlanned` のうち、origin human の
     版と、人の依頼（`ExecutionHintSet{replan: true}` = decompose・計画の承認の replan・決定への replan の回答、途中確認の `phase_replan`・
     計画の承認の `plan_replan` の遷移、上限を使い切った後の質問への回答）の後に採用された版を**数えない**。
   - **人の replan の依頼は常に受ける**: `wu_dispatch_gate` は人の依頼を見たら `replan_gate` を通さず `RunPlanner{replan: true}`（以前は上限を
     使い切っていると warn だけ残して今の版の unit を進めた）。ADR-0074 D2.4 の「途中確認の replan は `max_replans` に数える」はこれで改める。
     木の上限（`max_tree_replans` / `max_tree_runs`）は dispatch の `tree_run_limit_hold` が従来どおり見る（人の依頼でも超えれば `kind: limit`）。
4. **D4 `runs` 索引の回収**: 終端への遷移（`apply_transition_tx`。連鎖の中止も通る）は、その task の `runs` の `running` の行を**同じトランザクション**
   で閉じる。行を書き換えるのではなく `WorkerFinished{end: Cancelled, outcome: "interrupted: the task reached <status> while this run was still open
   (runs index closed, ADR-0079 R6-1)", role}` を積む（索引は events の派生。`append_event_tx` の `close_run_row_for_event_tx` が行を閉じ、
   replay も同じ行を作る）。dispatcher の打ち切り（`close_aborted_run`）は既に `WorkerFinished` のある run には書き足さないので、中止の run の
   outcome はこの文になる。R6-1 より前に残った行は `TaskStore::close_runs_of_terminal_tasks`（終端の task の `running` の行を task ごとに 1
   トランザクションで同じ形で閉じる）を dispatcher が起動後の最初の tick と 600 秒ごと（`RUNS_RECONCILE_INTERVAL_SECS`）に呼び、閉じた行を
   1 行ずつ warn に残す（閉じた行は二度と見つからない = 1 回だけ）。
5. **D5 承認の材料の子 task の数**（`approval_facts.child_task_units`）: `creates_child()`（`adopt` の unit を除く。検証の
   `max_child_tasks_per_plan` と同じ）で、かつ done の行を持たない unit だけを数える。
6. **D6 remote の準備の進行**: `SshWorkspace::take_progress_notes()`（R6-3 の「initialised N submodules in <wt> on cluster <c>」など）を、
   `run_worker` が sink を作った直後（run の前）に `WorkerProgress` に 1 行ずつ残す（`drain_remote_progress_notes`）。
7. **D7 統合の失敗の質問の本文**: `integration_gives_up` が replan の余地なしで `WorkerQuestion` にするとき、`QuestionRaised{text: <why>}`
   （`worker_progress` と同じ「phase <p> の統合後の検査が失敗しました: <失敗した検査の要約>」）を同じトランザクションで積む。受信箱の質問は
   `WorkerFinished` / `QuestionRaised` から読まれ、統合の失敗は run の終わりではないので空文だった。

### 残したもの

- 前の版から持ち越して**走っている** leaf が、`pending` の版の間に終わって段階の統合の条件を満たした場合、`on_worker_finished` の
  `PhaseSettle::Integrate` はそのまま統合を始める（planner の run は in-flight の leaf と重ならないので、この形は起きないと見て止めていない）。
- `pending` の版で `ready` の木の節点（人が replan を求めた後、planner の run の前）は、生存確認（D10）では「走れる」に読まれる。planner の run が
  すぐ起きるか、2 回不正なら `plan_invalid` の決定（名指しの待ち）になるので、理由なしの止まりは作らない。
- 子の基盤の失敗の作り直し（`handle_child_infra_failure`）は人の gate の間も起きる（走っていた子の写しの一部として扱った）。

## 付記: R7-2: check の書き方の指針、子を作る unit だけを上限に数える、計画 JSON の上限（2026-09-30）

R7（回収の続き）の 2 つ目。**migration なし**（schema 34 のまま）。新しい Event・設定キーは足していない。本番には触れていない。

### 発端（本番の証拠。docs/progress/phase-R.md「R6 統合の記録」「昇格後の dogfood」、2026-09-29/30）

- unit の成果ではなく **check そのもの**が誤って落ちた: 範囲外差分の check が計画の許す記録（`docs/PROGRESS.md`）を除外していない、
  `pnpm -C web test scripts/ e2e/support/` がディレクトリを `node --test` に渡した、bare `pnpm`（host 12.6.0）が `packageManager` の 11.27.0 と
  食い違い `ERR_PNPM_BAD_PM_VERSION`、固定の main の sha と比べた差分（main は task の間に進む）、否定の grep が ADR-0081 の説明行（174 行）に
  当たった（自己言及）、`python3 scripts/dev/check-architecture-map-paths.py` をそれを作る leaf より前に走らせた。
- 長く走る root の replan が `too many units with kind "task": 7 > 6` で拒否された（持ち越した done 2 + failed 1 + 生きた 3 …）。検証は `adopt` で
  ない kind task の unit を**すべて**数え、done の unit も上限を食うので、根は新しい子を足せなくなる。
- `execution plan JSON is too large: 24815 > 24576 bytes`: /3 は段階・決定・done の unit の持ち越しを 1 つの JSON に書くので 24 KiB に当たる。

### 決定

1. **planner の「check の書き方」**（`task_worker::claude_code::PLANNER_CHECK_GUIDANCE`、1 規則 1 文の 6 規則）: (a) 範囲外差分の check から
   `docs/PROGRESS.md`・`docs/progress/`・計画が unit に書かせるパスを除く、(b) `pnpm -C <dir> test` / `cargo test` にはパッケージの script が受ける
   ときだけ位置引数を付ける、(c) `corepack pnpm@<package.json の packageManager の版> -C <dir> …` で版を固定する、(d) 比べる base は
   `$(git merge-base HEAD main)` か unit の記録した base（固定の main の sha にしない）、(e) 否定の grep は unit 自身が書く文に当たらない、
   (f) check は自分の worktree の中で走るので、他の unit が作る script を使う check は作る unit に `depends_on` する unit に置く。
   **/1・/2・/3 の planner に共通**（上限の節の直後。/3 の leaf の基準 (c) の否定の grep の 1 文〈R6-2〉は残す）。
2. **`max_child_tasks_per_plan` は子を作る unit だけを数える**: 検証（`validate_v3` の `TooManyChildTasks`）と採用の直後の止め
   （`task_core::tree::plan_limit_holds`、引数 `done_keys` を足した）は `creates_child()`（`adopt` を除く）**かつ** replan で持ち越す done の unit
   （`done_work_units` = `replan_done_work_units`）でない unit を数える。R6-1 D5 の承認の材料（`approval_facts.child_task_units`）と同じ数え方。
   - done でない行を持ち越す unit は数える: failed / cancelled の子の unit を新しい版に残せば replan が新しい子（attempt + 1）を作り、`running` の
     子はまだ生きている。superseded の unit の key は再利用できない（R2b）ので計画に現れない。
   - 最初の計画（done が無い）は従来どおり。`max_units_per_stage` は従来どおり段階の unit をすべて数える（done を含む）。
   - planner のプロンプトの上限の行を「子を作る kind task の unit（done と `adopt` は数えない）」に直した。
3. **計画 JSON の大きさ**: `ExecutionLimits.max_plan_json_bytes_v3`（既定 **64 KiB**）を足し、/3 の検証はこれで測る。/1・/2 は
   `max_plan_json_bytes` 24 KiB のまま（R1a の「/1・/2 の検証を 1 バイトも変えない」を守る。/1・/2 は本番で当たっていない）。dispatcher は /3 の
   planner の `max_plan_json_bytes` に /3 の値を渡す（プロンプトの上限の行と検証が一致する）。拒否の文に「objective は要点だけにし、詳細は
   artifacts / 知識ベースのパスで参照してください」を足した（拒否の文は次の試行の planner に渡る）。project plan（ADR-0043）の上限は変えない。
4. `config/celeris.example.toml` の `[execution.tree]` の注釈に `max_units_per_stage` と `max_child_tasks_per_plan` が何を数えるかを 1 行ずつ。
   D3 の表の `max_child_tasks_per_plan` の行を直した。

### 残したもの

- `max_units_per_stage` は done の unit も数える（段階を長く使う根で当たりうるが、本番では当たっていない）。
- check の指針はプロンプトの文だけで、検証（check の文字列の機械的な検査）はしない（LLM を dispatcher に入れない。誤検出の割に得が小さい）。

## 付記: R7-3: 段階の統合の check は採用した版に従う、人の replan は統合の再実行より先、退役した key の再利用は検証で、段階の上限は生きた unit だけ（2026-09-30）

R7（回収の続き）の 3 つ目。**migration なし**（schema 34 のまま）。新しい Event・設定キーは足していない。本番には触れていない。

### 発端（本番の証拠。docs/progress/phase-R.md「昇格後の dogfood」、2026-09-30 05:00Z〜09:00Z）

- リファクタ retry の子（01M3RMEW5X86JBSKH4PH7J4RVP）: 旧 tip を merge する葉の check `HEAD^2`（merge commit の形を前提にした check）が段階の
  統合で落ちた。replan（v9）で衝突解消の葉が done になった後も、統合は**同じ `HEAD^2` の check** で再び落ちた（09:00Z）。
  原因: 段階の統合の check は「その段階の生きた unit の行の `spec.checks`」（`start_integration`）で、`HEAD^2` は **done の葉の行**が持っていた。
  planner の replan は done の unit の spec を 1 文字も変えられない（D14 の done 不変。/3 は `carry_done_units_v3` が planner の書いた
  done の unit を採用した spec で黙って上書きする）ので、planner が check を直しても統合の check は v1 のまま残る。
  統合 WU の行そのもの（`integrate-<stage>`）は replan のたびに spec を作り直していて、持ち越しが原因ではない。
- 統合の失敗の質問に回答すると、人が先に `decompose {compound}`（replan の依頼）を入れていても「同じ check で統合を再実行して再び失敗」した
  （web Phase 1 の子 05:00Z → 05:09Z、リファクタ retry の子 08:0xZ → 08:11Z）。
- `UNIQUE constraint failed: work_units.task_id, key` で replan の採用が DB のエラーに落ちた（08:15Z）。
- `leaf_too_large` の決定文が「score 7 ≥ 閾値 11」（08:18Z）。
- R7-2 の残: `max_units_per_stage` は done の unit も数える。failed のまま残した task unit の数え方が明文化されていない。

### 決定

1. **D1 done の unit の `checks` は planner の replan でも書き換えられる**（段階の統合の check が採用した版に従う）:
   - 検証の done 不変（`done_carry_over_errors`）は、planner の計画（`PlanOrigin::Planner`）が done の unit の **`checks` だけ**を変えることを
     許す（他の欄の差は従来どおり `DoneWorkUnitChanged`）。repair / fixture の計画は従来どおり完全一致、人は R5b-fix1 のまま。
   - /3 の `carry_done_units_v3` は、planner が done の unit に**空でない** `checks` を書いていればそれを残し、他の欄を採用した spec に戻す
     （unit を省いた・`checks` を書かなかった写しは従来どおり採用した spec のまま = check も変えない。簡略な写しで check を黙って消さない。
     /3 で check をすべて外したいなら、常に通る check に置き換える）。/2 の差分（`modify: [{key, checks}]`）・全体形式も同じ規則で通る。
   - 採用（`task_ops::execution::replan`）は R5b-fix1 の上書きと同じ経路で done の行の `spec` を置き換え、`WorkUnitSpecOverridden{changed_fields:
     ["checks"]}` を積む（状態・`plan_id`・`seq`・依存は元のまま。replay も同じ event から同じ行を作る）。unit の run はやり直さない。
     新しい check は次の段階の統合（`start_integration` が段階の行の `spec.checks` を集める）で初めて走る。
   - planner のプロンプト（/2・/3）と `DoneWorkUnitChanged` の拒否文に「done の unit で直せるのは `checks` だけ（統合で再実行される）」を書いた。
   - 統合 WU の行の持ち越し（依存に統合の repair を残す、`done` の統合は触らない）は変えない。
2. **D2 人の replan の依頼は統合の再実行より先**: `wu_dispatch_gate` は既に人の依頼（`pending_replan_request`）を回答による再開
   （`just_answered` → `blocked(question)` の統合 WU を `ready`）より先に見て `RunPlanner{replan: true}` を返す。R7-3 の回帰試験（統合の
   失敗 → 質問 → 人が decompose → 回答）で、planner の run が統合の再実行より先に起き、その後の統合は planner が直した check で通ることを
   確かめた。本番の「同じ check で再実行」は planner の replan が採用された**後**の統合が done の葉の古い check を走らせたもの（D1）と読む。
   dispatcher の順序は変えていない。
3. **D3 退役した key の再利用は検証の理由にする**: `task_core::execution_plan::retired_key_errors(spec, rows)`（新しい
   `PlanValidationError::RetiredKeyReused { key, stage }`）が、(a) 生きた行に無く superseded / cancelled の行が持つ key を新しい unit に
   使う、(b) 新しい計画の段階の統合 WU の key `integrate-<stage>` が退役した統合 WU の行と重なる（前の版で消した段階の key を戻した）、を
   拒否する。dispatcher は planner の計画の検証の直後（採用の前）にこれを当て、`invalid execution plan: …` として planner の再試行・
   `plan_invalid` の経路に乗せる（文は「新しい key を選ぶ」）。`task_ops::execution::replan` も同じ関数で守る（人の `PUT` も同じ 400）。
   以前は (a) だけを採用の中で調べ、(b) は `UNIQUE constraint failed` の sqlite エラーになっていた。
4. **D4 `leaf_too_large` の決定文**: gate が `compound/score`（score ≥ 閾値）で compound にしたときだけ「score S ≥ 閾値 T」と書く。強制規則
   （`compound/long-and-broad` = `expected_length=high` かつ `cross_cutting=high`）の compound は「score S は閾値 T 未満だが、規則 R は
   score によらず compound と判定する（…）」と書く（`task_core::tree::gate_basis_text`）。本番の「score 7 ≥ 閾値 11」は後者。
5. **D5 `max_units_per_stage` は生きた unit だけを数える**: 検証（`TooManyUnitsInStage`）と採用直後の止め（`plan_limit_holds` の
   `UnitsPerStage`）は、replan で持ち越す done の unit（`done_work_units` / `done_keys`）と `adopt` の unit を数えない。R7-2 の
   `max_child_tasks_per_plan` と同じ考え方（R5b-prep 付記 8. の「`adopt` は段階の unit 数には数える」を改める。`adopt` は run を費やさない）。
   planner のプロンプトの上限の行と `config/celeris.example.toml` の注釈を直した。
6. **D6 failed の unit の数え方（明文化、挙動は変えない）**: `max_units_per_stage` / `max_child_tasks_per_plan` の「数えない」は done と
   `adopt` だけ。**failed / cancelled の子の unit、`running` の子の unit を新しい版に残せば数える**（残した failed の unit は replan で新しい子
   〈attempt + 1〉を作る、`running` の子はまだ生きている）。数えたくなければ planner はその unit を計画から外す（superseded になる。key は
   再利用できない = D3）。config 例の注釈と ADR の D3 の表に書いた。

### 残したもの

- done の unit の `checks` を書き換えても、その unit の worktree で check を走らせ直すことはしない（統合の check として走る）。
- D2 は本番の event を直接見ていない（本番 DB には触れない）。試験で順序を確かめ、症状は D1 で説明した。再発したら event の列で確かめる。

## 付記: R7-5: WU の check の不合格を記録し、次の run と replan に渡す、check の不合格で usage を落とさない（2026-09-30）

R7 の 5 つ目。**migration なし**（schema 34 のまま。Event を 1 つ足すが events は JSON の列）。設定キーは足していない。本番には触れていない
（読み取りだけ）。WU の checks の実行そのもの（ADR-0072 D14 / E4 (g)、作業場所は ADR-0074 D1.2）の規則は変えない。記録と伝達の欠けを
ここで直すので、付記は木の回収（R6〜R7）の続きとして ADR-0079 に置く。

### 発端（本番の証拠。2026-09-30 14:14Z〜14:26Z、task 01M3SAHFRK8HA2AM7NYHKF1PD0「h-life ミラーを同一LANの別デバイスから閲覧可能にする」）

- 作業場所は `Local{path: <task_id>}`（git でない）。`parallel_mode` は `no git worktree for this task` で並列 1、WU の worktree も
  task の worktree も無い（`task_workspaces_for` = `None`）。WU の checks は **task のディレクトリ**（`<workspace_root>/<task_id>`。worker の
  cwd、`artifacts/` のある所）で走った。lan-bind の `test -s artifacts/lan-bind.md` はここで通っている。**cwd は原因ではない。**
- v1 の lan-verify の check `bash /home/rmaeda/sites/h-life/check_lan.sh http://192.168.1.103:8000/` は、unit 自身が run 1 で作った
  スクリプト（引数は `[LAN_IP] [PORT]`）に URL を渡すので必ず exit 1（`ss` の LISTEN 照合・`ip addr` の照合・LAN crawl が
  `http://http://…:8000/:8000/` になる）。worker は引数なしで実行して exit 0 を見て `done` を 3 回返し、daemon は 3 回とも check で不合格にした。
- daemon は不合格の理由（`work unit checks failed: cmd=… exit=… stdout_tail=… stderr_tail=…`）を `Terminal::Error` の文に入れたが、
  `finish_worker_result` が outcome を `work_unit_retry: WorkUnit lan-verify を最初からやり直します（1/2）` / `replan: work unit lan-verify failed`
  に**上書き**し、どの event にも残らなかった。次の run（retry）のプロンプトにも、replan の planner の「Why this replan was triggered」にも
  理由は無かった（planner は自分で原因を推理した）。retry の 2 run は「前回ほぼ完了」と読んで同じ `done` を返し、同じ check で落ちた。
- `Terminal::Done` を `Terminal::Error` にすり替えるので、run の `usage` が `null`、`quota_estimated.weighted_tokens` が 0 になった。
- 「replan 後に planner が起きない」は誤り: 14:19:13Z の replan の時点で `max_concurrency = 6` の枠が 6 run で埋まっていて、14:26:01.985Z に
  別 task の run が終わった 0.1 s 後に planner が dispatch された（dispatcher の欠陥ではない。直していない）。

### 決定

1. **D1 check の不合格は event に残す**: 新しい `Event::WorkUnitChecksFailed { run_id, work_unit_id, key, cwd, failed: [{cmd, expect_exit,
   detail}] }` を、その run の `WorkerFinished` と同じトランザクションで積む（`detail` は review.rs の判定文そのもの = `cmd=… exit=…
   expected=… stdout_tail=… stderr_tail=…`、timeout・exec 失敗の文も同じ）。`cwd` は check を実際に走らせた所（WU の worktree / task の
   worktree / task のディレクトリ）。状態は変えない（`replay` は無視）。`GET /events` の型名は `work_unit_checks_failed`。
2. **D2 outcome にも理由を残す**（R6-1 D7 と同じく人が読む文に要約を入れる）: `work_unit_retry: … （n/m）: checks failed in <cwd>: <要約>`、
   `replan: work unit <key> failed: checks failed in <cwd>: <要約>`、replan を使い切った後の質問の文も同じ要約を持つ。要約は不合格の検査ごとに
   `detail` を `; ` で繋ぎ、全体を 1,500 文字で切る。replan の planner の `replan_reason` は従来どおり `replan: ` の outcome から取るので、
   planner にも同じ要約が渡る。
3. **D3 次の run に前の run の不合格を渡す**: `WorkUnitPromptContext.previous_check_failures`（`detail` の行。`cwd` を先頭の行に）を、
   その WU の直前の run（`wu.last_run_id`）に `WorkUnitChecksFailed` があるときだけ埋める。プロンプトの節「## 前回の run の check の不合格」は
   「前の run は done を返したが daemon の check が落ちた。check は変えられない。成果を直して check を自分で同じ cwd から走らせてから done を
   返す。check そのものが誤っていて成果では通せないなら、`result.json` に `{"yield": {"plan_issue": "<どの check がなぜ>"}}` を書いて終える
   （計画の問題の申告 = replan）」と書く。空ならプロンプトは 1 バイトも変わらない。
4. **D4 usage を落とさない**: check の不合格で `Terminal::Done` を `Terminal::Error{retryable: true}` にすり替えるとき、worker が返した
   `usage` を `finish_worker_result` に渡し、`WorkerFinished.usage` と quota の見積もりに使う。
5. **D5 planner の check の書き方に 1 行**（R7-2 の `PLANNER_CHECK_GUIDANCE`）: 「check が unit 自身の作るスクリプトを実行するなら、その
   呼び出し方（引数）を objective に書き、unit がその形を受けるスクリプトを書くようにする」「check は worker が始まる所（unit の worktree、
   git の worktree が無い task では task のディレクトリ = `artifacts/` のある所）で走る」。

### 残したもの

- 同じ check が同じ `detail` で続けて落ちても、retry は `max_retries` まで回す（D3 で次の run が理由を知るので、直すか `plan_issue` を
  申告できる。決定的な不合格の早期打ち切りは入れていない）。
- `WorkUnitChecksFailed` の GUI の専用表示は無い（timeline は型名と JSON をそのまま出す）。

## 付記: R7-9: 統合済みの段階に unit が増えたら段階の統合をやり直す、統合されていない unit を残して完了にしない、本番の task は `reopen`（2026-10-01）

R7 の 9 つ目。**migration なし**（schema 34 のまま）。新しい Event・設定キーは足さない（`WorkUnitTransitioned.reason` の新しい値
`stage_reopened` だけ）。本番には触れていない（読み取りと DB の写しだけ）。

### 発端（本番の証拠。root task 01M3PAX6RVE7AX8Z6118KADME3「browser capability（Phase 1〜4）」、2026-09-30〜10-01）

- replan v7 / v8 が、統合 WU が既に done の段階に新しい unit を足した: 段階 `phase-4-inject`（`integrate-phase-4-inject` は
  2026-09-30 16:07Z に done、HEAD 99d5d0bf）に `gaps`・`closeout`、段階 `phase-4`（`integrate-phase-4` は 07:24Z に done）に `land`
  （v8 で `land2` に置き換え）。
- `task_ops::execution::replan` の統合 WU の扱いは `Some(existing) if existing.status == Done => {}`（done の統合 WU は依存も状態も
  そのまま持ち越す）。新しい unit は依存に入らず、統合は二度と走らない。
- scheduler（`execution_scheduler::complete` / `settle_phase`）は「生きた行がすべて done」で計画の完了とみなすので、`land2` の done
  （23:57Z）でそのまま最終レビューに出た。root のブランチは 99d5d0bf のまま、reviewer は「land 4d65de6e / 統合記録 68323b11 は HEAD の
  祖先ではない」で不合格 → 3 回目の review_fail で `failed`。planner は「integrate-phase-4 がもう一度走る」と想定していた。
  （git: 99d5d0bf・closeout ac65208f・gaps 92126674・land 4d65de6e はいずれも 68323b11 の祖先。）
- 葉の行の `integrated_commit` は元々どの経路でも書かれない（統合 WU の行だけが `PhaseIntegrated.head` を持つ）。「統合された unit か」は
  行の `integrated_commit` では判定できない。

### 決定

1. **D1 判定の規則**（`task_core::stale_stage_integrations`、純粋関数）: done の統合 WU（`kind = integrate`）のうち、同じ段階
   （`phase`）に、その統合 WU の `depends_on` に無い**生きた**（superseded / cancelled でない）unit（統合 WU 以外）があるもの。
   統合 WU の依存は採用の時点の「その段階の unit すべて」（`integration_work_unit_specs`）と統合の repair WU なので、統合の後に段階へ
   入った unit だけが引っかかる。最終レビューの repair WU（`phase = None`）は段階に属さないので対象外。
   `adopt` の unit も同じに扱う（統合は採用した子のブランチも merge する〈R1c / R5b-prep〉ので、統合の後に段階へ足した採用の unit も
   統合し直すのが正しい。既に入っている commit は `integrate` が skipped にするだけ）。
2. **D2 採用（planner / 人の replan、/2・/3 共通）**: `replan` は、新しい版のその段階の統合 WU の依存（= 新しい版の段階の unit すべて）に
   done の統合 WU の依存に無い key があれば、その統合 WU を**未統合の統合 WU と同じ経路**で持ち越す: `plan_id` を新しい版に、依存を
   「新しい版の段階の unit + 前の依存のうち計画に無いもの（統合の repair）」に、状態を `pending` にし、`WorkUnitTransitioned{from: done,
   to: pending, reason: "replan v<n>: stage_reopened"}` を積む。`integrated_commit` は前の統合の HEAD のまま残す（次の統合が上書き
   する）。その後の工程の障壁の決め直しで、後の段階の未完了の unit は `pending` に留まる（段階の順は保つ）。足した unit が全部 done
   になれば daemon が決定的な統合（段階の葉のブランチと子のブランチの merge、段階の check の再実行）を走らせる。R7-3（done の unit の
   `checks` の書き換え）はそのまま（統合をやり直すと書き換えた check も走る）。
3. **D3 完了の守り**: 既にある行（修正前に作られた本番の行）も救うため、
   - `execution_scheduler::complete` の `plan_complete` と `settle_phase` の `AllDone` は、D1 に当たる統合 WU があれば完了にしない
     （`complete` は `Continue{advance}`、`settle_phase` は `Advance` = 「gate に任せる」）。
   - dispatcher の `wu_dispatch_gate` は、人の replan の依頼・人の gate の止めを見た後、計画の完了（`plan_work_finished`）を見る前に、
     D1 に当たる統合 WU を D2 と同じ形（依存に足りない key を足して `pending`）に戻し、`WorkUnitTransitioned{from: done, to: pending,
     reason: "stage_reopened"}` を積む。その後は従来の段階の scheduler が `StartIntegration` を返す。
4. **D4 replay**: replan の経路は従来の「未完了の統合 WU」の規則（`apply_replan_step`）がそのまま同じ依存を作る（遷移の event が
   `ExecutionPlanned` より先に積まれるので、replay ではその時点で行は `pending`）。dispatcher の経路は `reason == "stage_reopened"` の
   統合 WU の遷移で、その時点で生きている行に D1 を当てて依存を足す（`task_core::reopened_integration`。live と同じ関数）。
5. **D5 本番の task は `reopen`（`retry` ではない）**: `POST /tasks/{id}/retry` は task を**複製**する（`tree: None`、計画も unit も
   持たない新しい task。最初から planner をやり直し、done の子・葉の成果を捨てる）。`POST /tasks/{id}/reopen` は同じ task を
   `failed → ready`（attempts 0）に戻し、計画・unit・子・ブランチをそのまま残す。昇格後の最初の tick で D3 の gate が
   `integrate-phase-4` と `integrate-phase-4-inject` を `pending` に戻し、`phase-4`（`land2` 68323b11 を merge）→ `phase-4-inject`
   （`gaps`・`closeout` は既に 68323b11 の祖先なので skipped）の順に統合と check を走らせ、最後の統合の後に最終レビューに出る。

### 残したもの

- reviewer の他の 2 つの不合格（ADR-0080 D3 の観測停止、P3-C の gate の未配線）は統合の欠落とは別の中身の指摘で、R7-9 は直さない
  （統合後の最終レビューで再び落ちれば、従来どおり replan / 人の判断）。
- 統合をやり直しても、既に統合した unit の worktree の掃除は従来どおり（統合の成功で段階の WU の worktree を消す）。

## 付記: R7-10: check の sh 構文・兄弟と衝突しない差分 check・葉の大きさ・web/docs task の cargo・受け入れ条件の範囲（2026-10-02）

web の木の replan 24 回のうち 9 回が計画・check・条件の質に起因した（2026-10-01 調査）。P6-03 v3 では兄弟 unit の変更を除外しない差分 check が段階統合で失敗し、close-out では bash の substring 構文を `/bin/sh` が解釈できず `Bad substitution` になった。planner の check 指針を次のように補う。

1. `/bin/sh`（dash）で実行する check に bash 専用構文（`${s:0:12}`、`[[ ]]`、配列など）を使わない。
2. 範囲外差分 check は段階統合で兄弟 unit の差分とも比較されるため、その段の全 unit に許可されたパスを除外する。
3. 葉は 1 run に収まる大きさに切り、記録や close-out の葉に実装作業を詰め込まない。
4. `web/` または `docs/` だけを変更する unit/task では `cargo test --workspace` を必須にせず、`git diff --quiet $(git merge-base HEAD main) -- crates/` などで `crates/` に差分が無いことを確認する。Cargo の workspace check は daemon 側で行う。
5. 受け入れ条件と差分 check の範囲には、計画が要求する ADR・記録の置き場所を最初から含める。

この 5 規則を `PLANNER_CHECK_GUIDANCE` に加え、/2・/3 の planner prompt にそれぞれ 1 回だけ現れることをテストする。

## 付記: R7-12: 配送・最終レビューの repair WU（`phase` 無し）も daemon が足した WU として replan の検証から外す、環境に依存する browser テストは環境が無ければ理由を出して飛ばす（2026-10-02）

### 発端（本番の証拠。task 01M3WZ1GEPC670GED0TYAXSGDF、2026-10-02）

- /3 の計画（段階 design / impl / verify）がすべて done → 最終レビュー合格 → 配送で main が進んでいた（fast-forward でない）ので
  `celeris::delivery` が task を開き直し、配送の repair WU `repair-2`（`kind = repair`、**`phase: None`**、計画の spec には書かない。
  `crates/celeris/src/delivery.rs` の `WorkUnitSpec { … phase: None }`）を足した。repair-2 は done。
- 再レビューが本件と無関係な flaky test（下の D4）で不合格 → replan。以後の planner の replan はすべて
  `done work unit repair-2 must not change on replan` で拒否（events seq 398・448・493・521・551・573、`plan_invalid` の決定 3 件）。
- 原因: `task_core::is_daemon_added_work_unit`（`execution_plan/scheduling.rs`）は「`kind = integrate`」か「/2・/3 で `phase` を持ち
  active な計画の spec に無い行」（統合の repair WU）だけを daemon が足した WU とみなしていた。`phase` の無い repair WU は planner の
  done の WU として `replan_done_work_units` に入り、done の不変条件（`done_carry_over_errors`）が「同じ spec で計画に書け」と求める。
  ところが /3 の unit は `stage` が必須（内部の形で `phase = Some(stage)`）なので planner も人の PUT も同じ spec を書けない。
  `carry_done_units_v3` は active な計画の `units` にある done の unit しか補わないので repair-2 は補われない。どの replan も通らない。
  最終レビューの repair WU（`review_verdict.rs` の `try_review_repair`、計画のある task では同じく `phase: None` で spec に書かない）も
  同じ形で、計画のある task の再レビューの不合格からの replan は同じく通らなかった（本番では未観測）。

### 決定

1. **D1 判定の規則**: `is_daemon_added_work_unit(active, row)` は、`kind = integrate` の行に加え、**active な計画の spec に key が無い**行
   のうち (a) /2・/3 で `phase` を持つもの（従来の統合の repair WU）、または (b) **`kind = repair` のもの（schema・`phase` を問わない）**を
   daemon が足した WU とする。配送の repair WU と最終レビューの repair WU は (b)。planner / 人が計画に書いた `kind = repair` の unit は
   spec に key があるので従来どおり planner の WU（done の不変条件の対象）。atomic な task のレビュー修復が作る v1 の計画（`main` +
   `repair-N` を spec に書く）も spec にあるので変わらない。
   marker の key prefix や `phase` を新たに付ける案は採らない: 既にある本番の行（repair-2）を救えず、配送の repair が段階を持つと
   段階の障壁・`phase_leaves`・`stale_stage_integrations`（R7-9）の対象になり、統合 WU を開き直してしまう。
2. **D2 replan の扱い（planner・人、/1・/2・/3 共通）**: D1 の規則は dispatcher（`replan_done_work_units`）・`task_ops::execution::replan`・
   replay（`apply_replan_step`）が共有する関数なので、3 か所が同じ判定になる。done の配送 / レビューの repair WU は
   - done の不変条件の対象にしない（計画に書かなくてよい）。`carry_done_units_v3` も触らない（新しい計画の spec に入らない）。
   - 行はそのまま（done のまま、`plan_id`・`seq` は元のまま）。`replan` の「新しい版に無い行の superseded」は done の行に触れない（従来）。
     replay も新しい版の spec に無い行は書き換えない。
   - 未完了（ready / running 等）の配送・レビューの repair WU は従来どおり（新しい版に無ければ superseded）。
3. **D3 daemon の WU の key を計画に書いたら検証の理由で返す**: 新しい計画が、生きた（superseded / cancelled でない）daemon が足した
   WU（統合 WU 以外）の key を unit に使ったら `PlanValidationError::DaemonAddedKeyReused` で拒む（dispatcher は R7-3 の退役した key と
   同じ位置で planner に返す、`replan` も同じ検証をする）。以前は done の不変条件がこの key を「planner の done の WU」として扱ったが、
   D1 の後は「新しい unit」とみなされ、`replan` が既存の done の行を `ready` に戻して repair を再実行してしまう。
   `DAEMON_ADDED_HINT`（検証の理由に添える一文）にも「配送・最終レビューの repair WU（phase の無い `repair-N`）」を書き足す。
4. **D4 browser テスト `real_shared_cdp_and_auth_section` の 60 秒の失敗**（`crates/task-worker/tests/browser_shared_cdp.rs`）: 無関係な
   task の `cargo test --workspace` の受け入れ条件を落としていた（本番 seq 379 = daemon が ADR-0095 の namespace で走らせた WU の check、
   web の close-out）。
   - **実測した原因は短い読み取り**（環境の欠如ではない）: sandbox 内の probe（python）が WebSocket の応答を `sock.recv(4096)` の 1 回で
     読み、`targetInfos` を含むか判定していた。高負荷・並走時は frame の header（`b'\x81~\x00\xdf'`）と本体が別の segment で届き、
     probe は assert で終わる → host は来ない `tcp-probe.ok` を 60 秒待って `sandbox TCP to controller relay failed`。このホストで同じ
     テストを 6 本並走すると 3 本が 60.1 秒で落ち、probe の例外を記録すると上の header だけを読んでいた。ADR-0095 を模した namespace
     （`unshare --user --map-current-user --mount`）の中でも単独なら通る。
   - **直し方**: probe は frame を読み切ってから判定する（header → 拡張長 → 本体を `recv_exact`）。probe の例外は `/session/probe.err` に
     書き、host はそれを見たら 60 秒を待たずにその内容で失敗する（待ち時間・assertion は弱めない）。
   - **環境の preflight**（依頼どおり、環境が本当に無いときだけ飛ばす）: テストの始めに、道具（`unshare` / `ip` / `openssl` / `bwrap` /
     `python3`）・browser・`CARGO_BIN_EXE_*` の有無と、時間制限（20 秒）つきの機能の probe（`unshare --user --map-root-user --net` で
     テスト自身を `CELERIS_SHARED_CDP_INNER=preflight` で走らせ、loopback を上げ TCP の bind / connect / 1 byte の往復、入れ子の bwrap
     〈user / pid / net namespace〉）を見る。どれかが無ければ `SKIPPED (environment unavailable, not passed): <理由>` を stderr に出して抜ける。
     sandbox の印（`CODEX_SANDBOX` や uid_map の形）では判定しない: このホスト自体が LXC の user namespace の中で uid_map は既定の形でなく、
     ADR-0095 の namespace の中でもテストは動く（印で飛ばすと動く環境で黙って飛ばす）。機能の probe は codex の seccomp
     （AF_INET の socket の拒否）や user namespace の無い環境で落ちる。
   - `CELERIS_ISOLATION_TESTS=skip`（従来）→ 飛ばす。`CELERIS_ISOLATION_TESTS=require` → preflight が落ちたら飛ばさずに失敗する。
     release gate（`scripts/selfdeploy/release.sh`）は `CELERIS_ISOLATION_TESTS` が未設定なら `require` を export し、release では黙って
     飛ばさない（他の browser テストは従来どおり `skip` だけを見る）。

### 残したもの

- task 01M3WZ1GEPC670GED0TYAXSGDF の救済は運用（昇格後に open な `plan_invalid` の決定 01M3XDDVB8GBMA9KNF7TTGZ7X6 に `replan` で答える）。
- replay は配送 / レビューの repair WU の行そのものを events から作らない（spec を運ぶ event が無い。従来からの既知の差）。R7-12 は
  その行に replan が触れないことだけを保証する。
  （2026-12-12: ADR-0074 の付記「replay が daemon の足した repair の行を作る」で `RepairScheduled.unit` から作るようにした。欄を足す前に
  作られた行だけにこの差が残る。）

## 付記（2026-10-04、深さ上限の compound leaf の自動実行と警戒）

人の決定「自動で 1 run でやるようにしていい。compaction が多すぎたら警戒する感じで」を適用する。
深さ上限で出た `leaf_too_large` 54 件がすべて `run-as-leaf` と回答されたため、同じ判断待ちを既定から外す。

- `[execution.tree] auto_leaf = true` を既定とする。gate が compound（`compound/long-and-broad` を含む）でも
  `depth >= max_depth` なら leaf のまま通常の 1 run を始める。計画に紐づく `UnitGateOverridden` の
  `action = auto_leaf` と `reason` に compound 判定・深さ上限・leaf のまま実行した理由を残す。
  計画の leaf 宣言と gate 判定の記録は残り、採用時の決定・その決定に起因する計画承認は発行しない。
  子 task を作れる深さの昇格、明示 kind task、他の計画承認・木全体の上限は変えない。
- その自動 leaf の実測だけを監視する。既定は `auto_leaf_max_compactions = 2`、
  `auto_leaf_max_continuations = 2`。**上限と同数までは続行し、3 回目で止める**。
  通常の圧縮や一時的な予算切れを 1〜2 回許容し、長い循環を早期に人へ返す控えめな値である。
  0 は最初の 1 回で止める意味。自動 leaf では従来の continuation / no-progress 回数による自動 replan を
  この警戒に置き換える。実際の失敗・worker の `plan_issue` は従来の扱いを保つ。
- Claude Code の stream-json `system/compact_boundary`（`compact_metadata.trigger` は auto / manual）を
  完了した compaction 1 回と数える。開始中の `status: compacting` とモデルの本文は数えない。
  adapter は `EventSink::context_compacted` を報告し、既存 `WorkerProgress` に
  `kind=status, tool=context_compaction` として保存する。印が取れない場合は context rollover と
  `BudgetExhausted { kind: context }` を代用する。同じ run の stream の印と context 終端を重複計数せず、
  既に数えた context 終端・圧縮の後の session 作り直しも重ねない。session rollover は
  `tool=context_rollover` と区別して保存し、その後の新しい context の消費を隠さない。
- compaction は実行中に閾値を超えた時点で adapter の実行を中断し、通常の yield 終了経路で機械的な
  checkpoint を採る。continuation は yield / budget 終端を受けた時に数え、次の run を始める前に止める。
  回数は WU id とその run のイベントに限定し、兄弟・planner・reviewer の回数を混ぜない。再起動でも復元する。
- 停止はその WU の `blocked(decision)`。既存の `kind=leaf_too_large`、
  `key=auto_leaf_budget:<work_unit_id>:<run_id>` を使い、受信箱の決定として「続ける（run-as-leaf）・
  replan で小さな leaf に分ける・取り下げる」を出す。理由には両方の回数と設定値、直近の進捗、
  root から leaf までの path を載せる。通知だけで済ませず、回答・取り下げを既存の決定 API で処理する。
  「続ける」は checkpoint / 利用可能な session を引き継ぎ、回答以降の回数を新たに数える。
  過去のイベント・累計は消さない。同じ超過で直ちに再停止しない。
- `auto_leaf = false` は採用時に従来の `leaf_too_large` 判断待ちへ戻す。既に発行済みの決定に
  自動回答はしない。設定変更は通常の設定読み込み時に反映する。本番操作はこの変更に含めない。

dispatcher / store に LLM 呼び出しは加えない。試験は fake adapter と一時 store で行い、外部ネットワークや
CPU 焼き負荷を使わずに、即時の stream 通知・終端・未完了 future で境界と中断を再現する。

## 付記（2026-11-04、D14 の「途中目標」の語と案件ページ、ADR 2026-11-04-project-controller 付記 A5）
- D14 の「『途中目標』は新しい画面では使わず『段階』」は、旧 milestones（R5a で撤去、410 のまま）と task の木の段階を指す。
  案件の Roadmap（`/projects/{id}/roadmap`、人が承認した「達成したい状態」の版）は別の名詞で、画面では「Roadmap」と
  「達成したい状態」の語を使う。task の木の段階・ExecutionPlan の stage を長期の目標として流用しない。
- 案件ページの「以前の途中目標（読み取り専用）」は凍結の履歴のまま。Roadmap の panel
  （`web/features/projects/project-roadmap-panel.tsx`）は別の欄で、案件ページへの結線は A9 が行う。

## 付記（2026-11-22、MCP の `decision_answer`・`task_plan_gate` の scope を `tasks:decide` に移した）

- D7（R3a）・D8（R3b）で `tasks:interact` に置いた MCP の `decision_answer`・`task_plan_gate` は、
  [ADR 2026-11-22-external-llm-discussion-exchange](2026-11-22-external-llm-discussion-exchange.md) D6（人の決定 `ext-client-scope` の答え b）で
  `task_approve`・`task_reject` と同じ `tasks:decide` に移した。人の決定・計画・task の承認に答える MCP の道具は `tasks:decide` だけにある。
  `decision_list` は `tasks:interact` のまま（読むだけ）。本文の「scope `tasks:interact`」の記述（D7 の答えの流れ、R3a・R3b の付記）は
  この付記で置き換わる。API（`POST /decisions/{id}/answer`・`POST /tasks/{id}/execution/plan-gate`）と記録の主体（`mcp:<client_id>`）は変えていない。

## 付記: 自分で一時停止した子は `max_parallel_child_tasks` に数えない（2026-11-24）

`agent-docs/adr/2026-11-24-paused-children-free-child-slots.md` で D3 の表の `max_parallel_child_tasks`・R1b 付記 10・R2a 付記 10 を次のとおり明確化する。

- 枠を占めるのは `running` の kind task の unit のうち、子 task 自身に `paused_at` が無いものだけ。自分で一時停止した子は数えない。
  祖先の一時停止で止まっている子は従来どおり数える（D1）。
- 一時停止を解いた子が上限を超えるときは、再開を待たせず一時的に超えてよい。超えている間は新しい子を作らない（D2）。
- unit が枠を待つことは `TaskWait::ChildSlot`（`child_slot`: 待つ unit の key・枠を占める子の id・上限）として `waits` に出す（D3）。
- D10 の生存確認の ready の kind task の unit は、同じ規則で「枠を待つ（`Waiting`・`child_slot`）」と「次の tick で子を作る（`Runnable`）」に
  分ける。待ち合いを受信箱に知らせる経路は足さない（D4）。

## 付記（2026-12-05）: 木の節点でない task の worker の決定

task 01M92GVGVFVPG1SH43Y73MEJ1Q（goal-loop 子 4）。関係: D7、R3a 付記 11.、
[ADR 2026-11-21-worker-decisions-fail-closed](2026-11-21-worker-decisions-fail-closed.md)（以下「fail-closed の ADR」）、
[ADR 2026-11-21-cluster-job-wait-worker-decisions](2026-11-21-cluster-job-wait-worker-decisions.md)（以下「job の wait の ADR」）、
[ADR 2026-11-18-rejected-worker-decisions-reach-human](2026-11-18-rejected-worker-decisions-reach-human.md)（以下「11-18 の ADR」）。

### 契機

2026-12-05 05:33Z、goal-loop 子 1（task 01M9297Q66MS329DFNS1R0QBN4）の worker が `result.json` に決定 `strategy-approve-v1`
（`needed_before: ["self"]`。skill strategy-review の手順 1 の、戦略の文書の人の承認）を書いた。子 1 は CoS が親の子として直接起票した
atomic な task で、`task.tree` も v3 の計画も無い。`Dispatcher::worker_decisions`（`crates/task-dispatch/src/dispatcher/tree_units.rs`）は
木の節点でない task では `None` を返すので、決定は `decisions` 表にも受信箱にも出なかった。task は止まらずに review へ進み、review は
不合格になった。本番の `strategy-approve` の決定は 0 件で、通常の起票の task が出す戦略の承認は人に届く経路が無かった。

### 決定

1. **決定を受け付ける run**: 次の 2 つ。
   - (i) 木の節点（`task.tree` がある task、または有効な v3 の計画を持つ task）の worker の run。今のまま。leaf の run と atomic の
     run の規則は R3a 付記 11.・fail-closed の ADR・job の wait の ADR のとおり。
   - (ii) 木の節点でない task のうち、有効な計画（`execution_plan_active`）が無く、`TaskKind::Execute` で、対話でない
     （`task_core::is_conversation` が偽の）task の worker の run。
   - 判定は `Dispatcher::accepts_worker_decisions` の 1 か所に置く。`worker_decisions`（`result.json` を読む側）と、前置きの節
     （`RunContext.decision_requests`。`task_worker::preamble::decision_requests_section` が書き方を出す）は同じ判定を使う。
     書き方を教えずに読む run と、教えたのに読まない run を作らない。
2. **受け付けない run と理由**:
   - 対話の run（`is_conversation` が真）: 返事そのものが成果で、人への問いは対話の返事で返す。`self` の決定で対話の task を止めると、
     人が話しかけた相手が受信箱の答えを待って返事をしなくなる。
   - `Plan`・`Review`・`Approval` の task の run: 計画・判定・承認そのものが人や reviewer との受け渡しの形を持っており、D7 の
     「仕事を答えまで止めて次の run に答えを渡す」の対象ではない。
   - v1/v2 の計画の WU の run（有効な v1/v2 の計画を持つ task の run を含む）: D7 の無い計画で、`needed_before` が指す unit・段の止め・
     答えによる解放（`task_ops::decision::release_rows`）は v3 の WU の行にしか無い。読んでも止めと解放が効かない。
   - planner の run: 計画の `decisions`（D2）が正本の経路で、`result.json` の `decisions` は読まない（今のまま）。
3. **規則**: (ii) の run は D7 の atomic の run と同じ規則で扱う。`needed_before` は `self` だけを受け付け、それ以外は 11-18 の ADR の
   拒否のまとめ（key `rejected`、`needed_before: [self]`）にする。`self` は節点の止め（`hold_task_for_worker_decisions`、答えるまでは
   `decision_self_hold` で run を起こさない）。答えは次の run の前置きの `answers` に入る（`Event::Answered`、問いの接頭辞
   「人の決定（ADR-0079 D7）: 」）。未回答の上限（`max_open_decisions`）・同じ key の再提出を捨てること・配列でない `decisions` の
   拒否（fail-closed の ADR D2）・終わり方によらず読むこと（fail-closed の ADR の付記）・クラスタ job の wait を開く run の記録
   （job の wait の ADR D1・D5）は、木の節点の atomic の run と同じ経路で効く。木の節点でない task は `task_core::tree::root_id_of`
   が自分の id を返すので、決定の行の `root_id` はその task 自身になる。新しい状態・型・レイヤー・設定の欄・DB の列・event の種類・
   決定の kind は足さない。
4. **`[execution.tree] enabled = false` のとき**: 木の節点でない task の決定も記録しない（前置きの節も出さない）。理由: 止め
   （`decision_self_hold` は flag が偽なら常に `false`）・前置きの書き方の節・答えの注入は同じ flag で切り替わる。記録だけを
   flag の外に出すと、記録されても task を止めない決定ができ、worker は答えを待たずに進む。試験 `tree_disabled_ignores_worker_decisions`
   は残し、flag が偽なら範囲を広げた後も 1 バイトも変わらないことを確かめる。本番の値は `enabled = true`（2026-12-05 に読み取り専用で
   確認。進捗 `agent-docs/progress/2026-12-05-goal-loop-nontree-decisions/adr.md`）。
5. **代償**: 今まで捨てられていた atomic な task の決定が受信箱に届き、受信箱の件が増えうる。`self` の決定を書いた task は、答えが出るまで
   review にも done にも進まない。D7 の形でない `decisions`（checkpoint の形の `{"what", "why"}` など）を書いた run も、11-18 の ADR の
   拒否のまとめ 1 件になり、task は答えまで止まる。過去の件数の見積もり（2026-12-05 に読めた範囲）は同じ進捗に書いた。
6. **置き換える記述**: fail-closed の ADR の D1・I1 の「木の節点の worker の run」は本付記 1. の run に読み替える。同じ ADR の D4 の
   「木の節点でない run・木が無効な run・planner の run は書き方の節を前置きに出さないので読まない」は、本付記 2. の run・木が無効な
   run・planner の run だけに当たる。job の wait の ADR の D1・I1 の「木の節点の run」も本付記 1. の run に読み替える。本 ADR の
   R3a 付記 11. の「木が有効で木の節点の worker の run だけ」は本付記 1. の範囲に広げる。各 ADR の該当の箇所に同じ日の付記・注記を置いた。

## 付記（2026-12-08）: open の決定の needed_before は origin を問わず unit を止める

task 01M9BPT8T211KHY6G8SGVR54E5（調べた記録は `agent-docs/progress/2026-12-08-needed-before-hold.md`）。関係: D7、R5b-prep 付記、R6-1 付記、
[ADR 2026-11-21-cluster-job-wait-worker-decisions](2026-11-21-cluster-job-wait-worker-decisions.md)。

### 契機

task 01M985CY47M9DDTT43VJNZPJYG で、worker が出した決定 `real-llm-pilot-run`（`needed_before: ["real-eval"]`、open）が残っているのに、unit
`real-eval` が 2026-12-08 13:56:48Z に `dependency_ready` で `ready` になり（events seq 1130）、そのまま dispatch された（seq 1139、費用は約 1.88 USD）。
経路は 2 段だった。(1) 12:51:37Z の CoS の PUT（replan v3、seq 787）で、`task_ops::execution::plan_replan` が持ち越した行を `blocked(decision)` から
`pending` に戻し、人・CoS の replan の経路は `task_ops::tree_plan::plan_hold_writes` を呼ばないので止め直さなかった（planner の replan v2 は
seq 728 で止め直していた）。(2) 段 `pilot-fix` の途中確認の continue の後、dispatch gate の `promote_newly_ready` → `task_core::newly_ready`
（`wait::UnitWaitJudge`）が依存と段の障壁だけを見て、決定を見ずに `ready` にした。D7 の「`needed_before` が指す unit は待つ」は、
決定を出した時点の `blocked(decision)` という 1 回の書き込みにしか表れておらず、unit の状態を書き直す経路がそれを落とせた。

### 決定

1. **待ちの規則**: 節点の unit U は、次のどちらかがある間「決定の待ちがある」。
   - (i) その節点の決定の行のうち、まだ止めている行（open、または replan と答えて次の計画の採用がまだの行。`still_holds`）の `needed_before` に
     U の key か `stage:<U の段階>` がある。決定の出どころ（planner・human・worker・daemon）を問わない。
   - (ii) U の `needs_decisions` の key に、回答済みの行が無い。
   - 判定は `task_ops::decision::held_by_decisions` の 1 か所に置く（回答による解放 `release_rows` とクラスタ job の終了 `holds_unit` が既に使う関数）。
     同じ規則を別の関数で書き直さない。
2. **待ちがある unit の扱い**: `ready`・`running`・`needs_continuation` にしない。kind task の unit は子 task を作らない。待ちは既存の
   `blocked(decision)` で表し、解放は既存の `release_rows`（回答・`POST /decisions/{id}/withdraw` の取り下げ）に任せる。
3. **規則を当てる所**:
   - 計画の採用: planner の replan、人の `PUT`・CoS の `PUT`（`put_plan_audited`）・celerisctl の replan、初回の採用のすべてで、持ち越した行と
     新しい行に、計画の採用と同じ transaction で規則を当てる。`plan_hold_writes` の止め直しの条件（今は `needs_decisions` の未回答だけ）を
     規則 1. にそろえる。
   - `pending` → `ready` の昇格: `newly_ready` を使って行を書くすべての経路（dispatch gate と子の状態の写しの後の `promote_newly_ready`、
     `finish_phase_integration` の `ready_promotions`、worker の終わりの `dependency_ready`、`unit_task_deps::settle_external`、`tree_adopt` の昇格）で、
     待ちがある unit は `ready` にせず `blocked(decision)` にする。
   - kind task の unit の子の作成: 照合を `needs_decisions` だけでなく規則 1. にそろえる。
   - どれも決定的な関数のまま（決定の表を読むだけ。dispatcher に LLM を入れない）。
4. **足さないもの**: 新しい task・WU の状態、`blocked_reason`、DB の列、event の種類、設定の欄、新旧の切替は足さない。待ちの正本は決定の行と
   計画の `needs_decisions` で、unit の `blocked(decision)` はそこから導く写しとする（写しが落ちても、上の 3. の各経路が正本から作り直す）。
5. **代償**:
   - 計画を書く者（planner・人・CoS）は、計画の `needs_decisions` から key を外しても open の決定の待ちを外せない。待ちを外すには決定に答えるか、
     取り下げる。今まで replan で黙って解けていた worker の決定の待ちが、答えまで残る。
   - worker の決定の `needed_before` が後の段の unit を指すと、その段は答えが出るまで進まない（D7 の意図どおりだが、人の答えを待つ時間は延びうる）。
   - 計画の採用と昇格のたびに、節点の決定の行を 1 回読む（`decisions` の `root_id` の index）。
6. **この付記の範囲外（既知の残り）**: 決定を出した時点で `running`・`needs_continuation`・`blocked(question|limit|continuation_cap|plan_issue)`
   だった unit（`Dispatcher::worker_decisions` は `pending`・`ready` の unit だけを止める）と、人の質問への回答で `resume_after_answer` が戻す unit
   には、この付記では規則を当てない。同じ記録の「提案」に書いた。
7. **読み替え**: D7 の「待つもの・待たないもの」は本付記 1. の規則で読む。R5b-prep 付記の「人の計画も `plan_hold_writes` を通す」は初回の採用に
   しか効いていなかったので、replan にも当てる（本付記 3.）。
8. **実装（unit hold-fix）**: 規則は `task_ops::decision::hold`（`decision` の子 module。`decision.rs` から移した）に置いた。
   - 昇格: `hold::promotions`（dispatch gate の `promote_newly_ready`・`finish_phase_integration`）と `hold::held_rows`（worker の終わりの
     `dependency_ready`）が、待ちのある unit を `pending` → `blocked(decision)` にする。
   - 計画の採用: `tree_plan::plan_hold_writes`（初回の採用と planner の replan の後の止め）の止め直しの条件を規則 1. にした。replan は
     どの経路（planner・人の `PUT`・CoS の `PUT`・celerisctl）でも `execution::plan_replan` が計画の決定の要求と、計画から消えた
     planner / human の決定の取り下げを版の置き換えと同じ transaction で積む（`tree_plan::replan_decision_events`）。
   - **3. からの読み替え（代償）**: replan の unit の止めは同じ transaction では積まない。replay は版の `ExecutionPlanned` で持ち越した行の
     `blocked_reason` を消し、新しい行の状態を決め直すので、止めは版の event の後にしか運べない。store（`execution_plan_replan_tx`）は版の
     event を最後に積み、CoS の `PUT` の書き込みは task-api（`put_plan_audited`）にあって、どちらもこの unit の変更の範囲の外だった。
     代わりに、dispatch の前に `ready` の leaf を照合して、待ちのある unit を `ready` → `blocked(decision)` に戻す（`hold::ready_holds`。
     dispatch gate の `promotions` と、並列 WU の 2 本目以降の `hold::rehold_ready`）。人・CoS の replan の直後から次の dispatch までは、
     待ちのある unit が `pending`・`ready` に見えうるが、起こされない。同じ止め直しが、規則を当てていない昇格（`tree_adopt` の採用・
     `unit_task_deps::settle_external`。どちらもこの unit の範囲の外）の後も効く。止め直しは状態の書き込み（`blocked(decision)`）で、
     `ready` のまま dispatch だけを見送る表現は足さない。
   - 子 task の作成（kind task の unit）: `hold::is_held` の unit は子を作らない。
   - 試験は `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs`。

## 付記（2026-12-09）: 残りの経路の needed_before の待ち

task 01M9CM3MEY601YK0S9P1311DYG（記録は `agent-docs/progress/2026-12-09-needed-before-hold-paths.md`。経路の番号はその表の 1〜16）。関係: 付記（2026-12-08）、
D7、D18、R2a 付記 9.（走っている run・判定・統合は止めない）、R2b 付記（子が走っている kind task の unit は replan で `running` のまま持ち越す）、
[ADR 2026-11-21-cluster-job-wait-worker-decisions](2026-11-21-cluster-job-wait-worker-decisions.md)。同じ問いの決定の出し直しは
task 01M9CM3MEDB5TEFJG2PCTNE1HY の範囲で、この付記では扱わない。

### 契機

付記（2026-12-08）は、計画の採用と `pending` → `ready` の昇格と子 task の作成に待ちの規則を当て、次を範囲外に残した（同じ付記の 6.・8.、記録の
`agent-docs/progress/2026-12-08-needed-before-hold.md` の提案 1・3）。
- 決定を出した時点で `running`・`needs_continuation`・`blocked(question|limit|continuation_cap|plan_issue)` だった unit（表の 11）。指された unit は
  答えを待たずに続く。
- 人の質問への回答で戻る unit（表の 12。`resume_after_answer`）。決定を見ずに `ready`・`needs_continuation` に戻る。
- 後からの採用（`tree_adopt::prepare_adopt` の `release_dependents`）と `unit_task_deps::settle_external` の昇格（表の 5 の残り）。`hold::promotions` を通らない。
- 人・CoS・celerisctl の replan（表の 3）。unit の止めが版の event と同じ transaction に無く、commit の時点で待ちのある unit が `ready` として記録される。
- planner の採用の止め（表の 16。`Dispatcher::apply_tree_plan_holds`）。採用と別の transaction で、失敗は警告だけ。

設計 brief は選択肢 B を採った。不採用の案と理由は下の「### 選択肢」に書く。

### 決定

1. **規則は 1 つ**: 「他の unit の open の決定に指された unit」（付記 2026-12-08 の 1. の「決定の待ちがある」unit。判定は `task_ops::decision::hold` の
   `held_by_decisions` の 1 か所のまま）は、`ready`・`pending`・`needs_continuation`・`done` に進む時点で、その行き先の代わりに `blocked(decision)` にする。
   - `blocked(question|limit|continuation_cap|plan_issue|cluster_jobs 等)`・`failed` に進むときは、その理由を保つ（`blocked(decision)` で上書きしない）。
     規則はそこから戻る時点（質問への回答・job の終了・人の resume など）で当てる。
   - **質問と決定の両方を持つ unit**: どちらが先でも、unit が次の run を起こすのは両方に答えが出た後になる。決定が先なら、unit の run が質問で
     終わると `blocked(question)` になり（理由を保つ）、質問に答えた時点でまだ決定が open なら `blocked(decision)` に移る（4.）。質問が先なら、
     `blocked(question)` のまま決定が出て（3. は止めない）、同じく回答の時点で移る。決定に先に答えた場合は、質問の回答で通常どおり戻る。人には
     質問と決定が別々の件として届き、別々に答える。
   - **self の止めとの違い**: 決定を出した run 自身の unit（`needed_before: ["self"]`）の止めは `run_settlement::work_unit::hold_for_worker_decisions`
     のまま変えない。self の止めは、run の行き先が質問・失敗でも `blocked(decision)` にし、質問は決定の止めの文に畳む（「止めた質問: …」）。
     理由: self では同じ run が質問と決定を同時に出しており、答えを入れた次の run が両方を扱う。1 件の止めで人に返せる。他の unit に指された
     unit の質問は、その unit 自身の run が別の場面で出したもので、決定とは独立している。畳むと、質問と決定のどちらが先かで扱いが 2 通りになる
     （選択肢 E）。
2. **走行中の unit（`running`）**: 決定を出した時点で run を止めない（R2a 付記 9.。lease を取り消さない。選択肢 A は不採用）。run の終わり
   （`run_settlement::work_unit` の WU の精算）で、まだ待ちがあれば次のように書く。
   - 行き先が `needs_continuation` なら、通常の遷移（`running` → `needs_continuation`。checkpoint の記録はそのまま）の後に、止めの遷移
     （`needs_continuation` → `blocked(decision)`、reason `decision`）を同じ書き込みに積む。
   - 行き先が `ready`・`pending`・`done` なら、`running` から `blocked(decision)` にする（self の止めと同じ形: lease を外し、`plan_complete` を偽に
     戻し、昇格・依存の止めの副作用を書かず、task の trigger も戻して最後の unit でも task を review に進めない）。`done` は記録しない
     （WU の行の `done` も `done` への遷移も書かない）。
   - 行き先が `blocked(question 等)`・`failed` なら 1. のとおり理由を保つ。
   - **代償**: run が `done` で終わった unit も、答えを入れた run をもう 1 本起こす（run が 1 本増える。費用と時間がかかる）。その run は答えを
     見て前の run の成果をそのまま認めるか、やり直す。`done` のまま答えを届けない案（選択肢 C）は、`needed_before` の「答えの前にこの unit を
     終えない」の意味と self の止めの規則を 2 通りにするので採らない。
3. **`needs_continuation` の unit**: 決定を出した時点（`Dispatcher::worker_decisions`）で `blocked(decision)` にする（今の `pending`・`ready` に加える）。
   止めの行は `hold` の行の組み立て（`hold::hold_row`）で作り、`worker_decisions` に名指しの判定と行の組み立てを別に持たない。決定を出した時点の
   `running` は 2.、`blocked(*)`・`failed` は 1. のとおりこの時点では書かない。
4. **質問等への回答で戻る unit**: 回答の遷移（`blocked` → `ready`・`needs_continuation`、reason `answer`。D18 のとおり窓を 0 に戻す）は今のまま
   残し、まだ待ちがあれば止めの遷移（→ `blocked(decision)`）を同じ書き込みに積む。回答の遷移を残す理由: 窓を 0 に戻したことと回答そのものが
   events に残り、replay が同じ状態を出す。止めの遷移の `from` が戻り先を決める（5.）。
5. **解放の戻り先**: 答え・取り下げで `held_by_decisions` が偽になった unit（`task_ops::decision::release_rows`）は、その unit の最後の止めの遷移
   （`blocked(decision)` への `WorkUnitTransitioned`）の `from` に戻す。
   - `from` が `needs_continuation` なら `needs_continuation`（2.・3.・4. で止めた continuation の続き。checkpoint から続ける）。
   - kind task の unit で `from` が `running` なら `running`（6.）。`done` は書かない。
   - 他は従来どおり、依存が満たされ段が今の段なら `ready`、でなければ `pending`。self の止め（leaf の `from` が `running`）は今と変わらない。
   - **`waited_units` を畳めるか**: この task では畳まない。クラスタ job の終了の止め（`job_end_target`）は `blocked(cluster_jobs)` から直接
     `blocked(decision)` を書くので、止めの遷移の `from` は `blocked` で、状態しか持たない `from` からは job の wait と他の止めを区別できない。
     `waited_units`（`runs` 索引の最後の run が `Waiting`）は `from` が `blocked` の行の戻り先として残す。畳める条件は 2 つ: (a) job の終了の書き込みを
     4. と同じ形（通常の遷移 → `needs_continuation` の後に止めの遷移）にする。(b) 本番の DB に、旧い形で書いた job の終了の止めの行
     （`blocked(decision)` で最後の止めの遷移の `from` が `blocked`、最後の run が `Waiting`）が残っていないことを読み取り専用で確かめる。
     撤去の責任者は 10. と同じ後続 task。
   - **置き換えの注記**: この項は付記（2026-12-10）の 6. で置き換えた（`waited_units` を畳む）。本文は記録として残す。
6. **kind task の unit（子 task を持つ unit）**: 子 task は止めない（子は自分の run を続ける。子の状態を親の決定で書き換えない）。
   - 子が `done` で終わった時点（`reconcile_tree_units` の照合で `unit_mirror` が `done` を写す前）に unit が指されていれば、unit を `running` から
     `blocked(decision)` にする。`child_task_id` は保ち、`done`・`WorkUnitCommitted`・`head_commit` は書かない。
   - 解放は `running` に戻す（5.）。`done` は書かない。次の照合の `unit_mirror` が、`commit_child_branch` の commit・`WorkUnitCommitted`・`head_commit`
     を含めて `done` を写す。写しの owner は `reconcile_tree_units` の 1 か所のまま（解放の側で `done` を写す案は選択肢 G で不採用）。
   - 止めている間の replan: `task_ops::execution::plan_replan` は、`blocked(decision)` で `child_task_id` のある kind task の unit を `running` で持ち越し、
     子の結び付きを保つ（R2b 付記の「子が走っている kind task の unit は `running` のまま持ち越す」を広げる。選択肢 I）。続けて 9. の止めが
     `running` → `blocked(decision)` を積むので、解放は 5. のとおり `running` に戻る。replay は持ち越しの遷移（to `running`）を `ExecutionPlanned` の前に
     当て、`running` の行の子を保つので、`task_ops::replay` は変えない。子は作り直さない。
   - 子の `failed`・`cancelled` の写し（`unit_mirror` が unit を `failed` にする）は 1. のとおり変えない。子がまだ無い kind task の unit は、付記
     （2026-12-08）3. のとおり子を作らない。
   - **代償**: 子の仕事は答えを見ずに進み、答えが方針を変えても子の成果はそのまま残る。答えに合わせるには、親の planner・人が replan で unit を
     作り直すか、決定を取り下げる。子が `done` でも、答えまで親の段は進まず、子の branch は親に取り込まれない。
7. **取り下げ**: 決定の取り下げ（`POST /decisions/{id}/withdraw`。`withdraw_rows`）は、走った後に止めた unit（2.・3.・4.・6. の `blocked(decision)`）も
   `cancelled` にする（今の `pending`・`ready`・`blocked` の対象に含まれる。doc の「まだ走っていないもの」を直す）。代償: 走った分の成果
   （leaf の WU の commit、kind task の unit の `done` の子の branch）は統合されない。取り下げは「この unit は要らない」という人の判断として扱う。
8. **昇格の残り**: 後からの採用（`tree_adopt::prepare_adopt` の `release_dependents`）と `unit_task_deps::settle_external` の昇格は、行を `hold::promotions`
   に通す。初回の人の採用（`tree_adopt::apply_plan_adoptions`）は `hold::promotions` を通さず、`tree_plan::plan_hold_writes` に任せる。理由:
   `plan_hold_writes` は同じ採用で取り下げた決定（計画から消えた planner・human の決定）を除いた決定の行で判定する。昇格の側で先に止めると、
   同じ採用で取り下げた決定に指された unit まで止まる。
   - 実装（unit hold-promote）: 通す入口は `hold::hold_promotions`（`hold::promotions` の中の昇格の止めと同じ関数。`promotions` は
     `ready_holds` も返すので、採用の書き込みに関係の無い行が入らないよう昇格だけの入口を使う）。昇格の行の組み立ては
     `hold::dependency_promotions` の 1 か所（`promotions` と両方の採用が使う）で、`release_dependents` は消した。`settle_external` は
     `task_ops::external_deps` に移した（`unit_task_deps` は `tree`・`wait` が読み、`tree`・`decision` の循環から辿られるので、
     `unit_task_deps` から `decision` を読むと repo health の `deps.cycle` が fail する）。
9. **採用と replan の止め（すべての origin）**: planner の replan、人の `PUT`、CoS の `PUT`（`put_plan_audited`）、celerisctl の replan、初回の採用の
   どれでも、止めは `tree_plan::plan_hold_writes` の 1 か所で `leaf_too_large` → `limit` → 決定 の順に組み、版の event（`ExecutionPlanned`）の後に
   同じ transaction で積む。
   - planner は `TreePlanOutcome` を採用の関数（`execution::replan`・`plan_replan`・`adopt_plan_with_children`）に渡す。`Dispatcher::apply_tree_plan_holds`
     （採用と別の transaction、失敗は警告だけ）と `tree_plan::replan_decision_events` は消す（`plan_hold_writes` に畳む）。
   - store の `SqliteStore::execution_plan_replan(_tx)` と planner の採用の store 関数は、版の event の後に積む event を受け取る（crate 内の API の
     引数。wire・HTTP・CLI の欄は足さない）。task-api の `put_plan_audited` もこれを使い、監査の行・版の event・止めの遷移を同じ transaction で書く。
   - 止める行に先に積む「replan vN」の遷移は、行き先を `pending` にして残す（`ready` を記録しない）。replay は「replan vN」の遷移で kind task の
     unit の子の結び付きを外す今の条件のまま動く（止めの遷移でも結び付きを外す案は選択肢 H で不採用）。6. の持ち越しの行は「replan vN」の遷移が
     `running` になる。
   - 順の理由: 決定の止めを先に積むと、`leaf_too_large`・`limit` の止めの対象（`pending`・`ready` の行）から unit が外れ、別の決定に答えると gate を
     通らずに unit が走る（選択肢 D）。
   - これで、replan の commit の時点で待ちのある unit が `ready` として記録されることは無くなる。
10. **dispatch の前の止め直し（`hold::rehold_ready`・`hold::ready_holds`、`promotions` の `ready` の部分）**: 残し、`needs_continuation` の unit にも広げる
    （continuation の dispatch の前にも呼ぶ）。
    - 頼る writer: 待ちの規則を同じ transaction で当てられない次の 3 つ。`SqliteStore::recover_work_unit`（持ち主の無い `running` の WU を
      `ready`・`needs_continuation` に戻す）、credential の再開（`credential_resume::requeue_work_unit`。`blocked` → `ready`・`needs_continuation`）、
      repair の行（store の `review_repair_apply`・`delivery_repair_apply` が足す repair の WU）。
    - 残す理由: 3 つとも task-core の store か lease・credential の高 risk の class にあり、store は `task_ops` の規則を呼べない（依存は task-ops →
      task-core の一方向）。規則を store に写すと二重実装になり、lease・credential・store の class を広く変える（選択肢 F は不採用）。
    - 代償: 3 つの writer の commit から次の dispatch までは、待ちのある unit が `ready`・`needs_continuation` として DB・GUI に見えうる（起こされは
      しない）。止めの経路が writer と止め直しの 2 つになり、規則を当て忘れた新しい writer を止め直しが隠しうる。この task で直した writer
      （2.〜9.）は writer ごとの試験で守り、止め直しに頼らない。
    - 撤去の条件: 上の 3 つの writer が同じ transaction で規則を当て（書き込みを task-ops に移す、または task-ops が組んだ止めの行を store の
      transaction に渡す）、writer ごとの試験で確かめた後に、`rehold_ready`・`ready_holds`・`dispatcher/work_units.rs` の呼び出し・`promotions` の
      `ready` の部分を消す。
    - 撤去の責任者: 後続の task。この task の closeout の unit が進捗の「提案」に書き、人（rmaeda）か operator が起票する。起票と撤去までは、
      `task_ops::decision::hold` を変える unit が止め直しの範囲（上の 3 つの writer と `needs_continuation`）を保つ。
    - **置き換えの注記**: この 10. は付記（2026-12-10）の 1.〜7. で置き換えた（全ての writer が書き込みの transaction の中で規則を当て、
      止め直しを撤去する）。本文は記録として残す。
11. **付記（2026-12-08）の読み替え**:
    - 6.（範囲外の既知の残り）: 決定を出した時点の `running`・`needs_continuation`・`blocked(question 等)` の unit と、質問の回答で戻る unit は、本付記の
      1.〜4. で規則を当てる。範囲外ではなくなる。
    - 8.: 「replan の unit の止めは同じ transaction では積まない」は本付記 9. に置き換える（版の event の後に同じ transaction で積む）。「止め直しが
      `tree_adopt`・`settle_external` の昇格の後も効く」は本付記 8. に置き換える（両者は `hold::promotions` を通す）。dispatch の前の止め直しは、本付記
      10. の 3 つの writer のために残る。planner の採用の止めは `apply_tree_plan_holds` でなく 9. の `plan_hold_writes` が版と同じ transaction で積む。
12. **足さないもの**: 新しい task・WU の状態、`blocked_reason`、DB の列・表・migration、event の種類、設定の欄、新旧の切替は足さない。待ちは既存の
    `blocked(decision)` で表し、戻り先は既存の event（止めの `WorkUnitTransitioned` の `from`）から導く。足す分岐は run の終わり・決定を出した時点・
    回答の直後・子の `done` の写し・解放の戻り先・昇格の残り・replan の「replan vN」の行き先・止め直しの範囲で、足す port は store の版の後の
    event の引数（crate 内）と採用の関数の `Option<TreePlanOutcome>` の引数だけ。

### 選択肢

| 案 | 内容 | 採否と理由 |
|---|---|---|
| A | 決定を出した時点で走行中の run を止める（lease を取り消す） | 不採用。R2a 付記 9. に反し、途中の仕事を捨て、lease の class に触れる |
| B | 上の 1.〜12.（1 つの規則、run は止めない、質問は残す、kind task の unit は子の `done` を答えまで写さない、採用・replan の止めは `plan_hold_writes` の 1 か所で版と同じ transaction、止め直しは `needs_continuation` に広げて残す） | 採用。待ちの表現は `blocked(decision)` の 1 つで、新しい状態を足さない。規則は `hold` の 1 か所、止めの組み立ては `plan_hold_writes` の 1 か所 |
| C | 走行中の unit の run が `done` で終わったら（kind task の子が `done` になったら）`done` のままにする | 不採用。`needed_before` の意味と self の止めの規則を 2 通りにする |
| D | planner の replan で版の transaction に決定の止めだけを積み、`leaf_too_large`・`limit` は採用の後の `apply_tree_plan_holds` に残す | 不採用。止めの組み立てが 2 か所になり、別の決定に答えると gate を通らずに unit が走る |
| E | 他の unit に指された unit の run が質問で終わったら、self と同じく質問を決定の文に畳む | 不採用。質問と決定の順で扱いが 2 通りになる |
| F | 止め直しを外し、`recover_work_unit`・credential の再開・repair の行にも同じ transaction で規則を当てる | 不採用（この task）。store は `task_ops` の規則を呼べず、写すと二重実装。撤去の条件と責任者を 10. に書いた |
| G | 子の `done` の時点で止めた kind task の unit の解放で、子の `done` を直接写す（または `ready` に戻す） | 不採用。`done` の写しの owner は `reconcile_tree_units` で、git に触れない解放で写すと commit・`WorkUnitCommitted`・`head_commit` が抜ける。`ready` に戻すと照合にも子の作成にも拾われない |
| H | replan の止めの遷移でも replay が kind task の unit の子の結び付きを外す | 不採用。子の `done` の時点の止めは結び付きを保つ必要があり、区別に reason の追加と event-apply の class の変更が要る |
| I | 止めている間の replan で、子のある `blocked(decision)` の kind task の unit を `running` で持ち越す | 採用（6.）。持ち越さないと replan が `child_task_id` を外し、答えの後に子が作り直される |

### 守る不変条件と試験

- open の決定の `needed_before` か `needs_decisions` の未回答に指された unit は、2.〜9. のどの writer の後も `pending`・`ready`・`needs_continuation`・`done`
  として commit されない（10. の 3 つの writer は次の dispatch の前に止まる）。試験の接頭辞は `needed_before_hold_`（task-dispatch の
  `dispatcher/tests/tree_decisions/needed_before_hold.rs` ほか、task-api の CoS の `PUT`）。各経路の試験の名前は記録の表に書く。
- 走行中の run は取り消さない（lease-single-holder）。done の判定（checks・reviewer）と費用の精算は変えない。
- 決定に答えると止めた unit が 5. の戻り先に戻って dispatch され、答えが run の前置きに入る。origin planner の決定、`needed_before: ["self"]`、
  取り下げ、関係の無い unit の dispatch、付記（2026-12-08）で直した経路の挙動は変わらない。replay（`task_ops::replay`）は DB の行と一致する。

## 付記（2026-12-10）: 書き込みの transaction の中で待ちの規則を当て、dispatch の前の止め直しを撤去する

task 01M9E8CT4T25MBRKH0XPH7MZWT（記録は `agent-docs/progress/2026-12-10-needed-before-hold-writers.md` と、WU ごとの
`agent-docs/progress/2026-12-10-needed-before-hold-writers/<unit>.md`。この付記の設計は同じ dir の `adr.md`）。task 01M9CM3MEY601YK0S9P1311DYG の記録
`agent-docs/progress/2026-12-09-needed-before-hold-paths.md` の「提案」1・2 を実装する。関係: 付記（2026-12-08）、付記（2026-12-09）、
[ADR 2026-11-21-cluster-job-wait-worker-decisions](2026-11-21-cluster-job-wait-worker-decisions.md)、ADR-0040 D4 付記（2026-10-05。
`SqliteStore::instance_register_if` の `admit`）。回収した unit の continuation の前置き（`recover_work_unit` の checkpoint の導出）は
task 01M9E8CT4JFYEM0D89KZ5CB6Y6 で直っており、この付記はその形を前提にする。

### 契機

付記（2026-12-09）の 10. は、待ちの規則を同じ transaction で当てない 5 つの writer（`SqliteStore::recover_work_unit`、
`credential_resume::requeue_work_unit`、store の `review_repair_apply`・`delivery_repair_apply`、統合の repair の
`Dispatcher::add_integration_repair`）のために、dispatch の前の止め直し（`hold::ready_holds`・`hold::rehold_ready`、`hold::promotions` の
`ready` の部分）を残した。止め直しには次の欠点がある。
- writer の commit から次の dispatch まで、待ちのある unit が `ready`・`needs_continuation` として DB・GUI に見える。
- 止めの経路が writer と止め直しの 2 つになり、規則を当て忘れた新しい writer を止め直しが隠す。

調べると、付記（2026-12-09）で「書く時点で止める」とした経路も、判定に使う決定の行・節点の events・unit の行を書き込みの
transaction の外（`SqliteStore` の別の読み）で読んでいた。読みと書きの間に別の thread が決定を出す・答える・計画を採用すると、
判定は古い状態に基づく。起こりうる結果は 3 つある。
- 止めの取りこぼし: 読みの後に出た決定に指された unit を `ready` で書く。今は止め直しが dispatch の前に拾うので、止め直しだけを
  消すとこの競合が表に出る。
- 起こしの取りこぼし: 読みの時点では open だった決定に人が答えて解放が commit した後に、古い判定で unit を `blocked(decision)` に書く。
  解放は終わっているので、unit を起こす者がいない。
- 古い行の書き戻し: `update_work_unit_tx` は id だけで行全体を書く。外で読んだ行を書くと、間に別の writer が書いた状態
  （replan の `superseded`・持ち越し、解放など）を古い行で上書きする。

### 決定

1. **原則**: unit を `ready`・`needs_continuation` に書く側（下の表の writer）、決定を出す側（決定の行と、指した unit の止めを書く）、
   解放する側（回答・取り下げ・訂正・CoS の解放）のどれも、判定に使う決定の行・節点の events・unit の行を、自分の書き込みの
   IMMEDIATE transaction の中で読む。transaction の外で読んだ行は、呼ぶかどうかの候補選びにだけ使い、判定にも書く行の元にもしない。
   - IMMEDIATE transaction は BEGIN で書き込みの lock を取るので、中で読んだ状態は commit まで他の writer に変えられない。どの thread の
     writer も、他の writer の commit の前か後の状態を読む。決定を出す側の commit の後に書く writer はその決定を見て止める。commit の前に
     書かれた unit は、決定を出す側が自分の transaction の中で読んで止める（付記 2026-12-09 3.）。解放の後の writer は解放後の決定を読む。
   - 規則は `task_ops::decision::hold` の 1 か所のまま（`held_by_decisions`・`hold_row`・`after_answer`・`hold_promotions`、解放の
     `decision::release_rows`）。変えるのは読む場所だけで、規則の意味（どの unit をいつ止め、答えでどこに戻すか）は変えない。
2. **口の形**: store の writer（task-core）は、`task_ops::decision::hold` が組んで渡す判定の口を、書き込みの IMMEDIATE transaction の中で呼ぶ。
   - 口は `&dyn Fn`（`instance_register_if` の `admit: &dyn Fn(&[DaemonInstance]) -> bool` と同じ形。判断の中身は呼び出し側にあり、
     store は読んで渡し、返ったものを書く）。口の型は task-core に置き、中身は task-ops が作る。依存は task-ops → task-core の一方向のまま。
   - 口に渡すもの: writer が同じ transaction で読んだ節点の unit の行（writer 自身の書き込みを当てた後）・節点の決定の行・節点の events。
     口が返すもの: 同じ transaction で書く止めの行と遷移（`hold::hold_row` の形。`from` は writer が書いた状態、理由 `decision`）。
     解放（`decision_resolve_apply_tx`）の口は、戻す行と遷移（`release_rows`）を返す。
   - store は決定を解釈しない（`needed_before`・`needs_decisions`・`still_holds` を読まず、規則を写さない）。決定の行と events は
     既にある読み出しの transaction 版で読むだけにする。
   - 口の中で `SqliteStore` の関数を呼ばない（writer が `SqliteStore::lock` の `Mutex` を持っているので、呼ぶと止まる）。口は渡された行だけを
     読む関数にする。今の store から読む判定（`hold::held_unit_ids`・`held_rows`・`is_held`・`hold_promotions`・`decision::holds_unit`）は、
     渡された行に当てる関数に替える。
   - 口は省けない引数にする（`Option` にしない。口の無い同名の writer を残さない）。止めを当てない writer を型で作れないようにする。
   - 口は crate の中の API の引数で、wire・HTTP・CLI の欄は足さない。呼び出し側が既に transaction を持つ経路（解放の
     `decision_resolve_apply_tx`、CoS の監査の `put_plan_audited` → `execution_plan_replan_tx`、人の採用の `execution_plan_adopt_tree_tx`、
     `tree_adopt_apply_tx`）も、`*_tx` の関数が同じ口を受け取る。
3. **競合の表**: unit を書く経路 × 決定を出す経路。thread の欄の「tick」は daemon の tick の thread（`Dispatcher` の `&mut self`。worker・reviewer の
   完了の取り込み〈`drain_completions`〉、クラスタ job の通知〈`apply_cluster_job_notice`〉、tick の loop の `delivery::tick` を含む）、
   「API」は task-api の handler（人・CoS・MCP・celerisctl）、「credential」は `tick_credential_waits` が起こす別の thread
   （`CredentialResumer::process`）。決定を出す経路は 2 つ。
   - (W) `Dispatcher::worker_decisions`: tick。unit を transaction の外で読み、決定の行と、指した `pending`・`ready`・`needs_continuation` の
     unit の止めを `work_units_apply` で書く。
   - (P) 採用と replan（`tree_plan::plan_hold_writes`）: planner の採用・replan は tick（`health_review::plan_adoption::adopt_prepared`）、
     人・CoS・celerisctl は API。計画の決定の要求と止めを版と同じ transaction で書くが、決定の行は transaction の外で読む。

   tick の writer と (W) は同じ thread で順に走るので、読みと書きの間に (W) は入らない。(P) の API の経路・解放（API）・credential の
   thread とは交わる。「読み」の欄は基準の commit（`git merge-base HEAD main`）の形。

   | # | unit を書く経路 | thread | 判定の読み | (W) との競合 | (P) との競合 | 直す unit / 直さなくてよい理由 |
   |---|---|---|---|---|---|---|
   | 1 | `SqliteStore::recover_work_unit`（`close_aborted_run`・lease の回収・`restart_reconcile`・孤児の引き継ぎ・shutdown から） | tick | 決定を読まない（checkpoint の導出だけ transaction の中） | 交わらないが、決定を見ないので commit の時点で待ちのある unit が `ready`・`needs_continuation` | API の採用の後でも決定を見ない | fix-port（口を置き、ここに最初に当てる）・unify-ops（行の出所を CAS の後に同じ transaction で読み直した行と確かめた。12.） |
   | 2 | `credential_resume::requeue_work_unit` | credential | 決定を読まない。unit も外で読み、`work_unit_transition` で書く | 交わる（別の thread） | 交わる | fix-credential（口つきの書き込み）・unify-dispatch（transaction の中で読んだ行から書く。12.） |
   | 3 | `review_repair_apply`（`apply_review_repair`） | tick | 決定を読まない | 交わらないが決定を見ない | 決定を見ない | fix-repair（口）・unify-ops（store の中の書き込み。12.） |
   | 4 | `delivery_repair_apply`（`delivery::tick`） | tick（`Dispatcher::tick` の外、同じ thread） | 決定を読まない | 同上 | 同上 | fix-repair（口）・unify-ops（store の中の書き込み。12.） |
   | 5 | `Dispatcher::add_integration_repair`（`work_units_apply`） | tick | 決定を読まない | 同上 | 同上 | fix-repair（口）・unify-dispatch（統合 WU と repair の行を transaction の中で読んだ行から組む。12.） |
   | 6 | 解放（`plan_answer`・取り下げ・訂正・CoS の解放 → `plan_effect` → `release_rows` → `decision_resolve_apply_tx`） | API | unit・events・決定の行を外で読む。transaction の中は決定の状態の確認（`expect`）だけ | 交わる。読みの後に出た決定に指された unit を戻しうる | 交わる。replan が書き換えた行を古い行で書き戻しうる | fix-release（判定を transaction の中へ）・unify-read（材料の読みを `judge_materials_tx` の 1 つに。12.） |
   | 7 | dispatch gate の `promote_newly_ready`（子の状態の写しの後も） | tick | `hold::promotions` が外で読み、1 行ずつ `work_unit_transition` で書く | 交わらない | 交わる。API の答えの後に古い判定で止めうる（起こしの取りこぼし）。API の採用が出した決定を見ずに `ready` にしうる | fix-tick（判定を transaction の中へ）・unify-dispatch（transaction の中で読んだ行から書く。12.）・remove-rehold（`ready_holds` の部分を消し、`hold::dependency_promotions` を呼ぶ。7.） |
   | 8 | `finish_phase_integration` の昇格 | tick | 外で読み、統合の完了と同じ書き込みで書く | 交わらない | 7 と同じ | fix-tick（判定を transaction の中へ）・unify-dispatch（`hold::transitions_build` で読んだ行から組む。12.） |
   | 9 | 質問等への回答の再開（`resume_after_answer` → `hold::after_answer`） | tick | `held_rows` が外で読む | 交わらない | 7 と同じ | fix-tick（判定を transaction の中へ）・unify-dispatch（`hold::write_transitions` で読んだ行から書く。12.） |
   | 10 | `external_deps::settle_external` | tick | `hold_promotions` が外で読む | 交わらない | 7 と同じ | fix-tick（判定を transaction の中へ）・unify-ops（transaction の中で読んだ行から書く。12.） |
   | 11 | 後からの採用（`tree_adopt::prepare_adopt` → `tree_adopt_apply_tx`） | API | `hold_promotions` が外で読む | 交わる | 交わる | fix-adopt（口）・fix-decide（`tree_adopt_apply_tx` の読み直しを `work_units_judge_node_tx` に寄せた） |
   | 12 | クラスタ job の終了（`cluster_wait_unit_row` → `job_end_target` → `holds_unit`） | tick | 外で読む | 交わらない | 7 と同じ | fold（6. の形に替えるのと同じ変更で、判定を書き込みの transaction の中に移す） |
   | 13 | 子の done の写し（`reconcile_tree_units` → `unit_mirror`、kind task の unit） | tick | `hold::is_held` が外で読む | 交わらない | 7 と同じ | fix-child（`tree_units.rs`。10.） |
   | 14 | run の終わり（`run_settlement::work_unit` の `hold_for_other_decisions`、worker の終わりの `dependency_ready` の `held_rows`） | tick | 外で読む | 交わらない | 7 と同じ | fix-settle（`worker_finish.rs`。9.） |
   | 15 | 決定を出す側の止めの書き込み（(W) 自身） | tick | unit を外で読み、行全体を `work_units_apply` で書く | — | 交わる。API の replan が `superseded` にした行・持ち越した行を古い行で書き戻しうる。API の解放の後に古い行で止めうる | fix-decide |
   | 16 | 採用・replan の止め（(P) 自身。`adopt_plan_with_children`、`prepare_human_plan_adoption` → `execution_plan_adopt_tree_tx`、`plan_replan` → `execution_plan_replan_tx`、task-api の `execution.rs` の人・CoS の経路） | API（人・CoS・celerisctl）、tick（planner） | 決定の行を外で読む | API の経路は交わる | API の経路どうし（解放を含む）が交わる | fix-adopt（口）・unify-store（replan が書き換える既存の行を transaction の中で読み直した行から組む。11.） |
   | 17 | 子 task の作成（`child_creation_candidates` → `tree_child_create`） | tick | `is_held` が外で読む | 交わらない | 交わるが害が無い | 直さなくてよい。`tree_child_create` は同じ transaction で unit が `ready` で子が無いことを確かめる。決定を出す側は指した unit を `blocked(decision)` にして commit するので（15・16 を直した後は transaction の中で）、読みの後に決定が出れば作成は何も書かない。読みの後に答えで待ちが外れた場合は、次の照合で子を作るだけ。`is_held` は候補選びに残す |
   | 18 | leaf の dispatch（`acquire_work_unit_lease`。`ready`・`needs_continuation` → `running`） | tick | unit の状態を transaction の中で確かめる（CAS） | 交わらない | 交わるが害が無い | 直さなくてよい（lease の class）。1〜16 を直した後は、`ready`・`needs_continuation` の行に commit の時点で待ちは無い。読みの後に決定が出れば、決定を出す側が unit を `blocked(decision)` にするので lease の CAS が落ちる |

   - 直す unit の分け方: `worker_decisions`（`tree_units.rs`）は fix-decide。`tree_units.rs` の子の done の写し（表の 13）は fix-child。`worker_finish.rs` の run の終わり（表の 14）は fix-settle。採用（`adopt_plan_with_children`・
     `prepare_human_plan_adoption` → `execution_plan_adopt_tree_tx`）・replan（`plan_replan` → `execution_plan_replan_tx`）・`tree_adopt`
     （`prepare_adopt` → `tree_adopt_apply_tx`）と task-api の `execution.rs` の CoS・人の経路は fix-adopt。`work_units.rs`・`phase_integration.rs` の
     昇格と `external_deps` は fix-tick。解放は fix-release。5 つの writer は fix-port（口と `recover_work_unit`）・fix-credential・fix-repair。
     段 unify（12.）は、外で読んだ行を書く口を撤去した: credential の再開・統合の repair・昇格・回答の再開（表の 2・5・7〜9）は unify-dispatch、
     `settle_external`（10）と store の中の書き込み（1・3・4）は unify-ops、replan の既存の行（16）は unify-store、解放の材料の読み（6）は
     unify-read。止め直しの撤去（7.）は remove-rehold、`waited_units` を畳む変更（6.）は fold。表の「直す unit」の欄は、最後の計画（v5）で
     その行の writer を変えた unit を全て挙げる（closeout が各 unit の commit と照らして確かめた）。
   - 試験: writer ごとに、直す前の commit で落ち、直した後に通る決定的な試験（接頭辞 `needed_before_hold_`）を置き、writer の commit の
     直後の状態を見る（`needed_before_hold_reclaimed_run` は dispatch の前の止め直しでなく `recover_work_unit` の直後を見る形に直す）。
     競合は sleep・壁時計に頼らず、読みの後・書きの前に別の書き込みを挟む試験専用の hook か、読みと書きを分けて呼ぶ形で再現する
     （`agent-docs/guides/testing.md`）。
4. **選択肢と理由**（設計 brief）:

   | 案 | 内容 | 採否と理由 |
   |---|---|---|
   | A | store の writer が書き込みの IMMEDIATE transaction の中で読み、`task_ops::decision::hold` が渡す口（`&dyn Fn`）を呼んで止めの行を積む | 採用。規則は `hold` の 1 か所のまま、store は決定を解釈しない。writer の CAS・checkpoint の導出・lease の扱いは store に残り、lease の class を変えない。`instance_register_if` の `admit` と同じ形で、新しい仕組みを足さない |
   | B | 書き込みを task-ops に移す（task-ops が `write_tx` を開き、store の読みと書きの `*_tx` を並べる） | 不採用。`recover_work_unit` の CAS（lease の class）や repair の行の組み立てが store と task-ops に分かれ、unit・決定・events の transaction 版の読みと各 writer の `*_tx` を store の公開 API に足す。呼び出し側が既に transaction を持つ経路（解放・CoS の監査）は今も B の形だが、そこでも判定は A の口で `*_tx` の中に置く |
   | C | 規則を store に写す | 不採用。二重実装（`duplicate_implementation`） |
   | D | 止め直しを残す（付記 2026-12-09 10. のまま） | 不採用。commit から dispatch まで待ちのある unit が見え、止めの経路が 2 つになり、起こしの取りこぼしと古い行の書き戻しは直らない |
   | E | 楽観的な確認（読んだ決定の版を書き込みで確かめ、違えば読み直す） | 不採用。決定の版を表す列か比較の仕組みと、各 writer のやり直しの loop が要る |
   | F | process の中の lock で決定を出す側と writer を直列にする | 不採用。新しい状態（lock）を足し、SQLite の lock と 2 段の順序ができる。lock を取り忘れた writer を検出できない |
   | G | A に加えて止め直しを「念のため」残す | 不採用。新旧の 2 経路（`unapproved_fallback_or_switch`、ADR 2026-10-11-breaking-changes-by-default） |

5. **高 risk の class**: 次の class を変える。設計 review の対象。
   - store（`task-state-in-sqlite`・`no-data-loss`）: `crates/task-core/src/store/` の writer（`recover_work_unit`、`repair_apply` と
     `review_repair_apply`・`delivery_repair_apply`、`work_units_apply`、`work_unit_transition`・`work_unit_transition_with_events`、`decision_resolve_apply_tx`、
     `execution_plan_adopt_tree_tx`・`execution_plan_replan_tx`・`tree_adopt_apply_tx`、クラスタ job の終了の書き込み）が口を受け取り、
     transaction の中で読む。列・表・migration・event の種類は足さない。書くのは既存の `WorkUnitTransitioned`（理由 `decision`）と行だけ。
     担当 unit: fix-port（口と `recover_work_unit`）、fix-repair（`repair_apply`）、fix-decide（`work_units_judge_node_tx`・
     `tree_adopt_apply_tx` の読み直し）、fix-adopt（`execution_plan_adopt_tree_tx`・`execution_plan_replan_tx`・`tree_adopt_apply_tx` の口）、
     fix-release（`decision_resolve_apply_tx_at` の口）、unify-ops（`work_units_apply_judged_tx` を store の中に閉じる）、unify-store
     （`execution_plan_replan_tx` の読み直し）、unify-read（`judge_materials_tx`）。
   - credential（`credential-stays-in-broker`）: `credential_resume::requeue_work_unit` を口つきの書き込みに替える。変えるのは unit の
     状態の書き込みだけで、秘密の値・`credential_wait_claim_resume` の claim・失敗の時の claim の返却（`credential_wait_release_claim`）は変えない。担当 unit: fix-credential（口つきの書き込み）・unify-dispatch
     （transaction の中で読んだ行から書く）。repro-delivery は試験の build だけの hook（`BEFORE_REQUEUE_WRITE`）を足した。
   - worker-finish（`completion-not-self-reported`・`lease-single-holder`・`budget-unknown-cost-stops`）: `dispatcher/worker_finish.rs` の run の
     終わりの止めの判定を transaction の中に移す（fix-settle。9.）。決定を出す側の止めの書き込みを `hold::write_raised` に替える（fix-decide。
     表の 15）。試験の build だけの hook `AFTER_RUN_END_HOLD_READ`（repro-settle）を足す（repro-race の
     `AFTER_WORKER_DECISIONS_READ` は `tree_units.rs` に置いた）。
     done の判定（checks・reviewer）・費用の精算・lease の外し方・self の止めは変えない。
   - run_settlement（lease・budget の class。`lease-single-holder`・`budget-unknown-cost-stops`）: `run_settlement/work_unit.rs` に止める形を
     写しに組む `held_form` と、2 つの形の WU の行と遷移を組む `run_end_forms` を足す（fix-settle）。`hold_for_other_decisions` は
     `reset_only` の run でも止めに依る副作用の欄（統合の repair の打ち切り・WU の失敗・自動 replan）を消す（trigger と outcome の文は
     今のまま保つ）。`settle`・`settle_work_unit` の行き先と trigger、費用の精算（`settle_quota`・token の上限）、lease の外し方は変えない。
   - lease は変えない。`recover_work_unit` の CAS（`status = 'running'`・`plan_id`・`kind`・`last_run_id`・`lease_run_id`・`updated_at`・
     終わっていない task）はそのまま保ち、口は CAS が 1 行を変えた後、commit の前に呼ぶ。止めの遷移は回収の遷移（`running` →
     `ready`・`needs_continuation`）の後に積み、解放はその `from` に戻る（付記 2026-12-09 5.）。止めは lease を取らない。`leases.rs`・
     `ownerless_runs.rs`・`orphan.rs`・`acquire_work_unit_lease` は変えない。
   - events・event-apply: event の種類と `task_ops::replay` は変えない（止めは既存の遷移で、replay は今の規則で `blocked(decision)` に写す）。
     fix-port は `crates/task-core/src/store/events.rs`（events の class）の読みを transaction でも使える `events_tx` に寄せた（読みだけ。
     書き込み・event の種類は変えていない）。`crates/task-core/src/transition.rs`・`crates/task-ops/src/replay.rs` は変えていない。
6. **`waited_units` を畳む**（付記 2026-12-09 5. の条件 (a)・(b)）:
   - (a) クラスタ job の終了（fold）: `blocked(cluster_jobs)` → `needs_continuation`（理由 `cluster_jobs_finished`・`cluster_jobs_timed_out`）の
     通常の遷移を書き、待ちがあれば続けて `needs_continuation` → `blocked(decision)`（理由 `decision`）を同じ transaction に積む（付記
     2026-12-09 4. の回答の再開と同じ形）。止めの遷移の `from` は `needs_continuation` なので、解放は `from` の規則だけで
     `needs_continuation` に戻る。v1 の上限（timed_out で `blocked(question)` に戻す形）は理由を保ち（付記 2026-12-09 1.）、決定で上書き
     しない。人が質問に答えた時点で `hold::after_answer` が止める。
   - (b) 本番の DB に旧い形の行（unit が `blocked(decision)` で、最後の `blocked` への `WorkUnitTransitioned` の `from` が `blocked`、
     最後の run〈`runs` 索引〉が `Waiting`）が残っていないこと。worker は本番の DB を読まないので、運用者が昇格の前に読み取り専用の SQL で
     数える。期待は 0 行。行があれば、その release を昇格しない。今の release のまま行の決定に答えるか取り下げ（旧い規則で
     `needs_continuation` に戻る）、もう一度 0 行を確かめてから昇格する。畳んだ後に旧い形の行を解放すると、戻り先が
     `needs_continuation` でなく `ready`・`pending` になり、job の続きでなく最初からの run になる。SQL の本文は closeout が進捗の
     「本番への移行」に書く。
   - (a) の後に `decision::waited_units` と、`release_rows` の「`from` が `blocked` か無く、`waited` にある unit」の分岐と引数を消す（fold）。
7. **撤去するもの**:
   - dispatch の前の止め直し: `hold::rehold_ready`、`hold::ready_holds`、`dispatcher/work_units.rs` の `rehold_ready` の呼び出し（並列 WU の
     2 本目以降）、`hold::promotions` の `ready_holds` の部分（remove-rehold は `ready_holds` を消すと `dependency_promotions` の別名になる
     `promotions` を関数ごと消し、dispatch gate は `hold::dependency_promotions` を呼ぶ）、`hold.rs` の module doc と各 doc の止め直しの
     説明（remove-rehold。1〜16 を直した後）。
   - 書き込みの判定に transaction の外の読みを使う呼び出し（3. の表の 1〜16）。口に替えた後に書き込みの判定から呼ばれなくなった関数は
     消す。子 task の作成の候補選び（表の 17 の `is_held`）と読み取りだけの用途（`waiting_decisions`・`waiting_keys`: 前置きの答え待ちの節と
     出し直しの受け取り）は残す。
   - `decision::waited_units` と `release_rows` の `waited` の分岐（6.）。`job_end_target` が `blocked(cluster_jobs)` から直接
     `blocked(decision)` を返す形（6. (a)）。
   - 付記（2026-12-09）の 10.（止め直しを残す）と 5. の「`waited_units` を畳めるか」の項は、この付記の 1.〜7. で置き換えた。
     付記（2026-12-09）の「守る不変条件と試験」の「（10. の 3 つの writer は次の dispatch の前に止まる）」も置き換え、全ての writer が書く
     時点で止める。付記（2026-12-09）の本文は記録として残し、書き換えない。ADR 2026-11-21-cluster-job-wait-worker-decisions の D2・D3 にも
     置き換えの注記を足した。
8. **足さないもの**: 新しい task・WU の状態、`blocked_reason`、DB の列・表・index・migration、event の種類、設定の欄、新旧の切替、
   fallback（口を省ける writer、「念のため」の止め直し）、新しい lock・thread は足さない。dispatch の直前の照合も足さない（`ready` のまま
   dispatch だけを見送る表現は付記 2026-12-08 8. と同じく足さない）。足す port は store の writer の口の引数（crate の中の API）だけ。
   ADR 2026-12-09-worker-decision-reask の D3・D4 は変えない。
9. **run の終わり（表の 14。fix-settle）の判定と副作用の順**: 止めの判定は run の終わりの書き込みの IMMEDIATE transaction の中の 1 回だけ
   （`task_ops::decision::hold::write_run_end`。`work_units_judge_node_tx` で節点の決定と events を読み、`held_by_decisions`〈`is_held` と同じ
   規則〉で判定する）。transaction の外で読んだ `is_held`・`held_rows` は判定にも副作用の条件にも使わない。worker 完了の経路は、止めない形と
   止める形（`run_settlement::held_form`。`hold_for_other_decisions` を写しに当て、行き先・trigger・outcome・`plan_complete`・`newly_blocked`・
   `newly_ready` を変え、`failure`・`integration_repair_exhaust`・`auto_replan` を捨てる）を書き込みの前に副作用なしで組み（`run_end_forms`）、
   transaction の中の判定がどちらを書くかを選ぶ。
   - (a) 止めに依る副作用は書き込みの後に回し、transaction が返した判定（止めたか。止めたら行き先は止める形、`plan_complete` は偽）だけで
     走らせるかを決める: 統合の repair の打ち切り（`integration_repair_exhaustion`。task の worktree の git の巻き戻しと
     `IntegrationRepairExhausted`）、`replan_exhausted_ask`、自動 replan（`AutoReplanRequested`）、D15 の要約、write set の記録の
     `completed`。replan の上限（`replan_limits`）は読むだけなので書き込みの前に読む。依存の伝播（`newly_blocked`・`newly_ready`）は、止めな
     かったときだけ書き込みの後の 1 つの transaction（`hold::write_run_end_dependents`）で、その transaction の中で読んだ行のうち `pending` の
     ものから組んで書き、昇格は `judge_promotion` で判定する（外で組んだ行で、既に止まった unit を書き戻さない）。run の終わりの書き込みと
     同じ transaction にしないのは、WU の遷移と依存の伝播の間で止まった状態からの再起動（`halt_after_wu_transition` の試験。dispatch gate
     の昇格が拾う）を今のまま保つため。止めたらどれも起こさない。
   - (b) WU の作業ツリーの commit（`commit_work_unit`）は `head_commit` のために書き込みの前に作るが、`head_commit` と `WorkUnitCommitted` は
     止めない形にだけ入れ、run の終わりの transaction で判定が done のときだけ書く（今までは `WorkerFinished` と同じ後の transaction で
     書いた）。止めたら書き込みの後に、作った commit を `integration::uncommit`（`git reset --mixed` で WU の branch を commit の前の HEAD に
     戻す。作業ツリーの中身は変えず、変更は未 commit で残る。今の止めの結果と同じ）で取り消す。HEAD が作った commit でない・戻せないときは
     error を log に残し、DB の行は判定のまま変えない。
   - 書き込みが失敗したとき（log に残す）は、今と同じく止めない形として後を続ける。
   - 試験: `needed_before_hold_race_run_end_continuation`・`_run_end_promotion`・`_run_end_done`・`_run_end_repair_untrusted` と
     `needed_before_hold_run_end_done_held`（unit repro-settle）。試験の build だけの hook（`AFTER_RUN_END_HOLD_READ`）は、外の読みと組み立て
     （WU の commit を含む）の後、`write_run_end` の transaction の直前に走る。

10. **子の done の写し（表の 13。fix-child）の判定と副作用の順**: 子の done の時点の止めの判定は、写しの書き込みの IMMEDIATE
    transaction の中の 1 回だけ（`task_ops::decision::hold::write_child_mirror`。`work_units_judge_node_tx` で節点の unit・決定の行・
    events を読み、`held_by_decisions`〈`is_held` と同じ規則〉で判定する）。照合（`reconcile_tree_units`）が transaction の外で読んだ unit
    と子は、写すかどうかの候補選びにだけ使い、判定にも書く行の元にもしない。写しの行は transaction の中で読んだ行（`running` で同じ
    `child_task_id` を持つもの）から組み、無ければ（読みの後に replan・中止などの別の writer が unit を書き換えた）何も書かない。
    子の failed・cancelled の写しも同じ書き込みを通る（判定は done のときだけ）。待ちがあれば done を写さず、読んだ行を `hold::hold_row`
    で `running` から `blocked(decision)` にする（`child_task_id` は保ち、`head_commit`・`base_commit`・`WorkUnitCommitted` を書かない。
    付記 2026-12-09 6. の規則のまま）。規則は `hold` に置き、task-dispatch に写さない。
    - 副作用（子の worktree に残った変更の commit。`commit_child_branch`）は `head_commit` のために書き込みの前に作り（今までは外の
      判定が止めないときだけ作った）、`head_commit`・`base_commit`・`WorkUnitCommitted` は写しの行にだけ入れる（`task_ops::tree::mirror_row`
      が子の branch・HEAD・基点を受けて組む）。commit の前に子の git の worktree の HEAD を控え（`integration::worktree_heads`）、
      transaction が止めた、または何も書かなかったと返したら、控えた HEAD の 1 つ先に進んだ worktree だけを `integration::uncommit` で
      戻す（`integration::uncommit_since`。9. (b) と同じく作業ツリーの中身は変えない。1 つ先でない worktree は戻さない。戻せなければ
      error を log に残し、DB の行は判定のまま）。`commit_child_branch` は作った commit を返さない（review の前の commit も同じ関数を
      使う）ので、作ったかどうかは HEAD の差で見る。答えで `running` に戻った後の照合は、同じ変更をもう一度 commit して写す。子の
      branch の取り込み（統合）は写しの後の段の統合が行うので、写しの前には走らない。
    - 子 task の作成（表の 17）の `is_held` は候補選びに残す。
    - 試験: `needed_before_hold_race_child_done`（unit repro-settle）。試験の build だけの hook（`AFTER_CHILD_DONE_HOLD_READ`）は、外の
      読みと子の branch の commit の後、`write_child_mirror` の transaction の直前に走る（試験の build だけ glob の
      `write_child_mirror` を hook つきの同名の関数で隠す）。

11. **replan の競合（表の 16。unify-store）**: 人の決定（2026-12-11 01:51Z）で、replan の競合は付け替えて通し、unit の状態の CAS は
    足さない。
    - 状態の競合: `execution_plan_replan_tx` は書き換える行の状態を CAS しない（読みの後に別の writer が unit の状態を変えても `InUse` に
      しない）。口 `tree_plan::PlanHolds::judge` の `rebase_replan_transition`（fix-adopt）が、replan の遷移の `from` を transaction の中で
      読んだ events の最後の遷移の行き先（書く時点の状態）に付け替え（行き先と同じなら落とし、遷移が無く状態が違えば版の event の前に
      足す）、止めはその後に判定する。旧版の計画の CAS（`execution_plans.status = 'active'`）は並行の replan の検出として残す。
    - CAS を選ばない理由: replan は人・CoS・planner が計画を決め直す操作で、書き換える行の状態は replan が新しい版で決め直す（`ready`・
      `pending`・`superseded`・子を持ち越す `running`）。並行の状態の変更（credential の再開・dispatch・run の終わり・止め・解放）はどの
      task でも起き、CAS で `InUse` にすると人・CoS の replan が利用者から見えない競合で落ち、やり直しても同じ競合に当たりうる。付け替えは
      遷移の列（解放が戻り先を決める止めの遷移の `from`）を書いた時点の状態に保ち、replay と一致する（`needed_before_hold_race_adoption_hold`）。
    - 読み直した行に当てる欄（1. の原則を replan に当てる）: `execution_plan_replan_tx` は書き換える既存の行（`task_core::execution_plan::ReplanUpdate`）を、
      同じ transaction で id で読み直した行に、外で組んだ行の計画の欄（`plan_id`・`seq`・`kind`・`depends_on`・`phase`・`spec`・
      `needs_decisions`）・状態（`status`・`blocked_reason`・`updated_at`）と明示の操作（`task_core::execution_plan::ReplanOps`: 窓の作り直し〈`runs`・
      `continuations`・`retries` を 0、`last_run_id` を消す〉、依存の変わった葉の作り直し〈`branch`・`base_commit`・`head_commit` を消し
      `rebase_pending` を立てる〉、子の結び付きの解除〈`child_task_id`・`head_commit`・`base_commit` を消す〉）だけを当てて組む。明示の操作は
      `execution::plan_replan` が決めて渡し、外の行の `None` から推さない。他の欄（`child_task_id`・`head_commit`・`base_commit`・`branch`・
      `lease_run_id`・`lease_expires_at`・`integrated_commit`・`rebase_pending`）は読み直した値を書く。読み直す行が無ければ書かずに失敗する（`QueryReturnedNoRows`）。
      `task_ops::execution::replan`・`plan_replan` の引数は変えない（`ReplanWrite::updated_work_units` の型が `ReplanUpdate` になり、
      task-api の CoS の監査の経路〈`put_plan_audited`〉はそのまま `execution_plan_replan_tx` に渡す）。
    - 残る隙間: 直した。統合 WU の依存の持ち越しは付記（2026-12-12）を見よ（書き込みの transaction の中で読み直した行から持ち越す）。
    - 試験: `needed_before_hold_race_replan_stale`（`crates/task-ops/src/execution/replan_stale_tests.rs`）。`AFTER_REPLAN_READ` の hook の
      中で、別の writer が状態を変えずに kind task の unit の子を作り直し（`child_task_id`）、leaf の lease を延ばし、leaf の `head_commit` を
      記録する。replan の後もその値が残り、計画の欄は新しい版になり、replan が書く欄（状態・窓の作り直し）は replan の値になり、replay が
      一致する。`rebase_replan_transition` と `race_tests.rs` の試験の本文・期待値は変えていない。
12. **外で組んだ行を受ける公開の口の撤去と、公開の判定つきの書き込みの一覧**（fix-release・unify-ops・unify-store・unify-dispatch・
    unify-read。1. の原則を store の API の形にしたもの。記録は `agent-docs/progress/2026-12-10-needed-before-hold-writers/unify-read.md`）:
    - 消した公開の口: `SqliteStore::decision_resolve_apply`・`decision_resolve_apply_tx`（外で組んだ unit の行と event を受けて書く解放の
      入口。fix-release）、`task_core::store::work_units_apply_judged_tx` の公開（任意の行をそのまま口に通して書く核。unify-ops で
      `pub(in crate::store)` にし、`store/mod.rs` の `pub use` を消した）。store の外から任意の unit の行を判定つきで書く口は無い。
      unit unify-judged（credential の再開と tick の昇格）は unify-dispatch が済ませたので superseded。
    - 判定の材料（節点の決定の行・events・unit の行）の読みは `store::execution::judged::judge_materials_tx` の 1 つ（unify-read）。
      節点の unit を読む判定つきの書き込み `work_units_judge_node_tx` と解放 `decision_resolve_apply_tx_at` が同じ読みを使う。
      解放の signature と戻り先の規則（5.・付記 2026-12-09 5.）は変えていない。
    - 公開の判定つきの書き込み（store の外から呼べるもの）。「行の出所」は受けた行を書いてよい理由で、同じことを各 writer の doc に書いた:

      | 書き込み | 行の出所 | 呼び出し元 | 担当 unit |
      |---|---|---|---|
      | `work_units_judge_node_tx(tx, task_id, build, judge)` | 組み立て関数 `build` が transaction の中で読んだ節点の unit から組む | `hold::write_transitions`（dispatch gate の昇格・回答の再開。`dispatcher/work_units.rs`）、`finish_phase_integration` の昇格と `Dispatcher::add_integration_repair`（`phase_integration.rs`）、`credential_resume::requeue_work_unit`、`external_deps::settle_external`、`hold::write_raised`（決定を出す側。`worker_finish.rs`）、`hold::write_run_end`・`write_run_end_dependents`（run の終わり。`worker_finish.rs`）、`hold::write_child_mirror`（子の done の写し。`tree_units.rs`）、store の中の `tree_adopt_apply_tx` | credential の再開・統合の repair・昇格・tick: unify-dispatch。`settle_external`: unify-ops。決定を出す側: fix-decide。run の終わり: fix-settle。子の done の写し: fix-child。tree_adopt: fix-adopt |
      | `decision_resolve_apply_tx_at(tx, task_id, decision_id, expect, resolve, now)` | 口 `resolve` が transaction の中で読んだ材料から戻す行を組む（`Plan::resolve`） | `decision::apply_plan_tx`（回答・取り下げ・訂正の `finish_answer`、task-api `decisions.rs` の CoS の解放） | fix-release（判定を transaction の中へ）・unify-read（材料の読みを 1 つに） |
      | `execution_plan_adopt_tree(_tx)` | 採用 = 新しい版の新しい行だけを足す（既存の行は書き換えない） | `execution::adopt_plan_with_children`・`prepare_human_plan_adoption`、task-api `execution.rs` | fix-adopt |
      | `tree_adopt_apply(_tx)` | 結ぶ unit は同じ transaction の CAS で確かめた行、他の行（昇格の候補）は読み直した行 | `tree_adopt::prepare_adopt`、task-api `execution.rs` | fix-adopt |
      | `execution_plan_replan(_tx)` | 新しい key の行は新しい行。書き換える既存の行は id で読み直した行に計画の欄・状態・明示の操作（`ReplanUpdate`）だけを当てる | `execution::plan_replan`、task-api `execution.rs`（`put_plan_audited`） | fix-adopt（口）・unify-store（読み直し） |
      | `recover_work_unit` | CAS の UPDATE の後に同じ transaction で読み直した行（`expected` は CAS の条件にだけ使う） | `phase_integration.rs` の回収（`close_aborted_run`・lease の回収・`restart_reconcile`・孤児の引き継ぎ・shutdown） | fix-port（口）・unify-ops（出所の確認） |
      | `review_repair_apply`・`delivery_repair_apply` | 新しく足す repair の行だけ | `review_verdict.rs` の `apply_review_repair`、`celeris::delivery`（`delivery::tick`） | fix-repair（口）・unify-ops |
      | クラスタ job の終了の書き込み | fold が決める（6. の形） | `cluster_job_wait.rs`（`apply_cluster_job_notice`） | fold |

    - 口の無い書き込み（`work_units_apply`・`work_unit_transition(_with_events)`）は残る。残る呼び出し元は 3. の表の 1〜16 の writer では
      なく、書く状態は `running`・`failed`・`cancelled`・`blocked`（credential・question・infra・cluster_jobs）と、段の reopen・統合の回答の
      `pending`（決定の待ちの判定は無い。表の外で未検討）。クラスタ job の終了（fold）と止め直し `rehold_ready`（remove-rehold で消す）も
      この形。一覧は unify-read の進捗にある。

### 守る不変条件と試験

- 他の unit の open の決定（または `needs_decisions` の未回答）に指された unit は、3. の表の 1〜16 のどの writer の commit の直後にも
  `ready`・`pending`・`needs_continuation`・`done` として記録されず、同じ transaction で `blocked(decision)` になる（writer ごとの
  `needed_before_hold_` の試験）。
- 解放の後に古い判定で unit を止めない（起こしの取りこぼしが無い）。writer は外で読んだ古い行で他の writer の書き込みを上書きしない。
- `recover_work_unit` の CAS と lease、走行中の run を取り消さないこと（R2a 付記 9.）、done の判定と費用の精算は変えない。
- 回答・取り下げの解放、self の止め、関係の無い unit の dispatch、既存の `needed_before_hold_` の試験の挙動は変わらない。クラスタ job の
  終了は答えの後に `needs_continuation` に戻る（既存の `cluster_wait_decisions_` の試験と新しい試験）。replay（`task_ops::replay`）は DB の
  行と一致する。
- `grep -rn -e rehold_ready -e ready_holds crates` が 0 件。

## 付記（2026-12-12）: replan が統合 WU の daemon の依存を書き込みの transaction の中で持ち越す

付記（2026-12-10）11. の「残る隙間」を直す。

1. 実害。`plan_replan` が統合 WU の依存を組むのは transaction の外の読み（`current`）からで、`execution_plan_replan_tx` はその値を計画の欄として
   書く。読みと書きの間に `Dispatcher::add_integration_repair` が統合 WU の `depends_on` に repair の key を足すと、replan がそれを消す。
   実害は「統合が repair の前に始まる」ことではない（`settle_phase` は `depends_on` を見ず、段の非統合の行が全部 done になるまで統合を始めない）。
   実害は 2 つ。(a) repair と統合が done になった後、`task_core::stale_stage_integrations` が repair の key を統合 WU の依存に無い unit と見て
   段を開き直す（統合をやり直す）。(b) replay は `RepairScheduled` の後の依存を持つので、統合 WU の `depends_on` と `spec_json` が DB と食い違う。
2. 直した形。持ち越しの判定は task-ops の 1 関数 `tree_plan::carried_integration_deps`（新しい版の依存・前の行の依存・前の版の計画の key・
   この版で superseded にした repair の key〈ADR-0134 D1〉から、書く依存を返す）に置く。replan の外の組み立て（`plan_replan`）、
   書き込みの transaction の中の口、replay の `apply_replan_step` がこの 1 関数を呼ぶ。
3. 口。`tree_plan::IntegrationCarry`（`PlanHolds` と同じ形の型）を `ReplanWrite.carry` に持たせ、`execution_plan_replan_tx` の引数
   `Carry`（`Fn(&WorkUnitRow, WorkUnitRow) -> WorkUnitRow`）に渡す。store は transaction の中で id で読み直した行と `ReplanUpdate::onto` の結果を
   口に通すだけで、計画の key を知らない（key の集合は口が持つ）。CoS の `put_plan_audited` も同じ口を渡す。共通の `Judge` の型は変えない。
4. CAS を足さない理由。人の決定（2026-12-11 01:51Z、付記 11.）のとおり unit の状態の CAS は足さない。依存は状態ではなく、読み直した行の和集合で
   決まるので、読みと書きの間の追加は CAS の失敗と再試行なしに残せる。
5. 新しい口を `ReplanOps` の明示の操作と比べた理由。`ReplanOps` は replan が外で決めた操作（窓・rebase・子の解除）の真偽で、外の行から決まる。
   持ち越す依存の集合は transaction の中の行にしか無く、計画の key の判定を要るため、操作の真偽では表せない。replan 専用の口に分けた。
6. replay。replay の `apply_replan_step` も同じ関数を呼ぶ（`reopened_integration` と同じ前例）。`plan_replan` の `plan_keys` と replay の
   `prev_keys` は同じ集合（前の版の `internal_view` の key）なので、引数の集合は変えない。replay の結果は変わらない。
7. 残る既知の差。replay は repair の行そのものの presence を作らない（R7-12）。この差は残す。（2026-12-12: ADR-0074 の付記「replay が daemon の
   足した repair の行を作る」で解いた。欄を足す前に作られた行だけに残る。）
8. 試験。`needed_before_hold_race_replan_integration_repair`（`AFTER_REPLAN_READ` の中で `integration_repair_build` を足す。直す前は統合 WU の
   `depends_on` が `["x"]` に戻って落ち、直した後は `x,repair-s1-1` が残り、`stale_stage_integrations` が空、replay の差が repair の presence だけになる）。
   既存の `needed_before_hold_race_replan_stale`・`needed_before_hold_race_adoption_hold` は変えない。

付記 11. の「残る隙間」の項は、この付記（2026-12-12）で直した。
