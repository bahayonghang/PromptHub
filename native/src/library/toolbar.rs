use std::{cell::Cell, rc::Rc};

use nsh_core::{
    LiveRegion,
    element::{Composition, after_render},
    prelude::*,
};
use prompthub_core::models::{PromptPage, SortField, SortOrder, TrashSortField};
use prompthub_native::locale::LibraryText;

use crate::{
    controls::{action, choice_feedback, focus_ref, remember_focus, text_input, track_focus},
    design::Palette,
    workbench::rail::{Icon, tooltip},
};

use super::{Change, Screen, Session, Words};

impl Session {
    pub fn search_box(self: &Rc<Self>, compact: Memo<bool>) -> View {
        remember_focus(self.search_field);
        let theme = self.panel.design;
        let copy = self.surface.copy();
        let display = self.surface.display;
        let startup_loading =
            computed(move || display.with(|screen| matches!(screen, Screen::Loading)));
        let pending = self.pending;
        let pending_slow = self.pending_slow;
        let busy = computed(move || startup_loading.get() || pending.get());
        let composing = self.composing;
        let disabled = move || composing.get() || pending_slow.get() || startup_loading.get();
        let refresh = self.clone();
        let words = Words::for_tag(self.panel.language.get());
        let value = self.clone();
        let input = self.clone();
        let composition = self.clone();
        let blur = self.clone();
        let submit = self.clone();
        let clear = self.clone();
        let empty = self.clone();
        let empty = computed(move || {
            empty.query_changed.get();
            empty.search.borrow().input().is_empty()
        });
        view()
            .min_w(px(0.))
            .flex_1()
            .flex_row()
            .items_center()
            .gap_2()
            .child(
                text_input(words.search, theme)
                    .test_id("search-input")
                    .bg(move || rgb(theme.get().colors.well()))
                    .element_ref(&self.search_field)
                    .placeholder(words.search)
                    .placeholder_color(move || rgb(theme.get().colors.muted))
                    .flex_1()
                    .value(move || {
                        value.query_changed.get();
                        value.search.borrow().input().to_owned()
                    })
                    .on_change(move |text: &str| input.change(Change::Text(text)))
                    .on_composition_change(move |event: &Composition| {
                        if composition.composing.get_untracked() != event.composing {
                            composition.change(Change::Composition(event.composing));
                        }
                    })
                    .on_blur(move || {
                        if blur.composing.get_untracked() {
                            blur.change(Change::Composition(false));
                        }
                    })
                    .on_submit(move |_: &str| {
                        if !submit.composing.get_untracked() {
                            submit.reload(false, None);
                        }
                    }),
            )
            .child(dynamic(move || {
                (!empty.get()).then(|| {
                    let clear = clear.clone();
                    Icon::Close
                        .button(words.clear, theme)
                        .on_press(move || {
                            clear.change(Change::Clear);
                            clear.search_field.focus();
                        })
                        .test_id("search-clear")
                })
            }))
            .child(
                Icon::Refresh
                    .secondary(copy.refresh, copy.refresh_label, compact, theme)
                    .test_id("search-refresh")
                    .disabled(disabled)
                    .accessibility_state(move || AccessibilityState {
                        busy: busy.get(),
                        disabled: disabled(),
                        ..Default::default()
                    })
                    .on_press(move || {
                        if !busy.get_untracked()
                            && !composing.get_untracked()
                            && !refresh.panel.host.covers_content()
                            && !refresh.modal_active()
                        {
                            refresh.refresh(true);
                        }
                    }),
            )
    }

