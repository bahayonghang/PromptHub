mod divider;
mod palette;
pub(crate) mod rail;
mod settings;
mod width;

pub(crate) use width::NavigationWidth;

use std::rc::Rc;

use nsh_core::{element::after_render, prelude::*};
use prompthub_native::{
    locale::LibraryText,
    routes::{self, DESTINATIONS, Destination, FocusTarget, Location},
};

use crate::{
    controls::{focus_ref, quiet},
    dashboard,
    design::{self, Design, Palette},
    library::{Session, Surface},
    maintenance, preferences, privacy, shortcuts, system, transfer, updates,
};

#[derive(Clone, Copy)]
struct Navigation {
    session: Signal<Option<Rc<Session>>>,
    current: Signal<&'static Destination>,
    compact: Memo<bool>,
    divider: divider::Divider,
    back: ElementRef,
    dashboard: ElementRef,
    settings: ElementRef,
    password_composing: Signal<bool>,
    palette: palette::Launcher,
    finder: settings::Finder,
}

impl Navigation {
    fn open(self, destination: &'static Destination) {
        self.finder.reset();
        self.navigate(destination, true);
    }

    fn navigate(self, destination: &'static Destination, focus: bool) {
        let previous = self.current.get_untracked().location;
        if previous != destination.location {
            self.divider.cancel();
            let returning = batch(|| {
                let returning = self.session.get_untracked().is_some_and(|session| {
                    session.navigate(destination.location == Location::Library)
                });
                self.current.set(destination);
                returning
            });
            if returning || !focus {
                return;
            }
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
    let palette = palette::Launcher::new(surface.host.palette);
    // The visible NSH window owns its viewport. The app root is a separate
    // hidden host; only a single-surface mount uses the ambient viewport.
    let client = nsh_core::element::desktop::current_window();
    let client_width = signal(client.state().map_or_else(
        || window().width.0,
        |state| state.content_bounds.size.width.0,
    ));
    let navigation = Navigation {
        session: surface.session,
        current: signal_with(&routes::LIBRARY, SignalEquals::Never),
        divider: divider::Divider::new(client_width, surface, palette.shown),
        compact: computed(move || client_width.get() <= 760.),
        back: focus_ref(),
        dashboard: focus_ref(),
        settings: focus_ref(),
        finder: settings::Finder::new(),
        password_composing: signal(false),
        palette,
    };
    navigation.finder.watch(navigation);
    navigation.bind_palette(surface);
    let receipts = preferences::GeneralReceipts::new();
    let (sender, mut triggers) = tokio::sync::mpsc::unbounded_channel();
    let bindings = shortcuts::Bindings::new(sender);
    let window = nsh_core::element::desktop::current_window();
    bindings.mount_local(move || {
        surface.host.active()
            && !navigation.palette.shown.get()
            && !navigation.password_composing.get()
            && !navigation.finder.composing.get()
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
            if action != shortcuts::Action::Show && surface.host.covers_content() {
                continue;
            }
            surface.activate();
            match action {
                shortcuts::Action::Show => {}
                _ if live.modal_active()
                    || live.composing()
                    || navigation.password_composing.get_untracked()
                    || navigation.finder.composing.get_untracked() =>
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
    let workspace = crate::controls::input_layer(move || {
        !surface.host.covers_content()
            && !surface
                .session
                .with(|live| live.as_ref().is_some_and(|s| s.modal_active()))
    });
    view()
        .relative()
        .size_full()
        // Measure the unpartitioned client, never the remaining reading pane.
        .on_layout(move |bounds: &Bounds<Points>| client_width.set(bounds.size.width.0))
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
            workspace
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
                        .bg(move || {
                            surface
                                .host
                                .material
                                .get()
                                .reading(surface.design.get().colors)
                        })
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
                            let error = surface
                                .session
                                .get()?
                                .navigation_width
                                .error(surface.copy())?;
                            Some(
                                text(error)
                                    .test_id("navigation-width-error")
                                    .role(AccessibilityRole::Status)
                                    .label(error)
                                    .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                                    .px_4()
                                    .pb_2(),
                            )
                        }))
                        .child(dynamic(move || {
                            navigation
                                .current
                                .get()
                                .settings_section
                                .map(|_| navigation.finder.view(navigation, surface))
                        }))
                        .child(dynamic(move || {
                            if navigation.current.get().location == Location::General {
                                return None;
                            }
                            receipts.pending_notice(surface.session.get()?.panel.clone())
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
                                    untracked(|| preferences::general(panel, receipts))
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
                            let mut pane = scroll().flex_1().min_h(px(0.)).min_w(px(0.)).mb_4();
                            let mut detail = view().flex_col().px_5().py_2().gap_4();
                            if route.settings_section.is_some() {
                                pane = pane.test_id("settings-scroll");
                                detail = detail.test_id("settings-detail").max_w(px(980.));
                            }
                            pane.child(detail.child(content)).into_element()
                        })),
                )
                .child(dynamic(move || {
                    surface.session.get()?;
                    if navigation.compact.get() {
                        return None;
                    }
                    Some(
                        navigation
                            .divider
                            .view(surface.copy(), surface.design.get().colors),
                    )
                })),
        )
        // Keep blocking forms outside the rail and results, which rebuild on appearance changes.
        .child(dynamic(move || surface.session.get()?.context_dialog()))
        .child(dynamic(move || {
            surface.session.get().map(|live| live.organization_dialog())
        }))
        .child(dynamic(move || {
            surface.session.get().map(|live| live.copy.overlay())
        }))
        .child(dynamic(move || {
            surface.session.get().map(|live| live.editor.overlay())
        }))
        .child(navigation.palette_overlay())
        .child(surface.window_dialog())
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
                .test_id("nav-back")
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
    let compact = navigation.compact;
    let material = session.panel.host.material;
    let mut rail = view()
        .test_id("workbench-rail")
        .bg(move || material.get().navigation(colors))
        .role(AccessibilityRole::Navigation)
        .label(if current.settings_section.is_some() {
            copy.settings
        } else {
            "PromptHub"
        })
        .w(move || {
            px(if compact.get() {
                56.
            } else {
                navigation.divider.width()
            })
        })
        .flex_shrink_0()
        .flex_col()
        .gap_1()
        .py_3()
        .px_2()
        .child(
            view()
                .test_id("nav-identity")
                .flex_none()
                .flex_row()
                .min_h(px(36.))
                .items_center()
                .px_3()
                .gap_2()
                .style_when(compact, |s| s.px_0().justify_center())
                .child(rail::Icon::Hub.draw(colors.accent))
                .child(
                    text("PromptHub")
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_base()
                        .min_w(px(0.))
                        .truncate()
                        .style_when(compact, |s| s.hidden()),
                ),
        );
    if current.settings_section.is_some() {
        let mut items = view().flex_col().gap_1().py_1();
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
            .child(rail::rule(colors))
            .child(
                text(copy.settings)
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .font_weight(FontWeight::SEMIBOLD)
                    .px_3()
                    .truncate()
                    .style_when(compact, |s| s.hidden()),
            )
            .child(scroll().flex_1().min_h(px(0.)).child(items))
            .child(rail::rule(colors))
            .child(navigation.palette_button(session, colors));
    }
    let general =
        routes::resolve("settings", Some("general")).expect("General settings are mounted");
    let settings = rail::item(
        compact,
        colors,
        rail::Icon::Settings,
        copy.settings,
        navigation.settings,
        move || navigation.open(general),
    )
    .label(copy.settings_label)
    .tooltip(rail::tooltip(copy.settings_label, colors))
    .test_id("nav-settings");
    let mut library = destination_link(&routes::LIBRARY, current, copy, navigation, colors);
    if current.location == Location::Library {
        rail = rail.child(session.rail_create(colors, compact));
        library = library.child(session.collection_count(colors, compact));
    }
    rail = rail
        .child(rail::rule(colors))
        .child(library)
        .child(destination_link(
            &routes::DASHBOARD,
            current,
            copy,
            navigation,
            colors,
        ));
    if current.location == Location::Library {
        rail = rail
            .child(rail::rule(colors))
            .child(session.filters(copy, colors, compact));
    } else {
        rail = rail.child(view().flex_1());
    }
    rail.child(rail::rule(colors))
        .child(navigation.palette_button(session, colors))
        .child(settings)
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
    let target = if destination.location == Location::Dashboard {
        navigation.dashboard
    } else if destination.settings_section.is_some() {
        navigation.finder.category(destination.location)
    } else {
        focus_ref()
    };
    let id = match destination.location {
        Location::Library => "nav-library",
        Location::Dashboard => "nav-dashboard",
        Location::General => "nav-general",
        Location::Appearance => "nav-appearance",
        Location::Security => "nav-security",
        Location::Storage => "nav-storage",
        Location::Backup => "nav-backup",
        Location::DataPath => "nav-data-path",
        Location::System => "nav-system",
        Location::Shortcuts => "nav-shortcuts",
        Location::Updates => "nav-updates",
    };
    let entry = rail::item(
        navigation.compact,
        colors,
        rail::Icon::Destination(destination.location),
        title,
        target,
        move || navigation.open(destination),
    )
    .test_id(id)
    .role(AccessibilityRole::Tab)
    .tooltip(rail::tooltip(title, colors))
    .accessibility_state(AccessibilityState {
        selected,
        ..Default::default()
    });
    rail::highlight(entry, computed(move || selected), colors)
}
