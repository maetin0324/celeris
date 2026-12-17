// project_controller 領域（ADR 2026-11-04-project-controller D7・A2）: 案件の snapshot（Rust の ProjectSnapshot）から
// 途中目標（Outcome）の gap を計算し、次の行動 1 つを proposal（Rust の ProjectProposal）で返す。
// TS は DB も system も書かない。起票・CoS の入力・受信箱・記録は Rust が proposal を検証してから行う。
// 参照実装は無い（旧 Rust の判定は存在しない）。方針の期待値は project_controller.test.ts、Rust が守らせる不変条件は
// fixtures/project_controller/invariants.jsonl にある。領域の file は互いに import しない（compare.mjs の loader の制約）。
// worker の報告・成果物の文は snapshot に無い。root の本文に転記するのは人の依頼文（request）・Outcome の文と、人が承認した
// 戦略の版の selected の候補の 4 欄（id・title・stop_when・reevaluate_when）だけ（I11。ADR 2026-12-07-goal-loop-real-llm-loop の
// 付記 2026-12-08 unit strategy-root (1)(3)）。

export type ActionKind =
  | "continue"
  | "replan"
  | "launch_root"
  | "wait"
  | "escalate"
  | "evaluate";

export interface Outcome {
  id: string;
  title: string;
  acceptance: string[];
  depends_on: string[];
  priority: number;
  source: string;
}

export interface SnapshotRoot {
  id: string;
  status: string;
  title: string;
  controller_key: string | null;
  outcome_ids: string[];
  /** 起票の後に Outcome の条件（acceptance・checks）が変わったもの。この root はその Outcome を満たさない（P4-B）。 */
  stale_outcome_ids: string[];
  acceptance: { text: string; kind: string; result: string }[];
  reviewer_passed: boolean;
  integrated: boolean;
  failure_class: string | null;
  attempts: number;
  open_waits: string[];
  leaf_done: number;
  leaf_total: number;
  continues_root_ids: string[];
  /**
   * root の最後の final review の goal_grader の結果（Rust の SnapshotGrader。Outcome ごとに 1 行。ADR
   * 2026-12-06-goal-loop-controller-holder D1・D2）。欄の無い snapshot は空として読む（検証済みの判定が無い）。
   */
  graders: SnapshotGrader[];
  /** Rust の root_satisfies が真の Outcome の id（D1）。到達の条件の正本は Rust で、TS はこれだけを読む。 */
  satisfied_outcome_ids: string[];
}

/** goal_grader の判定 1 行（Rust の SnapshotGrader）。 */
export interface SnapshotGrader {
  outcome_id: string;
  /** `reached`・`not_reached`・`rejected`。 */
  result: string;
  reason_code: string | null;
  /** 判定の file の sha256（無いときは空文字列）。 */
  verdict_sha256: string;
  /** `artifact:<root task id>/goal-grader/<outcome id>/verdict.json`。 */
  verdict_ref: string;
  /** reached でない受け入れ条件の id。 */
  not_reached: string[];
}

export interface SnapshotDecision {
  id: string;
  /**
   * `ProjectAction` の kind。人の答え（問いの key の許可・提案の却下など）で問いの止まりを解いた再開の行（Rust の
   * `pc/resume/question`）は `resume` で、root_key が答えた問いの key（判断の履歴の窓より古い答えも末尾に載る）。
   */
  kind: string;
  rule_id: string;
  effect_state: string;
  root_key: string | null;
  reason_code: string | null;
  request_sha256: string;
  progress_epoch: number;
  at: string;
}

/**
 * strategy root 1 件の checkpoint（Rust の SnapshotCheckpoint。ADR 2026-11-22-parent-checkpoint-evaluator D1.3・D5.2・D5.3）。
 * 状態は Rust が判断の行と成果物の name から導いた値で、TS は読むだけ。
 */
export interface SnapshotCheckpoint {
  root_id: string;
  /** root が参照する戦略の文書（`artifact:<文書の task>/<name>`）。 */
  strategy_ref: string;
  /** due の trigger（古い順）。`at` は大域の event id の 20 桁の文字列で、順にだけ使う。 */
  due: { key: string; kind: string; at: string | null }[];
  /** 実行中の evaluate の判断の id。 */
  running: string | null;
  /** 評価済みでまだ行動に写していない評価。 */
  unmapped: SnapshotEvaluation[];
  /** R1 の停滞（Rust の SnapshotStall）。子の終端か Outcome の到達の時刻を読めなければ null。欄の無い snapshot もある。 */
  stall?: SnapshotStall | null;
  /**
   * root の起票時の戦略の id・版・候補の id（Rust の導出の欄。付記 2026-12-09 unit pivot-rule (1)）。正本は root の起票の記録
   * （controller の root は `LaunchRootMeta.strategy`、CoS の root は `cos_operations` の `strategy`）。候補の無い root と
   * 欄の無い snapshot は null・undefined として読む。
   */
  strategy_id?: string | null;
  strategy_version?: number | null;
  strategy_candidate?: string | null;
}

/**
 * R1 の 1 root の値（Rust の `parent_checkpoint::stall` と `STALL_K`。ADR 2026-11-27-r1-stall-shadow D1・D2）。
 * 値は Rust が子の終端の event と Outcome の到達の記録から導いたもので、TS は数え直さない。
 */
export interface SnapshotStall {
  k: number;
  terminal_children: number;
  /** 最後の到達より後に終端になった子の数（到達が無ければ terminal_children）。 */
  no_progress_streak: number;
  outcome_reached: boolean;
  escalate: boolean;
  /** escalate が真になった event の順（大域の event id の 20 桁。due[].at と同じ順）。偽なら null。 */
  at: string | null;
}

export interface SnapshotEvaluation {
  decision_id: string;
  /** `checked`・`invalid`。 */
  status: string;
  /** 最終の記録の effective（TS は判断に使わない。行動は allowed から選ぶ）。 */
  effective: unknown;
  /** 最終の記録の参照（`artifact:<root>/parent-evaluation/<判断 id>.json`）。 */
  record_ref: string;
  /** D5.2 の表の行動（Rust が検証する）。 */
  allowed: {
    kind: string;
    reason_code: string | null;
    question_key: string | null;
  }[];
}

export interface ProjectSnapshot {
  now: string;
  truncated: boolean;
  project: {
    id: string;
    title: string;
    status: string;
    request: string;
    request_sha256: string;
  };
  brief: unknown;
  outcomes: Outcome[];
  outcomes_invalid: boolean;
  roots: SnapshotRoot[];
  waits: { kind: string; id: string; task_id: string; age_secs: number }[];
  stagnation: { kind: string; key: string; since: string }[];
  wakes: { kind: string; ref: string; event_id: number }[];
  decisions: SnapshotDecision[];
  controller: {
    mode: string;
    phase: string;
    revision: number;
    human_epoch: number;
    retry_count: number;
    progress_epoch: number;
  };
  limits: {
    max_open_roots: number;
    max_root_attempts_per_outcome: number;
    max_no_progress_decisions: number;
    cos_inputs_remaining_today: number;
    roots_remaining_today: number;
  };
  roadmap: unknown;
  authority: unknown;
  /** strategy root の無い案件では Rust が key を出さない。 */
  checkpoints?: SnapshotCheckpoint[];
  /** 人が Roadmap に記録した到達の Outcome の id（D1。Rust が導く）。欄の無い snapshot は空として読む。 */
  recorded_outcome_ids: string[];
  /**
   * 案件の承認済みの最新の戦略の版と selected の候補（Rust の SnapshotStrategy。付記 2026-12-08 unit strategy-root (1)）。
   * 承認済みの版が無い案件では Rust が key を出さない。`parseInput` は欄の無い snapshot を null として読む。
   */
  strategy?: SnapshotStrategy | null;
}

