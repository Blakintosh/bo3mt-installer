//! The release zips in a folder, and the catalogue check over all of them together.

use std::collections::BTreeMap;
use std::path::Path;

use gsi_engine::{Release, ReleaseError, parse_name};
use gsi_manifest::{Manifest, Need, check_catalogue, parse};
use gsi_resolve::KNOWN_EXTERNALS;

/// One release zip from the folder.
pub struct Loaded {
    pub file: String,
    pub bytes: Vec<u8>,
    /// `<release>.components.json` beside a zip that carries no manifest, by name and bytes.
    pub fallback: Option<(String, Vec<u8>)>,
    pub release: Release,
}

/// Every `*.zip` in `dir`, each named `<release>-X.Y.Z-win-x64.zip`. A zip without a manifest inside (a product
/// released before manifests existed) takes `<release>.components.json` from the same folder.
pub fn load_dir(dir: &Path) -> Result<Vec<Loaded>, String> {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.to_ascii_lowercase().ends_with(".zip"))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!("{} holds no release zips", dir.display()));
    }
    files.iter().map(|file| load(dir, file)).collect()
}

fn load(dir: &Path, file: &str) -> Result<Loaded, String> {
    let (name, _) = parse_name(file).ok_or_else(|| format!("{file} isn't named <release>-X.Y.Z-win-x64.zip"))?;
    let bytes = std::fs::read(dir.join(file)).map_err(|e| format!("{file}: {e}"))?;
    match Release::from_zip(bytes.clone(), file, None) {
        Ok(release) => Ok(Loaded { file: file.to_owned(), bytes, fallback: None, release }),
        Err(ReleaseError::Manifest(why)) => {
            let beside = format!("{name}.components.json");
            let manifest = match std::fs::read(dir.join(&beside)) {
                Ok(m) => m,
                Err(_) => return Err(format!("{file}: {why}, and there's no {beside} beside it")),
            };
            let parsed = parse(&manifest).map_err(|e| format!("{beside}: {}", join(&e)))?;
            let release = Release::from_zip(bytes.clone(), file, Some(&parsed)).map_err(|e| format!("{file}: {e}"))?;
            Ok(Loaded { file: file.to_owned(), bytes, fallback: Some((beside, manifest)), release })
        }
        Err(e) => Err(format!("{file}: {e}")),
    }
}

fn join(errors: &[impl ToString]) -> String {
    errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

/// Every problem with these releases taken together: one version per release, each id and installed path owned
/// once, and every `requires` met by some component or a known external. Empty when they fit.
pub fn check(loaded: &[Loaded]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut by_name: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for l in loaded {
        by_name.entry(&l.release.name).or_default().push(&l.file);
    }
    for (name, files) in by_name.iter().filter(|(_, f)| f.len() > 1) {
        problems.push(format!("{name} is there more than once ({}); keep one version", files.join(", ")));
    }
    let manifests: Vec<Manifest> = loaded.iter().map(|l| l.release.manifest.clone()).collect();
    problems.extend(check_catalogue(&manifests).iter().map(ToString::to_string));
    problems.extend(unresolved(&manifests));
    problems
}

/// The `requires` that nothing in `manifests` and no known external meets.
pub fn unresolved(manifests: &[Manifest]) -> Vec<String> {
    let components = || manifests.iter().flat_map(|m| m.components.iter().map(move |c| (m, c)));
    let external = |id: &str| KNOWN_EXTERNALS.iter().find(|k| k.id == id);
    let mut problems = Vec::new();
    for (_, c) in components() {
        for r in &c.requires {
            let met = match &r.need {
                Need::Component { id, version } => {
                    components().any(|(m, other)| {
                        &other.id == id
                            && version.as_ref().is_none_or(|req| m.version.as_ref().is_some_and(|v| req.matches(v)))
                    }) || external(id.as_str()).is_some()
                }
                Need::Capability(wanted) => {
                    components().any(|(_, other)| other.provides_capability(wanted))
                        || KNOWN_EXTERNALS
                            .iter()
                            .flat_map(|k| k.provides)
                            .any(|p| gsi_manifest::Capability::parse(p).is_ok_and(|p| p.satisfies(wanted)))
                }
                Need::External { id, .. } => external(id.as_str()).is_some(),
            };
            if !met {
                problems.push(format!(
                    "{} requires {}, which no release or known external provides",
                    c.id,
                    need(&r.need)
                ));
            }
        }
    }
    problems
}

fn need(need: &Need) -> String {
    match need {
        Need::Component { id, version: Some(v) } => format!("{id} {v}"),
        Need::Component { id, version: None } => id.to_string(),
        Need::Capability(c) => c.to_string(),
        Need::External { id, .. } => format!("external {id}"),
    }
}
