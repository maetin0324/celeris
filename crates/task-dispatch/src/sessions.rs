//! ADR-0054 D1（Phase 67）: ノードごとの継続セッションの**決定的な判断**（純粋関数、I/O 無し）。
//!
//! 現役の行と前回以降の差分の読み出しは `Dispatcher::resolve_node_session`（`dispatcher/run_context.rs`）が行う。ここに
//! 置くのは、テストしやすい形の「続けるか、新しく作るか」の判断、前置きに出す差分・要約の行の組み立て、新規の行を
//! run の起動時に書く [`SessionOpen`]（ADR 2026-12-15-node-session-open-at-launch D1）。

use std::sync::Arc;

use task_core::{
    BudgetKind, Event, MessageRole, NodeSession, RunEnd, SqliteStore, StoreError, WorkUnitSession,
};
use task_worker::WorkerAdapter;
use time::OffsetDateTime;

pub mod cos_chat;

/// このアダプタだけが継続セッションを持てる（ADR-0054 D1）。他のアダプタ（`paperqa` /
/// `local-deep-research` / `langmem` 等）は resume の手段が無いので継続しない。
pub const SUPPORTED_ADAPTERS: [&str; 3] = ["claude-code", "codex", "acp"];

pub fn adapter_supports_sessions(adapter_id: &str) -> bool {
    SUPPORTED_ADAPTERS.contains(&adapter_id)
}

/// [`decide`] が返す判断。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAction {
    /// 現役セッションをそのまま続ける（`--resume` 等）。
    Resume,
    /// 新しいセッションを作る（理由付き）。
    Fresh(FreshReason),
}

/// 新しいセッションを作る理由。`NoActive` だけは「初回」で要約を前置きに乗せない
/// （それ以外は継続の断絶なので、ADR-0033 D4 の対話履歴の末尾 20 件を要約として前置きに入れる）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FreshReason {
    /// 現役セッションが無い（このノード・kind・project_id の最初の run）。
    NoActive,
    /// このセッションを持つアダプタが変わった（設定変更等）。
    AdapterChanged,
    /// アカウントプールが別のアカウントに倒れた（枯渇・cooldown）。
    AccountChanged,
    /// `approx_tokens`（run の usage の累計）が `rollover_tokens` を超えた。
    RolloverExceeded,
    /// ADR 2026-12-15-node-session-open-at-launch D2: 現役の行が run を 1 回も終えていない（`turns = 0`）。その会話が
    /// harness 側に在るとは限らない（作った run が process を起こす前に落ちた・旧い版が見送った pick で作った行）ので
    /// resume しない。
    NeverUsed,
    /// ADR-0054 Phase 67b 追記: 保存されている `session_id` がこのアダプタでは使えない形式
    /// （`claude-code` なのに UUID でない。本番で ULID を渡していた Phase 67 の事故の自己修復）。
    /// 壊れた行を retire し、新しく発行し直す。
    InvalidSessionId,
}

impl FreshReason {
    /// 要約（前回までの対話履歴の末尾）を前置きに乗せるべきか。初回だけは乗せない
    /// （継いでいる前のセッションが無いため）。
    pub fn needs_summary(self) -> bool {
        !matches!(self, FreshReason::NoActive)
    }
}

/// 決定的な判断（純粋関数）。`active` は今の現役セッション（無ければ `None`）。resume の拒否はここの入力に
/// しない: run の中で harness が拒否を報告した時点で sink（`EventSink::session_resume_failed`）が行を retire するので、
/// 次の判断では `active` が無い（ADR 2026-12-15-node-session-open-at-launch D3）。
pub fn decide(
    active: Option<&NodeSession>,
    adapter_id: &str,
    account: Option<&str>,
    rollover_tokens: u64,
) -> SessionAction {
    let Some(active) = active else {
        return SessionAction::Fresh(FreshReason::NoActive);
    };
    if active.adapter != adapter_id {
        return SessionAction::Fresh(FreshReason::AdapterChanged);
    }
    // ADR-0054 Phase 67b 追記: 本番の自己修復（P-67b-1）。`active.adapter == adapter_id` が確かめられた
    // 後なので、ここでは「このアダプタで使える形の id か」だけを見ればよい。
    if !session_id_is_valid_for_adapter(adapter_id, &active.session_id) {
        return SessionAction::Fresh(FreshReason::InvalidSessionId);
    }
    if active.account_id.as_deref() != account {
        return SessionAction::Fresh(FreshReason::AccountChanged);
    }
    if active.turns == 0 {
        return SessionAction::Fresh(FreshReason::NeverUsed);
    }
    if active.approx_tokens as u64 >= rollover_tokens {
        return SessionAction::Fresh(FreshReason::RolloverExceeded);
    }
    SessionAction::Resume
}

