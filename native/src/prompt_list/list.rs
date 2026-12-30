use super::{ListView, Row};
use crate::workbench::rail::{Icon, tooltip};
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
        let mut heading = view().flex_row().items_center().gap_1().child(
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
                heading = heading.child(
                    view()
                        .test_id(&format!("prompt-{name}-{}", row.id))
                        .flex_none()
                        .tooltip(tooltip(label, colors))
                        .child(icon.small(colors.muted)),
                );
            }
        }
        // The adapter folds labels and groups inside the selectable body.
        // Expose both columns as cells so their names and bounds survive.
        let reading = view()
            .test_id(&format!("prompt-reading-{}", row.id))
            .accessible(true)
            .role(AccessibilityRole::Cell)
            .label(move || format!("{title} · {}", accessible_subtitle.get()))
            .flex_col()
            .max_w(px(640. * scale))
            .child(heading)
            .child(
                text(move || visible_subtitle.get())
                    .test_id(&format!("prompt-summary-{}", row.id))
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .truncate(),
            );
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
