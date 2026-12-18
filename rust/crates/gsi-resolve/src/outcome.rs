//! What the resolver returns: a plan, what can't go ahead and why, recommendations, and requirements already covered.

use std::collections::BTreeSet;

use gsi_manifest::{Capability, ComponentId, Need, RelPath, Sha256, Version};

use crate::facts::RequestedBy;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Resolution {
    pub plan: Plan,
    /// Requested components that can't go ahead. Everything else in the request is still planned.
    pub conflicts: Vec<Conflict>,
    pub recommendations: Vec<Recommendation>,
    /// Requirements met by something this setup doesn't install, where it carries an alternative (the linker plugin
    /// when Dragon links). The UI shows the alternative unticked, as not required.
    pub covered: Vec<Covered>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// In apply order: what a component needs comes before it; on uninstall, dependents go first.
    pub steps: Vec<Step>,
    /// Run `gdtDB\gdtdb.exe /update` once after applying.
    pub gdtdb_update: bool,
    /// Every process that holds a file the plan touches.
    pub busy: BTreeSet<String>,
    /// The busy processes running now: one "close these" message before anything is written.
    pub close_first: BTreeSet<String>,
}

impl Plan {
    pub fn step(&self, id: &str) -> Option<&Step> {
        self.steps.iter().find(|s| s.id().as_str() == id)
    }

    /// The ids of the steps that write files (install, upgrade, remove), in order.
    pub fn writes(&self) -> Vec<&str> {
        self.steps.iter().filter(|s| !matches!(s, Step::Keep { .. })).map(|s| s.id().as_str()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Install {
        id: ComponentId,
        version: Version,
        requested_by: RequestedBy,
    },
    Upgrade {
        id: ComponentId,
        from: Version,
        to: Version,
        requested_by: RequestedBy,
    },
    /// Already installed at this or a newer version. Only the receipt's `requested_by` may change.
    Keep {
        id: ComponentId,
        version: Version,
        requested_by: RequestedBy,
    },
    Remove {
        id: ComponentId,
        version: Version,
    },
}

impl Step {
    pub fn id(&self) -> &ComponentId {
        match self {
            Self::Install { id, .. } | Self::Upgrade { id, .. } | Self::Keep { id, .. } | Self::Remove { id, .. } => id,
        }
    }

    pub fn requested_by(&self) -> Option<&RequestedBy> {
        match self {
            Self::Install { requested_by, .. }
            | Self::Upgrade { requested_by, .. }
            | Self::Keep { requested_by, .. } => Some(requested_by),
            Self::Remove { .. } => None,
        }
    }
}

/// A requested component that can't go ahead, with every reason found underneath it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub component: ComponentId,
    pub reasons: Vec<Reason>,
}

/// Each reason names the component it is about, which may be a dependency of the one requested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    UnknownComponent {
        component: ComponentId,
    },
    /// The stock tool isn't the build this component patches ("not compatible with this Mod Tools build").
    ToolMismatch {
        component: ComponentId,
        tool: RelPath,
        found: Option<Sha256>,
    },
    /// Someone else's file is where this component goes. `owner` is its ProductName; `what` and `why` come from the
    /// manifest's `conflicts`.
    ForeignFile {
        component: ComponentId,
        path: RelPath,
        owner: Option<String>,
        what: Option<String>,
        why: Option<String>,
    },
    MissingExternal {
        component: ComponentId,
        external: ComponentId,
        detect: Option<RelPath>,
    },
    /// Nothing present or installable provides what `component` needs.
    Unsatisfied {
        component: ComponentId,
        need: Need,
    },
    /// A newer version is installed and it doesn't provide what's needed; we never downgrade.
    WouldDowngrade {
        component: ComponentId,
        installed: Version,
        offered: Version,
        needed: Capability,
    },
    /// Upgrading `component` would take away what an installed `dependent` needs.
    BreaksDependent {
        component: ComponentId,
        dependent: ComponentId,
        need: Need,
    },
    /// Uninstalling `component` would leave `needed_by` without what it requires.
    StillNeeded {
        component: ComponentId,
        needed_by: ComponentId,
        need: Need,
    },
    NotInstalled {
        component: ComponentId,
    },
    Cycle {
        components: Vec<ComponentId>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recommendation {
    pub from: ComponentId,
    pub need: Need,
    pub why: Option<String>,
    pub status: RecommendationStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecommendationStatus {
    /// Added to the plan, requested by `from`.
    Taken(ComponentId),
    /// This setup carries it and it can install; the request didn't take recommendations.
    Offered(ComponentId),
    Declined(ComponentId),
    /// This setup carries it but it can't install here (MTPlugins missing).
    Unavailable {
        component: ComponentId,
        reasons: Vec<Reason>,
    },
    /// Nothing this setup carries provides it (Apex, Dragon's material controls).
    NotOffered,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Covered {
    pub capability: Capability,
    pub needed_by: ComponentId,
    /// The external that provides it.
    pub by: ComponentId,
    /// Components this setup carries that would also provide it and aren't in the plan.
    pub alternatives: Vec<ComponentId>,
}
