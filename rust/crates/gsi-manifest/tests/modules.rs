#![allow(clippy::unwrap_used)]
use gsi_manifest::{BuildEffect, Glob, RelPath, RuntimeScope, parse};
use serde_json::{Value, json};

fn module() -> Value {
    json!({
    "schema":"bo3mt.components/1","release":"demo","repo":"x/demo",
    "components":[{"id":"demo","name":"Demo","summary":"Demo","files":[{"path":"bin/demo.dll"}],
    "runtime":{"api":1,"scope":"dev-only","profiles":["debug"],"exes":["enhanced"],
    "dll":{"source":"bin/demo.dll","deployName":"demo.dll","legacyNames":["old.dll"]},
    "loader":{"mode":"standard","rawfile":"ui/demo.lua","export":"init","args":[true,2,"$project"],"expectReturn":"truthy","phase":"normal","order":50},
    "config":{"filename":"demo.cfg","template":"bin/demo.cfg","ownership":"fenced","bakedRawfile":"demo/demo.cfg","gdtxType":"demo"},
    "assets":[{"source":"bin/shaders","destination":"shaders","recursive":true}]},
    "contributes":{"apex":{"api":1,"extensionDir":"bin/demo/apex"},
    "blackbird":{"api":1,"projectKey":"demo",
    "settings":[{"id":"hotReload","type":"boolean","scope":"projectEnv","default":false,"label":"Reload","preset":true}],
    "buildBar":[{"id":"reload","type":"checkbox","setting":"hotReload","placement":"afterLink","order":1,
    "when":{"projectKind":["map","mod"],"notEnv":["ship"],"requiresCapability":"link.hotpatch@1"}}],
    "build":[{"stage":"link","when":{"anySettingTrue":["hotReload"]},"effect":{"type":"runtimeModule","module":"demo","optionsFromSettings":["hotReload"]}},
    {"stage":"link","when":{"setting":"hotReload","equals":true},"effect":{"type":"linkerFeature","feature":"luadebug","enabled":true}},
    {"stage":"run","effect":{"type":"env","name":"DEMO","value":"1"}}]}}}]
    })
}
#[test]
fn legacy_rejects_module_fields_and_normalizes_existing_fields() {
    let mut value = module();
    value["schema"] = json!("gscode.components/0");
    for field in ["runtime", "contributes"] {
        assert!(parse(value.to_string().as_bytes()).is_err());
        value["components"][0].as_object_mut().unwrap().remove(field);
    }
    let old = parse(value.to_string().as_bytes()).unwrap();
    value["schema"] = json!("bo3mt.components/1");
    assert_eq!(old.components, parse(value.to_string().as_bytes()).unwrap().components);
}

#[test]
fn typed_module_roundtrips_with_each_loader() {
    let mut v = module();
    for loader in [
        v["components"][0]["runtime"]["loader"].clone(),
        json!({"mode":"adapter","adapter":"devruntime","rawfile":"ui/live.lua","phase":"early","order":1}),
        json!({"mode":"template","template":"bin/template.lua","rawfile":"ui/demo.lua","phase":"late","order":2}),
    ] {
        v["components"][0]["runtime"]["loader"] = loader;
        let m = parse(v.to_string().as_bytes()).unwrap();
        let c = &m.components[0];
        assert_eq!(c.runtime.as_ref().unwrap().scope, RuntimeScope::DevOnly);
        let rules = &c.contributes.as_ref().unwrap().blackbird.as_ref().unwrap().build;
        assert!(matches!(rules[0].effect, BuildEffect::RuntimeModule { .. }));
        assert_eq!(parse(&serde_json::to_vec(&m).unwrap()).unwrap(), m);
    }
}

#[test]
fn rejects_unsafe_paths_bad_apis_wrong_types_and_dangling_references() {
    for (pointer, bad) in [
        ("/runtime/api", json!(2)),
        ("/runtime/scope", json!("all")),
        ("/runtime/exes/0", json!("unknown")),
        ("/runtime/dll/deployName", json!("sub/demo.dll")),
        ("/runtime/dll/legacyNames/0", json!("DEMO.dll")),
        ("/runtime/loader/args/0", json!({})),
        ("/runtime/loader/args/0", json!("$bad")),
        ("/runtime/loader/mode", json!("adapter")),
        ("/runtime/loader/phase", json!("first")),
        ("/runtime/assets/0/destination", json!("../out")),
        ("/runtime/config/ownership", json!("overwrite")),
        ("/contributes/apex/api", json!(0)),
        ("/contributes/apex/extensionDir", json!("bin/.BO3MT-backups")),
        ("/contributes/blackbird/api", json!(2)),
        ("/contributes/blackbird/settings/0/default", json!("false")),
        ("/contributes/blackbird/buildBar/0/setting", json!("missing")),
        ("/contributes/blackbird/buildBar/0/when/projectKind/0", json!("anything")),
        ("/contributes/blackbird/build/0/when/anySettingTrue/0", json!("missing")),
        ("/contributes/blackbird/build/0/effect/optionsFromSettings/0", json!("unknown")),
        ("/contributes/blackbird/build/1/when/equals", json!(1)),
        ("/contributes/blackbird/build/2/effect", json!({"type":"shell","command":"anything"})),
        ("/contributes/blackbird/build/2/effect", json!({"type":"env","name":"OK","value":"1","extra":true})),
    ] {
        let mut v = module();
        *v["components"][0].pointer_mut(pointer).unwrap() = bad;
        assert!(parse(v.to_string().as_bytes()).is_err(), "{pointer}");
    }
    for folder in [".BO3MT-backups", ".GSCODE-BACKUPS"] {
        assert!(RelPath::new(format!("bin/{folder}/x")).is_err());
        assert!(Glob::new(format!("{folder}/**")).is_err());
    }
}
