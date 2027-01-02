use super::*;
use prompthub_core::{
    models::{PromptType, Variable},
    services::{classification::classification_key, reference::extract_tokens},
};
use std::{collections::HashSet, fmt::Write};

// Preserve line endings and never split a codepoint. Strip only complete,
// identical lines at the edges, so even a single long line stays readable.
fn changed_lines<'a>(mut left: &'a str, mut right: &'a str) -> (&'a str, &'a str) {
    while let (Some((a, rest_a)), Some((b, rest_b))) =
        (left.split_once('\n'), right.split_once('\n'))
    {
        if a != b {
            break;
        }
        (left, right) = (rest_a, rest_b);
    }
    while let (Some((rest_a, a)), Some((rest_b, b))) =
        (left.rsplit_once('\n'), right.rsplit_once('\n'))
    {
        if a != b {
            break;
        }
        (left, right) = (rest_a, rest_b);
    }
    (left, right)
}

fn references(r: &PromptVersion) -> Vec<String> {
    r.system_prompt
        .iter()
        .chain([&r.user_prompt])
        .chain(r.messages.iter().map(|m| &m.content))
        .flat_map(|body| extract_tokens(body))
        .collect()
}

/// Computes a set-aware added/removed summary for normalized classification
/// dimensions (`agents` and `models`), preserving order and falling back to
/// full before/after lists if only ordering or casing changed.
fn diff_classification(
    before: &[String],
    after: &[String],
) -> Option<(Option<String>, Option<String>)> {
    if before == after {
        return None;
    }
    let before_keys: HashSet<String> = before.iter().map(|s| classification_key(s)).collect();
    let after_keys: HashSet<String> = after.iter().map(|s| classification_key(s)).collect();
    let removed: Vec<&str> = before
        .iter()
        .filter(|s| !after_keys.contains(&classification_key(s)))
        .map(String::as_str)
        .collect();
    let added: Vec<&str> = after
        .iter()
        .filter(|s| !before_keys.contains(&classification_key(s)))
        .map(String::as_str)
        .collect();
    if removed.is_empty() && added.is_empty() {
        return Some((
            (!before.is_empty()).then(|| before.join(", ")),
            (!after.is_empty()).then(|| after.join(", ")),
        ));
    }
    Some((
        (!removed.is_empty()).then(|| removed.join(", ")),
        (!added.is_empty()).then(|| added.join(", ")),
    ))
}

