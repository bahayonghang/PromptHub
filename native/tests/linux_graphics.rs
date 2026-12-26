#[test]
fn a_missing_session_or_loader_does_not_allow_startup() {
    use graphics::{Display, preflight};
    for (headless, wayland, x11) in [(true, true, true), (false, false, false)] {
        assert!(
            preflight(
                headless,
                wayland,
                x11,
                |_| panic!("no display"),
                || panic!("no display")
            )
            .is_err()
        );
    }
    let failed = preflight(
        false,
        true,
        true,
        |display| {
            assert_eq!(display, Display::Wayland);
            false
        },
        || panic!("no connection"),
    );
    assert!(failed.unwrap_err().contains("Wayland"));
    for (wayland, x11, expected) in [(true, true, Display::Wayland), (false, true, Display::X11)] {
        assert!(
            preflight(false, wayland, x11, |_| true, || false)
                .unwrap_err()
                .contains("Vulkan")
        );
        assert_eq!(
            preflight(false, wayland, x11, |_| true, || true).unwrap(),
            expected
        );
    }
}

#[path = "../src/graphics.rs"]
pub mod graphics;
