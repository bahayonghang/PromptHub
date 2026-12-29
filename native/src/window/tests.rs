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
    use super::material::Material::{Acrylic, Failed, Inactive, Solid, Unsupported};
    use nsh_core::desktop::Backdrop;

    // NSH's Windows adapter maps Popover to GPUI Blurred without
    // changing the normal window's frame or taskbar identity.
    assert_eq!(Solid.transition(Acrylic), Some(Backdrop::Popover));
    assert_eq!(Acrylic.transition(Acrylic), None);
    assert_eq!(Acrylic.transition(Inactive), Some(Backdrop::None));
    assert_eq!(Acrylic.transition(Solid), Some(Backdrop::None));
    assert_eq!(Solid.transition(Failed), None);
    assert_eq!(Failed.transition(Acrylic), Some(Backdrop::Popover));
    assert_eq!(Acrylic.transition(Failed), Some(Backdrop::None));
    assert_eq!(Acrylic.transition(Unsupported), Some(Backdrop::None));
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
    // Saved palettes may opt out of Acrylic without losing local panel effects.
    assert!(active.frost());
    let saved = Request {
        native_glass: false,
        ..active
    };
    assert!(saved.frost());
    assert_eq!(
        saved.resolve::<()>(|| panic!("ineligible Acrylic request")),
        Ok(Material::Solid)
    );
    let accepted = active.resolve(|| Ok::<_, ()>(())).unwrap();
    assert_eq!(accepted, Material::Acrylic);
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
            Material::Inactive,
        ),
        (
            Request {
                high_contrast: true,
                ..active
            },
            Material::HighContrast,
        ),
        (
            Request {
                transparency: false,
                ..active
            },
            Material::TransparencyOff,
        ),
        (
            Request {
                effects: false,
                ..active
            },
            Material::EffectsOff,
        ),
    ] {
        assert!(!request.frost());
        let result = request.resolve::<()>(|| panic!("ineligible backdrop request"));
        assert_eq!(result, Ok(expected));
        assert_eq!(expected.background(0x202020), rgb(0x202020));
    }
    let rejected = active.resolve(|| Err("DWM rejected Acrylic"));
    assert_eq!(rejected, Err("DWM rejected Acrylic"));
    assert_eq!(Material::Failed.background(0x202020), rgb(0x202020));
}

#[test]
fn native_glass_rechecks_each_blocker_before_retrying_a_failed_request() {
    use super::material::{Material, Request};
    use nsh_core::desktop::Backdrop;

    let mut request = Request {
        build: 22621,
        composited: true,
        native_glass: true,
        active: true,
        high_contrast: false,
        transparency: true,
        effects: true,
    };
    let mut previous = Material::Solid;
    let mut check = |request: Request, expected: Material| {
        let next = request
            .resolve(|| match expected {
                Material::Failed => Err(()),
                Material::Acrylic => Ok(()),
                _ => panic!("requested Acrylic during {expected:?}"),
            })
            .unwrap_or(Material::Failed);
        assert_eq!(next, expected);
        if next == Material::Acrylic {
            assert_eq!(previous.transition(next), Some(Backdrop::Popover));
        } else if previous == Material::Acrylic {
            assert_eq!(previous.transition(next), Some(Backdrop::None));
        }
        previous = next;
    };

    check(request, Material::Acrylic);
    request.effects = false;
    check(request, Material::EffectsOff);
    request.high_contrast = true;
    check(request, Material::HighContrast);
    request.effects = true;
    check(request, Material::HighContrast);
    request.transparency = false;
    request.high_contrast = false;
    check(request, Material::TransparencyOff);
    request.active = false;
    request.transparency = true;
    check(request, Material::Inactive);
    request.composited = false;
    request.active = true;
    check(request, Material::Unsupported);
    request.effects = false;
    request.composited = true;
    check(request, Material::EffectsOff);
    request.effects = true;
    check(request, Material::Failed);
    request.native_glass = false;
    check(request, Material::Solid);
    request.transparency = false;
    request.native_glass = true;
    check(request, Material::TransparencyOff);
    request.transparency = true;
    check(request, Material::Acrylic);
    check(request, Material::Failed);
    check(request, Material::Acrylic);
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
