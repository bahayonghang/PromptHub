use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::LazyLock,
};

use nsh_core::{
    Checked,
    element::{Composition, after_render, desktop, on_key_with},
    keymap::{Key, Keystroke, Modifiers},
    prelude::*,
};
use prompthub_core::{
    models::{PromptCounts, SearchQuery},
    services::classification::classification_key,
};
use prompthub_native::routes::modal_keys;

use crate::{
    controls::{choice_feedback, focus_ref, remember_focus, text_input},
    design::Palette,
    prompt_list::Layout,
    return_point::Invoker,
    workbench::rail::{self, Icon},
};

use super::{Change, Load, Session, Words, search::ClassificationKind};

const POPOVER_MARGIN: f32 = 8.;
const POPOVER_GAP: f32 = 4.;
const POPOVER_MIN_WIDTH: f32 = 240.;
const POPOVER_MAX_WIDTH: f32 = 300.;
const POPOVER_LIST_MAX_HEIGHT: f32 = 260.;
const POPOVER_ESTIMATED_HEIGHT: f32 = 260.;

#[derive(Clone, Debug, PartialEq, Eq)]
enum PopoverOption {
    Unassigned { count: Option<u64> },
    Value { name: String, count: u64 },
}

struct OpenPopover {
    serial: u64,
    kind: ClassificationKind,
    invoker: ElementRef,
    anchor: Bounds<Points>,
    measured_size: Signal<Size<Points>>,
    layout: Layout,
    pane_width: f32,
    search_ref: ElementRef,
    search_text: Signal<String>,
    committed_query: Signal<String>,
    composing: Signal<bool>,
    option_refs: RefCell<Vec<ElementRef>>,
}

pub(crate) struct FilterBarState {
    entry: Signal<Option<Rc<OpenPopover>>>,
    viewport: Signal<Size<Points>>,
    serial: Cell<u64>,
    open_ticket: Cell<u64>,
    agent_trigger: ElementRef,
    model_trigger: ElementRef,
}

impl FilterBarState {
    pub(crate) fn new() -> Self {
        let initial_viewport = desktop::current_window()
            .state()
            .map_or_else(window, |state| state.content_bounds.size);
        Self {
            entry: signal_with(None, SignalEquals::Never),
            viewport: signal(initial_viewport),
            serial: Cell::new(0),
            open_ticket: Cell::new(0),
            agent_trigger: focus_ref(),
            model_trigger: focus_ref(),
        }
    }

    pub(crate) fn open(&self) -> bool {
        self.entry.with(Option::is_some)
    }

    pub(super) fn open_kind(&self) -> Option<ClassificationKind> {
        self.entry
            .with(|entry| entry.as_ref().map(|popover| popover.kind))
    }

    pub(crate) fn composing(&self) -> bool {
        self.entry.with(|entry| {
            entry
                .as_ref()
                .is_some_and(|popover| popover.composing.get())
        })
    }

    fn begin_open(&self) -> u64 {
        let next = self.open_ticket.get().wrapping_add(1);
        self.open_ticket.set(next);
        next
    }

    fn is_pending_open(&self, ticket: u64) -> bool {
        self.open_ticket.get() == ticket
    }

    fn cancel_pending_open(&self) {
        self.begin_open();
    }

    fn trigger_ref(&self, kind: ClassificationKind) -> ElementRef {
        match kind {
            ClassificationKind::Agent => self.agent_trigger,
            ClassificationKind::Model => self.model_trigger,
        }
    }

    pub(crate) fn dismiss_without_focus(&self) -> Option<ElementRef> {
        self.cancel_pending_open();
        let current = self.entry.get_untracked();
        if current.is_some() {
            self.entry.set(None);
        }
        current.map(|popover| popover.invoker)
    }

