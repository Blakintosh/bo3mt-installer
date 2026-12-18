//! What a setup carries, and the externals the resolver knows the capabilities of.

use std::collections::BTreeMap;

use gsi_manifest::{Capability, Component, ComponentId, Manifest, Version};

use crate::facts::Facts;

/// One component a setup embeds, at the version it embeds.
#[derive(Debug, Clone, PartialEq)]
pub struct Offered {
    pub version: Version,
    pub component: Component,
}

/// Every component a setup can install, pinned.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalogue {
    offered: BTreeMap<ComponentId, Offered>,
}

impl Catalogue {
    pub fn new(offered: impl IntoIterator<Item = Offered>) -> Self {
        Self { offered: offered.into_iter().map(|o| (o.component.id.clone(), o)).collect() }
    }

    /// From packed manifests (each carries its release version). Returns the release of the first unpacked one.
    pub fn from_manifests<'a>(manifests: impl IntoIterator<Item = &'a Manifest>) -> Result<Self, ComponentId> {
        let mut offered = Vec::new();
        for m in manifests {
            let version = m.version.clone().ok_or_else(|| m.release.clone())?;
            offered.extend(m.components.iter().map(|c| Offered { version: version.clone(), component: c.clone() }));
        }
        Ok(Self::new(offered))
    }

    pub fn get(&self, id: &ComponentId) -> Option<&Offered> {
        self.offered.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Offered> {
        self.offered.values()
    }

    pub fn providers<'a>(&'a self, wanted: &'a Capability) -> impl Iterator<Item = &'a Offered> {
        self.offered.values().filter(move |o| o.component.provides_capability(wanted))
    }
}

/// An external product: detected, never installed, and what it provides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownExternal {
    pub id: &'static str,
    pub name: &'static str,
    pub provides: &'static [&'static str],
}

/// The externals whose capabilities the resolver knows. Anything else in [`Facts::externals`] can satisfy a
/// requirement by id but provides nothing.
pub const KNOWN_EXTERNALS: &[KnownExternal] = &[
    KnownExternal {
        id: "dragon",
        name: "Dragon",
        provides: &["link.tessellation", "link.tessellation.material-controls"],
    },
    KnownExternal { id: "mtplugins", name: "MTPlugins", provides: &[] },
    KnownExternal { id: "apex", name: "Apex", provides: &[] },
];

/// The externals present on this machine, by id, with their version if known.
pub(crate) fn present_externals(facts: &Facts) -> BTreeMap<ComponentId, Option<Version>> {
    facts.externals.iter().map(|(id, e)| (id.clone(), e.version.clone())).collect()
}

/// The present external that provides `wanted`, if any.
pub(crate) fn external_provider(
    present: &BTreeMap<ComponentId, Option<Version>>,
    wanted: &Capability,
) -> Option<ComponentId> {
    present.keys().find(|id| external_provides(id, wanted)).cloned()
}

fn external_provides(id: &ComponentId, wanted: &Capability) -> bool {
    KNOWN_EXTERNALS
        .iter()
        .filter(|k| k.id == id.as_str())
        .flat_map(|k| k.provides)
        .any(|p| Capability::parse(p).is_ok_and(|p| p.satisfies(wanted)))
}
