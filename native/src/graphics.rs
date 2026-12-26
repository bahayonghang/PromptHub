//! GPUI chooses Wayland ahead of X11. Do not let a headless or software-only
//! machine become the library owner when it cannot show a usable desktop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Display {
    Wayland,
    X11,
}

pub fn preflight(
    headless: bool,
    wayland: bool,
    x11: bool,
    connect: impl FnOnce(Display) -> bool,
    accelerated: impl FnOnce() -> bool,
) -> Result<Display, &'static str> {
    if headless || !(wayland || x11) {
        return Err("Open PromptHub in a Wayland or X11 desktop session with GPUI_HEADLESS unset.");
    }
    let display = if wayland {
        Display::Wayland
    } else {
        Display::X11
    };
    if !connect(display) {
        return Err(match display {
            Display::Wayland => {
                "Cannot connect to Wayland. Check the compositor and WAYLAND_DISPLAY."
            }
            Display::X11 => "Cannot connect to X11. Check DISPLAY and the session permissions.",
        });
    }
    if !accelerated() {
        return Err(
            "No hardware Vulkan adapter. Install the GPU driver and Vulkan loader or use the previous PromptHub desktop.",
        );
    }
    Ok(display)
}

#[cfg(target_os = "linux")]
pub fn check() -> Result<Display, &'static str> {
    use std::env::var_os;
    let set = |key| var_os(key).is_some_and(|value| !value.is_empty());
    preflight(
        var_os("GPUI_HEADLESS").is_some(),
        set("WAYLAND_DISPLAY"),
        set("DISPLAY"),
        |display| match display {
            Display::Wayland => wayland_client::Connection::connect_to_env().is_ok(),
            Display::X11 => x11rb::connect(None).is_ok(),
        },
        || {
            use wgpu::{Backends, DeviceType, Instance, InstanceDescriptor};
            let instance = Instance::new(InstanceDescriptor {
                backends: Backends::VULKAN,
                flags: Default::default(),
                backend_options: Default::default(),
                memory_budget_thresholds: Default::default(),
                display: None,
            });
            futures_lite::future::block_on(instance.enumerate_adapters(Backends::VULKAN))
                .into_iter()
                .any(|device| {
                    matches!(
                        device.get_info().device_type,
                        DeviceType::DiscreteGpu
                            | DeviceType::IntegratedGpu
                            | DeviceType::VirtualGpu
                    )
                })
        },
    )
}
