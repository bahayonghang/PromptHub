use std::rc::Rc;

use nsh_core::{element::after_render, prelude::*};
use prompthub_core::models::{PromptCounts, SearchQuery};
use prompthub_native::locale::LibraryText;

use crate::{
    controls::{action, focus_ref},
    design::Palette,
};

use super::{Change, Load, Session, Words};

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
            .gap_1()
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
            Load::Ready(list) if list.is_empty() => None,
            Load::Ready(list) => {
                let mut items = section(copy.folders, colors);
                for folder in list {
                    items = items.child(self.choice(
                        Choice::Folder(folder.id.clone().into()),
                        &format!("filter-folder-{}", folder.id),
                        &folder.name,
                        colors,
                    ));
                }
                Some(items)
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
            for tag in c.tags.keys() {
                items = items.child(self.choice(
                    Choice::Tag(tag.clone().into()),
                    &format!("filter-tag-{tag}"),
                    tag,
                    colors,
                ));
            }
            Some(items)
        })
    }

    fn choice(self: &Rc<Self>, choice: Choice, id: &str, label: &str, colors: Palette) -> View {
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
        let name = label.clone();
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
            .style_when(selected, |s| s.bg(rgb(colors.sheet)))
            .hover(|s| s.bg(rgb(colors.sheet)))
            .focus_visible(|s| s.outline(px(2.)).outline_color(rgb(colors.accent)))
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
    view().flex_col().gap_1().pt_1().child(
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
        .bg(rgb(colors.sheet))
        .rounded(px(4.))
        .focus_visible(|s| s.outline(px(2.)).outline_color(rgb(colors.accent)))
        .child(text(label.to_owned()).flex_1().min_w(px(0.)).truncate())
        .child(text("×").text_color(rgb(colors.accent)))
}