    /// Keep the sort targets mounted while their labels and selection change.
    /// Pressing the current heading reverses its direction.
    pub fn results(self: &Rc<Self>) -> AnyElement {
        let colors = self.panel.design.get().colors;
        let words = Words::for_tag(self.panel.language.get());
        let copy = self.surface.copy();
        let display = self.surface.display;
        let batch = self.organize.batch;
        let previous = Cell::new(false);
        let live_controls = self.clone();
        let controls = computed(move || {
            live_controls.query_changed.get();
            live_controls.scope_changed.get();
            let pending = live_controls.pending.get();
            let filtered = live_controls.filtered();
            let has_trash = live_controls.in_trash()
                && live_controls.trash_count().is_some_and(|count| count > 0);
            let visible = display.with(|screen| match screen {
                Screen::Ready { page, .. } => {
                    !page.items.is_empty() || filtered || has_trash || (pending && previous.get())
                }
                Screen::Loading | Screen::Failed(_) => previous.get(),
            });
            previous.set(visible);
            visible || batch.get()
        });
        let scope = element_ref();
        let scope_focused = track_focus(scope);
        let headings = element_ref();
        let headings_focused = track_focus(headings);
        let pager_prev_focused = track_focus(self.pager_previous);
        let pager_next_focused = track_focus(self.pager_next);
        let live = self.clone();
        let footer = self.clone();
        let width = self.pane_width;
        view()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .on_layout(move |bounds: &Bounds<Points>| width.set(bounds.size.width.0))
            .flex_col()
            .child(dynamic(move || {
                if controls.get() {
                    return Some(
                        view()
                            .flex_col()
                            .flex_shrink_0()
                            .child(live.scope_line(words, colors, scope))
                            .child(live.headings(words, colors).element_ref(&headings)),
                    );
                }
                // A retry through a retained sort can publish zero matches.
                // Do not pull focus back from a user who has already moved on.
                if (headings_focused.get() || scope_focused.get())
                    && !untracked(|| live.modal_active())
                {
                    live.restore_target(live.empty_focus_target());
                }
                None
            }))
            .child(self.batch_toolbar(colors))
            .child(self.surface.rows())
            .child(self.favorite_status(colors))
            .child(dynamic(move || {
                display.with(|screen| {
                    screen.results().map(|page| {
                        footer.pager(
                            words,
                            copy,
                            colors,
                            screen.message(copy, None),
                            page,
                            [pager_prev_focused, pager_next_focused],
                        )
                    })
                })
            }))
            .into_element()
    }

