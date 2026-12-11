//! `celerisctl strategy check <path> [--task <id>]` — ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D1:
//! 戦略の文書の書き手が、`result.json` に `strategy-approve-v<n>` を書く前に、文書の file を dispatcher の承認の要求の検査と
//! 同じ関数（`task_ops::project_snapshot::strategy_document_violations`）で検査する。2 つ目の検査は持たない。
//!
//! 成果物はまだ記録されていないので、成果物の name は path の末尾（`strategy/<strategy_id>/v<version>.json`）、sha256 は
//! file の byte 列、記録する run は `--run`（既定は run の環境変数 `CELERIS_RUN_ID`）で作る。task は `--task`（既定は
//! `CELERIS_TASK_ID`）。DB（`--db` > `CELERIS_DB` > `CELERIS_RUN_DB`）は読むだけで書かない。
//!
//! exit code: 0 は違反なし、1 は違反あり（違反ごとに `<rule の code> <path>: <detail>` の 1 行。detail に期待する型と正しい例）、
//! 2 は使い方の誤り（引数・file・task・DB を決められない・読めない）。

use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use serde_json::json;
use task_core::SqliteStore;
use task_core::local_machine::WorkspaceRoots;
use task_core::model::TaskId;
use task_core::strategy::{ArtifactFacts, Violation};
use task_core::strategy_ref::strategy_artifact;
use task_ops::followup::{ENV_RUN_ID, ENV_TASK_ID};
use task_ops::project_snapshot::strategy_document_violations;

use super::knowledge::{self, RootArgs};
use crate::outln;

/// 違反あり。
pub const EXIT_VIOLATIONS: u8 = 1;
/// 使い方の誤り（clap の引数の誤りと同じ値）。
pub const EXIT_USAGE: u8 = 2;
/// 設定ファイルが読めないときの足回りの root（`celerisctl show --json` と同じ既定）。store に固定された root が先に使われる。
const DEFAULT_WORKSPACE_ROOT: &str = "./workspaces";

#[derive(Subcommand, Debug)]
pub enum StrategyCommand {
    /// 戦略の文書の file を、dispatcher の承認の要求の検査と同じ関数で検査する（出す前の点検）。exit 0 違反なし・1 違反あり・2 使い方の誤り。
    Check(CheckArgs),
}

#[derive(Args, Debug, Default)]
pub struct CheckArgs {
    /// 文書の file。path の末尾が成果物の name `strategy/<strategy_id>/v<version>.json` になる所に置く（例 `artifacts/strategy/goal-loop/v2.json`）。
    pub path: PathBuf,
    /// 文書を出す task（既定: run の環境変数 `CELERIS_TASK_ID`）。
    #[arg(long)]
    pub task: Option<String>,
    /// 成果物を記録する run（文書の `actor.id`。既定: `CELERIS_RUN_ID`）。
    #[arg(long)]
    pub run: Option<String>,
    /// 足回りの root（前の版・参照の成果物を読む。既定: store に固定された root → 設定ファイルの `workspace_root`）。
    #[arg(long)]
    pub workspace_root: Option<PathBuf>,
    /// 知識ベースの根（`--root`）と設定ファイル（`--config`）。
    #[command(flatten)]
    pub kb: RootArgs,
    /// 結果を JSON 1 行で出す。
    #[arg(long)]
    pub json: bool,
}

/// run の環境変数（試験は直接渡す）。
#[derive(Debug, Clone, Default)]
pub struct RunEnv {
    pub task: Option<String>,
    pub run: Option<String>,
}

impl RunEnv {
    fn from_process() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        Self {
            task: var(ENV_TASK_ID),
            run: var(ENV_RUN_ID),
        }
    }
}

/// 検査の結果（exit code と出力の行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub code: u8,
    pub stdout: Vec<String>,
    pub stderr: Vec<String>,
}

impl Outcome {
    fn usage(reason: impl Into<String>) -> Self {
        Self {
            code: EXIT_USAGE,
            stdout: Vec::new(),
            stderr: vec![format!("error: {}", reason.into())],
        }
    }
}

/// path の末尾 3 つ（`strategy/<strategy_id>/v<version>.json`）が成果物の name の形なら、その name。
pub fn artifact_name_of(path: &Path) -> Option<String> {
    let parts: Vec<&str> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect();
    let tail = parts.get(parts.len().checked_sub(3)?..)?.join("/");
    strategy_artifact(&tail).map(|_| tail)
}

