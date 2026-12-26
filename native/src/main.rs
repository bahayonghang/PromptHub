#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod design;
mod library;

use std::process::ExitCode;

use nsh_core::{
    access::{Capabilities, WindowsGrant},
    desktop::{MainWindowOptions, WindowKind, WindowLevel},
    element::desktop,
    geometry::{px, size},
    prelude::{Component, IntoElement, NoEvent, Scope},
};
use nsh_platform_gpui::{AppOptions, AppSource, CacheOptions, Root, run_app};
use prompthub_core::{identity::APPLICATION_ID, ownership};

// In NSH's window model v2 the root is an invisible application host.
struct Desktop;

impl Component for Desktop {
    type Props = ();
    type Event = NoEvent;

    fn view(_: (), _: Scope<NoEvent>) -> impl IntoElement {
        desktop::window()
            .id("main")
            .content(|| library::Library::element(()))
    }
}

fn main() -> ExitCode {
    let mut window = MainWindowOptions::default();
    window.default_size = Some(size(px(1200.), px(800.)));
    window.attributes.min_size = Some(Some(size(px(800.), px(600.))));
    window.attributes.title = Some("PromptHub".into());
    let mut grant = WindowsGrant::default();
    grant.kinds.push(WindowKind::Normal);
    grant.levels.push(WindowLevel::Normal);
    grant.max = Some(1);
    let mut capabilities = Capabilities::default();
    capabilities.windows = Some(grant);
    // NSH checks both explicit Quit and Windows' last-window quit at the app root.
    capabilities.application = true;
    let root = Root::new::<Desktop>(|| ())
        .app_id(APPLICATION_ID)
        .capabilities(capabilities)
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
