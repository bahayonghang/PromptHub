//! Reusable Native Glass Classification picker for Target Agents and Target Models.
//!
//! Shared between Active Library single/batch `Set Agents / Models…` dialogs and
//! the Prompt Editor's inline Content strip and Metadata tab so curated presets,
//! live library-used suggestions, custom entry, trim + case-insensitive
//! deduplication, and keyboard/IME safety stay consistent across surfaces.

use std::{
    collections::{BTreeMap, HashSet},
    rc::Rc,
};

use nsh_core::{
    Checked,
    element::{Composition, after_render},
    prelude::*,
};
use prompthub_core::services::classification::{
    TARGET_AGENT_PRESETS, TARGET_MODEL_PRESETS, canonical_agent, canonical_model,
    classification_key, merge_agents, merge_models, normalize_agents, normalize_models,
};

use crate::{
    controls::{action, choice_feedback, focus_ref, text_input},
    design::{Design, Palette},
    workbench::rail::{Icon, tooltip},
};

crate::catalog!(
    ClassificationWords,
    "classification",
    agents_label,
    models_label,
    agent_placeholder,
    model_placeholder,
    add,
    presets,
    library_used,
    none_selected,
    remove_value => valid_value,
    mode_add,
    mode_replace,
    agents_mode,
    models_mode,
    replace_empty_hint,
    add_agent,
    add_model,
    add_tag,
    agent_short,
    model_short,
    tag_short,
    tag_placeholder,
    done,
);

fn valid_value(template: &str) -> bool {
    template.matches("{value}").count() == 1 && template.matches(['{', '}']).count() == 2
}

impl ClassificationWords {
    pub(crate) fn remove_label(&self, value: &str) -> String {
        self.remove_value.replace("{value}", value)
    }
}

/// Dimension managed by a reusable Classification picker instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClassificationDimension {
    Agent,
    Model,
}

