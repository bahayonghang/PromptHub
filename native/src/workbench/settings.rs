use nsh_core::{
    LiveRegion,
    desktop::WindowMode,
    element::{Composition, after_render, on_key_with},
    prelude::*,
};
use prompthub_core::state::AuthorizationSnapshot;
use prompthub_native::routes::{DESTINATIONS, Location, modal_keys};

use super::{Navigation, Session, Surface};
use crate::{
    controls::{FocusMemory, choice_feedback, focus_ref, quiet, remember_focus, text_input},
    design::{Appearance, Design},
    preferences::index::{self, CopyText, Hit, Item},
    transfer::Provider,
    window::window_mode,
};

#[derive(Clone, Copy, PartialEq)]
struct Scope {
    tag: &'static str,
    family: &'static str,
    mode: &'static str,
    window_mode: WindowMode,
    access: Option<AuthorizationSnapshot>,
    backdrop_supported: bool,
}

impl Scope {
    fn read(live: &Session, window_mode: WindowMode) -> Self {
        let panel = &live.panel;
        let theme = panel.settings.with(|s| Appearance::from_settings(s));
        Self {
            tag: panel.language.get(),
            family: theme.family,
            mode: theme.mode,
            window_mode,
            access: live.editor.authorization.get(),
            backdrop_supported: panel.host.backdrop_supported.get(),
        }
    }
}

#[derive(Clone, Copy)]
struct Jump {
    hit: Hit,
    scope: Scope,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Control {
    item: Item,
    option: Option<Choice>,
}

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Name(&'static str),
    Index(usize),
    Provider(Provider),
}

#[derive(Clone, Copy)]
pub(super) struct Finder {
    field: ElementRef,
    pub(super) control: Stored<Option<Control>>,
    pub(super) returning: Stored<Option<Control>>,
    list: ElementRef,
    window_mode: Memo<WindowMode>,
    pub(super) composing: Signal<bool>,
    pub(super) data_composing: Signal<Option<Item>>,
    pub(super) focused: Signal<bool>,
    category: Signal<Option<usize>>,
    categories: Stored<Vec<(Location, ElementRef)>>,
    query: Signal<String>,
    selected: Signal<usize>,
    hits: Signal<Vec<(Jump, ElementRef)>>,
    generation: Stored<u64>,
    pending: Signal<Option<Jump>>,
    explanation: Signal<Option<Jump>>,
}

impl Finder {
    pub(super) fn new() -> Self {
        let field = element_ref();
        remember_focus(field);
        let focused = signal(false);
        field.on_focus_in(move || focused.set(true));
        field.on_focus_out(move || focused.set(false));
        let category = signal(None);
        let categories = stored(
            DESTINATIONS
                .iter()
                .filter(|d| d.settings_section.is_some())
                .enumerate()
                .map(|(index, route)| {
                    let target = focus_ref();
                    target.on_focus_in(move || category.set(Some(index)));
                    target.on_focus_out(move || {
                        if category.get_untracked() == Some(index) {
                            category.set(None);
                        }
                    });
                    (route.location, target)
                })
                .collect(),
        );
        Self {
            field,
            control: stored(None),
            returning: stored(None),
            focused,
            category,
            categories,
            list: element_ref(),
            window_mode: window_mode(),
            composing: signal(false),
            data_composing: signal(None),
            query: signal(String::new()),
            selected: signal(0),
            hits: signal_with(Vec::new(), SignalEquals::Never),
            generation: stored(0),
            pending: signal_with(None, SignalEquals::Never),
            explanation: signal_with(None, SignalEquals::Never),
        }
    }

    pub(super) fn category(self, location: Location) -> ElementRef {
        self.categories.with(|items| {
            items
                .iter()
                .find(|(route, _)| *route == location)
                .expect("mounted settings category")
                .1
        })
    }