    pub(crate) fn set_viewport(&self, next: Size<Points>) -> Option<ElementRef> {
        if next.width.0 <= 0. || next.height.0 <= 0. {
            return None;
        }
        let prev = self.viewport.get_untracked();
        let changed = prev.width.0 > 0.
            && prev.height.0 > 0.
            && ((prev.width.0 - next.width.0).abs() > 1.
                || (prev.height.0 - next.height.0).abs() > 1.);
        if prev.width.0 != next.width.0 || prev.height.0 != next.height.0 {
            self.viewport.set(next);
        }
        if changed {
            self.dismiss_without_focus()
        } else {
            None
        }
    }

    fn present(
        &self,
        kind: ClassificationKind,
        anchor: Bounds<Points>,
        layout: Layout,
        pane_width: f32,
        scale: f32,
    ) {
        let serial = self.serial.get().wrapping_add(1);
        self.serial.set(serial);
        let invoker = self.trigger_ref(kind);
        let search_ref = element_ref();
        let factor = scale.max(1.);
        let estimate = size(
            px(POPOVER_MIN_WIDTH * factor),
            px(POPOVER_ESTIMATED_HEIGHT * factor),
        );
        self.entry.set(Some(Rc::new(OpenPopover {
            serial,
            kind,
            invoker,
            anchor,
            measured_size: signal(estimate),
            layout,
            pane_width,
            search_ref,
            search_text: signal(String::new()),
            committed_query: signal(String::new()),
            composing: signal(false),
            option_refs: RefCell::new(Vec::new()),
        })));
        after_render(move || search_ref.focus());
    }
}

fn clamp_popover_position(
    trigger: Bounds<Points>,
    panel: Size<Points>,
    viewport: Size<Points>,
    margin: f32,
) -> Point<Points> {
    let max_x = (viewport.width.0 - panel.width.0 - margin).max(margin);
    let max_y = (viewport.height.0 - panel.height.0 - margin).max(margin);
    let x = if viewport.width.0 <= 0. {
        trigger.left().0.max(margin)
    } else {
        trigger.left().0.clamp(margin, max_x)
    };
    let below = trigger.bottom().0 + POPOVER_GAP;
    let above = trigger.top().0 - POPOVER_GAP - panel.height.0;
    let preferred_y = if viewport.height.0 > 0.
        && below + panel.height.0 > viewport.height.0 - margin
        && above >= margin
    {
        above
    } else {
        below
    };
    let y = if viewport.height.0 <= 0. {
        preferred_y.max(margin)
    } else {
        preferred_y.clamp(margin, max_y)
    };
    point(px(x), px(y))
}

fn trigger_keys() -> KeyCapture {
    static KEYS: LazyLock<KeyCapture> = LazyLock::new(|| {
        KeyCapture::keys([Key::Enter, Key::Char(' ')].map(|key| Keystroke {
            key,
            modifiers: Modifiers::default(),
        }))
    });
    KEYS.clone()
}

fn popover_search_keys() -> KeyCapture {
    static KEYS: LazyLock<KeyCapture> = LazyLock::new(|| {
        let shift_tab = Keystroke {
            key: Key::Tab,
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            },
        };
        KeyCapture::keys(
            [Key::Down, Key::Up, Key::Tab, Key::Escape]
                .map(|key| Keystroke {
                    key,
                    modifiers: Modifiers::default(),
                })
                .into_iter()
                .chain([shift_tab]),
        )
    });
    KEYS.clone()
}

fn popover_option_keys() -> KeyCapture {
    static KEYS: LazyLock<KeyCapture> = LazyLock::new(|| {
        let shift_tab = Keystroke {
            key: Key::Tab,
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            },
        };
        KeyCapture::keys(
            [
                Key::Up,
                Key::Down,
                Key::Home,
                Key::End,
                Key::Tab,
                Key::Enter,
                Key::Char(' '),
                Key::Escape,
            ]
            .map(|key| Keystroke {
                key,
                modifiers: Modifiers::default(),
            })
            .into_iter()
            .chain([shift_tab]),
        )
    });
    KEYS.clone()
}

