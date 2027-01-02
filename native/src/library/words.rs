use prompthub_core::models::{SortField, SortOrder};

crate::catalog!(
    Words,
    "search",
    search,
    clear,
    reset,
    empty,
    no_tags,
    previous,
    next,
    favorites,
    combine_hint,
    tags,
    types,
    filters,
    all_prompts,
    remove,
    sort,
    updated,
    created,
    title,
    usage,
    ascending,
    descending,
    local,
    read_failed,
    short_updated,
    short_created,
    short_usage,
    views,
    agent,
    model,
    unassigned,
    filter_by_agent,
    filter_by_model,
    search_agents,
    search_models,
    no_matching_filters,
    classification_filters,
);

impl Words {
    pub fn field(&self, field: SortField) -> &str {
        match field {
            SortField::UpdatedAt => self.updated,
            SortField::CreatedAt => self.created,
            SortField::Title => self.title,
            SortField::UsageCount => self.usage,
        }
    }

    pub fn direction(&self, direction: SortOrder) -> &str {
        match direction {
            SortOrder::Asc => self.ascending,
            SortOrder::Desc => self.descending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removable_filters_and_sort_choices_are_unambiguous_in_each_locale() {
        for language in prompthub_native::locale::LANGUAGES {
            let words = Words::for_tag(language);
            assert_eq!(words.remove.matches("{{label}}").count(), 1, "{language}");
            assert_eq!(
                words.combine_hint.matches("{{mod}}").count(),
                1,
                "{language}"
            );
            assert_eq!(
                words.combine_hint.matches("{{key}}").count(),
                1,
                "{language}"
            );
            assert_ne!(words.previous, words.next, "{language}");
            assert_ne!(words.ascending, words.descending, "{language}");
            assert_ne!(words.updated, words.created, "{language}");
            assert_ne!(words.agent, words.model, "{language}");
            assert_ne!(words.filter_by_agent, words.filter_by_model, "{language}");
            assert_ne!(words.search_agents, words.search_models, "{language}");
            assert!(!words.unassigned.trim().is_empty(), "{language}");
            assert!(!words.no_matching_filters.trim().is_empty(), "{language}");
            assert!(
                !words.classification_filters.trim().is_empty(),
                "{language}"
            );
        }
    }
}
