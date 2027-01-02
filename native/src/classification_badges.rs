//! Dual-semantic Classification Badges for Target Agents and Target Models.
//! Shared across List rows, Grid cards, Trash read-only details, locked private
//! Info dialogs, and the Prompt Editor inline Classification strip.

use nsh_core::prelude::*;

use crate::{
    controls::focus_ref,
    design::{BadgeColors, Colors, Palette},
    workbench::rail::{self, Icon},
};

crate::catalog!(
    BadgeWords,
    "badges",
    agent_label,
    model_label,
    agents_label,
    models_label,
    classification_label,
    overflow_label => valid_overflow,
);

fn valid_overflow(template: &str) -> bool {
    template.matches(['{', '}']).count() == 2 && template.contains("{n}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BadgeKind {
    Agent,
    Model,
}

impl BadgeKind {
    pub(crate) fn icon(self) -> Icon {
        match self {
            Self::Agent => Icon::Agent,
            Self::Model => Icon::Model,
        }
    }

    pub(crate) fn colors(self, palette: Palette) -> BadgeColors {
        match self {
            Self::Agent => palette.agent_badge(),
            Self::Model => palette.model_badge(),
        }
    }

    fn id_segment(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Model => "model",
        }
    }
}

impl BadgeWords {
    pub(crate) fn prefix(&self, kind: BadgeKind) -> &'static str {
        match kind {
            BadgeKind::Agent => self.agent_label,
            BadgeKind::Model => self.model_label,
        }
    }

    pub(crate) fn group_prefix(&self, kind: BadgeKind, count: usize) -> &'static str {
        match (kind, count) {
            (BadgeKind::Agent, 1) => self.agent_label,
            (BadgeKind::Agent, _) => self.agents_label,
            (BadgeKind::Model, 1) => self.model_label,
            (BadgeKind::Model, _) => self.models_label,
        }
    }

    pub(crate) fn badge_label(&self, kind: BadgeKind, value: &str) -> String {
        format!("{}: {value}", self.prefix(kind))
    }

    pub(crate) fn overflow(&self, count: usize) -> String {
        self.overflow_label.replace("{n}", &count.to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BadgeSelection<'a> {
    pub items: Vec<(BadgeKind, &'a str)>,
    pub overflow: usize,
}

impl BadgeSelection<'_> {
    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty() && self.overflow == 0
    }
}

/// List view displays at most 1 Target Agent + 1 Target Model + a `+N` overflow badge.
pub(crate) fn select_list_badges<'a>(
    agents: &'a [String],
    models: &'a [String],
) -> BadgeSelection<'a> {
    let mut items = Vec::with_capacity(2);
    if let Some(first) = agents.first() {
        items.push((BadgeKind::Agent, first.as_str()));
    }
    if let Some(first) = models.first() {
        items.push((BadgeKind::Model, first.as_str()));
    }
    let total = agents.len() + models.len();
    BadgeSelection {
        overflow: total.saturating_sub(items.len()),
        items,
    }
}

/// Grid view displays up to 2 balanced badges (1 Agent + 1 Model when both are
/// present, or up to 2 of the single present kind) plus a `+N` overflow badge.
pub(crate) fn select_grid_badges<'a>(
    agents: &'a [String],
    models: &'a [String],
) -> BadgeSelection<'a> {
    let mut items = Vec::with_capacity(2);
    if !agents.is_empty() && !models.is_empty() {
        items.push((BadgeKind::Agent, agents[0].as_str()));
        items.push((BadgeKind::Model, models[0].as_str()));
    } else if !agents.is_empty() {
        for value in agents.iter().take(2) {
            items.push((BadgeKind::Agent, value.as_str()));
        }
    } else {
        for value in models.iter().take(2) {
            items.push((BadgeKind::Model, value.as_str()));
        }
    }
    let total = agents.len() + models.len();
    BadgeSelection {
        overflow: total.saturating_sub(items.len()),
        items,
    }
}

