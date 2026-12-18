import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";
import type { ExecutionWorkUnitView } from "../../api/generated/types";
import {
  OVERLAY_FIXTURE_TIMEOUT,
  openOverlayFixture,
  seriousViolations,
} from "../../components/ui/overlay-browser-test";
import { ExecutionPanel } from "./execution-panel";
import { detailOf, units } from "./fixtures/unit-retry-data";

// ADR 2026-12-16-blocked-infra-unit-retry: `blocked(infra)` の unit にだけ操作が出て、確認の後で API を呼び、成功と断りを見せる。

const RETRY = "この unit をやり直す";

function panel(work_units: ExecutionWorkUnitView[]): string {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <ExecutionPanel detail={detailOf(work_units)} />
    </QueryClientProvider>,
  );
}

it("offers the retry only for a unit stopped by an infrastructure failure", () => {
  const html = panel(units);
  expect(html.split(RETRY)).toHaveLength(2);
  expect(html).toContain("子の調査");
  expect(html).toContain('href="/tasks/CHILD%201"');
  for (const unit of units.slice(1)) expect(html).not.toContain(unit.title);
  expect(panel(units.slice(1))).not.toContain("基盤の失敗で止まった unit");
});

describe("the retry button calls the task-api contract", () => {
  let fixture: Awaited<ReturnType<typeof openOverlayFixture>>;
  let calls: Array<{ path: string; body: unknown }> = [];
  let reads = 0;
  let current = units;
  let answer: { status: number; json: unknown; after: ExecutionWorkUnitView[] };

  beforeAll(async () => {
    fixture = await openOverlayFixture("/features/tasks/fixtures/unit-retry.html");
    await fixture.page.route("**/api/tasks/**", async (route) => {
      const request = route.request();
      const path = new URL(request.url()).pathname;
      if (request.method() === "POST") {
        calls.push({ path, body: request.postDataJSON() });
        current = answer.after;
        return route.fulfill({ status: answer.status, json: answer.json });
      }
      if (path !== "/api/tasks/T%201") return route.fulfill({ status: 404, json: { detail: "無い" } });
      reads += 1;
      return route.fulfill({ json: detailOf(current) });
    });
  }, OVERLAY_FIXTURE_TIMEOUT);
  afterAll(async () => fixture?.close());
  beforeEach(async () => {
    calls = [];
    reads = 0;
    current = units;
    await fixture.page.reload();
    await fixture.page.getByRole("heading", { level: 1 }).waitFor();
  });

  const running = units.map((unit) =>
    unit.id === "WU/1" ? { ...unit, status: "running" as const, blocked_reason: null } : unit,
  );
  const result = { task_id: "T 1", work_unit_id: "WU/1", unit_key: "c", previous_child_task_id: "CHILD 1" };

  async function confirm() {
    const { page } = fixture;
    await page.getByRole("button", { name: RETRY, exact: true }).click();
    const dialog = page.getByRole("alertdialog");
    await dialog.waitFor();
    expect(await dialog.textContent()).toContain("子の調査");
    expect(calls).toEqual([]);
    await dialog.getByRole("button", { name: "c をやり直す" }).click();
    await dialog.waitFor({ state: "hidden" });
    expect(calls).toEqual([
      {
        path: "/api/tasks/T%201/work-units/WU%2F1/retry",
        body: { expected_child_task_id: "CHILD 1" },
      },
    ]);
  }

  it.each([
    ["rereview", "CHILD 1", "同じ子タスクの判定だけをやり直しています。"],
    ["recreate", "CHILD 2", "同じ unit から新しい子タスクを作りました。"],
  ])(
    "%s: the result stays after the unit is running again",
    async (action, child, message) => {
      const { page } = fixture;
      answer = { status: 200, json: { ...result, action, child_task_id: child }, after: running };
      await confirm();
      const item = page.getByTestId("unit-retry-item");
      await item.getByRole("status").filter({ hasText: message }).waitFor();
      await page.getByRole("button", { name: RETRY }).waitFor({ state: "detached" });
      expect(reads).toBeGreaterThan(0);
      const link = item.getByRole("link", { name: "やり直した子タスクを開く" });
      expect(await link.getAttribute("href")).toBe(`/tasks/${encodeURIComponent(child)}`);
    },
    30_000,
  );

  it("shows why a 409 was refused and reads the state again", async () => {
    const { page } = fixture;
    const detail = "unit c をやり直せません: 子 task が直接やり直されています。";
    answer = { status: 409, json: { code: "invalid_transition", detail }, after: running };
    await confirm();
    const item = page.getByTestId("unit-retry-item");
    await item.getByRole("alert").filter({ hasText: "状態が変わりました" }).waitFor();
    await item.getByText(`理由: ${detail}`).waitFor();
    await page.getByRole("button", { name: RETRY }).waitFor({ state: "detached" });
    expect(reads).toBeGreaterThan(0);
    expect(calls).toHaveLength(1);
  }, 30_000);

  it("does not call the API when the confirmation is closed, and fits mobile widths", async () => {
    const { page } = fixture;
    for (const width of [360, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      await page.getByRole("button", { name: RETRY, exact: true }).click();
      const dialog = page.getByRole("alertdialog");
      await dialog.waitFor();
      expect(await seriousViolations(page)).toEqual([]);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
      for (const control of await dialog.getByRole("button").all())
        expect((await control.boundingBox())?.height).toBeGreaterThanOrEqual(44);
      await dialog.getByRole("button", { name: "戻る" }).click();
      await dialog.waitFor({ state: "hidden" });
    }
    expect(calls).toEqual([]);
  }, 60_000);
});
