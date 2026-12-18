//! What a setup says when it opens (port of `InstallEngine.Inspect`).

use std::path::Path;

use gsi_facts::originals::version_of;
use gsi_manifest::{ComponentId, Version};

use crate::fsops::{inside, paths_equal, sha};
use crate::install::is_ours;
use crate::layout::{Options, effective, targets};
use crate::receipt::Receipt;
use crate::release::Release;
use crate::{Engine, Error};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The game folder hasn't been found.
    NeedsGame,
    NotInstalled,
    Installed,
    UpdateAvailable,
    /// What's installed is newer than what this setup carries.
    NewerInstalled,
    /// Our files were replaced, usually by a Mod Tools verify or update.
    Reset,
    /// An install stopped part way; installing again completes it.
    Incomplete,
    /// Installed into a different Black Ops III folder than the current one.
    Elsewhere,
    /// Same version as this setup's, but different files: a rebuild of that version, or a different layout (Apex's
    /// other mode, the Stock Library's plugin after MTPlugins came or went).
    Rebuilt,
    /// The receipt couldn't be read (it was moved aside); installing again rebuilds it.
    Unreadable,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Inspection {
    pub state: State,
    pub receipt: Option<Receipt>,
    /// The receipt's version, or a newer one an app updated itself to in place.
    pub installed_version: Option<String>,
}

impl Engine {
    /// `options` are the ones the setup would install with now (empty: the receipt's, else the defaults).
    pub fn inspect(
        &self,
        release: &Release,
        id: &ComponentId,
        options: &Options,
        game: Option<&Path>,
    ) -> Result<Inspection, Error> {
        self.recover()?;
        let component =
            release.component(id).ok_or_else(|| Error::Invalid(format!("{id} isn't in {}", release.name)))?;
        let receipt = match game {
            Some(root) => self.receipt_for(root, id)?,
            None => self.receipt(id)?,
        };
        let Some(mut r) = receipt else {
            let state = if self.store.unreadable_for(game, id) {
                State::Unreadable
            } else if game.is_none() {
                State::NeedsGame
            } else {
                State::NotInstalled
            };
            return Ok(Inspection { state, receipt: None, installed_version: None });
        };
        for f in &mut r.files {
            if f.backed_up {
                f.backup_path = Some(crate::fsops::find_backup(&r.root, f)?);
            }
        }
        let found = |state, version: Option<String>, r: Receipt| {
            Ok(Inspection { state, receipt: Some(r), installed_version: version })
        };
        if let Some(g) = game
            && !paths_equal(&r.root, g)
        {
            let v = r.version.clone();
            return found(State::Elsewhere, Some(v), r);
        }
        if !r.is_complete() {
            return found(State::Incomplete, None, r);
        }
        // Hashed once: Apex's exe alone is well over 100 MB.
        let mut shas = Vec::new();
        for f in &r.files {
            let p = inside(&r.root, f.path.as_str())?;
            shas.push(if p.is_file() { Some(sha(&p)?) } else { None });
        }
        let all_ours = r.files.iter().zip(&shas).all(|(f, s)| {
            s.as_deref().is_some_and(|s| inside(&r.root, f.path.as_str()).is_ok_and(|p| is_ours(&p, f, Some(s))))
        });
        let proxies_whole = r
            .files
            .iter()
            .filter_map(|f| f.proxy.as_ref())
            .all(|p| inside(&r.root, p.orig.as_str()).is_ok_and(|o| o.is_file()));
        if !all_ours || !proxies_whole {
            let v = r.version.clone();
            return found(State::Reset, Some(v), r);
        }

        // The newest version among files the app updated in place since we installed them, else the receipt's.
        let mut installed = r.version.clone();
        let mut updated = false;
        for (f, s) in r.files.iter().zip(&shas) {
            let refreshed = f.shipped_sha256.is_some();
            if f.user_file || (!refreshed && s.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(&f.sha256))) {
                continue;
            }
            updated = true;
            if let Some(v) = inside(&r.root, f.path.as_str()).ok().and_then(|p| version_of(&p))
                && compare(&v, &installed) == std::cmp::Ordering::Greater
            {
                installed = v;
            }
        }
        let bundled = release.version.to_string();
        if bundled != installed {
            let state = if compare(&bundled, &installed) == std::cmp::Ordering::Less {
                State::NewerInstalled
            } else {
                State::UpdateAvailable
            };
            return found(state, Some(installed), r);
        }
        let opts = effective(component, &r.root, options, Some(&r.options));
        let wanted = targets(release, component, &r.root, &opts);
        let same_files = r.files.len() == wanted.len()
            && r.files.iter().all(|f| {
                wanted.iter().any(|t| t.rel == f.path && (f.user_file || t.sha256.eq_ignore_ascii_case(&f.sha256)))
            });
        if !updated && !same_files {
            return found(State::Rebuilt, Some(installed), r);
        }
        found(State::Installed, Some(installed), r)
    }
}

