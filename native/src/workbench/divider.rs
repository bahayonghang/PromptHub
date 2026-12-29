use crate::{controls::focus_ref, design::Palette, library::Surface};
use nsh_core::{
    AccessibilityActionDef, AccessibilityValue,
    keymap::{Key, Keystroke},
    prelude::*,
};
use prompthub_native::locale::LibraryText;

pub(super) const DEFAULT: f32 = 232.;
pub(super) const MIN: f32 = 184.;
const STEP: f32 = 8.;

#[derive(Clone, Copy, PartialEq)]
struct Drag {
    client: f32,
    pixel_ratio: f32,
    scale: Option<f32>,
    origin: Point<Points>,
    second_click: bool,
    exceeded_slop: bool,
    start: f32,
    width: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Divider {
    client: Signal<f32>,
    surface: Surface,
    drag: Signal<Option<Drag>>,
    enabled: Memo<bool>,
    pub dragging: Memo<bool>,
}

impl Divider {
    pub fn new(client: Signal<f32>, surface: Surface, palette: Signal<bool>) -> Self {
        let drag = signal(None::<Drag>);
        let enabled = computed(move || {
            surface.host.active()
                && !palette.get()
                && surface
                    .session
                    .get()
                    .is_some_and(|live| !live.modal_active())
        });
        Self {
            client,
            enabled,
            surface,
            drag,
            dragging: computed(move || drag.get().is_some()),
        }
    }

    fn maximum(self) -> f32 {
        // The reading Region includes the one-unit left border.
        (self.client.get() - 480. - 1.).max(MIN)
    }

    pub fn width(self) -> f32 {
        self.drag
            .get()
            .map_or_else(
                || {
                    self.surface
                        .session
                        .with(|live| live.as_ref().map_or(DEFAULT, |s| s.navigation_width.get()))
                },
                |drag| drag.width,
            )
            .min(self.maximum())
    }

    fn commit(self, width: f32) {
        if let Some(live) = self.surface.session.get_untracked() {
            live.navigation_width.save(&live.panel, width);
        }
    }

    pub fn cancel(self) {
        self.drag.set(None);
    }

    fn track(self, page: Point<Points>) -> Option<Drag> {
        let mut drag = self.drag.get_untracked()?;
        drag.width = (drag.start + (page.x.0 - drag.origin.x.0)).clamp(MIN, self.maximum());
        drag.exceeded_slop |= !nsh_core::input::within_press_slop(drag.origin, page);
        Some(drag)
    }

    fn adjust(self, action: &str) {
        if !self.enabled.get_untracked() || self.dragging.get_untracked() {
            return;
        }
        let width = self.width();
        let next = match action {
            "ArrowLeft" | "decrement" => (width - STEP).max(MIN),
            "ArrowRight" | "increment" => (width + STEP).min(self.maximum()),
            "Home" => DEFAULT,
            _ => return,
        };
        if next != width || action == "Home" {
            self.commit(next);
        }
    }

