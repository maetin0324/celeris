import { useQueryClient } from "@tanstack/react-query";
import type { ExecutionWorkUnitView, UnitRetryBody, UnitRetryResult } from "../../api/generated/types";
import { taskKeys } from "../../api/queries/keys";
import { type ActionResult, ActionResultView, useActionResult } from "../../components/actions/use-action-result";
import { Button } from "../../components/ui/button";
import { ConfirmDialog } from "../../components/ui/confirm-dialog";
import { taskDetailQueryKey } from "./task-detail-query";

// 基盤の失敗で止まった unit のやり直し（ADR 2026-12-16-blocked-infra-unit-retry）。子の判定だけにするか新しい子を作るかは
// server が決める。押した unit は blocked(infra) でなくなるので、結果は操作が消えた後も同じ行に残す。

export function isBlockedInfra(unit: ExecutionWorkUnitView): boolean {
  return unit.kind === "task" && unit.status === "blocked" && unit.blocked_reason === "infra";
}

export function BlockedUnitRetry({ taskId, units }: { taskId: string; units: ExecutionWorkUnitView[] }) {
  const queryClient = useQueryClient();
  const { run, pending, results } = useActionResult(taskDetailQueryKey(taskId));
  const shown = units.filter((unit) => isBlockedInfra(unit) || results[unit.id]);
  if (shown.length === 0) return null;

  async function retry(unit: ExecutionWorkUnitView) {
    const body: UnitRetryBody = { expected_child_task_id: unit.child_task_id };
    const path = `/api/tasks/${encodeURIComponent(taskId)}/work-units/${encodeURIComponent(unit.id)}/retry`;
    await run([{ id: unit.id, path, body }]);
    await queryClient.invalidateQueries({ queryKey: taskKeys.execution(taskId) });
  }

  return (
    <section aria-label="基盤の失敗で止まった unit" data-testid="unit-retry" className="min-w-0 space-y-3">
      <h3 className="text-body font-semibold">基盤の失敗で止まった unit</h3>
      <ul className="min-w-0 space-y-3">
        {shown.map((unit) => (
          <li key={unit.id} data-testid="unit-retry-item" className="min-w-0 space-y-2">
            <p className="break-words">
              {unit.title}（{unit.key}）
            </p>
            {isBlockedInfra(unit) && (
              <div className="flex flex-wrap items-center gap-2">
                {unit.child_task_id && <ChildLink id={unit.child_task_id}>失敗した子タスクを開く</ChildLink>}
                <ConfirmDialog
                  trigger={<Button disabled={pending}>この unit をやり直す</Button>}
                  title="この unit をやり直しますか"
                  target={unit.title}
                  consequence="失敗の原因が直っていることを確かめてから実行してください。子タスクが reviewer に判定されずに終わったときは、同じ子タスクの判定だけをやり直します。それ以外のときは、同じ unit から新しい子タスクを 1 つ作ります。"
                  reversibility="やり直しは取り消せません。止めるときは、動き始めた子タスクを中止してください。"
                  followUp="この欄に結果を表示します。進み具合は子タスクの画面で確認できます。"
                  confirmLabel={`${unit.key} をやり直す`}
                  onConfirm={() => retry(unit)}
                />
              </div>
            )}
            <RetryResultView result={results[unit.id]} />
          </li>
        ))}
      </ul>
    </section>
  );
}

function RetryResultView({ result }: { result?: ActionResult }) {
  if (!result) return null;
  if (!result.ok) {
    const reason = result.status === 409 ? result.problem?.detail : undefined;
    return (
      <div className="space-y-1">
        <ActionResultView result={result} />
        {typeof reason === "string" && <p className="break-words text-label">理由: {reason}</p>}
      </div>
    );
  }
  const { action, child_task_id } = result.response as UnitRetryResult;
  const message =
    action === "rereview" ? "同じ子タスクの判定だけをやり直しています。" : "同じ unit から新しい子タスクを作りました。";
  return (
    <div className="flex flex-wrap items-center gap-2">
      <ActionResultView result={{ ...result, message }} />
      <ChildLink id={child_task_id}>やり直した子タスクを開く</ChildLink>
    </div>
  );
}

function ChildLink({ id, children }: { id: string; children: string }) {
  return (
    <a
      href={`/tasks/${encodeURIComponent(id)}`}
      className="inline-flex min-h-11 min-w-11 items-center text-primary underline"
    >
      {children}
    </a>
  );
}
