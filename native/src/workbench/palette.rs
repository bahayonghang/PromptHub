use std::time::Duration;

use nsh_core::{
    LiveRegion,
    element::{Composition, KeyOptions, after_render, key_label, modal, on_key_with},
    prelude::*,
};
use prompthub_core::{commands::prompt::prompt_suggestions, services::prompt::Suggestion};
use prompthub_native::{
    publication::LibraryView,
    routes::{Location, modal_keys},
};

use super::{Design, Navigation, Palette, Session, Surface, preferences};
use crate::{
    controls::{FocusMemory, focus_ref, remember_focus, text_input},
    return_point::{Invoker, Viewport},
};

crate::catalog!(
    Words,
    "palette",
    title,
    commands,
    search,
    new,
    favorites,
    view,
    theme,
    close,
    empty,
    loading,
    failed,
    save_failed,
);

#[derive(Clone, Copy)]
pub(super) struct Launcher {
    pub(super) shown: Signal<bool>,
    rail: ElementRef,
    focus: FocusMemory,
    origin: Stored<Option<Invoker>>,
    detail_origin: Stored<Option<Invoker>>,
    theme_error: Signal<bool>,
    pending: Signal<Option<LibraryCommand>>,
}

impl Launcher {
    pub(super) fn new(shown: Signal<bool>) -> Self {
        let focus = FocusMemory::new();
        provide_context(focus);
        Self {
            focus,
            origin: stored(None),
            shown,
            rail: focus_ref(),
            detail_origin: stored(None),
            theme_error: signal(false),
            pending: signal(None),
        }
    }

    fn dismiss(self, restore: bool) {
        // NSH restores the previous field for a keyboard-opened modal.
        if let Some(origin) = self.origin.replace(None)
            && restore
        {
            origin.restore(self.rail);
        }
        self.shown.set(false);
    }
}

impl Navigation {
    pub(super) fn bind_palette(self, surface: Surface) {
        let launcher = self.palette;
        effect(move || {
            if !surface.host.active() {
                if !surface.host.covers_content() {
                    launcher.dismiss(false);
                }
                return;
            }
            let Some(live) = self.session.get() else {
                return;
            };
            if self.divider.dragging.get() {
                on_key_with("escape", modal_keys(), move |_| self.divider.cancel());
                return;
            }
            if launcher.shown.get()
                || self.password_composing.get()
                || self.finder.composing.get()
                || live.composing()
                || live.modal_active()
            {
                return;
            }
            // Window commands must also reach a focused input or an empty
            // library with no row to receive a captured key event.
            let library = self.current.get().location == Location::Library;
            let session = live.clone();
            on_key_with("mod+n", modal_keys(), move |_| {
                if library {
                    let target = launcher
                        .focus
                        .0
                        .get()
                        .map_or(Invoker::Control(session.new_button), Invoker::Mounted);
                    session.create_from(target);
                } else {
                    self.return_to_library();
                    let session = session.clone();
                    after_render(move || session.create());
                }
            });
            if library {
                let search = live.search_field;
                on_key_with("mod+f", modal_keys(), move |_| search.focus());
            } else if self.current.get().settings_section.is_some() {
                self.finder.bind(self);
            } else {
                on_key_with("escape", modal_keys(), move |_| self.return_to_library());
            }
            on_key_with("mod+k", modal_keys(), move |_| launcher.shown.set(true));
            on_key_with("mod+shift+l", modal_keys(), move |_| {
                preferences::toggle_mode(&live.panel, launcher.theme_error)
            });
        });
        effect(move || {
            if let Some(live) = self.session.get()
                && !live.editor.active()
                && let Some(origin) = launcher.detail_origin.replace(None)
                && surface.host.active()
                && self.current.get_untracked().location != Location::Library
            {
                origin.restore(launcher.rail);
            }
        });
        effect(move || {
            let Some(command) = launcher.pending.get() else {
                return;
            };
            let Some(live) = self.session.get() else {
                return;
            };
            if live.editor.deciding_close() {
                return;
            }
            // A refusal, validation error, new typing during save, or failed
            // write leaves the original editor open. Never replay on a later close.
            launcher.pending.set(None);
            if !live.editor.active() && surface.host.active() {
                live.panel
                    .owner
                    .run(|| after_render(move || self.run_library(command)));
            }
        });
    }

