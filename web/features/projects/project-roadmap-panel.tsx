import type { FormEvent } from "react";
import { projectKeys } from "../../api/queries/keys";
import { ActionResultView, type ActionTarget, useActionResult } from "../../components/actions/use-action-result";

// ADR 2026-11-04-project-controller 付記 A5: 案件の Roadmap（人が認可した途中目標の版）。
// 読むのは GET /api/v1/projects/{id}/roadmap と …/roadmap/history。版を進めるのは人の決定
// （POST …/roadmap/proposals/{version}/decide）だけで、この画面の承認・却下は人の画面（human:web）から送る。
// Outcome の到達の記録は人の POST …/roadmap/outcomes/{oid}/status だけ（ADR 2026-12-06-goal-loop-controller-holder
// D6）。画面は根拠の root を人に選ばせて送るだけで、到達を判定しない（確かめるのは Rust。D8）。
// 旧 milestones（凍結）や task の phase は表示しない。brief（状態の要約）とは別の欄として出す。
// 案件画面への結線は A9 が行う（decide は呼び出し元の useActionResult が送る）。到達の記録はこの panel の
// `RoadmapOutcomes` が同じ useActionResult の流れ・同じ key（案件の詳細）で送り、成功すると Roadmap と履歴を読み直す。

export type OutcomeStatus = "open" | "in_progress" | "reached" | "dropped";
export type RoadmapStatus = "proposed" | "approved" | "rejected" | "superseded";

export interface RoadmapOutcome {
  id: string;
  title: string;
  acceptance: string[];
  evidence: string[];
  priority: number;
  depends_on: string[];
  status: OutcomeStatus;
  root_task_ids: string[];
}

export interface Roadmap {
  project_id: string;
  version: number;
  status: RoadmapStatus;
  request_sha256: string;
  change_reason: string;
  proposed_by: string;
  decided_by: string | null;
  decided_at: string | null;
  outcomes: RoadmapOutcome[];
}

export interface RoadmapOutcomeSpec {
  id: string;
  title: string;
  acceptance: string[];
  priority: number;
  depends_on: string[];
  dropped: boolean;
}

export interface RoadmapVersion {
  project_id: string;
  version: number;
  status: RoadmapStatus;
  base_version: number | null;
  request_sha256: string;
  change_reason: string;
  outcomes: RoadmapOutcomeSpec[];
  proposed_by: string;
  proposed_at: string;
  decided_by: string | null;
  decided_at: string | null;
  decision_note: string | null;
  superseded_at: string | null;
}

export interface RoadmapHistory {
  versions: RoadmapVersion[];
  outcome_events: {
    id: number;
    outcome_id: string;
    kind: "status" | "root_linked";
    status: OutcomeStatus | null;
    root_task_id: string | null;
    roadmap_version: number;
    evidence: string[];
    reason: string;
    actor: string;
    created_at: string;
  }[];
}

export const ROADMAP_DECIDE_ACTION_ID = "project_roadmap_decide";

/** 人の決定の POST。`decision` は approve か reject。 */
export function roadmapDecideAction(
  projectId: string,
  version: number,
  decision: "approve" | "reject",
  note = "",
): ActionTarget {
  return {
    id: ROADMAP_DECIDE_ACTION_ID,
    method: "POST",
    path: `/api/projects/${encodeURIComponent(projectId)}/roadmap/proposals/${version}/decide`,
    body: { decision, note },
  };
}

export const ROADMAP_OUTCOME_STATUS_ACTION_ID = "project_roadmap_outcome_status";

/** 人が記録できる Outcome の状態（`dropped` は版で付ける。task-ops の OutcomeStatusInput）。 */
export type RecordableOutcomeStatus = Exclude<OutcomeStatus, "dropped">;

/** `POST …/roadmap/outcomes/{oid}/status` の本文（crates/task-ops/src/roadmap.rs の OutcomeStatusInput）。 */
export interface OutcomeStatusInput {
  status: RecordableOutcomeStatus;
  /** `task:<root id>`。`reached` では Rust が全件を確かめる。 */
  evidence_refs: string[];
  reason: string;
}

/** 人の到達の記録の POST。 */
export function roadmapOutcomeStatusAction(
  projectId: string,
  outcomeId: string,
  input: OutcomeStatusInput,
): ActionTarget {
  return {
    id: ROADMAP_OUTCOME_STATUS_ACTION_ID,
    method: "POST",
    path: `/api/projects/${encodeURIComponent(projectId)}/roadmap/outcomes/${encodeURIComponent(outcomeId)}/status`,
    body: input,
  };
}

