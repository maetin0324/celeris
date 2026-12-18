//! Runs one script of `scripts/selfdeploy/tests/` for a cargo test (ADR
//! 2026-12-16-selfdeploy-tests-run-from-cargo D2). Readers: `selfdeploy_scripts.rs` and celerisctl's
//! `unmapped_suite/release_notes_script.rs`.
//!
//! The environment starts empty: a worker or the release gate carries the production paths
//! (`CELERIS_LOGS_DIR`, …) and gate settings (`SD_GATE_SKIP_HOST_TESTS`, …), and the scripts that run
//! a whole release would take the host's real check slots.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Variables a script inherits. Everything else is absent or set below to a temporary directory.
const INHERITED: &[&str] = &["PATH", "LANG", "LC_ALL", "USER", "LOGNAME"];

pub fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/selfdeploy/tests")
}

/// Runs `scripts/selfdeploy/tests/<name>` and panics with its output unless it exits 0.
pub fn run(name: &str, extra_env: &[(&str, &OsStr)]) {
    if let Err(failure) = try_run(&tests_dir().join(name), extra_env) {
        panic!("{failure}");
    }
}

pub fn try_run(script: &Path, extra_env: &[(&str, &OsStr)]) -> Result<(), String> {
    let dir = tempfile::tempdir().expect("temporary directory");
    for sub in ["home", "tmp", "slots"] {
        fs::create_dir(dir.path().join(sub)).expect("temporary directory");
    }
    // A file, not a pipe: a process the script leaves behind would keep a pipe open.
    let log_path = dir.path().join("output.log");
    let log = File::create(&log_path).expect("output log");
    let status = Command::new(interpreter(script))
        .arg(script)
        .env_clear()
        .envs(
            INHERITED
                .iter()
                .filter_map(|k| Some((k, std::env::var_os(k)?))),
        )
        .env("HOME", dir.path().join("home"))
        .env("TMPDIR", dir.path().join("tmp"))
        .env("CELERIS_CHECK_SLOTS_DIR", dir.path().join("slots"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .envs(extra_env.iter().copied())
        .stdin(Stdio::null())
        .stdout(log.try_clone().expect("output log"))
        .stderr(log)
        .status()
        .map_err(|e| format!("cannot start {}: {e}", script.display()))?;
    if status.success() {
        return Ok(());
    }
    let output = fs::read(&log_path).expect("output log");
    Err(format!(
        "{} failed ({status})\n{}",
        script.display(),
        String::from_utf8_lossy(&output)
    ))
}

/// The scripts are run by name, not by their mode bits: `sh` for the POSIX ones, so that they stay so.
fn interpreter(script: &Path) -> &'static str {
    if script.extension() == Some(OsStr::new("py")) {
        return "python3";
    }
    let text = fs::read_to_string(script).unwrap_or_default();
    if text.starts_with("#!/bin/sh\n") {
        "sh"
    } else {
        "bash"
    }
}
