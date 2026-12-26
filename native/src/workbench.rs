mod palette;

use std::rc::Rc;

use nsh_core::{element::after_render, keymap::Keystroke, prelude::*};
use prompthub_native::{
    locale::LibraryText,
    routes::{self, DESTINATIONS, Destination, FocusTarget, Location},
};

use crate::{
    controls::{action, focus_ref},
    dashboard,
    design::{self, Design, Palette},
    library::{Session, Surface},
    maintenance, preferences, privacy, shortcuts, system, transfer, updates,
};

#[derive(Clone, Copy)]
struct Navigation {
    session: Signal<Option<Rc<Session>>>,
    current: Signal<&'static Destination>,
    back: ElementRef,
    dashboard: ElementRef,
    settings: ElementRef,
    password_composing: Signal<bool>,
    palette: palette::Launcher,
}

impl Navigation {
    fn open(self, destination: &'static Destination) {
        let previous = self.current.get_untracked().location;
        if previous != destination.location {
            batch(|| {
                if let Some(session) = self.session.get_untracked() {
                    session.navigate(destination.location == Location::Library);
                }
                self.current.set(destination);
            });
            let target = match destination.location {
                Location::Library if previous == Location::Dashboard => self.dashboard,
                Location::Library => self.settings,
                _ => self.back,
            };
            after_render(move || target.focus());
        }
    }

    fn return_to_library(self) {
        self.open(&routes::LIBRARY);
    }
}