const RECORDABLE: readonly RecordableOutcomeStatus[] = ["reached", "in_progress", "open"];

/** 到達の記録の form の値から本文を作る。選んだ root（`root`）と手で書いた root（`root_other`、空白・読点区切り）を
 * `task:<id>` にする。値の正しさ（root か・到達を満たすか）は確かめない（Rust が 422 で返す）。 */
export function outcomeStatusInput(fields: {
  getAll(name: string): unknown[];
  get(name: string): unknown;
}): OutcomeStatusInput {
  const text = (v: unknown) => (typeof v === "string" ? v : "");
  const status = text(fields.get("status"));
  const picked = fields.getAll("root").map(text);
  const typed = text(fields.get("root_other"))
    .split(/[\s,、]+/)
    .filter((id) => id !== "");
  const roots = [...new Set([...picked, ...typed].map((id) => id.replace(/^task:/, "")).filter((id) => id !== ""))];
  return {
    status: (RECORDABLE as readonly string[]).includes(status) ? (status as RecordableOutcomeStatus) : "reached",
    evidence_refs: roots.map((id) => `task:${id}`),
    reason: text(fields.get("reason")).trim(),
  };
}

const STATUS_LABEL: Record<OutcomeStatus, string> = {
  open: "未着手",
  in_progress: "進行中",
  reached: "到達",
  dropped: "取り下げ",
};

const VERSION_LABEL: Record<RoadmapStatus, string> = {
  proposed: "提案（未決定）",
  approved: "承認済み",
  rejected: "却下",
  superseded: "置き換え済み",
};

/** 承認を待つ提案（版の番号の順）。 */
export function pendingProposals(history: RoadmapHistory | null): RoadmapVersion[] {
  return (history?.versions ?? []).filter((v) => v.status === "proposed").sort((a, b) => a.version - b.version);
}

/** 提案と今の版の差（足した id・取り下げた id・条件を変えた id）。 */
export function proposalDiff(current: Roadmap | null, proposal: RoadmapVersion) {
  const before = new Map((current?.outcomes ?? []).map((o) => [o.id, o]));
  const added: string[] = [];
  const dropped: string[] = [];
  const changed: string[] = [];
  for (const o of proposal.outcomes) {
    const prev = before.get(o.id);
    if (!prev) added.push(o.id);
    else if (o.dropped && prev.status !== "dropped") dropped.push(o.id);
    else if (prev.title !== o.title || JSON.stringify(prev.acceptance) !== JSON.stringify(o.acceptance))
      changed.push(o.id);
  }
  return { added, dropped, changed };
}

/** 承認済みの版の Outcome の行に置く、人の到達の記録の form（送信中は押せない）。 */
function OutcomeStatusForm({
  outcome,
  pending,
  onRecordStatus,
}: {
  outcome: RoadmapOutcome;
  pending: boolean;
  onRecordStatus: (outcomeId: string, input: OutcomeStatusInput) => void;
}) {
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (pending) return;
    onRecordStatus(outcome.id, outcomeStatusInput(new FormData(event.currentTarget)));
  };
  return (
    <details>
      <summary className="cursor-pointer">到達を記録する</summary>
      <form className="space-y-1" data-testid="roadmap-outcome-status" data-outcome-form={outcome.id} onSubmit={submit}>
        <label className="block">
          状態{" "}
          <select name="status" defaultValue="reached" className="rounded border">
            {RECORDABLE.map((s) => (
              <option key={s} value={s}>
                {STATUS_LABEL[s]}
              </option>
            ))}
          </select>
        </label>
        <fieldset>
          <legend>根拠の root（担った root から選ぶ）</legend>
          {outcome.root_task_ids.length === 0 ? (
            <p className="text-muted-foreground">担った root はまだありません。</p>
          ) : null}
          {outcome.root_task_ids.map((id) => (
            <label key={id} className="mr-3 inline-flex items-center gap-1">
              <input type="checkbox" name="root" value={id} />
              {id}
            </label>
          ))}
        </fieldset>
        <label className="block">
          他の root の id（空白区切り） <input name="root_other" className="rounded border px-1" autoComplete="off" />
        </label>
        <label className="block">
          理由 <input name="reason" className="rounded border px-1" autoComplete="off" />
        </label>
        <button type="submit" className="min-h-11 rounded border px-3" disabled={pending}>
          記録を送る
        </button>
      </form>
    </details>
  );
}

/** 版の Outcome の表。承認済みの版なら、取り下げでない行に人の到達の記録の form を置き、送信と結果の表示を持つ
 * （送信中は呼び出し元の操作の `pending` も含めて押せない）。 */