/// ADR 2026-12-15-node-session-open-at-launch D1: [`SessionAction::Fresh`] の決定で書く `node_sessions` の行。決めた時点
/// （reviewer の選択・run の文脈の組み立て）では書かず、その session を渡す run の process を起こす直前に
/// [`SessionOpen::apply`] で書く。決めた後に run を起こさない経路（review の見送り・決定的な条件の不合格・合格の再利用）
/// は行を残さない。
pub struct SessionOpen {
    store: Arc<SqliteStore>,
    row: NodeSession,
}

impl SessionOpen {
    pub fn new(store: Arc<SqliteStore>, row: NodeSession) -> Self {
        Self { store, row }
    }

    /// 同じ `(node_id, kind, project_id)` の現役の行を retire し、この行を現役にする（作成・最終使用の時刻は今）。
    pub fn apply(&self) -> Result<(), StoreError> {
        let now = OffsetDateTime::now_utc();
        let row = NodeSession {
            created_at: now,
            last_used_at: now,
            ..self.row.clone()
        };
        let (node, kind, project) = (&row.node_id, row.kind, row.project_id);
        self.store.node_session_retire(node, kind, project, now)?;
        self.store.node_session_create(&row)
    }
}

/// 継続セッションの決定（`Dispatcher::resolve_node_session` の戻り値）。対応しない adapter では全欄が空。
#[derive(Debug, Default)]
pub struct NodeSessionChoice {
    pub handle: Option<task_worker::protocol::SessionHandle>,
    /// 継続中なら前回以降の差分、新規で要約が要るときは前セッションの要約。どちらでもなければ空。
    pub diff: Vec<String>,
    /// 新規の決定なら、run の process を起こす直前に書く行（[`SessionOpen`]）。
    pub open: Option<SessionOpen>,
}

impl NodeSessionChoice {
    /// run が既に確定した呼び出し元（lease と WorkerStarted の後に文脈を組む CoS の対話 run）が、新規の行をその場で書いて
    /// handle と前置きの行を取り出す。
    pub fn opened(
        self,
    ) -> Result<(Option<task_worker::protocol::SessionHandle>, Vec<String>), StoreError> {
        self.open.as_ref().map(SessionOpen::apply).transpose()?;
        Ok((self.handle, self.diff))
    }
}

impl std::fmt::Debug for SessionOpen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionOpen")
            .field("row", &self.row)
            .finish()
    }
}

/// ADR-0054 D1: 継続中セッションの前置きに出す**差分**（前回の run 以降に起きたこと）。純粋関数:
/// 呼び出し側がストアから読んだ、時刻付きの生データを渡すだけ。`since`（前回の run の時刻。
/// `node_sessions.last_used_at`）より後のものだけを残し、種類ごとに 1 行ずつにする。
#[allow(clippy::too_many_arguments)]
pub fn diff_lines(
    new_messages: &[(OffsetDateTime, MessageRole, String)],
    finished_tasks: &[(OffsetDateTime, String)],
    approval_results: &[(OffsetDateTime, String)],
    new_projects: &[(OffsetDateTime, String)],
    since: OffsetDateTime,
) -> Vec<String> {
    let mut out = Vec::new();
    for (t, role, text) in new_messages {
        if *t > since {
            let who = match role {
                MessageRole::User => "人",
                MessageRole::Node => "あなた",
            };
            out.push(format!("{who}: {text}"));
        }
    }
    for (t, summary) in finished_tasks {
        if *t > since {
            out.push(format!("タスク終了: {summary}"));
        }
    }
    for (t, result) in approval_results {
        if *t > since {
            out.push(format!("認可: {result}"));
        }
    }
    for (t, project) in new_projects {
        if *t > since {
            out.push(format!("新しい案件: {project}"));
        }
    }
    out
}