    pub(super) fn source(self) -> ElementRef {
        if self.focused.get_untracked() {
            return self.field;
        }
        self.category.get_untracked().map_or_else(
            || self.category(Location::Commands),
            |index| self.categories.with(|items| items[index].1),
        )
    }

    pub(super) fn reset(self) {
        self.control.replace(None);
        self.returning.replace(None);
        self.query.set(String::new());
        self.composing.set(false);
        self.focused.set(false);
        self.category.set(None);
        self.pending.set(None);
        self.explanation.set(None);
    }

    fn clear(self) {
        if self.composing.get_untracked() {
            return;
        }
        self.reset();
        self.field.focus();
    }

    pub(super) fn watch(self, nav: Navigation) {
        provide_context(nav);
        // An unrelated write (notably Auto-save) must not change which
        // result Enter will choose. Only rebuild for the actual search scope.
        let current = computed(move || {
            nav.session
                .get()
                .map(|live| Scope::read(&live, self.window_mode.get()))
        });
        effect(move || {
            self.selected.set(0);
            let hits = self.query.with(|query| {
                if query.trim().is_empty() || self.composing.get() {
                    return Vec::new();
                }
                let Some(scope) = current.get() else {
                    return Vec::new();
                };
                index::matches(
                    query,
                    scope.tag,
                    scope.family,
                    scope.window_mode,
                    scope.access.is_some_and(|a| a.is_unlocked()),
                    scope.backdrop_supported,
                )
                .into_iter()
                .map(|hit| (Jump { hit, scope }, element_ref()))
                .collect()
            });
            // NSH reconciles by position. Retire the native node IDs too:
            // an old accessibility press must not run a new row's listener.
            self.generation.replace(self.generation.get() + 1);
            self.hits.set(hits);
        });
        // A report may mount the requested control after the user has
        // already moved to another button. Losing the old focus is normal.
        let memory = use_context::<FocusMemory>().expect("workbench focus memory");
        memory.on_focus(move || {
            self.returning.replace(None);
            if nav.current.get_untracked().location == Location::Dashboard {
                nav.tabs.cancel();
            }
            if self.pending.with_untracked(Option::is_some) {
                self.pending.set(None);
            }
        });
        effect(move || {
            if let Some(jump) = self.explanation.get().or_else(|| self.pending.get())
                && (!nav.current_match(jump) || self.focused.get() || self.category.get().is_some())
            {
                self.explanation.set(None);
                self.pending.set(None);
            }
        });
    }

    pub(super) fn bind(self, nav: Navigation) {
        on_key_with("mod+f", modal_keys(), move |_| {
            nav.commands.focused.set(false);
            self.focused.set(true);
            self.field.focus();
        });
        if !self.focused.get()
            && let Some(index) = self.category.get()
        {
            self.categories.with(|items| {
                let last = items.len() - 1;
                for (key, next) in [
                    ("up", index.saturating_sub(1)),
                    ("down", (index + 1).min(last)),
                    ("home", 0),
                    ("end", last),
                ] {
                    let target = items[next].1;
                    on_key_with(key, modal_keys(), move |_| target.focus());
                }
            });
        }
        if self.query.with(String::is_empty) {
            on_key_with("escape", modal_keys(), move |_| {
                if nav.current.get_untracked().location == Location::Commands {
                    nav.escape_commands();
                } else {
                    nav.return_to_library();
                }
            });
            return;
        }
        on_key_with("escape", modal_keys(), move |_| self.clear());
        if !self.focused.get() {
            return;
        }
        for (key, forward) in [("down", true), ("up", false)] {
            on_key_with(key, modal_keys(), move |_| {
                let count = self.hits.with_untracked(Vec::len);
                if count == 0 {
                    return;
                }
                self.selected.update(|index| {
                    *index = if forward {
                        (*index + 1).min(count - 1)
                    } else {
                        index.saturating_sub(1)
                    }
                });
            });
        }
        on_key_with("enter", modal_keys(), move |_| {
            let hit = self
                .hits
                .with_untracked(|hits| hits.get(self.selected.get_untracked()).copied());
            if let Some((jump, _)) = hit {
                nav.choose(jump);
            }
        });
    }

