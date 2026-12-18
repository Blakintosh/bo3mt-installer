//! Test helpers: a temp folder per test with its own LOCALAPPDATA and fake Black Ops III folders, stand-in Treyarch
//! files, and small release zips built in memory. Nothing outside the temp folder is written; the only files read from
//! the machine are a few Windows exes, copied as stand-ins for our products because they carry a version resource.

#![allow(dead_code, clippy::unwrap_used, clippy::panic, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use gsi_engine::{Engine, Options, Release};
use gsi_facts::{sha256_bytes, sha256_file};
use gsi_manifest::{ComponentId, Manifest, RelPath, parse};

pub const LAUNCHER: &str = "bin/modlauncher.exe";
pub const STEAM_DLL: &str = "bin/steam/steam_api64.dll";
pub const SND_CONVERT: &str = "sound/snd_convert.exe";
pub const LIBFLAC: &str = "sound/libFLAC.dll";
pub const APE: &str = "bin/asseteditor_modtools.exe";
pub const APEX_EXE: &str = "bin/Apex.exe";
pub const DRAGON: &str = "bin/dragon.exe";
pub const HELPER: &str = "bin/stocklib/stocklib.exe";
pub const PLUGIN: &str = "bin/plugins/StockLibrary/StockLibrary.dll";
pub const INI: &str = "bin/plugins/StockLibrary/StockLibrary.ini";
pub const PLUGIN_HOST: &str = "bin/plugins/RadiantPlugins.dll";

/// The Treyarch files the setups replace.
pub const ORIGINALS: [&str; 4] = [LAUNCHER, APE, SND_CONVERT, LIBFLAC];

pub fn id(s: &str) -> ComponentId {
    ComponentId::new(s).unwrap()
}

pub fn rel(s: &str) -> RelPath {
    RelPath::new(s).unwrap()
}

pub fn path(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, s| p.join(s))
}

pub struct Fixture {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub local: PathBuf,
    pub engine: Engine,
    pub gdtdb_runs: std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>,
}

impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::Builder::new().prefix("gsi-shots-").tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let local = root.join("LocalAppData");
        std::fs::create_dir_all(&local).unwrap();
        let mut engine = Engine::new(&local);
        // The stand-in originals have no version info or signature, so vouch for them by hash, as the real Treyarch
        // files are.
        for r in ORIGINALS {
            for generation in 1..=3 {
                engine.originals.vouch(&sha256_bytes(&original(r, generation)));
            }
        }
        let runs = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = runs.clone();
        engine.gdtdb = Box::new(move |root: &Path| {
            record.lock().unwrap().push(root.to_path_buf());
            Ok(())
        });
        Self { _dir: dir, root, local, engine, gdtdb_runs: runs }
    }

    /// Throws unless `p` is inside the sandbox.
    pub fn guard(&self, p: &Path) {
        assert!(p.starts_with(&self.root), "refusing to touch {}: outside the sandbox", p.display());
    }

    /// A folder shaped like a Black Ops III install, with stand-in Treyarch files.
    pub fn game(&self, name: &str) -> PathBuf {
        self.game_with(name, true)
    }

    pub fn game_with(&self, name: &str, mod_tools: bool) -> PathBuf {
        let game = self.root.join("Steam").join(name).join("Call of Duty Black Ops III");
        write(&game, "BlackOps3.exe", b"fake BlackOps3");
        write(&game, "bin/steam_api64.dll", b"treyarch steam_api64 (must never change)");
        write(&game, "share/raw/readme.txt", b"unrelated file");
        write(&game, "sound/sound_config.txt", b"unrelated file");
        if mod_tools {
            write(&game, "bin/linker_modtools.exe", b"fake linker");
            for r in ORIGINALS {
                write(&game, r, &original(r, 1));
            }
        }
        game
    }

    pub fn vouch_for(&mut self, file: &Path) {
        self.engine.originals.vouch(&sha256_file(file).unwrap());
    }

    pub fn install(
        &self,
        release: &Release,
        component: &str,
        game: &Path,
        options: &Options,
    ) -> Result<Vec<String>, gsi_engine::Error> {
        self.guard(game);
        self.engine.install(release, &id(component), game, options)
    }

    pub fn uninstall(&self, component: &str) -> Result<Vec<String>, gsi_engine::Error> {
        if let Some(r) = self.engine.receipt(&id(component)).unwrap() {
            self.guard(&r.root);
        }
        self.engine.uninstall(&id(component), false)
    }
}

