//! ローカルの作業場所をタスクごとの `git worktree` にする（ADR-0041 D1）。
//!
//! ADR-0019 がリモート（`sync = "worktree"`）に対して決めたことを、ローカルにも同じ形で持ち込む。
//! 実機の問題: 案件の作業場所 `local: ~/workspace/agent-platform` を全タスクが同じ作業ツリーで共有すると、
//! 並列の実装者が別のブランチを `checkout` して互いの未コミット変更を壊す（人も同じチェックアウトで作業している）。
//!
//! ここがやること（`git` を起こすだけ。LLM も判断も無い）:
//!
//! - `path` が git リポジトリか（`git -C <path> rev-parse --git-dir`）
//! - base を決める（`main` / 本番の `current` / `HEAD`。ADR-0041 D1 の決定的な規則）
//! - `git -C <path> worktree add -b <branch_prefix><task_id> <dir> <base>`（再試行では作り直さず使い回す）
//! - 終端で `git status --porcelain` が空なら `git -C <path> worktree remove <dir>`
//!
//! **celeris はコミットしない**（ADR-0019 D2）。ブランチも消さない。元のリポジトリの作業ツリーには触らない
//! （ADR-0019 D3）。

use std::path::{Path, PathBuf};
use std::time::Duration;

use task_ops::changes::{self, CmdOutput};

use crate::workspace::WorkspaceError;

/// worktree の親（`<root>/<task_id>`。`<root>` は `WorkspaceRoots::task_root`）の下に切る作業ツリーの名前。
pub const WORKTREE_DIR_NAME: &str = "tree";

/// ローカルの worktree のブランチ接頭辞の既定（ADR-0042 D3 でこの基盤の名前 Celeris に合わせた。
/// Phase 49 までは ADR-0019 のクラスタ側と同じ旧名だった）。`[workspace] worktree_branch_prefix` で変えられる。
/// **クラスタ側**（ADR-0019 の `WorktreeSettings::branch_prefix`）も ADR-0045 D1 の全面改名で `celeris/` に
/// 揃えた。クラスタに残っている旧名のブランチと worktree ディレクトリは使われなくなるだけで、celeris は消さない。
pub const DEFAULT_BRANCH_PREFIX: &str = "celeris/";

/// `git worktree add` の直列化に使う錠（task の `<root>` 直下。元のリポジトリには置かない）。
const LOCK_FILE: &str = ".celeris-worktree.lock";

/// base をどこから取ったか（前置きに書く。ADR-0041 D1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseKind {
    /// リポジトリの `main`。
    Main,
    /// 本番の `current` リリースの sha（`main` がまだ本番に追いついていない）。
    Current,
    /// `main` が無いリポジトリの `HEAD`。
    Head,
    /// ADR-0079 D6（Phase R1c）: 木の子 task の基点（親の段階の基点、または同じ段階の依存先の HEAD。
    /// `Task.tree.base_commit`）。子の成果は親のブランチに取り込まれ、main とは比べない。
    Parent,
}

impl BaseKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BaseKind::Main => "main",
            BaseKind::Current => "current",
            BaseKind::Head => "head",
            BaseKind::Parent => "parent",
        }
    }
}

/// 切り出す base（全長の sha と、その出どころ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseRef {
    pub kind: BaseKind,
    pub sha: String,
}

impl BaseRef {
    /// 前置きに出す短縮 sha（12 桁）。
    pub fn sha12(&self) -> String {
        self.sha.chars().take(12).collect()
    }
}

/// 1 タスク分の worktree（ディスパッチャが dispatch のたびに組み立てる。純粋なデータ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalWorktree {
    /// 元のリポジトリ（`WorkspaceSpec::Local.path`）。ここには書かない。
    pub repo: PathBuf,
    /// celeris が持つタスクのディレクトリ（`<root>/<task_id>`。呼び出し側が `WorkspaceRoots` で解く）。`runs/` `inputs/` `artifacts/` はここ。
    pub task_dir: PathBuf,
    /// 作業ツリー（`<task_dir>/tree`）。ワーカーのカレントディレクトリになる。
    pub dir: PathBuf,
    /// ブランチ（`<branch_prefix><task_id>`）。celeris は作るだけで、消さない。
    pub branch: String,
    /// 切り出した base。
    pub base: BaseRef,
}

