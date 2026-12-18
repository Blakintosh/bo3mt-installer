//! The small validated strings a manifest is made of: component ids, capabilities, paths, globs and digests.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};

use serde::{Deserialize, Serialize};

/// A component id, or a release or external id: `[a-z0-9-]`, not starting or ending with `-`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ComponentId(String);

impl ComponentId {
    pub fn new(text: impl Into<String>) -> Result<Self, String> {
        let text = text.into();
        let ok = !text.is_empty()
            && !text.starts_with('-')
            && !text.ends_with('-')
            && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if ok { Ok(Self(text)) } else { Err(format!("`{text}` isn't an id: use a-z, 0-9 and -")) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ComponentId {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        Self::new(text)
    }
}

impl From<ComponentId> for String {
    fn from(id: ComponentId) -> Self {
        id.0
    }
}

impl fmt::Display for ComponentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A capability, `name` or `name@major`. The major is the API version: a provider of `x@1` satisfies a requirement
/// on `x@1` or on bare `x`, and nothing else. A bare provided `x` satisfies only a bare requirement.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Capability {
    pub name: String,
    pub major: Option<u64>,
}

impl Capability {
    pub fn parse(text: &str) -> Result<Self, String> {
        let (name, major) = match text.split_once('@') {
            Some((name, major)) => {
                let major =
                    major.parse::<u64>().map_err(|_| format!("`{text}`: the part after @ is a major version"))?;
                (name, Some(major))
            }
            None => (text, None),
        };
        let ok = !name.is_empty()
            && name.split('.').all(|part| ComponentId::new(part).is_ok())
            && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.');
        if ok {
            Ok(Self { name: name.to_owned(), major })
        } else {
            Err(format!("`{text}` isn't a capability: dot-separated a-z, 0-9 and - words, then optionally @major"))
        }
    }

    /// Whether this capability, as provided, satisfies `wanted`.
    pub fn satisfies(&self, wanted: &Capability) -> bool {
        self.name == wanted.name && (wanted.major.is_none() || wanted.major == self.major)
    }
}

impl TryFrom<String> for Capability {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text)
    }
}

impl From<Capability> for String {
    fn from(c: Capability) -> Self {
        c.to_string()
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.major {
            Some(major) => write!(f, "{}@{major}", self.name),
            None => f.write_str(&self.name),
        }
    }
}

/// A path relative to the BO3 folder, written with `/`. Compared without case, as Windows does; displayed as written.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RelPath(String);

impl RelPath {
    pub fn new(text: impl Into<String>) -> Result<Self, String> {
        let text = text.into();
        check_relative(&text)?;
        if text.contains('*') {
            return Err(format!("`{text}`: a path can't hold *; use \"glob\""));
        }
        Ok(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The case-folded form used for every comparison.
    pub fn key(&self) -> String {
        self.0.to_ascii_lowercase()
    }

    /// The last segment, e.g. `jansson64r.dll`.
    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }
}

pub fn is_backup_dir(segment: &str) -> bool {
    let name = segment.trim_end_matches([' ', '.']);
    name.eq_ignore_ascii_case(".bo3mt-backups") || name.eq_ignore_ascii_case(".gscode-backups")
}

fn check_relative(text: &str) -> Result<(), String> {
    if text.is_empty() {
        return Err("empty path".to_owned());
    }
    if text.contains('\\') {
        return Err(format!("`{text}`: write paths with /"));
    }
    if text.starts_with('/') || text.contains(':') {
        return Err(format!("`{text}`: paths are relative to the BO3 folder"));
    }
    if text.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..") {
        return Err(format!("`{text}`: empty, . or .. segment"));
    }
    if text.split('/').any(is_backup_dir) {
        return Err(format!("`{text}`: reserved backup directory"));
    }
    Ok(())
}

impl PartialEq for RelPath {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}

impl Eq for RelPath {}

impl Ord for RelPath {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(&other.key())
    }
}

impl PartialOrd for RelPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Hash for RelPath {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

impl TryFrom<String> for RelPath {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        Self::new(text)
    }
}

impl TryFrom<&str> for RelPath {
    type Error = String;
    fn try_from(text: &str) -> Result<Self, String> {
        Self::new(text)
    }
}

impl From<RelPath> for String {
    fn from(p: RelPath) -> Self {
        p.0
    }
}