/** 承認済みの戦略の版 1 件（Rust の SnapshotStrategy）。導出は Rust（`project_snapshot::strategy_series`）で、TS は読むだけ。 */
export interface SnapshotStrategy {
  /** `artifact:<文書の task>/<name>`（SnapshotCheckpoint.strategy_ref と同じ形）。 */
  strategy_ref: string;
  task_id: string;
  /** `strategy/<strategy_id>/v<n>.json`。 */
  name: string;
  /** 承認の決定の問いの sha256（64 桁の hex）。 */
  sha256: string;
  strategy_id: string;
  version: number;
  /** selected の候補の 4 欄だけ（approach・experiment・cost・仮説は Rust が入れない。I11）。 */
  selected: {
    id: string;
    title: string;
    stop_when: string[];
    reevaluate_when: string[];
  };
}

export interface WaitingOn {
  kind: "human" | "task" | "external";
  target?: string;
  note: string;
}

export interface RootSpec {
  key: string;
  title: string;
  objective: string;
  acceptance: { text: string; check: { type: "reviewer" | "human" } }[];
  stages_hint: string[];
  continues_root_ids: string[];
  outcome_ids: string[];
  /**
   * root が従う戦略の版の参照（付記 2026-12-08 unit strategy-root (2)）。snapshot の `strategy.strategy_ref` の 1 件か、
   * 戦略の無い案件では空。Rust の validate_launch（root_refs_invalid・root_strategy_mismatch）がこの値を snapshot と照らす。
   */
  refs: string[];
}

export type ProjectAction =
  | { kind: "continue"; watch_root_ids: string[]; next_wake_after_secs: number }
  | {
      kind: "replan";
      reason_code: string;
      question: string;
      context_refs: string[];
    }
  | { kind: "launch_root"; root: RootSpec }
  | {
      kind: "wait";
      waiting_on: WaitingOn[];
      next_wake_after_secs: number;
      phase: "waiting" | "achieved";
    }
  | {
      kind: "escalate";
      category: string;
      question_key: string;
      summary: string;
      options: string[];
      evidence_refs: string[];
    }
  | { kind: "evaluate"; root_id: string; triggers: string[] };

export interface ProjectProposal {
  action: ProjectAction;
  gap: {
    reached: string[];
    open: string[];
    unknown: string[];
    progress_epoch: number;
  };
  explanation: { rule_id: string; signals: { name: string; detail: string }[] };
  based_on: { revision: number; human_epoch: number; request_sha256: string };
}

/** 方針の定数（TS だけで変えられる）。 */
export const POLICY = {
  /** 走っている root を見に来る間隔。 */
  watchSecs: 3600,
  /** 人・CoS の返事を待つ間隔。人の回答は wake で届くので、timer は取りこぼしの照合だけ（1 日に 1 回）。 */
  humanWaitSecs: 24 * 3600,
  /** 今日の CoS 入力の上限で replan を待つときに見直す間隔。 */
  dailyLimitRecheckSecs: 6 * 3600,
  /** Rust の上限（ROOT_TITLE_MAX・ROOT_OBJECTIVE_MAX）。 */
  titleMax: 200,
  objectiveMax: 8000,
  /** objective に写す戦略の 1 行（候補の title・stop_when・reevaluate_when の各項目）の上限（Rust の SHORT_TEXT_MAX）。 */
  strategyLineMax: 256,
  /** Rust の上限（CHECKPOINT_TRIGGERS_MAX）。evaluate 1 回の trigger の数。 */
  checkpointTriggersMax: 8,
  /** R1 の問いに名を挙げる未到達の Outcome の数（Outcome は最大 64 件。summary を Rust の LONG_TEXT_MAX に収める）。 */
  stallOutcomesListed: 16,
} as const;

/** 写していない評価を行動に写す規則の id（Rust の CHECKPOINT_ACT_RULE）。signal `checkpoint` に判断 id を入れる。 */
const CHECKPOINT_ACT = "pc/checkpoint/act";
/** 規則 9b が review 不合格の strategy root の次の版を頼む replan の key。規則 6b がその root を評価に出さない判定にも使う。 */
const strategyNextKey = (rootId: string) => `strategy_next:${rootId}`;

const TERMINAL = new Set(["done", "failed", "cancelled"]);

/** 失敗の分類（ADR §A3 の Classification）。判断の explanation の signal `classification` で Rust に渡る。 */
export type Classification =
  | "worker_bug"
  | "spec_gap"
  | "infra"
  | "flaky"
  | "external"
  | "human_needed"
  | "unknown";

/**
 * root の失敗を分類する（A3）。snapshot の種類と数だけを見る（worker の報告・ログの文は読まない。I11）。
 * - 人の判断の待ちが開いている → human_needed
 * - review 不合格で決定的 check が落ちている → worker_bug、check は通ったが reviewer が落とした → spec_gap
 * - 基盤の失敗: 2 回目以降は flaky、初回は infra
 * - cancel → external（人か外部が止めた）
 */
export function classifyFailure(root: SnapshotRoot): Classification {
  if (root.open_waits.length > 0) return "human_needed";
  switch (root.failure_class) {
    case "review_failed":
      return root.acceptance.some(
        (c) => c.kind === "command" && c.result === "fail",
      )
        ? "worker_bug"
        : "spec_gap";
    case "infra":
      return root.attempts >= 2 ? "flaky" : "infra";
    case "cancelled":
      return "external";
    default:
      return "unknown";
  }
}

function fail(what: string): never {
  // 例外文に依頼文・題名を入れない。
  throw new Error(`project_controller input: ${what}`);
}