pub(super) fn changes(
    form: Form,
    h: &'static HistoryWords,
    before: Option<&PromptVersion>,
    after: &PromptVersion,
) -> View {
    let l = form.l;
    let w = form.w;
    let kind = |kind| match kind {
        PromptType::Text => l.text_mode,
        PromptType::Image => l.image,
        PromptType::Video => l.video,
    };
    let boolean = |flag| if flag { h.yes } else { h.no };
    let mut fields = Vec::new();
    let mut field = |name: &str, old: Option<&str>, new: Option<&str>| {
        if old == new {
            return;
        }
        let mut block = row().items_start().gap_3();
        let (old, new) = match (old, new) {
            (Some(a), Some(b)) => {
                let (a, b) = changed_lines(a, b);
                (Some(a), Some(b))
            }
            _ => (old, new),
        };
        for (id, change, value) in [("removed", h.removed, old), ("added", h.added, new)] {
            if let Some(value) = value {
                let value = if value.is_empty() { "\"\"" } else { value };
                let detail = SharedString::from(format!("{change} · {name}\n{value}"));
                let keys = [Key::PageUp, Key::PageDown, Key::Home, Key::End];
                block = block.child(
                    form.lane()
                        .test_id(&format!("history-{id}-{}", fields.len()))
                        .rounded(px(6.))
                        .bg(move || rgb(form.design.get().colors.well()))
                        .p_3()
                        .accessible(true)
                        .role(AccessibilityRole::Text)
                        .label(detail.clone())
                        .element_ref(&focus_ref())
                        .focusable(true)
                        .focus_visible(|s| {
                            s.outline(px(2.))
                                .outline_offset(px(2.))
                                .outline_color(move || rgb(form.design.get().colors.focus()))
                        })
                        .capture_keys(KeyCapture::keys(keys.into_iter().map(|key| Keystroke {
                            key,
                            modifiers: Default::default(),
                        })))
                        .on_key_down(move |event: &KeyEvent| {
                            if !event.default_prevented || event.is_composing || !form.live() {
                                return;
                            }
                            let next = match event.key.as_str() {
                                "PageUp" => (form.offset.get() - 160.).max(0.),
                                "PageDown" => form.offset.get() + 160.,
                                "Home" => 0.,
                                "End" => return form.scroll.scroll_to_end(false),
                                _ => return,
                            };
                            form.scroll.scroll_to(point(px(0.), px(next)), false);
                        })
                        .child(text(detail).max_w_full().font_family(CODE_FONT)),
                );
            }
        }
        fields.push(block);
    };
    field(
        w.title,
        before.map(|r| r.title.as_str()),
        Some(&after.title),
    );
    field(
        w.description,
        before.and_then(|r| r.description.as_deref()),
        after.description.as_deref(),
    );
    field(
        w.system,
        before.and_then(|r| r.system_prompt.as_deref()),
        after.system_prompt.as_deref(),
    );
    field(
        w.body,
        before.map(|r| r.user_prompt.as_str()),
        Some(&after.user_prompt),
    );
    let old_messages = before.map_or(&[][..], |r| r.messages.as_slice());
    let message = |m: &PromptMessage| {
        let role = match m.role.as_str() {
            "system" => l.system_role,
            "user" => l.user_role,
            "assistant" => l.assistant,
            role => role,
        };
        format!("{role}: {}", m.content)
    };
    for i in 0..old_messages.len().max(after.messages.len()) {
        let (a, b) = (old_messages.get(i), after.messages.get(i));
        if a != b {
            field(
                &format!("{} {}", h.message, i + 1),
                a.map(message).as_deref(),
                b.map(message).as_deref(),
            );
        }
    }
    let variable = |v: &Variable| {
        let mut details = format!(
            "{{{{{}}}}} · {} · {}: {}",
            v.name,
            v.r#type,
            l.required,
            boolean(v.required)
        );
        for (name, value) in [(l.label, &v.label), (l.default_value, &v.default_value)] {
            if let Some(value) = value {
                let _ = write!(details, " · {name}: {value}");
            }
        }
        if let Some(options) = &v.options {
            let _ = write!(details, " · {}: {}", l.options, options.join(" / "));
        }
        details
    };
    let old_vars = before.map_or(&[][..], |r| r.variables.as_slice());
    for i in 0..old_vars.len().max(after.variables.len()) {
        let (a, b) = (old_vars.get(i), after.variables.get(i));
        if a != b {
            field(
                &format!("{} {}", l.variables, i + 1),
                a.map(variable).as_deref(),
                b.map(variable).as_deref(),
            );
        }
    }
    // Classification dimensions: show exact added and removed Target Agents and
    // Target Models cleanly without spurious index-shift noise.
    for (name, old, new) in [
        (
            form.classification.agents_label,
            before.map_or(&[][..], |r| r.agents.as_slice()),
            after.agents.as_slice(),
        ),
        (
            form.classification.models_label,
            before.map_or(&[][..], |r| r.models.as_slice()),
            after.models.as_slice(),
        ),
    ] {
        if let Some((removed, added)) = diff_classification(old, new) {
            field(name, removed.as_deref(), added.as_deref());
        }
    }
    // Ordered list-valued fields.
    let old_refs = before.map(references).unwrap_or_default();
    let new_refs = references(after);
    for (name, old, new) in [
        (l.references, &old_refs[..], &new_refs),
        (l.tags, before.map_or(&[][..], |r| &r.tags), &after.tags),
        (
            l.image,
            before.map_or(&[][..], |r| &r.images),
            &after.images,
        ),
        (
            l.video,
            before.map_or(&[][..], |r| &r.videos),
            &after.videos,
        ),
    ] {
        for i in 0..old.len().max(new.len()) {
            if old.get(i) != new.get(i) {
                field(
                    &format!("{name} {}", i + 1),
                    old.get(i).map(String::as_str),
                    new.get(i).map(String::as_str),
                );
            }
        }
    }
    field(
        l.kind,
        before.map(|r| kind(r.prompt_type)),
        Some(kind(after.prompt_type)),
    );
    let custom = |r: &PromptVersion| {
        r.type_definition_id
            .as_ref()
            .map(|id| match &r.type_definition {
                Some(t) => format!("{} · {}: {} · {id}", t.name, l.base, kind(t.base_kind)),
                None => id.clone(),
            })
    };
    field(
        h.custom,
        before.and_then(custom).as_deref(),
        custom(after).as_deref(),
    );
    field(
        l.folder,
        before.and_then(|r| r.folder_id.as_deref()),
        after.folder_id.as_deref(),
    );
    field(
        l.source,
        before.and_then(|r| r.source.as_deref()),
        after.source.as_deref(),
    );
    field(
        l.notes,
        before.and_then(|r| r.notes.as_deref()),
        after.notes.as_deref(),
    );
    field(
        h.response,
        before.and_then(|r| r.ai_response.as_deref()),
        after.ai_response.as_deref(),
    );
    field(
        w.private,
        before.map(|r| boolean(r.is_private)),
        Some(boolean(after.is_private)),
    );
    field(
        l.pin,
        before.map(|r| boolean(r.is_pinned)),
        Some(boolean(after.is_pinned)),
    );
    field(
        l.favorite,
        before.map(|r| boolean(r.is_favorite)),
        Some(boolean(after.is_favorite)),
    );
    if fields.is_empty() {
        return view()
            .min_w(px(0.))
            .flex_col()
            .child(form.muted_note(h.same));
    }
    let mut diff_list = view()
        .test_id("history-diff")
        .min_w(px(0.))
        .flex_col()
        .gap_3();
    for (i, field) in fields.into_iter().enumerate() {
        if i > 0 {
            diff_list = diff_list.child(form.divider());
        }
        diff_list = diff_list.child(field);
    }
    diff_list
}
