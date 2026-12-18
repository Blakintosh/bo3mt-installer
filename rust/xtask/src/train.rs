//! The release train: check the catalogue, build every setup in `bundles/`, then write `SHA256SUMS.txt` and a
//! release-notes skeleton. Artifacts only: nothing is published, tagged or uploaded.

use std::fmt::Write as _;
use std::path::Path;

use gsi_bundle::Bundle;
use gsi_facts::sha256_bytes;

use crate::bundle::{build, read_sources};
use crate::catalogue::{check, load_dir};

pub const SUMS: &str = "SHA256SUMS.txt";
pub const NOTES: &str = "RELEASE-NOTES.md";

/// What the train built, for the summary it prints.
pub struct Built {
    pub setups: Vec<String>,
    /// Releases in the folder that no setup carries.
    pub unused: Vec<String>,
}

pub fn train(releases: &Path, app: &Path, bundles: &Path, out: &Path) -> Result<Built, String> {
    let loaded = load_dir(releases)?;
    let problems = check(&loaded);
    if !problems.is_empty() {
        return Err(format!("the catalogue check failed:\n  {}", problems.join("\n  ")));
    }
    let app = std::fs::read(app).map_err(|e| format!("{}: {e}", app.display()))?;
    let sources = read_sources(bundles)?;
    if sources.is_empty() {
        return Err(format!("{} holds no setups", bundles.display()));
    }
    let mut built = Vec::new();
    for source in &sources {
        let (path, bundle) = build(source, &loaded, &app, out)?;
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let file = path.file_name().and_then(|f| f.to_str()).unwrap_or_default().to_owned();
        built.push((file, sha256_bytes(&bytes), bundle));
    }
    let mut sums = String::new();
    for (file, sha, _) in &built {
        let _ = writeln!(sums, "{sha}  {file}");
    }
    std::fs::write(out.join(SUMS), sums).map_err(|e| format!("{SUMS}: {e}"))?;
    std::fs::write(out.join(NOTES), notes(built.iter().map(|(f, _, b)| (f.as_str(), b))))
        .map_err(|e| format!("{NOTES}: {e}"))?;
    let unused = loaded
        .iter()
        .filter(|l| !sources.iter().any(|s| s.releases.iter().any(|r| r.as_str() == l.release.name)))
        .map(|l| l.file.clone())
        .collect();
    Ok(Built { setups: built.into_iter().map(|(f, _, _)| f).collect(), unused })
}

/// One section per setup: what it is, and every component it carries at its version. The "What's new" lines are
/// left for the person publishing.
pub fn notes<'a>(setups: impl IntoIterator<Item = (&'a str, &'a Bundle)>) -> String {
    let mut out =
        String::from("# Release notes\n\n<!-- Skeleton from `cargo xtask train`. Fill in each \"What's new\". -->\n");
    for (file, bundle) in setups {
        let spec = bundle.spec();
        let _ = write!(out, "\n## {}\n\n`{file}`. {}\n\n", spec.title, spec.summary);
        out.push_str("| Component | Id | Version | |\n|---|---|---|---|\n");
        for release in bundle.releases() {
            let version = release.manifest.version.as_ref().unwrap_or(&release.version);
            for c in release.components() {
                let role = if bundle.roots().contains(&c.id) { "choice" } else { "carried" };
                let _ = writeln!(out, "| {} | `{}` | {version} | {role} |", c.name, c.id);
            }
        }
        out.push_str("\n### What's new\n\n- \n");
    }
    out
}