/// Stand-in bytes for Treyarch's file; generation 2+ is what a later Mod Tools update or verify would put back.
pub fn original(rel: &str, generation: u8) -> Vec<u8> {
    let seed = sha256_bytes(format!("{}:{generation}", rel.to_ascii_lowercase()).as_bytes());
    let mut bytes: Vec<u8> = seed.bytes().cycle().take(4096 + usize::from(generation)).collect();
    let tag = format!("treyarch {rel} v{generation}");
    bytes[..tag.len()].copy_from_slice(tag.as_bytes());
    bytes
}

pub fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let p = path(root, rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    if p.is_file() {
        gsi_facts::win32::clear_read_only(&p).unwrap();
    }
    std::fs::write(p, bytes).unwrap();
}

/// What an app's updater does: the file moves to `<file>.old` and the new build takes its place.
pub fn update_in_place(game: &Path, rel: &str, newer: &[u8]) {
    let p = path(game, rel);
    let old = PathBuf::from(format!("{}.old", p.display()));
    if old.exists() {
        std::fs::remove_file(&old).unwrap();
    }
    std::fs::rename(&p, &old).unwrap();
    std::fs::write(&p, newer).unwrap();
}

/// Copies a folder, hidden folders and attributes included.
pub fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    let attrs = gsi_facts::win32::attributes(from).unwrap();
    gsi_facts::win32::set_attributes(to, attrs).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let dest = to.join(e.file_name());
        if e.path().is_dir() {
            copy_tree(&e.path(), &dest);
        } else {
            std::fs::copy(e.path(), dest).unwrap();
        }
    }
}

pub fn delete_tree(dir: &Path) {
    if !dir.exists() {
        return;
    }
    for e in walk(dir) {
        if e.is_file() {
            gsi_facts::win32::clear_read_only(&e).unwrap();
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() && !gsi_facts::win32::is_reparse_point(&p) {
            out.extend(walk(&p));
        }
        out.push(p);
    }
    out
}

/// Every file (by hash) and every folder under `dir`, keyed by relative path with `\` (folders end in `\`).
pub type Snapshot = BTreeMap<String, String>;

pub fn snapshot(dir: &Path) -> Snapshot {
    let mut map = Snapshot::new();
    if !dir.exists() {
        return map;
    }
    for p in walk(dir) {
        let rel = p.strip_prefix(dir).unwrap().to_string_lossy().to_lowercase();
        if p.is_dir() {
            map.insert(format!("{rel}\\"), "dir".to_owned());
        } else {
            map.insert(rel, sha256_file(&p).unwrap());
        }
    }
    map
}

pub fn diff(expected: &Snapshot, actual: &Snapshot) -> String {
    let mut lines = Vec::new();
    for (k, v) in expected {
        match actual.get(k) {
            None => lines.push(format!("missing {k}")),
            Some(a) if a != v => lines.push(format!("changed {k}")),
            _ => {}
        }
    }
    lines.extend(actual.keys().filter(|k| !expected.contains_key(*k)).map(|k| format!("extra {k}")));
    lines.join("; ")
}

pub fn key(rel: &str) -> String {
    rel.replace('/', "\\").to_lowercase()
}

pub fn same_bytes(p: &Path, bytes: &[u8]) -> bool {
    p.is_file() && sha256_file(p).unwrap() == sha256_bytes(bytes)
}

pub fn backup_of(root: &Path, r: &str) -> PathBuf {
    path(root, &gsi_engine::backup_rel(&rel(r)))
}

/// The game folder's backups folders and what's in them.
pub fn backups_in(game: &Path) -> Snapshot {
    snapshot(game).into_iter().filter(|(k, _)| k.contains(".bo3mt-backups") || k.contains(".gscode-backups")).collect()
}

/// The copy kept of an unrecognised file at `rel`, if any.
pub fn replaced_copy(root: &Path, r: &str) -> Option<PathBuf> {
    let backup = backup_of(root, r);
    let dir = backup.parent()?;
    let name = format!("{}.replaced-", backup.file_name()?.to_string_lossy()).to_lowercase();
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with(&name)))
}

