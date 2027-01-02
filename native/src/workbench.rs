mod commands;
mod divider;
mod input;
pub(crate) mod rail;
mod settings;
mod width;

pub(crate) use input::bind_editor_commands;
pub(crate) use width::NavigationWidth;

use std::rc::Rc;

use nsh_core::{element::after_render, prelude::*};
use prompthub_native::{
    locale::LibraryText,
    routes::{self, DESTINATIONS, Destination, Location},
};

use crate::{
    controls::{FocusMemory, focus_ref},
    dashboard,
    design::{self, Design, Palette},
    library::{Session, Surface},
    preferences, privacy, shortcuts, transfer,
};

#[derive(Clone, Copy)]
struct Navigation {
    session: Signal<Option<Rc<Session>>>,
    current: Signal<&'static Destination>,
    compact: Memo<bool>,
    divider: divider::Divider,
    back: ElementRef,
    dashboard: ElementRef,
    tabs: dashboard::Tabs,
    settings: ElementRef,
    password_composing: Signal<bool>,
    commands: commands::Commands,
    focus: FocusMemory,
    finder: settings::Finder,
}

impl Navigation {
    fn open(self, destination: &'static Destination) {
        if destination.location == Location::Commands && !self.accepts_commands() {
            return;
        }
        batch(|| {
            self.navigate(destination, true);
            self.finder.reset();
        });
    }

