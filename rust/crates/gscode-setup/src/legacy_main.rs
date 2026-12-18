//! The legacy `gscode-setup.exe` name for BO3 Mod Tools Setup, kept so existing scripts and `--app` paths still
//! build and run. Same program as `bo3mt-setup.exe`.

#![windows_subsystem = "windows"]

fn main() {
    gscode_setup::launch::main();
}
