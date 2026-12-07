import { isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ActionResult, ActionTarget } from "../../components/actions/use-action-result";
import {
  ProjectRoadmapPanel,
  pendingProposals,
  proposalDiff,
  ROADMAP_DECIDE_ACTION_ID,
  ROADMAP_OUTCOME_STATUS_ACTION_ID,
  type Roadmap,
  type RoadmapHistory,
  type RoadmapVersion,
  roadmapDecideAction,
  roadmapOutcomeStatusAction,
} from "./project-roadmap-panel";

// 到達の記録の送信は panel の中の useActionResult（decide と同じ流れ）が行う。node 環境には DOM が無く React の
// hook を描画の外で動かせないので、その hook だけを偽物に替え、panel が渡す送信先（path・本文）と key・pending・
// 結果の表示を確かめる。hook そのもの（apiMutate・誤りの本文の取り出し）は差し替えない側の実装のまま。
const recorder = vi.hoisted(() => ({
  run: vi.fn<(targets: readonly ActionTarget[]) => Promise<unknown[]>>(),
  pending: false,
  results: {} as Record<string, ActionResult>,
  keys: [] as unknown[],
}));

vi.mock("../../components/actions/use-action-result", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../components/actions/use-action-result")>()),
  useActionResult: (key: unknown) => {
    recorder.keys.push(key);
    return { run: recorder.run, pending: recorder.pending, results: recorder.results };
  },
}));

beforeEach(() => {
  recorder.run.mockReset();
  recorder.run.mockResolvedValue([]);
  recorder.pending = false;
  recorder.results = {};
  recorder.keys = [];
});

type AnyElement = ReactElement<Record<string, unknown>>;

/** panel を関数として展開し、条件に合う DOM 要素を集める（node 環境で操作の handler を呼ぶため。hook は上の偽物）。 */
function findAll(node: ReactNode, match: (el: AnyElement) => boolean, out: AnyElement[] = []): AnyElement[] {
  if (Array.isArray(node)) {
    for (const child of node) findAll(child as ReactNode, match, out);
    return out;
  }
  if (!isValidElement(node)) return out;
  const el = node as AnyElement;
  if (typeof el.type === "function") return findAll((el.type as (p: unknown) => ReactNode)(el.props), match, out);
  if (match(el)) out.push(el);
  findAll(el.props.children as ReactNode, match, out);
  return out;
}

/** form の値（FormData の get・getAll だけを持つ偽物）。 */
function fields(values: Record<string, string | string[]>) {
  const list = (name: string) => {
    const v = values[name];
    return v === undefined ? [] : Array.isArray(v) ? v : [v];
  };
  return { get: (name: string) => list(name)[0] ?? null, getAll: list };
}

const roadmap: Roadmap = {
  project_id: "01P",
  version: 1,
  status: "approved",
  request_sha256: "h",
  change_reason: "最初の方針",
  proposed_by: "cos:t",
  decided_by: "human:web",
  decided_at: "2026-11-04T00:00:00Z",
  outcomes: [
    {
      id: "o1",
      title: "計測が再現する",
      acceptance: ["3 回の反復で同じ値"],
      evidence: ["task:R2"],
      priority: 1,
      depends_on: [],
      status: "reached",
      root_task_ids: ["R1", "R2"],
    },
    {
      id: "o2",
      title: "論文の表",
      acceptance: ["表 2 を出す"],
      evidence: [],
      priority: 2,
      depends_on: ["o1"],
      status: "open",
      root_task_ids: [],
    },
  ],
};

const proposal: RoadmapVersion = {
  project_id: "01P",
  version: 2,
  status: "proposed",
  base_version: 1,
  request_sha256: "h",
  change_reason: "o2 をやめて o3 にする",
  outcomes: [
    {
      id: "o1",
      title: "計測が再現する",
      acceptance: ["3 回の反復で同じ値"],
      priority: 1,
      depends_on: [],
      dropped: false,
    },
    { id: "o2", title: "論文の表", acceptance: ["表 2 を出す"], priority: 2, depends_on: ["o1"], dropped: true },
    { id: "o3", title: "図", acceptance: ["図 3"], priority: 2, depends_on: ["o1"], dropped: false },
  ],
  proposed_by: "cos:t",
  proposed_at: "2026-11-04T00:00:01Z",
  decided_by: null,
  decided_at: null,
  decision_note: null,
  superseded_at: null,
};

const history: RoadmapHistory = {
  versions: [{ ...proposal, version: 1, status: "approved", outcomes: proposal.outcomes.slice(0, 2) }, proposal],
  outcome_events: [],
};

