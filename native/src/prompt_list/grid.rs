use super::{ListView, Row, layout::GRID_GUTTER};
use crate::classification_badges;
use nsh_core::prelude::*;
use prompthub_core::models::PromptType;

impl ListView {
    // The type catalog is already loaded for this library. The search
    // projection never contains a body, and Row drops locked descriptions.
    fn preview(self, row: &Row, include_text_kind: bool) -> Memo<String> {
        let words = self.words;
        let mut fields = Vec::new();
        if row.locked {
            fields.push(words.locked.to_owned());
        } else if row.private {
            fields.push(words.private.to_owned());
        }
        if row.pinned {
            fields.push(words.pinned.to_owned());
        }
        if self.in_trash
            && let Some(date) = row.deleted_date()
        {
            let trash_words = self.session.with(|s| s.trash_words());
            fields.push(format!("{}: {date}", trash_words.short_deleted));
        }
        let definition = row.definition.clone();
        let kind = row.kind(words);
        let show_kind = include_text_kind || row.kind != PromptType::Text;
        let description = row.description.clone();
        let updated = row.updated.split('T').next().unwrap_or_default().to_owned();
        let tags = row.tags.join(", ");
        computed(move || {
            let mut parts: Vec<String> = fields.clone();
            let custom = definition
                .as_ref()
                .and_then(|id| self.session.with(|s| s.type_name(id)));
            if let Some(name) = &custom {
                parts.push(name.clone());
            }
            if let Some(value) = &description {
                parts.push(value.to_string());
            } else {
                if custom.is_none() && show_kind {
                    parts.push(kind.to_owned());
                }
                parts.push(updated.clone());
                if !tags.is_empty() {
                    parts.push(tags.clone());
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
        actions: Option<[View; 2]>,
    ) -> View {
        let colors = self.design.colors;
        let visible_preview = self.visible_preview(row);
        let accessible_preview = self.accessible_preview(row);
        let title = row.title.clone();
        let badge_selection = classification_badges::select_grid_badges(&row.agents, &row.models);
        let badge_summary =
            classification_badges::summary_text(&row.agents, &row.models, self.badge_words);
        let reading_badges = badge_summary.clone();
        let mut reading = view()
            .test_id(&format!("prompt-reading-{}", row.id))
            // A grouped label inside the activatable body is flattened by
            // the adapter. A named Cell keeps its own bounds and full text.
            .role(AccessibilityRole::Cell)
            .accessible(true)
            .label(move || match &reading_badges {
                Some(badges) => format!("{title} · {} · {badges}", accessible_preview.get()),
                None => format!("{title} · {}", accessible_preview.get()),
            })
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
            );
        if !badge_selection.is_empty()
            && let Some(summary) = badge_summary
        {
            reading = reading.child(classification_badges::compact_strip(
                row.id.as_str(),
                &badge_selection,
                SharedString::from(summary),
                colors,
                self.badge_words,
                88. * self.design.scale,
            ));
        }
        let reading = reading.child(
            text(move || visible_preview.get())
                .test_id(&format!("prompt-preview-{}", row.id))
                .text_sm()
                .text_color(rgb(colors.muted))
                .number_of_lines(self.geometry.lines.1),
        );
        let count = self.usage_count(row, usage).flex_1().min_w(px(0.));
        let mut footer = view()
            .flex_none()
            .flex_row()
            .items_center()
            .gap_1()
            .pl(px(12.))
            .pr_2()
            .pb_2()
            .child(count);
        if let Some([favorite, copy]) = actions {
            footer = footer.child(favorite).child(copy);
        }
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
