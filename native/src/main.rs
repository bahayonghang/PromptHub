#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod controls;
mod copy;
mod dashboard;
mod design;
mod editor;
mod library;
mod maintenance;
mod preferences;
mod prompt_list;
mod return_point;
mod shortcuts;
mod system;
mod transfer;
mod tray;
mod window;
mod workbench;

use std::process::ExitCode;

pub use prompthub_native::catalog;

use nsh_core::{
    access::{Capabilities, WindowsGrant},
    desktop::{MainWindowOptions, WindowAttributes, WindowKind, WindowLevel},
    element::desktop,
    geometry::{px, size},
    prelude::{Component, IntoElement, NoEvent, Scope},
};
use nsh_platform_gpui::{AppOptions, AppSource, CacheOptions, Root, run_app};
use prompthub_core::identity::APPLICATION_ID;
use prompthub_native::startup;

// In NSH's window model v2 the root is an invisible application host.
struct Desktop;

impl Component for Desktop {
    type Props = ();
    type Event = NoEvent;

    fn view(_: (), _: Scope<NoEvent>) -> impl IntoElement {
        // Route title-bar, taskbar and keyboard close through the draft guard.
        let mut attributes = WindowAttributes::default();
        attributes.close_on_press = Some(false);
        desktop::window()
            .id("main")
            .attributes(attributes)
            .content(|| library::Library::element(()))
    }
}

fn main() -> ExitCode {
    let claim = match startup::claim() {
        Ok(Some(claim)) => claim,
        Ok(None) => return ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("PromptHub launch failed: {}", error.code_str());
            return ExitCode::FAILURE;
        }
    };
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
    let base = claim.base().to_path_buf();
    let context = nsh_core::element::EngineContext::default().with(startup::Launch::new(claim));
    let options = AppOptions {
        title: "PromptHub".into(),
        app_id: APPLICATION_ID.into(),
        size: (1200, 800),
        data_dir: Some(base),
        context: context.clone(),
        cache: CacheOptions::off(),
        ..Default::default()
    };
    let result = run_app(AppSource::Rust(root), options);
    // The renderer has exited; join any startup or in-flight helper worker here.
    context.get::<startup::Launch>().unwrap().shutdown();
    result
}
