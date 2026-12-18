//! The resolver: a pure function from what a setup carries ([`Catalogue`]), what the machine has ([`Facts`]) and what
//! the user asked for, to a [`Resolution`]: the [`Plan`] in apply order, the [`Conflict`]s that hold requested
//! components back, [`Recommendation`]s, and requirements an external already [`Covered`].
//!
//! Requirements are on components or capabilities (`name@major`), so whoever needs `link.tessellation` is satisfied by
//! Dragon or by the mt-patches linker plugin, without either knowing about the other. No IO: `gsi-facts` gathers the facts and `gsi-engine` applies the
//! plan.

mod catalogue;
mod facts;
mod install;
mod order;
mod outcome;
mod uninstall;

pub use catalogue::{Catalogue, KNOWN_EXTERNALS, KnownExternal, Offered};
pub use facts::{External, Facts, ForeignFile, Installed, RequestedBy, ToolFingerprint};
pub use install::{InstallRequest, resolve_install};
pub use outcome::{Conflict, Covered, Plan, Reason, Recommendation, RecommendationStatus, Resolution, Step};
pub use uninstall::resolve_uninstall;