/// ADR-0054 Phase 67b 追記: `session_id` がこのアダプタで使える形式か。`claude-code` は Claude Code
/// CLI 2.1.278 以降が `--session-id`/`--resume` に UUID しか受け付けないため UUID 形式を要求する
/// （本番で ULID（`01M323X6TJQSFEP0MKXABWVY78` のような）を渡していて全滅した事故の修正。
/// 2026-09-21 観測）。`codex`（スレッド id をアダプタ自身が報告する）・`acp`（エージェントが
/// 割り当てる id）は形式を問わない。
///
/// **Phase 67c 追記**: どのアダプタでも空文字は無効。`codex`/`acp` は celeris が id を先取りせず
/// `new_session_id` が空文字のまま `node_sessions` を作り、run の途中でアダプタが報告した id を
/// `EventSink::session_established` が上書きする（ADR-0054 D1）。その 1 回目の run が id を報告し損ねた
/// （JSON の形が想定と違う・run が id を返す前に失敗した、等）まま `retired_at` が付かずに残ると、次の
/// run が空文字の `session_id` を「現役セッション」として `resume` してしまう
/// （`codex exec resume ""` / ACP の `sessionId: ""`）。空文字は「まだ確定していない」印として扱い、
/// 他の形式チェックと同じ自己修復経路（`FreshReason::InvalidSessionId`）に乗せて retire し、次の run は
/// 新規セッション（要約付き）として仕切り直す。
pub fn session_id_is_valid_for_adapter(adapter_id: &str, session_id: &str) -> bool {
    if session_id.is_empty() {
        return false;
    }
    if adapter_id == "claude-code" {
        task_worker::provider::is_valid_uuid(session_id)
    } else {
        true
    }
}

/// [`stored_session_fresh_reason`] が返す、保存 session を続けずに新しく作る理由
/// （ADR 2026-11-13-continuation-resume-shared-inputs D1）。呼び出し元が自分の理由の enum に写す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoredSessionFreshReason {
    /// 保存された id がこの adapter では使えない（[`session_id_is_valid_for_adapter`]）。
    InvalidId,
    /// 前回の run で harness が context の枯渇を報告した。
    ContextExhausted,
    /// 測った token が `[sessions] rollover_tokens` に達した。
    TokenRollover,
}

/// [`stored_session_fresh_reason`] の入力。照合 key・前回の拒否・cache の有無・cwd は含めない
/// （照合の順が呼び出し元ごとに違うので、各関数に残す。ADR 2026-11-13-continuation-resume-shared-inputs D2）。
#[derive(Debug, Clone, Copy)]
pub struct StoredSessionFacts<'a> {
    /// 保存 session を続ける adapter（呼び出し元が照合 key で一致を確かめた後の値）。
    pub adapter: &'a str,
    pub session_id: &'a str,
    pub context_exhausted: bool,
    /// 呼び出し元が自分の測り方で測った token（task・WU は `approx_tokens`、CoS chat は `rollover_measure`）。
    pub measured_tokens: u64,
    pub rollover_tokens: u64,
}

/// 保存 session の id・context・token の照合（ADR 2026-11-13-continuation-resume-shared-inputs D1。純粋関数）。
/// 順は id → context → token。`None` なら Resume してよい。task・WU（[`decide_continuation`]）と
/// CoS chat（[`cos_chat::decide_cos_chat_session`]）がこれを呼ぶ。
pub fn stored_session_fresh_reason(f: &StoredSessionFacts<'_>) -> Option<StoredSessionFreshReason> {
    if !session_id_is_valid_for_adapter(f.adapter, f.session_id) {
        return Some(StoredSessionFreshReason::InvalidId);
    }
    if f.context_exhausted {
        return Some(StoredSessionFreshReason::ContextExhausted);
    }
    if f.measured_tokens >= f.rollover_tokens {
        return Some(StoredSessionFreshReason::TokenRollover);
    }
    None
}

