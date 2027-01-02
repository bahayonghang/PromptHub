//! Shared Target Agent and Target Model presets, normalization, merging, and
//! live count aggregation.
//!
//! All write, query, revision, batch, portable import, and helper paths share
//! these rules so classification display casing and deduplication never drift:
//! trim leading/trailing whitespace, drop empty entries, deduplicate
//! case-insensitively, and prefer built-in preset casing when matched (otherwise
//! preserve first-seen display casing).

use std::collections::{BTreeMap, HashMap, HashSet};

/// Curated Target Agent presets offered as quick suggestions in editor and
/// batch pickers (never injected as zero-count options in the Library Filter Bar).
pub const TARGET_AGENT_PRESETS: &[&str] = &[
    "Claude Code",
    "Codex",
    "Cursor",
    "Antigravity",
    "Windsurf",
    "GitHub Copilot",
    "OpenCode",
    "General",
];

/// Curated Target Model presets offered as quick suggestions in editor and
/// batch pickers (never injected as zero-count options in the Library Filter Bar).
pub const TARGET_MODEL_PRESETS: &[&str] = &[
    "GPT-5.4",
    "GPT-5.3 Codex",
    "Claude Opus 4.6",
    "Claude Sonnet 4.6",
    "Gemini 2.5 Pro",
    "Gemini 2.5 Flash",
    "DeepSeek R1",
    "DeepSeek V3",
];

/// Case-insensitive identity key for a classification value.
pub fn classification_key(raw: &str) -> String {
    raw.trim().to_lowercase()
}

/// Normalizes a single value against a preset table: trims whitespace, drops
/// empty entries, and applies canonical preset casing when matched.
pub fn canonical_value(raw: &str, presets: &[&str]) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key = trimmed.to_lowercase();
    for preset in presets {
        if preset.to_lowercase() == key {
            return Some((*preset).to_owned());
        }
    }
    Some(trimmed.to_owned())
}

/// Normalizes a single Target Agent value.
pub fn canonical_agent(raw: &str) -> Option<String> {
    canonical_value(raw, TARGET_AGENT_PRESETS)
}

/// Normalizes a single Target Model value.
pub fn canonical_model(raw: &str) -> Option<String> {
    canonical_value(raw, TARGET_MODEL_PRESETS)
}

/// Trims whitespace, drops empty entries, deduplicates case-insensitively, and
/// preserves canonical display casing (built-in preset casing when matched,
/// otherwise first-seen display casing).
pub fn normalize_classification<S: AsRef<str>>(values: &[S], presets: &[&str]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in values {
        let Some(display) = canonical_value(raw.as_ref(), presets) else {
            continue;
        };
        if seen.insert(display.to_lowercase()) {
            out.push(display);
        }
    }
    out
}

/// Normalizes a list of Target Agents using [`TARGET_AGENT_PRESETS`].
pub fn normalize_agents<S: AsRef<str>>(values: &[S]) -> Vec<String> {
    normalize_classification(values, TARGET_AGENT_PRESETS)
}

/// Normalizes a list of Target Models using [`TARGET_MODEL_PRESETS`].
pub fn normalize_models<S: AsRef<str>>(values: &[S]) -> Vec<String> {
    normalize_classification(values, TARGET_MODEL_PRESETS)
}

/// Merges additive classification entries onto existing values while preserving
/// existing first-seen custom casing and upgrading matched presets.
pub fn merge_classification<S: AsRef<str>, T: AsRef<str>>(
    existing: &[S],
    additions: &[T],
    presets: &[&str],
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in existing
        .iter()
        .map(AsRef::as_ref)
        .chain(additions.iter().map(AsRef::as_ref))
    {
        let Some(display) = canonical_value(raw, presets) else {
            continue;
        };
        if seen.insert(display.to_lowercase()) {
            out.push(display);
        }
    }
    out
}

/// Merges additive Target Agents onto existing values.
pub fn merge_agents<S: AsRef<str>, T: AsRef<str>>(existing: &[S], additions: &[T]) -> Vec<String> {
    merge_classification(existing, additions, TARGET_AGENT_PRESETS)
}

/// Merges additive Target Models onto existing values.
pub fn merge_models<S: AsRef<str>, T: AsRef<str>>(existing: &[S], additions: &[T]) -> Vec<String> {
    merge_classification(existing, additions, TARGET_MODEL_PRESETS)
}