function RoadmapOutcomes({ roadmap, pending }: { roadmap: Roadmap; pending: boolean }) {
  const recorder = useActionResult(projectKeys.detail(roadmap.project_id));
  const recordable = roadmap.status === "approved";
  const busy = pending || recorder.pending;
  const record = (outcomeId: string, input: OutcomeStatusInput) => {
    void recorder.run([roadmapOutcomeStatusAction(roadmap.project_id, outcomeId, input)]);
  };
  return (
    <div className="space-y-2">
      <p className="text-label text-muted-foreground">
        第 {roadmap.version} 版（{VERSION_LABEL[roadmap.status]}。承認: {roadmap.decided_by ?? "—"}）。理由:{" "}
        {roadmap.change_reason}
      </p>
      <div className="overflow-x-auto">
        <table className="w-full text-label">
          <thead>
            <tr>
              <th className="text-left">id</th>
              <th className="text-left">達成したい状態</th>
              <th className="text-left">状態</th>
              <th className="text-left">担った root</th>
              {recordable ? <th className="text-left">到達の記録</th> : null}
            </tr>
          </thead>
          <tbody>
            {roadmap.outcomes.map((o) => (
              <tr key={o.id} data-outcome={o.id} data-status={o.status}>
                <td>{o.id}</td>
                <td>
                  {o.title}
                  <ul className="list-disc pl-4 text-muted-foreground">
                    {o.acceptance.map((a) => (
                      <li key={a}>{a}</li>
                    ))}
                  </ul>
                </td>
                <td>{STATUS_LABEL[o.status]}</td>
                <td>{o.root_task_ids.length === 0 ? "—" : o.root_task_ids.join(", ")}</td>
                {recordable ? (
                  <td>
                    {o.status === "dropped" ? (
                      "—"
                    ) : (
                      <OutcomeStatusForm outcome={o} pending={busy} onRecordStatus={record} />
                    )}
                  </td>
                ) : null}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <ActionResultView result={recorder.results[ROADMAP_OUTCOME_STATUS_ACTION_ID]} />
    </div>
  );
}

export function ProjectRoadmapPanel({
  roadmap,
  history,
  pending,
  onDecide,
}: {
  roadmap: Roadmap | null;
  history: RoadmapHistory | null;
  pending: boolean;
  onDecide: (version: number, decision: "approve" | "reject") => void;
}) {
  const proposals = pendingProposals(history);
  return (
    <section className="space-y-3" data-testid="project-roadmap" aria-labelledby="project-roadmap-title">
      <h3 id="project-roadmap-title" className="text-label font-medium">
        Roadmap（人が承認した途中目標）
      </h3>
      {roadmap ? (
        <RoadmapOutcomes roadmap={roadmap} pending={pending} />
      ) : (
        <p className="text-label text-muted-foreground">
          承認済みの Roadmap はありません。controller は依頼文の途中目標の block を読みます。
        </p>
      )}
      {proposals.map((p) => {
        const diff = proposalDiff(roadmap, p);
        return (
          <div key={p.version} className="space-y-1 rounded border p-2" data-proposal={p.version}>
            <p className="text-label">
              第 {p.version} 版の提案（{p.proposed_by}）: {p.change_reason}
            </p>
            <p className="text-label text-muted-foreground">
              追加 {diff.added.join(", ") || "なし"} / 取り下げ {diff.dropped.join(", ") || "なし"} / 条件の変更{" "}
              {diff.changed.join(", ") || "なし"}
            </p>
            <ul className="space-y-1 text-label" data-testid="roadmap-proposal-outcomes">
              {p.outcomes.map((o) => (
                <li key={o.id} data-proposal-outcome={o.id} data-dropped={o.dropped}>
                  {o.id}: {o.title}
                  {o.dropped ? "（取り下げ）" : ""}
                  <ul className="list-disc pl-4 text-muted-foreground">
                    {o.acceptance.map((a) => (
                      <li key={a}>{a}</li>
                    ))}
                  </ul>
                </li>
              ))}
            </ul>
            <div className="flex gap-2">
              <button
                type="button"
                className="min-h-11 rounded border px-3"
                disabled={pending}
                onClick={() => onDecide(p.version, "approve")}
              >
                承認して版を進める
              </button>
              <button
                type="button"
                className="min-h-11 rounded border px-3"
                disabled={pending}
                onClick={() => onDecide(p.version, "reject")}
              >
                却下する
              </button>
            </div>
          </div>
        );
      })}
    </section>
  );
}
