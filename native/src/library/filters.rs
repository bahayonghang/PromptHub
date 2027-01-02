use std::{cell::RefCell, rc::Rc, sync::LazyLock};

use nsh_core::{
    element::{after_render, modal, on_key_with},
    keymap::{Key, Keystroke, Modifiers},
    prelude::*,
};
use prompthub_core::models::{PromptCounts, SearchQuery};
use prompthub_native::locale::LibraryText;

use crate::{
    controls::{action, choice_feedback, focus_ref, track_focus},
    design::{self, Palette},
    workbench::rail,
};

use super::{
    Change, Load, Screen, Session, Words,
    organize::Goal,
    search::{ClassificationKind, Filter},
};

#[derive(Clone)]
enum Choice {
    Favorites,
    Folder(SharedString),
    Tag(SharedString),
}

impl Choice {
    fn selected(&self, query: &SearchQuery) -> bool {
        match self {
            Self::Favorites => query.is_favorite == Some(true),
            Self::Folder(id) => query.folder_id.as_deref() == Some(id.as_str()),
            Self::Tag(tag) => query.tags.iter().flatten().any(|t| t == tag.as_str()),
        }
    }

    fn filter(&self) -> Filter<'_> {
        match self {
            Self::Favorites => Filter::Favorites,
            Self::Folder(id) => Filter::Folder(id.as_str()),
            Self::Tag(tag) => Filter::Tag(tag.as_str()),
        }
    }

    fn count(&self, counts: &PromptCounts) -> Option<u64> {
        match self {
            Self::Favorites => Some(counts.favorites),
            Self::Folder(id) => counts.folders.get(id.as_str()).copied(),
            Self::Tag(tag) => counts.tags.get(tag.as_str()).copied(),
        }
    }
}

fn combine_held(modifiers: Modifiers) -> bool {
    !modifiers.alt_graph
        && !modifiers.alt
        && if cfg!(target_os = "macos") {
            modifiers.cmd
        } else {
            modifiers.ctrl
        }
}

fn combine_hint(words: &Words) -> SharedString {
    let key = nsh_core::element::key_label("mod+enter");
    let modifier = if key.contains('⌘') { "⌘" } else { "Ctrl" };
    words
        .combine_hint
        .replace("{{mod}}", modifier)
        .replace("{{key}}", &key)
        .into()
}

fn filter_keys(menu: bool) -> KeyCapture {
    static BASE: LazyLock<KeyCapture> = LazyLock::new(|| {
        let combine = Keystroke::parse_with("mod+enter", cfg!(target_os = "macos"))
            .expect("filter combine shortcut");
        KeyCapture::keys(
            [Key::Enter, Key::Char(' ')]
                .map(|key| Keystroke {
                    key,
                    modifiers: Modifiers::default(),
                })
                .into_iter()
                .chain([combine]),
        )
    });
    static WITH_MENU: LazyLock<KeyCapture> = LazyLock::new(|| {
        let combine = Keystroke::parse_with("mod+enter", cfg!(target_os = "macos"))
            .expect("filter combine shortcut");
        let shift_f10 = Keystroke {
            key: Key::F(10),
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            },
        };
        KeyCapture::keys(
            [Key::Enter, Key::Char(' ')]
                .map(|key| Keystroke {
                    key,
                    modifiers: Modifiers::default(),
                })
                .into_iter()
                .chain([combine, shift_f10]),
        )
    });
    if menu {
        WITH_MENU.clone()
    } else {
        BASE.clone()
    }
}

pub(crate) fn context_menu_keys() -> KeyCapture {
    static KEYS: LazyLock<KeyCapture> = LazyLock::new(|| {
        KeyCapture::keys([Keystroke {
            key: Key::F(10),
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            },
        }])
    });
    KEYS.clone()
}

pub(crate) fn is_context_key(event: &KeyEvent) -> bool {
    if event.repeat
        || event.is_composing
        || event.modifiers.alt_graph
        || event.modifiers.holds_shortcut()
    {
        return false;
    }
    if event.key.eq_ignore_ascii_case("f10") {
        return event.default_prevented && event.modifiers.shift;
    }
    !event.modifiers.shift
        && matches!(
            event.key.to_ascii_lowercase().as_str(),
            "contextmenu" | "menu" | "apps"
        )
}

fn trash_keys() -> KeyCapture {
    static KEYS: LazyLock<KeyCapture> = LazyLock::new(|| {
        let combine = Keystroke::parse_with("mod+enter", cfg!(target_os = "macos"))
            .expect("trash enter shortcut");
        KeyCapture::keys(
            [Key::Enter, Key::Char(' ')]
                .map(|key| Keystroke {
                    key,
                    modifiers: Modifiers::default(),
                })
                .into_iter()
                .chain([combine]),
        )
    });
    KEYS.clone()
}