/// ADR-0054 Phase 67b 追記: このアダプタでこれから使うセッション id を決める（純粋関数）。
/// `claude-code` は celeris が前もって固定する（`--session-id`）ので、Claude Code CLI が要求する
/// UUID 形式で発行する。`codex`/`acp` はアダプタ自身が run の途中で初めて確定させるので、確定するまでは
/// 空文字のまま（`EventSink::session_established` が後で上書きする。Phase 67 のまま変更なし）。
pub fn new_session_id(adapter_id: &str) -> String {
    if matches!(adapter_id, "claude-code" | "claude_code") {
        random_uuid_v4()
    } else {
        String::new()
    }
}

/// `uuid` crate は Cargo.lock に無い（`ulid` は既に全クレートが使っている）ので、`ulid::Ulid::new()` の
/// 128 bit 乱数源をそのまま UUID v4 として組み立てる。ULID のタイムスタンプ構造には意味を持たせず、
/// ただの 128 bit 値として扱い、RFC 4122 が定める version（4 bit）/variant（2 bit）だけを上書きする。
fn random_uuid_v4() -> String {
    let mut b = ulid::Ulid::new().to_bytes();
    b[6] = (b[6] & 0x0f) | 0x40; // version 4
    b[8] = (b[8] & 0x3f) | 0x80; // variant 10xxxxxx（RFC 4122）
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15],
    )
}

/// ADR-0033 D4 / ADR-0054 D1: 新しいセッションを継ぐときの「これまでの要約」（対話履歴の末尾
/// `limit` 件。既定 20）。純粋関数。
pub fn summary_lines(history: &[(MessageRole, String)], limit: usize) -> Vec<String> {
    let start = history.len().saturating_sub(limit);
    history[start..]
        .iter()
        .map(|(role, text)| {
            let who = match role {
                MessageRole::User => "人",
                MessageRole::Node => "あなた",
            };
            format!("{who}: {text}")
        })
        .collect()
}

// ---- ADR-0140 D1: execute continuation の同一 session resume と checkpoint fallback ----

/// continuation の resume を対象にするアダプタ（ADR-0140 D1 #5。codex / acp は対象外）。
pub const CONTINUATION_ADAPTER: &str = "claude-code";

/// [`decide_continuation`] に渡す run の役割。reviewer の run は dispatcher の別経路（`review_spawn.rs`）で
/// 起きるのでここに来ないが、判断表 #1 を純粋関数として固定するために持つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinuationRole {
    Worker,
    Planner,
    Reviewer,
}

/// continuation の run を新しい session で起こす理由（ADR-0140 D1 の「fallback 理由（記録値）」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinuationFreshReason {
    RoleFresh,
    IndependentWu,
    NotContinuation,
    FreshRequested,
    AdapterUnsupported,
    AdapterChanged,
    AccountChanged,
    SurfaceUnsupported,
    SessionMissing,
    ContextRollover,
    ResumeRejected,
}

impl ContinuationFreshReason {
    /// 記録値（ADR-0140 D1 の表の 3 列目）。
    pub fn as_str(self) -> &'static str {
        match self {
            ContinuationFreshReason::RoleFresh => "role_fresh",
            ContinuationFreshReason::IndependentWu => "independent_wu",
            ContinuationFreshReason::NotContinuation => "not_continuation",
            ContinuationFreshReason::FreshRequested => "fresh_requested",
            ContinuationFreshReason::AdapterUnsupported => "adapter_unsupported",
            ContinuationFreshReason::AdapterChanged => "adapter_changed",
            ContinuationFreshReason::AccountChanged => "account_changed",
            ContinuationFreshReason::SurfaceUnsupported => "surface_unsupported",
            ContinuationFreshReason::SessionMissing => "session_missing",
            ContinuationFreshReason::ContextRollover => "context_rollover",
            ContinuationFreshReason::ResumeRejected => "resume_rejected",
        }
    }

    /// 新しい session を `--session-id` で作って次の continuation に備えるか。役割・設定・アダプタ・
    /// 実行面が resume の対象外なら作らない（従来どおり session を残さない `--no-session-persistence`）。
    pub fn starts_session(self) -> bool {
        !matches!(
            self,
            ContinuationFreshReason::RoleFresh
                | ContinuationFreshReason::FreshRequested
                | ContinuationFreshReason::AdapterUnsupported
                | ContinuationFreshReason::SurfaceUnsupported
        )
    }
}

