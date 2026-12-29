use std::rc::Rc;

use nsh_core::{
    element::{after_render, modal, on_key_with},
    prelude::*,
};
use prompthub_core::models::{PromptCounts, SearchQuery};
use prompthub_native::locale::LibraryText;

use crate::{
    controls::{action, choice_feedback, focus_ref, track_focus},
    design::{self, Palette},
    workbench::rail,
};

use super::{Change, Load, Session, Words, organize::Goal};

#[derive(Clone)]
enum Choice {
    Favorites,
    Recent,
    Folder(SharedString),
    Tag(SharedString),
}

impl Choice {
    fn selected(&self, query: &SearchQuery) -> bool {
        match self {
            Self::Favorites => query.is_favorite == Some(true),
            Self::Recent => false,
            Self::Folder(id) => query.folder_id.as_deref() == Some(id.as_str()),
            Self::Tag(tag) => query.tags.iter().flatten().any(|t| t == tag.as_str()),
        }
    }

    fn change(&self) -> Change<'_> {
        match self {
            Self::Favorites => Change::Favorites,
            Self::Recent => Change::Recent,
            Self::Folder(id) => Change::Folder(id.as_str()),
            Self::Tag(tag) => Change::Tag(tag.as_str()),
        }
    }

    fn count(&self, counts: &PromptCounts) -> Option<u64> {
        match self {
            Self::Favorites => Some(counts.favorites),
            Self::Recent => None,
            Self::Folder(id) => counts.folders.get(id.as_str()).copied(),
            Self::Tag(tag) => counts.tags.get(tag.as_str()).copied(),
        }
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
        let mut group = view().flex_col().flex_1().min_h(px(0.)).gap_1();
        for (choice, id, icon, label) in [
            (
                Choice::Favorites,
                "filter-favorites",
                rail::Icon::Favorites,
                words.favorites,
            ),
            (
                Choice::Recent,
                "filter-recent",
                rail::Icon::Recent,
                words.recent,
            ),
        ] {
            let live = self.clone();
            let target = focus_ref();
            let selected = self.choice_selected(choice.clone());
            let mut row = rail::item(compact, colors, icon, label, target, move || {
                live.change(choice.change());
                after_render(move || target.focus());
            })
            .test_id(id)
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                ..Default::default()
            });
            if matches!(icon, rail::Icon::Favorites) {
                let counts = self.context.counts.value;
                let favorites = self.context.favorite_count;
                let amount = computed(move || {
                    favorites.get().map_or_else(
                        || counts.with(|v| count_label(v, |c| Some(c.favorites))),
                        |n| n.to_string().into(),
                    )
                });
                let name = move || format!("{label} · {}", amount.get());
                row = row
                    .label(name)
                    .tooltip(rail::tooltip(name, colors))
                    .child(rail_count(amount, colors.muted).style_when(compact, |s| s.hidden()));
            } else {
                row = row.tooltip(rail::tooltip(label, colors));
            }
            group = group.child(rail::highlight(row, selected, colors));
        }
        group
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
                        expanded: Some(open.get()),
                        has_popup: true,
                        ..Default::default()
                    });
                    view().element_ref(&region).flex_1().child(trigger)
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
        let active = self.clone();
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
            .child(dynamic(move || active.chips(words, colors)))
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
                            live.context.favorite_count.set(None);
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
                let new = action(
                    words.create_folder,
                    words.create_folder,
                    colors,
                    move || {
                        live.begin_organization(Goal::Folder(None), target);
                    },
                )
                .test_id("folder-create")
                .element_ref(&target)
                .py_1()
                .px_1()
                .border(px(0.));
                let mut rows = Vec::with_capacity(list.len());
                super::organize::folders::hierarchy(list, None, |folder, depth, path| {
                    let filter = self.named_choice(
                        Choice::Folder(folder.id.clone().into()),
                        &format!("filter-folder-{}", folder.id),
                        &folder.name,
                        path,
                        colors,
                    );
                    let filter = self.folder_target(filter, Some(folder), colors);
                    rows.push(
                        view()
                            .flex_row()
                            .items_center()
                            .pl(px(8. * depth.min(4) as f32))
                            .child(filter.flex_1().min_w(px(0.)))
                            .child(self.manage_button(
                                Goal::Folder(Some(folder.id.clone())),
                                &format!("folder-edit-{}", folder.id),
                                format!("{}: {path}", words.edit_folder),
                                colors,
                            )),
                    );
                });
                Some(
                    section(copy.folders, self.context_caption(colors))
                        .child(self.folder_target(new, None, colors))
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
                let filter = self.choice(
                    Choice::Tag(tag.clone().into()),
                    &format!("filter-tag-{tag}"),
                    tag,
                    colors,
                );
                items = items.child(
                    view()
                        .flex_row()
                        .items_center()
                        .child(filter.flex_1().min_w(px(0.)))
                        .child(self.manage_button(
                            Goal::Tag(tag.clone()),
                            &format!("tag-edit-{tag}"),
                            format!("{}: {tag}", w.edit_tag),
                            colors,
                        )),
                );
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

    fn choice(self: &Rc<Self>, choice: Choice, id: &str, label: &str, colors: Palette) -> View {
        self.named_choice(choice, id, label, label, colors)
    }

    fn choice_selected(self: &Rc<Self>, choice: Choice) -> Memo<bool> {
        let current = self.clone();
        computed(move || {
            current.scope_changed.get();
            choice.selected(current.search.borrow().view.query())
        })
    }

    fn named_choice(
        self: &Rc<Self>,
        choice: Choice,
        id: &str,
        label: &str,
        path: &str,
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
        view()
            .test_id(id)
            .element_ref(&target)
            .focusable(true)
            .accessible(true)
            .role(AccessibilityRole::Button)
            .tooltip(rail::tooltip(full_name, colors))
            .label(full_name)
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                ..Default::default()
            })
            .on_press(move || {
                if live.panel.host.covers_content() || live.task_modal_active() {
                    return;
                }
                live.change(choice.change());
                if live.context_open.get_untracked() {
                    return live.close_context();
                }
                // The removable filters may shift this row in its scroller.
                after_render(move || {
                    target.focus();
                    target.reveal(
                        nsh_core::RevealOptions::default()
                            .vertical(nsh_core::ScrollAlignment::Nearest)
                            .animated(false),
                    );
                });
            })
            .flex_row()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded(px(6.))
            .map(|item| rail::highlight(choice_feedback(item, colors), selected, colors))
            .child(
                text(label)
                    .text_sm()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .style_when(selected, |s| s.underline()),
            )
            .child(rail_count(amount, self.context_caption(colors)))
    }

    fn chips(self: &Rc<Self>, words: &'static Words, colors: Palette) -> Option<View> {
        self.scope_changed.get();
        let search = self.search.borrow();
        let query = search.view.query();
        if query.folder_id.is_none() && query.tags.is_none() && query.is_favorite.is_none() {
            return None;
        }
        let mut chips = section(words.filters, self.context_caption(colors)).pb_2();
        if query.is_favorite == Some(true) {
            let live = self.clone();
            chips = chips.child(chip(
                words,
                colors,
                "remove-favorites",
                words.favorites,
                move || live.remove(Change::Favorites),
            ));
        }
        if let Some(id) = &query.folder_id {
            let name = self.context.folders.value.with(|folders| match folders {
                Load::Ready(list) => list.iter().find(|f| &f.id == id).map(|f| f.name.clone()),
                _ => None,
            });
            let id = id.clone();
            let live = self.clone();
            chips = chips.child(chip(
                words,
                colors,
                "remove-folder",
                name.as_deref().unwrap_or(self.surface.copy().folders),
                move || live.remove(Change::Folder(&id)),
            ));
        }
        for tag in query.tags.iter().flatten() {
            let live = self.clone();
            let value = tag.clone();
            chips = chips.child(chip(
                words,
                colors,
                &format!("remove-tag-{tag}"),
                tag,
                move || live.remove(Change::Tag(&value)),
            ));
        }
        Some(chips)
    }

    fn remove(&self, change: Change<'_>) {
        if self.panel.host.covers_content() || self.task_modal_active() {
            return;
        }
        let target = self.search_field;
        self.change(change);
        self.context_open.set(false);
        after_render(move || target.focus());
    }
}

fn section(label: &str, caption: u32) -> View {
    view().flex_col().gap_1().pt_2().child(
        text(label.to_owned())
            .px_2()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(caption)),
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

fn chip(
    words: &Words,
    colors: Palette,
    id: &str,
    label: &str,
    remove: impl Fn() + 'static,
) -> View {
    view()
        .test_id(id)
        .element_ref(&focus_ref())
        .focusable(true)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(words.remove.replace("{{label}}", label))
        .on_press(remove)
        .flex_row()
        .items_center()
        .px_2()
        .py_1()
        .gap_2()
        .bg(rgb(colors.control()))
        .rounded_full()
        .map(|chip| choice_feedback(chip, colors))
        .child(text(label.to_owned()).flex_1().min_w(px(0.)).truncate())
        .min_h(px(36.))
        .child(rail::Icon::Close.small(colors.accent))
}
