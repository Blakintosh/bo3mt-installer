//! The install engine (port of `Core/InstallEngine.cs`, `Receipt.cs`, `Payload.cs` and `Cleanup.cs`), keyed by
//! component and driven by the resolver's plan:
//!
//! - one preflight across the whole plan (files in use, folders that need admin);
//! - receipts v3 per install and component, migrating global v1 and v2 receipts;
//! - a journal, so an interrupted apply leaves the old set or the new set;
//! - the seven actions: place, proxy, keep, when, gdtdb, register, mkdir;
//! - the C# safety rules: Treyarch backups with hash-checked copies, paths kept inside the root, no deleting through
//!   links, stale files put back, installer-made folders pruned, receipts following a moved Steam library.

mod cleanup;
mod engine;
mod fsops;
mod inspect;
mod install;
mod journal;
mod layout;
mod receipt;
mod release;
pub mod setup_lock;
mod uninstall;

pub use cleanup::{Offer, WRITTEN_BY, record_path};
pub use engine::{Engine, Error, GdtdbRunner, product_at, run_gdtdb};
pub use fsops::{BACKUPS, BlockReason, OLD_SUFFIX, backup_rel};
pub use inspect::{Inspection, State, compare};
pub use journal::{Fault, STASH};
pub use layout::{Options, Target, defaults, effective, holds, targets};
pub use receipt::{MIGRATED, ProxyPair, Receipt, ReceiptFile, SCHEMA as RECEIPT_SCHEMA, Store};
pub use release::{Release, ReleaseError, parse_name};
pub use setup_lock::{LockError, SetupLock};
