//! The scrim belongs to the modal owner. The editor and its input nodes
//! stay mounted while the owner gains or loses the renderer reservation.
use crate::controls::Panel;
use nsh_core::prelude::*;
use prompthub_core::state::AuthorizationSnapshot;

pub(crate) fn backdrop(
    panel: &Panel,
    authorization: Signal<Option<AuthorizationSnapshot>>,
    failed: Signal<bool>,
    top: impl Fn() -> bool + 'static,
) -> View {
    #[cfg(windows)]
    {
        let host = panel.host;
        let state = panel.state.clone();
        let design = panel.design;
        let marker = signal(None);
        effect(move || {
            let current = design.get();
            failed.set(false);
            if let Some(access) = authorization.get()
                && host.frost.get()
                && host.active()
                && top()
                && !current.colors.high_contrast()
            {
                let state = state.clone();
                let lease = gpui_renderer_d3d11::frost::reserve(current.colors.sheet, move || {
                    state.authorization_snapshot().ok() == Some(access)
                });
                let (report, failure) = tokio::sync::oneshot::channel();
                lease.on_failure(move || {
                    let _ = report.send(());
                });
                spawn(async move {
                    if failure.await.is_ok() {
                        failed.set(true);
                    }
                });
                marker.set(Some(lease.scrim()));
                cleanup(move || drop(lease));
            } else {
                marker.set(None);
            }
        });
        crate::design::panel_backdrop(design, move || marker.get())
    }
    #[cfg(not(windows))]
    {
        let _ = (authorization, failed, top);
        crate::design::backdrop(panel.design)
    }
}

#[cfg(all(windows, test))]
mod tests {
    use gpui::{Bounds, Corners, Quad, ScaledPixels as Px, Scene, point, size};
    use gpui_renderer_d3d11::frost::{region, reserve};
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn frost_never_reuses_a_panel_from_another_registration_or_non_modal_scene() {
        let access = Rc::new(Cell::new(7));
        let epoch = access.clone();
        let lease = reserve(0xf9f9f9, move || epoch.get() == 7);
        let scrim = Quad {
            bounds: Bounds::new(point(Px(0.), Px(0.)), size(Px(800.), Px(600.))),
            background: gpui::rgba(lease.scrim()).into(),
            ..Default::default()
        };
        let panel = Quad {
            bounds: Bounds::new(point(Px(16.), Px(16.)), size(Px(768.), Px(568.))),
            order: 1,
            background: gpui::rgb(0xf9f9f9).into(),
            ..Default::default()
        };
        let mut scene = Scene::default();
        scene.quads.extend([scrim, panel]);
        assert!(region(&scene, (800, 600)).is_err());
        scene.quads.extend(
            [Quad {
                corner_radii: Corners::all(Px(8.)),
                ..panel
            }; 4],
        );
        assert_eq!(region(&scene, (800, 600)).unwrap(), Some(1..6));
        scene.quads.push(scrim);
        assert!(region(&scene, (800, 600)).is_err());
        scene.quads.pop();
        access.set(9);
        assert_eq!(region(&scene, (800, 600)).unwrap(), None);
        let _next = reserve(0xf9f9f9, || true);
        assert!(region(&scene, (800, 600)).is_err());
    }

    #[test]
    fn frost_source_tracks_only_pre_modal_content_and_panel_geometry() {
        use gpui_renderer_d3d11::frost::Source;
        let lease = reserve(0xf9f9f9, || true);
        let canvas = Bounds::new(point(Px(0.), Px(0.)), size(Px(900.), Px(700.)));
        let base = Quad {
            bounds: canvas,
            background: gpui::rgb(0x101010).into(),
            ..Default::default()
        };
        let overlay = Quad {
            order: 1,
            background: gpui::rgba(lease.scrim()).into(),
            ..base
        };
        let panel = Quad {
            bounds: Bounds::new(point(Px(40.), Px(32.)), size(Px(820.), Px(632.))),
            order: 2,
            corner_radii: Corners::all(Px(8.)),
            background: gpui::rgb(0xf9f9f9).into(),
            ..base
        };
        let mut scene = Scene::default();
        scene
            .quads
            .extend([base, overlay, panel, Quad { order: 3, ..base }]);
        let identify = |s: &Scene| Source::identify(s, 1, &Default::default()).unwrap();
        let original = identify(&scene);
        scene.quads[3].background = gpui::rgb(0xffffff).into();
        assert!(original == identify(&scene));
        scene.quads[0].background = gpui::rgb(0xffffff).into();
        assert!(original != identify(&scene));
        scene.quads[0] = base;
        scene.quads[2].bounds.origin.x = Px(36.);
        assert!(original != identify(&scene));
    }
}