/// Full localized classification summary covering all assigned Target Agents
/// and Target Models for tooltips and `prompt-reading-<id>` accessible names.
pub(crate) fn summary_text(
    agents: &[String],
    models: &[String],
    words: &BadgeWords,
) -> Option<String> {
    let mut parts = Vec::with_capacity(2);
    if !agents.is_empty() {
        parts.push(format!(
            "{}: {}",
            words.group_prefix(BadgeKind::Agent, agents.len()),
            agents.join(", ")
        ));
    }
    if !models.is_empty() {
        parts.push(format!(
            "{}: {}",
            words.group_prefix(BadgeKind::Model, models.len()),
            models.join(", ")
        ));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Single read-only Classification Badge bound to semantic palette roles,
/// static Kubai Line icons, NORMAL text weight, and high-contrast border fallback.
pub(crate) fn badge_pill(
    kind: BadgeKind,
    value: impl Into<SharedString>,
    theme: impl Colors,
    words: &'static BadgeWords,
    max_width: Option<f32>,
    tooltip_text: Option<SharedString>,
) -> View {
    let value = value.into();
    let accessible = SharedString::from(words.badge_label(kind, value.as_ref()));
    let tip = tooltip_text.unwrap_or_else(|| accessible.clone());
    let mut pill = view()
        .accessible(true)
        .focusable(false)
        .role(AccessibilityRole::Text)
        .label(accessible)
        .tooltip(rail::tooltip(tip, theme))
        .flex_none()
        .flex_row()
        .items_center()
        .gap_1()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(4.))
        .border_1()
        .bg(move || kind.colors(theme.colors()).bg())
        .border_color(move || rgb(kind.colors(theme.colors()).border))
        .child(dynamic(move || {
            kind.icon().badge(kind.colors(theme.colors()).ink)
        }))
        .child(
            text(value)
                .text_xs()
                .font_weight(FontWeight::NORMAL)
                .min_w(px(0.))
                .truncate()
                .text_color(move || rgb(kind.colors(theme.colors()).ink)),
        );
    if let Some(limit) = max_width {
        pill = pill.max_w(px(limit));
    }
    pill
}

/// Neutral `+N` overflow badge with a hover/focus tooltip and accessible name
/// covering all assigned Target Agents and Target Models.
pub(crate) fn overflow_pill(
    count: usize,
    full_summary: SharedString,
    theme: impl Colors,
    words: &'static BadgeWords,
) -> View {
    let detail = SharedString::from(format!("{} · {full_summary}", words.overflow(count)));
    view()
        .accessible(true)
        .focusable(false)
        .role(AccessibilityRole::Text)
        .label(detail.clone())
        .tooltip(rail::tooltip(detail, theme))
        .flex_none()
        .flex_row()
        .items_center()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(4.))
        .border_1()
        .bg(move || theme.colors().overflow_badge().bg())
        .border_color(move || rgb(theme.colors().overflow_badge().border))
        .child(
            text(format!("+{count}"))
                .text_xs()
                .font_weight(FontWeight::NORMAL)
                .tabular_nums()
                .text_color(move || rgb(theme.colors().overflow_badge().ink)),
        )
}

