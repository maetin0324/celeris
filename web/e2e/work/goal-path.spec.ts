import { expect, type Page, test } from "@playwright/test";
import { startFixtureGateway } from "../support/fixture-gateway";

// goal-loop ui-path の 9 項目（agent-docs/progress/2026-12-07-goal-loop-ui-path.md の表『9 項目の辿り方』）を、1 つの案件 P1 で
// 画面の操作（link・button）だけで順に辿る。各段は /projects/P1 から始め、表の『画面と操作の手順』の通りに押して進む。
// 偽 daemon は startFixtureGateway の rich profile（P1 の概要は手書きの projectOverviewFixture、受信箱の P1 の項目 2 件、
// task T1 の詳細）を使い、controller・roadmap・roadmap/history・authority・T1 の成果物は parity/project-controller.spec.ts の
// 書き方でこの file の中に置く（phase blocked、問いの再開の条件、承認済みの版と提案の版、根拠の root T1 と
// goal-grader/o1/verdict.json、今日の使用量）。画面は API の応答を出すだけで判定しない（ADR 2026-11-04-project-controller D8）ので、
// 試験は応答の値が人の読める場所に出ることと、人の操作が正しい POST を送ることだけを見る。
// 人の操作（到達の記録・提案の承認）の POST は page.route で受けて path と本文を記録し、偽 daemon には届けない。
// 外部ネットワークに出ない: 127.0.0.1 以外への要求を数え、最後に 0 件であることを確かめる（概要の文献の外部 link は押さない）。