    fn headings(self: &Rc<Self>, words: &'static Words, colors: Palette) -> View {
        let live = self.clone();
        let trash_words = self.trash_words();
        let scale = self.panel.design.get().scale;
        let sort_group = dynamic(move || {
            if live.in_trash_reactive() {
                let trash_live = live.clone();
                let sort = computed(move || {
                    trash_live.scope_changed.get();
                    let search = trash_live.search.borrow();
                    let query = search.trash_query();
                    (
                        query.sort_by.unwrap_or_default(),
                        query.sort_order.unwrap_or_default(),
                    )
                });
                let mut headings = view()
                    .test_id("library-sort")
                    .role(AccessibilityRole::Group)
                    .label(words.sort)
                    .flex_row()
                    .max_w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1();
                for (field, id, short, label) in [
                    (
                        TrashSortField::DeletedAt,
                        "sort-deleted",
                        trash_words.short_deleted,
                        trash_words.deleted_at,
                    ),
                    (
                        TrashSortField::Title,
                        "sort-title",
                        words.title,
                        words.title,
                    ),
                ] {
                    let live = live.clone();
                    let selected = computed(move || sort.get().0 == field);
                    headings = headings.child(
                        view()
                            .test_id(id)
                            .element_ref(&focus_ref())
                            .focusable(true)
                            .accessible(true)
                            .role(AccessibilityRole::Button)
                            .label(move || {
                                if selected.get() {
                                    format!(
                                        "{}: {label} · {}",
                                        words.sort,
                                        words.direction(sort.get().1)
                                    )
                                } else {
                                    format!("{}: {label}", words.sort)
                                }
                            })
                            .accessibility_state(move || AccessibilityState {
                                selected: selected.get(),
                                ..Default::default()
                            })
                            .on_press(move || live.change(Change::TrashSort(field)))
                            .tooltip(tooltip(label, colors))
                            .flex_none()
                            .flex_row()
                            .items_center()
                            .px_2()
                            .py_1()
                            .min_h(px(36.))
                            .justify_center()
                            .rounded(px(6.))
                            .map(|item| choice_feedback(item, colors))
                            .map(|item| {
                                crate::workbench::rail::highlight_horizontal(item, selected, colors)
                            })
                            .child(text(short).text_sm())
                            .child(view().w(px(16. * scale.max(1.))).items_end().child(dynamic(
                                move || {
                                    selected.get().then(|| {
                                        let icon = match sort.get().1 {
                                            SortOrder::Asc => Icon::Ascending,
                                            SortOrder::Desc => Icon::Descending,
                                        };
                                        icon.small(colors.accent)
                                    })
                                },
                            ))),
                    );
                }
                return headings;
            }
            let active_live = live.clone();
            let sort = computed(move || {
                active_live.scope_changed.get();
                let search = active_live.search.borrow();
                let query = search.view.query();
                (
                    query.sort_by.unwrap_or_default(),
                    query.sort_order.unwrap_or_default(),
                )
            });
            let mut headings = view()
                .test_id("library-sort")
                .role(AccessibilityRole::Group)
                .label(words.sort)
                .flex_row()
                .max_w_full()
                .flex_wrap()
                .items_center()
                .gap_1();
            for (field, id, short) in [
                (SortField::UpdatedAt, "sort-updated", words.short_updated),
                (SortField::CreatedAt, "sort-created", words.short_created),
                (SortField::Title, "sort-title", words.title),
                (SortField::UsageCount, "sort-usage", words.short_usage),
            ] {
                let label = words.field(field);
                let live = live.clone();
                let selected = computed(move || sort.get().0 == field);
                headings = headings.child(
                    view()
                        .test_id(id)
                        .element_ref(&focus_ref())
                        .focusable(true)
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || {
                            if selected.get() {
                                format!(
                                    "{}: {label} · {}",
                                    words.sort,
                                    words.direction(sort.get().1)
                                )
                            } else {
                                format!("{}: {label}", words.sort)
                            }
                        })
                        .accessibility_state(move || AccessibilityState {
                            selected: selected.get(),
                            ..Default::default()
                        })
                        .on_press(move || live.change(Change::Sort(field)))
                        .tooltip(tooltip(label, colors))
                        .flex_none()
                        .flex_row()
                        .items_center()
                        .px_2()
                        .py_1()
                        .min_h(px(36.))
                        .justify_center()
                        .rounded(px(6.))
                        .map(|item| choice_feedback(item, colors))
                        .map(|item| {
                            crate::workbench::rail::highlight_horizontal(item, selected, colors)
                        })
                        .child(text(short).text_sm())
                        // Reserve the direction even when inactive. Neither the
                        // clicked target nor its neighbours move on reversal.
                        .child(view().w(px(16. * scale.max(1.))).items_end().child(dynamic(
                            move || {
                                selected.get().then(|| {
                                    let icon = match sort.get().1 {
                                        SortOrder::Asc => Icon::Ascending,
                                        SortOrder::Desc => Icon::Descending,
                                    };
                                    icon.small(colors.accent)
                                })
                            },
                        ))),
                );
            }
            headings
        });
        view()
            .flex_row()
            .flex_wrap()
            .justify_between()
            .items_center()
            .flex_shrink_0()
            .gap_2()
            .pl_3()
            .pr_5()
            .py_1()
            .border_b(px(1.))
            .border_color(rgb(colors.line))
            .child(sort_group)
            .child(
                view()
                    .test_id("library-views")
                    .role(AccessibilityRole::Group)
                    .label(words.views)
                    .flex_grow(1.)
                    .flex_shrink_0()
                    .flex_row()
                    .justify_end()
                    .items_center()
                    .gap_3()
                    .child(self.batch_toggle(colors))
                    .child(view().w(px(1.)).h(px(20.)).bg(rgb(colors.line)))
                    .child(self.layouts(colors)),
            )
    }

    pub(super) fn reset_button(self: &Rc<Self>, words: &'static Words, colors: Palette) -> View {
        let live = self.clone();
        action(words.reset, words.reset, colors, move || {
            let target = live.search_field;
            live.change(Change::Reset);
            after_render(move || target.focus());
        })
        .test_id("search-reset")
    }

    fn pager(
        self: &Rc<Self>,
        words: &'static Words,
        copy: &'static LibraryText,
        colors: Palette,
        message: String,
        page: &PromptPage,
        [pager_prev_focused, pager_next_focused]: [Stored<bool>; 2],
    ) -> View {
        let enlarged = self.panel.design.get().enlarged;
        let footer = view()
            .flex_shrink_0()
            .gap_2()
            .px_5()
            .py_2()
            .border_t(px(1.))
            .border_color(rgb(colors.line));
        let message = SharedString::from(message);
        let pending = self.pending;
        let slow = self.pending_slow;
        let status = computed(move || {
            if slow.get() {
                SharedString::from(copy.loading)
            } else {
                message.clone()
            }
        });
        let summary = text(move || status.get())
            .test_id("search-results")
            .role(AccessibilityRole::Status)
            .label(move || status.get())
            .accessibility_state(move || AccessibilityState {
                busy: pending.get(),
                ..Default::default()
            })
            .accessibility_live_region(|| LiveRegion::Polite)
            .min_w(px(0.))
            .tabular_nums()
            .text_color(rgb(colors.muted));
        let footer = if enlarged {
            // Keep the first action band visible below a wrapped batch bar.
            // Only put the pager on a second line if its labels need it.
            footer
                .flex_row()
                .items_center()
                .justify_between()
                .flex_wrap()
                .child(summary.max_w_full())
        } else {
            footer.flex_row().items_center().child(summary.flex_1())
        };
        let mut buttons = view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap_2();
        let previous = page.offset.checked_sub(page.limit);
        let next = page
            .offset
            .checked_add(page.limit)
            .filter(|_| page.has_more);
        if previous.is_some() || next.is_some() {
            let mut pager = view().flex_row().flex_none().items_center().gap_2();
            for (target, id, arrow, label, button_ref, focused) in [
                (
                    previous,
                    "page-previous",
                    Icon::Previous,
                    words.previous,
                    self.pager_previous,
                    pager_prev_focused,
                ),
                (
                    next,
                    "page-next",
                    Icon::Next,
                    words.next,
                    self.pager_next,
                    pager_next_focused,
                ),
            ] {
                let live = self.clone();
                pager = pager.child(
                    arrow
                        .button(label, colors)
                        .element_ref(&button_ref)
                        .on_press(move || {
                            if !live.pending.get_untracked()
                                && let Some(offset) = target
                            {
                                focused.replace(false);
                                live.change(Change::Page(offset));
                            }
                        })
                        .test_id(id)
                        .disabled(target.is_none())
                        .focusable(target.is_some()),
                );
            }
            buttons = buttons.child(pager);
        } else {
            let had_focus = pager_prev_focused.replace(false) | pager_next_focused.replace(false);
            if had_focus && !untracked(|| self.modal_active()) && self.resume.get().is_none() {
                self.restore_target(self.search_field);
            }
        }
        footer.child(buttons)
    }

    pub(super) fn can_reset(&self) -> bool {
        let search = self.search.borrow();
        if search.in_trash() {
            let query = search.trash_query();
            return self.filtered()
                || query.sort_by.unwrap_or_default() != TrashSortField::DeletedAt
                || query.sort_order.unwrap_or_default() != SortOrder::Desc;
        }
        let query = search.view.query();
        self.filtered()
            || query.sort_by.unwrap_or_default() != SortField::UpdatedAt
            || query.sort_order.unwrap_or_default() != SortOrder::Desc
    }

    pub(super) fn filtered(&self) -> bool {
        let search = self.search.borrow();
        if search.in_trash() {
            return search
                .trash_query()
                .keyword
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty());
        }
        let query = search.view.query();
        query.keyword.is_some()
            || query.folder_id.is_some()
            || query.tags.is_some()
            || query.is_favorite.is_some()
    }
}
