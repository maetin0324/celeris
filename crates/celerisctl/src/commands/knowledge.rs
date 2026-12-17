//! `celerisctl knowledge`（ADR-0047 D3。Phase 61）— **ワーカーからの共通アクセス**。
//!
//! このサブコマンドだけは **DB を開かない**（`~/.local/share/celeris/knowledge` を直接読み書きする）。コンテナの中でも
//! KB を同じパスにマウントすればそのまま動く（ADR-0043 D3 / ADR-0047 D3）。
//!
//! ```text
//! celerisctl knowledge init    [--root …]
//! celerisctl knowledge search <語> [--scope …] [--limit N] [--json]
//! celerisctl knowledge get    <path> [--json]
//! celerisctl knowledge record --title … --scope … [--tags a,b] --source task:<id> [--confidence …] [--path …] [--attachment-id …] < body.md
//! celerisctl knowledge reindex
//! celerisctl knowledge migrate-human-sources [--apply] [--json]   # ADR-0047 付記 H4。既定は dry-run
//! celerisctl knowledge rerun   <task_id> [--db …]     # 管理系。**DB を開く**（ADR-0052 D3）
//! ```
//!
//! CoS run（`CELERIS_COS_RUN_CREDENTIAL` がある環境）の `record` だけは KB を直接書かず、
//! `POST /api/v1/knowledge/inbox` を `/cos/operations` 経由で呼ぶ（監査つき。ADR 2026-10-07
//! cos-live-fixes D2）。scope は `project:<slug>` の形で書く（`projects/<slug>` は互換で受ける）。
//!
//! 根の決め方（ADR-0047 D3）: `--root` > `CELERIS_KNOWLEDGE_ROOT` > `[knowledge] root` > `~/.local/share/celeris/knowledge`。
//! 設定ファイルが読めない環境（コンテナの中）では黙って次の候補に落ちる。
//!
//! 例外は `rerun` だけ（ADR-0052 D3）。これは人が使う**管理系**で、`org migrate-v2` と同じように
//! DB を直接開く（celerisctl は HTTP の口を持たず、他の全サブコマンドも DB を直接見る）。やることは
//! `knowledge_runs` の 1 行を `failed` / `retried_at = NULL` に戻すだけで、**新しい run を作るのは
//! デーモンの次の tick**（`celeris::knowledge_maint::retry_failed`）。デーモンを止める必要は無い。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use task_core::knowledge::{self as kb, Confidence};
use task_core::{SqliteStore, TaskId};
use task_ops::knowledge::{self as ops, RecordError, RecordRequest};

use crate::error::CliError;
use crate::outln;

/// 設定ファイルの既定（`celeris` と同じ）。
use super::cron::DEFAULT_CONFIG;

#[derive(Subcommand, Debug)]
pub enum KnowledgeCommand {
    /// 知識ベースを用意する（git init・骨組み・雛形・索引。**冪等**）。
    Init(RootArgs),
    /// 索引（tags / title）と本文の全文一致で探す。
    Search(SearchArgs),
    /// ページ 1 枚を読む（front matter 付き）。
    Get(GetArgs),
    /// 候補を `_inbox/` に書く（正本には直接書かない。本文は標準入力）。
    Record(RecordArgs),
    /// `index.json` を作り直す。
    Reindex(RootArgs),
    /// 知識整理 run をもう一度やらせる（ADR-0052 D3。**DB を開く**管理系）。
    Rerun(RerunArgs),
    /// KB の使われ方の report（ADR 2026-11-12-knowledge-usage-per-run D4。**DB を開く**。読み取りだけ）。
    Usage(UsageArgs),
    /// 旧形の `sources: human` を git 履歴から『人が書いた』『人の指示由来』に分ける
    /// （ADR-0047 付記 2026-10-04 H4。既定は dry-run。`--apply` で 1 commit）。
    MigrateHumanSources(MigrateHumanSourcesArgs),
}

#[derive(Args, Debug)]
pub struct MigrateHumanSourcesArgs {
    /// 書き換えて commit する（無ければ dry-run で何も書かない）。
    #[arg(long)]
    pub apply: bool,
    /// JSON で出す。
    #[arg(long)]
    pub json: bool,
    #[command(flatten)]
    pub root: RootArgs,
}

