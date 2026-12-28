//! A covered dialog keeps its solid sheet and live fields. Only the input
//! owner dims the window and reserves a filter on the undimmed scene.
use crate::controls::Panel;
use nsh_core::prelude::*;

impl Panel {
    pub(crate) fn blocking(&self, sheet: View, top: impl Fn() -> bool + 'static) -> View {
        let failed = signal(false);
        let language = self.language;
        let status = dynamic(move || {
            failed.get().then(|| {
                text(crate::editor::Words::for_tag(language.get()).frost_failed)
                    .role(AccessibilityRole::Status)
                    .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
            })
        });
        backdrop(self, failed, top).child(sheet.child(status))
    }
}

fn backdrop(panel: &Panel, failed: Signal<bool>, top: impl Fn() -> bool + 'static) -> View {
    let top = computed(top);
    #[cfg(windows)]
    {
        let host = panel.host;
        let state = panel.state.clone();
        let design = panel.design;
        let marker = signal(None);
        effect(move || {
            let current = design.get();
            failed.set(false);
            if let Some(access) = host.authorization.get()
                && host.frost.get()
                && top.get()
                && !current.colors.high_contrast()
            {
                let state = state.clone();
                let (report, failure) = tokio::sync::oneshot::channel();
                let lease = gpui_renderer_d3d11::frost::reserve(
                    current.colors.sheet,
                    move |publish| state.publish_if_current(access, publish).unwrap_or(false),
                    move || {
                        let _ = report.send(());
                    },
                );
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
        crate::design::panel_backdrop(design, move || top.get(), move || marker.get())
    }
    #[cfg(not(windows))]
    {
        let _ = failed;
        crate::design::panel_backdrop(panel.design, move || top.get(), || None)
    }
}

#[cfg(all(windows, test))]
pub(crate) static FROST_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(all(windows, test))]
mod tests {
    use gpui::{Bounds, Corners, Quad, ScaledPixels as Px, Scene, point, size};
    use gpui_renderer_d3d11::frost::{region, reserve};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn frost_never_reuses_a_panel_from_another_registration_or_non_modal_scene() {
        let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
        let access = Arc::new(AtomicUsize::new(7));
        let register = || {
            let epoch = access.clone();
            reserve(
                0xf9f9f9,
                move |publish| {
                    if epoch.load(Ordering::Acquire) != 7 {
                        return false;
                    }
                    publish();
                    true
                },
                || {},
            )
        };
        let lease = register();
        let mut scrim = Quad {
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
        // Failed leases stay solid. A valid split fill needs a new lease.
        let valid = register();
        scrim.background = gpui::rgba(valid.scrim()).into();
        scene.quads[0] = scrim;
        scene.quads.extend(
            [Quad {
                corner_radii: Corners::all(Px(8.)),
                ..panel
            }; 4],
        );
        assert_eq!(region(&scene, (800, 600)).unwrap(), Some(1..6));
        access.store(9, Ordering::Release);
        assert_eq!(region(&scene, (800, 600)).unwrap(), None);
        let next = reserve(
            0xf9f9f9,
            |publish| {
                publish();
                true
            },
            || {},
        );
        // A stale scrim is ignored. Duplicates of the current one are invalid.
        assert_eq!(region(&scene, (800, 600)).unwrap(), None);
        scrim.background = gpui::rgba(next.scrim()).into();
        scene.quads[0] = scrim;
        scene.quads.push(scrim);
        assert!(region(&scene, (800, 600)).is_err());
    }

    #[test]
    fn frost_waits_for_the_current_scene_but_reports_persistent_absence_once() {
        let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
        let failures = Arc::new(AtomicUsize::new(0));
        let report = failures.clone();
        let lease = reserve(
            0xf9f9f9,
            |publish| {
                publish();
                true
            },
            move || {
                report.fetch_add(1, Ordering::SeqCst);
            },
        );
        let missing = Scene::default();
        let mut matching = Scene::default();
        matching.quads.extend([
            Quad {
                bounds: Bounds::new(point(Px(0.), Px(0.)), size(Px(800.), Px(600.))),
                background: gpui::rgba(lease.scrim()).into(),
                ..Default::default()
            },
            Quad {
                bounds: Bounds::new(point(Px(16.), Px(16.)), size(Px(768.), Px(568.))),
                corner_radii: Corners::all(Px(8.)),
                order: 1,
                background: gpui::rgb(0xf9f9f9).into(),
                ..Default::default()
            },
        ]);
        for _ in 0..2 {
            assert_eq!(region(&missing, (800, 600)).unwrap(), None);
        }
        assert_eq!(region(&matching, (800, 600)).unwrap(), Some(1..2));
        for _ in 0..2 {
            assert_eq!(region(&missing, (800, 600)).unwrap(), None);
        }
        assert_eq!(failures.load(Ordering::SeqCst), 0);
        assert!(region(&missing, (800, 600)).is_err());
        assert_eq!(region(&matching, (800, 600)).unwrap(), None);
        assert_eq!(failures.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn frost_source_tracks_only_pre_modal_content_and_panel_geometry() {
        let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
        use gpui_renderer_d3d11::frost::Source;
        let lease = reserve(
            0xf9f9f9,
            |publish| {
                publish();
                true
            },
            || {},
        );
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
        scene.surfaces.push(gpui::PaintSurface {
            order: 4,
            bounds: canvas,
            content_mask: Default::default(),
        });
        assert!(original == identify(&scene));
        scene.surfaces[0].order = 0;
        assert!(Source::identify(&scene, 1, &Default::default()).is_none());
        scene.surfaces.clear();
        let key = gpui::LayerKey(7);
        scene.layers.frames.push(gpui::LayerFrame {
            key,
            generation: 1,
            background: gpui::rgb(0xffffff),
            tile_size: 64,
            content: std::rc::Rc::new(Scene::default()).into(),
            dirty_tiles: Vec::new(),
        });
        scene.polychrome_sprites.push(gpui::PolychromeSprite {
            order: 4,
            pad: 0,
            grayscale: false.into(),
            opacity: 1.,
            bounds: canvas,
            content_mask: Default::default(),
            corner_radii: Default::default(),
            tile: gpui::AtlasTile {
                texture_id: gpui::layer_tile_texture_id(key),
                tile_id: gpui::layer_tile_id(gpui::TileCoord { x: 0, y: 0 }),
                padding: 0,
                bounds: Default::default(),
            },
        });
        assert!(original == identify(&scene));
        scene.polychrome_sprites[0].order = 0;
        let with_tile = identify(&scene);
        assert!(original != with_tile);
        scene.layers.frames[0].generation += 1;
        assert!(with_tile != identify(&scene));
        scene.layers.clear();
        scene.polychrome_sprites.clear();
        scene.quads[0].background = gpui::rgb(0xffffff).into();
        assert!(original != identify(&scene));
        scene.quads[0] = base;
        scene.quads[2].bounds.origin.x = Px(36.);
        assert!(original != identify(&scene));
    }
}
