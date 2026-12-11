fn main() {
    // The icons are baked into the exe (Windows resource) and into
    // `generate_context!` (window/taskbar icon) at compile time. Cargo does
    // not see them as inputs, so after regenerating icons a build would keep
    // the old ones. Declare them so any icon change rebuilds the app.
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    tauri_build::build()
}