impl KnowledgeCommand {
    /// このサブコマンドが DB を要るか（`rerun` だけ）。`main` が store を開くかどうかを決める。
    pub fn needs_db(&self) -> bool {
        matches!(
            self,
            KnowledgeCommand::Rerun(_) | KnowledgeCommand::Usage(_)
        )
    }
}

#[derive(Args, Debug)]
pub struct UsageArgs {
    /// JSON で出す。
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct RerunArgs {
    /// 知識整理をやり直したい**元のタスク**の id（`knowledge_runs.task_id`。run 自身の id ではない）。
    pub task_id: String,
}

/// どのサブコマンドにもある根の指定。
#[derive(Args, Debug, Default)]
pub struct RootArgs {
    /// 知識ベースの根（既定: `CELERIS_KNOWLEDGE_ROOT` → `[knowledge] root` → `~/.local/share/celeris/knowledge`）。
    #[arg(long)]
    pub root: Option<PathBuf>,
    /// 設定ファイル（`[knowledge] root` を読むためだけ。読めなければ無視する）。
    #[arg(long)]
    pub config: Option<PathBuf>,
}

#[derive(Args, Debug)]
pub struct SearchArgs {
    /// 探す語（空白で区切ると複数の語。大文字小文字は区別しない）。
    pub query: Vec<String>,
    /// KB の相対パスの接頭辞か front matter の `scope`（`user` / `environment/clusters` / `project:<slug>`）。
    #[arg(long)]
    pub scope: Option<String>,
    /// 出す件数（既定 10）。
    #[arg(long, default_value_t = 10)]
    pub limit: usize,
    /// JSON で出す。
    #[arg(long)]
    pub json: bool,
    #[command(flatten)]
    pub root: RootArgs,
}

#[derive(Args, Debug)]
pub struct GetArgs {
    /// KB の根からの相対パス（`environment/clusters/pegasus.md`）。
    pub path: String,
    /// JSON で出す（`path` / `title` / `tags` / `scope` / `sources` / `body`）。
    #[arg(long)]
    pub json: bool,
    #[command(flatten)]
    pub root: RootArgs,
}

#[derive(Args, Debug)]
pub struct RecordArgs {
    #[arg(long)]
    pub title: String,
    /// `user` / `environment` / `project:<slug>` / `experience`（`projects/<slug>` は `project:<slug>` に直る）。
    #[arg(long)]
    pub scope: String,
    /// `--tags a,b` か `--tags a --tags b`。
    #[arg(long, value_delimiter = ',')]
    pub tags: Vec<String>,
    /// **1 件以上必須**（`task:<id>` / `message:<id>` / `human:instruction` / `url:<…>`）。
    /// 人の指示・発言に由来する事実は `human:instruction`（`human` と `human:authored` は `human:instruction` に直る）。
    #[arg(long = "source", value_delimiter = ',')]
    pub sources: Vec<String>,
    /// `high` / `medium` / `low`。
    #[arg(long)]
    pub confidence: Option<String>,
    /// 取り込む先の KB 相対パス（省略なら取り込むとき（日次整理の適用か人の accept）に `scope` と題名から決まる）。
    #[arg(long)]
    pub path: Option<String>,
    /// 候補に pin するチャット添付の id（CoS run だけ。API が provenance として記録する）。
    #[arg(long = "attachment-id", value_delimiter = ',')]
    pub attachment_ids: Vec<String>,
    /// JSON で出す。
    #[arg(long)]
    pub json: bool,
    #[command(flatten)]
    pub root: RootArgs,
}

/// ADR-0047 D3 の根の決め方。設定ファイルは**読めたら使う**（無くてもエラーにしない）。
pub(crate) fn root_of(args: &RootArgs) -> PathBuf {
    let configured = configured_root(args.config.as_deref());
    ops::resolve_root(args.root.as_deref(), configured.as_deref())
}

fn configured_root(explicit: Option<&Path>) -> Option<PathBuf> {
    load_config(explicit).map(|c| c.knowledge.root)
}

/// 設定ファイル（`explicit` > `CELERIS_CONFIG` > 既定の path）。読めない・壊れている設定は「無い」と同じ（コンテナの中には
/// 設定が無い）。`strategy check` も足回りの root をここから読む。
pub(crate) fn load_config(explicit: Option<&Path>) -> Option<celeris::Config> {
    let path = explicit
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("CELERIS_CONFIG").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG));
    let path = task_core::expand_home(&path, task_core::home_dir().as_deref());
    celeris::Config::load(&path).ok()
}