fn sorted_used_values(counts: &PromptCounts, kind: ClassificationKind) -> Vec<(String, u64)> {
    let map = match kind {
        ClassificationKind::Agent => &counts.agents,
        ClassificationKind::Model => &counts.models,
    };
    let mut values: Vec<(String, u64)> = map
        .iter()
        .filter(|(name, count)| **count > 0 && !name.trim().is_empty())
        .map(|(name, count)| (name.clone(), *count))
        .collect();
    values.sort_unstable_by(|(name_a, count_a), (name_b, count_b)| {
        count_b
            .cmp(count_a)
            .then_with(|| name_a.to_lowercase().cmp(&name_b.to_lowercase()))
            .then_with(|| name_a.cmp(name_b))
    });
    values
}

fn build_popover_options(
    counts: &Load<PromptCounts>,
    kind: ClassificationKind,
    query: &str,
    unassigned_label: &str,
) -> Vec<PopoverOption> {
    let needle = query.trim().to_lowercase();
    let mut options = Vec::new();
    let unassigned_matches = needle.is_empty() || unassigned_label.to_lowercase().contains(&needle);
    if unassigned_matches {
        let count = match counts {
            Load::Ready(c) => Some(match kind {
                ClassificationKind::Agent => c.unassigned_agents,
                ClassificationKind::Model => c.unassigned_models,
            }),
            Load::Loading | Load::Failed => None,
        };
        options.push(PopoverOption::Unassigned { count });
    }
    if let Load::Ready(c) = counts {
        for (name, count) in sorted_used_values(c, kind) {
            if needle.is_empty() || name.to_lowercase().contains(&needle) {
                options.push(PopoverOption::Value { name, count });
            }
        }
    }
    options
}

fn option_selected(query: &SearchQuery, kind: ClassificationKind, option: &PopoverOption) -> bool {
    match option {
        PopoverOption::Unassigned { .. } => match kind {
            ClassificationKind::Agent => query.unassigned_agents == Some(true),
            ClassificationKind::Model => query.unassigned_models == Some(true),
        },
        PopoverOption::Value { name, .. } => {
            let key = classification_key(name);
            let list = match kind {
                ClassificationKind::Agent => query.agents.as_deref(),
                ClassificationKind::Model => query.models.as_deref(),
            };
            list.is_some_and(|items| items.iter().any(|item| classification_key(item) == key))
        }
    }
}

fn trigger_summary(
    query: &SearchQuery,
    kind: ClassificationKind,
    words: &Words,
) -> (bool, Option<usize>, String) {
    let dim = match kind {
        ClassificationKind::Agent => words.agent,
        ClassificationKind::Model => words.model,
    };
    let (unassigned, values) = match kind {
        ClassificationKind::Agent => (
            query.unassigned_agents == Some(true),
            query.agents.as_deref().unwrap_or_default(),
        ),
        ClassificationKind::Model => (
            query.unassigned_models == Some(true),
            query.models.as_deref().unwrap_or_default(),
        ),
    };
    if unassigned {
        return (true, Some(1), format!("{dim}: {}", words.unassigned));
    }
    if !values.is_empty() {
        return (
            true,
            Some(values.len()),
            format!("{dim}: {}", values.join(", ")),
        );
    }
    (false, None, dim.to_owned())
}

fn option_count_text(load_marker: Option<bool>, count: Option<u64>) -> SharedString {
    match (load_marker, count) {
        (_, Some(n)) => n.to_string().into(),
        (Some(true), None) => "…".into(),
        _ => "?".into(),
    }
}

impl Session {
    pub(crate) fn dismiss_filter_popover(&self, restore_focus: bool) {
        let Some(invoker) = self.filter_bar.dismiss_without_focus() else {
            return;
        };
        if restore_focus && self.visible.get() && !self.panel.host.covers_content() {
            Invoker::Control(invoker).restore(self.search_field);
        }
    }

    pub(crate) fn restore_filter_trigger(&self, target: ElementRef) {
        if self.visible.get() && !self.panel.host.covers_content() {
            Invoker::Control(target).restore(self.search_field);
        }
    }