/// Aggregates case-insensitive per-prompt frequency counts and unassigned totals
/// from an ordered iterator of prompt value lists. Never injects zero-count presets.
pub fn aggregate_classification_counts<I>(rows: I, presets: &[&str]) -> (BTreeMap<String, u64>, u64)
where
    I: IntoIterator<Item = Vec<String>>,
{
    let mut display_by_key: HashMap<String, String> = HashMap::new();
    let mut counts_by_key: HashMap<String, u64> = HashMap::new();
    let mut unassigned = 0u64;

    for row in rows {
        let normalized = normalize_classification(&row, presets);
        if normalized.is_empty() {
            unassigned += 1;
            continue;
        }
        for display in normalized {
            let key = display.to_lowercase();
            display_by_key.entry(key.clone()).or_insert(display);
            *counts_by_key.entry(key).or_insert(0) += 1;
        }
    }

    let counts = counts_by_key
        .into_iter()
        .map(|(key, count)| (display_by_key.remove(&key).unwrap_or(key), count))
        .collect();
    (counts, unassigned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_tables_match_spec_order_and_casing() {
        assert_eq!(
            TARGET_AGENT_PRESETS,
            &[
                "Claude Code",
                "Codex",
                "Cursor",
                "Antigravity",
                "Windsurf",
                "GitHub Copilot",
                "OpenCode",
                "General",
            ]
        );
        assert_eq!(
            TARGET_MODEL_PRESETS,
            &[
                "GPT-5.4",
                "GPT-5.3 Codex",
                "Claude Opus 4.6",
                "Claude Sonnet 4.6",
                "Gemini 2.5 Pro",
                "Gemini 2.5 Flash",
                "DeepSeek R1",
                "DeepSeek V3",
            ]
        );
    }

    #[test]
    fn normalize_agents_trims_drops_empty_dedups_and_prefers_preset_casing() {
        let input = vec![
            "  claude code  ",
            "",
            "   \t\n ",
            "CLAUDE CODE",
            "github copilot",
            "MyCustomAgent",
            "mycustomagent",
            "  OPENCODE",
            "mycustomagent ",
        ];
        assert_eq!(
            normalize_agents(&input),
            vec!["Claude Code", "GitHub Copilot", "MyCustomAgent", "OpenCode"]
        );
    }

    #[test]
    fn normalize_models_prefers_preset_casing_and_preserves_first_seen_custom_casing() {
        let input = vec![
            " gpt-5.4 ",
            "GPT-5.3 CODEX",
            "deepseek r1",
            "Local-Qwen3",
            "local-qwen3",
            "gpt-5.4",
            "claude sonnet 4.6",
        ];
        assert_eq!(
            normalize_models(&input),
            vec![
                "GPT-5.4",
                "GPT-5.3 Codex",
                "DeepSeek R1",
                "Local-Qwen3",
                "Claude Sonnet 4.6",
            ]
        );
    }

    #[test]
    fn merge_preserves_existing_custom_casing_and_avoids_case_duplicates() {
        let existing = vec!["CustomBot".to_string(), "codex".to_string()];
        let additions = vec![
            "custombot".to_string(),
            "CURSOR".to_string(),
            " ".to_string(),
        ];
        assert_eq!(
            merge_agents(&existing, &additions),
            vec!["CustomBot", "Codex", "Cursor"]
        );
    }

    #[test]
    fn aggregate_counts_merges_case_insensitively_counts_unassigned_and_skips_zero_presets() {
        let rows = vec![
            vec!["codex".into(), "CODEX".into(), "MyAgent".into()],
            vec!["Codex".into(), "myagent".into()],
            vec![],
            vec!["   ".into()],
            vec!["cursor".into()],
        ];
        let (counts, unassigned) = aggregate_classification_counts(rows, TARGET_AGENT_PRESETS);
        assert_eq!(unassigned, 2);
        assert_eq!(
            counts,
            BTreeMap::from([
                ("Codex".to_string(), 2),
                ("Cursor".to_string(), 1),
                ("MyAgent".to_string(), 2),
            ])
        );
        assert!(!counts.contains_key("Windsurf"));
    }
}