    pub(super) fn view(self, nav: Navigation, surface: Surface) -> View {
        let design = surface.design;
        let words = CopyText::for_tag(surface.language.get());
        let field = text_input(words.find, design)
            .test_id("settings-search")
            .element_ref(&self.field)
            .role(AccessibilityRole::Combobox)
            .accessibility_state(move || AccessibilityState {
                has_popup: true,
                expanded: Some(self.hits.with(|v| !v.is_empty())),
                ..Default::default()
            })
            .accessibility_controls(self.list)
            .accessibility_active_descendant(move || {
                self.hits
                    .with(|hits| hits.get(self.selected.get()).map(|(_, target)| *target))
            })
            .placeholder(words.find)
            .placeholder_color(move || rgb(design.get().colors.muted))
            .value(self.query)
            .on_change(move |value: &str| {
                nav.commands.focused.set(false);
                self.focused.set(true);
                self.query.set(value.to_owned());
            })
            .on_composition_change(move |event: &Composition| self.composing.set(event.composing))
            .on_blur(move || self.composing.set(false))
            .flex_1();
        view()
            .flex_col()
            .flex_none()
            .max_w(move || px(760. * design.get().scale.max(1.)))
            .px_5()
            .pb_2()
            .gap_2()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(field)
                    .child(dynamic(move || {
                        (!self.query.with(String::is_empty) && !self.composing.get()).then(|| {
                            quiet(words.clear, words.clear, design, move || self.clear())
                                .test_id("settings-clear")
                        })
                    })),
            )
            .child(dynamic(move || {
                if self.query.with(|s| s.trim().is_empty()) || self.composing.get() {
                    return None;
                }
                Some(self.hits.with(|hits| {
                    if hits.is_empty() {
                        return text(words.empty)
                            .test_id("settings-empty")
                            .role(AccessibilityRole::Status)
                            .accessibility_live_region(|| LiveRegion::Polite)
                            .into_element();
                    }
                    let mut list = scroll()
                        .key(self.generation.get().to_string())
                        .element_ref(&self.list)
                        .test_id("settings-results")
                        .role(AccessibilityRole::Listbox)
                        .label(words.find)
                        .max_h(px(192.));
                    for (index, &(jump, target)) in hits.iter().enumerate() {
                        let hit = jump.hit;
                        let name = format!("{} · {}", (hit.route.title)(surface.copy()), hit.title);
                        let detail = hit.prerequisite.unwrap_or(hit.detail);
                        let selected = computed(move || self.selected.get() == index);
                        let y = stored(px(0.));
                        effect(move || {
                            if selected.get() {
                                after_render(move || self.list.scroll_to_offset(y.get(), false));
                            }
                        });
                        let row = view()
                            .test_id(
                                &format!("settings-result-{:?}", hit.item).to_ascii_lowercase(),
                            )
                            .element_ref(&target)
                            .accessible(true)
                            .role(AccessibilityRole::Option)
                            .label(format!("{name}. {detail}"))
                            .accessibility_state(move || AccessibilityState {
                                selected: selected.get(),
                                ..Default::default()
                            })
                            .on_layout(move |b: &Bounds<Points>| {
                                y.replace(b.origin.y);
                            })
                            .on_press(move || nav.choose(jump))
                            .flex_col()
                            .flex_none()
                            .min_h(px(56.))
                            .gap_1()
                            .px_3()
                            .py_2()
                            .rounded(px(6.))
                            .style_when(selected, |s| {
                                s.bg(move || rgb(design.get().colors.rail))
                                    .outline(px(2.))
                                    .outline_offset(px(-2.))
                                    .outline_color(move || rgb(design.get().colors.focus()))
                            })
                            .child(text(name).font_weight(FontWeight::SEMIBOLD))
                            .child(text(detail).text_color(move || rgb(design.get().colors.muted)));
                        list = list.child(choice_feedback(row, design));
                    }
                    list.into_element()
                }))
            }))
            .child(dynamic(move || {
                let jump = self.explanation.get()?;
                let note = jump.hit.prerequisite?;
                let target = focus_ref();
                after_render(move || {
                    if untracked(|| nav.current_match(jump)) {
                        target.focus();
                    }
                });
                Some(
                    view()
                        .test_id("settings-prerequisite")
                        .element_ref(&target)
                        .accessible(true)
                        .focusable(true)
                        .role(AccessibilityRole::Status)
                        .label(format!("{}: {note}", jump.hit.title))
                        .accessibility_live_region(|| LiveRegion::Polite)
                        .flex_col()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .rounded(px(6.))
                        .bg(move || rgb(design.get().colors.rail))
                        .focus(|s| {
                            s.outline(px(2.))
                                .outline_color(move || rgb(design.get().colors.focus()))
                        })
                        .child(text(jump.hit.title).font_weight(FontWeight::SEMIBOLD))
                        .child(text(note)),
                )
            }))
    }
}