pub fn options(pairs: &[(&str, &str)]) -> Options {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

pub fn no_options() -> Options {
    Options::new()
}

// ── Release zips ──────────────────────────────────────────────────

/// The manifests for the five products released before manifests existed.
pub fn fixture(release: &str) -> Option<Manifest> {
    let text = match release {
        "ultrasound" => include_str!("../fixtures/products/ultrasound.components.json"),
        "blackbird" => include_str!("../fixtures/products/blackbird.components.json"),
        "apex" => include_str!("../fixtures/products/apex.components.json"),
        "dragon" => include_str!("../fixtures/products/dragon.components.json"),
        "stocklib" => include_str!("../fixtures/products/stocklib.components.json"),
        _ => return None,
    };
    Some(parse(text.as_bytes()).unwrap())
}

/// A stand-in for one of our exes: a copy of a Windows exe (so it has version info: a product and company), with a tag
/// appended so each build hashes differently. Builds from the same `base` are the same product.
pub fn versioned(base: &str, tag: &str) -> Vec<u8> {
    let mut bytes = std::fs::read(Path::new(r"C:\Windows\System32").join(base)).unwrap();
    bytes.extend_from_slice(format!("gsi-test-build {tag}").as_bytes());
    bytes
}

/// The Windows exe each product's stand-in is built from.
pub fn exe_base(release: &str) -> &'static str {
    match release {
        "ultrasound" => "PING.EXE",
        "blackbird" => "whoami.exe",
        "apex" => "hostname.exe",
        "dragon" => "where.exe",
        _ => "sort.exe",
    }
}

/// One of the five products at `version`, its files small stand-ins, with its fixture manifest. `variant` changes
/// the exe's bytes without changing the version (a rebuild).
pub fn product(release: &str, version: &str, variant: u8) -> Release {
    let tag = format!("{release} {version} {variant}");
    let exe = versioned(exe_base(release), &tag);
    let files: Vec<(&str, Vec<u8>)> = match release {
        "ultrasound" => vec![(SND_CONVERT, exe), (LIBFLAC, format!("libflac from {tag}").into_bytes())],
        "blackbird" => vec![(LAUNCHER, exe), (STEAM_DLL, versioned("version.dll", "steam_api64"))],
        "apex" => vec![(APEX_EXE, exe)],
        "dragon" => vec![(DRAGON, exe)],
        _ => vec![
            (HELPER, exe),
            (PLUGIN, format!("plugin {tag}").into_bytes()),
            (INI, b"[stock]\r\nverbose=0\r\n".to_vec()),
        ],
    };
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (*p, b.as_slice())).collect();
    zip_release(release, version, &refs, None, fixture(release).as_ref())
}

