//! Every test of the release, promote and rollback scripts (`scripts/selfdeploy/tests/`), one cargo
//! test per script (ADR 2026-12-16-selfdeploy-tests-run-from-cargo). The release gate runs them in its
//! `cargo-test` step, and `test-affected.sh` selects this binary when `scripts/selfdeploy/` changes.
//! The scripts use fake host commands and temporary directories; nothing else exercises them.

#[path = "support/selfdeploy_script.rs"]
mod selfdeploy_script;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

macro_rules! scripts {
    (sh: $($sh:ident)+; py: $($py:ident)+) => {
        const HERE: &[&str] = &[
            $(concat!(stringify!($sh), ".sh"),)+
            $(concat!(stringify!($py), ".py"),)+
        ];
        $(#[test]
        fn $sh() {
            selfdeploy_script::run(concat!(stringify!($sh), ".sh"), &[]);
        })+
        $(#[test]
        fn $py() {
            selfdeploy_script::run(concat!(stringify!($py), ".py"), &[]);
        })+
    };
}

scripts! {
    sh:
        browser_ledger_default_target
        browser_ledger_launcher_credential
        browser_ledger_release_stages
        bundle_includes_verify_helpers
        credentiald_switch
        install_units_hot_dir
        local_state_layout
        migrate_to_local_test
        pid_resolution_test
        prepare_timeout_test
        promote_authorization_marker
        promote_backup_retention
        promote_backup_snapshot
        promote_handoff_settled
        promote_live_abort
        promote_web_follows_release
        prune_tests_stay_in_tmp
        release_host_tests_gate
        release_lock_bundled_scripts
        release_parallel_test_gate
        release_prune_production_scale
        release_prune_stale_test_binaries
        release_record_summary_survives_prune
        release_target_delete_retry
        release_target_settled_after_build
        release_uses_scratch_lease
        release_web_bundle_requires_deps
        release_web_required
        repo_health_bundle
        sync_skills
        verify_web_app_start
        web_follow_health_gate
        web_probe_owner_isolation;
    py:
        test_snapshot_db
}

/// Scripts that need a binary of another package: cargo builds it only for that package's tests.
const ELSEWHERE: &[(&str, &str)] = &[(
    "release_notes_promote.sh",
    "crates/celerisctl/tests/unmapped_suite/release_notes_script.rs",
)];

#[test]
fn every_script_has_a_cargo_test() {
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(selfdeploy_script::tests_dir()).expect("scripts/selfdeploy/tests") {
        let entry = entry.expect("scripts/selfdeploy/tests");
        let name = entry.file_name().into_string().expect("UTF-8 file name");
        if entry.file_type().expect("file type").is_dir() {
            assert!(
                name == "fixtures" || name == "__pycache__",
                "{name}/: tests in a subdirectory are not run; only fixtures/ is expected"
            );
        } else {
            found.insert(name);
        }
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (script, source) in ELSEWHERE {
        let text = fs::read_to_string(repo.join(source)).expect(source);
        assert!(text.contains(script), "{source} does not run {script}");
    }
    let run: BTreeSet<String> = HERE
        .iter()
        .chain(ELSEWHERE.iter().map(|(script, _)| script))
        .map(|script| script.to_string())
        .collect();
    assert_eq!(
        found, run,
        "left: files in scripts/selfdeploy/tests/, right: scripts run by a cargo test"
    );
}

#[test]
fn a_failing_script_fails_its_test() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let script = dir.path().join("fails.sh");
    fs::write(&script, "echo to-stdout\necho to-stderr >&2\nexit 3\n").expect("script");
    let failure = selfdeploy_script::try_run(&script, &[]).expect_err("exit 3 must fail");
    for part in [
        "fails.sh failed",
        "exit status: 3",
        "to-stdout",
        "to-stderr",
    ] {
        assert!(failure.contains(part), "missing {part:?} in: {failure}");
    }
}

/// Cargo always sets `CARGO_MANIFEST_DIR` for this process, so its absence shows that the parent's
/// environment, including the production paths of a worker or the gate, does not reach the scripts.
#[test]
fn scripts_run_in_an_isolated_environment() {
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    let dir = tempfile::tempdir().expect("temporary directory");
    let script = dir.path().join("environment.sh");
    fs::write(
        &script,
        "#!/bin/sh\n\
         env | cut -d= -f1 | grep -E '^(CARGO|CELERIS|SD|NEXTEST|XDG)_' | grep -vx CELERIS_CHECK_SLOTS_DIR && exit 1\n\
         [ \"$HOME\" != \"$PARENT_HOME\" ] || exit 2\n\
         for d in \"$HOME\" \"$TMPDIR\" \"$CELERIS_CHECK_SLOTS_DIR\"; do [ -z \"$(ls -A \"$d\")\" ] || exit 3; done\n",
    )
    .expect("script");
    let parent_home = std::env::var_os("HOME").unwrap_or_default();
    selfdeploy_script::try_run(&script, &[("PARENT_HOME", &parent_home)]).expect("isolated");
}
