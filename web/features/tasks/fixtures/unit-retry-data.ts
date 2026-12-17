import type { ExecutionWorkUnitView, TaskDetail } from "../../../api/generated/types";

const unit: ExecutionWorkUnitView = {
  child_task_id: "CHILD 1",
  continuations: 0,
  created_at: "2026-12-16T00:00:00Z",
  depends_on: [],
  id: "WU/1",
  key: "c",
  kind: "task",
  retries: 0,
  runs: 0,
  seq: 1,
  status: "blocked",
  blocked_reason: "infra",
  title: "子の調査",
  updated_at: "2026-12-16T00:00:00Z",
};

/** 基盤の失敗で止まった unit 1 つと、操作を出さない unit（決定の待ち・実行中・done・子 task を持たない葉）。 */
export const units: ExecutionWorkUnitView[] = [
  unit,
  { ...unit, id: "WU/2", key: "waits", title: "決定の待ち", blocked_reason: "decision" },
  { ...unit, id: "WU/3", key: "runs", title: "実行中の子", status: "running", blocked_reason: null },
  { ...unit, id: "WU/4", key: "done", title: "終わった子", status: "done", blocked_reason: null },
  { ...unit, id: "WU/5", key: "leaf", title: "葉の作業", kind: "implement", child_task_id: null },
];

export function detailOf(work_units: ExecutionWorkUnitView[]): TaskDetail {
  return {
    task: { id: "T 1", status: "ready" },
    actions: [],
    execution: { plan: { work_units } },
  } as unknown as TaskDetail;
}
