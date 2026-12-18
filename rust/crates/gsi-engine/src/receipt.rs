//! Each game installation has one v3 receipt per installed component.
//! Global v1 and v2 receipts migrate using their own recorded game roots.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gsi_manifest::{Component, ComponentId, RelPath};
use gsi_resolve::RequestedBy;
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "bo3mt.receipt/3";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub schema: String,
    pub component: ComponentId,
    /// The release it came from (`mt-patches`, `apex`).
    pub release: String,
    /// Empty until every file is written: a receipt left like this means the install was interrupted.
    pub version: String,
    pub root: PathBuf,
    /// Unix seconds.
    #[serde(default)]
    pub installed_at: u64,
    #[serde(default)]
    pub requested_by: RequestedBy,
    /// The choices it was installed with (Apex's mode).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
    /// The manifest entry it was installed from, so the resolver can check it without the setup that installed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<Component>,
    #[serde(default)]
    pub files: Vec<ReceiptFile>,
    /// Folders we created (absolute), so uninstall removes those and no others.
    #[serde(default)]
    pub directories: Vec<PathBuf>,
    /// We wrote `BO3ModTools\components\<hash>\<id>.json`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub registered: bool,
}

impl Receipt {
    pub fn new(component: ComponentId, release: &str, root: &Path) -> Self {
        Self {
            schema: SCHEMA.to_owned(),
            component,
            release: release.to_owned(),
            version: String::new(),
            root: root.to_path_buf(),
            installed_at: 0,
            requested_by: RequestedBy::default(),
            options: BTreeMap::new(),
            manifest: None,
            files: Vec::new(),
            directories: Vec::new(),
            registered: false,
        }
    }

    pub fn is_complete(&self) -> bool {
        !self.version.is_empty()
    }

    pub fn file(&self, rel: &RelPath) -> Option<&ReceiptFile> {
        self.files.iter().find(|f| &f.path == rel)
    }

