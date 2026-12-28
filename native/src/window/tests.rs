use super::*;
use nsh_core::element::{Runtime, create_root};
use std::{
    pin::pin,
    task::{Context, Waker},
};

#[test]
fn visible_main_window_keeps_system_chrome_and_guards_close_at_the_client_minimum() {
    use nsh_core::geometry::{px, size};

    let options = main_options();
    assert_eq!(options.default_size, Some(size(px(1200.), px(800.))));
    let mut visible =
        nsh_core::desktop::WindowAttributes::for_kind(nsh_core::desktop::WindowKind::Normal);
    visible.merge(&options.attributes);
    assert_eq!(visible.min_size, Some(Some(size(px(720.), px(600.)))));
    assert_eq!(visible.title.as_deref(), Some("PromptHub"));
    assert_eq!(visible.close_on_press, Some(false));
    assert_eq!(visible.resizable, Some(true));
    assert_eq!(visible.maximizable, Some(true));
    assert_eq!(visible.minimizable, Some(true));
    assert_eq!(visible.movable, Some(true));
    assert_eq!(
        visible.frame,
        Some(nsh_core::desktop::WindowFrameStyle::Default)
    );
}

#[test]
fn native_glass_clears_on_deactivation_and_only_reopens_after_acceptance() {
    use super::material::Material::{Failed, Mica, Solid, Unsupported};
    use nsh_core::desktop::Backdrop;

    assert_eq!(Solid.transition(Mica), Some(Backdrop::Window));
    assert_eq!(Mica.transition(Mica), None);
    assert_eq!(Mica.transition(Solid), Some(Backdrop::None));
    assert_eq!(Solid.transition(Failed), None);
    assert_eq!(Failed.transition(Mica), Some(Backdrop::Window));
    assert_eq!(Mica.transition(Failed), Some(Backdrop::None));
    assert_eq!(Mica.transition(Unsupported), Some(Backdrop::None));
}

#[test]
fn native_glass_never_opens_the_root_for_a_denied_or_failed_backdrop() {
    use super::material::{Material, Request};

    let active = Request {
        build: 22621,
        composited: true,
        native_glass: true,
        active: true,
        high_contrast: false,
        transparency: true,
        effects: true,
    };
    // Saved palettes may opt out of Mica without losing local panel effects.
    assert!(active.frost());
    let saved = Request {
        native_glass: false,
        ..active
    };
    assert!(saved.frost());
    assert_eq!(
        saved.resolve::<()>(|| panic!("ineligible Mica request")),
        Ok(Material::Solid)
    );
    let accepted = active.resolve(|| Ok::<_, ()>(())).unwrap();
    assert_eq!(accepted, Material::Mica);
    assert_eq!(accepted.background(0xf3f3f3), rgba(0));
    for (request, expected) in [
        (
            Request {
                build: 22620,
                ..active
            },
            Material::Unsupported,
        ),
        (
            Request {
                composited: false,
                ..active
            },
            Material::Unsupported,
        ),
        (
            Request {
                active: false,
                ..active
            },
            Material::Solid,
        ),
        (
            Request {
                high_contrast: true,
                ..active
            },
            Material::Solid,
        ),
        (
            Request {
                transparency: false,
                ..active
            },
            Material::Solid,
        ),
        (
            Request {
                effects: false,
                ..active
            },
            Material::Solid,
        ),
    ] {
        assert!(!request.frost());
        let result = request.resolve::<()>(|| panic!("ineligible backdrop request"));
        assert_eq!(result, Ok(expected));
        assert_eq!(expected.background(0x202020), rgb(0x202020));
    }
    let rejected = active.resolve(|| Err("DWM rejected Mica"));
    assert_eq!(rejected, Err("DWM rejected Mica"));
    assert_eq!(Material::Failed.background(0x202020), rgb(0x202020));
}

#[test]
fn dismissing_an_intervening_close_never_revives_the_old_install_request() {
    let runtime = Runtime::default();
    let _entered = runtime.enter();
    let (owner, host) = create_root(Host::new);
    host.phase.set(Phase::Active);
    let pending = host.exit_epoch();
    host.supersede_install();
    host.phase.set(Phase::Ask);
    host.phase.set(Phase::Active);
    host.approved(Exit::Restart(pending));
    assert_eq!(host.begin_drain(false, false), None);
    host.approved(Exit::Quit);
    assert_eq!(host.begin_drain(false, false), Some(Exit::Quit));
    owner.dispose();
}

#[test]
fn unpolled_work_blocks_exit_until_rejection_or_core_admission() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let runtime = Runtime::default();
    let _entered = runtime.enter();
    let (owner, host) = create_root(Host::new);
    host.phase.set(Phase::Active);
    let (reject, first) = oneshot::channel::<()>();
    let (admit, second) = oneshot::channel::<()>();
    let mut first = pin!(host.track(async move {
        let _ = first.await;
    }));
    let mut second = pin!(host.track(async move {
        let _ = second.await;
    }));
    let restart = Exit::Restart(host.exit_epoch());
    host.approved(restart);
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(host.begin_drain(false, false), None);
    drop(reject);
    assert!(first.as_mut().poll(&mut cx).is_ready());
    assert!(second.as_mut().poll(&mut cx).is_pending());
    assert_eq!(host.begin_drain(false, false), None);
    let lease = state.admit(true).unwrap();
    admit.send(()).unwrap();
    assert!(second.as_mut().poll(&mut cx).is_ready());
    assert_eq!(host.begin_drain(false, false), Some(restart));
    assert_eq!(host.begin_drain(false, false), None);
    assert!(state.drain_for_exit(Duration::ZERO).is_err());
    drop(lease);
    state.drain_for_exit(Duration::ZERO).unwrap();
    owner.dispose();
}
