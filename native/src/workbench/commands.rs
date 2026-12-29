use std::{rc::Rc, time::Duration};

use nsh_core::{
    AccessibilityActionDef, LiveRegion,
    element::{Composition, KeyOptions, after_render, key_label, on_key_with},
    prelude::*,
};
use prompthub_core::{
    commands::prompt::prompt_suggestions, services::prompt::Suggestion,
    state::AuthorizationSnapshot,
};
use prompthub_native::{
    publication::LibraryView,
    routes::{self, Destination, Location, modal_keys},
};

use super::{Design, Navigation, Session, Surface, preferences, shortcuts};
use crate::{
    controls::{remember_focus, text_input},
    return_point::{Viewport, nearest},
};

crate::catalog!(
    Words,
    "commands",
    search,
    new,
    favorites,
    view,
    theme,
    empty,
    loading,
    failed,
    save_failed,
);

pub(super) fn destination() -> &'static Destination {
    routes::resolve("settings", Some("commands")).expect("Commands is mounted")
}

#[derive(Clone, Copy)]
struct Source {
    page: &'static Destination,
    target: ElementRef,
    setting: Option<super::settings::Control>,
    access: Option<AuthorizationSnapshot>,
}

#[derive(Clone, Copy)]
pub(super) struct Commands {
    source: Stored<Option<Source>>,
    input: ElementRef,
    query: Signal<String>,
    pub(super) focused: Signal<bool>,
    pub(super) binding: Signal<bool>,
    cancel_binding: Signal<()>,
    pub(super) composing: Signal<bool>,
    pub(super) binding_composing: Signal<bool>,
    pub(super) theme_error: Signal<bool>,
    pub(super) pending: Signal<bool>,
}

impl Commands {
    pub(super) fn new() -> Self {
        let input = element_ref();
        remember_focus(input);
        let focused = signal(false);
        input.on_focus_in(move || focused.set(true));
        input.on_focus_out(move || focused.set(false));
        Self {
            input,
            focused,
            source: stored(None),
            query: signal(String::new()),
            binding: signal(false),
            cancel_binding: signal_with((), SignalEquals::Never),
            composing: signal(false),
            binding_composing: signal(false),
            theme_error: signal(false),
            pending: signal(false),
        }
    }

    pub(super) fn leave(self) {
        self.source.replace(None);
        self.focused.set(false);
        self.binding.set(false);
        self.composing.set(false);
        self.binding_composing.set(false);
        self.query.set(String::new());
    }

    pub(super) fn theme_notice(self, surface: Surface) -> impl IntoElement {
        dynamic(move || {
            self.theme_error.get().then(|| {
                let message = Words::for_tag(surface.language.get()).save_failed;
                text(message)
                    .test_id("commands-theme-error")
                    .role(AccessibilityRole::Status)
                    .label(message)
                    .accessibility_live_region(|| LiveRegion::Polite)
                    .px_5()
                    .pb_2()
            })
        })
    }
}

impl Navigation {
    pub(super) fn enter_commands(self, focus: bool) {
        let page = self.current.get_untracked();
        if page.location != Location::Commands {
            if page.location == Location::Dashboard {
                self.tabs.remember();
            }
            let target = if self.focus.0.get().is_some_and(|stop| stop.is(self.back)) {
                self.back
            } else {
                self.finder.source()
            };
            let access = self
                .session
                .get_untracked()
                .and_then(|live| live.editor.authorization.get_untracked());
            self.commands.source.replace(Some(Source {
                page,
                target,
                setting: self.finder.control.get(),
                access,
            }));
        }
        if focus {
            self.focus_lookup();
        }
    }

    fn focus_lookup(self) {
        self.finder.focused.set(false);
        self.commands.binding.set(false);
        self.commands.focused.set(true);
        after_render(move || self.commands.input.focus());
    }

    pub(super) fn escape_commands(self) {
        if self.commands.binding.get_untracked() {
            self.commands.cancel_binding.set(());
            return self.focus_lookup();
        }
        if self.finder.focused.get_untracked() {
            return self.focus_lookup();
        }
        if !self.commands.query.with_untracked(String::is_empty) {
            self.commands.query.set(String::new());
            return self.focus_lookup();
        }
        let Some(source) = self.commands.source.get() else {
            return;
        };
        let current = self
            .session
            .get_untracked()
            .and_then(|live| live.panel.state.authorization_snapshot().ok());
        if current.is_none() || current != source.access {
            return self.return_to_library();
        }
        self.finder.reset();
        self.finder.returning.replace(source.setting);
        self.navigate(source.page, false);
        if source.page.location != Location::Library && !self.tabs.returning() {
            after_render(move || {
                if source.setting.is_none() || self.finder.returning.get().is_some() {
                    source.target.focus();
                }
            });
        }
    }

