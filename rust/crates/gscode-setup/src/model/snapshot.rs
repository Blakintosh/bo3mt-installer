//! Everything the view model knows about the machine, gathered in one pass off the UI thread (`services::gather`)
//! and handed in whole. Tests build these by hand.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gsi_engine::{Options, State};
use gsi_manifest::ComponentId;
use gsi_resolve::{Catalogue, Facts};

/// What the setup is: from the payload, fixed for the run.
#[derive(Debug, Clone, PartialEq)]
pub struct Bundle {
    pub id: String,
    pub title: String,
    pub summary: String,
    /// The version of the release that carries the first root.
    pub version: String,
    /// The name of that release (`apex`, `blackbird`, `mt-patches`).
    pub release: String,
    pub icon: Option<PathBuf>,
    pub icon_name: Option<String>,
    pub roots: Vec<ComponentId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Game {
    /// The first read hasn't finished.
    Looking,
    /// Not in any Steam library and never chosen.
    NotFound,
    /// The user chose a folder without `BlackOps3.exe`.
    NotGame(PathBuf),
    /// The game is there but the Mod Tools aren't.
    NoModTools(PathBuf),
    Ready(PathBuf),
}

impl Game {
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Looking | Self::NotFound => None,
            Self::NotGame(p) | Self::NoModTools(p) | Self::Ready(p) => Some(p),
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }
}

/// One carried component as the engine sees it in this folder (the C# setup's states).
#[derive(Debug, Clone, PartialEq)]
pub struct Inspected {
    pub state: State,
    /// The receipt's version, or a newer one an app updated itself to.
    pub installed: Option<String>,
    /// The receipt's folder (for Elsewhere).
    pub root: Option<PathBuf>,
    /// Treyarch files its uninstall puts back (`ispc_texcomp64r.dll`).
    pub restores: Vec<String>,
    /// The options the receipt recorded (Apex's mode).
    pub options: Options,
}

impl Inspected {
    pub fn new(state: State) -> Self {
        Self { state, installed: None, root: None, restores: Vec::new(), options: Options::new() }
    }

    pub fn installed(version: &str) -> Self {
        Self { installed: Some(version.to_owned()), ..Self::new(State::Installed) }
    }

    pub fn has_receipt(&self) -> bool {
        !matches!(self.state, State::NeedsGame | State::NotInstalled | State::Unreadable)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub bundle: Bundle,
    pub game: Game,
    pub catalogue: Catalogue,
    pub facts: Facts,
    /// Every carried component, by id. Missing means not installed.
    pub inspected: BTreeMap<ComponentId, Inspected>,
    /// Running as administrator: a refused write is then final.
    pub elevated: bool,
    /// The single product's "Also delete …" offer, once it's installed.
    pub cleanup: Option<String>,
    /// The single product's option defaults for this folder (Apex: alongside when Blackbird is there).
    pub option_defaults: Options,
    /// Blackbird is the launcher in the game folder (`bin\modlauncher.exe`'s ProductName), so the setup can offer to
    /// hand its release to Blackbird's module manager.
    pub blackbird: bool,
}

impl Snapshot {
    pub fn state(&self, id: &ComponentId) -> State {
        self.inspected
            .get(id)
            .map_or(if self.game.path().is_some() { State::NotInstalled } else { State::NeedsGame }, |i| i.state)
    }

    pub fn is_installed(&self, id: &ComponentId) -> bool {
        self.inspected.get(id).is_some_and(Inspected::has_receipt)
    }

    pub fn name(&self, id: &ComponentId) -> String {
        self.catalogue
            .get(id)
            .map(|o| o.component.name.clone())
            .or_else(|| self.facts.installed.get(id).map(|i| i.component.name.clone()))
            .or_else(|| gsi_resolve::KNOWN_EXTERNALS.iter().find(|k| k.id == id.as_str()).map(|k| k.name.to_owned()))
            .unwrap_or_else(|| id.to_string())
    }
}
