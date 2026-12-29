use super::{Item, Panel, Words, action, get_platform, identity};
use crate::{controls::focus_ref, design::Design};
use nsh_core::{
    element::after_render,
    keymap::{Key, Keystroke},
    prelude::*,
};

// Verbatim files from the published kubai-icons-nsh 0.36.0 crate, including
// its additional yldm-tech credit and Go font notice. No runtime file access.
const LICENSE: &str = include_str!("../../assets/kubai/LICENSE-ICONS");
const NOTICES: &str = include_str!("../../assets/kubai/THIRD-PARTY-NOTICES.txt");

pub(super) fn version(panel: &Panel) -> AnyElement {
    let language = panel.language;
    let design = panel.design;
    dynamic(move || {
        let w = Words::for_tag(language.get());
        let system = crate::system::Words::for_tag(language.get());
        let version = format!(
            "{}: {} · {}: {} ({})",
            w.installed,
            identity::VERSION,
            system.platform,
            get_platform(),
            std::env::consts::ARCH
        );
        let open = signal(false);
        let toggle = Item::Licenses.target();
        let reader = focus_ref();
        let caption = move || {
            if open.get() {
                w.hide_licenses
            } else {
                w.licenses
            }
        };
        view()
            .flex_col()
            .flex_none()
            .gap_2()
            .child(
                view()
                    .test_id("installed-version")
                    .focusable(true)
                    .accessible(true)
                    .role(AccessibilityRole::Status)
                    .element_ref(&Item::Version.target())
                    .label(version.clone())
                    .focus_visible(|s| {
                        s.outline(px(2.))
                            .outline_color(move || rgb(design.get().colors.focus()))
                    })
                    .child(text(version).font_weight(FontWeight::SEMIBOLD)),
            )
            .child(
                view().flex_row().child(
                    action(caption, w.licenses, design, move || {
                        let show = !open.get_untracked();
                        open.set(show);
                        let target = if show { reader } else { toggle };
                        after_render(move || target.focus());
                    })
                    .test_id("icon-notices")
                    .max_w_full()
                    .min_h(px(36.))
                    .element_ref(&toggle)
                    .label(caption)
                    .accessibility_state(move || AccessibilityState {
                        expanded: Some(open.get()),
                        ..Default::default()
                    }),
                ),
            )
            .child(dynamic(move || {
                open.get().then(|| document(reader, w, design))
            }))
    })
    .into_element()
}

fn document(reader: ElementRef, w: &'static Words, design: Memo<Design>) -> View {
    let viewport = element_ref();
    let keys = [
        Key::Up,
        Key::Down,
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
    ];
    view()
        .test_id("icon-reader")
        .element_ref(&reader)
        .focusable(true)
        // A grouped accessible element would fold both notice texts into its label.
        .role(AccessibilityRole::Region)
        .label(w.licenses)
        .hint(w.read_licenses)
        .capture_keys(KeyCapture::keys(keys.map(|key| Keystroke {
            key,
            modifiers: Default::default(),
        })))
        .on_key_down(move |event: &KeyEvent| {
            if !event.default_prevented || event.is_composing {
                return;
            }
            let delta = match event.key.as_str() {
                "ArrowUp" => -40.,
                "ArrowDown" => 40.,
                "PageUp" => -160.,
                "PageDown" => 160.,
                "Home" => return viewport.scroll_to(point(px(0.), px(0.)), false),
                "End" => return viewport.scroll_to_end(false),
                _ => return,
            };
            viewport.scroll_by(point(px(0.), px(delta)));
        })
        .flex_col()
        .flex_none()
        .min_w(px(0.))
        .rounded(px(6.))
        .bg(move || rgb(design.get().colors.well()))
        .text_color(move || rgb(design.get().colors.ink))
        .focus_visible(|s| {
            s.outline(px(2.))
                .outline_offset(px(2.))
                .outline_color(move || rgb(design.get().colors.focus()))
        })
        .p_3()
        .gap_2()
        .child(text(w.read_licenses))
        .child(
            scroll()
                .test_id("icon-notices-scroll")
                .element_ref(&viewport)
                .h(px(224.))
                .child(text(LICENSE).test_id("icon-license").flex_none())
                .child(text(NOTICES).test_id("icon-third-party").flex_none()),
        )
}
