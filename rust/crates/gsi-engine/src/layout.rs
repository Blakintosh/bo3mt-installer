//! Which files a component installs here, under which names: its manifest's entries with `when` rules and options
//! applied (the C# `ApexLayout`, `ProductLayout` and `FileRule`, made declarative).

use std::collections::BTreeMap;
use std::path::Path;

use gsi_facts::originals::product_of;
use gsi_manifest::{After, Component, Condition, RelPath};

use crate::fsops::inside;
use crate::release::Release;

/// Option id → value.
pub type Options = BTreeMap<String, String>;

/// One file as it installs here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub rel: RelPath,
    /// Its path in the release zip.
    pub source: RelPath,
    pub sha256: String,
    pub keep: bool,
    pub proxy_for: Option<RelPath>,
    /// For a proxy: the stock files it may be placed over.
    pub originals: Vec<String>,
    pub gdtdb: bool,
}

/// Whether `cond` holds for the folder at `root` with `options`.
pub fn holds(cond: &Condition, root: &Path, options: &Options) -> bool {
    match cond {
        Condition::Exists(rel) => inside(root, rel.as_str()).is_ok_and(|p| p.is_file()),
        Condition::Option { id, is } => options.get(id).is_some_and(|v| v == is),
        Condition::ProductName { path, is } => {
            inside(root, path.as_str()).is_ok_and(|p| product_of(&p).0.is_some_and(|n| n.eq_ignore_ascii_case(is)))
        }
    }
}

/// Each option's default for the folder at `root`: the first rule whose `when` holds.
pub fn defaults(component: &Component, root: &Path) -> Options {
    let none = Options::new();
    component
        .options
        .iter()
        .filter_map(|o| {
            let d = o.defaults.iter().find(|d| d.when.as_ref().is_none_or(|w| holds(w, root, &none)))?;
            Some((o.id.clone(), d.value.clone()))
        })
        .collect()
}

/// The options to install with: what the caller chose, else what the receipt recorded, else the defaults. Values a
/// component doesn't declare are dropped.
pub fn effective(component: &Component, root: &Path, chosen: &Options, recorded: Option<&Options>) -> Options {
    let mut out = defaults(component, root);
    for source in [recorded, Some(chosen)].into_iter().flatten() {
        for (k, v) in source {
            if component.option(k).is_some_and(|o| o.values.contains(v)) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

/// The files `component` installs in `root` with `options`.
pub fn targets(release: &Release, component: &Component, root: &Path, options: &Options) -> Vec<Target> {
    component
        .files
        .iter()
        .filter(|f| f.when.as_ref().is_none_or(|w| holds(w, root, options)))
        .filter_map(|f| {
            let rel = f.path()?.clone();
            let source = f.source_path()?.clone();
            let sha256 = release.hash(&source)?.to_owned();
            Some(Target {
                rel,
                source,
                sha256,
                keep: f.keep,
                proxy_for: f.proxy_for.clone(),
                originals: f.originals.iter().map(|o| o.sha256.to_string()).collect(),
                gdtdb: f.after == Some(After::GdtdbUpdate),
            })
        })
        .collect()
}
