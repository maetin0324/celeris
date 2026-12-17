import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { createRoot } from "react-dom/client";
import "../../../styles.css";
import { ExecutionPanel } from "../execution-panel";
import { taskDetailQuery } from "../task-detail-query";
import { detailOf, units } from "./unit-retry-data";

function App() {
  const detail = useQuery({
    ...taskDetailQuery("T 1"),
    initialData: detailOf(units),
    staleTime: Number.POSITIVE_INFINITY,
  });
  return (
    <main className="grid min-w-0 gap-4 p-4">
      <h1>unit のやり直しの確認</h1>
      <ExecutionPanel detail={detail.data} />
    </main>
  );
}

const root = document.getElementById("root");
if (!root) throw new Error("root missing");
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(root).render(
  <QueryClientProvider client={client}>
    <App />
  </QueryClientProvider>,
);
