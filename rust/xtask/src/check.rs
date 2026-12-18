//! `xtask check`: everything, including the slow tests `cargo test` skips, then clippy and rustfmt.

use std::path::Path;
use std::process::Command;

pub fn check(workspace: &Path) -> Result<(), String> {
    let steps: [&[&str]; 3] = [
        &["test", "--workspace", "--", "--include-ignored"],
        &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
        &["fmt", "--all", "--check"],
    ];
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    for args in steps {
        let status = Command::new(&cargo)
            .args(args)
            .current_dir(workspace)
            .status()
            .map_err(|e| format!("cargo {}: {e}", args.join(" ")))?;
        if !status.success() {
            return Err(format!("cargo {} failed", args.join(" ")));
        }
    }
    Ok(())
}