/// Dotted versions, ignoring any -suffix or +metadata; anything unparseable compares as newer than what it's compared
/// with (the C# rule, from the bundled side).
pub fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |v: &str| {
        let core = v.split(['-', '+']).next().unwrap_or_default();
        let parts: Vec<u64> = core.split('.').map(str::parse).collect::<Result<_, _>>().ok()?;
        (!parts.is_empty()).then_some(parts)
    };
    match (parse(a), parse(b)) {
        (Some(x), Some(y)) => {
            let len = x.len().max(y.len());
            let pad = |v: Vec<u64>| v.into_iter().chain(std::iter::repeat(0)).take(len).collect::<Vec<_>>();
            pad(x).cmp(&pad(y))
        }
        _ => std::cmp::Ordering::Greater,
    }
}

/// The receipt's version as a semver, for the resolver (an incomplete install reads as 0.0.0, so anything upgrades it).
pub fn version_of_receipt(r: &Receipt) -> Version {
    Version::parse(&r.version).unwrap_or_else(|_| Version::new(0, 0, 0))
}

/// A product version as semver: "0.9.1+abc" reads 0.9.1, and a four-part Windows version keeps its first three.
pub fn semver_of(v: &str) -> Option<Version> {
    let core = v.split(['+', '-']).next()?.trim();
    let parts: Vec<&str> = core.split('.').take(3).collect();
    Version::parse(&parts.join(".")).ok()
}

impl Engine {
    /// The receipt, refreshed after an in-place update: a file that is still the same product but has a new hash is
    /// recorded with that hash (and what was shipped kept beside it), and the version becomes the newest such file's.
    /// The C# setup left the receipt naming the old build, so a setup carrying that build read as an update.
    pub fn refresh(&self, id: &ComponentId) -> Result<Option<Receipt>, Error> {
        self.recover()?;
        let Some(r) = self.store.load(id).map_err(|e| Error::io("reading a receipt".to_owned(), e))? else {
            return Ok(None);
        };
        self.refresh_receipt(r)
    }
    pub(crate) fn refresh_receipt(&self, mut r: Receipt) -> Result<Option<Receipt>, Error> {
        if !r.is_complete() || !r.root.is_dir() {
            return Ok(Some(r));
        }
        let mut changed = false;
        let mut version = r.version.clone();
        for f in &mut r.files {
            let Ok(p) = inside(&r.root, f.path.as_str()) else { continue };
            if f.user_file || !p.is_file() {
                continue;
            }
            let current = sha(&p)?;
            if current.eq_ignore_ascii_case(&f.sha256)
                || !gsi_facts::originals::same_product(&p, f.product.as_deref(), f.company.as_deref())
            {
                continue;
            }
            f.shipped_sha256.get_or_insert_with(|| f.sha256.clone());
            f.sha256 = current;
            changed = true;
            if let Some(v) = version_of(&p).and_then(|v| semver_of(&v))
                && compare(&v.to_string(), &version) == std::cmp::Ordering::Greater
            {
                version = v.to_string();
            }
        }
        if changed {
            r.version = version;
            self.store.save(&r).map_err(|e| Error::io("saving a receipt".to_owned(), e))?;
        }
        Ok(Some(r))
    }
}
