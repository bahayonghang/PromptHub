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
    use super::material::Material::{Acrylic, Failed, Inactive, Mica, MicaAlt, Solid, Unsupported};
    use nsh_core::desktop::Backdrop;

    // NSH's Windows adapter maps Popover -> Blurred (Acrylic), Window -> Mica,
    // and Sidebar -> Mica Alt without changing the normal window's frame.
    assert_eq!(Solid.transition(Acrylic), Some(Backdrop::Popover));
    assert_eq!(Solid.transition(Mica), Some(Backdrop::Window));
    assert_eq!(Solid.transition(MicaAlt), Some(Backdrop::Sidebar));
    assert_eq!(Acrylic.transition(Acrylic), None);
    assert_eq!(Acrylic.transition(Mica), Some(Backdrop::Window));
    assert_eq!(Mica.transition(MicaAlt), Some(Backdrop::Sidebar));
    assert_eq!(MicaAlt.transition(Acrylic), Some(Backdrop::Popover));
    assert_eq!(Acrylic.transition(Inactive), Some(Backdrop::None));
    assert_eq!(Mica.transition(Solid), Some(Backdrop::None));
    assert_eq!(MicaAlt.transition(Inactive), Some(Backdrop::None));
    assert_eq!(Solid.transition(Failed), None);
    assert_eq!(Failed.transition(Acrylic), Some(Backdrop::Popover));
    assert_eq!(Failed.transition(Mica), Some(Backdrop::Window));
    assert_eq!(Failed.transition(MicaAlt), Some(Backdrop::Sidebar));
    assert_eq!(Acrylic.transition(Failed), Some(Backdrop::None));
    assert_eq!(Acrylic.transition(Unsupported), Some(Backdrop::None));
}

