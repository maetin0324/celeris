//! `celerisctl release notes` and `release preview` over a temporary repository and releases directory
//! (`scripts/selfdeploy/tests/release_notes_promote.sh`). It is here, not with the other scripts in
//! celeris's `selfdeploy_scripts.rs`, because cargo builds `celerisctl` only for this package's tests.

#[path = "../../../celeris/tests/support/selfdeploy_script.rs"]
mod selfdeploy_script;

use crate::common;

#[test]
fn release_notes_promote() {
    let celerisctl = common::celerisctl_path();
    selfdeploy_script::run(
        "release_notes_promote.sh",
        &[("CELERISCTL", celerisctl.as_os_str())],
    );
}