impl ClassificationDimension {
    pub(crate) fn presets(self) -> &'static [&'static str] {
        match self {
            Self::Agent => TARGET_AGENT_PRESETS,
            Self::Model => TARGET_MODEL_PRESETS,
        }
    }

    pub(crate) fn canonical(self, raw: &str) -> Option<String> {
        match self {
            Self::Agent => canonical_agent(raw),
            Self::Model => canonical_model(raw),
        }
    }

    pub(crate) fn normalize(self, values: &[String]) -> Vec<String> {
        match self {
            Self::Agent => normalize_agents(values),
            Self::Model => normalize_models(values),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn merge(self, existing: &[String], additions: &[String]) -> Vec<String> {
        match self {
            Self::Agent => merge_agents(existing, additions),
            Self::Model => merge_models(existing, additions),
        }
    }

    pub(crate) fn icon(self) -> Icon {
        match self {
            Self::Agent => Icon::Agent,
            Self::Model => Icon::Model,
        }
    }

    pub(crate) fn title(self, words: &'static ClassificationWords) -> &'static str {
        match self {
            Self::Agent => words.agents_label,
            Self::Model => words.models_label,
        }
    }

    pub(crate) fn placeholder(self, words: &'static ClassificationWords) -> &'static str {
        match self {
            Self::Agent => words.agent_placeholder,
            Self::Model => words.model_placeholder,
        }
    }

    pub(crate) fn mode_label(self, words: &'static ClassificationWords) -> &'static str {
        match self {
            Self::Agent => words.agents_mode,
            Self::Model => words.models_mode,
        }
    }
}

/// Per-dimension mutation mode for batch classification assignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClassificationMode {
    Add,
    Replace,
}

/// Single suggestion chip entry (curated preset or library-used custom value).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SuggestionItem {
    pub label: String,
    pub count: Option<u64>,
}

/// Deduplicated picker suggestions split into curated built-in presets and
/// existing custom values currently used in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SuggestionLists {
    pub presets: Vec<SuggestionItem>,
    pub library_used: Vec<SuggestionItem>,
}

/// Returns true if `candidate` is present in `values` under case-insensitive
/// classification identity.
pub(crate) fn contains_value(values: &[String], candidate: &str) -> bool {
    let key = classification_key(candidate);
    if key.is_empty() {
        return false;
    }
    values
        .iter()
        .any(|existing| classification_key(existing) == key)
}

/// Normalizes `raw` for `dimension` and appends it if non-empty and not already
/// present case-insensitively. Returns true when a new value was inserted.
pub(crate) fn add_value(
    values: &mut Vec<String>,
    raw: &str,
    dimension: ClassificationDimension,
) -> bool {
    let Some(canonical) = dimension.canonical(raw) else {
        return false;
    };
    if contains_value(values, &canonical) {
        return false;
    }
    values.push(canonical);
    true
}

/// Splits custom entry text on ASCII/fullwidth commas, normalizes each value,
/// and appends deduplicated entries. Returns the number of newly added values.
pub(crate) fn add_values_from_input(
    values: &mut Vec<String>,
    raw: &str,
    dimension: ClassificationDimension,
) -> usize {
    let mut added = 0;
    for part in raw.split([',', '，']) {
        if add_value(values, part, dimension) {
            added += 1;
        }
    }
    added
}

/// Removes `target` from `values` case-insensitively. Returns true if removed.
pub(crate) fn remove_value(values: &mut Vec<String>, target: &str) -> bool {
    let key = classification_key(target);
    if key.is_empty() {
        return false;
    }
    let before = values.len();
    values.retain(|existing| classification_key(existing) != key);
    values.len() != before
}

/// Toggles `candidate` in `values` case-insensitively using canonical casing.
/// Returns true if the value is now selected, false if removed.
pub(crate) fn toggle_value(
    values: &mut Vec<String>,
    candidate: &str,
    dimension: ClassificationDimension,
) -> bool {
    if remove_value(values, candidate) {
        false
    } else {
        add_value(values, candidate, dimension)
    }
}

/// Builds curated built-in preset suggestions and additional library-used
/// suggestions (excluding presets already shown) sorted by count descending,
/// then display label ascending.
pub(crate) fn suggestion_items(
    dimension: ClassificationDimension,
    library_counts: Option<&BTreeMap<String, u64>>,
    filter: &str,
) -> SuggestionLists {
    let needle = filter.trim().to_lowercase();
    let mut counts_by_key: BTreeMap<String, (String, u64)> = BTreeMap::new();
    if let Some(counts) = library_counts {
        for (label, &count) in counts {
            if count == 0 {
                continue;
            }
            let Some(canonical) = dimension.canonical(label) else {
                continue;
            };
            let key = classification_key(&canonical);
            counts_by_key
                .entry(key)
                .and_modify(|(_, total)| *total += count)
                .or_insert((canonical, count));
        }
    }

    let mut preset_keys = HashSet::new();
    let mut presets = Vec::new();
    for &preset in dimension.presets() {
        let key = classification_key(preset);
        preset_keys.insert(key.clone());
        if !needle.is_empty() && !key.contains(&needle) {
            continue;
        }
        let count = counts_by_key.get(&key).map(|(_, count)| *count);
        presets.push(SuggestionItem {
            label: preset.to_owned(),
            count,
        });
    }

    let mut library_used: Vec<SuggestionItem> = counts_by_key
        .into_iter()
        .filter(|(key, _)| !preset_keys.contains(key))
        .filter(|(key, _)| needle.is_empty() || key.contains(&needle))
        .map(|(_, (label, count))| SuggestionItem {
            label,
            count: Some(count),
        })
        .collect();
    library_used.sort_by(|a, b| {
        b.count
            .unwrap_or(0)
            .cmp(&a.count.unwrap_or(0))
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
            .then_with(|| a.label.cmp(&b.label))
    });

    SuggestionLists {
        presets,
        library_used,
    }
}

fn composite_rgb(paper: u32, ink: u32, percent: u32) -> u32 {
    let channel = |shift: u32| -> u32 {
        let paper = (paper >> shift) & 255;
        let ink = (ink >> shift) & 255;
        ((paper * (100 - percent) + ink * percent + 50) / 100) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// Low-saturation dual-semantic chip surface tokens `(background, ink, icon)`
/// maintaining WCAG AA (>= 4.5:1) contrast and distinct Agent vs Model tints
/// across Native Glass, non-Native-Glass themes, and high-contrast/monochrome.
pub(crate) fn chip_surface(dimension: ClassificationDimension, colors: Palette) -> (u32, u32, u32) {
    if colors.high_contrast() {
        return (colors.sheet, colors.ink, colors.ink);
    }
    match dimension {
        ClassificationDimension::Agent => {
            if colors.output() != colors.accent {
                (colors.rail, colors.ink, colors.accent)
            } else {
                (
                    composite_rgb(colors.sheet, colors.accent, 14),
                    colors.ink,
                    colors.accent,
                )
            }
        }
        ClassificationDimension::Model => {
            if colors.output() != colors.accent {
                (
                    composite_rgb(colors.sheet, colors.output(), 14),
                    colors.ink,
                    colors.output(),
                )
            } else {
                (colors.well(), colors.ink, colors.ink)
            }
        }
    }
}

/// Neutral recessed segmented-control track matching the Design Atlas editor contract.
pub(crate) fn segmented_track(design: Memo<Design>) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .flex_none()
        .max_w_full()
        .gap_1()
        .p_1()
        .rounded(px(8.))
        .bg(move || {
            let c = design.get().colors;
            rgb(if c.high_contrast() { c.sheet } else { c.well() })
        })
        .border_1()
        .border_color(move || {
            let c = design.get().colors;
            rgb(if c.high_contrast() { c.edge() } else { c.line })
        })
}

/// Single option button inside a Native Glass segmented control (no active underline).
pub(crate) fn segment_button(
    id: impl Into<SharedString>,
    caption: &'static str,
    selected: Memo<bool>,
    disabled: Memo<bool>,
    composing: Signal<bool>,
    design: Memo<Design>,
    press: impl Fn() + 'static,
) -> View {
    let id = id.into();
    view()
        .test_id(&id)
        .element_ref(&focus_ref())
        .accessible(true)
        .focusable(true)
        .role(AccessibilityRole::Button)
        .label(caption)
        .accessibility_state(move || AccessibilityState {
            pressed: Some(if selected.get() {
                Checked::True
            } else {
                Checked::False
            }),
            disabled: disabled.get(),
            ..Default::default()
        })
        .disabled(disabled)
        .on_press(move || {
            if !disabled.get_untracked() && !composing.get_untracked() {
                press();
            }
        })
        .items_center()
        .justify_center()
        .min_h(px(28.))
        .px_3()
        .py_1()
        .rounded(px(6.))
        .bg(move || {
            if selected.get() {
                rgb(design.get().colors.rail).into()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .map(|item| choice_feedback(item, design))
        .border_color(move || {
            let c = design.get().colors;
            if selected.get() && c.high_contrast() {
                rgb(c.focus()).into()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.aria_pressed(|s| s.bg(move || rgb(design.get().colors.rail))))
        .child(
            text(caption)
                .text_sm()
                .max_w_full()
                .text_color(move || rgb(design.get().colors.ink))
                .style_when(selected, |s| s.font_weight(FontWeight::SEMIBOLD)),
        )
}

/// Library usage count map passed to a [`classification_picker`], either as a
/// fixed dialog snapshot or a live reactive memo inside the Prompt Editor.
#[derive(Clone)]
pub(crate) enum LibraryCounts {
    Static(BTreeMap<String, u64>),
    Reactive(Memo<BTreeMap<String, u64>>),
}

/// Configuration for mounting a reusable [`classification_picker`] control.
pub(crate) struct PickerProps {
    pub dimension: ClassificationDimension,
    pub id_prefix: &'static str,
    pub design: Memo<Design>,
    pub language: Memo<&'static str>,
    pub selected: Signal<Vec<String>>,
    pub draft_input: Signal<String>,
    pub mode: Option<Signal<ClassificationMode>>,
    pub library_counts: Option<LibraryCounts>,
    pub disabled: Memo<bool>,
    pub composing: Signal<bool>,
    pub input_ref: ElementRef,
    pub on_change: Option<Rc<dyn Fn()>>,
}

/// Commits any uncommitted text in `draft_input` into `selected` (unless IME
/// composition is active) and clears `draft_input`. Returns count added.
pub(crate) fn commit_draft_input(
    dimension: ClassificationDimension,
    selected: Signal<Vec<String>>,
    draft_input: Signal<String>,
    composing: Signal<bool>,
) -> usize {
    if composing.get_untracked() {
        return 0;
    }
    let raw = draft_input.get_untracked();
    if raw.trim().is_empty() {
        return 0;
    }
    let mut added = 0;
    selected.update(|values| {
        added = add_values_from_input(values, &raw, dimension);
    });
    draft_input.set(String::new());
    added
}

/// Renders a reusable Native Glass Classification picker for either Target Agents
/// or Target Models, supporting curated presets, library-used values, free-form
/// custom entry, removable chips, optional Add/Replace mode switching, and IME
/// composition safety.
pub(crate) fn classification_picker(props: PickerProps) -> View {
    let PickerProps {
        dimension,
        id_prefix,
        design,
        language,
        selected,
        draft_input,
        mode,
        library_counts,
        disabled,
        composing,
        input_ref,
        on_change,
    } = props;

    let words = ClassificationWords::for_tag(language.get_untracked());
    let title = dimension.title(words);
    let placeholder = dimension.placeholder(words);
    let notify = {
        let on_change = on_change.clone();
        Rc::new(move || {
            if let Some(cb) = &on_change {
                cb();
            }
        })
    };

    let commit = {
        let notify = notify.clone();
        Rc::new(move || {
            if disabled.get_untracked() || composing.get_untracked() {
                return;
            }
            let raw = draft_input.get_untracked();
            if raw.trim().is_empty() {
                return;
            }
            selected.update(|values| {
                add_values_from_input(values, &raw, dimension);
            });
            draft_input.set(String::new());
            notify();
        })
    };

    let mut header = view()
        .min_w(px(0.))
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(dynamic(move || {
                    dimension.icon().small(design.get().colors.muted)
                }))
                .child(
                    text(title)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_sm()
                        .text_color(move || rgb(design.get().colors.ink)),
                ),
        );

    if let Some(mode_signal) = mode {
        let add_selected = computed(move || mode_signal.get() == ClassificationMode::Add);
        let replace_selected = computed(move || mode_signal.get() == ClassificationMode::Replace);
        let notify_add = notify.clone();
        let notify_replace = notify.clone();
        let switcher = segmented_track(design)
            .test_id(&format!("{id_prefix}-mode"))
            .accessible(true)
            .role(AccessibilityRole::Group)
            .label(dimension.mode_label(words))
            .child(segment_button(
                format!("{id_prefix}-mode-add"),
                words.mode_add,
                add_selected,
                disabled,
                composing,
                design,
                move || {
                    mode_signal.set(ClassificationMode::Add);
                    notify_add();
                },
            ))
            .child(segment_button(
                format!("{id_prefix}-mode-replace"),
                words.mode_replace,
                replace_selected,
                disabled,
                composing,
                design,
                move || {
                    mode_signal.set(ClassificationMode::Replace);
                    notify_replace();
                },
            ));
        header = header.child(switcher);
    }

    let selected_chips = {
        let notify = notify.clone();
        dynamic(move || {
            let values = selected.get();
            if values.is_empty() {
                let empty_copy = if mode.is_some_and(|m| m.get() == ClassificationMode::Replace) {
                    words.replace_empty_hint
                } else {
                    words.none_selected
                };
                return view()
                    .test_id(&format!("{id_prefix}-selected"))
                    .min_w(px(0.))
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        text(empty_copy)
                            .text_xs()
                            .text_color(move || rgb(design.get().colors.muted)),
                    );
            }
            let mut row = view()
                .test_id(&format!("{id_prefix}-selected"))
                .min_w(px(0.))
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1();
            for value in values {
                let remove_target = value.clone();
                let remove_label = words.remove_label(&value);
                let notify = notify.clone();
                let chip = view()
                    .key(format!("chip-{value}"))
                    .test_id(&format!("{id_prefix}-chip-{value}"))
                    .element_ref(&focus_ref())
                    .accessible(true)
                    .focusable(true)
                    .role(AccessibilityRole::Button)
                    .label(remove_label.clone())
                    .tooltip(tooltip(remove_label, design))
                    .disabled(disabled)
                    .on_press(move || {
                        if disabled.get_untracked() || composing.get_untracked() {
                            return;
                        }
                        selected.update(|items| {
                            remove_value(items, &remove_target);
                        });
                        notify();
                        after_render(move || input_ref.focus());
                    })
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .min_h(px(28.))
                    .rounded(px(6.))
                    .bg(move || {
                        let (bg, _, _) = chip_surface(dimension, design.get().colors);
                        rgb(bg)
                    })
                    .border_1()
                    .border_color(move || {
                        let c = design.get().colors;
                        rgb(if c.high_contrast() { c.edge() } else { c.line })
                    })
                    .focus_visible(|s| {
                        s.outline(px(2.))
                            .outline_offset(px(2.))
                            .outline_color(move || rgb(design.get().colors.focus()))
                    })
                    .child(dynamic(move || {
                        let (_, _, icon_ink) = chip_surface(dimension, design.get().colors);
                        dimension.icon().small(icon_ink)
                    }))
                    .child(text(value.clone()).text_xs().text_color(move || {
                        let (_, ink, _) = chip_surface(dimension, design.get().colors);
                        rgb(ink)
                    }))
                    .child(dynamic(move || {
                        Icon::Close.small(design.get().colors.muted)
                    }));
                row = row.child(chip);
            }
            row
        })
    };

    let commit_enter = commit.clone();
    let commit_button = commit.clone();
    let notify_type = notify.clone();
    let input_empty = computed(move || draft_input.with(|raw| raw.trim().is_empty()));
    let add_disabled = computed(move || disabled.get() || composing.get() || input_empty.get());

    let entry_row = view()
        .min_w(px(0.))
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            text_input(placeholder, design)
                .test_id(&format!("{id_prefix}-input"))
                .element_ref(&input_ref)
                .flex_1()
                .min_w(px(120.))
                .placeholder(placeholder)
                .placeholder_color(move || rgb(design.get().colors.muted))
                .value(draft_input)
                .readonly(disabled)
                .on_change(move |raw: &str| {
                    draft_input.set(raw.to_owned());
                    notify_type();
                })
                .on_composition_change(move |event: &Composition| {
                    composing.set(event.composing);
                })
                .on_blur(move || composing.set(false))
                .on_submit(move |_: &str| commit_enter()),
        )
        .child(
            action(words.add, words.add, design, move || commit_button())
                .test_id(&format!("{id_prefix}-add"))
                .disabled(add_disabled)
                .disabled_style(|s| s.bg(move || rgb(design.get().colors.well()))),
        );

    let make_suggestion_pill = Rc::new({
        let notify = notify.clone();
        move |item: SuggestionItem, group_tag: &'static str| {
            let label = item.label.clone();
            let check_label = item.label.clone();
            let toggle_label = item.label.clone();
            let is_selected = computed(move || selected.with(|v| contains_value(v, &check_label)));
            let caption = match item.count {
                Some(count) if group_tag == "used" => format!("{} · {count}", item.label),
                _ => item.label.clone(),
            };
            let accessible_label = match item.count {
                Some(count) => format!("{} · {count}", item.label),
                None => item.label.clone(),
            };
            let notify = notify.clone();
            view()
                .key(format!("{group_tag}-{label}"))
                .test_id(&format!("{id_prefix}-{group_tag}-{label}"))
                .element_ref(&focus_ref())
                .accessible(true)
                .focusable(true)
                .role(AccessibilityRole::Button)
                .label(accessible_label)
                .accessibility_state(move || AccessibilityState {
                    pressed: Some(if is_selected.get() {
                        Checked::True
                    } else {
                        Checked::False
                    }),
                    disabled: disabled.get(),
                    ..Default::default()
                })
                .disabled(disabled)
                .on_press(move || {
                    if disabled.get_untracked() || composing.get_untracked() {
                        return;
                    }
                    selected.update(|items| {
                        toggle_value(items, &toggle_label, dimension);
                    });
                    notify();
                })
                .flex_none()
                .flex_row()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .min_h(px(28.))
                .rounded(px(6.))
                .bg(move || {
                    let c = design.get().colors;
                    if is_selected.get() {
                        let (bg, _, _) = chip_surface(dimension, c);
                        rgb(bg)
                    } else if c.high_contrast() {
                        rgb(c.sheet)
                    } else {
                        rgb(c.well())
                    }
                })
                .map(|node| choice_feedback(node, design))
                .border_color(move || {
                    let c = design.get().colors;
                    if is_selected.get() {
                        rgb(if c.high_contrast() {
                            c.focus()
                        } else {
                            c.edge()
                        })
                    } else if c.high_contrast() {
                        rgb(c.edge())
                    } else {
                        rgb(c.line)
                    }
                })
                .child(dynamic(move || {
                    is_selected
                        .get()
                        .then(|| Icon::Check.small(design.get().colors.accent))
                }))
                .child(
                    text(caption)
                        .text_xs()
                        .tabular_nums()
                        .text_color(move || rgb(design.get().colors.ink))
                        .style_when(is_selected, |s| s.font_weight(FontWeight::SEMIBOLD)),
                )
        }
    });

    let suggestions_view = dynamic(move || {
        let suggestions = match &library_counts {
            Some(LibraryCounts::Static(counts)) => suggestion_items(dimension, Some(counts), ""),
            Some(LibraryCounts::Reactive(memo)) => {
                memo.with(|counts| suggestion_items(dimension, Some(counts), ""))
            }
            None => suggestion_items(dimension, None, ""),
        };

        let mut presets_row = view()
            .test_id(&format!("{id_prefix}-presets"))
            .min_w(px(0.))
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_1();
        for item in suggestions.presets {
            presets_row = presets_row.child(make_suggestion_pill(item, "preset"));
        }

        let mut groups = view().min_w(px(0.)).flex_col().gap_2().child(
            view()
                .min_w(px(0.))
                .flex_col()
                .gap_1()
                .child(
                    text(words.presets)
                        .text_xs()
                        .text_color(move || rgb(design.get().colors.muted)),
                )
                .child(presets_row),
        );

        if !suggestions.library_used.is_empty() {
            let mut used_row = view()
                .test_id(&format!("{id_prefix}-library"))
                .min_w(px(0.))
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1();
            for item in suggestions.library_used {
                used_row = used_row.child(make_suggestion_pill(item, "used"));
            }
            groups = groups.child(
                view()
                    .min_w(px(0.))
                    .flex_col()
                    .gap_1()
                    .child(
                        text(words.library_used)
                            .text_xs()
                            .text_color(move || rgb(design.get().colors.muted)),
                    )
                    .child(used_row),
            );
        }
        groups
    });

    view()
        .test_id(&format!("{id_prefix}-picker"))
        .min_w(px(0.))
        .max_w_full()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded(px(8.))
        .border_1()
        .border_color(move || {
            let c = design.get().colors;
            rgb(if c.high_contrast() { c.edge() } else { c.line })
        })
        .bg(move || rgb(design.get().colors.sheet))
        .child(header)
        .child(selected_chips)
        .child(entry_row)
        .child(suggestions_view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prompthub_core::models::Settings;

    fn relative_luminance(rgb: u32) -> f64 {
        let channel = |shift: u32| -> f64 {
            let v = ((rgb >> shift) & 255) as f64 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    fn contrast_ratio(a: u32, b: u32) -> f64 {
        let l1 = relative_luminance(a);
        let l2 = relative_luminance(b);
        let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn add_toggle_and_remove_dedup_case_insensitively_and_apply_preset_casing() {
        let mut agents = Vec::new();
        assert_eq!(
            add_values_from_input(
                &mut agents,
                "  claude code , CODEX,  , MyCustomBot, mycustombot ",
                ClassificationDimension::Agent,
            ),
            3
        );
        assert_eq!(agents, vec!["Claude Code", "Codex", "MyCustomBot"]);

        assert!(!add_value(
            &mut agents,
            "CLAUDE CODE",
            ClassificationDimension::Agent
        ));
        assert!(!toggle_value(
            &mut agents,
            "codex",
            ClassificationDimension::Agent
        ));
        assert_eq!(agents, vec!["Claude Code", "MyCustomBot"]);
        assert!(toggle_value(
            &mut agents,
            "cursor",
            ClassificationDimension::Agent
        ));
        assert_eq!(agents, vec!["Claude Code", "MyCustomBot", "Cursor"]);
        assert!(remove_value(&mut agents, "MYCUSTOMBOT"));
        assert_eq!(agents, vec!["Claude Code", "Cursor"]);
    }

    #[test]
    fn suggestions_expose_all_curated_presets_and_deduped_sorted_library_used_values() {
        let counts = BTreeMap::from([
            ("codex".to_string(), 4),
            ("ZetaAgent".to_string(), 2),
            ("AlphaAgent".to_string(), 5),
            ("BetaAgent".to_string(), 2),
            ("ZeroAgent".to_string(), 0),
        ]);
        let lists = suggestion_items(ClassificationDimension::Agent, Some(&counts), "");
        let preset_labels: Vec<&str> = lists.presets.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(preset_labels, TARGET_AGENT_PRESETS);
        let codex = lists.presets.iter().find(|i| i.label == "Codex").unwrap();
        assert_eq!(codex.count, Some(4));

        let used: Vec<(&str, Option<u64>)> = lists
            .library_used
            .iter()
            .map(|i| (i.label.as_str(), i.count))
            .collect();
        assert_eq!(
            used,
            vec![
                ("AlphaAgent", Some(5)),
                ("BetaAgent", Some(2)),
                ("ZetaAgent", Some(2)),
            ]
        );

        let model_lists = suggestion_items(ClassificationDimension::Model, None, "");
        let model_labels: Vec<&str> = model_lists
            .presets
            .iter()
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(model_labels, TARGET_MODEL_PRESETS);
        assert!(model_lists.library_used.is_empty());
    }

    #[test]
    fn chip_surfaces_meet_wcag_aa_and_distinguish_agent_from_model_across_themes() {
        use crate::design::Appearance;

        for family in ["airy-glass", "prompthub", "claude", "catppuccin"] {
            for mode in ["light", "dark"] {
                let settings = Settings {
                    theme: mode.into(),
                    theme_family: Some(family.into()),
                    ..Default::default()
                };
                let palette = Appearance::from_settings(&settings).palette(mode == "dark");
                let (agent_bg, agent_ink, _) =
                    chip_surface(ClassificationDimension::Agent, palette);
                let (model_bg, model_ink, _) =
                    chip_surface(ClassificationDimension::Model, palette);
                assert!(
                    contrast_ratio(agent_bg, agent_ink) >= 4.5,
                    "{family}/{mode} agent contrast"
                );
                assert!(
                    contrast_ratio(model_bg, model_ink) >= 4.5,
                    "{family}/{mode} model contrast"
                );
                assert_ne!(
                    agent_bg, model_bg,
                    "{family}/{mode} agent and model backgrounds must differ"
                );
            }
        }
        for (sheet, ink) in [(0xffffff, 0x000000), (0x000000, 0xffffff)] {
            let hc = Palette {
                sheet,
                rail: sheet,
                ink,
                muted: ink,
                accent: ink,
                line: ink,
            };
            let (agent_bg, agent_ink, _) = chip_surface(ClassificationDimension::Agent, hc);
            let (model_bg, model_ink, _) = chip_surface(ClassificationDimension::Model, hc);
            assert!(contrast_ratio(agent_bg, agent_ink) >= 4.5);
            assert!(contrast_ratio(model_bg, model_ink) >= 4.5);
        }
    }

    #[test]
    fn remove_label_substitutes_value_in_all_locales() {
        for tag in prompthub_native::locale::LANGUAGES {
            let words = ClassificationWords::for_tag(tag);
            let rendered = words.remove_label("Codex");
            assert!(rendered.contains("Codex"), "{tag}: {rendered}");
            assert!(!rendered.contains("{value}"), "{tag}: {rendered}");
        }
    }
}
