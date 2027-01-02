use super::{ListView, Row};
use crate::{
    classification_badges,
    workbench::rail::{Icon, tooltip},
};
use nsh_core::prelude::*;

impl ListView {
    pub(super) fn list_row(
        self,
        main: View,
        row: &Row,
        usage: Memo<i64>,
        frame: View,
        actions: Option<[View; 2]>,
    ) -> View {
        let colors = self.design.colors;
        let scale = self.design.scale;
        let words = self.words;
        let trash_words = self.session.with(|s| s.trash_words());
        let in_trash = self.in_trash;
        let row_visible = row.clone();
        let row_accessible = row.clone();
        let visible_subtitle = computed(move || {
            let custom = row_visible
                .definition
                .as_deref()
                .and_then(|id| self.session.with(|s| s.type_name(id)));
            let base = row_visible.visible_subtitle(words, custom.as_deref());
            if in_trash && let Some(date) = row_visible.deleted_date() {
                if base.is_empty() {
                    format!("{}: {date}", trash_words.short_deleted)
                } else {
                    format!("{}: {date} · {base}", trash_words.short_deleted)
                }
            } else {
                base
            }
        });
        let accessible_subtitle = computed(move || {
            let custom = row_accessible
                .definition
                .as_deref()
                .and_then(|id| self.session.with(|s| s.type_name(id)));
            let base = row_accessible.accessible_subtitle(words, custom.as_deref());
            if in_trash && let Some(date) = row_accessible.deleted_date() {
                if base.is_empty() {
                    format!("{}: {date}", trash_words.short_deleted)
                } else {
                    format!("{}: {date} · {base}", trash_words.short_deleted)
                }
            } else {
                base
            }
        });
        let title = row.title.clone();
        let badge_summary =
            classification_badges::summary_text(&row.agents, &row.models, self.badge_words);
        let has_badges = badge_summary.is_some();
        let badges_on_summary = self.badges_on_summary;
        let heading: AnyElement = if has_badges {
            let row_id = row.id.clone();
            let title = title.clone();
            let agents = row.agents.clone();
            let models = row.models.clone();
            let summary_text = badge_summary.clone().unwrap_or_default();
            let locked = row.locked;
            let private = row.private;
            let pinned = row.pinned;
            let badge_words = self.badge_words;
            dynamic(move || {
                let inline = !badges_on_summary.get();
                let mut row_head = view()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .min_w(px(0.))
                    .child(
                        text(title.clone())
                            .test_id(&format!("prompt-heading-{row_id}"))
                            .min_w(px(0.))
                            .map(|t| {
                                if inline {
                                    t.flex_shrink(1.)
                                } else {
                                    t.flex_1()
                                }
                            })
                            .truncate()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD),
                    );
                for (shown, name, label, icon) in [
                    (locked, "locked", words.locked, Icon::Locked),
                    (private && !locked, "private", words.private, Icon::Private),
                    (pinned, "pinned", words.pinned, Icon::Pinned),
                ] {
                    if shown {
                        row_head = row_head.child(
                            view()
                                .test_id(&format!("prompt-{name}-{row_id}"))
                                .flex_none()
                                .tooltip(tooltip(label, colors))
                                .child(icon.small(colors.muted)),
                        );
                    }
                }
                if inline {
                    let selection = classification_badges::select_list_badges(&agents, &models);
                    row_head = row_head.child(classification_badges::compact_strip(
                        row_id.as_str(),
                        &selection,
                        SharedString::from(summary_text.clone()),
                        colors,
                        badge_words,
                        112. * scale,
                    ));
                }
                row_head
            })
            .into_element()
        } else {
            let mut row_head = view().flex_row().items_center().gap_1().child(
                text(title.clone())
                    .test_id(&format!("prompt-heading-{}", row.id))
                    .min_w(px(0.))
                    .flex_1()
                    .truncate()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD),
            );
            // A long title can consume its own line, never the status marks.
            for (shown, name, label, icon) in [
                (row.locked, "locked", words.locked, Icon::Locked),
                (
                    row.private && !row.locked,
                    "private",
                    words.private,
                    Icon::Private,
                ),
                (row.pinned, "pinned", words.pinned, Icon::Pinned),
            ] {
                if shown {
                    row_head = row_head.child(
                        view()
                            .test_id(&format!("prompt-{name}-{}", row.id))
                            .flex_none()
                            .tooltip(tooltip(label, colors))
                            .child(icon.small(colors.muted)),
                    );
                }
            }
            row_head.into_element()
        };
        let summary_line: AnyElement = if has_badges {
            let row_id = row.id.clone();
            let agents = row.agents.clone();
            let models = row.models.clone();
            let summary_text = badge_summary.clone().unwrap_or_default();
            let badge_words = self.badge_words;
            dynamic(move || {
                let on_summary = badges_on_summary.get();
                let summary_text_view = text(move || visible_subtitle.get())
                    .test_id(&format!("prompt-summary-{row_id}"))
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .min_w(px(0.))
                    .truncate();
                if on_summary {
                    let selection = classification_badges::select_list_badges(&agents, &models);
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .min_w(px(0.))
                        .child(classification_badges::compact_strip(
                            row_id.as_str(),
                            &selection,
                            SharedString::from(summary_text.clone()),
                            colors,
                            badge_words,
                            96. * scale,
                        ))
                        .child(summary_text_view.flex_1())
                        .into_element()
                } else {
                    summary_text_view.into_element()
                }
            })
            .into_element()
        } else {
            text(move || visible_subtitle.get())
                .test_id(&format!("prompt-summary-{}", row.id))
                .text_sm()
                .text_color(rgb(colors.muted))
                .truncate()
                .into_element()
        };
        let reading_badges = badge_summary;
        // The adapter folds labels and groups inside the selectable body.
        // Expose both columns as cells so their names and bounds survive.
        let reading = view()
            .test_id(&format!("prompt-reading-{}", row.id))
            .accessible(true)
            .role(AccessibilityRole::Cell)
            .label(move || match &reading_badges {
                Some(badges) => format!("{title} · {} · {badges}", accessible_subtitle.get()),
                None => format!("{title} · {}", accessible_subtitle.get()),
            })
            .flex_col()
            .min_w(px(0.))
            .max_w(px(640. * scale))
            .child(heading)
            .child(summary_line);
        let count = self.usage_count(row, usage).flex_none().w(px(80. * scale));
        let main = main.child(view().flex_1().min_w(px(0.)).child(reading));
        let cell = frame
            .key(row.id.clone())
            .h(px(self.geometry.height))
            .border_b(px(1.));
        if self.geometry.stacked {
            let mut footer = view()
                .flex_row()
                .flex_none()
                .items_center()
                .justify_end()
                .gap_2()
                .pr(px(20.))
                .pb_1()
                .child(count);
            if let Some([favorite, copy]) = actions {
                footer = footer.child(favorite).child(copy);
            }
            cell.flex_col().child(main).child(footer)
        } else {
            let mut line = cell
                .flex_row()
                .items_center()
                .gap_2()
                .pr(px(20.))
                .child(main.h_full().child(count));
            if let Some([favorite, copy]) = actions {
                line = line.child(favorite).child(copy);
            }
            line
        }
    }
}