fn handle_trash_key(event: &KeyEvent, activate: impl FnOnce()) {
    if event.repeat || event.is_composing || event.modifiers.alt_graph || !event.default_prevented {
        return;
    }
    match event.key.as_str() {
        "Enter" | " " if !event.modifiers.shift => activate(),
        _ => {}
    }
}

fn handle_filter_key(event: &KeyEvent, activate: impl FnOnce(bool), open_menu: Option<&dyn Fn()>) {
    if event.repeat || event.is_composing || event.modifiers.alt_graph {
        return;
    }
    if let Some(open) = open_menu
        && is_context_key(event)
    {
        open();
        return;
    }
    if !event.default_prevented {
        return;
    }
    match event.key.as_str() {
        "Enter" if combine_held(event.modifiers) && !event.modifiers.shift => activate(true),
        "Enter" | " " if !event.modifiers.holds_shortcut() && !event.modifiers.shift => {
            activate(false)
        }
        _ => {}
    }
}

fn count_label(
    counts: &Load<PromptCounts>,
    value: impl FnOnce(&PromptCounts) -> Option<u64>,
) -> SharedString {
    match counts {
        Load::Ready(c) => value(c).map_or_else(|| "?".into(), |n| n.to_string().into()),
        Load::Loading => "…".into(),
        Load::Failed => "?".into(),
    }
}

fn rail_count(amount: impl IntoReactive<SharedString>, ink: u32) -> Text {
    text(amount)
        .text_sm()
        .text_right()
        .tabular_nums()
        .flex_none()
        .text_color(rgb(ink))
}

impl Session {
    pub fn collection_count(
        &self,
        colors: Palette,
        compact: Memo<bool>,
    ) -> impl IntoElement + use<> {
        let counts = self.context.counts.value;
        let total = move || counts.with(|v| count_label(v, |c| Some(c.total)));
        rail_count(total, colors.muted)
            .test_id("library-total")
            .style_when(compact, |s| s.hidden())
    }

    pub fn filters(
        self: &Rc<Self>,
        copy: &'static LibraryText,
        colors: Palette,
        compact: Memo<bool>,
    ) -> AnyElement {
        let words = Words::for_tag(self.panel.language.get());
        let context = self.clone();
        let open = self.context_open;
        let toggle = self.context_toggle;
        let region = element_ref();
        let focused = track_focus(region);
        let search = self.search_field;
        let group = view().flex_col().flex_1().min_h(px(0.)).gap_1();
        let hint = combine_hint(words);
        let live = self.clone();
        let target = focus_ref();
        let selected = self.choice_selected(Choice::Favorites);
        let activate = Rc::new(move |combine: bool| {
            if live.panel.host.covers_content() {
                return;
            }
            live.change(if combine {
                Change::Combine(Filter::Favorites)
            } else {
                Change::Select(Filter::Favorites)
            });
            after_render(move || target.focus());
        });
        let press_activate = activate.clone();
        let counts = self.context.counts.value;
        let favorites = self.context.favorite_count;
        let amount = computed(move || {
            favorites.get().map_or_else(
                || counts.with(|v| count_label(v, |c| Some(c.favorites))),
                |n| n.to_string().into(),
            )
        });
        let name = move || format!("{} · {}", words.favorites, amount.get());
        let row = rail::item_with(
            compact,
            colors,
            rail::Icon::Favorites,
            words.favorites,
            target,
            move |event: &PressEvent| press_activate(combine_held(event.modifiers)),
        )
        .test_id("filter-favorites")
        .label(name)
        .hint(hint.clone())
        .tooltip(rail::filter_tooltip(name, hint, colors))
        .accessibility_state(move || AccessibilityState {
            selected: selected.get(),
            ..Default::default()
        })
        .capture_keys(filter_keys(false))
        .on_key_down(move |event: &KeyEvent| handle_filter_key(event, |c| activate(c), None))
        .child(rail_count(amount, colors.muted).style_when(compact, |s| s.hidden()));
        let trash_words = self.trash_words();
        let trash_target = focus_ref();
        let trash_state = self.clone();
        let trash_selected = computed(move || trash_state.in_trash_reactive());
        let trash_enter = self.clone();
        let trash_activate = Rc::new(move || {
            if trash_enter.panel.host.covers_content() || trash_enter.task_modal_active() {
                return;
            }
            trash_enter.enter_trash();
            after_render(move || trash_target.focus());
        });
        let trash_press = trash_activate.clone();
        let trash_amount = computed(move || counts.with(|v| count_label(v, |c| Some(c.trash))));
        let trash_name = computed(move || {
            SharedString::from(format!("{} · {}", trash_words.trash, trash_amount.get()))
        });
        let trash_row = rail::item_with(
            compact,
            colors,
            rail::Icon::Delete,
            trash_words.trash,
            trash_target,
            // Never combine Trash with active rail filters, even with Ctrl/Cmd held.
            move |_: &PressEvent| trash_press(),
        )
        .test_id("filter-trash")
        .label(trash_name)
        .tooltip(rail::tooltip(trash_name, colors))
        .accessibility_state(move || AccessibilityState {
            selected: trash_selected.get(),
            ..Default::default()
        })
        .capture_keys(trash_keys())
        .on_key_down(move |event: &KeyEvent| handle_trash_key(event, || trash_activate()))
        .child(
            rail_count(trash_amount, colors.muted)
                .test_id("count-trash")
                .style_when(compact, |s| s.hidden()),
        );
        let context_active = {
            let current = self.clone();
            computed(move || {
                current.scope_changed.get();
                let search = current.search.borrow();
                if search.in_trash() {
                    return false;
                }
                let query = search.view.query();
                query.folder_id.is_some()
                    || query.tags.as_deref().is_some_and(|tags| !tags.is_empty())
            })
        };
        group
            .child(rail::highlight(row, selected, colors))
            .child(rail::highlight(trash_row, trash_selected, colors))
            .child(dynamic(move || {
                let was_focused = focused.get();
                if compact.get() {
                    if was_focused {
                        after_render(move || toggle.focus());
                    }
                    let title = format!("{} · {}", copy.folders, words.tags);
                    let trigger = rail::item(
                        compact,
                        colors,
                        rail::Icon::Context,
                        words.filters,
                        toggle,
                        move || open.set(true),
                    )
                    .test_id("nav-context")
                    .label(title.clone())
                    .tooltip(rail::tooltip(title, colors))
                    .accessibility_state(move || AccessibilityState {
                        selected: context_active.get(),
                        expanded: Some(open.get()),
                        has_popup: true,
                        ..Default::default()
                    });
                    view().element_ref(&region).flex_1().child(rail::highlight(
                        trigger,
                        context_active,
                        colors,
                    ))
                } else {
                    if open.get_untracked() || was_focused {
                        open.set(false);
                        after_render(move || search.focus());
                    }
                    view()
                        .element_ref(&region)
                        .flex_1()
                        .min_h(px(0.))
                        .child(context.context_list(copy, colors))
                }
            }))
            .into_element()
    }

