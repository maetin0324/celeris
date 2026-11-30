import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { LocalMachineView } from "../../api/generated/types";
import type { ActionResult, ActionTarget } from "../../components/actions/use-action-result";
import type { ClusterView } from "../../api/generated/types";
import {
  ClusterCard,
  connectFailure,
  LOCAL_SETTINGS_PATH,
  LocalMachineCard,
  localApplyState,
  localSettingsBody,
  localSourceLabel,
  submitLocalSettings,
} from "./clusters-screen";

const local = (over: Partial<LocalMachineView> = {}): LocalMachineView => ({
  id: "local",
  hostname: "celeris-host",
  in_use: 2,
  workspace_root: {
    value: "/local/celeris/data/workspaces",
    source: "settings",
    config_value: "/home/u/.local/celeris/workspaces",
    apply: "new_tasks",
  },
  max_concurrency: { value: 6, source: "config", config_value: 6, apply: "next_tick" },
  scratch_root: "/local/celeris/data/scratch",
  updated_at: "2026-10-14T00:00:00Z",
  ...over,
});

const sender = (results: Record<string, ActionResult> = {}) => ({ run: async () => [], pending: false, results });
const render = (view: LocalMachineView, results: Record<string, ActionResult> = {}, saved?: LocalMachineView) =>
  renderToStaticMarkup(
    <ul>
      <LocalMachineCard local={view} sender={sender(results)} denied={false} saved={saved ?? null} />
    </ul>,
  );

describe("ローカルマシンの行", () => {
  it("実効値と source、設定ファイル値、反映の時期を文字で出す", () => {
    const out = render(local());
    expect(out).toContain("ローカルマシン local");
    expect(out).toContain("local（celeris-host）");
    expect(out).toContain("/local/celeris/data/workspaces（画面で保存した値）");
    expect(out).toContain("設定ファイルの値: /home/u/.local/celeris/workspaces");
    expect(out).toContain("6（設定ファイル）");
    expect(out).toContain("新しい task から反映");
    expect(out).toContain("次の tick から反映");
    expect(out).toContain("ローカルの設定を保存");
    // 保存した上書きを入力の初期値に、無い欄は空欄（placeholder に設定ファイル値）。
    expect(out).toContain('value="/local/celeris/data/workspaces"');
    expect(out).toContain('placeholder="6"');
  });

  it("source の語彙", () => {
    expect(localSourceLabel("cli")).toBe("CLI の --workspace-root");
    expect(localSourceLabel("settings")).toBe("画面で保存した値");
    expect(localSourceLabel("config")).toBe("設定ファイル");
  });
});

describe("保存", () => {
  it("成功: PUT を全置換の本文で送り、変更後の反映の時期を出す", async () => {
    const sent: ActionTarget[] = [];
    const after = local({ max_concurrency: { value: 8, source: "settings", config_value: 6, apply: "next_tick" } });
    const run = async (targets: readonly ActionTarget[]) => {
      sent.push(...targets);
      return [{ id: "local:settings", ok: true, message: "操作が完了しました", response: after }];
    };
    const out = await submitLocalSettings(run, " /local/celeris/data/workspaces ", "8");
    expect(sent).toEqual([
      {
        id: "local:settings",
        path: LOCAL_SETTINGS_PATH,
        method: "PUT",
        body: { workspace_root: "/local/celeris/data/workspaces", max_concurrency: 8 },
      },
    ]);
    expect(out).toEqual({ ok: true, view: after });
    const html = render(local(), {}, after);
    expect(html).toContain('data-testid="local-settings-applied"');
    expect(html).toContain("保存しました。");
    expect(html).toMatch(/作業ディレクトリ: <span[^>]*>新しい task から反映/);
    expect(html).toMatch(/同時実行数: <span[^>]*>次の tick から反映/);
  });

  it("空欄は上書きを消す（null）", () => {
    expect(localSettingsBody("", " ")).toEqual({ body: { workspace_root: null, max_concurrency: null } });
  });

  it("検証エラー: 範囲外の同時実行数は送らず、サーバの 422 は文言を出す", async () => {
    let called = false;
    const run = async () => {
      called = true;
      return [];
    };
    for (const bad of ["0", "257", "1.5", "abc"]) {
      const out = await submitLocalSettings(run, "", bad);
      expect(out).toEqual({ ok: false, error: "同時実行数は 1〜256 の整数で入力してください。" });
    }
    expect(called).toBe(false);
    const rejected = {
      id: "local:settings",
      ok: false,
      status: 422,
      message: "workspace_root must not be inside the releases dir",
    };
    expect(await submitLocalSettings(async () => [rejected], "/home/u/.local/celeris/releases/x", "")).toEqual({
      ok: false,
    });
    const html = render(local(), { "local:settings": rejected });
    expect(html).toContain('role="alert"');
    expect(html).toContain("workspace_root must not be inside the releases dir");
  });

  it("CLI の上書きがある欄は再起動が必要と出す", () => {
    expect(localApplyState({ apply: "new_tasks", source: "cli" })).toEqual({
      tone: "warning",
      label: "daemon の再起動が必要",
    });
    expect(localApplyState({ apply: "new_tasks", source: "config" }).tone).toBe("info");
    const cli = local({
      workspace_root: {
        value: "/scratch/staging",
        source: "cli",
        config_value: "/home/u/.local/celeris/workspaces",
        apply: "new_tasks",
      },
    });
    const html = render(cli, {}, cli);
    expect(html).toContain("/scratch/staging（CLI の --workspace-root）");
    expect(html).toContain("daemon の再起動が必要");
    expect(html).toContain("CLI の上書きを外して daemon");
    // CLI の値は store の上書きではないので入力の初期値にしない。
    expect(html).not.toContain('value="/scratch/staging"');
  });
});

