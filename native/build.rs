fn main() {
    println!("cargo:rerun-if-changed=assets/prompthub.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    embed_resource::compile_for(
        "assets/prompthub.rc",
        ["prompthub-native"],
        embed_resource::ParamsIncludeDirs(["assets"]),
    )
    .manifest_required()
    .expect("cannot embed the PromptHub application icon");
}