    fn close_context(&self) {
        if self.context_open.get_untracked()
            && !self.panel.host.covers_content()
            && !self.task_modal_active()
        {
            self.context_open.set(false);
            let target = self.context_toggle;
            after_render(move || target.focus());
        }
    }

    pub(crate) fn context_dialog(self: &Rc<Self>) -> Option<Dialog> {
        if !self.context_open.get() {
            return None;
        }
        let copy = self.surface.copy();
        let design = self.panel.design;
        let context = self.clone();
        let words = Words::for_tag(self.panel.language.get());
        let cancel = self.organization_words().cancel;
        let target = self.context_close;
        let foreground = self.clone();
        let top =
            computed(move || foreground.panel.host.active() && !foreground.task_modal_active());
        let close = self.clone();
        let dismiss = self.clone();
        let keys = self.clone();
        effect(move || {
            if top.get() {
                let live = keys.clone();
                on_key_with(
                    "escape",
                    prompthub_native::routes::modal_keys(),
                    move |_| live.close_context(),
                );
            }
        });
        after_render(move || target.focus());
        let panel = design::overlay(design)
            .text_color(move || rgb(design.get().colors.ink))
            .role(AccessibilityRole::Dialog)
            .label(words.filters)
            .flex_col()
            .w(px(320.))
            .h_full()
            .gap_2()
            .p_3()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(text(words.filters).font_weight(FontWeight::SEMIBOLD))
                    .child(
                        rail::Icon::Close
                            .button(cancel, design)
                            .on_press(move || close.close_context())
                            .test_id("nav-context-close")
                            .element_ref(&target),
                    ),
            )
            .child(dynamic(move || {
                context.context_list(copy, design.get().colors)
            }));
        Some(
            modal()
                .animation(ModalAnimation::None)
                .close_on_escape(false)
                .on_cancel(move || dismiss.close_context())
                .child(
                    self.panel
                        .blocking(panel, move || top.get())
                        .items_start()
                        .p_3(),
                ),
        )
    }

    fn context_caption(&self, colors: Palette) -> u32 {
        if self.context_open.get_untracked() {
            colors.panel_caption(colors.muted)
        } else {
            colors.muted
        }
    }

    fn context_list(self: &Rc<Self>, copy: &'static LibraryText, colors: Palette) -> AnyElement {
        let words = Words::for_tag(self.panel.language.get());
        let tags = self.clone();
        let folders = self.clone();
        let types = self.clone();
        let retry_counts = self.clone();
        // Mount the context scroller once. Receiving counts should only update
        // existing folder labels, not replace a focused folder or preset.
        let content = view()
            .flex_col()
            .p_1()
            .gap_2()
            .child(dynamic(move || {
                retry_counts
                    .context
                    .counts
                    .value
                    .with(|v| matches!(v, Load::Failed))
                    .then(|| {
                        let live = retry_counts.clone();
                        retry_action(copy, copy.library, "retry-counts", colors, move || {
                            live.context.counts.refresh(&live.panel);
                            live.search_field.focus();
                        })
                    })
            }))
            .child(dynamic(move || folders.folder_choices(copy, colors)))
            .child(dynamic(move || tags.tag_choices(words, colors)))
            .child(dynamic(move || {
                types
                    .context
                    .types
                    .value
                    .with(|v| matches!(v, Load::Failed))
                    .then(|| {
                        let live = types.clone();
                        retry_action(copy, words.types, "retry-types", colors, move || {
                            live.context.types.refresh(&live.panel);
                            live.search_field.focus();
                        })
                    })
            }));
        let offset = self.context.offset;
        scroll()
            .test_id("nav-context-list")
            .content_offset(point(px(0.), px(offset.get())))
            .on_scroll(move |event: &ScrollEvent| {
                offset.replace(event.offset.y.0);
            })
            .flex_1()
            .min_h(px(0.))
            .child(content)
            .into_element()
    }

    fn folder_choices(
        self: &Rc<Self>,
        copy: &'static LibraryText,
        colors: Palette,
    ) -> Option<View> {
        self.context.folders.value.with(|value| match value {
            Load::Loading => {
                Some(section(copy.folders, self.context_caption(colors)).child(text("…")))
            }
            Load::Failed => {
                let live = self.clone();
                Some(retry_action(
                    copy,
                    copy.folders,
                    "retry-folders",
                    colors,
                    move || {
                        live.context.folders.refresh(&live.panel);
                        live.search_field.focus();
                    },
                ))
            }
            Load::Ready(list) => {
                let words = self.organization_words();
                let live = self.clone();
                let target = focus_ref();
                let create = rail::Icon::Create
                    .button(words.create_folder, colors)
                    .on_press(move || {
                        live.begin_organization(Goal::Folder(None), target);
                    })
                    .element_ref(&target)
                    .test_id("folder-create");
                let heading = section_header(copy.folders, self.context_caption(colors))
                    .test_id("folders-header")
                    .child(create);
                let heading = self.folder_target(heading, None, colors);
                let mut rows = Vec::with_capacity(list.len());
                super::organize::folders::hierarchy(list, None, |folder, depth, path| {
                    let goal = Goal::Folder(Some(folder.id.clone()));
                    let filter = self.named_choice(
                        Choice::Folder(folder.id.clone().into()),
                        &format!("filter-folder-{}", folder.id),
                        &format!("count-folder-{}", folder.id),
                        &folder.name,
                        path,
                        Some(goal.clone()),
                        colors,
                    );
                    let filter = self.folder_target(filter, Some(folder), colors);
                    let manage = self.manage_button(
                        goal,
                        &format!("folder-edit-{}", folder.id),
                        format!("{}: {path}", words.edit_folder),
                        colors,
                    );
                    rows.push(context_row(
                        &format!("row-folder-{}", folder.id),
                        filter,
                        manage,
                        depth,
                    ));
                });
                Some(
                    view()
                        .flex_col()
                        .gap_1()
                        .pt_2()
                        .child(heading)
                        .children(rows),
                )
            }
        })
    }

    fn tag_choices(self: &Rc<Self>, words: &'static Words, colors: Palette) -> Option<View> {
        self.context.counts.value.with(|value| {
            let Load::Ready(c) = value else {
                return None;
            };
            let mut items = section(words.tags, self.context_caption(colors));
            if c.tags.is_empty() {
                items = items.child(
                    text(words.no_tags)
                        .px_1()
                        .text_color(rgb(self.context_caption(colors))),
                );
            }
            const PREVIEW: usize = 8;
            let w = self.organization_words();
            let mut tags: Vec<_> = c.tags.iter().collect();
            tags.sort_unstable_by_key(|&(name, count)| (std::cmp::Reverse(*count), name));
            let expanded = self.organize.expanded;
            let all = expanded.get();
            if !all {
                tags.truncate(PREVIEW);
            }
            for (tag, _) in tags {
                let goal = Goal::Tag(tag.clone());
                let filter = self.choice(
                    Choice::Tag(tag.clone().into()),
                    &format!("filter-tag-{tag}"),
                    &format!("count-tag-{tag}"),
                    tag,
                    Some(goal.clone()),
                    colors,
                );
                let manage = self.manage_button(
                    goal,
                    &format!("tag-edit-{tag}"),
                    format!("{}: {tag}", w.edit_tag),
                    colors,
                );
                items = items.child(context_row(&format!("row-tag-{tag}"), filter, manage, 0));
            }
            if c.tags.len() > PREVIEW {
                let label = if all {
                    w.less.to_owned()
                } else {
                    format!("{} (+{})", w.more, c.tags.len() - PREVIEW)
                };
                let target = self.organize.expand_button;
                items = items.child(
                    action(label.clone(), label, colors, move || {
                        expanded.set(!all);
                        after_render(move || target.focus());
                    })
                    .element_ref(&target)
                    .test_id("tags-expand")
                    .border(px(0.))
                    .px_1(),
                );
            }
            Some(items)
        })
    }

    fn choice(
        self: &Rc<Self>,
        choice: Choice,
        id: &str,
        count_id: &str,
        label: &str,
        manage: Option<Goal>,
        colors: Palette,
    ) -> View {
        self.named_choice(choice, id, count_id, label, label, manage, colors)
    }

    fn choice_selected(self: &Rc<Self>, choice: Choice) -> Memo<bool> {
        let current = self.clone();
        computed(move || {
            current.scope_changed.get();
            let search = current.search.borrow();
            !search.in_trash() && choice.selected(search.view.query())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn named_choice(
        self: &Rc<Self>,
        choice: Choice,
        id: &str,
        count_id: &str,
        label: &str,
        path: &str,
        manage: Option<Goal>,
        colors: Palette,
    ) -> View {
        let selected = self.choice_selected(choice.clone());
        let live = self.clone();
        let counts = self.context.counts.value;
        let item = choice.clone();
        let amount = computed(move || counts.with(|v| count_label(v, |c| item.count(c))));
        let label: SharedString = label.to_owned().into();
        let name: SharedString = if path == label.as_str() {
            label.clone()
        } else {
            path.to_owned().into()
        };
        let target = focus_ref();
        let full_name = computed(move || SharedString::from(format!("{name} · {}", amount.get())));
        let hint = combine_hint(Words::for_tag(self.panel.language.get()));
        let activate = Rc::new(move |combine: bool| {
            if live.panel.host.covers_content() || live.task_modal_active() {
                return;
            }
            live.change(if combine {
                Change::Combine(choice.filter())
            } else {
                Change::Select(choice.filter())
            });
            if live.context_open.get_untracked() {
                if !combine {
                    live.close_context();
                } else {
                    after_render(move || target.focus());
                }
                return;
            }
            after_render(move || {
                target.focus();
                target.reveal(
                    nsh_core::RevealOptions::default()
                        .vertical(nsh_core::ScrollAlignment::Nearest)
                        .animated(false),
                );
            });
        });
        let open_menu = manage.map(|goal| {
            let live = self.clone();
            Rc::new(move || live.begin_organization(goal.clone(), target)) as Rc<dyn Fn()>
        });
        let press_activate = activate.clone();
        let key_menu = open_menu.clone();
        let count = view()
            .test_id(count_id)
            .flex_none()
            .flex_row()
            .justify_end()
            .min_w(px(28.))
            .opacity(1.)
            .group_hover(|s| s.opacity(0.))
            .group_focus_within(|s| s.opacity(0.))
            .child(rail_count(amount, self.context_caption(colors)));
        let mut row = view()
            .test_id(id)
            .element_ref(&target)
            .focusable(true)
            .accessible(true)
            .role(AccessibilityRole::Button)
            .tooltip(rail::filter_tooltip(full_name, hint.clone(), colors))
            .label(full_name)
            .hint(hint)
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                ..Default::default()
            })
            .capture_keys(filter_keys(open_menu.is_some()))
            .on_key_down(move |event: &KeyEvent| {
                handle_filter_key(event, |c| activate(c), key_menu.as_deref())
            })
            .on_press(move |event: &PressEvent| press_activate(combine_held(event.modifiers)))
            .flex_row()
            .items_center()
            .gap_2()
            .pl(px(35.))
            .pr(px(7.))
            .py_1()
            .min_h(px(36.))
            .rounded(px(6.))
            .map(|item| rail::highlight(choice_feedback(item, colors), selected, colors))
            .child(text(label).text_sm().flex_1().min_w(px(0.)).truncate())
            .child(count);
        if let Some(open) = open_menu {
            row = row.on_context_menu(move |_: &ContextMenuEvent| open());
        }
        row
    }

    pub(super) fn scope_line(
        self: &Rc<Self>,
        words: &'static Words,
        colors: Palette,
        scope_ref: ElementRef,
    ) -> AnyElement {
        let design = self.panel.design;
        let display = self.surface.display;
        let pending = self.pending;
        let live = self.clone();
        let refs: Rc<RefCell<Vec<(ScopeKey, ElementRef)>>> = Rc::default();
        let refs_for_items = refs.clone();
        let total = computed(move || {
            if pending.get() {
                return None;
            }
            display.with(|screen| match screen {
                Screen::Ready { page, .. } => Some(page.total),
                Screen::Loading | Screen::Failed(_) => None,
            })
        });
        let reset_state = self.clone();
        let show_reset = computed(move || {
            reset_state.query_changed.get();
            reset_state.scope_changed.get();
            display.with(|screen| screen.results().is_some()) && reset_state.can_reset()
        });
        let reset_live = self.clone();
        let trash_words = self.trash_words();
        let empty_live = self.clone();
        let empty_btn = focus_ref();
        let empty_trash_count = computed(move || {
            empty_live.scope_changed.get();
            if !empty_live.in_trash() {
                return None;
            }
            empty_live.trash_count().filter(|&count| count > 0)
        });
        let empty_disabled_live = self.clone();
        let empty_press_live = self.clone();
        let items = dynamic(move || {
            live.query_changed.get();
            live.scope_changed.get();
            let scale = design.get().scale;
            if live.in_trash() {
                refs_for_items.borrow_mut().clear();
                let keyword = live
                    .search
                    .borrow()
                    .trash_query()
                    .keyword
                    .as_deref()
                    .filter(|k| !k.trim().is_empty())
                    .map(str::to_owned);
                let mut row = view().flex_row().items_center().h_full().gap_1().child(
                    text(trash_words.trash)
                        .test_id("scope-trash")
                        .text_sm()
                        .text_color(rgb(colors.ink))
                        .flex_none(),
                );
                if let Some(keyword) = keyword {
                    row = row.child(scope_keyword(colors, scale, keyword));
                }
                return row.into_element();
            }
            let (
                favorite,
                folder_id,
                tags,
                agents,
                unassigned_agents,
                models,
                unassigned_models,
                keyword,
            ) = {
                let search = live.search.borrow();
                let query = search.view.query();
                (
                    query.is_favorite == Some(true),
                    query.folder_id.clone(),
                    query.tags.clone().unwrap_or_default(),
                    query
                        .agents
                        .clone()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|v| !v.trim().is_empty())
                        .collect::<Vec<_>>(),
                    query.unassigned_agents == Some(true),
                    query
                        .models
                        .clone()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|v| !v.trim().is_empty())
                        .collect::<Vec<_>>(),
                    query.unassigned_models == Some(true),
                    committed_keyword(query).map(str::to_owned),
                )
            };
            let folder_name = folder_id.as_ref().map(|id| {
                live.context.folders.value.with(|folders| match folders {
                    Load::Ready(list) => list
                        .iter()
                        .find(|f| &f.id == id)
                        .map(|f| f.name.clone())
                        .unwrap_or_else(|| live.surface.copy().folders.to_owned()),
                    _ => live.surface.copy().folders.to_owned(),
                })
            });
            let mut keys = Vec::new();
            if favorite {
                keys.push(ScopeKey::Favorites);
            }
            if let Some(id) = &folder_id {
                keys.push(ScopeKey::Folder(id.clone()));
            }
            for tag in &tags {
                keys.push(ScopeKey::Tag(tag.clone()));
            }
            if unassigned_agents {
                keys.push(ScopeKey::UnassignedAgent);
            } else {
                for agent in &agents {
                    keys.push(ScopeKey::Agent(agent.clone()));
                }
            }
            if unassigned_models {
                keys.push(ScopeKey::UnassignedModel);
            } else {
                for model in &models {
                    keys.push(ScopeKey::Model(model.clone()));
                }
            }
            if keys.is_empty() && keyword.is_none() {
                refs_for_items.borrow_mut().clear();
                return view()
                    .flex_row()
                    .items_center()
                    .h_full()
                    .child(
                        text(words.all_prompts)
                            .test_id("scope-all")
                            .text_sm()
                            .text_color(rgb(colors.ink))
                            .flex_none(),
                    )
                    .into_element();
            }
            let mut row = view().flex_row().items_center().h_full().gap_1();
            let mut mounted = Vec::with_capacity(keys.len());
            for (index, key) in keys.iter().enumerate() {
                let next_key = keys
                    .get(index + 1)
                    .or_else(|| index.checked_sub(1).and_then(|p| keys.get(p)))
                    .cloned();
                let target = focus_ref();
                mounted.push((key.clone(), target));
                let remove_refs = refs_for_items.clone();
                let session = live.clone();
                let remove_key = key.clone();
                let (id, label) = match key {
                    ScopeKey::Favorites => {
                        ("remove-favorites".to_owned(), words.favorites.to_owned())
                    }
                    ScopeKey::Folder(_) => (
                        "remove-folder".to_owned(),
                        folder_name.clone().unwrap_or_default(),
                    ),
                    ScopeKey::Tag(tag) => (format!("remove-tag-{tag}"), tag.clone()),
                    ScopeKey::Agent(agent) => (
                        format!("remove-agent-{agent}"),
                        format!("{}: {agent}", words.agent),
                    ),
                    ScopeKey::UnassignedAgent => (
                        "remove-unassigned-agent".to_owned(),
                        format!("{}: {}", words.agent, words.unassigned),
                    ),
                    ScopeKey::Model(model) => (
                        format!("remove-model-{model}"),
                        format!("{}: {model}", words.model),
                    ),
                    ScopeKey::UnassignedModel => (
                        "remove-unassigned-model".to_owned(),
                        format!("{}: {}", words.model, words.unassigned),
                    ),
                };
                row = row.child(scope_chip(
                    words,
                    colors,
                    scale,
                    &id,
                    &label,
                    target,
                    move || {
                        session.remove_scope(
                            remove_key.clone(),
                            next_key.clone(),
                            remove_refs.clone(),
                        );
                    },
                ));
            }
            refs_for_items.replace(mounted);
            if let Some(keyword) = keyword {
                row = row.child(scope_keyword(colors, scale, keyword));
            }
            row.into_element()
        });
        // NSH enables content_culling on desktop, which otherwise unmounts
        // horizontal scroll items past one viewport width. Binding an inert
        // 1.0 animated scale keeps reach_of() unbounded so every chip and the
        // keyword stay mounted for keyboard navigation and accessibility with
        // no animation frames or visual change.
        let keep_mounted = animated_value(1.);
        view()
            .element_ref(&scope_ref)
            .test_id("library-scope")
            .relative()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .h(move || px(line_height(design.get().scale, 36.)))
            .px_5()
            .gap_2()
            .child(
                scroll()
                    .horizontal()
                    .test_id("library-scope-scroll")
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .h_full()
                            .bind_scale(&keep_mounted)
                            .child(items),
                    ),
            )
            .child(self.filter_bar_triggers(words, colors))
            .child(
                view()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .h_full()
                    .gap_2()
                    .child(dynamic(move || {
                        total.get().map(|count| {
                            text(format!("· {count}"))
                                .test_id("scope-total")
                                .text_sm()
                                .tabular_nums()
                                .text_color(rgb(colors.muted))
                                .flex_none()
                        })
                    }))
                    .child(dynamic(move || {
                        show_reset.get().then(|| {
                            reset_live
                                .reset_button(words, colors)
                                .py_0()
                                .h_full()
                                .flex_none()
                                .focus_visible(move |s| {
                                    s.outline(px(2.))
                                        .outline_offset(px(-2.))
                                        .outline_color(rgb(colors.focus()))
                                })
                        })
                    }))
                    .child(dynamic(move || {
                        empty_trash_count.get()?;
                        let press = empty_press_live.clone();
                        let disabled_live = empty_disabled_live.clone();
                        let disabled =
                            move || disabled_live.pending.get() || disabled_live.composing.get();
                        Some(
                            action(
                                trash_words.empty_trash,
                                trash_words.empty_trash,
                                colors,
                                move || press.open_empty_trash(empty_btn),
                            )
                            .test_id("trash-empty-button")
                            .element_ref(&empty_btn)
                            .py_0()
                            .h_full()
                            .flex_none()
                            .disabled(disabled)
                            .disabled_style(|s| s.bg(rgb(colors.well())))
                            .focus_visible(move |s| {
                                s.outline(px(2.))
                                    .outline_offset(px(-2.))
                                    .outline_color(rgb(colors.focus()))
                            }),
                        )
                    })),
            )
            .child(
                view()
                    .absolute()
                    .left(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .h(px(1.))
                    .bg(rgb(colors.line)),
            )
            .into_element()
    }

    fn remove_scope(
        &self,
        key: ScopeKey,
        next: Option<ScopeKey>,
        refs: Rc<RefCell<Vec<(ScopeKey, ElementRef)>>>,
    ) {
        if self.panel.host.covers_content() || self.task_modal_active() {
            return;
        }
        match key {
            ScopeKey::Favorites => self.change(Change::Remove(Filter::Favorites)),
            ScopeKey::Folder(id) => self.change(Change::Remove(Filter::Folder(&id))),
            ScopeKey::Tag(tag) => self.change(Change::Remove(Filter::Tag(&tag))),
            ScopeKey::Agent(agent) => self.change(Change::RemoveClassification(
                ClassificationKind::Agent,
                &agent,
            )),
            ScopeKey::UnassignedAgent => {
                self.change(Change::RemoveUnassigned(ClassificationKind::Agent))
            }
            ScopeKey::Model(model) => self.change(Change::RemoveClassification(
                ClassificationKind::Model,
                &model,
            )),
            ScopeKey::UnassignedModel => {
                self.change(Change::RemoveUnassigned(ClassificationKind::Model))
            }
        }
        self.context_open.set(false);
        let search = self.search_field;
        after_render(move || {
            let target = next.as_ref().and_then(|key| {
                refs.borrow()
                    .iter()
                    .find_map(|(k, r)| (k == key).then_some(*r))
            });
            if let Some(target) = target {
                target.focus();
                reveal_horizontal(target);
            } else {
                search.focus();
            }
        });
    }
}

