//! The environment variables the setup reads. Each has a `BO3MT_*` name (BO3 Mod Tools Setup) and the `GSCODE_*` name
//! it had before the rename; the new name wins, and the old one is read when the new one is unset or empty, so dev
//! scripts and `chase.toml` files written for Gscode Setup keep working.

use std::ffi::OsString;
use std::path::PathBuf;

/// One setting, by its new and legacy names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Var {
    pub name: &'static str,
    pub legacy: &'static str,
}

/// Points `%LOCALAPPDATA%` (receipts, journal, `BO3ModTools`) at a sandbox.
pub const DATA: Var = Var { name: "BO3MT_SETUP_DATA", legacy: "GSCODE_SETUP_DATA" };
/// A development bundle folder, for a build without one appended.
pub const BUNDLE: Var = Var { name: "BO3MT_SETUP_BUNDLE", legacy: "GSCODE_SETUP_BUNDLE" };
/// The story a `chase` build opens.
pub const STORY: Var = Var { name: "BO3MT_SETUP_STORY", legacy: "GSCODE_SETUP_STORY" };
/// The theme to open with, else the Windows setting.
pub const THEME: Var = Var { name: "BO3MT_SETUP_THEME", legacy: "GSCODE_SETUP_THEME" };
/// The test release feed that replaces `releases/latest` (`{id}` is the product), as `docs/release-contract.md` has it.
pub const UPDATE_FEED: Var = Var { name: "BO3MT_UPDATE_FEED", legacy: "GSCODE_UPDATE_FEED" };

/// `var`'s value from `get` (an environment lookup): the new name, else the legacy one. Empty counts as unset.
pub fn lookup(var: Var, get: impl Fn(&str) -> Option<OsString>) -> Option<OsString> {
    [var.name, var.legacy].into_iter().find_map(|n| get(n).filter(|v| !v.is_empty()))
}

/// `var` from this process's environment.
pub fn get(var: Var) -> Option<OsString> {
    lookup(var, |n| std::env::var_os(n))
}

/// `var` from this process's environment, as a string (None when it isn't Unicode).
pub fn string(var: Var) -> Option<String> {
    get(var).and_then(|v| v.into_string().ok())
}

/// `%LOCALAPPDATA%`, or the `BO3MT_SETUP_DATA` / `GSCODE_SETUP_DATA` sandbox so a dev run never touches real receipts.
pub fn local_app_data() -> PathBuf {
    local_app_data_with(|n| std::env::var_os(n))
}

pub fn local_app_data_with(get: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    lookup(DATA, &get).or_else(|| get("LOCALAPPDATA").filter(|v| !v.is_empty())).map(PathBuf::from).unwrap_or_default()
}

/// The test feed URL for product `id`, `{id}` filled in; None to use the product's `releases/latest`.
pub fn update_feed(id: &str) -> Option<String> {
    update_feed_with(id, |n| std::env::var_os(n))
}

pub fn update_feed_with(id: &str, get: impl Fn(&str) -> Option<OsString>) -> Option<String> {
    lookup(UPDATE_FEED, get).and_then(|v| v.into_string().ok()).map(|v| v.replace("{id}", id))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: BTreeMap<String, OsString> = pairs.iter().map(|(k, v)| ((*k).to_owned(), OsString::from(v))).collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn the_new_name_wins() {
        let e = env(&[("BO3MT_SETUP_BUNDLE", "new"), ("GSCODE_SETUP_BUNDLE", "old")]);
        assert_eq!(lookup(BUNDLE, e), Some("new".into()));
    }

    #[test]
    fn the_legacy_name_is_read_when_the_new_one_is_unset_or_empty() {
        for var in [DATA, BUNDLE, STORY, THEME, UPDATE_FEED] {
            assert_eq!(lookup(var, env(&[(var.legacy, "old")])), Some("old".into()), "{}", var.name);
            assert_eq!(lookup(var, env(&[(var.name, ""), (var.legacy, "old")])), Some("old".into()), "{}", var.name);
            assert_eq!(lookup(var, env(&[])), None, "{}", var.name);
            assert_eq!(lookup(var, env(&[(var.legacy, "")])), None, "{}", var.name);
            assert!(var.name.starts_with("BO3MT_") && var.legacy.starts_with("GSCODE_"));
        }
    }

    #[test]
    fn local_app_data_prefers_the_sandbox() {
        let real = ("LOCALAPPDATA", r"C:\Users\me\AppData\Local");
        assert_eq!(local_app_data_with(env(&[real])), PathBuf::from(real.1));
        assert_eq!(local_app_data_with(env(&[real, ("GSCODE_SETUP_DATA", r"D:\old")])), PathBuf::from(r"D:\old"));
        assert_eq!(
            local_app_data_with(env(&[real, ("GSCODE_SETUP_DATA", r"D:\old"), ("BO3MT_SETUP_DATA", r"D:\new")])),
            PathBuf::from(r"D:\new")
        );
    }

    #[test]
    fn the_update_feed_falls_back_and_fills_in_the_id() {
        let old = env(&[("GSCODE_UPDATE_FEED", "http://127.0.0.1:9/{id}.json")]);
        assert_eq!(update_feed_with("ultrasound", old).as_deref(), Some("http://127.0.0.1:9/ultrasound.json"));
        let both = env(&[("GSCODE_UPDATE_FEED", "http://old/{id}"), ("BO3MT_UPDATE_FEED", "http://new/{id}")]);
        assert_eq!(update_feed_with("apex", both).as_deref(), Some("http://new/apex"));
        assert_eq!(update_feed_with("apex", env(&[])), None);
    }
}