    pub(super) fn commands_page(
        self,
        live: &Session,
        bindings: Rc<shortcuts::Bindings>,
    ) -> AnyElement {
        let design = live.panel.design;
        let tag = live.panel.language;
        let lookup = preferences::group(design, move || Words::for_tag(tag.get()).search)
            .child(Picker::mount(self, live));
        let shortcuts = preferences::group(design, move || {
            shortcuts::words::Words::for_tag(tag.get()).title
        })
        .child(shortcuts::section(
            live.panel.clone(),
            bindings,
            self.commands.binding,
            self.commands.binding_composing,
            self.commands.cancel_binding,
        ));
        preferences::groups(design, [lookup, shortcuts]).into_element()
    }
}

enum Matches {
    Pending,
    Returning { ids: Vec<String>, index: usize },
    Ready(Vec<Suggestion>),
    Failed,
}

impl Matches {
    fn prompts(&self) -> &[Suggestion] {
        match self {
            Self::Ready(items) => items,
            _ => &[],
        }
    }
}

#[derive(Clone, Copy)]
enum Command {
    New,
    Favorites,
    View,
    Theme,
}

const MAX_HITS: usize = 5;
const COMMANDS: [Command; 4] = [
    Command::New,
    Command::Favorites,
    Command::View,
    Command::Theme,
];

#[derive(Clone, Copy)]
struct Picker {
    navigation: Navigation,
    matches: Signal<Matches>,
    active: Signal<Option<usize>>,
    options: [ElementRef; MAX_HITS + COMMANDS.len()],
    list: ElementRef,
    viewport: Stored<Viewport>,
    design: Memo<Design>,
}

impl Picker {
    fn mount(navigation: Navigation, live: &Session) -> View {
        let design = live.panel.design;
        let words = Words::for_tag(live.panel.language.get());
        let picker = Self {
            navigation,
            matches: signal_with(Matches::Pending, SignalEquals::Never),
            active: signal(None),
            options: std::array::from_fn(|_| element_ref()),
            list: element_ref(),
            viewport: stored(Viewport::default()),
            design,
        };
        let page = navigation.commands;
        picker.watch(live);
        picker.bind(live.panel.host);
        let authorization = live.editor.authorization;
        let field = dynamic(move || {
            // Replace the native input as well as clearing the model: queued
            // IME events from an earlier unlock belong to the retired node.
            let generation = authorization.get().map_or(0, |access| access.generation());
            let field = text_input(words.search, design)
                .test_id("commands-input")
                .element_ref(&page.input)
                .accessibility_controls(picker.list)
                .accessibility_active_descendant(move || {
                    picker.active_slot().map(|slot| picker.options[slot])
                })
                .placeholder(words.search)
                .placeholder_color(move || rgb(design.get().colors.muted))
                .value(page.query)
                .on_change(move |value: &str| {
                    page.focused.set(true);
                    page.query.set(value.to_owned());
                })
                .on_composition_change(move |event: &Composition| {
                    page.composing.set(event.composing);
                })
                .on_blur(move || page.composing.set(false));
            view()
                .key(generation.to_string())
                .flex_col()
                .flex_none()
                .child(field)
        });
        view()
            .flex_col()
            .flex_none()
            .gap_2()
            .child(field)
            .child(dynamic(move || {
                let status = picker.matches.with(|matches| match matches {
                    Matches::Pending | Matches::Returning { .. } if !page.composing.get() => {
                        Some(words.loading)
                    }
                    Matches::Ready(items) if items.is_empty() => Some(words.empty),
                    Matches::Failed => Some(words.failed),
                    _ => None,
                });
                status.map(|status| {
                    text(status)
                        .test_id("commands-status")
                        .role(AccessibilityRole::Status)
                        .label(status)
                        .accessibility_live_region(|| LiveRegion::Polite)
                        .text_color(move || rgb(design.get().colors.muted))
                })
            }))
            .child(picker.listbox(words))
    }