    fn run_library(self, command: LibraryCommand) {
        let Some(live) = self.session.get_untracked() else {
            return;
        };
        match command {
            LibraryCommand::Favorites => live.show_favorites(),
            LibraryCommand::View => live.toggle_view(),
        }
        self.return_to_library();
        if command == LibraryCommand::Favorites {
            after_render(move || live.search_field.focus());
        }
    }

    pub(super) fn palette_button(self, session: &Session, colors: Palette) -> View {
        let words = Words::for_tag(session.panel.language.get());
        let shortcut = key_label("mod+k");
        let launcher = self.palette;
        let composing = self.password_composing;
        let button = super::rail::item(
            self.compact,
            colors,
            super::rail::Icon::Commands,
            words.commands,
            launcher.rail,
            move || {
                if !composing.get_untracked() && !self.finder.composing.get_untracked() {
                    launcher
                        .origin
                        .replace(Some(Invoker::Control(launcher.rail)));
                    launcher.shown.set(true);
                }
            },
        )
        .test_id("nav-palette")
        .hint(format!("{} · {shortcut}", words.title))
        .tooltip(super::rail::tooltip(
            format!("{} · {shortcut}", words.title),
            colors,
        ))
        .child(
            text(shortcut)
                .flex_none()
                .text_size(px(12.))
                .text_color(rgb(colors.muted))
                .style_when(self.compact, |s| s.hidden()),
        );
        view()
            .flex_col()
            .flex_none()
            .child(button)
            .child(dynamic(move || {
                launcher.theme_error.get().then(|| {
                    text(words.save_failed)
                        .role(AccessibilityRole::Status)
                        .accessibility_live_region(|| LiveRegion::Polite)
                })
            }))
    }

    pub(super) fn palette_overlay(self) -> AnyElement {
        dynamic(move || {
            if !self.palette.shown.get() {
                return None;
            }
            let session = self.session.get()?;
            if self.palette.origin.get().is_none() {
                self.palette
                    .origin
                    .replace(self.palette.focus.0.get().map(Invoker::Mounted));
            }
            Some(untracked(|| Picker::mount(self, &session)))
        })
        .into_element()
    }
}