function isObj(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

/** 文字列の配列なら返す。欄が無ければ空（検証済みの判定・人の記録が無い側に倒す。D1）。 */
function strList(v: unknown, what: string): string[] {
  if (v === undefined) return [];
  if (!Array.isArray(v) || !v.every((x) => typeof x === "string")) fail(what);
  return v as string[];
}

/** root の導出の欄（graders・satisfied_outcome_ids）を確かめ、欄が無ければ空で補う。 */
function parseRoot(r: unknown): SnapshotRoot {
  if (!isObj(r)) fail("roots");
  const graders = r.graders === undefined ? [] : r.graders;
  if (
    !Array.isArray(graders) ||
    !graders.every(
      (g) =>
        isObj(g) &&
        typeof g.outcome_id === "string" &&
        typeof g.result === "string" &&
        typeof g.verdict_sha256 === "string" &&
        typeof g.verdict_ref === "string" &&
        Array.isArray(g.not_reached),
    )
  )
    fail("roots.graders");
  return {
    ...(r as unknown as SnapshotRoot),
    graders: graders as SnapshotGrader[],
    satisfied_outcome_ids: strList(r.satisfied_outcome_ids, "roots.satisfied_outcome_ids"),
  };
}

/**
 * 入力の形を確かめる（Rust の deny_unknown_fields と同じ欄の集合）。導出の欄（`recorded_outcome_ids`・root の
 * `graders`・`satisfied_outcome_ids`）の無い snapshot（子 3 の負の試験の fixture・runner の probe）は、検証済みの判定も
 * 人の記録も無い（到達しない）として読む。
 */
export function parseInput(input: unknown): ProjectSnapshot {
  if (!isObj(input)) fail("not an object");
  const keys = [
    "now",
    "truncated",
    "project",
    "brief",
    "outcomes",
    "outcomes_invalid",
    "roots",
    "waits",
    "stagnation",
    "wakes",
    "decisions",
    "controller",
    "limits",
    "roadmap",
    "authority",
  ];
  const optional = ["checkpoints", "recorded_outcome_ids", "strategy"];
  for (const k of keys) if (!(k in input)) fail(`missing ${k}`);
  for (const k of Object.keys(input))
    if (!keys.includes(k) && !optional.includes(k)) fail(`unknown field ${k}`);
  if ("checkpoints" in input && !Array.isArray(input.checkpoints))
    fail("checkpoints");
  const s = input as unknown as ProjectSnapshot;
  if (!isObj(s.project) || typeof s.project.request_sha256 !== "string")
    fail("project");
  if (
    !isObj(s.controller) ||
    typeof s.controller.revision !== "number" ||
    typeof s.controller.human_epoch !== "number"
  )
    fail("controller");
  if (!isObj(s.limits)) fail("limits");
  for (const k of ["outcomes", "roots", "waits", "decisions"] as const)
    if (!Array.isArray(s[k])) fail(k);
  return {
    ...s,
    roots: s.roots.map(parseRoot),
    recorded_outcome_ids: strList(input.recorded_outcome_ids, "recorded_outcome_ids"),
    strategy: parseStrategy(input.strategy),
  };
}

/** snapshot の `strategy`（Rust の SnapshotStrategy。deny_unknown_fields と同じ欄の集合）。欄が無い・null なら null。 */
function parseStrategy(v: unknown): SnapshotStrategy | null {
  if (v === undefined || v === null) return null;
  const keys = ["strategy_ref", "task_id", "name", "sha256", "strategy_id", "version", "selected"];
  if (
    !isObj(v) ||
    Object.keys(v).length !== keys.length ||
    !keys.every((k) => k in v) ||
    !["strategy_ref", "task_id", "name", "sha256", "strategy_id"].every((k) => typeof v[k] === "string") ||
    typeof v.version !== "number"
  )
    fail("strategy");
  const c = v.selected;
  const ckeys = ["id", "title", "stop_when", "reevaluate_when"];
  if (
    !isObj(c) ||
    Object.keys(c).length !== ckeys.length ||
    !ckeys.every((k) => k in c) ||
    typeof c.id !== "string" ||
    typeof c.title !== "string"
  )
    fail("strategy.selected");
  return {
    ...(v as unknown as SnapshotStrategy),
    selected: {
      id: c.id,
      title: c.title,
      stop_when: strList(c.stop_when, "strategy.selected.stop_when"),
      reevaluate_when: strList(c.reevaluate_when, "strategy.selected.reevaluate_when"),
    },
  };
}

/**
 * 承認済みの戦略を root の objective に書く段落（付記 2026-12-08 unit strategy-root (3)）。指示の文は task の目的の文どおりで、
 * 候補の title を括弧で添えるだけ。stop_when・reevaluate_when は文書の順で `- ` の行にし、空なら見出しごと出さない。
 */
function strategyParagraph(st: SnapshotStrategy): string {
  const line = (t: string) => truncate(t, POLICY.strategyLineMax);
  const c = st.selected;
  const list = (head: string, items: string[]) =>
    items.length === 0 ? [] : [head, ...items.map((x) => `- ${line(x)}`)];
  return [
    `承認済みの戦略 ${st.strategy_id} v${st.version}（${st.strategy_ref}、sha256 ${st.sha256.slice(0, 16)}）。selected の候補 ${c.id}「${line(c.title)}」を実行する。反証の条件に当たったら、選ばれていない手に移らず、計測の証拠を書いて終える。`,
    ...list("反証の条件（stop_when）:", c.stop_when),
    ...list("再評価の条件（reevaluate_when）:", c.reevaluate_when),
  ].join("\n");
}

/**
 * 承認済みの戦略が root の起票時の版より先に進み、selected が別の候補になったか（付記 2026-12-09 unit pivot-rule (2)）。
 * 規則 9a の cp の枝と 9b が共有する。版・候補が不明、別の strategy_id、同じ候補の版では偽（同じ手の再試行は起票しない）。
 * 未承認・stale の版は Rust（`project_snapshot::strategy_series`）が `strategy` に出さない。
 */
export function strategyAdvanced(
  cp: SnapshotCheckpoint,
  strategy: SnapshotStrategy | null,
): boolean {
  return (
    strategy !== null &&
    cp.strategy_id != null &&
    cp.strategy_version != null &&
    cp.strategy_candidate != null &&
    strategy.strategy_id === cp.strategy_id &&
    strategy.version > cp.strategy_version &&
    strategy.selected.id !== cp.strategy_candidate
  );
}

/** root の起票時の戦略の版と候補の文（問い・待ちの note・retry.why の共通の句）。 */
function launchedWith(cp: SnapshotCheckpoint): string {
  return `戦略 ${cp.strategy_id ?? "-"} v${cp.strategy_version ?? "-"} の候補 ${cp.strategy_candidate ?? "-"}`;
}

/**
 * 起票時の版の次の版を人が承認する決定の key（`strategy-approve-v<n>`、n は起票時の版 + 1。版が不明なら字 `<n>` のまま）。
 * 規則 9b の依頼の文と待ちの note が書く（付記 2026-12-10 pivot-fix3 D1）。
 */
function nextApprovalKey(cp: SnapshotCheckpoint): string {
  return `strategy-approve-v${cp.strategy_version != null ? cp.strategy_version + 1 : "<n>"}`;
}

function truncate(text: string, max: number): string {
  const cs = Array.from(text);
  return cs.length <= max ? text : cs.slice(0, max - 1).join("") + "…";
}

/** brief の更新時刻（ms）。brief が無い・形が違えば null。本文は読まない（I11）。 */
function briefUpdatedAt(brief: unknown): number | null {
  if (!isObj(brief) || typeof brief.updated_at !== "string") return null;
  const t = Date.parse(brief.updated_at);
  return Number.isNaN(t) ? null : t;
}

/** from から to までの秒（読めなければ 0）。 */
function secsBetween(from: string, to: string): number {
  const a = Date.parse(from);
  const b = Date.parse(to);
  return Number.isNaN(a) || Number.isNaN(b)
    ? 0
    : Math.max(0, Math.floor((b - a) / 1000));
}

function keyOutcome(key: string | null): { id: string; n: number } | null {
  const m =
    key === null
      ? null
      : /^outcome:([a-z0-9_-]{1,32}):([1-9][0-9]*)$/.exec(key);
  return m === null ? null : { id: m[1]!, n: Number(m[2]) };
}

/** 判定の sha256 の先頭 16 桁（問いの key と文に使う）。判定の file が無い行（空文字列）は root ごとに分ける。 */
function verdictShort(g: SnapshotGrader, rootId: string): string {
  return g.verdict_sha256 === "" ? `none-${rootId}` : g.verdict_sha256.slice(0, 16);
}

/**
 * grader の判定の文の先頭（ADR 2026-12-06-goal-loop-controller-holder D3 の書式）。escalate の summary・replan の question・
 * 待ちの note に同じ先頭を書く（実験 A の弱点 1）。
 */
function graderHead(o: string, root: SnapshotRoot, g: SnapshotGrader): string {
  const missing = g.not_reached.length > 0 ? g.not_reached.join(", ") : "-";
  return `Outcome ${o} の root ${root.id} の grader の判定（sha256 ${verdictShort(g, root.id)}）が ${g.result}（${g.reason_code ?? "-"}）。未達の受け入れ条件: ${missing}`;
}

/**
 * 次の行動を決める。純粋関数（時計・乱数・host を使わない）。
 * 到達（ADR 2026-12-06-goal-loop-controller-holder D1・D6）: 人が記録した Outcome（`recorded_outcome_ids`）だけが gap の
 * reached で、Rust の root_satisfies（検証済みの grader の reached）が真の root（`satisfied_outcome_ids`）は人に到達の記録を
 * 求める根拠になる。TS は done・合格・取り込み・acceptance の文から到達を数えない。controller は到達を記録しない。
 */
export function decide(s: ProjectSnapshot): ProjectProposal {
  const based_on = {
    revision: s.controller.revision,
    human_epoch: s.controller.human_epoch,
    request_sha256: s.project.request_sha256,
  };
  const sha = s.project.request_sha256;
  const recorded = new Set(s.recorded_outcome_ids);
  const reached = s.outcomes.filter((o) => recorded.has(o.id)).map((o) => o.id);
  const open = s.outcomes.filter((o) => !recorded.has(o.id)).map((o) => o.id);
  const passedRoots = s.roots.filter(
    (r) => r.status === "done" && r.reviewer_passed && r.integrated,
  ).length;
  const gap = {
    reached,
    open,
    unknown: [] as string[],
    progress_epoch: Math.max(
      s.controller.progress_epoch,
      reached.length + passedRoots,
    ),
  };
  const out = (
    action: ProjectAction,
    rule_id: string,
    signals: [string, string][] = [],
  ): ProjectProposal => ({
    action,
    gap,
    explanation: {
      rule_id,
      signals: signals
        .slice(0, 16)
        .map(([name, detail]) => ({ name, detail: truncate(detail, 256) })),
    },
    based_on,
  });
  const wait = (
    waiting_on: WaitingOn[],
    secs: number,
    rule: string,
    signals: [string, string][] = [],
  ) =>
    out(
      {
        kind: "wait",
        waiting_on,
        next_wake_after_secs: secs,
        phase: "waiting",
      },
      rule,
      signals,
    );
  const decided = (pred: (d: SnapshotDecision) => boolean) =>
    s.decisions.some((d) => d.effect_state !== "failed" && pred(d));
  // 人の答え（Rust の再開の行 `pc/resume/question`。kind `resume`・root_key = 答えた問いの key。D4）。
  const answered = (key: string) =>
    s.decisions.some((d) => d.kind === "resume" && d.root_key === key);
  // 答えの後の待ち（D4 の `pc/answered/waiting`）。答える前の待ち（`<規則>/waiting`）とは規則も note も違い、key と再開の条件を書く。
  const answeredWait = (key: string, resume: string, target?: string) =>
    wait(
      [
        {
          kind: "human",
          ...(target !== undefined ? { target } : {}),
          note: truncate(`問い ${key} に人が答えた。再開の条件: ${resume}`, 256),
        },
      ],
      POLICY.humanWaitSecs,
      "pc/answered/waiting",
      [["key", key]],
    );
  /**
   * 人に 1 回だけ聞く。答える前の 2 回目は待つ（`<規則>/waiting`）。答えた key では待たず、`afterAnswer`（D4 の表の次の行動）に
   * 進む。無ければ key と再開の条件（`resume`）を書いた `pc/answered/waiting`。key だけで「聞いた」とみなして待ち続ける
   * 分岐は置かない（実験 A の弱点 3・実験 B の観測 2・子 2 の未解決 (a)）。
   */
  const escalateOnce = (
    key: string,
    category: string,
    summary: string,
    rule: string,
    refs: string[],
    next: {
      resume?: string;
      waitingOn?: WaitingOn[];
      afterAnswer?: () => ProjectProposal;
      signals?: [string, string][];
    } = {},
  ): ProjectProposal => {
    if (answered(key))
      return next.afterAnswer?.() ?? answeredWait(key, next.resume ?? "下の規則へ進む");
    const signals: [string, string][] = [["key", key], ...(next.signals ?? [])];
    return decided((d) => d.kind === "escalate" && d.root_key === key)
      ? wait(
          next.waitingOn ?? [{ kind: "human", note: truncate(summary, 256) }],
          POLICY.humanWaitSecs,
          `${rule}/waiting`,
          signals,
        )
      : out(
          {
            kind: "escalate",
            category,
            question_key: key,
            summary,
            options: [],
            evidence_refs: refs,
          },
          rule,
          signals,
        );
  };

  // 1. 案件が動いていない（paused・cancelled 等）。起票しない。
  if (s.project.status !== "active") {
    return wait(
      [{ kind: "human", note: `project is ${s.project.status}` }],
      POLICY.humanWaitSecs,
      "pc/project-not-active",
    );
  }
  // 1b. 進捗の増えない効果つきの判断（replan・launch_root・evaluate）が上限まで続いた: 人に 1 回だけ聞き、後は待つ
  //     （LLM の runaway・loop の停止。Rust も同じ上限で escalate に置き換える）。人が答えた後（D4）は、連続を答えの行より
  //     後から数え直し、次に上限に達したら key の末尾 k（同じ epoch で答えた no_progress の数）を 1 つ進めて 1 回聞く。
  const npPrefix = `no_progress:${gap.progress_epoch}:`;
  const isNpAnswer = (d: SnapshotDecision) =>
    d.kind === "resume" && d.root_key !== null && d.root_key.startsWith(npPrefix);
  let streak = 0;
  for (const d of s.decisions) {
    if (d.progress_epoch !== gap.progress_epoch || isNpAnswer(d)) break;
    if (
      (d.kind === "replan" ||
        d.kind === "launch_root" ||
        d.kind === "evaluate") &&
      d.effect_state !== "failed" &&
      d.effect_state !== "none"
    )
      streak++;
  }
  if (
    s.limits.max_no_progress_decisions > 0 &&
    streak >= s.limits.max_no_progress_decisions
  ) {
    const k = new Set(s.decisions.filter(isNpAnswer).map((d) => d.root_key)).size;
    return escalateOnce(
      `${npPrefix}${k}`,
      "explicit_human",
      `案件の controller が進捗なしの判断を ${streak} 回続けた。続け方を人が決める必要がある`,
      "pc/no-progress",
      [],
      { resume: "下の規則へ進む" },
    );
  }
  // Rust の root_satisfies が真で、人がまだ到達を記録していない Outcome（4 が人に記録を求める）。根拠は最も新しい root。
  const unrecorded = s.outcomes.flatMap((o) => {
    if (recorded.has(o.id)) return [];
    const root = s.roots.findLast((r) => r.satisfied_outcome_ids.includes(o.id));
    const g = root?.graders.find((x) => x.outcome_id === o.id);
    return root === undefined || g === undefined ? [] : [{ o, root, g }];
  });
  // 1c. R1（ADR 2026-11-27-r1-stall-shadow）: Rust の stall が escalate を出した最初の strategy root について、人に 1 回だけ
  //     聞き、後は待つ。key は終端の子の数ごとで、子がさらに終端になれば聞き直す。値は Rust が導き、TS は数え直さない。
  //     paused・no-progress は上で先に効く。escalate は CoS 入力を使わない（日の上限は replan だけに掛かる）。写していない
  //     評価（1d）より先に置く（Rust は escalate を写しの不一致にしない）。到達の記録を人に求めている Outcome がある間（4）と、
  //     gap に未到達が無いとき（5）は出さない: 到達は人の記録で数えるので、記録の前に聞くと待ちが記録の要求を塞ぐ。
  //     mode は見ない（shadow で効果を抑えるのは Rust の門）。
  //     人が答えた key（kind `resume` の判断）の root は聞き直さず、待ちもしない（次の stall の root か、下の規則に進む）。
  const checkpoints = s.checkpoints ?? [];
  const stallKey = (c: SnapshotCheckpoint, st: SnapshotStall) => `r1_stall:${c.root_id}:${st.terminal_children}`;
  const stalled = checkpoints.find(
    (c) => c.stall?.escalate === true && !answered(stallKey(c, c.stall)),
  );
  const st = stalled?.stall;
  if (stalled !== undefined && st != null && unrecorded.length === 0 && open.length > 0) {
    const n = POLICY.stallOutcomesListed;
    const listed = open.slice(0, n).join(", ") + (open.length > n ? ` ほか ${open.length - n} 件` : "");
    return escalateOnce(
      stallKey(stalled, st),
      "explicit_human",
      `strategy root ${stalled.root_id} の直下の子が ${st.terminal_children} 件終端になり、最後の Outcome の到達より後の終端（no-progress の連続）が ${st.no_progress_streak} 件で K = ${st.k} に達したが、Outcome ${listed} が未到達のまま。続けるか・戦略を変えるか・止めるかを人が決める必要がある`,
      "pc/r1-stall",
      [stalled.strategy_ref],
      { resume: "下の規則へ進む" },
    );
  }
  // CoS 入力（replan）の今日の残りが無ければ、replan の代わりに待つ。
  const replan = (
    reason_code: string,
    question: string,
    context_refs: string[],
    rule: string,
    signals: [string, string][] = [],
  ) =>
    s.limits.cos_inputs_remaining_today <= 0
      ? wait(
          [{ kind: "external", note: "今日の CoS 入力の上限" }],
          POLICY.dailyLimitRecheckSecs,
          `${rule}/daily-limit`,
          signals,
        )
      : out(
          { kind: "replan", reason_code, question, context_refs },
          rule,
          signals,
        );
  // key ごとに 1 回だけの replan（D3・D4）。signal `key` を Rust が判断の行の root_key に写し（unit effects）、2 回目からは
  // その行で数えて `onceDone` に進む。
  const replanOf = (key: string) =>
    s.decisions.find(
      (d) => d.effect_state !== "failed" && d.kind === "replan" && d.root_key === key,
    );
  const replanOnce = (
    key: string,
    reason_code: string,
    question: string,
    context_refs: string[],
    rule: string,
    onceDone: (asked: SnapshotDecision) => ProjectProposal,
    signals: [string, string][] = [],
  ) => {
    const asked = replanOf(key);
    return asked !== undefined
      ? onceDone(asked)
      : replan(reason_code, question, context_refs, rule, [["key", key], ...signals]);
  };
  // 答えた key の replan を 1 回（D4 の表）。その後は `pc/answered/waiting`（または `onceDone`）。
  const answeredReplan = (
    key: string,
    reason_code: string,
    question: string,
    context_refs: string[],
    resume: string,
    onceDone?: (asked: SnapshotDecision) => ProjectProposal,
  ) =>
    replanOnce(
      key,
      reason_code,
      question,
      context_refs,
      "pc/answered/replan",
      onceDone ?? (() => answeredWait(key, resume)),
    );
  // 1d. 親の途中評価のうち、まだ行動に写していない評価（ADR 2026-11-22-parent-checkpoint-evaluator D5.2・D5.3）。
  //     行動は Rust の表（allowed）から選ぶ。Rust は写していない評価がある間、この規則でない行動（evaluate を除く）を
  //     checkpoint_action_mismatch で落とすので、到達の記録の要求・起票より先に置く。paused・no-progress・R1 は上で先に効き、
  //     replan は CoS 入力の日の上限で待つ（`pc/checkpoint/act/daily-limit`）。
  // 進行中（未終端、または合格したが取り込み待ち）の root。checkpoint の continue と規則 7 が見守る。
  const inFlight = s.roots.filter(
    (r) =>
      !TERMINAL.has(r.status) ||
      (r.status === "done" && r.reviewer_passed && !r.integrated),
  );
  const mapping = checkpoints.find((c) => c.unmapped.length > 0);
  if (mapping !== undefined) {
    const e = mapping.unmapped[0]!;
    const signals: [string, string][] = [
      ["checkpoint", e.decision_id],
      ["root", mapping.root_id],
      ["status", e.status],
    ];
    const replanRow = e.allowed.find(
      (a) => a.kind === "replan" && a.reason_code !== null,
    );
    if (replanRow !== undefined) {
      // 評価の文は CoS 入力に写さない（I11）。CoS は参照の記録を読み、人の承認を通る新しい版で戦略を変える（D5.4）。
      return replan(
        replanRow.reason_code!,
        `strategy root ${mapping.root_id} の途中評価（判断 ${e.decision_id}）が戦略の見直しを求めた。評価の記録を読み、人の承認を通る戦略の新しい版を作ってほしい`,
        [`task:${mapping.root_id}`, e.record_ref, mapping.strategy_ref],
        CHECKPOINT_ACT,
        signals,
      );
    }
    const escalateRow = e.allowed.find(
      (a) => a.kind === "escalate" && a.question_key !== null,
    );
    if (escalateRow !== undefined) {
      return out(
        {
          kind: "escalate",
          category: "explicit_human",
          question_key: escalateRow.question_key!,
          summary: `strategy root ${mapping.root_id} の途中評価（判断 ${e.decision_id}、${e.status}）が人の判断を求めた。評価の記録を読んで続け方を決めてほしい`,
          options: [],
          evidence_refs: [`task:${mapping.root_id}`, e.record_ref],
        },
        CHECKPOINT_ACT,
        signals,
      );
    }
    if (e.allowed.some((a) => a.kind === "continue")) {
      return out(
        {
          kind: "continue",
          watch_root_ids: inFlight.map((r) => r.id),
          next_wake_after_secs: POLICY.watchSecs,
        },
        CHECKPOINT_ACT,
        signals,
      );
    }
    fail("checkpoint allowed actions");
  }
  // 2. Outcome block の形が誤り: 人に 1 回だけ知らせ、後は待つ。答えた後も block を直すまで進めない（key は依頼の版ごと）。
  if (s.outcomes_invalid) {
    return escalateOnce(
      `outcomes_invalid:${sha.slice(0, 12)}`,
      "objective_change",
      "依頼文の celeris-outcomes block を読めない。人が依頼文の block を直す必要がある",
      "pc/outcomes-invalid",
      [],
      { resume: "人が依頼文の celeris-outcomes block を直す（依頼の版が変わる）" },
    );
  }
  // 3. 途中目標が無い: 既存の案件 CoS run に計画を頼む（request の版ごとに 1 回）。
  if (s.outcomes.length === 0) {
    if (
      decided(
        (d) =>
          d.kind === "replan" &&
          d.reason_code === "no_outcomes" &&
          d.request_sha256 === sha,
      )
    ) {
      return wait(
        [{ kind: "human", note: "途中目標の提案を待っている" }],
        POLICY.humanWaitSecs,
        "pc/no-outcomes/waiting",
      );
    }
    return replan(
      "no_outcomes",
      "依頼文に途中目標（celeris-outcomes block）が無い。依頼を途中目標に分ける案を人に提案してほしい",
      [`project:${s.project.id}`],
      "pc/no-outcomes",
    );
  }
  // 人の到達の記録の経路（D6）。承認済みの Roadmap が無ければ記録できない（人の API は Roadmap の Outcome にしか無い）。
  const recordHow = (o: string, rootId: string) =>
    s.roadmap === null || typeof s.roadmap !== "object"
      ? "承認済みの Roadmap が無いので記録できない。Roadmap の提案と承認が要る"
      : `人が POST /api/v1/projects/${s.project.id}/roadmap/outcomes/${o}/status（status reached、evidence task:${rootId}）で到達を記録する必要がある`;
  // 到達の記録を求めた問い（reach_record・no_grader）に、人が記録せずに答えた後: CoS に 1 回だけ頼み、後は待つ（D4）。
  const reachNotRecorded = (key: string, o: string, rootId: string, refs: string[]) =>
    answeredReplan(
      key,
      "reach_not_recorded",
      `Outcome ${o} の到達の記録を求めた問い ${key} に人が答えたが、到達は記録されていない。root ${rootId} の成果と判定を読み、続け方（追加の検証・戦略の見直し）を brief に書いてほしい`,
      refs,
      `人が Outcome ${o} の到達を記録するか、Outcome ${o} を名指す新しい root（新しい判定）が来る`,
    );
  // 4. root が検証済みの grader で満たしたが人が記録していない Outcome: 人に到達の記録を 1 回だけ求める（D6 の `pc/reach-record`。
  //    controller は Roadmap に書かない）。key は判定の sha256 ごとで、新しい判定が来たときだけ聞き直す（D4）。
  const toRecord = unrecorded[0];
  if (toRecord !== undefined) {
    const { o, root, g } = toRecord;
    const key = `reach_record:${o.id}:${verdictShort(g, root.id)}`;
    const refs = [`task:${root.id}`, g.verdict_ref];
    return escalateOnce(
      key,
      "explicit_human",
      `Outcome ${o.id} の root ${root.id} の grader の判定（sha256 ${verdictShort(g, root.id)}）が check-verdict を通り reached。${recordHow(o.id, root.id)}`,
      "pc/reach-record",
      refs,
      {
        afterAnswer: () => reachNotRecorded(key, o.id, root.id, refs),
        signals: [
          ["outcome", o.id],
          ["root", root.id],
        ],
      },
    );
  }
  // 5. 全部到達（人の記録。I1）: 起票しない。
  if (open.length === 0) {
    return out(
      {
        kind: "wait",
        waiting_on: [],
        next_wake_after_secs: 0,
        phase: "achieved",
      },
      "pc/achieved",
      [["reached", reached.join(",")]],
    );
  }
  // 6. 人の判断を待っている間は次を起票しない。
  if (s.waits.length > 0) {
    const w = s.waits[0]!;
    return wait(
      s.waits
        .slice(0, 16)
        .map((x) => ({
          kind: "human" as const,
          target: x.task_id,
          note: `${x.kind} ${x.id}`,
        })),
      POLICY.humanWaitSecs,
      "pc/human-wait",
      [["wait", `${w.kind}:${w.id}`]],
    );
  }
  // 6b. 親の途中評価の checkpoint（D5.1）: due の trigger があり実行中の評価の無い strategy root のうち、最も古い trigger の
  //     root を 1 つ評価に出す。既存の escalate・待ちの規則より後、root の見守り・起票より前（root が走っている途中で評価する）。
  const dueAt = (c: SnapshotCheckpoint) => c.due[0]?.at ?? null;
  const older = (a: string | null, b: string | null) =>
    a === null
      ? false
      : b === null || a.length < b.length || (a.length === b.length && a < b);
  //     付記 2026-12-16（pivot-fix8）D3: review 不合格で終わり、規則 9b が次の版（key strategy_next:<root>）を頼んだ root は
  //     評価に出さない。その失敗への対応は 9b の版の鎖（次の版の文書 → strategy-approve-v<n> → 次の試行）が受け持ち、次の版の
  //     文書 task は root の子なので、その文書が旧 root に立てる due（trigger の種類によらない）の評価は同じ依頼の重複になる。
  //     snapshot の判断の履歴は直近の件数で切られる（Rust の DECISION_HISTORY）ので、9b が次の版で次の試行を起票した後
  //     （その root の continues_root_ids に旧 root がある）も、replan の行が窓の外に出たかによらず評価に出さない。
  const nextVersionAsked = (c: SnapshotCheckpoint) => {
    const r = s.roots.find((x) => x.id === c.root_id);
    return (
      r !== undefined &&
      TERMINAL.has(r.status) &&
      r.failure_class === "review_failed" &&
      (replanOf(strategyNextKey(r.id)) !== undefined ||
        s.roots.some((x) => x.continues_root_ids.includes(r.id)))
    );
  };
  let evalRoot: SnapshotCheckpoint | null = null;
  for (const c of checkpoints)
    if (
      c.running === null &&
      c.due.length > 0 &&
      !nextVersionAsked(c) &&
      (evalRoot === null || older(dueAt(c), dueAt(evalRoot)))
    )
      evalRoot = c;
  if (evalRoot !== null) {
    const triggers = evalRoot.due
      .slice(0, POLICY.checkpointTriggersMax)
      .map((t) => t.key);
    return out(
      { kind: "evaluate", root_id: evalRoot.root_id, triggers },
      "pc/checkpoint/evaluate",
      [["root", evalRoot.root_id], ...triggers.map((t): [string, string] => ["trigger", t])],
    );
  }
  // 7. 進行中（未終端、または合格したが取り込み待ち）の root があれば見守る。tree・dispatcher の待ちを重複しない（I15）。
  //    進行中の root が別の Outcome のものでも、規則 8・9 の全分岐（9a の grader の無い root の問いを含む）と試行の上限より
  //    先に当たる（同時に 1 つの問い。ADR 2026-12-06-goal-loop-controller-holder の付記 R2）。
  if (inFlight.length > 0) {
    return out(
      {
        kind: "continue",
        watch_root_ids: inFlight.map((r) => r.id),
        next_wake_after_secs: POLICY.watchSecs,
      },
      "pc/root-in-flight",
      inFlight
        .slice(0, 16)
        .map((r) => [
          "root",
          `${r.id} ${r.status}${r.integrated ? "" : " not-integrated"}`,
        ]),
    );
  }
  // 8. 次の Outcome: 人が記録していないもののうち、依存が全部記録済みのもの。priority の大きい順、同じなら宣言順。
  const ready = s.outcomes
    .map((o, i) => ({ o, i }))
    .filter(
      ({ o }) => !recorded.has(o.id) && o.depends_on.every((d) => recorded.has(d)),
    )
    .sort((a, b) => b.o.priority - a.o.priority || a.i - b.i);
  if (ready.length === 0) {
    return escalateOnce(
      `outcomes_blocked:${sha.slice(0, 12)}`,
      "objective_change",
      "未達の途中目標の依存が満たせない",
      "pc/outcomes-blocked",
      [],
      { resume: "人が依頼文か Roadmap の Outcome の依存を直す（依頼の版が変わる）か、依存の Outcome の到達を記録する" },
    );
  }
  const next = ready[0]!.o;
  const mine = s.roots
    .map((r) => ({ r, k: keyOutcome(r.controller_key) }))
    .filter((x) => x.k !== null && x.k.id === next.id)
    .sort((a, b) => a.k!.n - b.k!.n);
  const last = mine.at(-1);
  // Outcome を名指す最新の root（controller の root と strategy root の両方。D3）。roots は起票の古い順。
  const latest = s.roots.findLast((r) => r.outcome_ids.includes(next.id));
  // 9. 直前の試行の結果で次を決める。
  let retry: { root: SnapshotRoot; cls: Classification; after: string; why: string } | null =
    null;
  let launchRule: string | null = null;
  const failedWhy = (r: SnapshotRoot, cls: Classification) =>
    `直前の試行 root ${r.id} は review で不合格になった（分類 ${cls}）。その review の指摘を読んで直す。案件 CoS の続け方は案件の要約（brief）にある。`;
  // 承認済みの最新の戦略の版。規則 9 の次の版の判定と規則 10 の objective・refs が同じ値を読む。
  const strategy = s.strategy ?? null;
  // 付記 2026-12-09 unit pivot-rule (2)〜(4): 戦略を持つ root の次の版（判定は strategyAdvanced の 1 つ）。
  const nextVersion = (c: SnapshotCheckpoint): SnapshotStrategy | null =>
    strategyAdvanced(c, strategy) ? strategy : null;
  const nextVersionWhy = (c: SnapshotCheckpoint, nv: SnapshotStrategy, r: SnapshotRoot, ended: string) =>
    `直前の試行 root ${r.id}（${launchedWith(c)}）は ${ended}。承認済みの次の版 v${nv.version} の候補 ${nv.selected.id} で続ける。`;
  // 次の版があっても、その root の途中評価が実行中なら評価の終わりを待つ（評価と次の root を並べない。評価の記録が出ると
  // 規則 1d が先に当たり、その後の tick で起票する。付記 (5)）。
  const evaluatingWait = (running: string, r: SnapshotRoot, rule: string) =>
    wait(
      [
        {
          kind: "external",
          target: running,
          note: `root ${r.id} の途中評価 ${running} の終わりを待つ`,
        },
      ],
      POLICY.watchSecs,
      `${rule}/evaluating`,
      [
        ["outcome", next.id],
        ["root", r.id],
        ["checkpoint", running],
      ],
    );
  if (
    latest !== undefined &&
    latest.status === "done" &&
    latest.reviewer_passed &&
    latest.integrated &&
    !latest.stale_outcome_ids.includes(next.id)
  ) {
    // 9a. 最新の root は done・合格・取り込み済みだが、Rust の root_satisfies が偽（4 に来ない）。同じ Outcome の次の試行を
    //     起票しない（実験 A の弱点 2）。
    const g = latest.graders.find((x) => x.outcome_id === next.id);
    const rootRef = `task:${latest.id}`;
    if (g === undefined) {
      // D5: grader の無い Outcome。人に 1 回だけ到達の記録を求め、後は「grader が無い」と書いて待つ（根拠は root_delivers の root）。
      const key = `no_grader:${next.id}:${latest.id}`;
      return escalateOnce(
        key,
        "explicit_human",
        `Outcome ${next.id} の root ${latest.id} は done・合格・取り込み済みだが、grader の判定が無い（check-verdict を通った判定が無いので controller は到達にしない）。${recordHow(next.id, latest.id)}`,
        "pc/no-grader",
        [rootRef],
        {
          waitingOn: [
            {
              kind: "human",
              target: latest.id,
              note: `grader が無い: Outcome ${next.id} の到達は人が Roadmap に記録する`,
            },
          ],
          afterAnswer: () => reachNotRecorded(key, next.id, latest.id, [rootRef]),
          signals: [
            ["outcome", next.id],
            ["root", latest.id],
          ],
        },
      );
    }
    // D3: grader の判定が未達か検証に通らない。evidence_refs・context_refs に root と判定の参照、文に判定の先頭（弱点 1）。
    const head = graderHead(next.id, latest, g);
    const refs = [rootRef, g.verdict_ref];
    const signals: [string, string][] = [
      ["outcome", next.id],
      ["root", latest.id],
      ["grader", `${g.result}:${g.reason_code ?? "-"}`],
    ];
    const cp = checkpoints.find((c) => c.root_id === latest.id);
    // 付記 2026-12-09 unit pivot-rule (4): controller の root（last が latest）で承認済みの次の版（selected が別の候補）が
    // あれば、試行の上限の内で次の試行を起票する。CoS の root は今の replan・待ちのまま（付記 (6)）。
    const nv = cp !== undefined && last?.r.id === latest.id ? nextVersion(cp) : null;
    if (cp !== undefined && nv !== null) {
      if (cp.running !== null)
        return evaluatingWait(cp.running, latest, "pc/grader-not-reached/strategy-next");
      retry = {
        root: latest,
        cls: "unknown",
        after: "strategy_next",
        why: nextVersionWhy(
          cp,
          nv,
          latest,
          `review に合格したが grader の判定が ${g.result} だった（未達の受け入れ条件: ${g.not_reached.join(", ") || "-"}）`,
        ),
      };
      launchRule = "pc/grader-not-reached/strategy-next";
    } else if (cp !== undefined) {
      // strategy root: checkpoint の replan と同じ CoS 入力で、人の承認を通る戦略の次の版を頼む（判定ごとに 1 回）。
      const key = `grader_not_reached:${latest.id}:${verdictShort(g, latest.id)}`;
      return replanOnce(
        key,
        "grader_not_reached",
        `${head}。判定を読み、人の承認を通る戦略の次の版を作ってほしい`,
        [...refs, cp.strategy_ref],
        "pc/grader-not-reached/replan",
        () =>
          wait(
            [
              {
                kind: "human",
                target: latest.id,
                note: truncate(
                  `${head}。戦略の次の版（承認済みで selected が別の候補の版、新しい root か新しい判定）を待っている`,
                  256,
                ),
              },
            ],
            POLICY.humanWaitSecs,
            "pc/grader-not-reached/replan/waiting",
            [["key", key], ...signals],
          ),
        signals,
      );
    } else {
      const key = `grader_not_reached:${next.id}:${verdictShort(g, latest.id)}`;
      if (!answered(key))
        return escalateOnce(
          key,
          "explicit_human",
          `${head}。同じ Outcome の試行は重ねない。続け方（戦略の見直し・追加の検証・中止）を人が決める必要がある`,
          "pc/grader-not-reached",
          refs,
          { signals },
        );
      // D4: 答えの後は CoS に 1 回だけ頼み、CoS が brief を更新したら試行の上限の内で次の試行（時間の経過だけでは起票しない）。
      const resume = `CoS が brief を更新する（試行の上限の内で次の試行の root を起票する）か、Outcome ${next.id} を名指す新しい root が来る`;
      const asked = replanOf(key);
      if (asked === undefined)
        return answeredReplan(
          key,
          "grader_not_reached",
          `${head}。問い ${key} に人が答えた。判定を読み、次の試行の続け方を brief に書いてほしい`,
          refs,
          resume,
        );
      const briefAt = briefUpdatedAt(s.brief);
      if (briefAt === null || briefAt <= Date.parse(asked.at))
        return answeredWait(key, resume, latest.id);
      retry = {
        root: latest,
        cls: "unknown",
        after: "brief_updated",
        why: `直前の試行 root ${latest.id} は review に合格したが grader の判定が ${g.result} だった（未達の受け入れ条件: ${g.not_reached.join(", ") || "-"}）。案件 CoS の続け方は案件の要約（brief）にある。`,
      };
      launchRule = "pc/grader-not-reached/retry";
    }
  } else if (latest !== undefined && TERMINAL.has(latest.status)) {
    const r = latest;
    const ownKey = last !== undefined && last.r.id === r.id ? r.controller_key : null;
    const cls = classifyFailure(r);
    const cp = checkpoints.find((c) => c.root_id === r.id);
    if (ownKey !== null && r.failure_class === "review_failed" && cp !== undefined) {
      // 付記 2026-12-09 unit pivot-rule (3): 戦略を持つ root の review 不合格。分類（worker_bug を含む）によらず同じ版で
      // 直ちに再試行しない。試行の上限 → 承認済みの次の版で起票 → 無ければ CoS に次の版を 1 回頼み、理由と再開の条件を
      // 持つ待ち。待ちの時間が過ぎても同じ版では起票しない。
      const nv = nextVersion(cp);
      if (last!.k!.n >= s.limits.max_root_attempts_per_outcome) {
        retry = { root: r, cls, after: "attempts_exhausted", why: failedWhy(r, cls) };
      } else if (nv !== null) {
        if (cp.running !== null)
          return evaluatingWait(cp.running, r, "pc/review-failed/strategy-next");
        retry = {
          root: r,
          cls,
          after: "strategy_next",
          why: nextVersionWhy(cp, nv, r, `review で不合格になった（分類 ${cls}）`),
        };
        launchRule = "pc/review-failed/strategy-next";
      } else {
        // key は root ごと。旧い 9b の replan（key `outcome:<o>:<n>`、戦略の参照を持たない依頼）を「次の版を頼んだ」と数えない。
        const key = strategyNextKey(r.id);
        const signals: [string, string][] = [
          ["outcome", next.id],
          ["root", r.id],
          ["classification", cls],
        ];
        // 付記 2026-12-10（pivot-fix3）D1: 受信箱の root の失敗の件（やり直す・開き直す・諦める）の回答は次の版の起票の
        // 条件ではない（root は承認済みの次の版で controller が起票し直す）。依頼の文と待ちの note にそれと承認の決定の key を
        // 書く。note は 256 字で切るので、「回答を待たず」と決定の key を長さの決まらない戦略の id・候補より前に置く。
        const approval = nextApprovalKey(cp);
        return replanOnce(
          key,
          "review_failed",
          `途中目標 ${next.id} の root ${r.id}（${launchedWith(cp)}）が review で不合格になった（分類 ${cls}）。反証の証拠を読み、人の承認を通る戦略の次の版（selected を別の候補に）を作ってほしい。` +
            `受信箱の root ${r.id} の失敗の件（やり直す・開き直す・諦める）の回答を待たずに、次の版の文書 task を root ${r.id} の子（body に "parent":"${r.id}" と "project_id":"${s.project.id}" を書き、genre は書かない）に起票する。` +
            `人の判断は決定 ${approval} で受け、root は承認済みの次の版で controller が起票し直す`,
          [`task:${r.id}`, cp.strategy_ref],
          "pc/review-failed/strategy-replan",
          () =>
            wait(
              [
                {
                  kind: "human",
                  target: r.id,
                  note: truncate(
                    `root ${r.id} は review で不合格（分類 ${cls}）。受信箱の root の失敗の件の回答を待たずに次の版を待つ。再開の条件: 人が決定 ${approval} で戦略 ${cp.strategy_id ?? "-"} の v${cp.strategy_version ?? "-"} より新しい版を承認し、selected が ${cp.strategy_candidate ?? "-"} と別の候補になる`,
                    256,
                  ),
                },
              ],
              POLICY.humanWaitSecs,
              "pc/review-failed/strategy-replan/waiting",
              [["key", key], ...signals],
            ),
          signals,
        );
      }
    } else if (ownKey !== null && r.failure_class === "review_failed") {
      // review 不合格の後の続け方（A3）。決定的 check が落ちた（worker_bug）なら直す root を直ちに起票する（CoS に
      // 聞かない）。それ以外は案件 CoS に 1 回だけ頼み（replan）、CoS が brief を書き直したか、返事の待ちの時間が
      // 過ぎたら次の試行の root を起票する。試行の上限（max_root_attempts_per_outcome）で人に escalate する。
      const asked = replanOf(ownKey);
      if (last!.k!.n >= s.limits.max_root_attempts_per_outcome) {
        // 試行の枠が残っていない。CoS に聞かずに下の上限の escalate へ進む。
        retry = { root: r, cls, after: "attempts_exhausted", why: failedWhy(r, cls) };
      } else if (asked !== undefined) {
        const briefAt = briefUpdatedAt(s.brief);
        const briefNew = briefAt !== null && briefAt > Date.parse(asked.at);
        const elapsed = secsBetween(asked.at, s.now);
        if (!briefNew && elapsed < POLICY.humanWaitSecs) {
          return wait(
            [
              {
                kind: "human",
                target: r.id,
                note: "review 不合格の後の計画を待っている",
              },
            ],
            Math.max(60, POLICY.humanWaitSecs - elapsed),
            "pc/review-failed/waiting",
            [
              ["root", r.id],
              ["classification", cls],
            ],
          );
        }
        retry = {
          root: r,
          cls,
          after: briefNew ? "brief_updated" : "cos_wait_elapsed",
          why: failedWhy(r, cls),
        };
      } else if (cls === "worker_bug") {
        retry = { root: r, cls, after: "check_failed", why: failedWhy(r, cls) };
      } else {
        return replan(
          "review_failed",
          `途中目標 ${next.id} の root が review で不合格になった（分類 ${cls}）。続け方（修正の root・目標の見直し）を決めてほしい`,
          [`task:${r.id}`],
          "pc/review-failed",
          [
            ["key", ownKey],
            ["root", r.id],
            ["classification", cls],
          ],
        );
      }
      launchRule = "pc/review-failed/retry";
    }
    if (retry === null && r.status !== "done") {
      // root が失敗・取り消しで終わった（strategy root と、failure_class が infra の failed を含む。実験 B の観測 1・3 の形で
      // 受信箱に問いを残す）。failed は retry を使い切った後か自動 retry の無い終端で、dispatcher は再試行しないので待たずに
      // 聞く（ADR 2026-12-06-goal-loop-controller-holder の付記 R1）。分類は問いの signal と文にだけ使う。答えの後は試行が
      // 残れば次の試行、残らなければ下の attempts_exhausted（D4）。
      // 再開の条件は人の答え（許可・却下）だけ。root の reopen は書かない: cancelled の root は reopen できず（Reopen は
      // done・failed だけ）、failed の root を reopen しても Rust の再開（project_resume.rs）は root_failed の問いを解かない（付記 R1）。
      const key = `root_failed:${r.id}`;
      if (!answered(key)) {
        const resume = "人がこの問いに答える（許可・却下。答えの後、試行が残れば次の試行の root を起票、残らなければ試行の上限の問いに進む）";
        // 聞いた後の待ちの note は summary の先頭 256 字なので、理由と再開の条件を先に書く。
        return escalateOnce(
          key,
          "explicit_human",
          `途中目標 ${next.id} の root ${r.id} が ${r.status} で終わった（分類 ${cls}、試行 ${last?.k?.n ?? 0}/${s.limits.max_root_attempts_per_outcome}）。Outcome ${next.id} は未達のまま。再開の条件: ${resume}`,
          "pc/root-ended",
          [`task:${r.id}`],
          { resume, signals: [["classification", cls]] },
        );
      }
      launchRule = "pc/root-ended/answered";
    }
  }
  const attempt = (last?.k?.n ?? 0) + 1;
  if (attempt > s.limits.max_root_attempts_per_outcome) {
    const key = `attempts_exhausted:${next.id}`;
    const lastRoot = latest ?? last?.r;
    const g = lastRoot?.graders.find((x) => x.outcome_id === next.id);
    const refs = [
      ...(lastRoot !== undefined ? [`task:${lastRoot.id}`] : []),
      ...(g !== undefined ? [g.verdict_ref] : []),
    ];
    const resume = `CoS が brief を更新するか、人が Roadmap の Outcome ${next.id} を変えるか、Outcome ${next.id} を名指す新しい root が来る`;
    return escalateOnce(
      key,
      "explicit_human",
      `途中目標 ${next.id} の root の試行が上限（${s.limits.max_root_attempts_per_outcome} 回）に達した${g !== undefined ? `。${graderHead(next.id, lastRoot!, g)}` : ""}`,
      "pc/attempts-exhausted",
      refs,
      {
        resume,
        // D4: 答えの後は CoS に 1 回だけ頼み、後は brief・Roadmap・新しい root を待つ（同じ key は聞き直さない）。
        afterAnswer: () =>
          answeredReplan(
            key,
            "attempts_exhausted",
            `途中目標 ${next.id} の root の試行が上限（${s.limits.max_root_attempts_per_outcome} 回）に達し、問い ${key} に人が答えた。最後の root と判定を読み、続け方（戦略の見直し・Outcome の変更の提案）を brief に書いてほしい`,
            refs,
            resume,
          ),
      },
    );
  }
  if (s.limits.roots_remaining_today <= 0) {
    return wait(
      [{ kind: "external", note: "今日の起票の上限" }],
      POLICY.humanWaitSecs,
      "pc/daily-limit",
    );
  }
  // 10. 続きの root を起票する。既存の root の done は変えず、continues_root_ids で履歴を結ぶ（D3）。依存の Outcome を
  //     満たした root（Rust の satisfied_outcome_ids）と直前の試行を結ぶ。
  const continues = s.roots
    .filter(
      (r) =>
        r.status === "done" &&
        r.reviewer_passed &&
        r.satisfied_outcome_ids.some((id) => next.depends_on.includes(id)),
    )
    .map((r) => r.id);
  if (last !== undefined) continues.push(last.r.id);
  // 承認済みの戦略は先の root の続きの後・retry.why の前に置く（付記 unit strategy-root (3)）。依頼の原文は最後なので、
  // objectiveMax の切り詰めは原文の末尾から掛かり、戦略の行は先に切れない。戦略の無い案件では段落も refs も足さない。
  const objective = [
    `案件「${s.project.title}」の途中目標 ${next.id}「${next.title}」を達成する。`,
    continues.length > 0
      ? `この root は先の root ${continues.join(", ")} の成果の続き。先の成果は main にある。`
      : "",
    strategy !== null ? strategyParagraph(strategy) : "",
    retry !== null ? retry.why : "",
    "案件の依頼（人の原文）:",
    s.project.request,
  ]
    .filter((x) => x !== "")
    .join("\n\n");
  return out(
    {
      kind: "launch_root",
      root: {
        key: `outcome:${next.id}:${attempt}`,
        title: truncate(`${s.project.title}: ${next.title}`, POLICY.titleMax),
        objective: truncate(objective, POLICY.objectiveMax),
        acceptance: next.acceptance.map((text) => ({
          text,
          check: { type: "reviewer" as const },
        })),
        stages_hint: [],
        continues_root_ids: [...new Set(continues)],
        outcome_ids: [next.id],
        refs: strategy !== null ? [strategy.strategy_ref] : [],
      },
    },
    launchRule ?? "pc/outcome-open",
    [
      ["outcome", next.id],
      ["attempt", String(attempt)],
      ...(retry !== null
        ? ([
            ["root", retry.root.id],
            ["classification", retry.cls],
            ["after", retry.after],
          ] as [string, string][])
        : []),
    ],
  );
}

/** 領域の入口。 */
export function projectController(input: unknown): ProjectProposal {
  return decide(parseInput(input));
}