impl LocalWorktree {
    /// `git worktree add`（既にあれば使い回す。ADR-0041 D1 の「再試行では作り直さない」）。
    ///
    /// - 作業ツリーがある（`<dir>/.git` がある）→ 何もしない
    /// - ブランチだけある（前の run で作って worktree を消した）→ `worktree add <dir> <branch>`
    /// - どちらも無い → `worktree add -b <branch> <dir> <base>`
    pub async fn ensure(&self) -> Result<(), WorkspaceError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.ensure_blocking())
            .await
            .map_err(|e| WorkspaceError::Io(std::io::Error::other(format!("worktree task: {e}"))))?
    }

    /// `ensure` の同期版（ADR-0074 D1.2: daemon が WU の worktree を dispatch の時点で切るのに使う）。
    ///
    /// Phase R6-3: 作業ツリーを作った後（使い回すときも）、`.gitmodules` があり未初期化の submodule が
    /// あれば `git submodule update --init --recursive` する（`init_submodules`）。
    pub fn ensure_blocking(&self) -> Result<(), WorkspaceError> {
        self.ensure_tree_blocking()?;
        init_submodules(&self.dir)?;
        Ok(())
    }

    fn ensure_tree_blocking(&self) -> Result<(), WorkspaceError> {
        std::fs::create_dir_all(&self.task_dir)?;
        if self.dir.join(".git").exists() {
            return Ok(());
        }
        // 同じリポジトリに複数のタスクが同時に worktree を作ることがある（`max_concurrency > 1`）。
        // git の worktree 管理はリポジトリで共有なので、celeris 側の錠で直列化する。
        let _lock = WorktreeLock::acquire(self.task_dir.parent().unwrap_or(&self.task_dir));
        // 手で消された作業ツリーの登録が残っていると `worktree add` が「既に登録済み」で失敗する。
        let _ = git(&self.repo, &["worktree", "prune"]);
        if self.dir.join(".git").exists() {
            return Ok(());
        }
        let dir = self.dir.to_string_lossy().into_owned();
        // ブランチの有無が分からない（git が答えない）ときは作らない（`-b` で作り直すか既存を使うかを決められない）。
        let out = match branch_exists(&self.repo, &self.branch) {
            Some(true) => git(&self.repo, &["worktree", "add", &dir, &self.branch]),
            Some(false) => git(
                &self.repo,
                &["worktree", "add", "-b", &self.branch, &dir, &self.base.sha],
            ),
            None => {
                return Err(WorkspaceError::Remote(format!(
                    "cannot tell whether the branch {} exists in {}: git gave no answer (ADR 2026-12-13-tick-git-nfs-stall §23)",
                    self.branch,
                    self.repo.display()
                )));
            }
        };
        match out {
            Some(o) if o.ok => Ok(()),
            Some(o) if o.timed_out => Err(WorkspaceError::Remote(format!(
                "cannot create the git worktree {} of {}: git timed out after {} s (ADR 2026-12-13-tick-git-nfs-stall §19)",
                dir,
                self.repo.display(),
                changes::GIT_WRITE_TIMEOUT.as_secs()
            ))),
            Some(o) => Err(WorkspaceError::Remote(format!(
                "cannot create the git worktree {} of {} (exit {:?}): {}",
                dir,
                self.repo.display(),
                o.code,
                o.stderr.trim()
            ))),
            None => Err(WorkspaceError::Remote(format!(
                "cannot run git for the worktree of {}",
                self.repo.display()
            ))),
        }
    }

    /// ADR-0043 D2 の**中止（cancel）**の後片付け: 未コミットの変更があっても worktree を消し、
    /// **ブランチも消す**（`git branch -D`）。人が「このタスクは中止」と決めたときだけ呼ぶ。
    /// 終端（`done` / `failed`）では呼ばない（差分を見るために残す）。
    pub fn remove_with_branch(&self) -> CleanupOutcome {
        let existed = self.dir.exists();
        let dir = self.dir.to_string_lossy().into_owned();
        if existed {
            // `--force` は未コミットの変更ごと消す（cancel は人の指示）。
            let removed =
                git(&self.repo, &["worktree", "remove", "--force", &dir]).is_some_and(|o| o.ok);
            if !removed {
                // 登録が壊れている（人が手で消した等）なら prune してからディレクトリを落とす。
                let _ = git(&self.repo, &["worktree", "prune"]);
                if self.dir.exists() && std::fs::remove_dir_all(&self.dir).is_err() {
                    return CleanupOutcome::Unknown;
                }
                let _ = git(&self.repo, &["worktree", "prune"]);
            }
        }
        // ブランチは worktree が無くなってからでないと消せない。有無が分からなければ残す（不明。次の片付けでやり直す）。
        let Some(had_branch) = branch_exists(&self.repo, &self.branch) else {
            return CleanupOutcome::Unknown;
        };
        if had_branch && !git(&self.repo, &["branch", "-D", &self.branch]).is_some_and(|o| o.ok) {
            return CleanupOutcome::Unknown;
        }
        if existed || had_branch {
            CleanupOutcome::Removed
        } else {
            CleanupOutcome::AlreadyGone
        }
    }
}

