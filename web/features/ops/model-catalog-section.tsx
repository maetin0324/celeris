// LLM source 画面の「モデル catalog」の節（ADR 2026-10-11-llm-source-harness-selection の 2026-12-22 付記）。
// `GET /api/v1/llm/models` を読むだけで、上書きの編集・役割の割り当て・発見のボタンは置かない。
// 取り直しは realtime の `model_catalog_changed → llmModels`（`modelKeys.all`）に任せる。
import { useQuery } from "@tanstack/react-query";
import { apiGet } from "../../api/client";
import type { DiscoveryRecordView, ModelCatalogItem, ModelCatalogView } from "../../api/generated/types";
import { modelKeys } from "../../api/queries/keys";
import { FetchFrame } from "../../components/fetch-state/fetch-frame";
import { Badge } from "../../components/ui/badge";
import { Section } from "../../components/ui/panel";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "../../components/ui/table";
import { formatAbsolute } from "../../lib/time";

export function modelCatalogQuery() {
  return {
    queryKey: modelKeys.list(),
    queryFn: ({ signal }: { signal?: AbortSignal }) => apiGet<ModelCatalogView>("/api/llm/models", signal),
  };
}

export type CatalogGroup = {
  source: string;
  discovery: DiscoveryRecordView | null;
  items: ModelCatalogItem[];
};

/** catalog の source ごとにまとめる（source 名の昇順）。発見の記録だけがある source（一度も成功していない）も残す。 */
export function groupCatalogBySource(view: ModelCatalogView): CatalogGroup[] {
  const groups = new Map<string, CatalogGroup>();
  const group = (source: string) => {
    let found = groups.get(source);
    if (!found) {
      found = { source, discovery: null, items: [] };
      groups.set(source, found);
    }
    return found;
  };
  for (const item of view.items) group(item.source).items.push(item);
  for (const record of view.last_discovery) group(record.source).discovery = record;
  return [...groups.values()].sort((a, b) => (a.source < b.source ? -1 : a.source > b.source ? 1 : 0));
}

/** 最後の発見の結果の語（失敗は理由まで）。 */
export function discoveryResultLabel(record: DiscoveryRecordView | null): string {
  if (!record) return "記録なし";
  if (record.ok) return `成功（${record.count} 件）`;
  return `失敗: ${record.error ?? "理由の記録なし"}`;
}

function Timestamp({ value, timeZone }: { value: string; timeZone?: string }) {
  return <time dateTime={value}>{formatAbsolute(value, timeZone)}</time>;
}

export function ModelCatalogTables({ data, timeZone }: { data: ModelCatalogView; timeZone?: string }) {
  const groups = groupCatalogBySource(data);
  if (groups.length === 0) return <p>モデルの発見の記録はまだありません。</p>;
  return (
    <div className="space-y-4">
      {groups.map((g) => (
        <Section key={g.source} level={3} title={`${g.source}（${g.items.length}）`} data-source={g.source}>
          <p
            className="mt-1 text-label text-muted-foreground"
            data-discovery={g.discovery ? (g.discovery.ok ? "ok" : "failed") : "none"}
          >
            最後の発見:{" "}
            {g.discovery ? (
              <>
                <Timestamp value={g.discovery.at} timeZone={timeZone} />{" "}
                <Badge tone={g.discovery.ok ? "success" : "warning"}>{discoveryResultLabel(g.discovery)}</Badge>
              </>
            ) : (
              discoveryResultLabel(null)
            )}
          </p>
          {g.items.length ? (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>モデル</TableHead>
                  <TableHead>available</TableHead>
                  <TableHead>first_seen</TableHead>
                  <TableHead>last_seen</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {g.items.map((m) => (
                  <TableRow key={m.model_id} data-model-id={m.model_id} data-available={m.available ? "true" : "false"}>
                    <TableCell>
                      {m.model_id}
                      {m.display_name && m.display_name !== m.model_id ? (
                        <span className="text-muted-foreground">（{m.display_name}）</span>
                      ) : null}
                    </TableCell>
                    <TableCell>
                      <Badge tone={m.available ? "success" : "neutral"}>{m.available ? "利用可" : "消失"}</Badge>
                    </TableCell>
                    <TableCell>
                      <Timestamp value={m.first_seen} timeZone={timeZone} />
                    </TableCell>
                    <TableCell>
                      <Timestamp value={m.last_seen} timeZone={timeZone} />
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          ) : (
            <p>モデルはありません。</p>
          )}
        </Section>
      ))}
    </div>
  );
}

export function ModelCatalogSection() {
  const query = useQuery(modelCatalogQuery());
  return (
    <Section
      title="モデル catalog"
      description="発見で見えたモデルを source ごとに表示します（読み取りだけ）。新しいモデルは routing の候補に自動では入りません。"
    >
      <FetchFrame query={query} subject="モデル catalog">
        {query.data && <ModelCatalogTables data={query.data} />}
      </FetchFrame>
    </Section>
  );
}