    fn can_open_filter_popover(&self) -> Option<prompthub_core::state::AuthorizationSnapshot> {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || self.blocking_modal_active()
            || self.in_trash()
        {
            return None;
        }
        self.panel.state.authorization_snapshot().ok()
    }

    fn toggle_filter_popover(self: &Rc<Self>, kind: ClassificationKind) {
        let Some(auth) = self.can_open_filter_popover() else {
            return;
        };
        if self.filter_bar.open_kind() == Some(kind) {
            self.dismiss_filter_popover(true);
            return;
        }
        self.context_menu.dismiss_without_focus();
        let ticket = self.filter_bar.begin_open();
        let trigger = self.filter_bar.trigger_ref(kind);
        let live = self.clone();
        self.panel.owner.run(|| {
            spawn(async move {
                let measured = trigger.measure().await;
                if !live.filter_bar.is_pending_open(ticket) {
                    return;
                }
                let Some(current_auth) = live.can_open_filter_popover() else {
                    return;
                };
                if current_auth != auth {
                    live.revoke_page();
                    return;
                }
                let anchor = measured.map_or_else(
                    || {
                        Bounds::new(
                            point(px(POPOVER_MARGIN), px(POPOVER_MARGIN)),
                            size(px(80.), px(36.)),
                        )
                    },
                    |m| Bounds::new(m.page, m.frame.size),
                );
                live.filter_bar.present(
                    kind,
                    anchor,
                    live.layout.get_untracked(),
                    live.pane_width.get_untracked(),
                    live.panel.design.get_untracked().scale,
                );
            });
        });
    }

    pub(super) fn filter_bar_triggers(
        self: &Rc<Self>,
        words: &'static Words,
        colors: Palette,
    ) -> AnyElement {
        let live = self.clone();
        dynamic(move || {
            (!live.in_trash_reactive()).then(|| {
                view()
                    .test_id("library-filter-bar")
                    .role(AccessibilityRole::Group)
                    .label(words.classification_filters)
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .h_full()
                    .gap_1()
                    .child(live.classification_trigger(ClassificationKind::Agent, words, colors))
                    .child(live.classification_trigger(ClassificationKind::Model, words, colors))
            })
        })
        .into_element()
    }

