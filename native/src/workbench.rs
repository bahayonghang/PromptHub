mod palette;

use std::rc::Rc;

use nsh_core::{element::after_render, prelude::*};
use prompthub_native::{
    locale::LibraryText,
    routes::{self, DESTINATIONS, Destination, FocusTarget, Location},
};

use crate::{
    controls::{choice_feedback, focus_ref, quiet},
    dashboard,
    design::{self, Design, Palette},
    library::{Session, Surface},
    maintenance, preferences, privacy, shortcuts, system, transfer, updates,
};

#[derive(Clone, Copy)]
struct Navigation {
    session: Signal<Option<Rc<Session>>>,
    current: Signal<&'static Destination>,
    client_width: Memo<f32>,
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
    // The visible NSH window owns its viewport. The app root is a separate
    // hidden host; only a single-surface mount uses the ambient viewport.
    let client = nsh_core::element::desktop::current_window();
    let client_width = computed(move || {
        client.state().map_or_else(
            || window().width.0,
            |state| state.content_bounds.size.width.0,
        )
    });
    let navigation = Navigation {
        session: surface.session,
        current: signal_with(&routes::LIBRARY, SignalEquals::Never),
        client_width,
        back: focus_ref(),
        dashboard: focus_ref(),
        settings: focus_ref(),
        password_composing: signal(false),
        palette,
    };
    navigation.bind_palette(surface);
    let auto_save = preferences::AutoSaveReceipt::new();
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
        .bg(move || surface.host.background(surface.design.get().colors))
        .text_color(move || rgb(surface.design.get().colors.ink))
        .text_size(px(14.))
        .font_family(move || {
            surface
                .settings
                .with(|saved| design::font_family(saved, surface.language.get()))
        })
        .child(
            view()
                .size_full()
                .flex_row()
                .child(dynamic(move || {
                    surface.session.get().map(|live| {
                        rail(
                            &live,
                            navigation,
                            navigation.current.get(),
                            surface.copy(),
                            surface.design.get(),
                        )
                    })
                }))
                .child(
                    view()
                        .test_id("workbench-content")
                        .role(AccessibilityRole::Region)
                        .label(move || (navigation.current.get().title)(surface.copy()))
                        .bg(move || rgb(surface.design.get().colors.sheet))
                        .border_l_1()
                        .border_color(move || rgb(surface.design.get().colors.line))
                        .flex_1()
                        .min_w(px(0.))
                        .flex_col()
                        .child(
                            view()
                                .flex_row()
                                .flex_shrink_0()
                                .items_center()
                                .gap_2()
                                .px_4()
                                .py_3()
                                .child(dynamic(move || header(surface, navigation)))
                                // Keep Quit mounted across the transition from opening to ready.
                                .child(dynamic(move || {
                                    let copy = surface.copy();
                                    quiet(copy.quit, copy.quit_label, surface.design, move || {
                                        surface.quit()
                                    })
                                })),
                        )
                        .child(dynamic(move || {
                            if navigation.current.get().location == Location::General {
                                return None;
                            }
                            auto_save.pending_notice(surface.session.get()?.panel.clone())
                        }))
                        .child(dynamic(move || {
                            let Some(session) = surface.session.get() else {
                                return surface.rows();
                            };
                            let route = navigation.current.get();
                            let panel = session.panel.clone();
                            let content = match route.location {
                                Location::Library => session.results(),
                                Location::Dashboard => untracked(|| dashboard::section(panel)),
                                // Each section owns its drafts. A palette change must not recreate
                                // the owner or dispose a pending confirmation or save.
                                Location::General => {
                                    untracked(|| preferences::general(panel, auto_save))
                                }
                                Location::Appearance => {
                                    untracked(|| preferences::appearance(panel))
                                }
                                Location::Security => untracked(|| {
                                    privacy::section(
                                        panel,
                                        session.editor.authorization,
                                        navigation.password_composing,
                                    )
                                }),
                                Location::Storage => untracked(|| {
                                    let live = session.clone();
                                    transfer::section(panel, move || live.refresh(false))
                                }),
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
                                Location::Shortcuts => {
                                    untracked(|| shortcuts::section(panel, bindings.clone()))
                                }
                                Location::Updates => {
                                    untracked(|| updates::section(panel, session.editor.clone()))
                                }
                            };
                            if route.location == Location::Library {
                                return content;
                            }
                            scroll()
                                .flex_1()
                                .min_h(px(0.))
                                .min_w(px(0.))
                                .mb_4()
                                .child(view().flex_col().px_5().py_2().gap_4().child(content))
                                .into_element()
                        })),
                ),
        )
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

fn rail_width(theme: Design, client_width: f32) -> f32 {
    // Keep at least two thirds of narrow windows available for reading.
    let limit = (client_width / 12.).floor() * 4.;
    (200. * theme.scale).min(limit).clamp(192., 264.)
}

fn header(surface: Surface, navigation: Navigation) -> View {
    let route = navigation.current.get();
    let copy = surface.copy();
    let session = surface.session.get();
    let mut bar = view()
        .flex_1()
        .min_w(px(0.))
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2();
    if let Some(live) = &session
        && route.location == Location::Library
    {
        bar = bar.child(live.search_box());
    } else {
        // Let the title wrap as a unit. A percentage-width flex child can
        // measure at one glyph per line before the header width is resolved.
        bar = bar
            .child(
                text((route.title)(copy))
                    .role(AccessibilityRole::Header)
                    .flex_none()
                    .max_w_full()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(view().flex_1());
    }
    match (route.first_action(session.is_some()), session) {
        (FocusTarget::Refresh, Some(session)) => {
            bar = bar.child(quiet(
                copy.refresh,
                copy.refresh_label,
                surface.design,
                move || session.refresh(true),
            ));
        }
        (FocusTarget::Back, _) => {
            bar = bar.child(
                quiet(
                    copy.return_library,
                    copy.return_library,
                    surface.design,
                    move || navigation.return_to_library(),
                )
                .element_ref(&navigation.back),
            );
        }
        _ => {}
    }
    bar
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
        .test_id("workbench-rail")
        .role(AccessibilityRole::Navigation)
        .label(if current.settings_section.is_some() {
            copy.settings
        } else {
            "PromptHub"
        })
        .w(move || px(rail_width(theme, navigation.client_width.get())))
        .flex_shrink_0()
        .flex_col()
        .gap_2()
        .py_4()
        .px_3()
        .child(
            text("PromptHub")
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(18.))
                .px_2()
                .pb_2(),
        )
        .child(navigation.palette_button(session, colors));
    if current.settings_section.is_some() {
        let mut items = view().gap_2().p_1();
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
    let settings = quiet(copy.settings, copy.settings_label, colors, move || {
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
            .gap_2()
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
    rail = rail.child(session.rail_create(colors));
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
        .rounded(px(6.))
        .px_3()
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
    let entry = match destination.location {
        Location::Security => entry.test_id("nav-security"),
        Location::Storage => entry.test_id("nav-storage"),
        _ => entry,
    };
    if selected {
        entry
            .bg(rgb(colors.rail))
            .text_color(rgb(colors.accent))
            .underline()
    } else {
        entry
            .pl_3()
            .element_ref(&focus_ref())
            .focusable(true)
            .on_press(move || navigation.open(destination))
            .map(|entry| choice_feedback(entry, colors))
    }
}
