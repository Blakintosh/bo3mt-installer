//! Runtime deployment and declarative host contributions for bo3mt.components/1.
use crate::{Capability, Component, ComponentId, RelPath};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeScope {
    DevOnly,
    ShipOnly,
    Both,
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoaderMode {
    Standard,
    Adapter,
    Template,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoaderPhase {
    Early,
    Normal,
    Late,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExpectReturn {
    Any,
    Truthy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfigOwnership {
    User,
    Generated,
    Fenced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingType {
    Boolean,
    Enum,
    Number,
    String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingScope {
    App,
    Project,
    ProjectEnv,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ControlType {
    Checkbox,
    Select,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Placement {
    AfterCompile,
    AfterLight,
    AfterLink,
    BeforeRun,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildStage {
    Compile,
    Link,
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectKind {
    Map,
    Mod,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RuntimeSpec {
    pub api: u32,
    pub scope: RuntimeScope,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exes: Vec<String>,
    pub dll: RuntimeDll,
    pub loader: RuntimeLoader,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<RuntimeConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<RuntimeAsset>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RuntimeDll {
    pub source: RelPath,
    pub deploy_name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legacy_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RuntimeLoader {
    pub mode: LoaderMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<RelPath>,
    pub rawfile: RelPath,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<Literal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect_return: Option<ExpectReturn>,
    pub phase: LoaderPhase,
    pub order: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RuntimeConfig {
    pub filename: String,
    pub template: RelPath,
    pub ownership: ConfigOwnership,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baked_rawfile: Option<RelPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gdtx_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RuntimeAsset {
    pub source: RelPath,
    pub destination: RelPath,
    #[serde(default)]
    pub recursive: bool,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Contributions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blackbird: Option<BlackbirdContribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apex: Option<ApexContribution>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApexContribution {
    pub api: u32,
    pub extension_dir: RelPath,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BlackbirdContribution {
    pub api: u32,
    pub project_key: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<SettingDecl>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub build_bar: Vec<BuildBarControl>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub build: Vec<BuildRule>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SettingDecl {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: SettingType,
    pub scope: SettingScope,
    pub default: Literal,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub preset: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BuildBarControl {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: ControlType,
    pub setting: String,
    pub placement: Placement,
    pub order: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Predicate>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BuildRule {
    pub stage: BuildStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Predicate>,
    pub effect: BuildEffect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Predicate {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_kind: Vec<ProjectKind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_env: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_capability: Option<Capability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setting: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equals: Option<Literal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub any_setting_true: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Literal {
    Boolean(bool),
    Number(serde_json::Number),
    String(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum BuildEffect {
    RuntimeModule {
        module: ComponentId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options_from_settings: Vec<String>,
    },
    Env {
        name: String,
        value: String,
    },
    LinkerFeature {
        feature: String,
        enabled: bool,
    },
}

fn key(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

pub(crate) fn check(c: &Component) -> Result<(), &'static str> {
    if let Some(r) = &c.runtime {
        if r.api != 1
            || r.exes.iter().any(|s| !matches!(s.as_str(), "enhanced" | "retail"))
            || r.profiles.iter().any(|s| !key(s))
        {
            return Err("invalid runtime API, executable or profile");
        }
        let filename = |s: &str| RelPath::new(s).is_ok() && !s.contains('/');
        let mut names = BTreeSet::new();
        if !r.dll.source.key().ends_with(".dll")
            || std::iter::once(&r.dll.deploy_name).chain(&r.dll.legacy_names).any(|s| {
                !filename(s) || !s.to_ascii_lowercase().ends_with(".dll") || !names.insert(s.to_ascii_lowercase())
            })
        {
            return Err("invalid or duplicate DLL filename");
        }
        let l = &r.loader;
        if !l.rawfile.key().ends_with(".lua")
            || !match l.mode {
                LoaderMode::Standard => {
                    l.export.as_deref().is_some_and(key) && l.adapter.is_none() && l.template.is_none()
                }
                LoaderMode::Adapter => l.adapter.as_deref().is_some_and(key) && l.template.is_none(),
                LoaderMode::Template => l.template.is_some() && l.adapter.is_none(),
            }
        {
            return Err("invalid loader mode fields or Lua rawfile");
        }
        for arg in &l.args {
            if let Literal::String(s) = arg
                && s.starts_with('$')
                && !matches!(s.as_str(), "$project" | "$kind" | "$zone" | "$lang" | "$deploy")
            {
                return Err("unknown loader argument placeholder");
            }
        }
        if r.config
            .as_ref()
            .is_some_and(|cfg| !filename(&cfg.filename) || cfg.gdtx_type.as_deref().is_some_and(|s| !key(s)))
        {
            return Err("invalid runtime config");
        }
    }
    let Some(hosts) = &c.contributes else { return Ok(()) };
    if hosts.apex.as_ref().is_some_and(|a| a.api != 1) {
        return Err("unsupported Apex API");
    }
    let Some(b) = &hosts.blackbird else { return Ok(()) };
    if b.api != 1 || !key(&b.project_key) {
        return Err("invalid Blackbird API or project key");
    }
    let mut ids = BTreeSet::new();
    for s in &b.settings {
        if !key(&s.id) || !ids.insert(&s.id) || !s.accepts(&s.default) {
            return Err("invalid setting id, duplicate setting or incompatible default");
        }
    }
    let lookup = |id: &str| b.settings.iter().find(|s| s.id == id);
    ids.clear();
    for bar in &b.build_bar {
        let expected = match bar.kind {
            ControlType::Checkbox => SettingType::Boolean,
            ControlType::Select => SettingType::Enum,
        };
        if !key(&bar.id) || !ids.insert(&bar.id) || lookup(&bar.setting).is_none_or(|s| s.kind != expected) {
            return Err("invalid build bar control or setting");
        }
    }
    for p in b.build_bar.iter().filter_map(|x| x.when.as_ref()).chain(b.build.iter().filter_map(|x| x.when.as_ref())) {
        if !match (&p.setting, &p.equals) {
            (Some(id), Some(v)) => lookup(id).is_some_and(|s| s.accepts(v)),
            (None, None) => true,
            _ => false,
        } || p.any_setting_true.iter().any(|id| lookup(id).is_none_or(|s| s.kind != SettingType::Boolean))
            || p.not_env.iter().any(|e| !key(e))
        {
            return Err("invalid setting predicate");
        }
    }
    for rule in &b.build {
        let valid = match &rule.effect {
            BuildEffect::RuntimeModule { options_from_settings, .. } => {
                options_from_settings.iter().all(|id| lookup(id).is_some())
            }
            BuildEffect::Env { name, value } => key(name) && !value.contains(char::from(0)),
            BuildEffect::LinkerFeature { feature, .. } => key(feature),
        };
        if !valid {
            return Err("invalid build effect or setting reference");
        }
    }
    Ok(())
}

impl SettingDecl {
    fn accepts(&self, v: &Literal) -> bool {
        match (self.kind, v) {
            (SettingType::Boolean, Literal::Boolean(_))
            | (SettingType::Number, Literal::Number(_))
            | (SettingType::String, Literal::String(_)) => true,
            (SettingType::Enum, Literal::String(s)) => self.values.is_empty() || self.values.contains(s),
            _ => false,
        }
    }
}
