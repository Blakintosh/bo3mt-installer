//! The serde types for schemas `gscode.components/0` and `bo3mt.components/1`. Every struct refuses fields it doesn't know.

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

use crate::names::{Capability, ComponentId, Glob, PeTimestamp, RelPath, Sha256};

pub const LEGACY_SCHEMA: &str = "gscode.components/0";
pub const SCHEMA: &str = "bo3mt.components/1";

/// One release's `components.json`, as committed (globs, no version) or as packed into the release zip (`version`
/// set, every file a path with its size and SHA-256).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Manifest {
    pub schema: String,
    pub release: ComponentId,
    /// GitHub `owner/name`.
    pub repo: String,
    /// Prose for people reading the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Prose restating the proxy action (bo3-mt-patches). Not read by anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_rule: Option<String>,
    /// Filled in by release.ps1; every component shares it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<Version>,
    pub components: Vec<Component>,
}

impl Manifest {
    pub fn is_packed(&self) -> bool {
        self.version.is_some()
    }

    pub fn component(&self, id: &ComponentId) -> Option<&Component> {
        self.components.iter().find(|c| &c.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Component {
    pub id: ComponentId,
    pub name: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides: Vec<Capability>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<Requirement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recommends: Vec<Requirement>,
    /// The stock tool builds this component patches. Empty: it works on any build.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<Target>,
    /// Process names that hold this component's files open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub busy: Vec<String>,
    pub files: Vec<FileEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<FileConflict>,
    /// Choices the user makes at install time (Apex's mode), which file `when` rules read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<OptionDecl>,
    /// Write `BO3ModTools\components\<install hash>\<id>.json` on install and remove it on uninstall. Off for
    /// components that write their own record (Dragon, the Stock Library, Blackbird).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub register: bool,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub runtime: Option<crate::RuntimeSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub contributes: Option<crate::Contributions>,
}

// An explicit null must not bypass the legacy schema's field restrictions.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

impl Component {
    /// Every concrete path this component places, plus the `_orig` beside each proxy.
    pub fn paths(&self) -> impl Iterator<Item = &RelPath> {
        self.files.iter().flat_map(|f| f.path().into_iter().chain(f.proxy_for.as_ref()))
    }

    pub fn provides_capability(&self, wanted: &Capability) -> bool {
        self.provides.iter().any(|p| p.satisfies(wanted))
    }

    /// Whether any file asks for a gdtDB update after it's placed or removed.
    pub fn needs_gdtdb_update(&self) -> bool {
        self.files.iter().any(|f| f.after == Some(After::GdtdbUpdate))
    }

    pub fn option(&self, id: &str) -> Option<&OptionDecl> {
        self.options.iter().find(|o| o.id == id)
    }
}

/// A choice made at install time: `{"id": "mode", "values": ["replace", "alongside"], "defaults": [...]}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionDecl {
    pub id: String,
    pub values: Vec<String>,
    /// Tried in order; the first whose `when` holds (or has none) gives the default. The last has no `when`.
    pub defaults: Vec<OptionDefault>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionDefault {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Condition>,
    pub value: String,
}

/// A fact about the install a file (or an option default) depends on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub enum Condition {
    /// The file exists, relative to the BO3 folder: `{"exists": "bin/plugins/RadiantPlugins.dll"}`.
    Exists(RelPath),
    /// An option has a value: `{"option": {"id": "mode", "is": "replace"}}`.
    Option { id: String, is: String },
    /// The file's version-info ProductName is this (any case): `{"productName": {"path": "bin/modlauncher.exe",
    /// "is": "Blackbird"}}`.
    ProductName { path: RelPath, is: String },
}

/// What a requirement or recommendation points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Need {
    /// A component by id, optionally at a version (`{"component": "apex", "version": ">=0.3"}`). The component may
    /// come from a catalogue, a receipt or an external detection.
    Component { id: ComponentId, version: Option<VersionReq> },
    /// Anything that provides the capability.
    Capability(Capability),
    /// Something we detect and never install (`{"external": "mtplugins", "detect": "bin/plugins/RadiantPlugins.dll"}`).
    External { id: ComponentId, detect: Option<RelPath> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawRequirement", into = "RawRequirement")]
pub struct Requirement {
    pub need: Need,
    pub why: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRequirement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    component: Option<ComponentId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<VersionReq>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    capability: Option<Capability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    external: Option<ComponentId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detect: Option<RelPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

impl TryFrom<RawRequirement> for Requirement {
    type Error = String;
    fn try_from(raw: RawRequirement) -> Result<Self, String> {
        let need = match (raw.component, raw.capability, raw.external) {
            (Some(id), None, None) if raw.detect.is_none() => Need::Component { id, version: raw.version },
            (None, Some(c), None) if raw.version.is_none() && raw.detect.is_none() => Need::Capability(c),
            (None, None, Some(id)) if raw.version.is_none() => Need::External { id, detect: raw.detect },
            _ => {
                return Err("a requirement names exactly one of component (with optional version), capability or \
                            external (with optional detect)"
                    .to_owned());
            }
        };
        Ok(Self { need, why: raw.why })
    }
}

impl From<Requirement> for RawRequirement {
    fn from(r: Requirement) -> Self {
        let mut raw = RawRequirement {
            component: None,
            version: None,
            capability: None,
            external: None,
            detect: None,
            why: r.why,
        };
        match r.need {
            Need::Component { id, version } => {
                raw.component = Some(id);
                raw.version = version;
            }
            Need::Capability(c) => raw.capability = Some(c),
            Need::External { id, detect } => {
                raw.external = Some(id);
                raw.detect = detect;
            }
        }
        raw
    }
}

/// A stock tool build a component patches. A target with only a note documents a build the component checks itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Target {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<RelPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<Sha256>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pe_timestamp: Option<PeTimestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Target {
    /// Whether the installer has to fingerprint the tool before installing.
    pub fn is_checked(&self) -> bool {
        self.tool.is_some() && (self.sha256.is_some() || self.pe_timestamp.is_some())
    }
}

/// Where a file entry's files come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSpec {
    Path(RelPath),
    Glob(Glob),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawFileEntry", into = "RawFileEntry")]
pub struct FileEntry {
    pub spec: FileSpec,
    /// This file is a proxy; the current file moves to this name first.
    pub proxy_for: Option<RelPath>,
    /// The stock files a proxy may be placed over.
    pub originals: Vec<Original>,
    pub after: Option<After>,
    /// Where the file is in the release zip, when it installs under another name (Apex's `bin/Apex.exe` as
    /// `bin/asseteditor_modtools.exe`). Defaults to the path.
    pub source: Option<RelPath>,
    /// Installed only while this holds (the Stock Library's Radiant plugin needs the MTPlugins host).
    pub when: Option<Condition>,
    /// A settings file: written when it isn't there, never replaced, removed only while it's as shipped.
    pub keep: bool,
    /// Packed manifests only.
    pub size: Option<u64>,
    pub sha256: Option<Sha256>,
}

impl FileEntry {
    pub fn path(&self) -> Option<&RelPath> {
        match &self.spec {
            FileSpec::Path(p) => Some(p),
            FileSpec::Glob(_) => None,
        }
    }

    /// The path in the release zip: `source`, else the path.
    pub fn source_path(&self) -> Option<&RelPath> {
        self.source.as_ref().or(self.path())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawFileEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<RelPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    glob: Option<Glob>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    proxy_for: Option<RelPath>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    originals: Vec<Original>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<After>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<RelPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    when: Option<Condition>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    keep: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<Sha256>,
}

impl TryFrom<RawFileEntry> for FileEntry {
    type Error = String;
    fn try_from(raw: RawFileEntry) -> Result<Self, String> {
        let spec = match (raw.path, raw.glob) {
            (Some(p), None) => FileSpec::Path(p),
            (None, Some(g)) => FileSpec::Glob(g),
            _ => return Err("a file entry has exactly one of path or glob".to_owned()),
        };
        if matches!(spec, FileSpec::Glob(_))
            && (raw.proxy_for.is_some() || raw.size.is_some() || raw.sha256.is_some() || raw.source.is_some())
        {
            return Err("proxyFor, source, size and sha256 need a path, not a glob".to_owned());
        }
        if raw.proxy_for.is_some() && (raw.keep || raw.source.is_some()) {
            return Err("a proxy can't also be kept or renamed".to_owned());
        }
        Ok(Self {
            spec,
            proxy_for: raw.proxy_for,
            originals: raw.originals,
            after: raw.after,
            source: raw.source,
            when: raw.when,
            keep: raw.keep,
            size: raw.size,
            sha256: raw.sha256,
        })
    }
}

impl From<FileEntry> for RawFileEntry {
    fn from(f: FileEntry) -> Self {
        let (path, glob) = match f.spec {
            FileSpec::Path(p) => (Some(p), None),
            FileSpec::Glob(g) => (None, Some(g)),
        };
        RawFileEntry {
            path,
            glob,
            proxy_for: f.proxy_for,
            originals: f.originals,
            after: f.after,
            source: f.source,
            when: f.when,
            keep: f.keep,
            size: f.size,
            sha256: f.sha256,
        }
    }
}

/// A stock file a proxy may be placed over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Original {
    pub sha256: Sha256,
    pub size: u64,
}

/// Something the engine does once per apply after a marked file is placed or removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum After {
    #[serde(rename = "gdtdb-update")]
    GdtdbUpdate,
}

/// A file someone else may have at a path this component wants, and what it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileConflict {
    pub file: RelPath,
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}
