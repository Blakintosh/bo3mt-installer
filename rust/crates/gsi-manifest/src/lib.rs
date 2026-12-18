//! The component manifest, schemas `gscode.components/0` and `bo3mt.components/1`: one `components.json` per release, naming the files each
//! component owns, what it provides and requires, and which stock tool builds it targets. See the Gscode Setup 2
//! design and `docs/release-contract.md`.
//!
//! Pure: callers hand in bytes and file lists.

mod check;
mod model;
mod modules;
mod names;
pub use modules::*;

pub use check::{ManifestError, check_catalogue, expand, parse, validate};
pub use model::{
    After, Component, Condition, FileConflict, FileEntry, FileSpec, LEGACY_SCHEMA, Manifest, Need, OptionDecl,
    OptionDefault, Original, Requirement, SCHEMA, Target,
};
pub use names::{Capability, ComponentId, Glob, PeTimestamp, RelPath, Sha256, is_backup_dir};
pub use semver::{Version, VersionReq};