impl Navigation {
    fn current_match(self, jump: Jump) -> bool {
        self.session.get().is_some_and(|live| {
            // Only these commands change meaning when the window changes mode.
            let mode = match jump.hit.item {
                Item::WindowMax | Item::Fullscreen => self.finder.window_mode.get(),
                _ => jump.scope.window_mode,
            };
            live.panel.host.active()
                && !live.modal_active()
                && jump.scope == Scope::read(&live, mode)
                && jump.scope.access.is_some()
                && live.panel.state.authorization_snapshot().ok() == jump.scope.access
        })
    }

    fn choose(self, jump: Jump) {
        let finder = self.finder;
        if finder.composing.get_untracked()
            || !untracked(|| self.current_match(jump))
            || !finder.hits.with_untracked(|hits| {
                hits.iter()
                    .any(|(entry, _)| entry.hit.item == jump.hit.item)
            })
        {
            return;
        }
        batch(|| {
            self.navigate(jump.hit.route, false);
            finder.reset();
            if jump.hit.prerequisite.is_some() {
                finder.explanation.set(Some(jump));
            } else {
                finder.pending.set(Some(jump));
            }
        });
    }
}

impl Item {
    pub(crate) fn data_input(
        self,
        label: &'static str,
        colors: Memo<Design>,
        target: ElementRef,
    ) -> Input {
        remember_focus(target);
        let composing = use_context::<Navigation>()
            .expect("workbench settings")
            .finder
            .data_composing;
        // Directory reports and provider changes dispose fields independently.
        let clear = move || {
            if composing.get_untracked() == Some(self) {
                composing.set(None);
            }
        };
        cleanup(clear);
        text_input(label, colors)
            .element_ref(&target)
            .on_composition_change(move |event: &Composition| {
                if event.composing {
                    composing.set(Some(self));
                } else {
                    clear();
                }
            })
            .on_blur(clear)
    }

    pub(crate) fn locating() -> bool {
        use_context::<Navigation>().is_some_and(|n| {
            n.finder.pending.with_untracked(Option::is_some)
                || n.finder.explanation.with_untracked(Option::is_some)
                || n.finder.focused.get_untracked()
        })
    }

    // Move a return to a not-yet-mounted control into the same one-shot,
    // authorization-checked queue as a search. Focusing the rail first would
    // cancel the return before the report could publish.
    pub(crate) fn await_report(items: &[Item], title: &'static str) {
        let Some(nav) = use_context::<Navigation>() else {
            return;
        };
        let finder = nav.finder;
        let Some(control) = finder.returning.get().filter(|c| items.contains(&c.item)) else {
            return;
        };
        let Some(live) = nav.session.get_untracked() else {
            return;
        };
        finder.returning.replace(None);
        finder.pending.set(Some(Jump {
            scope: untracked(|| Scope::read(&live, finder.window_mode.get())),
            hit: Hit {
                item: control.item,
                route: nav.current.get_untracked(),
                title,
                detail: title,
                option: match control.option {
                    Some(Choice::Index(i)) => Some(i),
                    _ => None,
                },
                prerequisite: None,
            },
        }));
    }