/// Phase R7-4: `init_submodules` の結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubmoduleInit {
    /// 初期化後に初期化済みの submodule の数（`submodule status --recursive` の行頭が `-` でない行）。
    pub initialised: usize,
    /// 初期化できなかった submodule（`.gitmodules` の path と、stderr の要点の 1 行）。準備は止めない。
    pub failed: Vec<(String, String)>,
}

/// Phase R6-3 / R7-4（ADR-0019 付記）: 作業ツリー `dir` に `.gitmodules` があり、未初期化の submodule
/// （`git submodule status --recursive` の行頭が `-`）があれば、`.gitmodules` の path ごとに
/// `git submodule update --init --recursive -- <path>` する（**1 つずつ・best-effort**。1 つの失敗で
/// 残りを止めない）。初期化したら `Some(SubmoduleInit)` を返す（成功の数を tracing の info、失敗を
/// 1 つずつ tracing の warn に出す）。`.gitmodules` が無い・全部初期化済みなら `None`（冪等）。
/// `Err` は `git submodule status` 自体が動かない（git が無い・worktree が使えない）ときだけ。
pub fn init_submodules(dir: &Path) -> Result<Option<SubmoduleInit>, WorkspaceError> {
    init_submodules_with(dir, &[])
}

/// `init_submodules` の本体。`git_config` は `git -c` の前置き（テストでローカルパスの submodule を許すのに使う）。
fn init_submodules_with(
    dir: &Path,
    git_config: &[&str],
) -> Result<Option<SubmoduleInit>, WorkspaceError> {
    if !dir.join(".gitmodules").is_file() {
        return Ok(None);
    }
    let status = match git(dir, &["submodule", "status", "--recursive"]) {
        Some(o) if o.ok => o,
        other => {
            let detail = match other {
                Some(o) => format!("exit {:?}: {}", o.code, o.stderr.trim()),
                None => "cannot run git".to_string(),
            };
            return Err(WorkspaceError::Remote(format!(
                "cannot run the git submodule step in the worktree {} (git submodule status, {detail})",
                dir.display()
            )));
        }
    };
    if !status.stdout.lines().any(|l| l.starts_with('-')) {
        return Ok(None);
    }
    let paths: Vec<String> = git(
        dir,
        &[
            "config",
            "-f",
            ".gitmodules",
            "--get-regexp",
            r"^submodule\..*\.path$",
        ],
    )
    .filter(|o| o.ok)
    .map(|o| {
        o.stdout
            .lines()
            .filter_map(|l| l.split_once(' ').map(|(_, p)| p.to_string()))
            .filter(|p| !p.is_empty())
            .collect()
    })
    .unwrap_or_default();
    let mut failed = Vec::new();
    for path in &paths {
        let mut update: Vec<&str> = git_config.to_vec();
        update.extend(["submodule", "update", "--init", "--recursive", "--", path]);
        match git(dir, &update) {
            Some(o) if o.ok => {}
            other => {
                let why = match other {
                    Some(o) => first_error_line(&o.stderr),
                    None => "cannot run git".to_string(),
                };
                tracing::warn!(worktree = %dir.display(), submodule = %path, error = %why, "a git submodule could not be initialised (R7-4, best-effort)");
                failed.push((path.clone(), why));
            }
        }
    }
    let initialised = git(dir, &["submodule", "status", "--recursive"])
        .filter(|o| o.ok)
        .map(|o| {
            o.stdout
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.starts_with('-'))
                // 失敗した submodule は clone だけ済んで `-` でない行になることがあるので数えない。
                .filter(|l| {
                    let p = l
                        .get(1..)
                        .and_then(|r| r.split_once(' '))
                        .map_or("", |(_, p)| p);
                    !failed.iter().any(|(f, _)| {
                        p == f || p.starts_with(&format!("{f} ")) || p.starts_with(&format!("{f}/"))
                    })
                })
                .count()
        })
        .unwrap_or(0);
    tracing::info!(worktree = %dir.display(), submodules = initialised, "initialised {initialised} submodules in {} (R6-3)", dir.display());
    Ok(Some(SubmoduleInit {
        initialised,
        failed,
    }))
}