impl fmt::Display for RelPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A file pattern relative to the BO3 folder. `*` matches any run of characters, slashes included; everything else
/// is literal and matched without case. That is PowerShell's `-like` (which release.ps1 uses) minus `?` and `[...]`,
/// which are refused so the two can't disagree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Glob(String);

impl Glob {
    pub fn new(text: impl Into<String>) -> Result<Self, String> {
        let text = text.into();
        check_relative(&text)?;
        if text.contains(['?', '[', ']']) {
            return Err(format!("`{text}`: only * is a wildcard"));
        }
        Ok(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn matches(&self, path: &RelPath) -> bool {
        wildcard(self.0.to_ascii_lowercase().as_bytes(), path.key().as_bytes())
    }
}

/// Iterative `*` matcher with single-star backtracking (linear for patterns like ours).
fn wildcard(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == b'*' {
            star = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((sp, st)) = star {
            p = sp + 1;
            t = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&b| b == b'*')
}

impl TryFrom<String> for Glob {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        Self::new(text)
    }
}

impl From<Glob> for String {
    fn from(g: Glob) -> Self {
        g.0
    }
}

impl fmt::Display for Glob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A SHA-256 digest, 64 hex digits, held lowercase.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Sha256(String);

impl Sha256 {
    pub fn new(text: impl Into<String>) -> Result<Self, String> {
        let text = text.into().to_ascii_lowercase();
        if text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(Self(text))
        } else {
            Err(format!("`{text}` isn't a SHA-256"))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Sha256 {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        Self::new(text)
    }
}

impl From<Sha256> for String {
    fn from(s: Sha256) -> Self {
        s.0
    }
}

impl fmt::Display for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A PE header TimeDateStamp, written `"0x5df4499b"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PeTimestamp(pub u32);

impl TryFrom<String> for PeTimestamp {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        text.strip_prefix("0x")
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map(Self)
            .ok_or_else(|| format!("`{text}` isn't a PE timestamp (0x followed by hex)"))
    }
}

impl From<PeTimestamp> for String {
    fn from(t: PeTimestamp) -> Self {
        format!("{:#010x}", t.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(s: &str) -> RelPath {
        RelPath::new(s).unwrap()
    }

    #[test]
    fn star_crosses_slashes_and_ignores_case() {
        let g = Glob::new("share/raw/shaders_stable*/blak/blak_common*.h").unwrap();
        assert!(g.matches(&path("share/raw/shaders_stable/blak/blak_common.h")));
        assert!(g.matches(&path("Share/Raw/shaders_stable_toolsgfx/blak/blak_common_structures_stable.h")));
        assert!(!g.matches(&path("share/raw/shaders_stable/blak/blak_lighting.h")));
        assert!(Glob::new("a*").unwrap().matches(&path("a/b/c")));
        assert!(!Glob::new("a*b").unwrap().matches(&path("a/b/c")));
    }

    #[test]
    fn capability_majors() {
        let host1 = Capability::parse("mtp.linker-host@1").unwrap();
        assert!(host1.satisfies(&Capability::parse("mtp.linker-host@1").unwrap()));
        assert!(host1.satisfies(&Capability::parse("mtp.linker-host").unwrap()));
        assert!(!host1.satisfies(&Capability::parse("mtp.linker-host@2").unwrap()));
        assert!(
            !Capability::parse("link.tessellation")
                .unwrap()
                .satisfies(&Capability::parse("link.tessellation@1").unwrap())
        );
        assert!(Capability::parse("Link.x").is_err());
        assert!(Capability::parse("x@one").is_err());
    }

    #[test]
    fn paths_are_relative_and_forward_slashed() {
        assert!(RelPath::new("bin\\x.dll").is_err());
        assert!(RelPath::new("/bin/x.dll").is_err());
        assert!(RelPath::new("C:/x").is_err());
        assert!(RelPath::new("bin/../x").is_err());
        assert!(RelPath::new("bin/.gscode-backups/x").is_err());
        assert_eq!(path("BIN/Jansson64r.dll"), path("bin/jansson64r.dll"));
        assert!(ComponentId::new("mtp-linker").is_ok());
        assert!(ComponentId::new("Blackbird").is_err());
        assert!(ComponentId::new("-x").is_err());
    }
}