// ADR 2026-11-30 D1・D4: 接続の失敗の段階と ssh の理由、host key の確認。
const cluster = { id: "pegasus", host: "pegasus", auth: "totp", concurrency: 2, connected: false } as unknown as ClusterView;
const renderCluster = (results: Record<string, ActionResult>, start?: { kind: string; prompt?: string }) =>
  renderToStaticMarkup(
    <ul>
      <ClusterCard item={cluster} sender={sender(results)} start={start} setStart={() => {}} denied={false} />
    </ul>,
  );

describe("クラスタの接続の失敗", () => {
  it("502 の stage と stderr_tail を、段階の名前と ssh の出力として出す", () => {
    const failed: ActionResult = {
      id: "connect:pegasus",
      ok: false,
      status: 502,
      message: "ssh stopped at tcp_connect: Connection timed out during banner exchange",
      problem: {
        code: "cluster_connect_failed",
        stage: "tcp_connect",
        stderr_tail: "Connection timed out during banner exchange",
      },
    };
    expect(connectFailure(failed)).toEqual({
      stage: "TCP の接続",
      stderrTail: "Connection timed out during banner exchange",
    });
    const html = renderCluster({ "connect:pegasus": failed });
    expect(html).toContain("止まった段階: TCP の接続");
    expect(html).toContain("Connection timed out during banner exchange");
    expect(html).toContain('role="alert"');
  });

  it("プロンプト待ちの時間切れも段階の名前で出す。stage の無い失敗は段階を出さない", () => {
    const timedOut: ActionResult = {
      id: "connect:pegasus",
      ok: false,
      status: 502,
      message: "ssh stopped at prompt_wait (timed out waiting for ssh): ssh printed nothing",
      problem: { stage: "prompt_wait", stderr_tail: "" },
    };
    expect(renderCluster({ "connect:pegasus": timedOut })).toContain("止まった段階: 認証のプロンプト待ち");
    expect(connectFailure({ id: "x", ok: false, message: "m", problem: { detail: "m" } })).toBeNull();
    expect(connectFailure({ id: "x", ok: true, message: "m" })).toBeNull();
  });

  it("host key の確認は fingerprint の全文と信頼のボタンを出し、検証コードの入力欄は出さない", () => {
    const prompt =
      "The authenticity of host 'pegasus01 (130.158.240.1)' can't be established.\nED25519 key fingerprint is SHA256:abc.";
    const html = renderCluster({}, { kind: "needs_host_key", prompt });
    expect(html).toContain("SHA256:abc");
    expect(html).toContain("この host key を信頼して続ける");
    expect(html).toContain("検証コードではありません");
    expect(html).not.toContain("接続コード");
    expect(html).not.toContain('type="password"');
    const code = renderCluster({}, { kind: "needs_code", prompt: "(u@pegasus01) Verification code: " });
    expect(code).toContain("接続コード");
    expect(code).not.toContain("この host key を信頼して続ける");
  });
});