enum Matches {
    Pending,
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

#[derive(Clone, Copy, PartialEq)]
enum LibraryCommand {
    Favorites,
    View,
}

#[derive(Clone, Copy)]
enum Command {
    New,
    Library(LibraryCommand),
    Theme,
}

enum Choice {
    Prompt(String),
    Action(Command),
}

const MAX_HITS: usize = 5;
const COMMANDS: [Command; 4] = [
    Command::New,
    Command::Library(LibraryCommand::Favorites),
    Command::Library(LibraryCommand::View),
    Command::Theme,
];

#[derive(Clone, Copy)]
struct Picker {
    navigation: Navigation,
    matches: Signal<Matches>,
    composing: Signal<bool>,
    active: Signal<Option<usize>>,
    options: [ElementRef; MAX_HITS + COMMANDS.len()],
    list: ElementRef,
    viewport: Stored<Viewport>,
    design: Memo<Design>,
}

impl Picker {
    fn mount(navigation: Navigation, live: &Session) -> Dialog {
        let design = live.panel.design;
        let words = Words::for_tag(live.panel.language.get());
        let picker = Self {
            navigation,
            matches: signal_with(Matches::Pending, SignalEquals::Never),
            composing: signal(false),
            active: signal(None),
            options: std::array::from_fn(|_| element_ref()),
            list: element_ref(),
            viewport: stored(Viewport::default()),
            design,
        };
        let input = element_ref();
        remember_focus(input);
        let query = signal(String::new());
        picker.watch(live, query);
        let host = live.panel.host;
        picker.bind(host);
        after_render(move || input.focus());
        let close = move || {
            if host.active() && !picker.composing.get_untracked() {
                navigation.palette.dismiss(true);
            }
        };
        let field = text_input(words.search, design)
            .test_id("palette-input")
            .element_ref(&input)
            .role(AccessibilityRole::Combobox)
            .accessibility_state(AccessibilityState {
                expanded: Some(true),
                has_popup: true,
                ..Default::default()
            })
            .accessibility_controls(picker.list)
            .accessibility_active_descendant(move || {
                picker.active_slot().map(|slot| picker.options[slot])
            })
            .placeholder(words.search)
            .placeholder_color(move || rgb(design.get().colors.muted))
            .value(query)
            .on_change(move |value: &str| query.set(value.to_owned()))
            .on_composition_change(move |event: &Composition| picker.composing.set(event.composing))
            .on_blur(move || picker.composing.set(false));
        let sheet = crate::design::overlay(design)
            .role(AccessibilityRole::Dialog)
            .label(words.title)
            .test_id("command-palette")
            .flex_col()
            .w_full()
            .max_w(move || px(560. * design.get().scale))
            .h_full()
            .max_h(move || px(480. * design.get().scale))
            .p_4()
            .gap_3()
            .text_color(move || rgb(design.get().colors.ink))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        text(words.title)
                            .flex_1()
                            .role(AccessibilityRole::Header)
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        super::rail::Icon::Close
                            .button(words.close, design)
                            .on_press(close)
                            .test_id("palette-close")
                            .hint(key_label("escape")),
                    ),
            )
            .child(field)
            .child(dynamic(move || {
                let status = picker.matches.with(|matches| match matches {
                    Matches::Pending if !picker.composing.get() => Some(words.loading),
                    Matches::Ready(items) if items.is_empty() => Some(words.empty),
                    Matches::Failed => Some(words.failed),
                    _ => None,
                });
                status.map(|status| {
                    text(status)
                        .test_id("palette-status")
                        .role(AccessibilityRole::Status)
                        .accessibility_live_region(|| LiveRegion::Polite)
                        .text_color(move || {
                            let c = design.get().colors;
                            rgb(c.panel_caption(c.muted))
                        })
                })
            }))
            .child(picker.listbox(words));
        modal()
            .animation(ModalAnimation::None)
            .close_on_escape(false)
            .close_on_backdrop_press(false)
            .on_cancel(close)
            .child(live.panel.blocking(sheet, move || host.active()).p_5())
    }

    fn watch(self, live: &Session, query: Signal<String>) {
        let state = live.panel.state.clone();
        let authorization = live.editor.authorization;
        let opened = authorization.get_untracked();
        // Every committed edit owns its debounce, read token and delivery.
        // NSH disposes them before rerunning this effect or closing the modal;
        // an already-admitted worker keeps only its own database lease.
        effect(move || {
            if authorization.get() != opened {
                return self.navigation.palette.dismiss(false);
            }
            self.active.set(None);
            self.matches.set(Matches::Pending);
            self.reveal(0);
            if self.composing.get() {
                return;
            }
            let keyword = query.get();
            let mut scope = LibraryView::default();
            let Ok((request, _)) = scope.request(&state) else {
                return self.publish(Matches::Failed);
            };
            if Some(request.authorization()) != opened {
                return self.navigation.palette.dismiss(false);
            }
            cleanup(move || drop(scope));
            let state = state.clone();
            spawn(async move {
                if !keyword.is_empty() {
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
                        self.navigation.palette.dismiss(false);
                    }
                });
            });
        });
    }

    fn publish(self, matches: Matches) {
        // Keep a deliberately selected command when suggestions are prepended.
        // Until then, plain Enter must not mistake a pending query for New.
        let index = self
            .active
            .get_untracked()
            .map_or(0, |command| command + matches.prompts().len());
        self.active.set(Some(index));
        self.matches.set(matches);
        self.reveal(index);
    }

    fn bind(self, host: crate::window::Host) {
        effect(move || {
            if !host.active() || self.composing.get() {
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
            on_key_with("escape", modal_keys(), move |_| {
                self.navigation.palette.dismiss(true)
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
            let offset = viewport.reveal(index, untracked(|| self.height()));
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
        if !nav.palette.shown.get_untracked() || self.composing.get_untracked() {
            return;
        }
        let Some(live) = nav.session.get_untracked() else {
            return;
        };
        if !live.panel.host.active() {
            return;
        }
        let origin = nav
            .palette
            .origin
            .get()
            .unwrap_or(Invoker::Control(nav.palette.rail));
        let access = live.editor.authorization.get_untracked();
        if access.is_none() || live.panel.state.authorization_snapshot().ok() != access {
            return nav.palette.dismiss(false);
        }
        let choice = if slot >= MAX_HITS {
            Choice::Action(COMMANDS[slot - MAX_HITS])
        } else {
            let Some(id) = self
                .matches
                .with_untracked(|m| m.prompts().get(slot).map(|prompt| prompt.id.clone()))
            else {
                return;
            };
            Choice::Prompt(id)
        };
        batch(|| {
            if matches!(choice, Choice::Prompt(_))
                && nav.current.get_untracked().location != Location::Library
                && !live.editor.active()
            {
                nav.palette.detail_origin.replace(Some(origin));
            }
            nav.palette
                .dismiss(matches!(choice, Choice::Action(Command::Theme)));
            match choice {
                Choice::Prompt(id) => live.open_suggestion(id, origin),
                Choice::Action(Command::New) if live.editor.active() => live.editor.create(None),
                Choice::Action(Command::New) => {
                    nav.return_to_library();
                    after_render(move || live.create_from(origin));
                }
                Choice::Action(Command::Library(command)) if live.editor.active() => {
                    nav.palette.pending.set(Some(command));
                    live.editor.request_close();
                }
                Choice::Action(Command::Library(command)) => nav.run_library(command),
                Choice::Action(Command::Theme) => {
                    preferences::toggle_mode(&live.panel, nav.palette.theme_error)
                }
            }
        });
    }

    fn listbox(self, words: &'static Words) -> impl IntoElement {
        let mut rows = view().flex_col().child(dynamic(move || {
            self.matches.with(|matches| {
                let mut hits = view().flex_col();
                for (slot, prompt) in matches.prompts().iter().enumerate() {
                    hits = hits.child(self.row(
                        slot,
                        &format!("palette-prompt-{}", prompt.id),
                        &prompt.title,
                        None,
                    ));
                }
                hits
            })
        }));
        for (offset, command) in COMMANDS.iter().enumerate() {
            let (id, title, key) = match command {
                Command::New => ("palette-new", words.new, Some("mod+n")),
                Command::Library(LibraryCommand::Favorites) => {
                    ("palette-favorites", words.favorites, None)
                }
                Command::Library(LibraryCommand::View) => ("palette-view", words.view, None),
                Command::Theme => ("palette-theme", words.theme, Some("mod+shift+l")),
            };
            rows = rows.child(self.row(MAX_HITS + offset, id, title, key));
        }
        scroll()
            .element_ref(&self.list)
            .test_id("palette-list")
            .role(AccessibilityRole::Listbox)
            .label(words.title)
            .flex_1()
            .min_h(px(0.))
            .on_layout(move |bounds: &Bounds<Points>| {
                self.viewport.replace(Viewport {
                    height: bounds.size.height.0,
                    ..self.viewport.get()
                });
                self.reveal(self.active.get_untracked().unwrap_or(0));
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
            .test_id(id)
            .element_ref(&self.options[slot])
            .accessible(true)
            .role(AccessibilityRole::Option)
            .label(label.clone())
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                ..Default::default()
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
                rgb(c.panel_caption(c.muted))
            }));
        }
        row
    }
}