#[derive(Clone, PartialEq, Eq)]
enum ScopeKey {
    Favorites,
    Folder(String),
    Tag(String),
    Agent(String),
    UnassignedAgent,
    Model(String),
    UnassignedModel,
}

fn committed_keyword(query: &SearchQuery) -> Option<&str> {
    query.keyword.as_deref().filter(|k| !k.trim().is_empty())
}

pub(super) fn line_height(scale: f32, minimum: f32) -> f32 {
    ((20. * scale / 4.).ceil() * 4.).max(minimum)
}

fn reveal_horizontal(target: ElementRef) {
    target.reveal(
        nsh_core::RevealOptions::default()
            .horizontal(nsh_core::ScrollAlignment::Nearest)
            .vertical(nsh_core::ScrollAlignment::Nearest)
            .animated(false),
    );
}

fn context_row(row_id: &str, filter: View, manage: View, depth: usize) -> View {
    view()
        .test_id(row_id)
        .group()
        .relative()
        .flex_row()
        .items_center()
        .pl(px(8. * depth.min(4) as f32))
        .child(filter.flex_1().min_w(px(0.)))
        .child(
            view()
                .absolute()
                .top(px(0.))
                .bottom(px(0.))
                .right(px(0.))
                .flex_row()
                .items_center()
                .child(
                    manage
                        .opacity(0.)
                        .group_hover(|s| s.opacity(1.))
                        .group_focus_within(|s| s.opacity(1.)),
                ),
        )
}