/// ADR 2026-11-12-knowledge-usage-per-run D1: KB の操作の入口で 1 回を数える（env
/// `CELERIS_KNOWLEDGE_USAGE_FILE` が無ければ何もしない）。結果はそのまま返す。CoS run の `search`・`get` は
/// KB の根を直接読み API を通らないので、API の受け側（`POST /api/v1/cos/knowledge-use`）に 1 回を送る。
/// CoS run の `record` は API を通るので [`run_record_cos`] は受け側だけが数える。
pub(crate) fn counted(
    op: kb::KnowledgeOp,
    result: Result<ExitCode, CliError>,
) -> Result<ExitCode, CliError> {
    let ok = matches!(&result, Ok(code) if *code == ExitCode::SUCCESS);
    kb::usage::note_from_env(op, ok);
    if let Some(credential) = super::cos_ops::credential() {
        note_cos_run(op, ok, &credential);
    }
    result
}

/// CoS run（run credential がある）の 1 回を API の受け側（`POST /api/v1/cos/knowledge-use`）に送る。どの run
/// かは daemon が credential から決める。送れなくても KB の操作は失敗にしない（D1）。
fn note_cos_run(op: kb::KnowledgeOp, ok: bool, credential: &str) {
    let sent = super::cron::ApiConfig::from_config(None, None, None).and_then(|mut api| {
        api.token = Some(credential.to_string());
        super::cron::request(
            &api,
            "POST",
            "/cos/knowledge-use",
            Some(serde_json::json!({ "op": op, "ok": ok })),
        )
    });
    if let Err(e) = sent {
        eprintln!("warning: KB の利用を数えられない（CoS run）: {e}");
    }
}

pub fn run(command: KnowledgeCommand) -> Result<ExitCode, CliError> {
    match command {
        KnowledgeCommand::Init(args) => run_init(&args),
        KnowledgeCommand::Search(args) => counted(kb::KnowledgeOp::Search, run_search(&args)),
        KnowledgeCommand::Get(args) => counted(kb::KnowledgeOp::Get, run_get(&args)),
        KnowledgeCommand::Record(args) => counted(kb::KnowledgeOp::Record, run_record(&args)),
        KnowledgeCommand::Reindex(args) => run_reindex(&args),
        KnowledgeCommand::MigrateHumanSources(args) => run_migrate_human_sources(&args),
        KnowledgeCommand::Rerun(_) | KnowledgeCommand::Usage(_) => Err(CliError::msg(
            "knowledge rerun / usage は DB を開く（`KnowledgeCommand::needs_db` を見て store 付きで呼ぶこと）",
        )),
    }
}

/// `rerun` だけは store が要る（ADR-0052 D3）。
pub fn run_with_store(
    store: &SqliteStore,
    command: KnowledgeCommand,
) -> Result<ExitCode, CliError> {
    match command {
        KnowledgeCommand::Rerun(args) => run_rerun(store, &args),
        KnowledgeCommand::Usage(args) => run_usage(store, &args),
        other => run(other),
    }
}

