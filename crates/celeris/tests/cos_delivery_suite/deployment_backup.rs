//! The pre-promotion DB backup (ADR 2026-12-15-promote-backup-read-snapshot). These scripts are the
//! only tests of `snapshot_db.py --backup` and of how promote.sh, rollback.sh and
//! prune-backups.sh use it. They use temporary databases and fake host commands.

fn run(interpreter: &str, test: &str) {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = std::process::Command::new(interpreter)
        .arg(repo.join("scripts/selfdeploy/tests").join(test))
        .output()
        .unwrap_or_else(|e| panic!("run {test}: {e}"));
    assert!(
        output.status.success(),
        "{test}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn copies_one_read_snapshot_and_publishes_only_a_checked_file() {
    run("python3", "test_snapshot_db.py");
}

#[test]
fn promote_and_rollback_stop_when_the_backup_fails() {
    run("bash", "promote_backup_snapshot.sh");
}

#[test]
fn retention_keeps_finished_backups_and_removes_stale_partials() {
    run("bash", "promote_backup_retention.sh");
}

#[test]
fn release_bundle_carries_the_snapshot_helper() {
    run("bash", "bundle_includes_verify_helpers.sh");
}