    fn navigate(self, destination: &'static Destination, focus: bool) {
        let previous = self.current.get_untracked().location;
        if destination.location != Location::Dashboard && destination.location != Location::Commands
        {
            self.tabs.cancel();
        }
        if destination.location == Location::Commands {
            self.enter_commands(focus);
        } else if previous == Location::Commands {
            self.commands.leave();
        }
        if previous != destination.location {
            self.divider.cancel();
            let returning = batch(|| {
                let returning = self.session.get_untracked().is_some_and(|session| {
                    session.navigate(destination.location == Location::Library)
                });
                self.current.set(destination);
                returning
            });
            if returning || destination.location == Location::Commands {
                return;
            }
            if !focus {
                if destination.location == Location::Library {
                    let link = self.finder.category(Location::Commands);
                    after_render(move || link.focus());
                }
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
    let focus = FocusMemory::new();
    provide_context(focus);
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
        divider: divider::Divider::new(client_width, surface),
        compact: computed(move || client_width.get() <= 760.),
        back: focus_ref(),
        dashboard: focus_ref(),
        tabs: dashboard::Tabs::new(),
        settings: focus_ref(),
        finder: settings::Finder::new(),
        password_composing: signal(false),
        commands: commands::Commands::new(),
        focus,
    };
    navigation.finder.watch(navigation);
    navigation.bind_inputs(surface);
    let receipts = preferences::GeneralReceipts::new();
    let (sender, mut triggers) = tokio::sync::mpsc::unbounded_channel();
    let bindings = shortcuts::Bindings::new(sender);
    let window = nsh_core::element::desktop::current_window();
    bindings.mount_local(move || {
        surface.host.active()
            && !navigation.busy_input()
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
                    || untracked(|| navigation.busy_input()) =>
                {
                    continue;
                }
                shortcuts::Action::NewPrompt => navigation.new_prompt(),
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
        .on_layout(move |bounds: &Bounds<Points>| {
            client_width.set(bounds.size.width.0);
            if let Some(live) = surface.session.get_untracked() {
                if let Some(origin) = live.context_menu.set_viewport(bounds.size) {
                    live.restore_origin(origin);
                }
                if let Some(target) = live.filter_bar.set_viewport(bounds.size) {
                    live.restore_filter_trigger(target);
                }
            }
        })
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
                                .px_5()
                                .py_3()
                                .child(dynamic(move || header(surface, navigation))),
                        )
                        .child(navigation.commands.theme_notice(surface))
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
                                Location::Dashboard => {
                                    untracked(|| dashboard::section(panel, navigation.tabs))
                                }
                                // Each section owns its drafts. A palette change must not recreate
                                // the owner or dispose a pending confirmation or save.
                                Location::General => untracked(|| {
                                    preferences::general(
                                        panel,
                                        receipts,
                                        surface,
                                        session.editor.clone(),
                                    )
                                }),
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
                                Location::DataBackups => untracked(|| {
                                    let live = session.clone();
                                    transfer::section(panel, move || live.refresh(false))
                                }),
                                Location::Commands => untracked(|| {
                                    navigation.commands_page(&session, bindings.clone())
                                }),
                            };
                            if route.location == Location::Library {
                                return content;
                            }
                            let mut pane = scroll().flex_1().min_h(px(0.)).min_w(px(0.)).mb_4();
                            let mut detail = view().flex_col().px_5().py_2().gap_4();
                            if route.settings_section.is_some() {
                                pane = pane.test_id("settings-scroll");
                                detail = detail.test_id("settings-detail").min_w(px(0.));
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
        .child(dynamic(move || {
            surface.session.get().map(|live| live.toast_overlay())
        }))
        .child(dynamic(move || {
            surface
                .session
                .get()
                .map(|live| live.duplicate_notice_overlay())
        }))
        .child(dynamic(move || surface.session.get()?.context_dialog()))
        .child(dynamic(move || {
            surface.session.get().map(|live| live.organization_dialog())
        }))
        .child(dynamic(move || {
            surface.session.get().map(|live| live.duplicate_dialog())
        }))
        .child(dynamic(move || {
            surface.session.get()?.trash_detail_dialog()
        }))
        .child(dynamic(move || {
            surface.session.get()?.trash_confirm_dialog()
        }))
        .child(dynamic(move || {
            surface
                .session
                .get()
                .map(|live| live.context_menu_overlay())
        }))
        .child(dynamic(move || {
            surface
                .session
                .get()
                .map(|live| live.filter_popover_overlay())
        }))
        .child(dynamic(move || {
            surface.session.get().map(|live| live.copy.overlay())
        }))
        .child(dynamic(move || {
            surface.session.get().map(|live| live.editor.overlay())
        }))
        .child(surface.window_dialog())
}

fn header(surface: Surface, navigation: Navigation) -> View {
    let route = navigation.current.get();
    let copy = surface.copy();
    let width = signal(0.);
    let compact = computed(move || width.get() < 512. * surface.design.get().scale.max(1.));
    let mut bar = view()
        .test_id("workbench-header")
        .flex_1()
        .min_w(px(0.))
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .on_layout(move |bounds: &Bounds<Points>| width.set(bounds.size.width.0));
    if let Some(live) = surface.session.get() {
        if route.location == Location::Library {
            return bar.child(live.search_box(compact));
        }
        bar = bar.child(
            rail::Icon::Back
                .secondary(
                    copy.return_library,
                    copy.return_library,
                    compact,
                    surface.design,
                )
                .test_id("nav-back")
                .element_ref(&navigation.back)
                .on_press(move || {
                    if !surface.host.covers_content() && !live.modal_active() {
                        navigation.return_to_library();
                    }
                }),
        );
    }
    // Keep the title together; let it take its own line at large text scales.
    bar.child(
        text((route.title)(copy))
            .test_id("destination-title")
            .role(AccessibilityRole::Header)
            .flex_none()
            .max_w_full()
            .text_size(px(18.))
            .font_weight(FontWeight::SEMIBOLD),
    )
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
                .child(rail::brand(colors.accent))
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
            .child(scroll().flex_1().min_h(px(0.)).child(items));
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
        .child(destination_link(
            commands::destination(),
            current,
            copy,
            navigation,
            colors,
        ))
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
    let selected =
        if destination.location == Location::Library && current.location == Location::Library {
            let session = navigation.session;
            computed(move || {
                session
                    .get()
                    .is_some_and(|s| !s.library_filtered_reactive())
            })
        } else {
            let flag = current.location == destination.location;
            computed(move || flag)
        };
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
        Location::DataBackups => "nav-data-backups",
        Location::Commands => "nav-commands",
    };
    let mut entry = rail::item(
        navigation.compact,
        colors,
        rail::Icon::Destination(destination.location),
        title,
        target,
        move || {
            if destination.location == Location::Library
                && navigation.current.get_untracked().location == Location::Library
            {
                if let Some(live) = navigation.session.get_untracked() {
                    live.clear_filters();
                }
                return;
            }
            navigation.open(destination);
        },
    )
    .test_id(id)
    .role(
        if destination.location == Location::Commands && current.settings_section.is_none() {
            AccessibilityRole::Button
        } else {
            AccessibilityRole::Tab
        },
    )
    .accessibility_state(move || AccessibilityState {
        selected: selected.get(),
        ..Default::default()
    });
    if destination.location == Location::Commands {
        let key = nsh_core::element::key_label("mod+k");
        entry = entry
            .hint(key.clone())
            .tooltip(rail::tooltip(format!("{title} · {key}"), colors))
            .child(
                text(key)
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(rgb(colors.muted))
                    .style_when(navigation.compact, |s| s.hidden()),
            );
    } else {
        entry = entry.tooltip(rail::tooltip(title, colors));
    }
    rail::highlight(entry, selected, colors)
}