fn section_header(label: &str, caption: u32) -> View {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .min_h(px(36.))
        .gap_2()
        .child(
            view().pl_2().flex_shrink_1().min_w(px(0.)).child(
                text(label.to_owned())
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(caption))
                    .truncate(),
            ),
        )
}

fn section(label: &str, caption: u32) -> View {
    view().flex_col().gap_1().pt_2().child(
        view().px_2().child(
            text(label.to_owned())
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(caption)),
        ),
    )
}

fn retry_action(
    copy: &LibraryText,
    name: &str,
    id: &str,
    colors: Palette,
    retry: impl Fn() + 'static,
) -> View {
    let label = format!("{} · {name}", copy.retry);
    action(label.clone(), label, colors, retry)
        .test_id(id)
        .px_1()
        .py_1()
}

fn scope_chip(
    words: &Words,
    colors: Palette,
    scale: f32,
    id: &str,
    label: &str,
    target: ElementRef,
    remove: impl Fn() + 'static,
) -> View {
    target.on_focus_in(move || reveal_horizontal(target));
    let name: SharedString = label.to_owned().into();
    let accessible = words.remove.replace("{{label}}", label);
    view()
        .test_id(id)
        .element_ref(&target)
        .focusable(true)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(accessible)
        .tooltip(rail::tooltip(name.clone(), colors))
        .on_press(remove)
        .flex_none()
        .flex_row()
        .items_center()
        .max_w(px(160. * scale.max(1.)))
        .h_full()
        .px_2()
        .py_0()
        .gap_1()
        .bg(rgb(colors.control()))
        .rounded_full()
        .map(|chip| choice_feedback(chip, colors))
        .focus_visible(move |s| {
            s.outline(px(2.))
                .outline_offset(px(-2.))
                .outline_color(rgb(colors.focus()))
        })
        .child(
            text(name)
                .text_sm()
                .text_color(rgb(colors.ink))
                .min_w(px(0.))
                .flex_shrink_1()
                .truncate(),
        )
        .child(
            view()
                .flex_none()
                .child(rail::Icon::Close.small(colors.accent)),
        )
}

fn scope_keyword(colors: Palette, scale: f32, keyword: String) -> View {
    let target = focus_ref();
    target.on_focus_in(move || reveal_horizontal(target));
    let quoted: SharedString = format!("\"{keyword}\"").into();
    view()
        .test_id("scope-keyword")
        .element_ref(&target)
        .focusable(true)
        .accessible(true)
        .label(quoted.clone())
        .tooltip(rail::tooltip(quoted.clone(), colors))
        .flex_none()
        .flex_row()
        .items_center()
        .max_w(px(160. * scale.max(1.)))
        .h_full()
        .px_2()
        .rounded(px(6.))
        .focus_visible(move |s| {
            s.outline(px(2.))
                .outline_offset(px(-2.))
                .outline_color(rgb(colors.focus()))
        })
        .child(
            text(quoted)
                .text_sm()
                .text_color(rgb(colors.ink))
                .min_w(px(0.))
                .flex_shrink_1()
                .truncate(),
        )
}