    fn watch(self, live: &Session) {
        let state = live.panel.state.clone();
        let authorization = live.editor.authorization;
        let page = self.navigation.commands;
        let session = self.navigation.session;
        let editing = stored(false);
        let access = stored(authorization.get_untracked());
        // Each committed edit owns its debounce, read token and delivery.
        // Route disposal cancels publication, not an admitted worker's lease.
        effect(move || {
            let Some(live) = session.get() else {
                return;
            };
            let current = authorization.get();
            if access.replace(current) != current {
                self.reset();
            }
            if live.editor.active() {
                editing.replace(true);
                return;
            }
            let keyword = page.query.get();
            let returning = editing.replace(false);
            if returning {
                // Retire the rows before restoring input. Only the previous
                // order and cursor can help locate the new selection.
                if let Some(index) = self.active.get_untracked() {
                    let ids = self.matches.with_untracked(|matches| {
                        matches.prompts().iter().map(|p| p.id.clone()).collect()
                    });
                    self.active.set(None);
                    self.matches.set(Matches::Returning { ids, index });
                }
                if untracked(|| live.panel.host.active()) {
                    page.focused.set(true);
                    after_render(move || page.input.focus_in_place());
                }
            } else {
                self.active.set(None);
                self.matches.set(Matches::Pending);
                self.reveal(0);
            }
            if page.composing.get() {
                return;
            }
            let mut scope = LibraryView::default();
            let Ok((request, _)) = scope.request(&state) else {
                return self.publish(Matches::Failed);
            };
            if Some(request.authorization()) != current {
                return self.reset();
            }
            cleanup(move || drop(scope));
            let state = state.clone();
            spawn(async move {
                if !keyword.is_empty() && !returning {
                    timer(Duration::from_millis(40)).await;
                }
                let worker = state.clone();
                let results = blocking(move || prompt_suggestions(&keyword, &worker)).await;
                batch(|| {
                    let published = request.publish(&state, || {
                        self.publish(match results {
                            Ok(Ok(items)) => Matches::Ready(items),
                            _ => Matches::Failed,
                        });
                    });
                    if !matches!(published, Ok(true)) {
                        self.reset();
                    }
                });
            });
        });
    }

    fn reset(self) {
        self.active.set(None);
        self.matches.set(Matches::Pending);
        self.navigation.commands.query.set(String::new());
        self.navigation.commands.composing.set(false);
    }

    fn publish(self, matches: Matches) {
        let hits = matches.prompts();
        let index = match self.active.get_untracked() {
            // Only commands are selectable while a read is pending.
            Some(command) => Some(hits.len() + command),
            None => self.matches.with_untracked(|before| match before {
                // An empty or failed refresh must not turn Enter into New.
                Matches::Returning { ids, index } => {
                    nearest(ids, *index, hits.iter().map(|p| p.id.as_str()))
                }
                _ => Some(0),
            }),
        };
        self.active.set(index);
        self.matches.set(matches);
        self.reveal(index.unwrap_or(0));
    }

    fn bind(self, host: crate::window::Host) {
        effect(move || {
            let nav = self.navigation;
            if !host.active()
                || !nav.commands.focused.get()
                || nav.finder.focused.get()
                || nav.busy_input()
                || nav
                    .session
                    .with(|s| s.as_ref().is_none_or(|live| live.modal_active()))
            {
                return;
            }
            for (key, forward) in [("up", false), ("down", true)] {
                on_key_with(
                    key,
                    KeyOptions {
                        repeat: true,
                        ..modal_keys()
                    },
                    move |_| {
                        let count =
                            self.matches.with_untracked(|m| m.prompts().len()) + COMMANDS.len();
                        let next = match (self.active.get_untracked(), forward) {
                            (None, true) => 0,
                            (None, false) => count - 1,
                            (Some(index), true) => (index + 1).min(count - 1),
                            (Some(index), false) => index.saturating_sub(1),
                        };
                        self.active.set(Some(next));
                        self.reveal(next);
                    },
                );
            }
            on_key_with("enter", modal_keys(), move |_| {
                if let Some(slot) = untracked(|| self.active_slot()) {
                    self.activate(slot);
                }
            });
        });
    }

    fn height(self) -> f32 {
        (40. * self.design.get().scale).ceil()
    }

    fn reveal(self, index: usize) {
        let mut viewport = self.viewport.get();
        if viewport.height > 0. {
            // The search effect also calls reveal. A scale change can resize
            // the rows but must never restart a query or reset its command.
            let row = self.matches.with_untracked(|matches| match matches {
                Matches::Returning { ids, .. } => ids.len() + index,
                _ => index,
            });
            let offset = viewport.reveal(row, untracked(|| self.height()));
            if offset != viewport.offset {
                viewport.offset = offset;
                self.viewport.replace(viewport);
                self.list.scroll_to_offset(px(offset), false);
            }
        }
    }

    // Keyboard positions follow visible rows. Automation targets must keep
    // their identity while the asynchronous hits are inserted above them.
    fn active_slot(self) -> Option<usize> {
        let index = self.active.get()?;
        let count = self.matches.with(|m| m.prompts().len());
        Some(if index < count {
            index
        } else {
            MAX_HITS + index - count
        })
    }