/// [`decide_continuation`] の判断。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinuationDecision {
    /// 保存された session を `--resume` で続ける。
    Resume,
    /// 新しい session（または session 無し）で起こし、前置きに checkpoint を入れる。
    /// `retire` は保存された現役 session を引退させるか。
    Fresh {
        reason: ContinuationFreshReason,
        retire: bool,
    },
}

/// [`decide_continuation`] の入力（dispatcher がストア・events・設定から集める。ここは I/O 無し）。
#[derive(Debug, Clone, Copy)]
pub struct ContinuationFacts<'a> {
    pub role: ContinuationRole,
    /// この run の WU（`work_units.id`）。
    pub work_unit_id: Option<&'a str>,
    /// この WU の直前の run の終わり方（WU の最初の run なら `None`）。
    pub previous_end: Option<RunEnd>,
    /// 直前の run が保存 session の resume を拒否された（`EventSink::session_resume_failed`）。
    pub previous_resume_rejected: bool,
    /// 直前の run が人のコメントの割り込み（ADR-0044 D2）で止まった。ADR-0140 付記（2026-10-04、
    /// comment-resume）: 予算切れ・yield と同じく continuable として扱う（`previous_end` は `Cancelled` 等）。
    pub previous_comment_interrupt: bool,
    /// 設定（`[sessions] continuation_resume = false`）で明示的に fresh context を求められた。
    pub fresh_requested: bool,
    pub adapter: &'a str,
    pub account: Option<&'a str>,
    pub provider: Option<&'a str>,
    /// この run の cwd（WU の worktree）。
    pub cwd: Option<&'a str>,
    /// container 実行（ADR-0043 D3。config dir が読み取り専用で session を残せない）。
    pub container: bool,
    /// `(task_id, work_unit_id)` の現役 session（adapter・account を問わない。`work_unit_session_current`）。
    pub stored: Option<&'a WorkUnitSession>,
    pub rollover_tokens: u64,
}

