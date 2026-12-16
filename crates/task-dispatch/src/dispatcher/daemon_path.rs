//! The `PATH` that makes a run find the daemon's own build of `celerisctl` first
//! (ADR 2026-12-07-goal-loop-real-llm-loop 付記 pivot-fix8 D1).
//!
//! The daemon's executable dir holds the same build's `celerisctl` (a release's `bin/`, or the launcher's
//! `$CARGO_TARGET_DIR/debug`). Without it first, a run's `celerisctl` resolves to whatever the inherited `PATH`
//! has (e.g. `~/.local/bin/celerisctl` → another release) and talks to the wrong daemon or lacks sub-commands.
//! CoS chat/triage runs (`cos_chat::launch::cos_run_env`) and local-host worker runs (`worker_task::run_worker`)
//! both take it from [`daemon_first_path_env`]. Remote and container runs do not: the dir is not on that
//! host or file system.

use std::ffi::OsString;
use std::path::Path;

/// `("PATH", <daemon exe dir>:<the inherited PATH without it>)`. `None` when the daemon's exe dir is unknown or
/// the result is not UTF-8 (the run then keeps the inherited `PATH`).
pub(super) fn daemon_first_path_env() -> Option<(String, String)> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    path_with_first(exe_dir.as_deref(), std::env::var_os("PATH"))
        .map(|path| ("PATH".to_owned(), path))
}

/// `dir` prepended to `inherited`, once. `None` when there is no dir or the result is not UTF-8.
pub(super) fn path_with_first(dir: Option<&Path>, inherited: Option<OsString>) -> Option<String> {
    let dir = dir?;
    let mut entries = vec![dir.to_path_buf()];
    if let Some(inherited) = inherited {
        entries.extend(std::env::split_paths(&inherited).filter(|p| p != dir));
    }
    std::env::join_paths(entries).ok()?.into_string().ok()
}
