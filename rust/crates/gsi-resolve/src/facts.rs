//! What the resolver is told about the machine. Gathered once by `gsi-facts` (P2); the resolver never probes.

use std::collections::{BTreeMap, BTreeSet};

use gsi_manifest::{Component, ComponentId, PeTimestamp, RelPath, Sha256, Version};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    /// Our receipts, keyed by component id.
    pub installed: BTreeMap<ComponentId, Installed>,
    /// Things we detect and never install: `dragon`, `mtplugins`, `apex` (until its receipts are v2).
    pub externals: BTreeMap<ComponentId, External>,
    /// Fingerprints of the stock tools a target names, keyed by the target's `tool` path. A tool that isn't there has
    /// no entry.
    pub tools: BTreeMap<RelPath, ToolFingerprint>,
    /// Files at paths a component would place that are neither ours, nor a stock original the manifest lists, nor
    /// Treyarch's. Never replaced.
    pub foreign: BTreeMap<RelPath, ForeignFile>,
    /// Running process names (e.g. `linker_modtools.exe`), any case.
    pub running: BTreeSet<String>,
}

/// One receipt: which version is installed, who asked for it, and the manifest entry it was installed from (so a
/// component another setup installed can still be checked without that setup's catalogue).
#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub version: Version,
    pub requested_by: RequestedBy,
    pub component: Component,
}

/// Why a component is installed: the user picked it, and/or other components need or recommended it. A component
/// with `user: false` is automatic and goes when the last component in `components` goes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestedBy {
    pub user: bool,
    pub components: BTreeSet<ComponentId>,
}

impl RequestedBy {
    pub fn user() -> Self {
        Self { user: true, components: BTreeSet::new() }
    }

    pub fn component(id: ComponentId) -> Self {
        Self { user: false, components: BTreeSet::from([id]) }
    }

    pub fn merge(&mut self, other: &RequestedBy) {
        self.user |= other.user;
        self.components.extend(other.components.iter().cloned());
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct External {
    pub version: Option<Version>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolFingerprint {
    pub sha256: Sha256,
    pub pe_timestamp: Option<PeTimestamp>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForeignFile {
    /// The version resource's ProductName, if it has one, to name it to the user. A foreign file provides nothing,
    /// whatever it is called: another linker hook in `bin/jansson64r.dll` blocks the linker components, and
    /// `link.tessellation` then needs Dragon.
    pub product_name: Option<String>,
}