const now = "2026-12-07T09:00:00Z";
const request = [
  "BenchFS の小さい I/O の律速の原因を、成果物を読む独立 grader が認める形で示す。",
  "",
  "```celeris-outcomes",
  "[]",
  "```",
].join("\n");
const detail = {
  project: {
    id: "P1",
    title: "goal-loop: 小さい I/O の律速",
    request,
    status: "active",
    created_at: now,
    updated_at: now,
    workspace: { kind: "local", path: "/work/goal-loop" },
  },
  milestones: [],
  root_totals: { root_tasks: 1, by_status: { done: 1 }, totals: {} },
  tasks: [
    {
      id: "T1",
      title: "goal-loop: 識別実験と grader",
      status: "done",
      depends_on: [],
      conversation: false,
      is_root_task: true,
    },
  ],
  brief: {
    project_id: "P1",
    objective: "小さい I/O の律速の原因を、独立 grader が認める成果物で示す",
    state: "root T1 が完了し、grader の判定が出た。到達の記録を待つ。",
    open_issues: [],
    next_actions: ["Outcome o1 の到達を記録する", "worker thread の比較を 1 回だけ測る"],
    waiting_on: [{ kind: "human", note: "Outcome o1 の到達の記録", target: null }],
    evidence_refs: ["task:T1"],
    updated_at: now,
    updated_by: "cos:TH1",
  },
};
const resumeNote = "人が問いに答える（許可・却下）か controller の mode を置き直すまで判断しません。";
const escalation = "escalate reach_record:o1:0123456789abcdef: Outcome o1 の到達の記録が無い";
const controller = {
  state: {
    project_id: "P1",
    mode: "enabled",
    phase: "blocked",
    revision: 7,
    event_cursor: 0,
    next_wake_at: null,
    retry_count: 0,
    human_epoch: 2,
    progress_epoch: 3,
    updated_at: now,
    updated_by: "controller",
  },
  pending_wakes: [],
  last_decision: null,
  budget_today: {
    day: "2026-12-07",
    cos_inputs: 1,
    roots: 1,
    tokens: 42000,
    usd: 3.25,
    usd_unknown_runs: 0,
    price_table_version: "2026-09-approx-1",
    chat_starts: 1,
  },
  summary: {
    outcomes: [
      {
        id: "o1",
        title: "律速の原因を grader が認める",
        source: "roadmap",
        recorded: false,
        evidence_root_ids: ["T1"],
        reached: false,
      },
    ],
    outcomes_invalid: false,
    waiting: {
      phase: "blocked",
      kind: "escalation",
      rule_id: "pc/reach-record",
      details: [escalation],
      decision_id: "CD3",
      decided_at: now,
      resume_note: resumeNote,
    },
    authority: { launch_root_allowed: false, launch_root_reason: "no_grant", grants: [] },
    next_wake: { at: null, backoff_until: null, pending_kinds: [] },
    budget_limits: {
      max_cos_inputs_per_day: 10,
      max_roots_per_day: 5,
      max_no_progress_decisions: 5,
      max_same_failure_repeats: 3,
      max_invalid_decisions: 3,
      max_usd_per_day: 20,
      ttl_secs: 259200,
    },
    trace: null,
  },
};
const decision = {
  id: "CD3",
  project_id: "P1",
  based_on_revision: 6,
  human_epoch: 2,
  snapshot_sha256: "s",
  request_sha256: "r",
  generation_id: null,
  mode: "enabled",
  proposal_json: JSON.stringify({ explanation: { rule_id: "pc/reach-record" } }),
  validation: "pc/reach-record",
  effect_json: "{}",
  effect_state: "applied",
  effect_ref: null,
  progress_epoch: 3,
  created_at: now,
  applied_at: now,
};
type OutcomeSpec = { id: string; title: string; acceptance: string[]; priority: number; depends_on: string[] };
const outcomeO1: OutcomeSpec = {
  id: "o1",
  title: "律速の原因を grader が認める",
  acceptance: ["goal-grader の verdict.json が reached", "反証の記録が 1 件以上ある"],
  priority: 1,
  depends_on: [],
};
const outcomeO2: OutcomeSpec = {
  id: "o2",
  title: "worker thread との比較を 1 回測る",
  acceptance: ["比較の表が成果物にある", "測定の条件が io_uring と同じ"],
  priority: 2,
  depends_on: ["o1"],
};
const version = (n: number, status: string, outcomes: OutcomeSpec[], reason: string, by: string) => ({
  project_id: "P1",
  version: n,
  status,
  base_version: n === 1 ? null : n - 1,
  request_sha256: "e".repeat(64),
  change_reason: reason,
  outcomes: outcomes.map((o) => ({ ...o, dropped: false })),
  proposed_by: by,
  proposed_at: now,
  decided_by: status === "approved" ? "human:web" : null,
  decided_at: status === "approved" ? now : null,
  decision_note: null,
  superseded_at: null,
});
const roadmap = {
  project_id: "P1",
  version: 1,
  status: "approved",
  request_sha256: "e".repeat(64),
  change_reason: "依頼文の目標を Outcome にする",
  proposed_by: "cos:TH1",
  decided_by: "human:web",
  decided_at: now,
  outcomes: [{ ...outcomeO1, evidence: [], status: "in_progress", root_task_ids: ["T1"] }],
};
const history = {
  versions: [
    version(1, "approved", [outcomeO1], "依頼文の目標を Outcome にする", "cos:TH1"),
    version(2, "proposed", [outcomeO1, outcomeO2], "反証を受けて比較の Outcome を足す", "cos:TH1"),
  ],
  outcome_events: [],
};
const verdictName = "goal-grader/o1/verdict.json";
const artifactNames = ["report-0.md", verdictName] as const;
const artifactBodies: Record<(typeof artifactNames)[number], string> = {
  "report-0.md": "# 戦略 io v2\n\n候補 c1（io_uring を 1 core で使う）を選んだ根拠と反証の条件。\n",
  [verdictName]: `${JSON.stringify({ outcome: "o1", verdict: "reached", read: ["reports/io-sweep.csv"] }, null, 2)}\n`,
};
const fixtures = {
  "/api/v1/projects/P1": detail,
  "/api/v1/projects/P1/controller": controller,
  "/api/v1/projects/P1/controller/decisions": { items: [decision] },
  "/api/v1/projects/P1/roadmap": roadmap,
  "/api/v1/projects/P1/roadmap/history": history,
  "/api/v1/projects/P1/authority": { grants: [], proposals: [], audit: [] },
  "/api/v1/tasks/T1/artifacts": {
    task_id: "T1",
    items: artifactNames.map((name, idx) => ({
      idx,
      run_id: "R1",
      ts: now,
      exists: true,
      forbidden: false,
      size: Buffer.byteLength(artifactBodies[name]),
      artifact: { kind: "file", name, path: name, sha256: `${idx}`.repeat(64) },
    })),
  },
};
const files = Object.fromEntries(
  artifactNames.map((name, idx) => [
    `/api/v1/tasks/T1/artifacts/${idx}`,
    {
      body: artifactBodies[name],
      type: name.endsWith(".md") ? "text/markdown; charset=utf-8" : "application/json",
      disposition: `inline; filename="x"; filename*=UTF-8''${encodeURIComponent(name)}`,
    },
  ]),
);