    pub(crate) fn remember(self, target: ElementRef, option: Option<&'static str>) {
        self.remember_choice(target, option.map(Choice::Name));
    }

    pub(crate) fn remember_index(self, target: ElementRef, index: usize) {
        self.remember_choice(target, Some(Choice::Index(index)));
    }

    pub(crate) fn remember_transfer(self, target: ElementRef, provider: Option<Provider>) {
        self.remember_choice(target, provider.map(Choice::Provider));
    }

    pub(crate) fn returning_provider() -> Option<Provider> {
        match use_context::<Navigation>()?.finder.returning.get()?.option {
            Some(Choice::Provider(provider)) => Some(provider),
            _ => None,
        }
    }

    // Reopen by control identity, never a dead element or the old input value.
    fn remember_choice(self, target: ElementRef, option: Option<Choice>) {
        let Some(nav) = use_context::<Navigation>() else {
            return;
        };
        let finder = nav.finder;
        let control = Control { item: self, option };
        target.on_focus_in(move || {
            finder.control.replace(Some(control));
        });
        target.on_focus_out(move || {
            if finder.control.get() == Some(control) {
                finder.control.replace(None);
            }
        });
        if finder.returning.get() == Some(control) {
            after_render(move || {
                if finder.returning.get() == Some(control) && target.node().is_some() {
                    finder.returning.replace(None);
                    target.focus();
                }
            });
        }
    }

    pub(crate) fn bind(self, target: ElementRef) -> ElementRef {
        self.remember(target, None);
        self.resolve(move |_| Ok(target));
        target
    }

    pub(crate) fn target(self) -> ElementRef {
        self.bind(focus_ref())
    }

    /// A label match reveals that option. A group match reveals the selected
    /// option, whose stable ref also restores focus after an explicit change.
    pub(crate) fn choice_targets<T: PartialEq, const N: usize>(
        self,
        options: &[(T, &'static str); N],
        current: T,
        selected: ElementRef,
    ) -> [ElementRef; N] {
        let targets = options.each_ref().map(|(value, label)| {
            let target = if *value == current {
                selected
            } else {
                focus_ref()
            };
            self.remember(target, Some(*label));
            (*label, target)
        });
        self.resolve(move |hit| {
            Ok(targets
                .iter()
                .find(|(label, _)| *label == hit.detail)
                .map_or(selected, |(_, target)| *target))
        });
        targets.map(|(_, target)| target)
    }

    pub(crate) fn unavailable(self, reason: &'static str) {
        self.resolve(move |_| Err(reason));
    }

    pub(crate) fn resolve(
        self,
        destination: impl Fn(Hit) -> Result<ElementRef, &'static str> + 'static,
    ) {
        let Some(nav) = use_context::<Navigation>() else {
            return;
        };
        let finder = nav.finder;
        effect(move || {
            let Some(mut jump) = finder.pending.get().filter(|j| j.hit.item == self) else {
                return;
            };
            let target = destination(jump.hit);
            after_render(move || {
                if !finder
                    .pending
                    .with_untracked(|p| p.is_some_and(|p| p.hit.item == self))
                {
                    return;
                }
                if !untracked(|| nav.current_match(jump)) {
                    finder.pending.set(None);
                    return;
                }
                match target {
                    Ok(target) if target.node().is_some() => {
                        finder.pending.set(None);
                        // GPUI Focus (not FocusInPlace) reveals the target in its scroll ancestors.
                        target.focus();
                    }
                    Ok(_) => (),
                    Err(note) => {
                        finder.pending.set(None);
                        jump.hit.prerequisite = Some(note);
                        finder.explanation.set(Some(jump));
                    }
                }
            });
        });
    }
}