/// Compact non-wrapping Classification Badge strip for List rows and Grid cards.
pub(crate) fn compact_strip(
    prompt_id: &str,
    selection: &BadgeSelection<'_>,
    full_summary: SharedString,
    theme: impl Colors,
    words: &'static BadgeWords,
    badge_max_w: f32,
) -> View {
    let mut strip = view()
        .test_id(&format!("prompt-badges-{prompt_id}"))
        .flex_none()
        .max_w_full()
        .flex_row()
        .items_center()
        .gap_1()
        .tooltip(rail::tooltip(full_summary.clone(), theme));
    let mut agent_index = 0usize;
    let mut model_index = 0usize;
    for &(kind, value) in &selection.items {
        let idx = match kind {
            BadgeKind::Agent => {
                let current = agent_index;
                agent_index += 1;
                current
            }
            BadgeKind::Model => {
                let current = model_index;
                model_index += 1;
                current
            }
        };
        let badge_id = format!("prompt-badge-{}-{idx}-{prompt_id}", kind.id_segment());
        strip = strip.child(
            badge_pill(
                kind,
                value.to_owned(),
                theme,
                words,
                Some(badge_max_w),
                Some(full_summary.clone()),
            )
            .min_w(px(0.))
            .flex_shrink(1.)
            .test_id(&badge_id),
        );
    }
    if selection.overflow > 0 {
        strip = strip.child(
            overflow_pill(selection.overflow, full_summary, theme, words)
                .test_id(&format!("prompt-badge-overflow-{prompt_id}")),
        );
    }
    strip
}

/// Full wrapping Classification Badge group for Trash read-only detail dialogs
/// and locked private Info dialogs (all assigned Agents and Models, no folding).
pub(crate) fn full_group(
    test_id: &str,
    agents: &[String],
    models: &[String],
    theme: impl Colors,
    words: &'static BadgeWords,
) -> Option<View> {
    let summary = summary_text(agents, models, words)?;
    let mut row = view()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Group)
        .label(summary)
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1();
    for (i, agent) in agents.iter().enumerate() {
        row = row.child(
            badge_pill(BadgeKind::Agent, agent.clone(), theme, words, None, None)
                .test_id(&format!("{test_id}-agent-{i}")),
        );
    }
    for (i, model) in models.iter().enumerate() {
        row = row.child(
            badge_pill(BadgeKind::Model, model.clone(), theme, words, None, None)
                .test_id(&format!("{test_id}-model-{i}")),
        );
    }
    Some(row)
}

