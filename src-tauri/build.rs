#[path = "../crates/core/src/identity.rs"]
mod identity;

fn main() {
    println!("cargo:rerun-if-changed=../crates/core/src/identity.rs");
    let base: serde_json::Value =
        serde_json::from_str(include_str!("tauri.conf.json")).expect("valid Tauri configuration");
    let mut overrides: serde_json::Value = std::env::var("TAURI_CONFIG")
        .map(|config| serde_json::from_str(&config).expect("valid Tauri CLI overrides"))
        .unwrap_or_else(|_| serde_json::json!({}));
    let effective = |key: &str| {
        overrides
            .get(key)
            .unwrap_or(&base[key])
            .as_str()
            .expect("release field must be a string")
    };
    assert!(
        identity::matches(effective("identifier"), effective("version")),
        "Tauri identifier or version differs from the shared desktop/helper release"
    );

    // The legacy beforeBundleCommand builds the standalone helper. Do not
    // require its staged copy when building the desktop from a clean checkout.
    overrides["bundle"]["externalBin"] = serde_json::json!([]);
    std::env::set_var("TAURI_CONFIG", overrides.to_string());
    tauri_build::build()
}