    fn activate(self, slot: usize) {
        let nav = self.navigation;
        if nav.current.get_untracked().location != Location::Commands || !nav.accepts_commands() {
            return;
        }
        let Some(live) = nav.session.get_untracked() else {
            return;
        };
        if slot < MAX_HITS {
            let access = live.editor.authorization.get_untracked();
            if access.is_none() || live.panel.state.authorization_snapshot().ok() != access {
                self.reset();
                return live.editor.revoke();
            }
            let Some(id) = self
                .matches
                .with_untracked(|m| m.prompts().get(slot).map(|prompt| prompt.id.clone()))
            else {
                return;
            };
            self.active.set(Some(slot));
            live.editor.open(id);
            return;
        }
        match COMMANDS[slot - MAX_HITS] {
            Command::New => nav.new_prompt(),
            Command::Favorites => {
                live.show_favorites();
                nav.return_to_library();
                after_render(move || live.search_field.focus());
            }
            Command::View => {
                live.toggle_view();
                nav.return_to_library();
            }
            Command::Theme => preferences::toggle_mode(&live.panel, nav.commands.theme_error),
        }
    }

    fn listbox(self, words: &'static Words) -> impl IntoElement {
        let mut rows = view().flex_col().child(dynamic(move || {
            self.matches.with(|matches| {
                let mut hits = view().flex_col();
                if let Matches::Returning { ids, .. } = matches {
                    // Keep the scroll extent and action positions without
                    // leaving a stale target in the accessibility tree.
                    let rows = ids.len() as f32;
                    return hits.flex_none().h(move || px(rows * self.height()));
                }
                for (slot, prompt) in matches.prompts().iter().enumerate() {
                    hits = hits.child(self.row(
                        slot,
                        &format!("commands-prompt-{}", prompt.id),
                        &prompt.title,
                        None,
                    ));
                }
                hits
            })
        }));
        for (offset, command) in COMMANDS.iter().enumerate() {
            let (id, title, key) = match command {
                Command::New => ("commands-new", words.new, Some("mod+n")),
                Command::Favorites => ("commands-favorites", words.favorites, None),
                Command::View => ("commands-view", words.view, None),
                Command::Theme => ("commands-theme", words.theme, Some("mod+shift+l")),
            };
            rows = rows.child(self.row(MAX_HITS + offset, id, title, key));
        }
        scroll()
            .element_ref(&self.list)
            .test_id("commands-list")
            .role(AccessibilityRole::Listbox)
            .label(words.search)
            .flex_none()
            .h(move || px(self.height() * 7.))
            .on_layout(move |bounds: &Bounds<Points>| {
                self.viewport.replace(Viewport {
                    height: bounds.size.height.0,
                    ..self.viewport.get()
                });
                if let Some(index) = self.active.get_untracked() {
                    self.reveal(index);
                }
            })
            .on_scroll(move |event: &ScrollEvent| {
                self.viewport.replace(Viewport {
                    offset: event.offset.y.0,
                    ..self.viewport.get()
                });
            })
            .child(rows)
    }

    fn row(self, slot: usize, id: &str, title: &str, key: Option<&str>) -> View {
        let design = self.design;
        let selected = computed(move || self.active_slot() == Some(slot));
        let label = SharedString::from(title.to_owned());
        let mut row = view()
            .key(id.to_owned())
            .test_id(id)
            .element_ref(&self.options[slot])
            .accessible(true)
            .role(AccessibilityRole::Option)
            .label(label.clone())
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                ..Default::default()
            })
            .accessibility_actions(vec![AccessibilityActionDef {
                name: "activate".into(),
                label: None,
            }])
            .on_accessibility_action(move |action: &str| {
                if action == "activate" {
                    self.activate(slot);
                }
            })
            .on_press(move || self.activate(slot))
            .flex_row()
            .items_center()
            .gap_2()
            .px_3()
            .h(move || px(self.height()))
            .flex_none()
            .rounded(px(6.))
            .hover(|s| s.bg(move || rgb(design.get().colors.well())))
            .active(|s| {
                s.bg(move || rgb(design.get().colors.control()))
                    .outline(px(1.))
                    .outline_offset(px(-1.))
                    .outline_color(move || rgb(design.get().colors.focus()))
            })
            .style_when(selected, |s| {
                s.bg(move || rgb(design.get().colors.rail))
                    .outline(px(2.))
                    .outline_offset(px(-2.))
                    .outline_color(move || rgb(design.get().colors.focus()))
            })
            .child(
                text(label)
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .style_when(selected, |s| s.underline()),
            );
        if let Some(key) = key {
            let hint = key_label(key);
            row = row.hint(hint.clone()).child(text(hint).text_color(move || {
                let c = design.get().colors;
                rgb(c.muted)
            }));
        }
        row
    }
}
