#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod design;
mod library;

use std::process::ExitCode;

use nsh_core::{
    access::Capabilities,
    desktop::MainWindowOptions,
    geometry::{px, size},
};
use nsh_platform_gpui::{AppOptions, AppSource, CacheOptions, Root, run_app};
use prompthub_core::{identity::APPLICATION_ID, ownership};

fn main() -> ExitCode {
    let mut window = MainWindowOptions::default();
    window.default_size = Some(size(px(1200.), px(800.)));
    window.attributes.min_size = Some(Some(size(px(800.), px(600.))));
    window.attributes.title = Some("PromptHub".into());
    let root = Root::new::<library::Library>(|| ())
        .app_id(APPLICATION_ID)
        .capabilities(Capabilities::default())
        .main_window(window);
    let base = ownership::isolated_base().and_then(ownership::app_base);
    let options = AppOptions {
        title: "PromptHub".into(),
        app_id: APPLICATION_ID.into(),
        size: (1200, 800),
        data_dir: base.as_ref().ok().cloned(),
        context: nsh_core::element::EngineContext::default().with(base),
        cache: CacheOptions::off(),
        ..Default::default()
    };
    run_app(AppSource::Rust(root), options)
}