/// git の stderr の要点の 1 行（`fatal:` / `error:` の最初の行。無ければ最初の空でない行）。
/// `Cloning into ...` は要点ではないので、`fatal:` を優先する。
fn first_error_line(stderr: &str) -> String {
    let lines = || stderr.lines().map(str::trim).filter(|l| !l.is_empty());
    lines()
        .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
        .or_else(|| lines().next())
        .unwrap_or("unknown error")
        .to_string()
}

/// worktree の後片付け（`LocalWorktree::remove_with_branch`・`task_repos` の後片付け）の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupOutcome {
    /// 消した（クリーンだった）。
    Removed,
    /// 未コミットの変更が残っているので残した。
    Dirty,
    /// もう無い（人が消した・作られなかった）。
    AlreadyGone,
    /// git が動かせなかった。残す。
    Unknown,
}

/// ADR-0074 Phase F5-fix4: `dir` が git の作業ツリーの**最上位**なら、そこで `git commit` / `git merge`
/// するのに書き込みが要る git の管理領域を返す（`git rev-parse --absolute-git-dir` と
/// `--git-common-dir`。重複は 1 つにまとめる。通常のリポジトリなら `<dir>/.git` 1 つ、worktree なら
/// `<登録元>/.git/worktrees/<name>` と `<登録元>/.git` の 2 つ）。
///
/// sandbox 付きのアダプタ（codex の `workspace-write`）は cwd の外に書けないので、worktree の
/// `ORIG_HEAD`・index・refs・objects が read-only になる（本番障害 01M3JXB3DHVBWKWKPW04DTG6SJ）。
/// その書き込み先を明示的に足すための材料。決定的（`git` を起こすだけ。LLM は使わない）。
///
/// 次のときは空（何も足さない）: `dir` が無い・git でない・git が起動できない・`dir` が作業ツリーの
/// 最上位でない（上位のディレクトリのリポジトリ ― 例えばホームのドットファイル ― の `.git` を
/// たまたま拾って広げない）・git が上限（読み取りの `changes::GIT_TIMEOUT` 30 s）までに答えない。呼び出し元の環境の
/// `GIT_DIR` などには引きずられない（`changes::git_with_env` が消す。ADR 2026-12-13-tick-git-nfs-stall §23）。
pub fn git_admin_dirs(dir: &Path) -> Vec<PathBuf> {
    git_admin_dirs_within(dir, changes::GIT_TIMEOUT)
}

/// [`git_admin_dirs`] の本体（上限を受ける。試験は短い上限で打ち切りを確かめる）。
fn git_admin_dirs_within(dir: &Path, timeout: Duration) -> Vec<PathBuf> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let args = [
        "rev-parse",
        "--path-format=absolute",
        "--show-toplevel",
        "--absolute-git-dir",
        "--git-common-dir",
    ];
    let out = match git_within(dir, &args, timeout) {
        Some(out) if out.ok => out,
        Some(out) if out.timed_out => {
            tracing::warn!(dir = %dir.display(), timeout_secs = timeout.as_secs(), "git admin dirs: git timed out; adding none");
            return Vec::new();
        }
        _ => return Vec::new(),
    };
    let stdout = out.stdout;
    let mut lines = stdout.lines().map(str::trim).filter(|l| !l.is_empty());
    let (Some(toplevel), Some(git_dir), Some(common_dir)) =
        (lines.next(), lines.next(), lines.next())
    else {
        return Vec::new();
    };
    let is_toplevel = match (std::fs::canonicalize(toplevel), std::fs::canonicalize(dir)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if !is_toplevel {
        return Vec::new();
    }
    let mut dirs: Vec<PathBuf> = Vec::with_capacity(2);
    for candidate in [git_dir, common_dir] {
        let path = PathBuf::from(candidate);
        if !path.is_absolute() || !path.is_dir() {
            continue;
        }
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if !dirs.contains(&path) {
            dirs.push(path);
        }
    }
    dirs
}

