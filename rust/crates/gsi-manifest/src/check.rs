//! Parsing, validation and glob expansion. Everything takes bytes or a file list; nothing touches the disk.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::model::{Component, Condition, FileEntry, FileSpec, Manifest, Need, SCHEMA};
use crate::names::{ComponentId, Glob, RelPath};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// The JSON doesn't fit the schema (bad id, bad path, wrong shape).
    Parse {
        line: usize,
        column: usize,
        message: String,
    },
    /// A field the schema doesn't have, anywhere in the file.
    UnknownField {
        field: String,
        line: usize,
        column: usize,
    },
    Schema {
        found: String,
    },
    DuplicateId {
        id: ComponentId,
    },
    /// Two components, or one component twice, claim the same file.
    OwnedTwice {
        path: RelPath,
        first: ComponentId,
        second: ComponentId,
    },
    GlobMatchesNothing {
        component: ComponentId,
        glob: Glob,
    },
    /// A `path` entry names a file the release doesn't ship.
    NotShipped {
        component: ComponentId,
        path: RelPath,
    },
    /// A shipped file no component owns.
    Unowned {
        path: RelPath,
    },
    /// A proxy with no `originals`: the engine could never place it.
    ProxyWithoutOriginals {
        component: ComponentId,
        path: RelPath,
    },
    /// `originals` on a file that isn't a proxy.
    OriginalsWithoutProxy {
        component: ComponentId,
        path: RelPath,
    },
    /// A packed manifest still holds a glob, or a file without its size and SHA-256.
    NotPacked {
        component: ComponentId,
        file: String,
    },
    /// A target that fingerprints nothing, or a fingerprint without a tool.
    BadTarget {
        component: ComponentId,
    },
    RequiresItself {
        component: ComponentId,
    },
    BadModule {
        component: ComponentId,
        detail: String,
    },
    BadOption {
        component: ComponentId,
        detail: String,
    },
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { line, column, message } => write!(f, "{line}:{column}: {message}"),
            Self::UnknownField { field, line, column } => write!(f, "{line}:{column}: unknown field `{field}`"),
            Self::Schema { found } => write!(f, "unsupported schema `{found}`"),
            Self::DuplicateId { id } => write!(f, "{id} is declared twice"),
            Self::OwnedTwice { path, first, second } => write!(f, "{path} belongs to both {first} and {second}"),
            Self::GlobMatchesNothing { component, glob } => write!(f, "{component}: {glob} matches nothing"),
            Self::NotShipped { component, path } => write!(f, "{component}: {path} isn't in the release"),
            Self::Unowned { path } => write!(f, "no component owns {path}"),
            Self::ProxyWithoutOriginals { component, path } => {
                write!(f, "{component}: {path} is a proxy with no originals to place it over")
            }
            Self::OriginalsWithoutProxy { component, path } => {
                write!(f, "{component}: {path} lists originals but isn't a proxy")
            }
            Self::NotPacked { component, file } => {
                write!(f, "{component}: {file} needs a path, size and SHA-256 in a packed manifest")
            }
            Self::BadTarget { component } => {
                write!(f, "{component}: a target needs a tool with a sha256 or peTimestamp, or only a note")
            }
            Self::RequiresItself { component } => write!(f, "{component} requires itself"),
            Self::BadModule { component, detail } | Self::BadOption { component, detail } => {
                write!(f, "{component}: {detail}")
            }
        }
    }
}

impl std::error::Error for ManifestError {}

/// Parses and validates one manifest. A leading UTF-8 BOM (Windows PowerShell's `Set-Content -Encoding UTF8`) is
/// skipped.
pub fn parse(bytes: &[u8]) -> Result<Manifest, Vec<ManifestError>> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|e| vec![from_serde(&e)])?;
    let errors = validate(&manifest);
    if errors.is_empty() { Ok(manifest) } else { Err(errors) }
}

fn from_serde(e: &serde_json::Error) -> ManifestError {
    let message = e.to_string();
    let (line, column) = (e.line(), e.column());
    match message.strip_prefix("unknown field `").and_then(|rest| rest.split_once('`')) {
        Some((field, _)) => ManifestError::UnknownField { field: field.to_owned(), line, column },
        None => ManifestError::Parse { line, column, message },
    }
}

/// The checks that need no file list.
pub fn validate(m: &Manifest) -> Vec<ManifestError> {
    let mut errors = Vec::new();
    if m.schema != SCHEMA && m.schema != crate::LEGACY_SCHEMA {
        errors.push(ManifestError::Schema { found: m.schema.clone() });
    }
    let mut ids = BTreeSet::new();
    for c in &m.components {
        if !ids.insert(&c.id) {
            errors.push(ManifestError::DuplicateId { id: c.id.clone() });
        }
        if m.schema == crate::LEGACY_SCHEMA && (c.runtime.is_some() || c.contributes.is_some()) {
            errors.push(ManifestError::BadModule {
                component: c.id.clone(),
                detail: "runtime and contributes require bo3mt.components/1".into(),
            });
        } else if let Err(detail) = crate::modules::check(c) {
            errors.push(ManifestError::BadModule { component: c.id.clone(), detail: detail.into() });
        }
        check_component(c, m.is_packed(), &mut errors);
    }
    owned_once(m.components.iter().flat_map(|c| c.paths().map(move |p| (p, &c.id))), &mut errors);
    errors
}

