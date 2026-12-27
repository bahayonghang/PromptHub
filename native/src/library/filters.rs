use std::rc::Rc;

use nsh_core::{element::after_render, prelude::*};
use prompthub_core::models::{PromptCounts, SearchQuery};
use prompthub_native::locale::LibraryText;

use crate::{
    controls::{action, focus_ref},
    design::Palette,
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

impl Session {
    pub fn collection_count(&self) -> impl IntoElement + use<> {
        let counts = self.context.counts.value;
        text(move || counts.with(|v| count_label(v, |c| Some(c.total))))
            .test_id("library-total")
            .tabular_nums()
    }

    pub fn filters(self: &Rc<Self>, copy: &'static LibraryText, colors: Palette) -> AnyElement {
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
            .child(self.choice(
                Choice::Favorites,
                "filter-favorites",
                words.favorites,
                colors,
            ))
            .child(self.choice(Choice::Recent, "filter-recent", words.recent, colors))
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
        scroll()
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
            Load::Loading => Some(section(copy.folders, colors).child(text("…"))),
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
                    section(copy.folders, colors)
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
            let mut items = section(words.tags, colors);
            if c.tags.is_empty() {
                items = items.child(text(words.no_tags).px_1().text_color(rgb(colors.muted)));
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

    fn named_choice(
        self: &Rc<Self>,
        choice: Choice,
        id: &str,
        label: &str,
        path: &str,
        colors: Palette,
    ) -> View {
        let current = self.clone();
        let selected = choice.clone();
        let selected = computed(move || {
            current.scope_changed.get();
            selected.selected(current.search.borrow().view.query())
        });
        let live = self.clone();
        let counts = self.context.counts.value;
        let amount = if matches!(choice, Choice::Recent) {
            None
        } else {
            let item = choice.clone();
            let favorites = self.context.favorite_count;
            Some(computed(move || {
                if matches!(item, Choice::Favorites)
                    && let Some(n) = favorites.get()
                {
                    return n.to_string().into();
                }
                counts.with(|v| count_label(v, |c| item.count(c)))
            }))
        };
        let label: SharedString = label.to_owned().into();
        let name: SharedString = if path == label.as_str() {
            label.clone()
        } else {
            path.to_owned().into()
        };
        let target = focus_ref();
        view()
            .test_id(id)
            .element_ref(&target)
            .focusable(true)
            .accessible(true)
            .role(AccessibilityRole::Button)
            .label(move || -> SharedString {
                match amount {
                    Some(value) => format!("{name} · {}", value.get()).into(),
                    None => name.clone(),
                }
            })
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                ..Default::default()
            })
            .on_press(move || {
                live.change(choice.change());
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
            .px_1()
            .py_1()
            .rounded(px(8.))
            .style_when(selected, |s| s.bg(rgb(colors.well())))
            .hover(|s| s.bg(rgb(colors.well())))
            .active(|s| s.bg(rgb(colors.control())))
            .focus_visible(|s| {
                s.outline(px(2.))
                    .outline_offset(px(2.))
                    .outline_color(rgb(colors.accent))
            })
            .child(
                text(label)
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .style_when(selected, |s| s.underline()),
            )
            .child(amount.map(|n| text(n).tabular_nums().text_color(rgb(colors.muted))))
    }

    fn chips(self: &Rc<Self>, words: &'static Words, colors: Palette) -> Option<View> {
        self.scope_changed.get();
        let search = self.search.borrow();
        let query = search.view.query();
        if query.folder_id.is_none() && query.tags.is_none() && query.is_favorite.is_none() {
            return None;
        }
        let mut chips = section(words.filters, colors).pb_2();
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
        let target = self.search_field;
        self.change(change);
        after_render(move || target.focus());
    }
}

fn section(label: &str, colors: Palette) -> View {
    view().flex_col().gap_2().pt_1().child(
        text(label.to_owned())
            .px_1()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(colors.muted)),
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
        .focus_visible(|s| {
            s.outline(px(2.))
                .outline_offset(px(2.))
                .outline_color(rgb(colors.accent))
        })
        .child(text(label.to_owned()).flex_1().min_w(px(0.)).truncate())
        .child(text("×").text_color(rgb(colors.accent)))
}