    pub fn remove_file(&mut self, rel: &RelPath) {
        self.files.retain(|f| &f.path != rel);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptFile {
    /// Relative to the receipt's root.
    pub path: RelPath,
    /// What we wrote (for a kept settings file: what we last wrote, or the default).
    pub sha256: String,
    /// Treyarch's original is held as a backup.
    #[serde(default)]
    pub backed_up: bool,
    /// Checked before the backup is restored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_sha256: Option<String>,
    /// Relative to the game root so a moved library still resolves. Both reserved
    /// backup directories are deliberately excluded from [`RelPath`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
    /// Version-info product and company of what we wrote: a file with the same is still ours after an in-place update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub company: Option<String>,
    /// A settings file the user edits: never replaced, removed only while it's as shipped.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub user_file: bool,
    /// What the release shipped, when the app has since updated the file in place and `sha256` was refreshed to the
    /// updated file's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shipped_sha256: Option<String>,
    /// For a proxy: the stock file moved beside it, which moves with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<ProxyPair>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProxyPair {
    /// `bin/jansson64r_orig.dll`.
    pub orig: RelPath,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct Store {
    pub dir: PathBuf,
    pub v2_dir: PathBuf,
    pub v1_dir: PathBuf,
}

pub const MIGRATED: &str = ".migrated-to-v3";

impl Store {
    pub fn new(local: &Path) -> Self {
        let old = local.join("gscode");
        Self {
            dir: local.join("BO3ModTools/receipts"),
            v2_dir: old.join("setup/receipts"),
            v1_dir: old.join("installer/receipts"),
        }
    }

    pub fn path(&self, root: &Path, id: &ComponentId) -> PathBuf {
        self.dir.join(gsi_facts::install_hash(root)).join(format!("{id}.json"))
    }

    fn dirs(&self) -> std::io::Result<Vec<PathBuf>> {
        let mut dirs = vec![];
        if self.dir.is_dir() {
            for entry in std::fs::read_dir(&self.dir)? {
                let e = entry?;
                let name = e.file_name();
                let name = name.to_string_lossy();
                if name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit()) && e.file_type()?.is_dir() {
                    dirs.push(e.path())
                }
            }
        }
        dirs.sort();
        Ok(dirs)
    }

    fn legacy(&self, id: &ComponentId) -> [PathBuf; 2] {
        [&self.v2_dir, &self.v1_dir].map(|d| d.join(format!("{id}.json")))
    }

    fn migrate(&self, id: &ComponentId) -> std::io::Result<()> {
        for (i, p) in self.legacy(id).into_iter().enumerate() {
            if !p.is_file() {
                continue;
            }
            let bytes = std::fs::read(&p)?;
            let Ok(text) = std::str::from_utf8(&bytes) else {
                set_aside(&p)?;
                continue;
            };
            let text = text.trim_start_matches('\u{feff}');
            let r = if i == 0 {
                serde_json::from_str::<Receipt>(text).ok().filter(|r| r.schema == "gscode.receipt/2").map(|mut r| {
                    r.schema = SCHEMA.into();
                    r
                })
            } else {
                from_v1(text, id)
            };
            let Some(r) = r.filter(|r| valid(r, id)) else {
                set_aside(&p)?;
                continue;
            };
            // Never overwrite a newer receipt, including after a crash before rename.
            if !self.path(&r.root, id).exists() {
                self.save(&r)?;
            }
            std::fs::rename(&p, p.with_file_name(format!("{id}.json{MIGRATED}")))?;
        }
        Ok(())
    }

    fn read(&self, path: &Path, id: &ComponentId) -> std::io::Result<Option<Receipt>> {
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = std::fs::read(path)?;
        match serde_json::from_slice::<Receipt>(&bytes) {
            Ok(r) if valid(&r, id) && self.path(&r.root, id) == path => Ok(Some(r)),
            _ => {
                set_aside(path)?;
                Ok(None)
            }
        }
    }

    pub fn load_for(&self, root: &Path, id: &ComponentId) -> std::io::Result<Option<Receipt>> {
        self.migrate(id)?;
        self.read(&self.path(root, id), id)
    }

    pub(crate) fn for_component(&self, id: &ComponentId) -> std::io::Result<Vec<Receipt>> {
        self.migrate(id)?;
        let mut receipts = Vec::new();
        for dir in self.dirs()? {
            if let Some(r) = self.read(&dir.join(format!("{id}.json")), id)? {
                receipts.push(r);
            }
        }
        Ok(receipts)
    }
    /// Legacy callers may omit the game only when the component is unambiguous.
    pub fn load(&self, id: &ComponentId) -> std::io::Result<Option<Receipt>> {
        let mut receipts = self.for_component(id)?;
        if receipts.len() > 1 {
            return Err(std::io::Error::other(format!(
                "{id} is installed in multiple game folders. Specify a game folder"
            )));
        }
        Ok(receipts.pop())
    }

    fn markers(&self, root: Option<&Path>, id: &ComponentId) -> Vec<PathBuf> {
        let mut paths = self.legacy(id).to_vec();
        if let Some(root) = root {
            paths.push(self.path(root, id))
        } else {
            paths.extend(self.dirs().unwrap_or_default().iter().map(|d| d.join(format!("{id}.json"))))
        }
        paths.iter().map(|p| corrupt_path(p)).collect()
    }

    pub fn unreadable_for(&self, root: Option<&Path>, id: &ComponentId) -> bool {
        self.markers(root, id).iter().any(|p| p.is_file())
    }

    pub fn is_unreadable(&self, id: &ComponentId) -> bool {
        self.unreadable_for(None, id)
    }

    pub fn clear_unreadable(&self, root: &Path, id: &ComponentId) -> std::io::Result<()> {
        for p in self.markers(Some(root), id) {
            remove_if_exists(&p)?
        }
        Ok(())
    }

    pub fn all(&self) -> std::io::Result<Vec<Receipt>> {
        let mut out = vec![];
        for dir in [&self.v2_dir, &self.v1_dir] {
            for id in ids(dir)? {
                self.migrate(&id)?
            }
        }
        for dir in self.dirs()? {
            for id in ids(&dir)? {
                if let Some(r) = self.read(&dir.join(format!("{id}.json")), &id)? {
                    out.push(r)
                }
            }
        }
        Ok(out)
    }

    pub fn save(&self, r: &Receipt) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(r).map_err(std::io::Error::other)?;
        write_atomic(&self.path(&r.root, &r.component), &json)
    }

    pub fn delete_for(&self, root: &Path, id: &ComponentId) -> std::io::Result<()> {
        let p = self.path(root, id);
        remove_if_exists(&p)?;
        if let Some(d) = p.parent() {
            let _ = std::fs::remove_dir(d);
        }
        Ok(())
    }

    pub fn delete(&self, id: &ComponentId) -> std::io::Result<()> {
        if let Some(r) = self.load(id)? {
            self.delete_for(&r.root, id)?
        }
        Ok(())
    }

    pub(crate) fn restore_raw(&self, root: Option<&Path>, id: &ComponentId, raw: Option<&str>) -> std::io::Result<()> {
        // Pre-v3 journals snapshot the global v2 file.
        let path = root.map_or_else(|| self.legacy(id)[0].clone(), |r| self.path(r, id));
        match raw {
            Some(text) => write_atomic(&path, text.as_bytes()),
            None => match root {
                Some(r) => self.delete_for(r, id),
                None => remove_if_exists(&path),
            },
        }
    }
}

fn ids(dir: &Path) -> std::io::Result<Vec<ComponentId>> {
    let mut out = Vec::new();
    if dir.is_dir() {
        for e in std::fs::read_dir(dir)? {
            let name = e?.file_name();
            if let Some(stem) = name.to_string_lossy().strip_suffix(".json")
                && let Ok(id) = ComponentId::new(stem)
            {
                out.push(id)
            }
        }
    }
    out.sort();
    Ok(out)
}

fn valid(r: &Receipt, id: &ComponentId) -> bool {
    r.schema == SCHEMA
        && &r.component == id
        && !r.root.as_os_str().is_empty()
        && r.files.iter().all(|f| !f.sha256.is_empty())
}

fn corrupt_path(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.corrupt", path.display()))
}

fn set_aside(path: &Path) -> std::io::Result<()> {
    let corrupt = corrupt_path(path);
    remove_if_exists(&corrupt)?;
    std::fs::rename(path, corrupt)
}

fn remove_if_exists(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(tmp, path)
}

/// The C# `Receipt` (PascalCase, backslash paths), as every setup up to P2 wrote it.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct V1 {
    product_id: String,
    version: Option<String>,
    root: String,
    #[serde(default)]
    files: Option<Vec<V1File>>,
    #[serde(default)]
    directories: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct V1File {
    path: String,
    sha256: String,
    #[serde(default)]
    backed_up: bool,
    backup_sha256: Option<String>,
    backup_path: Option<String>,
    product: Option<String>,
    company: Option<String>,
    #[serde(default)]
    user_file: bool,
}

fn rel(path: &str) -> Option<RelPath> {
    RelPath::new(path.replace('\\', "/")).ok()
}

/// A v1 receipt as v3. Every v1 install was the user's own choice, and v1 recorded neither options nor manifests:
/// Apex's mode is read back from its files.
pub fn from_v1(text: &str, id: &ComponentId) -> Option<Receipt> {
    let v1: V1 = serde_json::from_str(text).ok()?;
    let (files, directories) = (v1.files?, v1.directories?);
    if v1.product_id != id.as_str()
        || v1.root.is_empty()
        || files.iter().any(|f| f.path.is_empty() || f.sha256.is_empty())
    {
        return None;
    }
    let mut r = Receipt::new(id.clone(), id.as_str(), Path::new(&v1.root));
    r.version = v1.version?;
    r.requested_by = RequestedBy::user();
    for f in files {
        r.files.push(ReceiptFile {
            path: rel(&f.path)?,
            sha256: f.sha256.to_ascii_lowercase(),
            backed_up: f.backed_up,
            backup_sha256: f.backup_sha256.map(|s| s.to_ascii_lowercase()),
            backup_path: f.backup_path.map(|p| p.replace('\\', "/")),
            product: f.product,
            company: f.company,
            user_file: f.user_file,
            shipped_sha256: None,
            proxy: None,
        });
    }
    r.directories = directories.into_iter().map(PathBuf::from).collect();
    if id.as_str() == "apex" {
        let mode = if r.files.iter().any(|f| f.path.as_str().eq_ignore_ascii_case("bin/asseteditor_modtools.exe")) {
            Some("replace")
        } else if r.files.iter().any(|f| f.path.as_str().eq_ignore_ascii_case("bin/Apex.exe")) {
            Some("alongside")
        } else {
            None
        };
        if let Some(mode) = mode {
            r.options.insert("mode".to_owned(), mode.to_owned());
        }
    }
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> ComponentId {
        ComponentId::new(s).unwrap()
    }

    const V1_BLACKBIRD: &str = r#"{
  "ProductId": "blackbird", "Version": "0.9.0", "Root": "C:\\Games\\BO3", "InstalledAt": "2026-10-01T10:00:00+01:00",
  "Files": [
    { "Path": "bin\\modlauncher.exe", "Sha256": "AB", "BackedUp": true, "BackupSha256": "CD",
      "BackupPath": "bin\\.gscode-backups\\modlauncher.exe", "Product": "Blackbird", "Company": "modlauncher", "UserFile": false },
    { "Path": "bin\\steam\\steam_api64.dll", "Sha256": "EF", "BackedUp": false, "BackupSha256": null, "BackupPath": null,
      "Product": null, "Company": null, "UserFile": false }
  ],
  "Directories": [ "C:\\Games\\BO3\\bin\\steam" ]
}"#;

