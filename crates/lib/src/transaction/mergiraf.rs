//! Running [mergiraf](https://mergiraf.org) as a merge driver. It is a program of its own, not a
//! dependency, since it is GPL and Cabaret is not.

use std::process::Command;

use cabaret_types::{Result, Version};

/// The git merge driver command running mergiraf at `version`, such that everyone's merges alike.
///
/// Its time limit is off, as past it mergiraf falls back to merging by lines. No git directory
/// keeps it from the user's git config and attributes, and no data directory from saving each merge
/// for later inspection. Git takes any exit up to 128 to mean conflicts, but a panic's would leave
/// our side alone in the file, so only 1 is let through.
pub fn command(version: Version) -> String {
    format!(
        "[ \"$(mergiraf --version 2>/dev/null)\" = 'mergiraf {version}' ] || exit 255; \
         export mergiraf=1 GIT_DIR=/dev/null XDG_DATA_HOME=/dev/null; \
         mergiraf merge --git --timeout=0 --conflict-marker-size=%L --path-name=%P \
         --base-name=%S --left-name=%X --right-name=%Y \"%O\" \"%A\" \"%B\" 2>/dev/null; \
         status=$?; [ $status -le 1 ] || exit 255; exit $status"
    )
}

/// Fail unless the mergiraf installed is at `version`.
pub fn check(version: Version) -> Result<()> {
    let installed = match Command::new("mergiraf").arg("--version").output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        Err(error) => format!("no mergiraf ({error})"),
    };
    if installed != format!("mergiraf {version}") {
        Err(format!(
            "this repository merges with mergiraf {version}, but found {installed}; \
             install it with `cargo install --locked mergiraf@{version}`"
        ))?;
    }
    Ok(())
}
