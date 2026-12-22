// LLM source 画面の「モデル catalog」の節（ADR 2026-10-11-llm-source-harness-selection の 2026-12-22 付記）。
// 守ること: source ごとにモデル・available・first_seen・last_seen・最後の発見の結果（失敗の理由を含む）を出す。
// `model_catalog_changed` の realtime で取り直す。上書きの編集・発見のボタンは置かない（読み取りだけ）。
// 2026-10-13 に `/models` 画面を消した後、catalog を読む画面も試験も無かったので、ここで固定する。
import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ModelCatalogItem, ModelCatalogView } from "../../api/generated/types";
import { keysForTaskEvent } from "../../api/realtime/invalidation-map";
import { noticeKindView } from "../notifications/notice-view";
import {
  discoveryResultLabel,
  groupCatalogBySource,
  ModelCatalogTables,
  modelCatalogQuery,
} from "./model-catalog-section";

const model = (over: Partial<ModelCatalogItem>): ModelCatalogItem => ({
  source: "opencode-go",
  model_id: "glm-5",
  display_name: null,
  available: true,
  first_seen: "2026-10-01T00:00:00Z",
  last_seen: "2026-12-22T10:00:00Z",
  capabilities: {},
  override: null,
  ...over,
});

const catalog: ModelCatalogView = {
  items: [
    model({ source: "opencode-go", model_id: "glm-5", display_name: "GLM 5" }),
    model({ source: "opencode-go", model_id: "old-model", available: false, last_seen: "2026-11-30T17:06:36Z" }),
    model({ source: "claude-oauth", model_id: "claude-opus-5-6", first_seen: "2026-12-21T20:18:21Z" }),
    model({ source: "openai-compatible:qwen", model_id: "qwen3.8-27b", last_seen: "2026-12-21T00:18:06Z" }),
  ],
  last_discovery: [
    { source: "claude-oauth", at: "2026-12-22T16:14:22Z", ok: true, error: null, count: 16 },
    { source: "openai-compatible:qwen", at: "2026-12-22T16:14:22Z", ok: false, error: "connection failed", count: 1 },
    { source: "openai-compatible:never", at: "2026-12-22T16:14:22Z", ok: false, error: null, count: 0 },
  ],
};

afterEach(() => vi.unstubAllGlobals());

describe("groupCatalogBySource / discoveryResultLabel", () => {
  it("source 名の順にまとめ、発見の記録だけの source も残す", () => {
    const groups = groupCatalogBySource(catalog);
    expect(groups.map((g) => g.source)).toEqual([
      "claude-oauth",
      "openai-compatible:never",
      "openai-compatible:qwen",
      "opencode-go",
    ]);
    expect(groups[3]?.items.map((m) => m.model_id)).toEqual(["glm-5", "old-model"]);
    expect(groups[3]?.discovery).toBeNull();
    expect(groups[1]?.items).toEqual([]);
  });

  it("発見の結果は成功の件数か失敗の理由を語にする", () => {
    expect(discoveryResultLabel(catalog.last_discovery[0] ?? null)).toBe("成功（16 件）");
    expect(discoveryResultLabel(catalog.last_discovery[1] ?? null)).toBe("失敗: connection failed");
    expect(discoveryResultLabel(catalog.last_discovery[2] ?? null)).toBe("失敗: 理由の記録なし");
    expect(discoveryResultLabel(null)).toBe("記録なし");
  });
});

describe("ModelCatalogTables", () => {
  const out = renderToStaticMarkup(<ModelCatalogTables data={catalog} timeZone="UTC" />);

  it("source ごとの節に、モデル・available・first_seen・last_seen の列を出す", () => {
    expect(out.match(/data-source="/g)).toHaveLength(4);
    for (const head of ["モデル", "available", "first_seen", "last_seen"]) expect(out).toContain(`>${head}</th>`);
    expect(out).toContain('data-model-id="old-model" data-available="false"');
    expect(out).toContain(">消失<");
    expect(out).toContain('data-model-id="glm-5" data-available="true"');
    expect(out).toContain("（GLM 5）");
    expect(out).toContain('dateTime="2026-12-21T20:18:21Z"');
    expect(out).toContain('dateTime="2026-11-30T17:06:36Z"');
  });

  it("最後の発見の結果を、失敗の理由と記録の無い source を含めて出す", () => {
    expect(out).toContain('data-discovery="ok"');
    expect(out).toContain("成功（16 件）");
    expect(out).toContain('data-discovery="failed"');
    expect(out).toContain("失敗: connection failed");
    expect(out).toContain('data-discovery="none"');
    expect(out).toContain("記録なし");
    expect(out).toContain('dateTime="2026-12-22T16:14:22Z"');
  });

  it("読み取りだけで、上書きの編集・発見の操作を置かない", () => {
    expect(out).not.toContain("<button");
    expect(out).not.toContain("<input");
    expect(out).not.toContain("<select");
    expect(out).not.toContain("発見を実行");
  });

  it("記録が無ければ空の案内", () => {
    expect(renderToStaticMarkup(<ModelCatalogTables data={{ items: [], last_discovery: [] }} />)).toContain(
      "モデルの発見の記録はまだありません。",
    );
  });
});

describe("realtime", () => {
  it("model_catalog_changed の task.event で catalog を取り直す", async () => {
    let items = catalog.items.slice(0, 1);
    const fetcher = vi.fn(async (path: string) => {
      expect(path).toBe("/api/llm/models");
      return Response.json({ items, last_discovery: [] });
    });
    vi.stubGlobal("fetch", fetcher);
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const observer = new QueryObserver(client, modelCatalogQuery());
    const unsubscribe = observer.subscribe(() => {});
    await vi.waitFor(() => expect(observer.getCurrentResult().data?.items).toHaveLength(1));
    items = catalog.items;
    const keys = keysForTaskEvent({
      taskId: "00000000000000000000000000",
      event: {
        type: "model_catalog_changed",
        source: "opencode-go",
        added: ["old-model"],
        removed: [],
        restored: [],
      },
      projectId: false,
    });
    await Promise.all(keys.map((queryKey) => client.invalidateQueries({ queryKey })));
    await vi.waitFor(() => expect(observer.getCurrentResult().data?.items).toHaveLength(4));
    expect(fetcher).toHaveBeenCalledTimes(2);
    unsubscribe();
    client.clear();
  });

  it("通知の種類 model_catalog を画面の語にする", () => {
    expect(noticeKindView("model_catalog")).toMatchObject({ label: "モデル一覧", tone: "info" });
  });
});