/// ADR-0041 D1 の base の規則（決定的）:
///
/// 1. `main` があればその sha。無ければ `HEAD`。
/// 2. ただし本番の `current` リリースの sha が分かり、それが `main` の**子孫**（`main` が本番に
///    追いついていない）なら、`current` の sha。本番より古いコードから分岐させない。
///
/// commit が 1 つも無いリポジトリでは `None`（worktree を切れない → 従来どおりの共有に倒す）。
/// git が答えない（不明）ときも `None` になる。dispatcher は不明を区別する [`probe_base`] を使う。
pub fn resolve_base(repo: &Path, current_sha: Option<&str>) -> Option<BaseRef> {
    probe_base(repo, current_sha, None, None).ok().flatten()
}

/// probe の読み（上限は読み取りの `changes::GIT_TIMEOUT` 30 s）。
fn probe_read(repo: &Path, args: &[&str]) -> Result<CmdOutput, String> {
    probe_answer(args, git_within(repo, args, changes::GIT_TIMEOUT))
}

/// probe の読みの結果を、答え（git が exit code を返した。失敗の code も呼び出し元が読む）と「答え無し」（`Err`）に分ける。
/// 打ち切り（`timed_out`。SIGKILL でも終わらず切り離した git を含む）・起動の失敗・exit code の無い終わり（signal）は答え無し。
fn probe_answer(args: &[&str], out: Option<CmdOutput>) -> Result<CmdOutput, String> {
    let out = out.ok_or_else(|| format!("git {args:?}: spawn failed"))?;
    if out.timed_out {
        return Err(format!("git {args:?}: no answer (timed out)"));
    }
    if out.code.is_none() {
        return Err(format!("git {args:?}: no answer (no exit code)"));
    }
    Ok(out)
}

fn probe_revision(repo: &Path, reference: &str) -> Result<Option<String>, String> {
    let out = probe_read(repo, &["rev-parse", "--verify", "--quiet", reference])?;
    match out.code {
        Some(0) => Ok(Some(out.stdout.trim().into())),
        // --quiet uses 1 for a missing revision, but also for an object it cannot read.
        Some(1) => Ok(None),
        _ => Err(out.stderr),
    }
}

/// A ref's sha. `Ok(None)` only when `show-ref --exists` proves the ref is absent (exit 2):
/// `rev-parse --quiet` also exits 1 when a loose ref is unreadable (EACCES, EIO) or broken.
fn probe_ref(repo: &Path, name: &str) -> Result<Option<String>, String> {
    if let Some(sha) = probe_revision(repo, name)? {
        return Ok(Some(sha));
    }
    let out = probe_read(repo, &["show-ref", "--exists", name])?;
    match out.code {
        Some(2) => Ok(None),
        _ => Err(format!("{name} is not readable: {}", out.stderr.trim())),
    }
}

/// HEAD's commit. `Ok(None)` only for an unborn branch (HEAD names a ref proven absent).
fn probe_head(repo: &Path) -> Result<Option<String>, String> {
    let out = probe_read(repo, &["symbolic-ref", "--quiet", "HEAD"])?;
    match out.code {
        Some(0) => probe_ref(repo, out.stdout.trim()),
        Some(1) => probe_ref(repo, "HEAD"), // A detached HEAD.
        _ => Err(out.stderr),
    }
}

/// Resolve a worktree's base with the ADR-0041 / ADR-0079 rules.
/// `Ok(None)` means a non-git directory or an unborn repository; `Err` means unknown.
/// Call only on a blocking worker, never on the dispatcher tick.
pub fn probe_base(
    repo: &Path,
    current_sha: Option<&str>,
    parent_branch: Option<&str>,
    child_base: Option<&str>,
) -> Result<Option<BaseRef>, String> {
    if !repo.is_dir() {
        return Ok(None);
    }
    let is_git = probe_read(repo, &["rev-parse", "--git-dir"])?;
    if !is_git.ok {
        // A missing .git is a plain directory; IO failures in a registered checkout are unknown.
        return if is_git.stderr.contains("not a git repository") {
            Ok(None)
        } else {
            Err(is_git.stderr)
        };
    }
    if let Some(parent) = parent_branch {
        let child = child_base
            .map(|sha| probe_revision(repo, &format!("{sha}^{{commit}}")))
            .transpose()?
            .flatten();
        let sha = match child {
            Some(sha) => Some(sha),
            None => probe_ref(repo, &format!("refs/heads/{parent}"))?,
        };
        if let Some(sha) = sha {
            return Ok(Some(BaseRef {
                kind: BaseKind::Parent,
                sha,
            }));
        }
    }
    let Some(main) = probe_ref(repo, "refs/heads/main")? else {
        return Ok(probe_head(repo)?.map(|sha| BaseRef {
            kind: BaseKind::Head,
            sha,
        }));
    };
    if let Some(current) = current_sha
        && let Some(current) = probe_revision(repo, &format!("{current}^{{commit}}"))?
        && current != main
    {
        let out = probe_read(repo, &["merge-base", "--is-ancestor", &main, &current])?;
        match out.code {
            Some(0) => {
                return Ok(Some(BaseRef {
                    kind: BaseKind::Current,
                    sha: current,
                }));
            }
            Some(1) => {}
            _ => return Err(out.stderr),
        }
    }
    Ok(Some(BaseRef {
        kind: BaseKind::Main,
        sha: main,
    }))
}

