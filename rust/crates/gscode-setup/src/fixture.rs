//! The machine states the tests and the Chase stories start from, over the real 0.1.0 manifests: Blak Shaders with
//! the mt-patches hooks and TessTopology, and the five products as single-product setups. Built by hand: no disk.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // allow: fixed fixtures that must parse

use std::collections::BTreeMap;
use std::path::PathBuf;

use gsi_engine::{Options, State};
use gsi_manifest::{ComponentId, Manifest, PeTimestamp, RelPath, Sha256, Version, parse};
use gsi_resolve::{
    Catalogue, External, Facts, ForeignFile, InstallRequest, Installed, RequestedBy, Step, ToolFingerprint,
    resolve_install,
};

use crate::model::{Bundle, Game, Inspected, SetupModel, Snapshot};

const MT_PATCHES: &[u8] = include_bytes!("../../gsi-manifest/tests/fixtures/mt-patches-0.1.0.packed.json");
const BLAK_SHADERS: &[u8] = include_bytes!("../../gsi-manifest/tests/fixtures/blak-shaders-0.1.0.packed.json");
const TESS_TOPOLOGY: &[u8] = include_bytes!("../../gsi-manifest/tests/fixtures/tess-topology.components.json");
const ULTRASOUND: &[u8] = include_bytes!("../../gsi-engine/tests/fixtures/products/ultrasound.components.json");
const APEX: &[u8] = include_bytes!("../../gsi-engine/tests/fixtures/products/apex.components.json");

const LINKER_SHA: &str = "ed408aa97f323c931032233a663e6ddfb7cb68d7111be0197e94e28c123186d0";
const COD2MAP_SHA: &str = "201a6b31072f74cfacab944014d446185570608e37e556132cc00db3f9db8efd";
const GAME: &str = r"D:\SteamLibrary\steamapps\common\Call of Duty Black Ops III";

pub fn id(s: &str) -> ComponentId {
    ComponentId::new(s).unwrap()
}

fn path(s: &str) -> RelPath {
    RelPath::new(s).unwrap()
}

fn manifest(bytes: &[u8], version: &str) -> Manifest {
    let mut m = parse(bytes).unwrap();
    m.version.get_or_insert_with(|| Version::parse(version).unwrap());
    m
}

/// A machine for one bundle, changed a step at a time.
#[derive(Debug, Clone)]
pub struct Fixture {
    pub snap: Snapshot,
}

impl Fixture {
    /// The Blak Shaders setup on stock January 2020 tools with MTPlugins, nothing of ours installed.
    pub fn shaders() -> Self {
        let catalogue = Catalogue::from_manifests(&[
            manifest(MT_PATCHES, "0.1.0"),
            manifest(BLAK_SHADERS, "0.1.0"),
            manifest(TESS_TOPOLOGY, "0.1.0"),
        ])
        .unwrap();
        let mut facts = Facts::default();
        facts.tools.insert(
            path("bin/linker_modtools.exe"),
            ToolFingerprint { sha256: Sha256::new(LINKER_SHA).unwrap(), pe_timestamp: None },
        );
        facts.tools.insert(
            path("bin/cod2map64.exe"),
            ToolFingerprint { sha256: Sha256::new(COD2MAP_SHA).unwrap(), pe_timestamp: Some(PeTimestamp(0x5df4_499b)) },
        );
        facts.externals.insert(id("mtplugins"), External::default());
        Self::over(
            catalogue,
            facts,
            "blak-shaders",
            "Blak Shaders",
            "Custom shaders and techsets for the game, Radiant and APE. Tick the ones you want.",
            &["blak-tessellation", "blak-parallax", "blak-frosted-glass"],
        )
    }

    /// The standalone map compiler hook setup: mt-patches with `mtp-cod2map` as its one root.
    pub fn hook() -> Self {
        let mut f = Self::shaders();
        f.snap.bundle = Bundle {
            id: "mtp-cod2map".to_owned(),
            title: "Map compiler hook".to_owned(),
            summary: "Loads plugins into cod2map. Treyarch's DLL is kept, and uninstalling puts it back.".to_owned(),
            version: "0.1.0".to_owned(),
            release: "mt-patches".to_owned(),
            icon: None,
            icon_name: Some("mt-patches".to_owned()),
            roots: vec![id("mtp-cod2map")],
        };
        f
    }

    pub fn ultrasound() -> Self {
        Self::product(ULTRASOUND, "Ultrasound", "Faster sound linking, with long-standing snd_convert bugs fixed.")
    }

    pub fn apex() -> Self {
        let mut f = Self::product(APEX, "Apex", "Edit GDT assets with live previews.");
        f.snap.option_defaults = Options::from([("mode".to_owned(), "replace".to_owned())]);
        f
    }

    fn product(bytes: &[u8], title: &str, summary: &str) -> Self {
        let m = manifest(bytes, "1.2.0");
        let root = m.components[0].id.to_string();
        let catalogue = Catalogue::from_manifests(&[m]).unwrap();
        Self::over(catalogue, Facts::default(), &root, title, summary, &[&root])
    }