/// 文書の file を検査する（DB は `db` を開いて読むだけ）。
pub fn check(db: &Path, args: &CheckArgs, env: &RunEnv) -> Outcome {
    let Some(task_arg) = args.task.as_deref().or(env.task.as_deref()) else {
        return Outcome::usage(format!(
            "文書を出す task を決められない（--task か {ENV_TASK_ID}）"
        ));
    };
    let Ok(task_id) = task_arg.parse::<TaskId>() else {
        return Outcome::usage(format!("task の id ではない: {task_arg}"));
    };
    let Some(run_id) = args.run.clone().or_else(|| env.run.clone()) else {
        return Outcome::usage(format!(
            "成果物を記録する run を決められない（--run か {ENV_RUN_ID}）"
        ));
    };
    let Some(name) = artifact_name_of(&args.path) else {
        return Outcome::usage(format!(
            "path の末尾が strategy/<strategy_id>/v<version>.json でない: {}（成果物の name になる所に置く）",
            args.path.display()
        ));
    };
    let bytes = match std::fs::read(&args.path) {
        Ok(b) => b,
        Err(e) => {
            return Outcome::usage(format!("{} を読めない: {e}", args.path.display()));
        }
    };
    let store = match SqliteStore::open_client(db) {
        Ok((store, _)) => store,
        Err(e) => return Outcome::usage(format!("DB {} を開けない: {e}", db.display())),
    };
    let task = match store.get(task_id) {
        Ok(Some(task)) => task,
        Ok(None) => return Outcome::usage(format!("task {task_id} が DB に無い")),
        Err(e) => return Outcome::usage(format!("DB を読めない: {e}")),
    };
    let config_root = knowledge::load_config(args.kb.config.as_deref())
        .map(|c| c.workspace_root)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_WORKSPACE_ROOT));
    let roots = WorkspaceRoots::new(config_root, args.workspace_root.clone());
    let kb_root = knowledge::root_of(&args.kb);
    let digest = task_core::script_compare::sha256_digest(&bytes);
    let sha256 = digest
        .strip_prefix("sha256:")
        .unwrap_or(&digest)
        .to_string();
    let facts = ArtifactFacts {
        name: name.clone(),
        sha256: sha256.clone(),
        run_id,
    };
    let violations =
        match strategy_document_violations(&store, &roots, Some(&kb_root), &task, facts, &bytes) {
            Ok(v) => v,
            Err(e) => return Outcome::usage(format!("DB を読めない: {e}")),
        };
    report(&task_id, &name, &sha256, &violations, args.json)
}

fn report(
    task: &TaskId,
    name: &str,
    sha256: &str,
    violations: &[Violation],
    as_json: bool,
) -> Outcome {
    let code = if violations.is_empty() {
        0
    } else {
        EXIT_VIOLATIONS
    };
    let stdout = if as_json {
        let list: Vec<_> = violations
            .iter()
            .map(|v| json!({"code": v.rule.code(), "rule": v.rule, "path": v.path, "detail": v.detail}))
            .collect();
        vec![
            json!({"ok": violations.is_empty(), "task": task.to_string(), "name": name, "sha256": sha256, "violations": list})
                .to_string(),
        ]
    } else if violations.is_empty() {
        vec![format!(
            "ok: {name}（sha256 {sha256}、task {task}）は celeris.strategy/1 の検査（dispatcher と同じ）に違反が無い"
        )]
    } else {
        let mut lines: Vec<String> = violations.iter().map(Violation::to_string).collect();
        lines.push(format!(
            "{} 件の違反（{name}、sha256 {sha256}、task {task}）。直してから同じ command で検査し、exit 0 になってから承認の要求を出す",
            violations.len()
        ));
        lines
    };
    Outcome {
        code,
        stdout,
        stderr: Vec::new(),
    }
}

/// `strategy check` を走らせる（DB の path は main が `--db` 等から決める）。
pub fn run(db: &Path, command: StrategyCommand) -> ExitCode {
    match command {
        StrategyCommand::Check(args) => {
            let outcome = check(db, &args, &RunEnv::from_process());
            for line in &outcome.stdout {
                outln!("{line}");
            }
            for line in &outcome.stderr {
                eprintln!("{line}");
            }
            ExitCode::from(outcome.code)
        }
    }
}

#[cfg(test)]
#[path = "strategy_tests.rs"]
mod tests;