/// Reusable removable Classification Badge for the Prompt Editor inline strip.
#[allow(clippy::too_many_arguments)]
pub(crate) fn removable_badge(
    kind: BadgeKind,
    value: impl Into<SharedString>,
    remove_prefix: &str,
    chip_test_id: &str,
    remove_test_id: &str,
    disabled: Memo<bool>,
    theme: impl Colors,
    words: &'static BadgeWords,
    on_remove: impl Fn() + 'static,
) -> View {
    let value = value.into();
    let accessible = SharedString::from(words.badge_label(kind, value.as_ref()));
    let remove_name = SharedString::from(format!("{remove_prefix}: {value}"));
    view()
        .test_id(chip_test_id)
        .flex_none()
        .flex_row()
        .items_center()
        .max_w_full()
        .gap_1()
        .pl(px(6.))
        .pr(px(2.))
        .py(px(1.))
        .rounded(px(4.))
        .border_1()
        .bg(move || kind.colors(theme.colors()).bg())
        .border_color(move || rgb(kind.colors(theme.colors()).border))
        .child(dynamic(move || {
            kind.icon().badge(kind.colors(theme.colors()).ink)
        }))
        .child(
            text(value)
                .accessible(true)
                .role(AccessibilityRole::Text)
                .label(accessible)
                .text_xs()
                .font_weight(FontWeight::NORMAL)
                .min_w(px(0.))
                .truncate()
                .text_color(move || rgb(kind.colors(theme.colors()).ink)),
        )
        .child(
            view()
                .test_id(remove_test_id)
                .element_ref(&focus_ref())
                .accessible(true)
                .focusable(true)
                .role(AccessibilityRole::Button)
                .label(remove_name.clone())
                .tooltip(rail::tooltip(remove_name, theme))
                .disabled(disabled)
                .size(px(20.))
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .focus_visible(move |s| {
                    s.outline(px(2.))
                        .outline_offset(px(1.))
                        .outline_color(rgb(theme.colors().focus()))
                })
                .on_press(move || {
                    if !disabled.get_untracked() {
                        on_remove();
                    }
                })
                .child(dynamic(move || {
                    Icon::Close.badge(kind.colors(theme.colors()).ink)
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vecs(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn list_selection_caps_at_one_agent_one_model_plus_overflow() {
        let empty = select_list_badges(&[], &[]);
        assert!(empty.is_empty());

        let agents = vecs(&["Claude Code", "Codex", "Cursor"]);
        let models = vecs(&["GPT-5.4", "Claude Opus 4.6"]);

        assert_eq!(
            select_list_badges(&agents, &[]),
            BadgeSelection {
                items: vec![(BadgeKind::Agent, "Claude Code")],
                overflow: 2,
            }
        );
        assert_eq!(
            select_list_badges(&[], &models),
            BadgeSelection {
                items: vec![(BadgeKind::Model, "GPT-5.4")],
                overflow: 1,
            }
        );
        assert_eq!(
            select_list_badges(&agents, &models),
            BadgeSelection {
                items: vec![
                    (BadgeKind::Agent, "Claude Code"),
                    (BadgeKind::Model, "GPT-5.4"),
                ],
                overflow: 3,
            }
        );
        let one_each_a = vecs(&["Codex"]);
        let one_each_m = vecs(&["GPT-5.4"]);
        assert_eq!(
            select_list_badges(&one_each_a, &one_each_m),
            BadgeSelection {
                items: vec![(BadgeKind::Agent, "Codex"), (BadgeKind::Model, "GPT-5.4"),],
                overflow: 0,
            }
        );
    }

    #[test]
    fn grid_selection_balances_both_dimensions_up_to_two_badges_plus_overflow() {
        let agents = vecs(&["Claude Code", "Codex", "Cursor"]);
        let models = vecs(&["GPT-5.4", "Claude Opus 4.6"]);

        assert_eq!(
            select_grid_badges(&agents, &[]),
            BadgeSelection {
                items: vec![
                    (BadgeKind::Agent, "Claude Code"),
                    (BadgeKind::Agent, "Codex"),
                ],
                overflow: 1,
            }
        );
        assert_eq!(
            select_grid_badges(&[], &models),
            BadgeSelection {
                items: vec![
                    (BadgeKind::Model, "GPT-5.4"),
                    (BadgeKind::Model, "Claude Opus 4.6"),
                ],
                overflow: 0,
            }
        );
        assert_eq!(
            select_grid_badges(&agents, &models),
            BadgeSelection {
                items: vec![
                    (BadgeKind::Agent, "Claude Code"),
                    (BadgeKind::Model, "GPT-5.4"),
                ],
                overflow: 3,
            }
        );
    }

    #[test]
    fn summary_text_localizes_all_agents_and_models_across_seven_locales() {
        let agents = vecs(&["Claude Code", "Codex"]);
        let models = vecs(&["GPT-5.4"]);
        let en = BadgeWords::for_tag("en");
        assert_eq!(summary_text(&[], &[], en), None);
        assert_eq!(
            summary_text(&agents, &models, en).as_deref(),
            Some("Target Agents: Claude Code, Codex · Target Model: GPT-5.4")
        );
        assert_eq!(
            en.badge_label(BadgeKind::Agent, "Codex"),
            "Target Agent: Codex"
        );
        assert_eq!(
            en.badge_label(BadgeKind::Model, "GPT-5.4"),
            "Target Model: GPT-5.4"
        );
        assert_eq!(en.overflow(3), "3 more classification badges");

        for tag in prompthub_native::locale::LANGUAGES {
            let words = BadgeWords::for_tag(tag);
            let text = summary_text(&agents, &models, words).expect("non-empty summary");
            assert!(
                text.contains("Claude Code") && text.contains("Codex"),
                "{tag}: {text}"
            );
            assert!(text.contains("GPT-5.4"), "{tag}: {text}");
            assert!(text.contains(words.agents_label), "{tag}: {text}");
            assert!(text.contains(words.model_label), "{tag}: {text}");
            assert!(words.overflow(2).contains('2'), "{tag}");
        }
    }
}