    fn over(catalogue: Catalogue, facts: Facts, bundle: &str, title: &str, summary: &str, roots: &[&str]) -> Self {
        let version =
            roots.first().and_then(|r| catalogue.get(&id(r))).map(|o| o.version.to_string()).unwrap_or_default();
        Self {
            snap: Snapshot {
                bundle: Bundle {
                    id: bundle.to_owned(),
                    title: title.to_owned(),
                    summary: summary.to_owned(),
                    version,
                    release: bundle.to_owned(),
                    icon: None,
                    icon_name: Some(bundle.to_owned()),
                    roots: roots.iter().map(|r| id(r)).collect(),
                },
                game: Game::Ready(PathBuf::from(GAME)),
                catalogue,
                facts,
                inspected: BTreeMap::new(),
                elevated: false,
                cleanup: None,
                option_defaults: Options::new(),
                blackbird: false,
            },
        }
    }

    /// Blackbird is the launcher in the game folder.
    pub fn blackbird(mut self) -> Self {
        self.snap.blackbird = true;
        self
    }

    /// The setup is Blackbird's own.
    pub fn as_release(mut self, release: &str) -> Self {
        self.snap.bundle.release = release.to_owned();
        self
    }

    pub fn dragon(mut self) -> Self {
        self.snap.facts.externals.insert(id("dragon"), External { version: Some(Version::new(1, 4, 0)) });
        self
    }

    pub fn without_mtplugins(mut self) -> Self {
        self.snap.facts.externals.remove(&id("mtplugins"));
        self
    }

    /// Someone else's proxy in `bin\jansson64r.dll` (the private linker hook).
    pub fn foreign_linker_hook(mut self) -> Self {
        self.snap.facts.foreign.insert(path("bin/jansson64r.dll"), ForeignFile { product_name: None });
        self
    }

    /// A Mod Tools update: neither tool is the build the hooks patch.
    pub fn tools_updated(mut self) -> Self {
        for fp in self.snap.facts.tools.values_mut() {
            fp.sha256 = Sha256::new("0".repeat(64)).unwrap();
        }
        self
    }

    pub fn running(mut self, names: &[&str]) -> Self {
        self.snap.facts.running.extend(names.iter().map(|n| (*n).to_owned()));
        self
    }

    pub fn game(mut self, game: Game) -> Self {
        self.snap.game = game;
        self
    }

    pub fn elevated(mut self) -> Self {
        self.snap.elevated = true;
        self
    }

    /// `rows` installed by this setup as the engine would leave them: the receipts and their states.
    pub fn installed(mut self, rows: &[&str]) -> Self {
        let request = InstallRequest {
            explicit: rows.iter().map(|r| id(r)).collect(),
            take_recommended: true,
            declined: Default::default(),
        };
        let plan = resolve_install(&self.snap.catalogue, &self.snap.facts, &request).plan;
        for step in plan.steps {
            if let Step::Install { id, version, requested_by } | Step::Upgrade { id, to: version, requested_by, .. } =
                step
            {
                self = self.receipt(id.as_str(), &version.to_string(), requested_by);
            }
        }
        self
    }

    /// One receipt, as the user's own choice or requested by `by`.
    pub fn receipt(mut self, component: &str, version: &str, requested_by: RequestedBy) -> Self {
        let c = id(component);
        let installed_component = self
            .snap
            .catalogue
            .get(&c)
            .map(|o| o.component.clone())
            .unwrap_or_else(|| panic!("{component} isn't in the catalogue"));
        self.snap.facts.installed.insert(
            c.clone(),
            Installed { version: Version::parse(version).unwrap(), requested_by, component: installed_component },
        );
        let mut inspected = Inspected::installed(version);
        inspected.root = Some(PathBuf::from(GAME));
        if self.snap.inspected.get(&c).is_none_or(|i| i.state == State::Installed) {
            self.snap.inspected.insert(c, inspected);
        }
        self
    }

    /// Sets one component's engine state (Reset, Incomplete, …), keeping its receipt.
    pub fn state(mut self, component: &str, state: State) -> Self {
        let entry = self.snap.inspected.entry(id(component)).or_insert_with(|| Inspected::new(state));
        entry.state = state;
        self
    }

    pub fn with(mut self, component: &str, f: impl FnOnce(&mut Inspected)) -> Self {
        if let Some(i) = self.snap.inspected.get_mut(&id(component)) {
            f(i);
        }
        self
    }

    pub fn model(self) -> SetupModel {
        SetupModel::new(self.snap)
    }
}

/// The user's own choice.
pub fn by_user() -> RequestedBy {
    RequestedBy::user()
}

/// Requested by `components`.
pub fn by(components: &[&str]) -> RequestedBy {
    RequestedBy { user: false, components: components.iter().map(|c| id(c)).collect() }
}
