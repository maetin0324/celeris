//! The dir a run puts first on its `PATH` so that it finds the daemon's own build of `celerisctl`
//! (ADR 2026-12-07-goal-loop-real-llm-loop 付記 pivot-fix8 D1).
//!
//! The daemon's executable dir holds the same build's `celerisctl` (a release's `bin/`, or the launcher's
//! `$CARGO_TARGET_DIR/debug`). Without it first, a run's `celerisctl` resolves to whatever the inherited `PATH`
//! has (e.g. `~/.local/bin/celerisctl` → another release) and talks to the wrong daemon or lacks sub-commands.
//! Local-host worker runs (`worker_task::run_worker`) pass [`daemon_exe_dir`] as `AdapterSettings::path_first`, which
//! the adapter puts in front of its own effective `PATH`. CoS chat/triage runs (`cos_chat::launch::cos_run_env`) keep
//! their `PATH` built from the daemon's process `PATH` ([`daemon_first_path_env`]). Both build it with the one
//! `task_worker::path_with_first`. Remote and container runs get neither: the dir is not on that host or file system.

use std::path::{Path, PathBuf};

/// The dir of the daemon's executable. `None` when it is unknown (the run then keeps the inherited `PATH`).
pub(super) fn daemon_exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}

/// `("PATH", <daemon exe dir>:<the daemon's process PATH without it>)` for a CoS run. `None` when the daemon's exe dir
/// is unknown or the result is not UTF-8.
pub(super) fn daemon_first_path_env() -> Option<(String, String)> {
    let dir = daemon_exe_dir()?;
    task_worker::path_with_first(&dir, std::env::var_os("PATH"))
        .map(|path| ("PATH".to_owned(), path))
}
