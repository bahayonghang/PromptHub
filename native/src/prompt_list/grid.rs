use super::{ListView, Row, layout::GRID_GUTTER};
use nsh_core::prelude::*;
use prompthub_core::models::PromptType;

impl ListView {
    // The type catalog is already loaded for this library. The search
    // projection never contains a body, and Row drops locked descriptions.
    fn preview(self, row: &Row, include_text_kind: bool) -> Memo<String> {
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
        let show_kind = include_text_kind || row.kind != PromptType::Text;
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
                if custom.is_none() && show_kind {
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

    fn visible_preview(self, row: &Row) -> Memo<String> {
        self.preview(row, false)
    }

    fn accessible_preview(self, row: &Row) -> Memo<String> {
        self.preview(row, true)
    }

    pub(super) fn grid_card(
        self,
        row: &Row,
        body: View,
        frame: View,
        usage: Memo<i64>,
        [favorite, copy]: [View; 2],
    ) -> View {
        let colors = self.design.colors;
        let visible_preview = self.visible_preview(row);
        let accessible_preview = self.accessible_preview(row);
        let title = row.title.clone();
        let reading = view()
            .test_id(&format!("prompt-reading-{}", row.id))
            // A grouped label inside the activatable body is flattened by
            // the adapter. A named Cell keeps its own bounds and full text.
            .role(AccessibilityRole::Cell)
            .accessible(true)
            .label(move || format!("{title} · {}", accessible_preview.get()))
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
                text(move || visible_preview.get())
                    .test_id(&format!("prompt-preview-{}", row.id))
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .number_of_lines(self.geometry.lines.1),
            );
        let count = self.usage_count(row, usage).flex_1().min_w(px(0.));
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
            .child(copy);
        let material = self.session.with(|s| s.panel.host.material);
        let cell = frame
            .flex_1()
            .min_h(px(0.))
            .flex_col()
            .rounded(px(6.))
            .border_1()
            .bg(move || material.get().background(colors.sheet))
            .child(body.child(reading))
            .child(footer);
        view()
            .key(row.id.clone())
            .h(px(self.geometry.height))
            .p(px(GRID_GUTTER / 2.))
            .child(cell)
    }
}