pub fn mount(surface: Surface) -> impl IntoElement {
    let palette = palette::Launcher::new();
    let navigation = Navigation {
        session: surface.session,
        current: signal_with(&routes::LIBRARY, SignalEquals::Never),
        back: focus_ref(),
        dashboard: focus_ref(),
        settings: focus_ref(),
        password_composing: signal(false),
        palette,
    };
    navigation.bind_palette(surface);
    let (sender, mut triggers) = tokio::sync::mpsc::unbounded_channel();
    let bindings = shortcuts::Bindings::new(sender);
    let window = nsh_core::element::desktop::current_window();
    bindings.mount_local(move || {
        surface.host.active()
            && !navigation.palette.shown.get()
            && !navigation.password_composing.get()
            && window
                .state()
                .is_some_and(|s| s.focused && s.visible && !s.minimized)
            && surface
                .session
                .get()
                .is_some_and(|s| !s.modal_active() && !s.composing())
    });
    let listener = bindings.clone();
    spawn(async move {
        while let Some(action) = triggers.recv().await {
            let Some(live) = surface.session.get_untracked() else {
                continue;
            };
            if surface.host.covers_content()
                || (navigation.palette.shown.get_untracked() && action != shortcuts::Action::Show)
            {
                continue;
            }
            surface.activate();
            match action {
                shortcuts::Action::Show => {}
                _ if live.modal_active()
                    || live.composing()
                    || navigation.password_composing.get_untracked() =>
                {
                    continue;
                }
                shortcuts::Action::NewPrompt => {
                    navigation.return_to_library();
                    after_render(move || live.create());
                }
                shortcuts::Action::Dashboard => navigation.open(&routes::DASHBOARD),
            }
            listener.triggered(action);
        }
    });
    view()
        .relative()
        .size_full()
        .flex_col()
        .bg(move || rgb(surface.design.get().colors.sheet))
        .text_color(move || rgb(surface.design.get().colors.ink))
        .text_size(px(14.))
        .font_family(move || {
            surface
                .settings
                .with(|saved| design::font_family(saved, surface.language.get()))
        })
        .capture_keys(move || {
            if !surface.host.active()
                || navigation.palette.shown.get()
                || navigation.password_composing.get()
            {
                KeyCapture::None
            } else if navigation.current.get().location != Location::Library {
                if surface.session.get().is_some_and(|s| s.modal_active()) {
                    return KeyCapture::None;
                }
                KeyCapture::keys([Keystroke::parse_with("escape", false).expect("Escape binding")])
            } else if surface
                .session
                .get()
                .is_some_and(|s| !s.modal_active() && !s.composing())
            {
                KeyCapture::keys(["mod+n", "mod+f"].map(|stroke| {
                    Keystroke::parse_with(stroke, cfg!(target_os = "macos"))
                        .expect("library binding")
                }))
            } else {
                KeyCapture::None
            }
        })
        .on_key_down(move |event: &KeyEvent| {
            if !event.default_prevented
                || event.is_composing
                || event.repeat
                || navigation.palette.shown.get_untracked()
            {
                return;
            }
            let library = navigation.current.get_untracked().location == Location::Library;
            if event.key.as_str() == "Escape"
                && !library
                && !surface
                    .session
                    .get_untracked()
                    .is_some_and(|s| s.modal_active())
            {
                navigation.return_to_library();
            } else if library
                && event.modifiers.holds_shortcut()
                && let Some(live) = surface.session.get_untracked()
                && !live.modal_active()
                && !live.composing()
            {
                if event.key.as_str().eq_ignore_ascii_case("n") {
                    live.create();
                } else if event.key.as_str().eq_ignore_ascii_case("f") {
                    live.search_field.focus();
                }
            }
        })
        .child(dynamic(move || header(surface, navigation)))
        .child(dynamic(move || {
            let Some(session) = surface.session.get() else {
                return view().into_element();
            };
            let route = navigation.current.get();
            let panel = session.panel.clone();
            let content = match route.location {
                Location::Library => session.results(),
                Location::Dashboard => untracked(|| dashboard::section(panel)),
                // Each section owns its drafts. A palette change must not recreate
                // the owner or dispose a pending confirmation or save.
                Location::General => untracked(|| preferences::general(panel)),
                Location::Appearance => untracked(|| preferences::appearance(panel)),
                Location::Security => untracked(|| {
                    privacy::section(
                        panel,
                        session.editor.authorization,
                        navigation.password_composing,
                    )
                }),
                Location::Storage => untracked(|| transfer::section(panel)),
                Location::Backup => untracked(|| maintenance::backup(panel)),
                Location::DataPath => untracked(|| maintenance::data_path(panel)),
                Location::System => untracked(|| {
                    view()
                        .flex_col()
                        .gap_4()
                        .child(surface.window_controls())
                        .child(system::section(panel))
                        .into_element()
                }),
                Location::Shortcuts => untracked(|| shortcuts::section(panel, bindings.clone())),
                Location::Updates => untracked(|| updates::section(panel)),
            };
            let body = view()
                .flex_row()
                .flex_1()
                .min_h(px(0.))
                .child(dynamic(move || {
                    rail(
                        &session,
                        navigation,
                        route,
                        surface.copy(),
                        surface.design.get(),
                    )
                }));
            if route.location == Location::Library {
                return body.child(content).into_element();
            }
            body.child(
                scroll()
                    .flex_1()
                    .min_w(px(0.))
                    .child(view().flex_col().p_5().gap_4().child(content)),
            )
            .into_element()
        }))
        .child(dynamic(move || {
            surface.session.get().map(|live| live.copy.overlay())
        }))
        .child(dynamic(move || {
            surface
                .session
                .get()
                .map(|live| live.editor.overlay(navigation.palette.shown))
        }))
        .child(navigation.palette_overlay())
        .child(surface.window_dialog())
}

fn rail_width(theme: Design) -> f32 {
    (200. * theme.scale).clamp(192., 264.)
}