    fn classification_trigger(
        self: &Rc<Self>,
        kind: ClassificationKind,
        words: &'static Words,
        colors: Palette,
    ) -> View {
        let (test_id, dim_label) = match kind {
            ClassificationKind::Agent => ("filter-agent-trigger", words.agent),
            ClassificationKind::Model => ("filter-model-trigger", words.model),
        };
        let target = self.filter_bar.trigger_ref(kind);
        let state_live = self.clone();
        let summary = computed(move || {
            state_live.scope_changed.get();
            let search = state_live.search.borrow();
            trigger_summary(search.view.query(), kind, words)
        });
        let selected = computed(move || summary.with(|(active, _, _)| *active));
        let count = computed(move || summary.with(|(_, count, _)| *count));
        let label =
            computed(move || SharedString::from(summary.with(|(_, _, label)| label.clone())));
        let open_live = self.clone();
        let expanded = computed(move || open_live.filter_bar.open_kind() == Some(kind));
        let press_live = self.clone();
        let key_live = self.clone();
        let design = self.panel.design;
        let pane_width = self.pane_width;
        let narrow_enlarged = computed(move || {
            design.get().enlarged && pane_width.get() > 0. && pane_width.get() < 700.
        });
        view()
            .test_id(test_id)
            .element_ref(&target)
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(label)
            .tooltip(rail::tooltip(label, colors))
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                expanded: Some(expanded.get()),
                has_popup: true,
                ..Default::default()
            })
            .on_press(move || press_live.toggle_filter_popover(kind))
            .capture_keys(trigger_keys())
            .on_key_down(move |event: &KeyEvent| {
                if event.repeat
                    || event.is_composing
                    || !event.default_prevented
                    || event.modifiers.holds_shortcut()
                    || event.modifiers.shift
                    || event.modifiers.alt
                    || event.modifiers.alt_graph
                {
                    return;
                }
                if matches!(event.key.as_str(), "Enter" | " ") {
                    key_live.toggle_filter_popover(kind);
                }
            })
            .flex_none()
            .flex_row()
            .items_center()
            .justify_center()
            .h_full()
            .px(move || px(if narrow_enlarged.get() { 4. } else { 8. }))
            .py_0()
            .gap_1()
            .rounded(px(6.))
            .map(|item| choice_feedback(item, colors))
            .map(|item| rail::highlight_horizontal(item, selected, colors))
            .focus_visible(move |s| {
                s.outline(px(2.))
                    .outline_offset(px(-2.))
                    .outline_color(rgb(colors.focus()))
            })
            .child(
                text(dim_label)
                    .text_sm()
                    .text_color(rgb(colors.ink))
                    .max_w(move || px(if narrow_enlarged.get() { 56. } else { 160. }))
                    .min_w(px(0.))
                    .truncate(),
            )
            .child(dynamic(move || {
                count.get().map(|n| {
                    text(n.to_string())
                        .text_xs()
                        .tabular_nums()
                        .text_color(rgb(colors.muted))
                        .flex_none()
                })
            }))
            .child(view().flex_none().child(Icon::Chevron.small(colors.muted)))
    }

    pub(crate) fn filter_popover_overlay(self: &Rc<Self>) -> AnyElement {
        let host = self.panel.host;
        let host_live = self.clone();
        effect(move || {
            if !host.active() {
                host_live.dismiss_filter_popover(false);
            }
        });
        let focus_live = self.clone();
        desktop::current_window().on_focus_change(move |focused| {
            if !focused {
                focus_live.dismiss_filter_popover(false);
            }
        });
        let layout_signal = self.layout;
        let width_signal = self.pane_width;
        let layout_live = self.clone();
        effect(move || {
            let current_layout = layout_signal.get();
            let current_width = width_signal.get();
            let mismatch = layout_live.filter_bar.entry.with_untracked(|entry| {
                entry.as_ref().is_some_and(|popover| {
                    popover.layout != current_layout
                        || (popover.pane_width - current_width).abs() > 1.
                })
            });
            if mismatch {
                layout_live.dismiss_filter_popover(true);
            }
        });

        let live = self.clone();
        dynamic(move || {
            let popover = live.filter_bar.entry.get()?;
            let design = live.panel.design;
            let words = Words::for_tag(live.panel.language.get());
            let viewport = live.filter_bar.viewport;
            let anchor = popover.anchor;
            let measured = popover.measured_size;
            let position = computed(move || {
                clamp_popover_position(anchor, measured.get(), viewport.get(), POPOVER_MARGIN)
            });

            let composing = popover.composing;
            let esc_live = live.clone();
            effect(move || {
                if host.active() && !composing.get() {
                    let dismiss_live = esc_live.clone();
                    on_key_with("escape", modal_keys(), move |_| {
                        dismiss_live.dismiss_filter_popover(true);
                    });
                }
            });

            let (dialog_label, placeholder) = match popover.kind {
                ClassificationKind::Agent => (words.filter_by_agent, words.search_agents),
                ClassificationKind::Model => (words.filter_by_model, words.search_models),
            };

            let search_ref = popover.search_ref;
            remember_focus(search_ref);
            let search_text = popover.search_text;
            let committed_query = popover.committed_query;
            let search_popover = popover.clone();
            let search_dismiss = live.clone();
            let search_input = text_input(placeholder, design)
                .test_id("filter-popover-search")
                .element_ref(&search_ref)
                .bg(move || rgb(design.get().colors.well()))
                .placeholder(placeholder)
                .placeholder_color(move || rgb(design.get().colors.muted))
                .w_full()
                .value(move || search_text.get())
                .on_change(move |text: &str| {
                    search_text.set(text.to_owned());
                    if !composing.get_untracked() {
                        committed_query.set(text.to_owned());
                    }
                })
                .on_composition_change(move |event: &Composition| {
                    composing.set(event.composing);
                    if !event.composing {
                        committed_query.set(search_text.get_untracked());
                    }
                })
                .on_blur(move || {
                    if composing.get_untracked() {
                        composing.set(false);
                        committed_query.set(search_text.get_untracked());
                    }
                })
                .capture_keys(popover_search_keys())
                .on_key_down(move |event: &KeyEvent| {
                    if event.repeat || event.is_composing || composing.get_untracked() {
                        return;
                    }
                    if !event.default_prevented {
                        return;
                    }
                    let refs = search_popover.option_refs.borrow();
                    match event.key.as_str() {
                        "Escape" => search_dismiss.dismiss_filter_popover(true),
                        "ArrowDown" => {
                            if let Some(first) = refs.first().copied() {
                                first.focus();
                            }
                        }
                        "ArrowUp" => {
                            if let Some(last) = refs.last().copied() {
                                last.focus();
                            }
                        }
                        "Tab" => {
                            if event.modifiers.shift {
                                if let Some(last) = refs.last().copied() {
                                    last.focus();
                                }
                            } else if let Some(first) = refs.first().copied() {
                                first.focus();
                            }
                        }
                        _ => {}
                    }
                });

            let list_live = live.clone();
            let list_popover = popover.clone();
            let counts_signal = live.context.counts.value;
            let option_list = dynamic(move || {
                let query = committed_query.get();
                let (options, loading_or_failed) = counts_signal.with(|counts| {
                    let options =
                        build_popover_options(counts, list_popover.kind, &query, words.unassigned);
                    let marker = match counts {
                        Load::Loading => Some(true),
                        Load::Failed => Some(false),
                        Load::Ready(_) => None,
                    };
                    (options, marker)
                });
                let mut refs = Vec::with_capacity(options.len());
                if options.is_empty() {
                    list_popover.option_refs.replace(refs);
                    return view()
                        .px_2()
                        .py_2()
                        .child(
                            text(words.no_matching_filters)
                                .test_id("filter-popover-empty")
                                .text_sm()
                                .text_color(move || rgb(design.get().colors.muted)),
                        )
                        .into_element();
                }

                let has_unassigned =
                    matches!(options.first(), Some(PopoverOption::Unassigned { .. }));
                let has_values = options
                    .iter()
                    .any(|option| matches!(option, PopoverOption::Value { .. }));
                let mut children: Vec<AnyElement> = Vec::with_capacity(options.len() + 1);
                let total = options.len();

                for (index, option) in options.into_iter().enumerate() {
                    if index == 1 && has_unassigned && has_values {
                        children.push(
                            view()
                                .key("divider-unassigned")
                                .accessible(false)
                                .h(px(1.))
                                .my_1()
                                .mx_1()
                                .bg(move || rgb(design.get().colors.line))
                                .into_element(),
                        );
                    }
                    let row_ref = focus_ref();
                    row_ref.on_focus_in(move || {
                        row_ref.reveal(
                            nsh_core::RevealOptions::default()
                                .vertical(nsh_core::ScrollAlignment::Nearest)
                                .animated(false),
                        );
                    });
                    refs.push(row_ref);
                    let (test_id, display, count_text) = match &option {
                        PopoverOption::Unassigned { count } => (
                            "filter-option-unassigned".to_owned(),
                            words.unassigned.to_owned(),
                            option_count_text(loading_or_failed, *count),
                        ),
                        PopoverOption::Value { name, count } => (
                            format!("filter-option-value-{name}"),
                            name.clone(),
                            SharedString::from(count.to_string()),
                        ),
                    };

                    let kind = list_popover.kind;
                    let check_live = list_live.clone();
                    let check_option = option.clone();
                    let checked = computed(move || {
                        check_live.scope_changed.get();
                        let search = check_live.search.borrow();
                        option_selected(search.view.query(), kind, &check_option)
                    });

                    let toggle_live = list_live.clone();
                    let toggle_option = option.clone();
                    let toggle = Rc::new(move || match &toggle_option {
                        PopoverOption::Unassigned { .. } => {
                            toggle_live.change(Change::ToggleUnassigned(kind));
                        }
                        PopoverOption::Value { name, .. } => {
                            toggle_live.change(Change::ToggleClassification(kind, name));
                        }
                    });
                    let press_toggle = toggle.clone();
                    let key_toggle = toggle.clone();
                    let key_popover = list_popover.clone();
                    let key_dismiss = list_live.clone();
                    let accessible = SharedString::from(format!("{display} · {count_text}"));
                    let colors = design.get().colors;
                    let row = view()
                        .key(format!("opt-{test_id}"))
                        .test_id(&test_id)
                        .element_ref(&row_ref)
                        .accessible(true)
                        .focusable(true)
                        .role(AccessibilityRole::Option)
                        .label(accessible)
                        .accessibility_state(move || AccessibilityState {
                            selected: checked.get(),
                            checked: Some(if checked.get() {
                                Checked::True
                            } else {
                                Checked::False
                            }),
                            ..Default::default()
                        })
                        .on_press(move || press_toggle())
                        .capture_keys(popover_option_keys())
                        .on_key_down(move |event: &KeyEvent| {
                            if event.repeat || event.is_composing || !event.default_prevented {
                                return;
                            }
                            let refs = key_popover.option_refs.borrow();
                            match event.key.as_str() {
                                "Escape" => key_dismiss.dismiss_filter_popover(true),
                                "Enter" | " " if !event.modifiers.holds_shortcut() => key_toggle(),
                                "ArrowDown" => {
                                    if total > 0
                                        && let Some(next) = refs.get((index + 1) % total).copied()
                                    {
                                        next.focus();
                                    }
                                }
                                "ArrowUp" => {
                                    if total > 0
                                        && let Some(prev) =
                                            refs.get((index + total - 1) % total).copied()
                                    {
                                        prev.focus();
                                    }
                                }
                                "Home" => {
                                    if let Some(first) = refs.first().copied() {
                                        first.focus();
                                    }
                                }
                                "End" => {
                                    if let Some(last) = refs.last().copied() {
                                        last.focus();
                                    }
                                }
                                "Tab" => {
                                    if event.modifiers.shift {
                                        if index == 0 {
                                            key_popover.search_ref.focus();
                                        } else if let Some(prev) = refs.get(index - 1).copied() {
                                            prev.focus();
                                        }
                                    } else if index + 1 >= total {
                                        key_popover.search_ref.focus();
                                    } else if let Some(next) = refs.get(index + 1).copied() {
                                        next.focus();
                                    }
                                }
                                _ => {}
                            }
                        })
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .min_h(px(36.))
                        .rounded(px(6.))
                        .map(|item| rail::highlight(choice_feedback(item, colors), checked, colors))
                        .focus_visible(move |s| {
                            s.outline(px(2.))
                                .outline_offset(px(-2.))
                                .outline_color(rgb(colors.focus()))
                        })
                        .child(
                            view()
                                .flex_none()
                                .size(px(16.))
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(move || {
                                    let c = design.get().colors;
                                    rgb(if checked.get() { c.focus() } else { c.edge() })
                                })
                                .bg(move || {
                                    let c = design.get().colors;
                                    rgb(if checked.get() { c.focus() } else { c.well() })
                                })
                                .child(dynamic(move || {
                                    checked
                                        .get()
                                        .then(|| Icon::Check.small(design.get().colors.on_accent()))
                                })),
                        )
                        .child(
                            text(display)
                                .text_sm()
                                .text_color(move || rgb(design.get().colors.ink))
                                .flex_1()
                                .min_w(px(0.))
                                .truncate(),
                        )
                        .child(
                            text(count_text)
                                .text_sm()
                                .text_right()
                                .tabular_nums()
                                .flex_none()
                                .text_color(move || rgb(design.get().colors.muted)),
                        );
                    children.push(row.into_element());
                }

                list_popover.option_refs.replace(refs);
                view().flex_col().gap_1().children(children).into_element()
            });

            let backdrop_press = live.clone();
            let backdrop_context = live.clone();
            let backdrop = view()
                .test_id("filter-popover-backdrop")
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .right(px(0.))
                .bottom(px(0.))
                .on_press_down(move |_: &PressEvent| backdrop_press.dismiss_filter_popover(true))
                .on_context_menu(move |_: &ContextMenuEvent| {
                    backdrop_context.dismiss_filter_popover(true)
                });

            let panel = crate::design::overlay(design)
                .key(format!("filter-popover-{}", popover.serial))
                .test_id("filter-popover")
                .role(AccessibilityRole::Dialog)
                .label(dialog_label)
                .absolute()
                .left(move || position.get().x)
                .top(move || position.get().y)
                .min_w(move || px(POPOVER_MIN_WIDTH * design.get().scale.max(1.)))
                .max_w(move || px(POPOVER_MAX_WIDTH * design.get().scale.max(1.)))
                .p_2()
                .gap_2()
                .flex_col()
                .text_color(move || rgb(design.get().colors.ink))
                .on_layout(move |bounds: &Bounds<Points>| {
                    let next = bounds.size;
                    if next.width.0 <= 0. || next.height.0 <= 0. {
                        return;
                    }
                    let prev = measured.get_untracked();
                    if (prev.width.0 - next.width.0).abs() > 0.5
                        || (prev.height.0 - next.height.0).abs() > 0.5
                    {
                        measured.set(next);
                    }
                })
                .child(search_input)
                .child(
                    scroll()
                        .test_id("filter-popover-list")
                        .role(AccessibilityRole::Listbox)
                        .label(dialog_label)
                        .max_h(move || px(POPOVER_LIST_MAX_HEIGHT * design.get().scale.max(1.)))
                        .child(option_list),
                );

            Some(
                view()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .child(backdrop)
                    .child(panel)
                    .into_element(),
            )
        })
        .into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn clamp_popover_position_clamps_horizontally_and_flips_above_near_bottom() {
        let viewport = size(px(1200.), px(800.));
        let panel = size(px(260.), px(240.));
        let normal = clamp_popover_position(
            Bounds::new(point(px(400.), px(100.)), size(px(90.), px(36.))),
            panel,
            viewport,
            POPOVER_MARGIN,
        );
        assert_eq!(normal, point(px(400.), px(140.)));

        let right_edge = clamp_popover_position(
            Bounds::new(point(px(1100.), px(100.)), size(px(80.), px(36.))),
            panel,
            viewport,
            POPOVER_MARGIN,
        );
        assert_eq!(right_edge.x, px(1200. - 260. - POPOVER_MARGIN));
        assert_eq!(right_edge.y, px(140.));

        let bottom_edge = clamp_popover_position(
            Bounds::new(point(px(400.), px(700.)), size(px(90.), px(36.))),
            panel,
            viewport,
            POPOVER_MARGIN,
        );
        assert_eq!(bottom_edge.x, px(400.));
        assert_eq!(bottom_edge.y, px(700. - POPOVER_GAP - 240.));
    }

    #[test]
    fn sorted_used_values_orders_by_count_desc_then_name_asc_and_skips_zero_counts() {
        let mut agents = BTreeMap::new();
        agents.insert("Windsurf".into(), 0);
        agents.insert("Cursor".into(), 2);
        agents.insert("Codex".into(), 2);
        agents.insert("Claude Code".into(), 5);
        agents.insert("alpha-custom".into(), 2);
        let counts = PromptCounts {
            folders: BTreeMap::new(),
            tags: BTreeMap::new(),
            agents,
            models: BTreeMap::new(),
            unassigned_agents: 1,
            unassigned_models: 0,
            total: 10,
            favorites: 0,
            trash: 0,
        };
        assert_eq!(
            sorted_used_values(&counts, ClassificationKind::Agent),
            vec![
                ("Claude Code".into(), 5),
                ("alpha-custom".into(), 2),
                ("Codex".into(), 2),
                ("Cursor".into(), 2),
            ]
        );
    }
}