/// A copy of `basis` at another version. `change` gets each file (by its zip path) and returns new bytes, the same
/// bytes, or None to drop it.
pub fn derive(basis: &Release, version: &str, change: impl Fn(&str, Vec<u8>) -> Option<Vec<u8>>) -> Release {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(basis.zip_bytes())).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).unwrap();
        if e.is_dir() {
            continue;
        }
        let name = e.name().to_owned();
        let mut data = Vec::new();
        std::io::Read::read_to_end(&mut e, &mut data).unwrap();
        if let Some(bytes) = change(&name, data) {
            out.start_file(name, opts).unwrap();
            out.write_all(&bytes).unwrap();
        }
    }
    let bytes = out.finish().unwrap().into_inner();
    let file = format!("{}-{version}-win-x64.zip", basis.name);
    let mut manifest = basis.manifest.clone();
    manifest.version = None;
    for f in manifest.components.iter_mut().flat_map(|c| &mut c.files) {
        f.sha256 = None;
        f.size = None;
    }
    Release::from_zip(bytes, &file, Some(&manifest)).unwrap()
}

/// A release zip built from files in memory. `inner` is a manifest packed inside it (as `<name>.json`); `fallback`
/// is the one the setup supplies for a zip without.
pub fn zip_release(
    name: &str,
    version: &str,
    files: &[(&str, &[u8])],
    inner: Option<&str>,
    fallback: Option<&Manifest>,
) -> Release {
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (p, bytes) in files {
        out.start_file(*p, opts).unwrap();
        out.write_all(bytes).unwrap();
    }
    if let Some(m) = inner {
        out.start_file(format!("{name}.json"), opts).unwrap();
        out.write_all(m.as_bytes()).unwrap();
    }
    let bytes = out.finish().unwrap().into_inner();
    Release::from_zip(bytes, &format!("{name}-{version}-win-x64.zip"), fallback).unwrap()
}

/// The bytes `release` installs at `rel` (its zip path).
pub fn payload_bytes(release: &Release, source: &str) -> Vec<u8> {
    release.read(&rel(source)).unwrap()
}

/// SHA-256 of every file the release ships, by zip path.
pub fn payload_hashes(release: &Release) -> BTreeMap<String, String> {
    release
        .components()
        .flat_map(|c| &c.files)
        .filter_map(|f| f.source_path())
        .map(|s| (s.to_string(), release.hash(s).unwrap().to_owned()))
        .collect()
}

// ── Blocking conditions ──────────────────────────────────────────

/// Holds `path` open for reading, as a running tool holds its files, until dropped.
pub fn hold(path: &Path) -> std::fs::File {
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0x1 | 0x4);
    }
    o.open(path).unwrap()
}

/// Runs `exe` (a copy of ping.exe) so it's locked the way a running modlauncher.exe is, until dropped.
pub struct Running(std::process::Child);

impl Drop for Running {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

pub fn run_stand_in(exe: &Path) -> Running {
    let child = std::process::Command::new(exe)
        .args(["-n", "120", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    Running(child)
}

/// Denies the current user creating files in `dir`, as a Program Files folder would, until dropped.
pub struct Denied(PathBuf, String);

impl Drop for Denied {
    fn drop(&mut self) {
        drop(std::process::Command::new("icacls").arg(&self.0).args(["/remove:d", &self.1]).output());
    }
}

pub fn deny_writes(dir: &Path) -> Denied {
    let user =
        String::from_utf8(std::process::Command::new("whoami").output().unwrap().stdout).unwrap().trim().to_owned();
    let out =
        std::process::Command::new("icacls").arg(dir).args(["/deny", &format!("{user}:(WD,AD,DC)")]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    Denied(dir.to_path_buf(), user)
}

/// Apex whose "Blackbird is there" default reads the stand-in Blackbird's product name (a Windows exe's), since the
/// stand-ins can't carry Blackbird's own version resource.
pub fn apex_for_stand_ins(version: &str) -> Release {
    let apex = product("apex", version, 0);
    let bb_name = {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("bb.exe");
        std::fs::write(&p, versioned(exe_base("blackbird"), "probe")).unwrap();
        gsi_facts::originals::product_of(&p).0.unwrap()
    };
    let mut m = apex.manifest.clone();
    if let Some(gsi_manifest::Condition::ProductName { is, .. }) = m.components[0].options[0].defaults[0].when.as_mut()
    {
        *is = bb_name;
    }
    apex.with_manifest(m)
}