/// 本番の `current` リリースの sha（ADR-0040 D6: `current` は `releases_dir` の**親**にある）。
/// 読めない・壊れている・`sha` が無いときは `None`（base は `main` に倒れる）。
pub fn current_release_sha(releases_dir: &Path) -> Option<String> {
    let manifest = releases_dir.parent()?.join("current").join("manifest.json");
    let text = std::fs::read_to_string(manifest).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let sha = value
        .get("sha")
        .and_then(|v| v.as_str())
        .or_else(|| value.get("sha12").and_then(|v| v.as_str()))?;
    let sha = sha.trim();
    if sha.is_empty() || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(sha.to_string())
}

/// `git -C <dir> status --porcelain` が空か。git が動かせなければ `None`。
pub fn status_is_clean(dir: &Path) -> Option<bool> {
    let out = git(dir, &["status", "--porcelain"])?;
    if !out.ok {
        return None;
    }
    Some(out.stdout.trim().is_empty())
}

/// `refs/heads/<branch>` があるか。git が答えない（打ち切り・起動できない・0 と 1 以外の exit）ときは `None`（不明）で、
/// 「無い」に畳まない（ADR 2026-12-13-tick-git-nfs-stall §23。上限は読み取りの `changes::GIT_TIMEOUT` 30 s）。
fn branch_exists(repo: &Path, branch: &str) -> Option<bool> {
    branch_exists_within(repo, branch, changes::GIT_TIMEOUT)
}

fn branch_exists_within(repo: &Path, branch: &str, timeout: Duration) -> Option<bool> {
    let name = format!("refs/heads/{branch}");
    let out = git_within(repo, &["rev-parse", "--verify", "--quiet", &name], timeout)?;
    match out.code {
        Some(0) => Some(true),
        Some(1) if !out.timed_out => Some(false),
        _ => None,
    }
}

/// `git -C <dir> <args...>`（上限は書き込みの `changes::GIT_WRITE_TIMEOUT` 300 s）。git が無い・起動できないときは `None`。
fn git(dir: &Path, args: &[&str]) -> Option<CmdOutput> {
    git_within(dir, args, changes::GIT_WRITE_TIMEOUT)
}

/// 上限つきの git の起動は `task_ops::changes::git_with_env` の 1 つの実装を通る（ADR 2026-12-13-tick-git-nfs-stall §19）。
/// `timeout` を過ぎたら group に SIGKILL を送り、`KILL_GRACE` の後も終わらない git は切り離して打ち切り（`timed_out`）で返る
/// （同 §16）。切り離した git は回収するまで `changes::detached_in(dir)` に数えられ、repo facts はその repo に probe を起こさない。
/// `LC_ALL=C` は probe が git の英語の文言（`not a git repository`）を読むため。
fn git_within(dir: &Path, args: &[&str], timeout: Duration) -> Option<CmdOutput> {
    changes::git_with_env(dir, args, &[("LC_ALL", "C")], timeout)
}

/// `<root>/.celeris-worktree.lock` の flock（取れなければ錠なしで進む。止めない）。
struct WorktreeLock(#[allow(dead_code)] Option<nix::fcntl::Flock<std::fs::File>>);

impl WorktreeLock {
    fn acquire(root: &Path) -> WorktreeLock {
        let _ = std::fs::create_dir_all(root);
        let file = match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join(LOCK_FILE))
        {
            Ok(f) => f,
            Err(_) => return WorktreeLock(None),
        };
        match nix::fcntl::Flock::lock(file, nix::fcntl::FlockArg::LockExclusive) {
            Ok(lock) => WorktreeLock(Some(lock)),
            Err(_) => WorktreeLock(None),
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod unkillable_git_tests;