/// ADR-0140 D1 の判断表を上から順に見る（純粋関数。LLM は使わない）。#5（adapter）と #8 の container は
/// #1 の直後に見る（session を作らない run を、WU の最初の run・continuation でない run より先に除く）。
pub fn decide_continuation(f: &ContinuationFacts<'_>) -> ContinuationDecision {
    use ContinuationFreshReason as R;
    let fresh = |reason: R| ContinuationDecision::Fresh {
        reason,
        retire: f.stored.is_some(),
    };
    // #1: planner・reviewer は常に fresh（WU の継続 session に触れない）。
    if f.role != ContinuationRole::Worker {
        return ContinuationDecision::Fresh {
            reason: R::RoleFresh,
            retire: false,
        };
    }
    // #5・#8（container）: session を作れない・続けられない run は、WU の最初の run や continuation で
    // ない run でも session を作らない（従来どおり `--no-session-persistence`）。container は config dir が
    // read-only mount で session を残せない（ADR-0140 D3）。この WU の保存 session は使えないので引退させ、
    // 別 WU の session には触れない。
    let surface_fixed = if f.adapter != CONTINUATION_ADAPTER {
        Some(R::AdapterUnsupported)
    } else if f.container {
        Some(R::SurfaceUnsupported)
    } else {
        None
    };
    if let Some(reason) = surface_fixed {
        return ContinuationDecision::Fresh {
            reason,
            retire: f
                .stored
                .is_some_and(|s| s.work_unit_id.as_deref() == f.work_unit_id),
        };
    }
    // #2: 別 WU の session は引き継がない（触れもしない）。
    if f.stored
        .is_some_and(|s| s.work_unit_id.as_deref() != f.work_unit_id)
    {
        return ContinuationDecision::Fresh {
            reason: R::IndependentWu,
            retire: false,
        };
    }
    // #2: WU の最初の run。
    let Some(previous_end) = f.previous_end else {
        return fresh(R::IndependentWu);
    };
    // 拒否された resume のやり直し（D1 の表の下の注記）: checkpoint 前置きの fresh。
    if f.previous_resume_rejected {
        return fresh(R::ResumeRejected);
    }
    // #3: 直前が予算切れ・yield・wait 明け・人のコメントの割り込み（付記 comment-resume）でなければ
    // continuation ではない。
    if !(previous_end.is_continuable()
        || previous_end == RunEnd::Waiting
        || f.previous_comment_interrupt)
    {
        return fresh(R::NotContinuation);
    }
    // #4
    if f.fresh_requested {
        return fresh(R::FreshRequested);
    }
    // #9: daemon の restart 後に行が無い等。
    let Some(stored) = f.stored else {
        return fresh(R::SessionMissing);
    };
    // #6
    if stored.adapter != f.adapter {
        return fresh(R::AdapterChanged);
    }
    // #7: 別 account・別 provider の session は使わない（account isolation、ADR-0140 D3）。
    if stored.account_id.as_deref() != f.account || stored.provider.as_deref() != f.provider {
        return fresh(R::AccountChanged);
    }
    // #8: cwd が前回と違う。
    if stored.cwd.as_deref() != f.cwd {
        return fresh(R::SurfaceUnsupported);
    }
    // #9（壊れた id。claude-code は UUID 必須。ADR-0054 Phase 67b）と #10（context の枯渇・token の上限）は
    // CoS chat と共有の照合（ADR 2026-11-13-continuation-resume-shared-inputs）。
    let shared = stored_session_fresh_reason(&StoredSessionFacts {
        adapter: f.adapter,
        session_id: &stored.session_id,
        context_exhausted: previous_end
            == (RunEnd::BudgetExhausted {
                kind: BudgetKind::Context,
            }),
        measured_tokens: stored.approx_tokens.max(0) as u64,
        rollover_tokens: f.rollover_tokens,
    });
    match shared {
        Some(StoredSessionFreshReason::InvalidId) => fresh(R::SessionMissing),
        Some(
            StoredSessionFreshReason::ContextExhausted | StoredSessionFreshReason::TokenRollover,
        ) => fresh(R::ContextRollover),
        // #11
        None => ContinuationDecision::Resume,
    }
}

/// ADR 2026-11-15-research-adapter-deadline D2: run の adapter（`WorkerStarted.adapter`）が checkpoint から続けられるか。
/// 性質の正本は `WorkerAdapter::continues_from_checkpoint` で、`adapters` は宣言された harness の adapter（dispatcher が
/// `RoutingRuntime::harness_adapters` を渡す）。同じ id の adapter は同じ型で、性質も同じ。記録が無い run・宣言に同じ id の
/// adapter が無い run は、続けられると確かめられないので `false`（continuation ではなく最初からのやり直しにする）。
/// `SUPPORTED_ADAPTERS`（継続 session）とは別の性質で、session を持てる adapter は checkpoint からも続けられるが逆は成り立たない。
pub fn run_continues_from_checkpoint<'a>(
    adapters: impl IntoIterator<Item = &'a dyn WorkerAdapter>,
    events: &[(u64, Event)],
    run_id: &str,
) -> bool {
    let Some(adapter_id) = events.iter().rev().find_map(|(_, e)| match e {
        Event::WorkerStarted {
            run_id: started,
            adapter,
            ..
        } if started == run_id => Some(adapter.as_str()),
        _ => None,
    }) else {
        return false;
    };
    adapters
        .into_iter()
        .find(|adapter| adapter.id() == adapter_id)
        .is_some_and(|adapter| adapter.continues_from_checkpoint())
}

#[cfg(test)]
mod tests;