type Sent = { method: string; path: string; body: unknown };

let gateway: Awaited<ReturnType<typeof startFixtureGateway>>;

test.beforeEach(async () => {
  gateway = await startFixtureGateway({ fixtures, files });
});

test.afterEach(async () => {
  await gateway.close();
});

async function openProject(page: Page) {
  await page.goto(`${gateway.base}/projects/P1`);
  await expect(page.getByTestId("project-controller")).toBeVisible();
  await expect(page.getByTestId("project-overview-panel")).toBeVisible();
}

test("goal-path: 1 つの案件で目標から成果物まで 9 項目を画面の操作で順に辿る", async ({ page }) => {
  const sent: Sent[] = [];
  const external: string[] = [];
  page.on("request", (req) => {
    const host = new URL(req.url()).hostname;
    if (!["127.0.0.1", "localhost", "::1", "[::1]"].includes(host) && !req.url().startsWith("data:"))
      external.push(req.url());
  });
  await page.route("**/api/**", async (route) => {
    const req = route.request();
    if (req.method() === "GET") return route.fallback();
    sent.push({ method: req.method(), path: new URL(req.url()).pathname, body: req.postDataJSON() });
    await route.fulfill({ status: 200, contentType: "application/json", body: "{}" });
  });
  await page.setViewportSize({ width: 1280, height: 900 });
  const overview = page.getByTestId("project-overview-panel");
  const item = (key: string) => overview.locator(`li[data-item='${key}']`);
  const roadmapPanel = page.getByTestId("project-roadmap");

  await test.step("(1) 目標と達成条件", async () => {
    await openProject(page);
    const policy = page.getByTestId("controller-policy");
    await expect(policy).toContainText("小さい I/O の律速の原因を、独立 grader が認める成果物で示す");
    await policy.getByText("人の依頼文（正本）").click();
    await expect(policy).toContainText(
      "BenchFS の小さい I/O の律速の原因を、成果物を読む独立 grader が認める形で示す。",
    );
    await expect(item("original_goal").locator("h3")).toContainText("O1 原目的");
    // 承認済みの版の Outcome（達成したい状態・acceptance・状態・担った root）。
    const approved = roadmapPanel.locator("tr[data-outcome='o1']");
    await expect(approved).toContainText("律速の原因を grader が認める");
    await expect(approved).toContainText("goal-grader の verdict.json が reached");
    await expect(approved).toContainText("T1");
    // 未承認の提案の Outcome の達成条件（G1）。承認の前に読める。
    const proposal = roadmapPanel.locator("[data-proposal='2']");
    await expect(proposal).toContainText("反証を受けて比較の Outcome を足す");
    await expect(proposal).toContainText("追加 o2");
    const proposed = proposal.locator("[data-proposal-outcome='o2']");
    await expect(proposed).toContainText("o2: worker thread との比較を 1 回測る");
    await expect(proposed).toContainText("比較の表が成果物にある");
    await expect(proposed).toContainText("測定の条件が io_uring と同じ");
  });

  await test.step("(2) 現在の戦略と根拠", async () => {
    await openProject(page);
    const strategy = item("approved_strategy");
    await expect(strategy.locator("h3")).toContainText("承認戦略");
    await expect(item("candidates")).toContainText("io_uring を 1 core で使う");
    // 承認戦略の成果物 link で根拠の文書を viewer で読む。
    await strategy.locator("[data-entry='T1/io'] [data-link='artifact']").click();
    await expect(page).toHaveURL(/\/tasks\/T1\?tab=artifacts$/);
    const row = page.getByTestId("task-artifacts").locator("[data-artifact='0']");
    await expect(row).toContainText("report-0.md");
    await row.getByRole("button", { name: "本文をここで見る" }).click();
    await expect(row.getByRole("heading", { name: "戦略 io v2" })).toBeVisible();
    await expect(row).toContainText("候補 c1（io_uring を 1 core で使う）を選んだ根拠と反証の条件。");
  });

  await test.step("(3) 実測の進捗", async () => {
    await openProject(page);
    const outcome = page.getByTestId("controller-outcomes").locator("li[data-outcome='o1']");
    await expect(outcome).toHaveAttribute("data-reached", "false");
    await expect(outcome).toContainText("未達");
    await expect(outcome).toContainText("根拠の root: T1 / 到達の記録なし");
    await expect(item("verification")).toContainText("h1");
    await expect(roadmapPanel.locator("tr[data-outcome='o1']")).toHaveAttribute("data-status", "in_progress");
    // 根拠の root の goal-grader の判定へ Outcome の行から移る（G2）。
    const verdict = outcome.getByTestId("controller-outcome-verdict");
    await expect(verdict).toHaveText(`判定の成果物 ${verdictName}（root T1）`);
    await verdict.click();
    await expect(page).toHaveURL(/\/tasks\/T1\?tab=artifacts$/);
    await expect(page.getByTestId("task-artifacts").locator("[data-artifact='1']")).toContainText(verdictName);
  });

  await test.step("(4) 反証された仮説", async () => {
    await openProject(page);
    const hypothesis = item("hypotheses").locator("[data-entry='T1/io/v2/h2']");
    await expect(hypothesis).toContainText("page cache が効いている");
    await expect(item("hypotheses").locator("h3 [data-mark]")).toHaveText("矛盾・反証");
    await expect(
      overview.getByRole("region", { name: "強い警告" }).locator("li[data-warning='contradicted']"),
    ).toBeVisible();
    const refutation = item("refutations");
    await expect(refutation).toContainText("drop_caches の後も同じ値");
    // 反証の根拠の Knowledge の参照から知識の検索へ移る。
    await refutation.locator("span[data-link='literature']").getByRole("link", { name: "知識を検索" }).click();
    await expect(page).toHaveURL(/\/knowledge$/);
  });

  await test.step("(5) 次の行動・実験", async () => {
    await openProject(page);
    await expect(page.getByTestId("controller-next")).toContainText("Outcome o1 の到達を記録する");
    await expect(page.getByTestId("controller-next-wake")).toContainText("予定なし（きっかけの event を待つ）");
    await expect(item("next_verification")).toContainText("worker thread の比較を 1 回だけ測る");
    // 現在の実験の task へ移る。
    await item("experiments_and_tasks").locator("[data-entry='T1'] [data-link='task']").click();
    await expect(page).toHaveURL(/\/tasks\/T1$/);
    await expect(page.getByRole("heading", { name: "タスクの詳細 T1" })).toBeVisible();
  });

  await test.step("(6) blocked の理由と再開条件", async () => {
    await openProject(page);
    await expect(page.getByTestId("controller-phase")).toHaveAttribute("data-phase", "blocked");
    await expect(page.getByTestId("controller-blocked")).toContainText("自動運営は止まっています。");
    const reason = page.getByTestId("controller-wait-reason");
    await expect(reason).toHaveAttribute("data-wait-kind", "escalation");
    await expect(reason).toContainText("待機の理由: 人への問いの回答待ち（規則 pc/reach-record）");
    await expect(reason).toContainText(escalation);
    // 問いの再開の条件（G3）は API の summary.waiting.resume_note の文のまま出る。
    await expect(page.getByTestId("controller-wait-resume")).toHaveText(`再開の条件: ${resumeNote}`);
    await expect(page.getByTestId("controller-waiting")).toContainText("Outcome o1 の到達の記録");
    // reach_record の問いを解く人の到達の記録（G4）を Roadmap の Outcome の行から送る。
    const row = roadmapPanel.locator("tr[data-outcome='o1']");
    await row.getByText("到達を記録する").click();
    const form = row.getByTestId("roadmap-outcome-status");
    await form.getByLabel("T1").check();
    await form.getByLabel("理由").fill("grader の verdict.json を読んだ");
    await form.getByRole("button", { name: "記録を送る" }).click();
    await expect
      .poll(() => sent.at(-1))
      .toEqual({
        method: "POST",
        path: "/api/projects/P1/roadmap/outcomes/o1/status",
        body: { status: "reached", evidence_refs: ["task:T1"], reason: "grader の verdict.json を読んだ" },
      });
  });

  await test.step("(7) 承認の要求", async () => {
    await openProject(page);
    const before = sent.length;
    // Roadmap の提案の承認（人の決定）。
    await roadmapPanel.locator("[data-proposal='2']").getByRole("button", { name: "承認して版を進める" }).click();
    await expect
      .poll(() => sent.slice(before))
      .toEqual([
        {
          method: "POST",
          path: "/api/projects/P1/roadmap/proposals/2/decide",
          body: { decision: "approve", note: "" },
        },
      ]);
    // 受信箱の判断待ちは案件で絞った受信箱へ移り、数がそろう（G5）。
    const inbox = page.getByTestId("controller-inbox-link");
    await expect(inbox).toHaveText("受信箱の判断待ち 2 件");
    await inbox.click();
    await expect(page).toHaveURL(/\/inbox\?project=P1$/);
    await expect(page.getByRole("heading", { name: "判断待ち（2）" })).toBeVisible();
  });

  await test.step("(8) 費用と予算", async () => {
    await openProject(page);
    await expect(page.getByTestId("controller-budget-today")).toContainText(
      "今日（2026-12-07 UTC）の使用量 / 上限: 換算費用 3.25 / 20 USD 相当",
    );
    await expect(page.getByTestId("controller-budget-today")).toContainText("起票 1 件 / 5");
    const budget = item("budget_spent");
    await expect(budget).toContainText(
      "予算 5 USD・2 時間 / 消費 120000 token（確認済み）・1.2 USD（定価の換算、推定）",
    );
    // 予算を使った task へ移る。
    await budget.locator("[data-entry='T1/io/v2'] [data-link='task']").click();
    await expect(page).toHaveURL(/\/tasks\/T1$/);
    await expect(page.getByRole("heading", { name: "タスクの詳細 T1" })).toBeVisible();
  });

  await test.step("(9) 成果物へのリンク", async () => {
    await openProject(page);
    const artifacts = page.getByTestId("project-artifacts");
    await artifacts.getByText("goal-loop: 識別実験と grader の成果物").click();
    const row = artifacts.locator("[data-artifact='1']");
    await expect(row).toContainText(verdictName);
    await row.getByRole("button", { name: "本文をここで見る" }).click();
    const body = row.getByRole("region", { name: `${verdictName} の本文` });
    await expect(body).toContainText('"verdict": "reached"');
    await expect(body).toContainText('"outcome": "o1"');
  });

  // 人の操作の POST は到達の記録と提案の承認の 2 件だけ。
  expect(sent.map((row) => row.path)).toEqual([
    "/api/projects/P1/roadmap/outcomes/o1/status",
    "/api/projects/P1/roadmap/proposals/2/decide",
  ]);
  expect(external).toEqual([]);
});
