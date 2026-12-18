//! The IO side of the resolver's facts (port of `GameLocator.cs`, `Originals.cs` and the detection the design adds):
//! where the game is, which files are Treyarch's, which external products are there, the stock tools' fingerprints,
//! someone else's proxies and what is running.

pub mod detect;
pub mod hash;
pub mod locator;
pub mod originals;
pub mod win32;

pub use detect::{Inputs, blackbird, gather, is_blackbird};
pub use hash::{sha256_bytes, sha256_file};
pub use locator::{Locate, install_hash, is_game_folder};
pub use originals::Originals;
