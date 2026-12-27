use std::{cell::Cell, rc::Rc};

use nsh_core::{
    LiveRegion,
    element::{Composition, after_render},
    prelude::*,
};
use prompthub_core::models::{SortField, SortOrder};
use prompthub_native::locale::LibraryText;

use crate::{
    controls::{action, focus_ref, quiet, text_input},
    design::Palette,
};

use super::{Change, Screen, Session, Words};

impl Session {
    pub fn search_box(self: &Rc<Self>) -> View {
        let theme = self.panel.design;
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
            empty.search.borrow().view.query().keyword.is_none()
        });
        view()
            .min_w(px(0.))
            .flex_1()
            .flex_row()
            .items_center()
            .gap_1()
            .child(
                text_input(words.search, theme)
                    .test_id("search-input")
                    .element_ref(&self.search_field)
                    .placeholder(words.search)
                    .placeholder_color(move || rgb(theme.get().colors.muted))
                    .flex_1()
                    .value(move || {
                        value.query_changed.get();
                        value
                            .search
                            .borrow()
                            .view
                            .query()
                            .keyword
                            .clone()
                            .unwrap_or_default()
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
                    quiet("×", words.clear, theme, move || {
                        clear.change(Change::Clear);
                        clear.search_field.focus();
                    })
                    .test_id("search-clear")
                })
            }))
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
        let controls = computed(move || {
            let visible = display.with(|screen| match screen {
                Screen::Ready { page, .. } => !page.items.is_empty(),
                Screen::Loading => previous.get(),
                Screen::Failed(_) => false,
            });
            previous.set(visible);
            visible || batch.get()
        });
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
                controls.get().then(|| live.headings(words, colors))
            }))
            .child(self.batch_toolbar(colors))
            .child(self.surface.rows())
            .child(self.favorite_status(colors))
            .child(dynamic(move || {
                display.with(|screen| match screen {
                    Screen::Ready { page, .. } if !page.items.is_empty() => {
                        Some(footer.pager(copy, words, colors, screen))
                    }
                    _ => None,
                })
            }))
            .child(self.organization_dialog(colors))
            .into_element()
    }

    fn headings(self: &Rc<Self>, words: &'static Words, colors: Palette) -> View {
        let live = self.clone();
        let sort = computed(move || {
            live.scope_changed.get();
            let search = live.search.borrow();
            let query = search.view.query();
            (
                query.sort_by.unwrap_or_default(),
                query.sort_order.unwrap_or_default(),
            )
        });
        let mut headings = view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .flex_shrink_0()
            .gap_1()
            .px_3()
            .py_1()
            .border_b(px(1.))
            .border_color(rgb(colors.line));
        for (field, id) in [
            (SortField::UpdatedAt, "sort-updated"),
            (SortField::CreatedAt, "sort-created"),
            (SortField::Title, "sort-title"),
            (SortField::UsageCount, "sort-usage"),
        ] {
            let label = words.field(field);
            let live = self.clone();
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
                    .px_2()
                    .py_2()
                    .rounded(px(12.))
                    .hover(|s| s.bg(rgb(colors.well())))
                    .active(|s| s.bg(rgb(colors.control())))
                    .focus_visible(|s| s.outline(px(2.)).outline_color(rgb(colors.accent)))
                    .style_when(selected, |s| s.bg(rgb(colors.rail)))
                    .child(
                        text(move || -> SharedString {
                            if !selected.get() {
                                return label.into();
                            }
                            let arrow = if sort.get().1 == SortOrder::Asc {
                                "↑"
                            } else {
                                "↓"
                            };
                            format!("{label} {arrow}").into()
                        })
                        .style_when(selected, |s| s.font_weight(FontWeight::SEMIBOLD)),
                    ),
            );
        }
        headings
            .child(view().flex_1())
            .child(self.batch_toggle(colors))
            .child(self.layouts(colors))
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
        copy: &'static LibraryText,
        words: &'static Words,
        colors: Palette,
        screen: &Screen,
    ) -> View {
        let display = self.surface.display;
        let enlarged = self.panel.design.get().enlarged;
        let footer = view()
            .flex_shrink_0()
            .gap_2()
            .px_5()
            .py_2()
            .border_t(px(1.))
            .border_color(rgb(colors.line));
        let mut message = screen.message(copy, None);
        if matches!(
            screen,
            Screen::Ready {
                refreshed: true,
                ..
            }
        ) {
            message.push_str(" · ");
            message.push_str(copy.refreshed);
        }
        let summary = text(message)
            .test_id("search-results")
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
        if self.can_reset() {
            buttons = buttons.child(self.reset_button(words, colors));
        }
        for (forward, id, arrow, label) in [
            (false, "page-previous", "←", words.previous),
            (true, "page-next", "→", words.next),
        ] {
            let live = self.clone();
            let target = computed(move || {
                display.with(|screen| match screen {
                    Screen::Ready { page, .. } if forward && page.has_more => {
                        page.offset.checked_add(page.limit)
                    }
                    Screen::Ready { page, .. } if !forward => page.offset.checked_sub(page.limit),
                    _ => None,
                })
            });
            buttons = buttons.child(
                quiet(arrow, label, colors, move || {
                    if let Some(offset) = target.get_untracked() {
                        live.change(Change::Page(offset));
                    }
                })
                .test_id(id)
                .disabled(move || target.get().is_none())
                .disabled_style(|s| s.opacity(0.5))
                .focusable(move || target.get().is_some()),
            );
        }
        footer.child(buttons)
    }

    fn can_reset(&self) -> bool {
        let search = self.search.borrow();
        let query = search.view.query();
        self.filtered()
            || query.sort_by.unwrap_or_default() != SortField::UpdatedAt
            || query.sort_order.unwrap_or_default() != SortOrder::Desc
    }

    pub(super) fn filtered(&self) -> bool {
        let search = self.search.borrow();
        let query = search.view.query();
        query.keyword.is_some()
            || query.folder_id.is_some()
            || query.tags.is_some()
            || query.is_favorite.is_some()
    }
}