/// ADR 2026-11-12-knowledge-usage-per-run D4: agent の種類・案件ごとの読み取り率と、curation ごとの
/// 新規・統合・削除・修正と統合の比率を出す。集計は `task_ops::knowledge_usage::report`（events が正本）。
fn run_usage(store: &SqliteStore, args: &UsageArgs) -> Result<ExitCode, CliError> {
    let db = |e: task_core::StoreError| CliError::msg(e.to_string());
    let projects: std::collections::BTreeMap<_, _> = store
        .project_list()
        .map_err(db)?
        .into_iter()
        .map(|p| (p.id, p.slug.clone().unwrap_or_else(|| p.id.to_string())))
        .collect();
    let label = |id| projects.get(&id).cloned().unwrap_or_else(|| id.to_string());
    let mut report =
        task_ops::knowledge_usage::usage_report(&store.tasks_with_events().map_err(db)?, label);
    let cos_uses = task_core::KnowledgeUseStore::chat_run_knowledge_uses(store).map_err(db)?;
    report
        .runs
        .extend(task_ops::knowledge_usage::cos_rows(&cos_uses, label));
    if args.json {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| CliError::msg(format!("failed to render json: {e}")))?;
        outln!("{json}");
        return Ok(ExitCode::SUCCESS);
    }
    let rate = |r: Option<f64>| r.map_or("-".to_string(), |r| format!("{:.1}%", r * 100.0));
    outln!("agent\tproject\tmeasured_runs\tread_runs\tread_rate\tsearch\tget\trecord");
    for row in &report.runs {
        outln!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            row.agent,
            row.project.as_deref().unwrap_or("-"),
            row.measured_runs,
            row.read_runs,
            rate(row.read_rate),
            row.search,
            row.get,
            row.record
        );
    }
    outln!("");
    outln!("curation\tnew\tmerged\tdeleted\tfixed\tmerge_ratio");
    for row in report.curation.iter().chain([&report.curation_total]) {
        outln!(
            "{}\t{}\t{}\t{}\t{}\t{}",
            row.date.as_deref().unwrap_or("total"),
            row.new,
            row.merged,
            row.deleted,
            row.fixed,
            rate(row.merge_ratio)
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// ADR-0052 D3: `knowledge_runs` の 1 行を「まだやり直していない失敗」に戻す。
/// 新しい run タスクを作るのは**デーモンの次の tick**（`knowledge_maint::retry_failed`）。
fn run_rerun(store: &SqliteStore, args: &RerunArgs) -> Result<ExitCode, CliError> {
    let task_id = args
        .task_id
        .parse::<TaskId>()
        .map_err(|e| CliError::msg(format!("invalid task id {}: {e}", args.task_id)))?;
    let Some(before) = store
        .knowledge_run_get(task_id)
        .map_err(|e| CliError::msg(e.to_string()))?
    else {
        return Err(CliError::msg(format!(
            "knowledge run not found for task {task_id}（このタスクからは知識整理 run が起きていない）"
        )));
    };
    if !store
        .knowledge_run_reset(task_id)
        .map_err(|e| CliError::msg(e.to_string()))?
    {
        return Err(CliError::msg(format!(
            "could not reset the knowledge run for task {task_id}"
        )));
    }
    outln!(
        "reset knowledge run for task {task_id}（直前: state={} run_task={}）",
        before.state.as_str(),
        before.run_task_id
    );
    outln!(
        "次の tick で celeris が新しい知識整理 run を 1 回だけ作ります（デーモンの再起動は不要）。"
    );
    Ok(ExitCode::SUCCESS)
}

fn run_init(args: &RootArgs) -> Result<ExitCode, CliError> {
    let root = root_of(args);
    let outcome = ops::init(&root).map_err(CliError::msg)?;
    if outcome.created {
        outln!("created {}", root.display());
    } else {
        outln!("ok {}", root.display());
    }
    for path in &outcome.added {
        outln!("  + {path}");
    }
    if !outcome.created && outcome.added.is_empty() {
        outln!("  （変更なし）");
    }
    Ok(ExitCode::SUCCESS)
}

fn run_reindex(args: &RootArgs) -> Result<ExitCode, CliError> {
    let root = root_of(args);
    require_kb(&root)?;
    let index = ops::reindex(&root).map_err(CliError::msg)?;
    outln!("{} pages ({})", index.items.len(), index.generated_at);
    Ok(ExitCode::SUCCESS)
}

fn run_migrate_human_sources(args: &MigrateHumanSourcesArgs) -> Result<ExitCode, CliError> {
    use ops::HumanSourceClass as C;
    let root = root_of(&args.root);
    require_kb(&root)?;
    let report = ops::migrate_human_sources(&root, args.apply).map_err(CliError::msg)?;
    if args.json {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| CliError::msg(format!("failed to render json: {e}")))?;
        outln!("{json}");
        return Ok(ExitCode::SUCCESS);
    }
    for (class, label) in [
        (C::Authored, "人が書いた（human:authored）"),
        (C::Instruction, "人の指示由来（human:instruction）"),
        (C::Undetermined, "判別できない（human のまま保護）"),
    ] {
        outln!("## {label}: {} 件", report.count(class));
        for e in report.entries.iter().filter(|e| e.class == class) {
            outln!("- {} — {}", e.path, e.reason);
        }
    }
    match (&report.sha, report.applied) {
        (Some(sha), _) => outln!("applied: {sha}"),
        (None, true) => outln!("applied: 書き換えなし"),
        (None, false) => outln!("dry-run（何も書いていない。--apply で書き換える）"),
    }
    Ok(ExitCode::SUCCESS)
}

fn run_search(args: &SearchArgs) -> Result<ExitCode, CliError> {
    let root = root_of(&args.root);
    require_kb(&root)?;
    let query = args.query.join(" ");
    let hits = ops::search(&root, &query, args.scope.as_deref(), args.limit);
    if args.json {
        let json = serde_json::to_string_pretty(&hits)
            .map_err(|e| CliError::msg(format!("failed to render json: {e}")))?;
        outln!("{json}");
        return Ok(ExitCode::SUCCESS);
    }
    if hits.is_empty() {
        outln!("（見つかりません）");
        return Ok(ExitCode::SUCCESS);
    }
    for hit in &hits {
        let tags = if hit.item.tags.is_empty() {
            String::new()
        } else {
            format!("  [{}]", hit.item.tags.join(", "))
        };
        let scope = hit.item.scope.as_deref().unwrap_or("-");
        let updated = hit.item.updated.as_deref().unwrap_or("-");
        outln!(
            "{}\t{}{}\t{}\t{}",
            hit.item.path,
            hit.item.title,
            tags,
            scope,
            updated
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn run_get(args: &GetArgs) -> Result<ExitCode, CliError> {
    let root = root_of(&args.root);
    let path = kb::page_path(&args.path).map_err(|e| CliError::msg(e.to_string()))?;
    let raw = ops::read_page(&root, &path)
        .ok_or_else(|| CliError::msg(format!("knowledge page not found: {path}")))?;
    if args.json {
        let (front, body) = kb::front_matter(&raw);
        let value = serde_json::json!({
            "path": path,
            "title": kb::title_of(&raw, &path),
            "tags": front.tags,
            "scope": front.scope,
            "sources": front.sources,
            "updated": front.updated,
            "confidence": front.confidence,
            "body": body,
        });
        let json = serde_json::to_string_pretty(&value)
            .map_err(|e| CliError::msg(format!("failed to render json: {e}")))?;
        outln!("{json}");
    } else {
        // `front matter 付き`（ADR-0047 D3）。末尾の改行は 1 つにする。
        outln!("{}", raw.trim_end_matches('\n'));
    }
    Ok(ExitCode::SUCCESS)
}

fn read_body() -> Result<String, CliError> {
    let mut body = String::new();
    std::io::stdin()
        .read_to_string(&mut body)
        .map_err(|e| CliError::msg(format!("failed to read body from stdin: {e}")))?;
    Ok(body)
}

fn parse_confidence(raw: Option<&str>) -> Result<Option<Confidence>, CliError> {
    match raw {
        Some(raw) => Ok(Some(raw.parse::<Confidence>().map_err(CliError::msg)?)),
        None => Ok(None),
    }
}

/// CoS run の `record`（ADR 2026-10-07 cos-live-fixes D2）: 本文を標準入力から読み、
/// `POST /api/v1/knowledge/inbox` を `/cos/operations` で呼ぶ。KB の根には触らない。
/// ADR 2026-11-12-knowledge-usage-per-run D1: 数えるのは API の受け側（operation `knowledge.record`）で、
/// ここでは数えない（CoS が API を直接呼んでも同じ 1 か所で数える）。
pub(crate) fn run_record_cos(
    args: &RecordArgs,
    options: &super::cos_ops::Options,
    credential: &str,
) -> Result<ExitCode, CliError> {
    let body = read_body()?;
    let api = super::cron::ApiConfig::from_config(None, options.api_url.as_deref(), None)?;
    let value = record_via_cos(&api, args, body, options, credential)?;
    let operation = &value["operation"];
    let result = &operation["result"];
    if args.json {
        // `--json` の `id` は直書きと同じ候補 id（前置きの「出力の `id` を控える」がそのまま通る）。
        let mut out = result.as_object().cloned().unwrap_or_default();
        out.insert("operation".into(), operation.clone());
        let json = serde_json::to_string_pretty(&serde_json::Value::Object(out))
            .map_err(|e| CliError::msg(format!("failed to render json: {e}")))?;
        outln!("{json}");
    } else {
        outln!(
            "recorded {} → {}（operation {} {}。日次整理の検証を通ると正本に入ります）",
            result["path"].as_str().unwrap_or("-"),
            result["target"].as_str().unwrap_or("-"),
            operation["id"].as_str().unwrap_or("-"),
            operation["state"].as_str().unwrap_or("-"),
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// 既定の監査理由（`--reason` も `CELERIS_COS_REASON` も無いとき）。
const DEFAULT_RECORD_REASON: &str = "CoS records a knowledge candidate requested in the chat";

/// [`run_record_cos`] の本体（標準入力を読まない形。試験は偽 server に向ける）。
pub(crate) fn record_via_cos(
    api: &super::cron::ApiConfig,
    args: &RecordArgs,
    body: String,
    options: &super::cos_ops::Options,
    credential: &str,
) -> Result<serde_json::Value, CliError> {
    let confidence = parse_confidence(args.confidence.as_deref())?;
    let request = serde_json::json!({
        "title": args.title,
        "scope": args.scope,
        "body": body,
        "sources": args.sources,
        "tags": args.tags,
        "confidence": confidence,
        "path": args.path,
        "attachment_ids": args.attachment_ids,
    });
    let reason = options
        .reason
        .clone()
        .or_else(|| std::env::var("CELERIS_COS_REASON").ok())
        .filter(|r| !r.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_RECORD_REASON.to_string());
    // 同じ題名・本文の再送は同じ operation になる（`/cos/operations` の冪等性）。
    let key = options.idempotency_key.clone().unwrap_or_else(|| {
        format!(
            "knowledge-record-{:016x}",
            fnv1a(&[args.title.as_bytes(), b"\n", body.as_bytes()])
        )
    });
    let options = super::cos_ops::Options {
        reason: Some(reason),
        idempotency_key: Some(key),
        expected_revision: options.expected_revision.clone(),
        api_url: options.api_url.clone(),
        policy_version: options.policy_version.clone(),
    };
    super::cos_ops::send(
        api,
        "POST",
        "/api/v1/knowledge/inbox",
        request,
        &options,
        Some(credential),
    )
}

/// 64 bit FNV-1a（冪等キー用。版をまたいで同じ値になる）。
fn fnv1a(parts: &[&[u8]]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in parts.iter().flat_map(|p| p.iter()) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn run_record(args: &RecordArgs) -> Result<ExitCode, CliError> {
    if !args.attachment_ids.is_empty() {
        return Err(CliError::msg(
            "--attachment-id は CoS run（API 経由の record）でだけ使えます",
        ));
    }
    let root = root_of(&args.root);
    require_kb(&root)?;
    let confidence = parse_confidence(args.confidence.as_deref())?;
    let body = read_body()?;
    let request = RecordRequest {
        title: args.title.clone(),
        scope: args.scope.clone(),
        tags: args.tags.clone(),
        sources: args.sources.clone(),
        confidence,
        body,
        path: args.path.clone(),
        op: None,
    };
    match ops::record(&root, &request) {
        Ok(outcome) => {
            if args.json {
                let value = serde_json::json!({
                    "id": outcome.id,
                    "path": outcome.path,
                    "sha": outcome.sha,
                    "target": outcome.target,
                    "op": outcome.op.map(|o| o.as_str()),
                });
                let json = serde_json::to_string_pretty(&value)
                    .map_err(|e| CliError::msg(format!("failed to render json: {e}")))?;
                outln!("{json}");
            } else {
                // Phase K-1: 取り込み先（置き場のガードを通したもの）と、既にあるページへの追記かを出す。
                let how = match outcome.op {
                    Some(op) => format!("{} へ {op}", outcome.target),
                    None => outcome.target.clone(),
                };
                outln!(
                    "recorded {} → {how}（日次整理の検証を通ると正本に入ります）",
                    outcome.path
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        // ADR-0047 D4: 秘密は保存しない。何が当たったかを stderr に出して落とす。
        Err(e @ RecordError::Secret(_)) => Err(CliError::msg(e.to_string())),
        Err(e) => Err(CliError::msg(e.to_string())),
    }
}

fn require_kb(root: &Path) -> Result<(), CliError> {
    if ops::exists(root) {
        Ok(())
    } else {
        Err(CliError::msg(format!(
            "{} に知識ベースがありません（`celerisctl knowledge init` で用意する）",
            root.display()
        )))
    }
}

#[cfg(test)]
#[path = "knowledge_tests.rs"]
mod tests;
