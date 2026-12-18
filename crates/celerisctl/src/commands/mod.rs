/// ADR-0070 D2 追記（Phase 116）: `celerisctl accept <task_id>`。`draft` を `ready` にする専用の道具。
/// celerisctl が DB へ直接書く操作の主体（ADR 2026-10-27-event-principals D2）。
pub const CLI_ACTOR: &str = "human:cli";

pub mod accept;
pub mod add;
/// ADR-0080 D6: `celerisctl browser owner-session approve <challenge>`（GUI の Unix control socket。DB を開かない）。
pub mod browser;
pub mod build_cache;
/// 2026-10-15 decision-log-export: `celerisctl campaign export`（campaign 単位の判断・消費ログ。DB は読むだけ）。
pub mod campaign;
pub mod cancel;
/// ADR-0046 D3（Phase 59）: `celerisctl config to-harnesses`。
pub mod config;
pub mod cos_ops;
/// ADR-0131 D5: HTTP API based cron job operations.
pub mod cron;
/// ADR-0131 付記 D12: `celerisctl curation validate`（日次整理の計画を daemon と同じ規則で点検する。DB もネットワークも使わない）。
pub mod curation;
/// ADR-0064 D2/D3（Phase 110a）: `celerisctl db backup|integrity-check`。DB を通常の経路では開かない。
pub mod db;
/// ADR 2026-10-27-eval-request-ledger: `celerisctl eval requests`（論理要求の台帳。DB は読むだけ）。
pub mod eval;
/// ADR-0072 D14（Phase E2）: `celerisctl execution plan set|show`。
pub mod execution;
pub mod gate;
/// 2026-10-11 stranded-done-branches: `celerisctl integration list|merge|discard|hold|reopen`（daemon の HTTP API。人の操作）。
pub mod integration;
/// ADR-0047 D3（Phase 61）: 知識ベース（DB を開かない。`~/.local/share/celeris/knowledge` を直接読み書きする）。
pub mod knowledge;
/// ADR-0056 D1（Phase 78）: MCP クライアントの発行・一覧・失効、stdio 橋。
pub mod mcp;
/// ADR 2026-10-06 D5: HTTP API based model catalog operations.
pub mod models;
/// ADR-0046 D7（Phase 59）: `celerisctl org migrate-v2`。
pub mod org;
/// ADR-0067 D5（Phase 111）: `celerisctl plan-lint`。draft/ready の受け入れ条件を D2 の規則で点検する
/// 読み取り専用コマンド。
pub mod plan_lint;
/// ADR-0054 D2（Phase 68）: `celerisctl projects ls|show`（CoS の対話 run に許す読み取りの道具）。
pub mod projects;
pub mod query;
pub mod release;
pub mod replay;
/// ADR-0051 / ADR-0054 Phase 113 D3: `celerisctl rereview <task_id>`。既存成果を再判定する
/// （新しい実装 run は起こさない）。
pub mod rereview;
/// ADR-0070 D2（Phase 116）: `celerisctl retry <task_id>`。`failed`/`cancelled` を複製してやり直す
/// （attempts は常に 0 から。`POST /tasks/{id}/retry` と同じ `task_ops::retry::retry_task`）。
pub mod retry;
/// ADR-0069 Phase 118 D3: `celerisctl routing show`。設定ファイルだけを読む読み取り専用コマンド
/// （DB は開かない。`config to-harnesses` と同じ扱い）。
pub mod routing;
/// ADR-0075（Phase G1）: `celerisctl scratch status|gc|lease|touch|release|env`。
pub mod scratch;
/// ADR 2026-11-02-ts-control-layer-boundary 付記 S2-5: `celerisctl script domains|mode`（daemon の API 経由）。
pub mod script;
/// ADR-0122 D1: `celerisctl skills import <dir>`（repo の skill を KB へ。DB を開かない）。
pub mod skills;
/// ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D1: 戦略の文書の出す前の検査（`strategy check`）。
pub mod strategy;
pub mod target_sweep;
/// ADR 2026-10-07-build-tmp-hygiene D1.4: `celerisctl target sweep`。DB は開かない。
/// ADR 2026-10-27-web-terminal D1: `celerisctl terminal-pty`（web 端末の PTY helper。DB も API も使わない）。
pub mod terminal_pty;
pub mod worker;
/// ADR-0066 D2（Phase 110b）: `celerisctl workspace prune`。
pub mod workspace;

pub mod docs_maintenance;

mod browser_doctor;

#[cfg(test)]
mod tests {
    use crate::error::CliError;
    use task_core::{SqliteStore, TaskId};

    /// id を 1 つ取る accept・cancel・rereview・retry は、存在しない task の id と形の悪い id を
    /// どちらも `CliError::Message` で返す（store の誤りや panic にしない）。
    #[test]
    fn task_id_commands_return_message_errors_for_missing_and_invalid_ids() {
        let store = SqliteStore::open_in_memory().expect("open store");
        for id in [TaskId::new().to_string(), "not-a-valid-id".to_string()] {
            let results = [
                (
                    "accept",
                    super::accept::run(&store, super::accept::AcceptArgs { id: id.clone() }),
                ),
                (
                    "cancel",
                    super::cancel::run(&store, super::cancel::CancelArgs { id: id.clone() }),
                ),
                (
                    "rereview",
                    super::rereview::run(&store, super::rereview::RereviewArgs { id: id.clone() }),
                ),
                (
                    "retry",
                    super::retry::run(
                        &store,
                        super::retry::RetryArgs {
                            id: id.clone(),
                            draft: false,
                        },
                    ),
                ),
            ];
            for (name, result) in results {
                assert!(
                    matches!(result, Err(CliError::Message(_))),
                    "{name} {id}: {result:?}"
                );
            }
        }
    }
}