fn header(surface: Surface, navigation: Navigation) -> View {
    let route = navigation.current.get();
    let copy = surface.copy();
    let theme = surface.design.get();
    let colors = theme.colors;
    let mut heading = view().flex_1().min_w(px(0.)).gap_1().child(
        text((route.title)(copy))
            .role(AccessibilityRole::Header)
            .text_size(px(18.))
            .font_weight(FontWeight::SEMIBOLD),
    );
    let session = surface.session.get();
    if route.location == Location::Library {
        heading = if let Some(live) = &session {
            live.search_box(colors)
        } else {
            heading.child(surface.summary(copy, colors))
        };
    }
    let mut bar = view()
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .gap_3()
        .pr_5()
        .border_b(px(1.))
        .border_color(rgb(colors.line))
        .child(
            view()
                .w(px(rail_width(theme)))
                .flex_shrink_0()
                .h_full()
                .justify_center()
                .px_5()
                .bg(rgb(colors.rail))
                .child(
                    text("PromptHub")
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(16.)),
                ),
        )
        .child(heading.pl_2().py_3());
    match (route.first_action(session.is_some()), session) {
        (FocusTarget::Refresh, Some(session)) => {
            bar = bar.child(action(
                copy.refresh,
                copy.refresh_label,
                colors,
                move || session.refresh(true),
            ));
        }
        (FocusTarget::Back, _) => {
            bar = bar.child(
                action(
                    copy.return_library,
                    copy.return_library,
                    colors,
                    move || navigation.return_to_library(),
                )
                .element_ref(&navigation.back),
            );
        }
        _ => {}
    }
    bar.child(action(copy.quit, copy.quit_label, colors, move || {
        surface.quit()
    }))
}

fn rail(
    session: &Rc<Session>,
    navigation: Navigation,
    current: &'static Destination,
    copy: &'static LibraryText,
    theme: Design,
) -> View {
    let colors = theme.colors;
    let mut rail = view()
        .role(AccessibilityRole::Navigation)
        .w(px(rail_width(theme)))
        .flex_shrink_0()
        .flex_col()
        .gap_3()
        .bg(rgb(colors.rail))
        .py_3()
        .px_3()
        .child(navigation.palette_button(session, colors));
    if current.settings_section.is_some() {
        let mut items = view().gap_1().p_1();
        for destination in DESTINATIONS.iter().filter(|d| d.settings_section.is_some()) {
            items = items.child(destination_link(
                destination,
                current,
                copy,
                navigation,
                colors,
            ));
        }
        return rail
            .child(text(copy.settings).font_weight(FontWeight::SEMIBOLD).px_2())
            .child(scroll().flex_1().child(items));
    }
    let general =
        routes::resolve("settings", Some("general")).expect("General settings are mounted");
    let settings = action(copy.settings, copy.settings_label, colors, move || {
        navigation.open(general)
    })
    .element_ref(&navigation.settings)
    .test_id("nav-settings");
    let mut library = destination_link(&routes::LIBRARY, current, copy, navigation, colors);
    if current.location == Location::Library {
        library = library
            .flex_row()
            .items_center()
            .justify_between()
            .gap_1()
            .child(session.collection_count());
    }
    rail = rail.child(library).child(
        destination_link(&routes::DASHBOARD, current, copy, navigation, colors)
            .test_id("nav-dashboard")
            .element_ref(&navigation.dashboard),
    );
    if current.location == Location::Dashboard {
        return rail.child(view().flex_1()).child(settings);
    }
    let title = session.editor.new_label();
    let live = session.clone();
    rail = rail.child(
        action(title, title, colors, move || live.create())
            .test_id("prompt-new")
            .element_ref(&session.new_button),
    );
    rail.child(session.filters(copy, colors)).child(settings)
}

fn destination_link(
    destination: &'static Destination,
    current: &Destination,
    copy: &LibraryText,
    navigation: Navigation,
    colors: Palette,
) -> View {
    let title = (destination.title)(copy);
    let selected = current.location == destination.location;
    let entry = view()
        .accessible(true)
        .role(AccessibilityRole::Tab)
        .label(title)
        .accessibility_state(AccessibilityState {
            selected,
            ..Default::default()
        })
        .px_2()
        .py_2()
        .child(
            text(title)
                .flex_shrink_1()
                .min_w(px(0.))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                }),
        );
    let entry = if destination.location == Location::Security {
        entry.test_id("nav-security")
    } else {
        entry
    };
    if selected {
        entry
            .bg(rgb(colors.sheet))
            .border_l(px(4.))
            .border_color(rgb(colors.accent))
    } else {
        entry
            .pl_3()
            .element_ref(&focus_ref())
            .focusable(true)
            .on_press(move || navigation.open(destination))
            .hover(|s| s.bg(rgb(colors.sheet)))
            .focus_visible(|s| s.outline(px(2.)).outline_color(rgb(colors.accent)))
    }
}