describe("案件の Roadmap", () => {
  it("決定は人の POST …/roadmap/proposals/{version}/decide だけで、milestones を使わない", () => {
    const a = roadmapDecideAction("01P", 2, "approve");
    expect(a).toEqual({
      id: ROADMAP_DECIDE_ACTION_ID,
      method: "POST",
      path: "/api/projects/01P/roadmap/proposals/2/decide",
      body: { decision: "approve", note: "" },
    });
    expect(a.path).not.toContain("milestone");
    expect(roadmapDecideAction("a/b", 3, "reject").path).toBe("/api/projects/a%2Fb/roadmap/proposals/3/decide");
  });

  it("未決定の提案だけを拾い、今の版との差を出す", () => {
    expect(pendingProposals(history).map((v) => v.version)).toEqual([2]);
    expect(pendingProposals(null)).toEqual([]);
    expect(proposalDiff(roadmap, proposal)).toEqual({ added: ["o3"], dropped: ["o2"], changed: [] });
  });

  it("Outcome の状態と担った root を出し、提案には承認・却下を置く", () => {
    const html = renderToStaticMarkup(
      <ProjectRoadmapPanel roadmap={roadmap} history={history} pending={false} onDecide={() => {}} />,
    );
    expect(html).toContain("第 1 版");
    expect(html).toContain('data-outcome="o1" data-status="reached"');
    expect(html).toContain("R1, R2");
    expect(html).toContain('data-proposal="2"');
    expect(html).toContain("承認して版を進める");
    expect(html).toContain("追加 o3");
    expect(html).not.toContain("disabled");
  });

  it("承認済みの版が無ければ block を読むと伝え、送信中は押せない", () => {
    const html = renderToStaticMarkup(
      <ProjectRoadmapPanel roadmap={null} history={history} pending onDecide={() => {}} />,
    );
    expect(html).toContain("承認済みの Roadmap はありません");
    expect(html).toContain("disabled");
  });

  it("提案の行に提案の版の Outcome の id・title・acceptance を出し、差の id も残す", () => {
    const html = renderToStaticMarkup(
      <ProjectRoadmapPanel roadmap={roadmap} history={history} pending={false} onDecide={() => {}} />,
    );
    const block = html.slice(html.indexOf('data-proposal="2"'));
    expect(block).toContain('data-testid="roadmap-proposal-outcomes"');
    expect(block).toContain('data-proposal-outcome="o3"');
    expect(block).toContain("o3: 図");
    expect(block).toContain("<li>図 3</li>");
    expect(block).toContain("o2: 論文の表（取り下げ）");
    expect(block).toContain("<li>表 2 を出す</li>");
    expect(block).toContain("追加 o3 / 取り下げ o2");
    // 提案には到達の記録の操作を置かない（記録できるのは承認済みの版の Outcome だけ）。
    expect(block).not.toContain("roadmap-outcome-status");
  });
});

