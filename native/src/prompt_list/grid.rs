use super::{ListView, Row, layout::GRID_GUTTER};
use nsh_core::prelude::*;

impl ListView {
    // The type catalog is already loaded for this library. The search
    // projection never contains a body, and Row drops locked descriptions.
    fn preview(self, row: &Row) -> Memo<String> {
        let words = self.words;
        let mut fields = Vec::new();
        if row.locked {
            fields.push(words.locked);
        } else if row.private {
            fields.push(words.private);
        }
        if row.pinned {
            fields.push(words.pinned);
        }
        let definition = row.definition.clone();
        let kind = row.kind(words);
        let description = row.description.clone();
        let updated = row.updated.split('T').next().unwrap_or_default().to_owned();
        let tags = row.tags.join(", ");
        computed(move || {
            let mut parts = fields.clone();
            let custom = definition
                .as_ref()
                .and_then(|id| self.session.with(|s| s.type_name(id)));
            if let Some(name) = &custom {
                parts.push(name);
            }
            if let Some(value) = &description {
                parts.push(value);
            } else {
                if custom.is_none() {
                    parts.push(kind);
                }
                parts.push(&updated);
                if !tags.is_empty() {
                    parts.push(&tags);
                }
            }
            parts.join(" · ")
        })
    }

    pub(super) fn grid_card(
        self,
        row: &Row,
        body: View,
        chosen: Memo<bool>,
        usage: Memo<i64>,
        [favorite, open, copy]: [View; 3],
    ) -> View {
        let colors = self.design.colors;
        let words = self.words;
        let preview = self.preview(row);
        let reading = view()
            .test_id(&format!("prompt-reading-{}", row.id))
            // A grouped label inside the activatable body is flattened by
            // the adapter. A named Cell keeps its own bounds and full text.
            .role(AccessibilityRole::Cell)
            .accessible(true)
            .label(move || preview.get())
            .flex_1()
            .min_w(px(0.))
            .flex_col()
            .h_full()
            .pt_2()
            .gap_1()
            .child(
                text(row.title.clone())
                    .test_id(&format!("prompt-title-{}", row.id))
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .number_of_lines(self.geometry.lines.0),
            )
            .child(
                text(move || preview.get())
                    .test_id(&format!("prompt-preview-{}", row.id))
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .number_of_lines(self.geometry.lines.1),
            );
        let count = view()
            .test_id(&format!("prompt-count-{}", row.id))
            .role(AccessibilityRole::Cell)
            .accessible(true)
            .label(move || format!("{}: {}", words.uses, usage.get()))
            .flex_1()
            .min_w(px(0.))
            .child(
                text(move || words.count(usage.get()))
                    .test_id(&format!("prompt-usage-{}", row.id))
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .tabular_nums()
                    .truncate(),
            );
        let footer = view()
            .flex_none()
            .flex_row()
            .items_center()
            .gap_1()
            .pl(px(12.))
            .pr_2()
            .pb_2()
            .child(count)
            .child(favorite)
            .child(open)
            .child(copy);
        // Keep press and hover visible while selected, even when high
        // contrast maps all surface fills to the same color.
        let body = body
            .pr_1()
            .border_r(px(4.))
            .border_color(AdaptiveColor::TRANSPARENT)
            .active(|s| s.border_color(rgb(colors.focus())));
        let cell = view()
            .test_id(&format!("prompt-cell-{}", row.id))
            .role(AccessibilityRole::Group)
            .label(row.title.clone())
            .flex_1()
            .min_h(px(0.))
            .flex_col()
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(colors.line))
            .bg(rgb(colors.sheet))
            .hover(|s| {
                s.border_color(rgb(colors.edge()))
                    .style_when(move || !chosen.get(), |s| s.bg(rgb(colors.well())))
            })
            .style_when(chosen, |s| s.bg(rgb(colors.rail)))
            .child(body.child(reading))
            .child(footer);
        view()
            .key(row.id.clone())
            .h(px(self.geometry.height))
            .p(px(GRID_GUTTER / 2.))
            .child(cell)
    }
}
