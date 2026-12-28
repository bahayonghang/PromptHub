#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod appimage;
mod controls;
mod copy;
mod dashboard;
mod design;
mod editor;
#[cfg(target_os = "linux")]
mod graphics;
mod library;
mod maintenance;
mod preferences;
mod privacy;
mod prompt_list;
mod return_point;
mod shortcuts;
mod system;
mod transfer;
mod tray;
mod updates;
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
use prompthub_core::{error::LibraryFailure, identity::APPLICATION_ID};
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

// Package inspectors verify the pair without executing either image.
#[cfg_attr(target_os = "macos", unsafe(link_section = "__TEXT,__phid"))]
#[cfg_attr(not(target_os = "macos"), unsafe(link_section = ".phid"))]
static RELEASE: [u8; env!("CARGO_PKG_VERSION").len() + 8] =
    *concat!("desktop:", env!("CARGO_PKG_VERSION"))
        .as_bytes()
        .first_chunk()
        .unwrap();

fn main() -> ExitCode {
    std::hint::black_box(&RELEASE);
    #[cfg(windows)]
    {
        use windows::{Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID, core::HSTRING};

        // Match the Start and desktop links before NSH creates either HWND.
        let id = HSTRING::from(APPLICATION_ID);
        // SAFETY: the null-terminated ID remains live through the synchronous call.
        if let Err(error) = unsafe { SetCurrentProcessExplicitAppUserModelID(&id) } {
            eprintln!("Cannot set PromptHub taskbar identity: {error}");
            return ExitCode::FAILURE;
        }
    }
    // A fixture executable must never fall through to the user's real library.
    #[cfg(feature = "update-fixture")]
    if prompthub_native::update::Updater::installed().is_err() {
        return ExitCode::FAILURE;
    }
    #[cfg(target_os = "linux")]
    if let Err(message) = graphics::check() {
        eprintln!("PromptHub: {message}");
        return ExitCode::FAILURE;
    }
    let mode = startup::Mode::from_process();
    let (base, launch) = match mode.claim() {
        Ok(Some(claim)) => (
            Some(claim.base().to_path_buf()),
            startup::Launch::for_mode(claim, mode),
        ),
        Ok(None) => return mode.activated(),
        // The update supervisor waits for its child to exit before rollback.
        Err(error)
            if error.library_failure == Some(LibraryFailure::Owned)
                && std::env::var_os("PROMPTHUB_MANAGED_SLOT").is_none() =>
        {
            (None, startup::Launch::failed(error))
        }
        Err(error) => {
            eprintln!("PromptHub launch failed: {}", error.code_str());
            return ExitCode::FAILURE;
        }
    };
    #[cfg(target_os = "linux")]
    if base.is_some()
        && let Err(error) = appimage::register()
    {
        eprintln!(
            "Cannot register the PromptHub AppImage helper ({}). Check installation permissions and extended attributes.",
            error.kind()
        );
        return ExitCode::FAILURE;
    }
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
    let claim_failed = base.is_none();
    let context = nsh_core::element::EngineContext::default().with(launch);
    let options = AppOptions {
        title: "PromptHub".into(),
        app_id: APPLICATION_ID.into(),
        size: (1200, 800),
        data_dir: base,
        context: context.clone(),
        cache: CacheOptions::off(),
        ..Default::default()
    };
    let result = run_app(AppSource::Rust(root), options);
    // The renderer has exited; join any startup or in-flight helper worker here.
    context.get::<startup::Launch>().unwrap().shutdown();
    if claim_failed {
        return ExitCode::FAILURE;
    }
    prompthub_native::update::exit_code(result)
}