    pub fn view(self, words: &'static LibraryText, colors: Palette) -> View {
        let target = focus_ref();
        let suppress_click = stored(false);
        let window = nsh_core::element::desktop::current_window();
        let client = window.clone();
        cleanup(move || {
            self.drag.try_set(None);
        });
        effect(move || {
            if let Some(drag) = self.drag.get()
                && (!self.enabled.get()
                    || self.client.get() != drag.client
                    // A surface can change DPI before the window publishes
                    // its new bounds, or without a separate desktop window.
                    || pixel_ratio() != drag.pixel_ratio
                    || window.state().is_some_and(|s| {
                        !s.focused
                            || !s.visible
                            || s.minimized
                            || Some(s.scale_factor) != drag.scale
                    }))
            {
                self.cancel();
                target.cancel_press();
            }
        });
        let keys = [Key::Left, Key::Right, Key::Home].map(|key| Keystroke {
            key,
            modifiers: Default::default(),
        });
        view()
            .absolute()
            .top(px(0.))
            .left(move || px(self.width() - 6.))
            .w(px(12.))
            .h_full()
            // A non-focusable wrapper keeps a focused input editing during
            // a drag. The inner press handler still supplies a Tab stop.
            .focusable(false)
            .child(
                view()
                    .test_id("workbench-divider")
                    .element_ref(&target)
                    .size_full()
                    .accessible(true)
                    .disabled(move || !self.enabled.get())
                    .accessibility_state(move || AccessibilityState {
                        disabled: !self.enabled.get(),
                        ..Default::default()
                    })
                    .role(AccessibilityRole::Adjustable)
                    .label(words.navigation_width)
                    .hint(words.resize_help)
                    .tooltip(super::rail::tooltip(words.resize_help, colors))
                    .accessibility_value(move || {
                        Some(AccessibilityValue {
                            min: Some(MIN),
                            max: Some(self.maximum()),
                            now: Some(self.width()),
                            ..Default::default()
                        })
                    })
                    .accessibility_actions(
                        ["increment", "decrement"]
                            .map(|name| AccessibilityActionDef {
                                name: name.into(),
                                label: None,
                            })
                            .to_vec(),
                    )
                    .on_accessibility_action(move |name: &str| self.adjust(name))
                    .capture_keys(KeyCapture::keys(keys))
                    .on_key_down(move |event: &KeyEvent| {
                        if event.default_prevented {
                            self.adjust(&event.key);
                        }
                    })
                    .cursor(Cursor::EwResize)
                    .items_center()
                    .justify_center()
                    .child(
                        view()
                            .pointer_events(PointerEvents::None)
                            .w(px(4.))
                            .h(px(32.))
                            .rounded_full()
                            .bg(rgb(colors.muted)),
                    )
                    .claim_touches(TouchClaim::on_start())
                    .keep_touches(true)
                    .on_responder_grant(move |event: &ResponderEvent| {
                        if !self.enabled.get_untracked() {
                            return;
                        }
                        let width = self.width();
                        suppress_click.replace(true);
                        self.drag.set(Some(Drag {
                            client: self.client.get_untracked(),
                            pixel_ratio: pixel_ratio(),
                            scale: client.state().map(|s| s.scale_factor),
                            origin: event.page,
                            second_click: false,
                            exceeded_slop: false,
                            start: width,
                            width,
                        }));
                    })
                    .on_press_down(move |event: &PressEvent| {
                        if let Some(mut drag) = self.drag.get_untracked() {
                            drag.second_click = event.clicks == 2;
                            self.drag.set(Some(drag));
                        }
                    })
                    .on_responder_move(move |event: &ResponderEvent| {
                        if let Some(drag) = self.track(event.page) {
                            self.drag.set(Some(drag));
                        }
                    })
                    .on_responder_release(move |event: &ResponderEvent| {
                        let Some(drag) = self.track(event.page) else {
                            return;
                        };
                        // GPUI confirms a double click after release. Don't save
                        // its jitter as a resize. A single drag stays precise.
                        let resize = drag.exceeded_slop
                            || (!drag.second_click && drag.origin.x != event.page.x);
                        suppress_click.replace(resize);
                        batch(|| {
                            self.cancel();
                            if resize && drag.width != drag.start {
                                self.commit(drag.width);
                            }
                        });
                    })
                    .on_responder_terminate(move |_: &ResponderEvent| self.cancel())
                    .on_press(move |event: &PressEvent| match event.clicks {
                        _ if !self.enabled.get_untracked() => {}
                        0 => self.adjust("Home"),
                        _ if suppress_click.get() => {}
                        1 => target.focus_in_place(),
                        2 => self.adjust("Home"),
                        _ => {}
                    })
                    .hover(|s| {
                        s.bg(rgb(colors.rail))
                            .outline(px(1.))
                            .outline_offset(px(-1.))
                            .outline_color(rgb(colors.focus()))
                    })
                    .style_when(self.dragging, |s| {
                        s.bg(rgb(colors.rail))
                            .outline(px(2.))
                            .outline_offset(px(-2.))
                            .outline_color(rgb(colors.focus()))
                    })
                    .focus_visible(|s| {
                        s.outline(px(2.))
                            .outline_offset(px(-2.))
                            .outline_color(rgb(colors.focus()))
                    }),
            )
    }
}
