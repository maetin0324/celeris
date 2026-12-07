import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import type { ProjectDetail } from "../../api/generated/types";
import { inboxItemsQuery } from "../../api/queries/inbox-notifications";
import { WorkTree } from "./project-detail-view";

// G5: 「途中目標と仕事」の判断待ちの数は案件で絞った受信箱（inboxItemsQuery({ project })）から数える。link も同じ絞り込み
// （/inbox?project=<id>）へ移ることを守る。既存の vitest はこの表を描かず、e2e（parity/projects.spec.ts）は release gate だけで走る。

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    params,
    search,
    ...rest
  }: {
    children: ReactNode;
    to: string;
    params?: Record<string, string>;
    search?: Record<string, string>;
  }) => {
    const path = Object.entries(params ?? {}).reduce((acc, [key, value]) => acc.replace(`$${key}`, value), to);
    const query = new URLSearchParams(search ?? {}).toString();
    return (
      <a href={query ? `${path}?${query}` : path} {...rest}>
        {children}
      </a>
    );
  },
}));

const detail = {
  project: { id: "P7", title: "案件", request: "依頼", status: "active", created_at: "", updated_at: "" },
  milestones: [],
  project_plan: null,
  tasks: [
    { id: "T1", title: "根の仕事", status: "blocked", is_root_task: true },
    { id: "T2", title: "待ちの無い仕事", status: "running", is_root_task: true },
  ],
} as unknown as ProjectDetail;

describe("WorkTree", () => {
  it("G5: 判断待ちの link は案件で絞った受信箱（?project=<id>）を指す", () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: Number.POSITIVE_INFINITY } },
    });
    client.setQueryData(inboxItemsQuery({ project: "P7" }).queryKey, {
      items: [{ task: { id: "T1" }, blocking: null }],
    });
    const html = renderToStaticMarkup(
      <QueryClientProvider client={client}>
        <WorkTree detail={detail} />
      </QueryClientProvider>,
    );
    const links = html.match(/<a [^>]*data-testid="tree-task-pending"[^>]*>/g) ?? [];
    expect(links).toHaveLength(1);
    expect(links[0]).toContain('href="/inbox?project=P7"');
  });
});