#[test]
fn native_glass_never_opens_the_root_for_a_denied_or_failed_backdrop() {
    use super::material::{BackdropPreference, Material, Request};

    let active = Request {
        build: 22621,
        composited: true,
        native_glass: true,
        preference: BackdropPreference::Acrylic,
        active: true,
        high_contrast: false,
        transparency: true,
        effects: true,
    };
    // Saved palettes or an explicit Solid preference opt out of glass without
    // losing local panel frost eligibility.
    assert!(active.frost());
    let saved = Request {
        native_glass: false,
        ..active
    };
    assert!(saved.frost());
    assert_eq!(
        saved.resolve::<()>(|_| panic!("ineligible Acrylic request")),
        Ok(Material::Solid)
    );
    let explicit_solid = Request {
        preference: BackdropPreference::Solid,
        ..active
    };
    assert!(explicit_solid.frost());
    assert_eq!(
        explicit_solid.resolve::<()>(|_| panic!("explicit solid requested backdrop")),
        Ok(Material::Solid)
    );
    for (preference, expected) in [
        (BackdropPreference::Acrylic, Material::Acrylic),
        (BackdropPreference::Mica, Material::Mica),
        (BackdropPreference::MicaAlt, Material::MicaAlt),
    ] {
        let accepted = Request {
            preference,
            ..active
        }
        .resolve(|target| {
            assert_eq!(target, expected);
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(accepted, expected);
        assert_eq!(accepted.background(0xf3f3f3), rgba(0));
    }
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
        let result = request.resolve::<()>(|_| panic!("ineligible backdrop request"));
        assert_eq!(result, Ok(expected));
        assert_eq!(expected.background(0x202020), rgb(0x202020));
    }
    let rejected = active.resolve(|_| Err("DWM rejected Acrylic"));
    assert_eq!(rejected, Err("DWM rejected Acrylic"));
    assert_eq!(Material::Failed.background(0x202020), rgb(0x202020));
}

#[test]
fn native_glass_rechecks_each_blocker_before_retrying_a_failed_request() {
    use super::material::{BackdropPreference, Material, Request};
    use nsh_core::desktop::Backdrop;

    let mut request = Request {
        build: 22621,
        composited: true,
        native_glass: true,
        preference: BackdropPreference::Acrylic,
        active: true,
        high_contrast: false,
        transparency: true,
        effects: true,
    };
    let mut previous = Material::Solid;
    let mut check = |request: Request, expected: Material| {
        let next = request
            .resolve(|target| match expected {
                Material::Failed => Err(()),
                Material::Acrylic | Material::Mica | Material::MicaAlt => {
                    assert_eq!(target, expected);
                    Ok(())
                }
                _ => panic!("requested backdrop during {expected:?}"),
            })
            .unwrap_or(Material::Failed);
        assert_eq!(next, expected);
        match next {
            Material::Acrylic => assert_eq!(previous.transition(next), Some(Backdrop::Popover)),
            Material::Mica => assert_eq!(previous.transition(next), Some(Backdrop::Window)),
            Material::MicaAlt => assert_eq!(previous.transition(next), Some(Backdrop::Sidebar)),
            _ if previous.is_glass() => assert_eq!(previous.transition(next), Some(Backdrop::None)),
            _ => {}
        }
        previous = next;
    };

    check(request, Material::Acrylic);
    request.preference = BackdropPreference::Mica;
    check(request, Material::Mica);
    request.preference = BackdropPreference::MicaAlt;
    check(request, Material::MicaAlt);
    request.preference = BackdropPreference::Acrylic;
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
fn acrylic_deactivation_and_reactivation_switch_between_tints_and_solid() {
    use super::material::{BackdropPreference, Material, Request};
    use crate::design::Palette;
    use nsh_core::desktop::Backdrop;

    let light = Palette {
        sheet: 0xf9f9f9,
        rail: 0xdbe7f1,
        ink: 0x1a1a1a,
        muted: 0x464646,
        accent: 0x004584,
        line: 0xe4e4e4,
    };
    let dark = Palette {
        sheet: 0x292929,
        rail: 0x334750,
        ink: 0xf3f3f3,
        muted: 0xc8c8c8,
        accent: 0x76d4ff,
        line: 0x303030,
    };
    assert_eq!(light.window(), 0xf3f3f3);
    assert_eq!(dark.window(), 0x202020);

    let active = Request {
        build: 22621,
        composited: true,
        native_glass: true,
        preference: BackdropPreference::Acrylic,
        active: true,
        high_contrast: false,
        transparency: true,
        effects: true,
    };

    for (palette, mica_reading_alpha) in [(light, 0.52), (dark, 0.48)] {
        let nav_acrylic = u32::from(rgb(palette.window()).alpha(0.65));
        let read_acrylic = u32::from(rgb(palette.sheet).alpha(0.85));
        let nav_solid = u32::from(rgb(palette.window()));
        let read_solid = u32::from(rgb(palette.sheet));

        assert_eq!(
            u32::from(Material::Mica.navigation(palette)),
            u32::from(rgb(palette.window()).alpha(0.12))
        );
        assert_eq!(
            u32::from(Material::Mica.reading(palette)),
            u32::from(rgb(palette.sheet).alpha(mica_reading_alpha))
        );
        assert_eq!(
            u32::from(Material::MicaAlt.navigation(palette)),
            u32::from(rgb(palette.window()).alpha(0.12))
        );
        assert_eq!(
            u32::from(Material::MicaAlt.reading(palette)),
            u32::from(rgb(palette.sheet).alpha(mica_reading_alpha))
        );

        let steps = [
            (
                Material::Solid,
                active,
                Material::Acrylic,
                Some(Backdrop::Popover),
                rgba(0),
                nav_acrylic,
                read_acrylic,
            ),
            (
                Material::Acrylic,
                Request {
                    active: false,
                    ..active
                },
                Material::Inactive,
                Some(Backdrop::None),
                rgb(palette.window()),
                nav_solid,
                read_solid,
            ),
            (
                Material::Inactive,
                Request {
                    active: false,
                    transparency: false,
                    ..active
                },
                Material::TransparencyOff,
                None,
                rgb(palette.window()),
                nav_solid,
                read_solid,
            ),
            (
                Material::TransparencyOff,
                Request {
                    transparency: false,
                    ..active
                },
                Material::TransparencyOff,
                None,
                rgb(palette.window()),
                nav_solid,
                read_solid,
            ),
            (
                Material::TransparencyOff,
                active,
                Material::Acrylic,
                Some(Backdrop::Popover),
                rgba(0),
                nav_acrylic,
                read_acrylic,
            ),
        ];

        for (prev, request, expected, transition, bg, nav, read) in steps {
            let next = request
                .resolve::<()>(|target| {
                    assert_eq!(target, Material::Acrylic);
                    Ok(())
                })
                .unwrap();
            assert_eq!(next, expected);
            assert_eq!(prev.transition(next), transition);
            assert_eq!(next.background(palette.window()), bg);
            assert_eq!(u32::from(next.navigation(palette)), nav);
            assert_eq!(u32::from(next.reading(palette)), read);
        }
    }
}

#[cfg(windows)]
#[test]
fn windows_system_high_contrast_and_observe_work_without_core_window() {
    let result = super::material::test_observe_smoke();
    assert!(
        result.is_ok(),
        "Win32 material observer failed without CoreWindow: {result:?}"
    );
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