    #[test]
    fn migrates_v2_to_recorded_install_without_overwriting_another() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path());
        let component = id("demo");
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        let mut old = Receipt::new(component.clone(), "demo", &first);
        old.schema = "gscode.receipt/2".into();
        old.version = "1.0.0".into();
        old.options.insert("mode".into(), "replace".into());
        let legacy = temp.path().join("gscode/setup/receipts/demo.json");
        write_atomic(&legacy, &serde_json::to_vec(&old).unwrap()).unwrap();
        let current = Receipt::new(component.clone(), "demo", &second);
        store.save(&current).unwrap();
        assert_eq!(store.load_for(&second, &component).unwrap(), Some(current));
        let path = temp.path().join("BO3ModTools/receipts").join(gsi_facts::install_hash(&first)).join("demo.json");
        let upgraded: Receipt = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(upgraded.schema, "bo3mt.receipt/3");
        assert_eq!(upgraded.options, old.options);
        assert!(!legacy.exists());
        assert_eq!(store.all().unwrap().len(), 2);
        old.version = "stale".into();
        write_atomic(&legacy, &serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!(store.load_for(&first, &component).unwrap(), Some(upgraded));
    }

    #[test]
    fn migrates_v1_once_and_sets_it_aside() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        std::fs::create_dir_all(&store.v1_dir).unwrap();
        std::fs::write(store.v1_dir.join("blackbird.json"), V1_BLACKBIRD).unwrap();
        let r = store.load(&id("blackbird")).unwrap().unwrap();
        assert_eq!(r.version, "0.9.0");
        assert_eq!(r.files[0].path.as_str(), "bin/modlauncher.exe");
        assert_eq!(r.files[0].backup_sha256.as_deref(), Some("cd"));
        assert!(r.requested_by.user);
        assert!(store.path(&r.root, &r.component).is_file());
        assert_eq!(r.schema, "bo3mt.receipt/3");
        assert!(!store.v1_dir.join("blackbird.json").exists());
        assert!(store.v1_dir.join(format!("blackbird.json{MIGRATED}")).exists());
        assert_eq!(store.load(&id("blackbird")).unwrap().unwrap(), r, "read back as v3");
    }

    #[test]
    fn corrupt_receipts_are_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        for (name, text) in [("ultrasound", ""), ("apex", "{\"schema\": \"gscode.rec")] {
            std::fs::create_dir_all(&store.v2_dir).unwrap();
            std::fs::write(store.v2_dir.join(format!("{name}.json")), text).unwrap();
            assert_eq!(store.load(&id(name)).unwrap(), None);
            assert!(store.is_unreadable(&id(name)));
            store.clear_unreadable(dir.path(), &id(name)).unwrap();
            assert!(!store.is_unreadable(&id(name)));
        }
        std::fs::create_dir_all(&store.v1_dir).unwrap();
        std::fs::write(store.v1_dir.join("dragon.json"), "{\"ProductId\": \"dra").unwrap();
        assert_eq!(store.load(&id("dragon")).unwrap(), None);
        assert!(store.is_unreadable(&id("dragon")));
    }

    #[test]
    fn apex_mode_comes_back_from_v1_files() {
        let text = r#"{"ProductId":"apex","Version":"0.4.0","Root":"C:\\G","Files":[{"Path":"bin\\asseteditor_modtools.exe","Sha256":"AA","BackedUp":true}],"Directories":[]}"#;
        let r = from_v1(text, &id("apex")).unwrap();
        assert_eq!(r.options.get("mode").map(String::as_str), Some("replace"));
    }
}