describe("Outcome の到達の記録（人の操作）", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  function panel(props: { pending?: boolean } = {}) {
    return ProjectRoadmapPanel({ roadmap, history, pending: props.pending ?? false, onDecide: () => {} });
  }

  function statusForm(tree: ReactNode, outcomeId: string): AnyElement {
    const [form] = findAll(tree, (el) => el.type === "form" && el.props["data-outcome-form"] === outcomeId);
    if (!form) throw new Error(`form for ${outcomeId} not found`);
    return form;
  }

  function submitButton(form: AnyElement): AnyElement | undefined {
    return findAll(form, (el) => el.type === "button" && el.props.type === "submit")[0];
  }

  function submit(form: AnyElement, values: Record<string, string | string[]>) {
    // FormData(form) は node に無いので、form の値を返す偽物に差し替える。
    vi.stubGlobal(
      "FormData",
      class {
        readonly target: ReturnType<typeof fields>;
        constructor(target: ReturnType<typeof fields>) {
          this.target = target;
        }
        get(name: string) {
          return this.target.get(name);
        }
        getAll(name: string) {
          return this.target.getAll(name);
        }
      },
    );
    const preventDefault = vi.fn();
    (form.props.onSubmit as (e: unknown) => void)({ preventDefault, currentTarget: fields(values) });
    expect(preventDefault).toHaveBeenCalledTimes(1);
  }

  it("承認済みの版の Outcome の行に記録の form を置き、担った root を候補に出す", () => {
    const html = renderToStaticMarkup(
      <ProjectRoadmapPanel roadmap={roadmap} history={history} pending={false} onDecide={() => {}} />,
    );
    expect(html).toContain('data-testid="roadmap-outcome-status" data-outcome-form="o1"');
    expect(html).toContain('data-outcome-form="o2"');
    expect(html).toContain('name="root" value="R1"');
    expect(html).toContain('name="root" value="R2"');
    expect(html).toContain("担った root はまだありません");
    // 承認済みでない版・取り下げた Outcome には置かない。
    const proposed = renderToStaticMarkup(
      <ProjectRoadmapPanel
        roadmap={{ ...roadmap, status: "superseded" }}
        history={null}
        pending={false}
        onDecide={() => {}}
      />,
    );
    expect(proposed).not.toContain("roadmap-outcome-status");
    const dropped = renderToStaticMarkup(
      <ProjectRoadmapPanel
        roadmap={{ ...roadmap, outcomes: [{ ...roadmap.outcomes[1], status: "dropped" }] }}
        history={null}
        pending={false}
        onDecide={() => {}}
      />,
    );
    expect(dropped).not.toContain("roadmap-outcome-status");
    // 描画しただけでは送らない。
    expect(recorder.run).not.toHaveBeenCalled();
  });

  it("人の操作で 1 回だけ、roadmap.rs の契約の path と本文 {status, evidence_refs, reason} を送る", () => {
    const tree = panel();
    const o1 = statusForm(tree, "o1");
    // 送信は案件の詳細と同じ key の useActionResult（成功で Roadmap と履歴を読み直す）。
    expect(recorder.keys).toEqual([["projects", "detail", "01P"]]);
    submit(o1, {
      status: "reached",
      root: ["R2"],
      root_other: " task:R9  R2 ",
      reason: " 3 回の反復の表を確かめた ",
    });
    expect(recorder.run).toHaveBeenCalledTimes(1);
    const [[targets]] = recorder.run.mock.calls;
    expect(targets).toEqual([
      {
        id: ROADMAP_OUTCOME_STATUS_ACTION_ID,
        method: "POST",
        path: "/api/projects/01P/roadmap/outcomes/o1/status",
        body: { status: "reached", evidence_refs: ["task:R2", "task:R9"], reason: "3 回の反復の表を確かめた" },
      },
    ]);
    // 本文は OutcomeStatusInput（deny_unknown_fields）の 3 欄だけ。
    expect(Object.keys(targets[0].body as object).sort()).toEqual(["evidence_refs", "reason", "status"]);
    expect(roadmapOutcomeStatusAction("a/b", "o 1", { status: "reached", evidence_refs: [], reason: "" }).path).toBe(
      "/api/projects/a%2Fb/roadmap/outcomes/o%201/status",
    );
    // root を選ばなくても画面は止めない（到達を確かめるのは Rust。422 をそのまま出す）。
    submit(statusForm(tree, "o2"), { status: "in_progress", reason: "" });
    expect(recorder.run).toHaveBeenCalledTimes(2);
    expect(recorder.run.mock.calls[1][0]).toEqual([
      expect.objectContaining({
        path: "/api/projects/01P/roadmap/outcomes/o2/status",
        body: { status: "in_progress", evidence_refs: [], reason: "" },
      }),
    ]);
  });

  it("送信中は記録の button を押せず、submit しても送らない", () => {
    // 記録の送信中。
    recorder.pending = true;
    const sending = statusForm(panel(), "o1");
    expect(submitButton(sending)?.props.disabled).toBe(true);
    submit(sending, { status: "reached", root: ["R1"] });
    // 呼び出し元の操作（版の決定など）の送信中も押せない。
    recorder.pending = false;
    const deciding = statusForm(panel({ pending: true }), "o1");
    expect(submitButton(deciding)?.props.disabled).toBe(true);
    submit(deciding, { status: "reached", root: ["R1"] });
    expect(recorder.run).not.toHaveBeenCalled();
    expect(submitButton(statusForm(panel(), "o1"))?.props.disabled).toBe(false);
  });

  it("API の誤り（403・422）の本文をそのまま出す", () => {
    for (const [status, message] of [
      [403, "only a person's API token may decide the roadmap or record outcome status (ADR project-controller D8)"],
      [422, '"task:R9" is not a root task of this project'],
    ] as const) {
      recorder.results = {
        [ROADMAP_OUTCOME_STATUS_ACTION_ID]: { id: ROADMAP_OUTCOME_STATUS_ACTION_ID, ok: false, status, message },
      };
      const html = renderToStaticMarkup(
        <ProjectRoadmapPanel roadmap={roadmap} history={history} pending={false} onDecide={() => {}} />,
      );
      expect(html).toContain('role="alert"');
      // renderToStaticMarkup は引用符を実体参照にする。
      expect(html).toContain(message.replaceAll("'", "&#x27;").replaceAll('"', "&quot;"));
    }
  });
});