fn check_component(c: &Component, packed: bool, errors: &mut Vec<ManifestError>) {
    let id = || c.id.clone();
    for f in &c.files {
        if let Some(path) = f.path() {
            if f.proxy_for.is_some() && f.originals.is_empty() {
                errors.push(ManifestError::ProxyWithoutOriginals { component: id(), path: path.clone() });
            }
            if f.proxy_for.is_none() && !f.originals.is_empty() {
                errors.push(ManifestError::OriginalsWithoutProxy { component: id(), path: path.clone() });
            }
        }
        if packed && (f.path().is_none() || f.size.is_none() || f.sha256.is_none()) {
            errors.push(ManifestError::NotPacked { component: id(), file: describe(f) });
        }
    }
    for t in &c.targets {
        let fingerprint = t.sha256.is_some() || t.pe_timestamp.is_some();
        if fingerprint != t.tool.is_some() || (!fingerprint && t.note.is_none()) {
            errors.push(ManifestError::BadTarget { component: id() });
        }
    }
    check_options(c, errors);
    let itself = |r: &crate::Requirement| matches!(&r.need, Need::Component { id, .. } if id == &c.id);
    if c.requires.iter().any(itself) {
        errors.push(ManifestError::RequiresItself { component: id() });
    }
}

/// Options name their values, defaults end with an unconditional one, and `when` rules only name declared values.
fn check_options(c: &Component, errors: &mut Vec<ManifestError>) {
    let bad = |detail: String| ManifestError::BadOption { component: c.id.clone(), detail };
    for o in &c.options {
        if o.defaults.last().is_none_or(|d| d.when.is_some()) {
            errors.push(bad(format!("{}: the last default needs no when", o.id)));
        }
        for d in &o.defaults {
            if !o.values.contains(&d.value) {
                errors.push(bad(format!("{}: default {} isn't one of its values", o.id, d.value)));
            }
            if let Some(Condition::Option { .. }) = &d.when {
                errors.push(bad(format!("{}: a default can't depend on an option", o.id)));
            }
        }
    }
    for f in &c.files {
        if let Some(Condition::Option { id, is }) = &f.when
            && !c.option(id).is_some_and(|o| o.values.contains(is))
        {
            errors.push(bad(format!("{}: when {id} is {is}, which isn't declared", describe(f))));
        }
    }
}

fn describe(f: &FileEntry) -> String {
    match &f.spec {
        FileSpec::Path(p) => p.to_string(),
        FileSpec::Glob(g) => g.to_string(),
    }
}

fn owned_once<'a>(claims: impl Iterator<Item = (&'a RelPath, &'a ComponentId)>, errors: &mut Vec<ManifestError>) {
    let mut owner: BTreeMap<&RelPath, &ComponentId> = BTreeMap::new();
    for (path, id) in claims {
        if let Some(first) = owner.insert(path, id) {
            errors.push(ManifestError::OwnedTwice { path: path.clone(), first: first.clone(), second: id.clone() });
        }
    }
}

/// Expands every glob against `shipped` (the release's files, BO3-relative) and returns the manifest with each file
/// entry a concrete path, as release.ps1 does. Fails if a glob matches nothing, a path isn't shipped, a file would be
/// owned twice, or a shipped file is owned by nobody.
pub fn expand(m: &Manifest, shipped: &[RelPath]) -> Result<Manifest, Vec<ManifestError>> {
    let mut errors = validate(m);
    let shipped_set: BTreeSet<&RelPath> = shipped.iter().collect();
    let mut out = m.clone();
    for c in &mut out.components {
        let mut files = Vec::new();
        for f in &c.files {
            match &f.spec {
                FileSpec::Path(p) => {
                    let p = f.source.as_ref().unwrap_or(p);
                    if !shipped_set.contains(p) {
                        errors.push(ManifestError::NotShipped { component: c.id.clone(), path: p.clone() });
                    }
                    files.push(f.clone());
                }
                FileSpec::Glob(g) => {
                    let hits: Vec<&RelPath> = shipped.iter().filter(|p| g.matches(p)).collect();
                    if hits.is_empty() {
                        errors.push(ManifestError::GlobMatchesNothing { component: c.id.clone(), glob: g.clone() });
                    }
                    files.extend(hits.into_iter().map(|p| FileEntry { spec: FileSpec::Path(p.clone()), ..f.clone() }));
                }
            }
        }
        c.files = files;
    }
    // Globs can overlap paths and each other; the static pass only saw paths.
    let mut expanded_errors = Vec::new();
    owned_once(
        out.components.iter().flat_map(|c| c.files.iter().filter_map(move |f| f.path().map(|p| (p, &c.id)))),
        &mut expanded_errors,
    );
    for e in expanded_errors {
        if !errors.contains(&e) {
            errors.push(e);
        }
    }
    let owned: BTreeSet<&RelPath> =
        out.components.iter().flat_map(|c| c.files.iter().filter_map(FileEntry::source_path)).collect();
    errors.extend(shipped.iter().filter(|p| !owned.contains(p)).map(|p| ManifestError::Unowned { path: p.clone() }));
    if errors.is_empty() { Ok(out) } else { Err(errors) }
}

/// Checks several releases together, as the catalogue check does: no component id or file is claimed by two releases.
pub fn check_catalogue(manifests: &[Manifest]) -> Vec<ManifestError> {
    let mut errors = Vec::new();
    let mut ids = BTreeSet::new();
    for c in manifests.iter().flat_map(|m| &m.components) {
        if !ids.insert(&c.id) {
            errors.push(ManifestError::DuplicateId { id: c.id.clone() });
        }
    }
    owned_once(
        manifests.iter().flat_map(|m| &m.components).flat_map(|c| c.paths().map(move |p| (p, &c.id))),
        &mut errors,
    );
    errors
}
