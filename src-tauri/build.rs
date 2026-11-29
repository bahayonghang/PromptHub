fn main() {
    let base: serde_json::Value =
        serde_json::from_str(include_str!("tauri.conf.json")).expect("valid Tauri configuration");
    let mut overrides: serde_json::Value = std::env::var("TAURI_CONFIG")
        .map(|config| serde_json::from_str(&config).expect("valid Tauri CLI overrides"))
        .unwrap_or_else(|_| serde_json::json!({}));
    let identifier = overrides["identifier"]
        .as_str()
        .or_else(|| base["identifier"].as_str())
        .expect("configured application identifier");
    println!("cargo:rustc-env=PROMPTHUB_APP_IDENTIFIER={identifier}");

    // The installer hook builds this crate's helper after the desktop build.
    // Skip tauri-build's earlier development copy so plain Cargo builds and
    // the first clean build of the helper do not depend on a staged helper.
    overrides["bundle"]["externalBin"] = serde_json::json!([]);
    std::env::set_var("TAURI_CONFIG", overrides.to_string());
    tauri_build::build()
}
