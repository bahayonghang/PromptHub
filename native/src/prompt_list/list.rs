use super::{ListView, Row};
use crate::workbench::rail::{Icon, tooltip};
use nsh_core::prelude::*;

impl ListView {
    pub(super) fn list_row(
        self,
        main: View,
        row: &Row,
        usage: Memo<i64>,
        chosen: Memo<bool>,
        [favorite, open, copy]: [View; 3],
    ) -> View {
        let colors = self.design.colors;
        let scale = self.design.scale;
        let words = self.words;
        let summary = row.subtitle(words);
        let mut heading = view().flex_row().items_center().gap_1().child(
            text(row.title.clone())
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
                        .child(icon.draw(colors.muted)),
                );
            }
        }
        // The adapter folds labels and groups inside the selectable body.
        // Expose both columns as cells so their names and bounds survive.
        let reading = view()
            .test_id(&format!("prompt-reading-{}", row.id))
            .accessible(true)
            .role(AccessibilityRole::Cell)
            .label(format!("{} · {summary}", row.title))
            .flex_col()
            .max_w(px(640. * scale))
            .child(heading)
            .child(
                text(summary)
                    .test_id(&format!("prompt-summary-{}", row.id))
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .truncate(),
            );
        let count = view()
            .test_id(&format!("prompt-count-{}", row.id))
            .accessible(true)
            .role(AccessibilityRole::Cell)
            .label(move || format!("{}: {}", words.uses, usage.get()))
            .flex_none()
            .w(px(80. * scale))
            .child(
                text(move || words.count(usage.get()))
                    .test_id(&format!("prompt-usage-{}", row.id))
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .text_right()
                    .tabular_nums()
                    .truncate(),
            );
        // Reserve the press edge inside the existing eight-unit inset.
        // It stays visible alongside keyboard focus in monochrome.
        let main = main
            .pr_1()
            .border_r(px(4.))
            .border_color(AdaptiveColor::TRANSPARENT)
            .active(|s| s.border_color(rgb(colors.focus())))
            .child(view().flex_1().min_w(px(0.)).child(reading));
        let cell = view()
            .test_id(&format!("prompt-cell-{}", row.id))
            .role(AccessibilityRole::Group)
            .label(row.title.clone())
            .key(row.id.clone())
            .h(px(self.geometry.height))
            .border_b(px(1.))
            .border_color(rgb(colors.line))
            .hover(|s| {
                s.border_color(rgb(colors.edge()))
                    .style_when(move || !chosen.get(), |s| s.bg(rgb(colors.well())))
            })
            .style_when(chosen, |s| s.bg(rgb(colors.rail)));
        if self.geometry.stacked {
            cell.flex_col().child(main).child(
                view()
                    .flex_row()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .pr(px(16.))
                    .pb_1()
                    .child(count)
                    .child(favorite)
                    .child(open)
                    .child(copy),
            )
        } else {
            cell.flex_row()
                .items_center()
                .gap_2()
                .pr(px(16.))
                .child(main.h_full().child(count))
                .child(favorite)
                .child(open)
                .child(copy)
        }
    }
}
