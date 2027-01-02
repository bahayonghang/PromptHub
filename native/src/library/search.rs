use prompthub_core::{
    commands::prompt::{prompt_search, prompt_trash_search},
    error::AppError,
    models::{PromptPage, SearchQuery, SortField, SortOrder, TrashSearchQuery, TrashSortField},
    services::classification::{canonical_agent, canonical_model, classification_key},
    state::AppState,
};
use prompthub_native::publication::{LibraryView, Read};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ScopeKind {
    #[default]
    Active,
    Trash,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum LibraryQuery {
    Active(SearchQuery),
    Trash(TrashSearchQuery),
}

impl LibraryQuery {
    pub(super) fn offset(&self) -> u32 {
        match self {
            Self::Active(query) => query.offset.unwrap_or_default(),
            Self::Trash(query) => query.offset.unwrap_or_default(),
        }
    }

    pub(super) fn set_offset(&mut self, offset: u32) {
        match self {
            Self::Active(query) => query.offset = Some(offset),
            Self::Trash(query) => query.offset = Some(offset),
        }
    }
}

#[derive(Default)]
pub(super) struct Search {
    pub view: LibraryView,
    scope: ScopeKind,
    trash_query: TrashSearchQuery,
    pub composing: bool,
    pending_text: Option<String>,
}

// NSH deletes the selection before reporting composition. Only a contiguous
// deletion can be that first edit; ordinary insertions commit immediately.
fn removes_selection(old: &str, new: &str) -> bool {
    if new.len() >= old.len() {
        return false;
    }
    let prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    old.as_bytes().ends_with(&new.as_bytes()[prefix..])
}

fn same_keyword(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

fn same_trash_keyword(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn same_trash_scope(a: &TrashSearchQuery, b: &TrashSearchQuery) -> bool {
    same_trash_keyword(
        a.keyword.as_deref().unwrap_or_default(),
        b.keyword.as_deref().unwrap_or_default(),
    )
}

fn same_trash_query(a: &TrashSearchQuery, b: &TrashSearchQuery) -> bool {
    same_trash_scope(a, b)
        && a.sort_by.unwrap_or_default() == b.sort_by.unwrap_or_default()
        && a.sort_order.unwrap_or_default() == b.sort_order.unwrap_or_default()
        && a.limit.unwrap_or(50).clamp(1, 100) == b.limit.unwrap_or(50).clamp(1, 100)
        && a.offset.unwrap_or_default() == b.offset.unwrap_or_default()
}

fn same_classification(a: Option<&[String]>, b: Option<&[String]>) -> bool {
    let a = a.unwrap_or_default();
    let b = b.unwrap_or_default();
    if a.is_empty() && b.is_empty() {
        return true;
    }
    let a_keys: Vec<String> = a
        .iter()
        .map(|value| classification_key(value))
        .filter(|key| !key.is_empty())
        .collect();
    let b_keys: Vec<String> = b
        .iter()
        .map(|value| classification_key(value))
        .filter(|key| !key.is_empty())
        .collect();
    a_keys.iter().all(|key| b_keys.contains(key)) && b_keys.iter().all(|key| a_keys.contains(key))
}

fn same_scope(a: &SearchQuery, b: &SearchQuery) -> bool {
    let a_tags = a.tags.as_deref().unwrap_or_default();
    let b_tags = b.tags.as_deref().unwrap_or_default();
    // FTS splits on whitespace. Tags are exact conjuncts, not an ordered list.
    // Classification filters are case-insensitive unordered disjunctive sets.
    a.folder_id == b.folder_id
        && a.is_favorite == b.is_favorite
        && (a.unassigned_agents == Some(true)) == (b.unassigned_agents == Some(true))
        && (a.unassigned_models == Some(true)) == (b.unassigned_models == Some(true))
        && same_classification(a.agents.as_deref(), b.agents.as_deref())
        && same_classification(a.models.as_deref(), b.models.as_deref())
        && same_keyword(
            a.keyword.as_deref().unwrap_or_default(),
            b.keyword.as_deref().unwrap_or_default(),
        )
        && (a_tags == b_tags
            || (a_tags.iter().all(|tag| b_tags.contains(tag))
                && b_tags.iter().all(|tag| a_tags.contains(tag))))
}

pub(super) fn same_query(a: &SearchQuery, b: &SearchQuery) -> bool {
    same_scope(a, b)
        && a.sort_by.unwrap_or_default() == b.sort_by.unwrap_or_default()
        && a.sort_order.unwrap_or_default() == b.sort_order.unwrap_or_default()
        && a.limit.unwrap_or(50).clamp(1, 100) == b.limit.unwrap_or(50).clamp(1, 100)
        && a.offset.unwrap_or_default() == b.offset.unwrap_or_default()
}

pub(super) fn same_library_scope(a: &LibraryQuery, b: &LibraryQuery) -> bool {
    match (a, b) {
        (LibraryQuery::Active(a), LibraryQuery::Active(b)) => same_scope(a, b),
        (LibraryQuery::Trash(a), LibraryQuery::Trash(b)) => same_trash_scope(a, b),
        _ => false,
    }
}

pub(super) fn same_library_query(a: &LibraryQuery, b: &LibraryQuery) -> bool {
    match (a, b) {
        (LibraryQuery::Active(a), LibraryQuery::Active(b)) => same_query(a, b),
        (LibraryQuery::Trash(a), LibraryQuery::Trash(b)) => same_trash_query(a, b),
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClassificationKind {
    Agent,
    Model,
}

impl ClassificationKind {
    pub(super) fn canonical(self, raw: &str) -> Option<String> {
        match self {
            Self::Agent => canonical_agent(raw),
            Self::Model => canonical_model(raw),
        }
    }

    pub(super) fn fields(
        self,
        query: &mut SearchQuery,
    ) -> (&mut Option<Vec<String>>, &mut Option<bool>) {
        match self {
            Self::Agent => (&mut query.agents, &mut query.unassigned_agents),
            Self::Model => (&mut query.models, &mut query.unassigned_models),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Filter<'a> {
    Favorites,
    Folder(&'a str),
    Tag(&'a str),
}

pub(super) fn has_rail_filters(query: &SearchQuery) -> bool {
    query.is_favorite == Some(true)
        || query.folder_id.is_some()
        || query.tags.as_deref().is_some_and(|tags| !tags.is_empty())
}

pub(super) fn has_classification_filters(query: &SearchQuery) -> bool {
    query.unassigned_agents == Some(true)
        || query.unassigned_models == Some(true)
        || query
            .agents
            .as_deref()
            .is_some_and(|agents| agents.iter().any(|value| !value.trim().is_empty()))
        || query
            .models
            .as_deref()
            .is_some_and(|models| models.iter().any(|value| !value.trim().is_empty()))
}

fn is_only_filter(filter: Filter<'_>, query: &SearchQuery) -> bool {
    match filter {
        Filter::Favorites => {
            query.is_favorite == Some(true)
                && query.folder_id.is_none()
                && query.tags.as_deref().is_none_or(<[_]>::is_empty)
        }
        Filter::Folder(id) => {
            query.is_favorite != Some(true)
                && query.folder_id.as_deref() == Some(id)
                && query.tags.as_deref().is_none_or(<[_]>::is_empty)
        }
        Filter::Tag(tag) => {
            query.is_favorite != Some(true)
                && query.folder_id.is_none()
                && query
                    .tags
                    .as_deref()
                    .is_some_and(|tags| !tags.is_empty() && tags.iter().all(|t| t == tag))
        }
    }
}

pub(super) enum Change<'a> {
    Text(&'a str),
    Composition(bool),
    Clear,
    Select(Filter<'a>),
    Combine(Filter<'a>),
    Remove(Filter<'a>),
    ToggleClassification(ClassificationKind, &'a str),
    ToggleUnassigned(ClassificationKind),
    RemoveClassification(ClassificationKind, &'a str),
    RemoveUnassigned(ClassificationKind),
    ClearFilters,
    ShowFavorites,
    EnterTrash,
    Sort(SortField),
    TrashSort(TrashSortField),
    Page(u32),
    Reset,
}

#[derive(Debug, PartialEq)]
pub(super) enum Dispatch {
    Debounce,
    Hold,
    Now,
}

impl Search {
    pub fn in_trash(&self) -> bool {
        self.scope == ScopeKind::Trash
    }

    pub fn trash_query(&self) -> &TrashSearchQuery {
        &self.trash_query
    }

    pub fn library_query(&self) -> LibraryQuery {
        match self.scope {
            ScopeKind::Active => LibraryQuery::Active(self.view.query().clone()),
            ScopeKind::Trash => LibraryQuery::Trash(self.trash_query.clone()),
        }
    }

    pub fn set_offset(&mut self, offset: u32) {
        match self.scope {
            ScopeKind::Active => self.view.edit_query().offset = Some(offset),
            ScopeKind::Trash => {
                self.view.invalidate();
                self.trash_query.offset = Some(offset);
            }
        }
    }

    // Compare the final predicate, not individual edits inside a command or
    // composition. Paging and ordering have no effect on membership.
    pub fn change_with_batch(&mut self, change: Change<'_>, checked: bool) -> (Dispatch, bool) {
        let previous = match change {
            Change::Composition(true) => None,
            Change::Text(_) if self.composing => None,
            Change::Page(_) | Change::Sort(_) | Change::TrashSort(_)
                if self.pending_text.is_none() =>
            {
                None
            }
            _ => checked.then(|| self.library_query()),
        };
        let dispatch = self.change(change);
        let changed = previous.is_some_and(|old| !same_library_scope(&old, &self.library_query()));
        (dispatch, changed)
    }

    pub fn input(&self) -> &str {
        let committed = match self.scope {
            ScopeKind::Active => self.view.query().keyword.as_deref(),
            ScopeKind::Trash => self.trash_query.keyword.as_deref(),
        };
        self.pending_text
            .as_deref()
            .or(committed)
            .unwrap_or_default()
    }

    pub fn cancel_composition(&mut self) {
        self.pending_text = None;
        self.composing = false;
    }

    // A deletion not followed by a composition belongs to the next read or
    // explicit action, even when that action supersedes the debounce.
    pub fn commit_pending(&mut self) -> bool {
        if self.composing {
            return false;
        }
        let Some(text) = self.pending_text.take() else {
            return false;
        };
        match self.scope {
            ScopeKind::Active => {
                let query = self.view.edit_query();
                let changed = !same_keyword(query.keyword.as_deref().unwrap_or_default(), &text);
                if changed {
                    query.offset = None;
                }
                query.keyword = (!text.is_empty()).then_some(text);
                changed
            }
            ScopeKind::Trash => {
                self.view.invalidate();
                let changed = !same_trash_keyword(
                    self.trash_query.keyword.as_deref().unwrap_or_default(),
                    &text,
                );
                if changed {
                    self.trash_query.offset = None;
                }
                self.trash_query.keyword = (!text.is_empty()).then_some(text);
                changed
            }
        }
    }

    pub fn change(&mut self, change: Change<'_>) -> Dispatch {
        self.view.select(None);
        if !matches!(change, Change::Composition(true)) {
            self.commit_pending();
        }
        self.view.invalidate();
        let typing = matches!(change, Change::Text(_) | Change::Composition(_));
        if !typing {
            self.cancel_composition();
        }
        if !typing {
            match self.scope {
                ScopeKind::Active => self.view.edit_query().offset = None,
                ScopeKind::Trash => {
                    self.view.invalidate();
                    self.trash_query.offset = None;
                }
            }
        }
        match change {
            Change::Composition(active) => {
                self.composing = active;
                if active {
                    self.pending_text = None;
                    return Dispatch::Hold;
                }
                // No text since the start means cancellation, not deletion.
                self.commit_pending();
                return Dispatch::Debounce;
            }
            Change::Text(text) => {
                let current = match self.scope {
                    ScopeKind::Active => self.view.query().keyword.as_deref().unwrap_or_default(),
                    ScopeKind::Trash => self.trash_query.keyword.as_deref().unwrap_or_default(),
                };
                self.pending_text = Some(text.to_owned());
                if self.composing {
                    return Dispatch::Hold;
                }
                if !removes_selection(current, text) {
                    self.commit_pending();
                }
                return Dispatch::Debounce;
            }
            Change::Clear => match self.scope {
                ScopeKind::Active => self.view.edit_query().keyword = None,
                ScopeKind::Trash => {
                    self.view.invalidate();
                    self.trash_query.keyword = None;
                }
            },
            Change::EnterTrash => {
                if self.scope != ScopeKind::Trash {
                    self.scope = ScopeKind::Trash;
                    let limit = self.view.query().limit;
                    self.trash_query = TrashSearchQuery {
                        limit,
                        ..Default::default()
                    };
                    let query = self.view.edit_query();
                    query.is_favorite = None;
                    query.folder_id = None;
                    query.tags = None;
                    query.agents = None;
                    query.models = None;
                    query.unassigned_agents = None;
                    query.unassigned_models = None;
                    query.keyword = None;
                    query.offset = None;
                }
            }
            Change::Select(filter) => {
                self.exit_trash();
                let query = self.view.edit_query();
                if is_only_filter(filter, query) {
                    query.is_favorite = None;
                    query.folder_id = None;
                    query.tags = None;
                } else {
                    query.is_favorite = None;
                    query.folder_id = None;
                    query.tags = None;
                    match filter {
                        Filter::Favorites => query.is_favorite = Some(true),
                        Filter::Folder(id) => query.folder_id = Some(id.to_owned()),
                        Filter::Tag(tag) => query.tags = Some(vec![tag.to_owned()]),
                    }
                }
            }
            Change::Combine(filter) => {
                self.exit_trash();
                let query = self.view.edit_query();
                match filter {
                    Filter::Favorites => {
                        query.is_favorite = (query.is_favorite != Some(true)).then_some(true);
                    }
                    Filter::Folder(id) => {
                        query.folder_id =
                            (query.folder_id.as_deref() != Some(id)).then(|| id.to_owned());
                    }
                    Filter::Tag(tag) => {
                        let tags = query.tags.get_or_insert_default();
                        if let Some(index) = tags.iter().position(|t| t == tag) {
                            tags.remove(index);
                            if tags.is_empty() {
                                query.tags = None;
                            }
                        } else {
                            tags.push(tag.to_owned());
                        }
                    }
                }
            }
            Change::Remove(filter) => {
                if self.scope == ScopeKind::Active {
                    let query = self.view.edit_query();
                    match filter {
                        Filter::Favorites => query.is_favorite = None,
                        Filter::Folder(id) => {
                            if query.folder_id.as_deref() == Some(id) {
                                query.folder_id = None;
                            }
                        }
                        Filter::Tag(tag) => {
                            if let Some(tags) = &mut query.tags {
                                tags.retain(|t| t != tag);
                                if tags.is_empty() {
                                    query.tags = None;
                                }
                            }
                        }
                    }
                }
            }
            Change::ToggleClassification(kind, raw) => {
                if self.scope == ScopeKind::Active
                    && let Some(canonical) = kind.canonical(raw)
                {
                    let key = classification_key(&canonical);
                    let query = self.view.edit_query();
                    let (values, unassigned) = kind.fields(query);
                    let existing = values
                        .as_deref()
                        .is_some_and(|list| list.iter().any(|v| classification_key(v) == key));
                    if existing {
                        if let Some(list) = values {
                            list.retain(|v| classification_key(v) != key);
                            if list.is_empty() {
                                *values = None;
                            }
                        }
                    } else {
                        *unassigned = None;
                        values.get_or_insert_default().push(canonical);
                    }
                }
            }
            Change::ToggleUnassigned(kind) => {
                if self.scope == ScopeKind::Active {
                    let query = self.view.edit_query();
                    let (values, unassigned) = kind.fields(query);
                    if *unassigned == Some(true) {
                        *unassigned = None;
                    } else {
                        *unassigned = Some(true);
                        *values = None;
                    }
                }
            }
            Change::RemoveClassification(kind, raw) => {
                if self.scope == ScopeKind::Active {
                    let key = classification_key(raw);
                    let query = self.view.edit_query();
                    let (values, _) = kind.fields(query);
                    if let Some(list) = values {
                        list.retain(|v| classification_key(v) != key);
                        if list.is_empty() {
                            *values = None;
                        }
                    }
                }
            }
            Change::RemoveUnassigned(kind) => {
                if self.scope == ScopeKind::Active {
                    let query = self.view.edit_query();
                    let (_, unassigned) = kind.fields(query);
                    *unassigned = None;
                }
            }
            Change::ClearFilters => {
                self.exit_trash();
                let query = self.view.edit_query();
                query.is_favorite = None;
                query.folder_id = None;
                query.tags = None;
                query.agents = None;
                query.models = None;
                query.unassigned_agents = None;
                query.unassigned_models = None;
                query.offset = None;
            }
            Change::ShowFavorites => {
                self.exit_trash();
                *self.view.edit_query() = SearchQuery {
                    is_favorite: Some(true),
                    ..Default::default()
                };
            }
            Change::Sort(field) => {
                if self.scope == ScopeKind::Active {
                    let query = self.view.edit_query();
                    query.sort_order = Some(if query.sort_by.unwrap_or_default() == field {
                        match query.sort_order.unwrap_or_default() {
                            SortOrder::Desc => SortOrder::Asc,
                            SortOrder::Asc => SortOrder::Desc,
                        }
                    } else if field == SortField::Title {
                        SortOrder::Asc
                    } else {
                        SortOrder::Desc
                    });
                    query.sort_by = Some(field);
                }
            }
            Change::TrashSort(field) => {
                if self.scope == ScopeKind::Trash {
                    self.view.invalidate();
                    let query = &mut self.trash_query;
                    query.sort_order = Some(if query.sort_by.unwrap_or_default() == field {
                        match query.sort_order.unwrap_or_default() {
                            SortOrder::Desc => SortOrder::Asc,
                            SortOrder::Asc => SortOrder::Desc,
                        }
                    } else if field == TrashSortField::Title {
                        SortOrder::Asc
                    } else {
                        SortOrder::Desc
                    });
                    query.sort_by = Some(field);
                    query.offset = None;
                }
            }
            Change::Page(offset) => self.set_offset(offset),
            Change::Reset => match self.scope {
                ScopeKind::Active => *self.view.edit_query() = SearchQuery::default(),
                ScopeKind::Trash => {
                    self.view.invalidate();
                    let limit = self.trash_query.limit;
                    self.trash_query = TrashSearchQuery {
                        limit,
                        ..Default::default()
                    };
                }
            },
        }
        Dispatch::Now
    }

    fn exit_trash(&mut self) {
        if self.scope == ScopeKind::Trash {
            self.scope = ScopeKind::Active;
            self.trash_query = TrashSearchQuery::default();
            self.view.invalidate();
        }
    }

    pub fn request(&mut self, state: &AppState) -> Result<(Read, LibraryQuery), AppError> {
        self.commit_pending();
        let (read, active) = self.view.request(state)?;
        let query = match self.scope {
            ScopeKind::Active => LibraryQuery::Active(active),
            ScopeKind::Trash => LibraryQuery::Trash(self.trash_query.clone()),
        };
        Ok((read, query))
    }
}

/// Worker only. If the page disappeared, the next read must contribute
/// both rows and total. Every retry strictly decreases the offset.
pub(super) fn fetch_library_page(
    query: LibraryQuery,
    state: &AppState,
) -> Result<PromptPage, AppError> {
    match query {
        LibraryQuery::Active(query) => fetch_page(query, state),
        LibraryQuery::Trash(query) => fetch_trash_page(query, state),
    }
}

pub(super) fn fetch_page(mut query: SearchQuery, state: &AppState) -> Result<PromptPage, AppError> {
    while query.offset.unwrap_or_default() > 0 {
        let page = prompt_search(query.clone(), state)?;
        if !page.items.is_empty() {
            return Ok(page);
        }
        if page.total == 0 {
            return Ok(PromptPage { offset: 0, ..page });
        }
        // An empty window with positive total implies total <= offset (u32).
        let last = (page.total - 1) as u32;
        query.offset = Some(last - last % page.limit);
    }
    prompt_search(query, state)
}

pub(super) fn fetch_trash_page(
    mut query: TrashSearchQuery,
    state: &AppState,
) -> Result<PromptPage, AppError> {
    while query.offset.unwrap_or_default() > 0 {
        let page = prompt_trash_search(query.clone(), state)?;
        if !page.items.is_empty() {
            return Ok(page);
        }
        if page.total == 0 {
            return Ok(PromptPage { offset: 0, ..page });
        }
        let last = (page.total - 1) as u32;
        query.offset = Some(last - last % page.limit);
    }
    prompt_trash_search(query, state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supersede_at_input_not_dispatch_and_query_only_committed_text() {
        let root = tempfile::tempdir().unwrap();
        let state = prompthub_native::startup::open(root.path()).unwrap();
        let mut search = Search::default();
        let (first, _) = search.request(&state).unwrap();
        assert_eq!(search.change(Change::Text("a")), Dispatch::Debounce);
        assert!(!first.publish(&state, || panic!("during debounce")).unwrap());
        let (partial, _) = search.request(&state).unwrap();
        assert_eq!(search.change(Change::Composition(true)), Dispatch::Hold);
        assert!(
            !partial
                .publish(&state, || panic!("during preedit"))
                .unwrap()
        );
        assert_eq!(search.change(Change::Text("a中国")), Dispatch::Hold);
        assert_eq!(
            search.change(Change::Composition(false)),
            Dispatch::Debounce
        );
        let (committed, query) = search.request(&state).unwrap();
        assert!(matches!(
            &query,
            LibraryQuery::Active(q) if q.keyword.as_deref() == Some("a中国")
        ));
        assert_eq!(search.change(Change::Text("")), Dispatch::Debounce);
        let (clear, query) = search.request(&state).unwrap();
        assert!(matches!(&query, LibraryQuery::Active(q) if q.keyword.is_none()));
        let mut visible = "loading";
        clear.publish(&state, || visible = "all").unwrap();
        committed.publish(&state, || visible = "error").unwrap();
        assert_eq!(visible, "all");
    }

    #[test]
    fn combined_scope_and_independent_removals_reset_page_without_losing_the_keyword() {
        let mut search = Search::default();
        search.change(Change::Text("atlas \"中国\""));
        assert!(!has_rail_filters(search.view.query()));
        search.change(Change::Sort(SortField::Title));
        // Plain select sets only that filter, keeps keyword and sort, and resets page.
        search.change(Change::Page(50));
        search.change(Change::Select(Filter::Favorites));
        assert!(has_rail_filters(search.view.query()));
        assert_eq!(search.view.query().offset.unwrap_or_default(), 0);
        assert_eq!(search.view.query().is_favorite, Some(true));
        assert_eq!(
            search.view.query().keyword.as_deref(),
            Some("atlas \"中国\"")
        );
        assert_eq!(search.view.query().sort_by, Some(SortField::Title));
        // Clicking the only active filter clears all three kinds while keeping keyword and sort.
        search.change(Change::Page(50));
        search.change(Change::Select(Filter::Favorites));
        assert!(!has_rail_filters(search.view.query()));
        assert_eq!(search.view.query().offset.unwrap_or_default(), 0);
        assert_eq!(
            search.view.query().keyword.as_deref(),
            Some("atlas \"中国\"")
        );
        assert_eq!(search.view.query().sort_by, Some(SortField::Title));
        // Combine adds filters together and replaces the single folder.
        search.change(Change::Combine(Filter::Favorites));
        search.change(Change::Combine(Filter::Folder("Studio")));
        search.change(Change::Combine(Filter::Tag("export")));
        search.change(Change::Combine(Filter::Tag("exported")));
        let query = search.view.query();
        assert_eq!(query.is_favorite, Some(true));
        assert_eq!(query.folder_id.as_deref(), Some("Studio"));
        assert_eq!(query.tags.as_ref().unwrap(), &["export", "exported"]);
        search.change(Change::Combine(Filter::Folder("Drafts")));
        assert_eq!(search.view.active_folder(), Some("Drafts"));
        assert_eq!(search.view.query().is_favorite, Some(true));
        assert_eq!(
            search.view.query().tags.as_ref().unwrap(),
            &["export", "exported"]
        );
        // Plain select on one of several active filters keeps only that one.
        search.change(Change::Page(50));
        search.change(Change::Select(Filter::Tag("export")));
        let query = search.view.query();
        assert_eq!(query.offset.unwrap_or_default(), 0);
        assert_eq!(query.is_favorite, None);
        assert_eq!(query.folder_id, None);
        assert_eq!(query.tags.as_ref().unwrap(), &["export"]);
        assert_eq!(query.keyword.as_deref(), Some("atlas \"中国\""));
        assert_eq!(query.sort_by, Some(SortField::Title));
        // Independent removals are idempotent and leave other filters, keyword and sort intact.
        search.change(Change::Combine(Filter::Favorites));
        search.change(Change::Combine(Filter::Folder("Studio")));
        search.change(Change::Combine(Filter::Tag("exported")));
        search.change(Change::Page(50));
        search.change(Change::Remove(Filter::Tag("export")));
        search.change(Change::Remove(Filter::Tag("export")));
        assert_eq!(search.view.query().offset.unwrap_or_default(), 0);
        assert_eq!(search.view.query().tags.as_ref().unwrap(), &["exported"]);
        search.change(Change::Remove(Filter::Folder("Other")));
        assert_eq!(search.view.active_folder(), Some("Studio"));
        search.change(Change::Remove(Filter::Folder("Studio")));
        assert_eq!(search.view.active_folder(), None);
        assert_eq!(search.view.query().is_favorite, Some(true));
        search.change(Change::Combine(Filter::Folder("Drafts")));
        search.change(Change::Remove(Filter::Favorites));
        assert_eq!(search.view.query().is_favorite, None);
        assert_eq!(search.view.active_folder(), Some("Drafts"));
        for field in [
            SortField::UsageCount,
            SortField::Title,
            SortField::CreatedAt,
            SortField::UpdatedAt,
        ] {
            search.change(Change::Page(100));
            search.change(Change::Sort(field));
            let query = search.view.query();
            assert_eq!(query.offset.unwrap_or_default(), 0);
            assert_eq!(query.sort_by, Some(field));
            let order = query.sort_order.unwrap_or_default();
            search.change(Change::Sort(field));
            assert_ne!(search.view.query().sort_order.unwrap_or_default(), order);
        }
        // ClearFilters drops all three rail filters, keeps keyword and sort, resets page.
        search.change(Change::Combine(Filter::Favorites));
        search.change(Change::Combine(Filter::Tag("exported")));
        search.change(Change::Page(50));
        search.change(Change::ClearFilters);
        let query = search.view.query();
        assert_eq!(query.offset.unwrap_or_default(), 0);
        assert_eq!(query.keyword.as_deref(), Some("atlas \"中国\""));
        assert_eq!(query.sort_by, Some(SortField::UpdatedAt));
        assert_eq!(
            (&query.tags, &query.folder_id, query.is_favorite),
            (&None, &None, None)
        );
        // ShowFavorites drops other filters including keyword and sort.
        search.change(Change::Combine(Filter::Folder("Drafts")));
        search.change(Change::Sort(SortField::Title));
        search.change(Change::ShowFavorites);
        let query = search.view.query();
        assert_eq!(query.is_favorite, Some(true));
        assert_eq!(query.keyword, None);
        assert_eq!(query.folder_id, None);
        assert_eq!(query.tags, None);
        assert_eq!(query.sort_by, None);
        search.change(Change::Reset);
        assert_eq!(search.view.query(), &SearchQuery::default());
    }

    #[test]
    fn only_live_authorized_results_and_failures_can_update_the_window_and_announcement() {
        use super::super::Screen;
        use nsh_core::element::{Runtime, SignalEquals, create_root, signal_with};
        use prompthub_core::commands::security::*;
        use prompthub_native::locale::LibraryText;

        let root = tempfile::tempdir().unwrap();
        let state = prompthub_native::startup::open(root.path()).unwrap();
        let password = "synthetic search test";
        security_set_master_password(password.into(), &state).unwrap();
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, display) = create_root(|| signal_with(Screen::Loading, SignalEquals::Never));
        let mut search = Search::default();
        let copy = LibraryText::for_tag("en");
        let message = || display.with(|s| s.message(copy, None));

        let (pre_lock, query) = search.request(&state).unwrap();
        let result = fetch_library_page(query, &state);
        security_lock(&state).unwrap();
        security_unlock(password.into(), &state).unwrap();
        Screen::deliver(pre_lock, &state, display, result, false, |_| {
            panic!("revoked page")
        });
        assert_eq!(message(), copy.loading);

        let (late, query) = search.request(&state).unwrap();
        let result = fetch_library_page(query, &state);
        search.change(Change::Text("new"));
        Screen::deliver(late, &state, display, result, false, |_| {
            panic!("debouncing")
        });
        assert_eq!(message(), copy.loading);

        let (failed, query) = search.request(&state).unwrap();
        let pool = state.pool.lock().unwrap().clone().unwrap();
        let mut connections: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        let reader = connections.pop().unwrap();
        reader.progress_handler(1, Some(|| true));
        drop(reader);
        let result = fetch_library_page(query, &state);
        assert!(result.is_err());
        let reader = pool.get().unwrap();
        reader.progress_handler(0, None::<fn() -> bool>);
        drop(reader);
        drop(connections);
        Screen::deliver(failed, &state, display, result, false, |_| {
            panic!("failed query")
        });
        assert!(message().starts_with(copy.failed));

        let (slow, _) = search.request(&state).unwrap();
        search.change(Change::Clear);
        let (clear, query) = search.request(&state).unwrap();
        Screen::deliver(
            clear,
            &state,
            display,
            fetch_library_page(query, &state),
            false,
            |_| {},
        );
        Screen::deliver(
            slow,
            &state,
            display,
            Err(AppError::internal("late")),
            false,
            |_| {},
        );
        assert_eq!(message(), copy.empty);
        let (disposed, _) = search.request(&state).unwrap();
        drop(search);
        Screen::deliver(
            disposed,
            &state,
            display,
            Err(AppError::internal("closed")),
            false,
            |_| {},
        );
        assert_eq!(message(), copy.empty);
        owner.dispose();
    }

    #[test]
    fn a_shrunken_page_returns_the_last_surviving_rows_and_total_together() {
        use prompthub_core::{commands::prompt::prompt_create, services::prompt::PromptCreate};
        let root = tempfile::tempdir().unwrap();
        let state = prompthub_native::startup::open(root.path()).unwrap();
        let row = prompt_create(
            PromptCreate {
                title: "survivor".into(),
                user_prompt: "fixture".into(),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
        let page = fetch_page(
            SearchQuery {
                offset: Some(100),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
        assert_eq!(
            (page.total, page.offset, page.limit, page.has_more),
            (1, 0, 50, false)
        );
        assert_eq!(page.items[0].id, row.id);
    }

    #[test]
    fn same_query_normalizes_defaults_whitespace_and_tag_order() {
        let base = SearchQuery::default();
        let equivalent = SearchQuery {
            keyword: Some("   ".into()),
            tags: Some(vec![]),
            sort_by: Some(SortField::UpdatedAt),
            sort_order: Some(SortOrder::Desc),
            limit: Some(50),
            offset: Some(0),
            ..Default::default()
        };
        assert!(same_query(&base, &equivalent));

        let tagged_a = SearchQuery {
            keyword: Some("alpha  beta".into()),
            tags: Some(vec!["one".into(), "two".into()]),
            limit: Some(500),
            ..Default::default()
        };
        let tagged_b = SearchQuery {
            keyword: Some(" alpha beta ".into()),
            tags: Some(vec!["two".into(), "one".into()]),
            limit: Some(100),
            ..Default::default()
        };
        assert!(same_query(&tagged_a, &tagged_b));
        assert!(!same_query(
            &tagged_a,
            &SearchQuery {
                offset: Some(50),
                ..tagged_b.clone()
            }
        ));
        assert!(!same_query(
            &tagged_a,
            &SearchQuery {
                sort_by: Some(SortField::Title),
                ..tagged_b.clone()
            }
        ));
        assert!(!same_query(
            &tagged_a,
            &SearchQuery {
                sort_order: Some(SortOrder::Asc),
                ..tagged_b
            }
        ));
    }

    #[test]
    fn active_and_trash_scopes_stay_isolated_and_trash_search_preserves_whitespace() {
        let active_default = LibraryQuery::Active(SearchQuery::default());
        let trash_default = LibraryQuery::Trash(TrashSearchQuery::default());
        assert!(!same_library_scope(&active_default, &trash_default));
        assert!(!same_library_query(&active_default, &trash_default));

        let trash_spaced = LibraryQuery::Trash(TrashSearchQuery {
            keyword: Some("Alpha  Beta".into()),
            ..Default::default()
        });
        let trash_trimmed_case = LibraryQuery::Trash(TrashSearchQuery {
            keyword: Some("  alpha  beta ".into()),
            ..Default::default()
        });
        let trash_collapsed = LibraryQuery::Trash(TrashSearchQuery {
            keyword: Some("Alpha Beta".into()),
            ..Default::default()
        });
        assert!(same_library_scope(&trash_spaced, &trash_trimmed_case));
        assert!(!same_library_scope(&trash_spaced, &trash_collapsed));

        let mut search = Search::default();
        search.change(Change::Combine(Filter::Favorites));
        search.change(Change::Combine(Filter::Folder("f1")));
        search.change(Change::Text("active query"));
        search.commit_pending();

        let (dispatch, changed) = search.change_with_batch(Change::EnterTrash, true);
        assert_eq!(dispatch, Dispatch::Now);
        assert!(changed);
        assert!(search.in_trash());
        assert!(!has_rail_filters(search.view.query()));
        assert_eq!(search.view.query().keyword, None);
        assert_eq!(search.input(), "");

        // Re-entering Trash while already in Trash is idempotent.
        search.change(Change::Text("draft"));
        search.commit_pending();
        let (_, repeated_changed) = search.change_with_batch(Change::EnterTrash, true);
        assert!(!repeated_changed);
        assert!(search.in_trash());
        assert_eq!(search.input(), "draft");

        // TrashSort toggles independently and resets page offset.
        search.change(Change::Page(50));
        search.change(Change::TrashSort(TrashSortField::Title));
        assert_eq!(search.trash_query().sort_by, Some(TrashSortField::Title));
        assert_eq!(search.trash_query().sort_order, Some(SortOrder::Asc));
        assert_eq!(search.trash_query().offset.unwrap_or_default(), 0);
        search.change(Change::TrashSort(TrashSortField::Title));
        assert_eq!(search.trash_query().sort_order, Some(SortOrder::Desc));
        search.change(Change::TrashSort(TrashSortField::DeletedAt));
        assert_eq!(
            search.trash_query().sort_by,
            Some(TrashSortField::DeletedAt)
        );
        assert_eq!(search.trash_query().sort_order, Some(SortOrder::Desc));

        // Reset in Trash stays in Trash.
        search.change(Change::Reset);
        assert!(search.in_trash());
        assert_eq!(search.trash_query(), &TrashSearchQuery::default());

        // ClearFilters, Select, Combine, and ShowFavorites all exit Trash.
        search.change(Change::ClearFilters);
        assert!(!search.in_trash());

        search.change(Change::EnterTrash);
        let (_, changed) = search.change_with_batch(Change::Select(Filter::Favorites), true);
        assert!(changed);
        assert!(!search.in_trash());
        assert_eq!(search.view.query().is_favorite, Some(true));

        search.change(Change::EnterTrash);
        search.change(Change::Combine(Filter::Tag("rust")));
        assert!(!search.in_trash());
        assert_eq!(
            search.view.query().tags.as_deref(),
            Some(&["rust".to_owned()][..])
        );

        search.change(Change::EnterTrash);
        search.change(Change::ShowFavorites);
        assert!(!search.in_trash());
        assert_eq!(search.view.query().is_favorite, Some(true));
    }

    #[test]
    fn classification_filters_coexist_orthogonally_with_rail_and_enforce_unassigned_exclusivity() {
        let mut search = Search::default();
        search.change(Change::Text("atlas"));
        search.change(Change::Sort(SortField::Title));
        search.change(Change::Page(50));

        // Toggling specific agents normalizes canonically, resets page, and keeps keyword/sort.
        search.change(Change::ToggleClassification(
            ClassificationKind::Agent,
            "codex",
        ));
        search.change(Change::ToggleClassification(
            ClassificationKind::Agent,
            "Claude Code",
        ));
        let query = search.view.query();
        assert_eq!(query.offset.unwrap_or_default(), 0);
        assert_eq!(
            query.agents.as_deref(),
            Some(&["Codex".into(), "Claude Code".into()][..])
        );
        assert_eq!(query.unassigned_agents, None);
        assert!(has_classification_filters(query));
        assert!(!has_rail_filters(query));

        // Toggling an already-selected agent with different casing removes it.
        search.change(Change::ToggleClassification(
            ClassificationKind::Agent,
            "CODEX",
        ));
        assert_eq!(
            search.view.query().agents.as_deref(),
            Some(&["Claude Code".into()][..])
        );

        // Toggling Unassigned clears specific values on the same dimension only.
        search.change(Change::ToggleClassification(
            ClassificationKind::Model,
            "gpt-5.4",
        ));
        assert_eq!(
            search.view.query().models.as_deref(),
            Some(&["GPT-5.4".into()][..])
        );
        search.change(Change::ToggleUnassigned(ClassificationKind::Agent));
        assert_eq!(search.view.query().agents, None);
        assert_eq!(search.view.query().unassigned_agents, Some(true));
        assert_eq!(
            search.view.query().models.as_deref(),
            Some(&["GPT-5.4".into()][..])
        );

        // Selecting a specific value clears Unassigned on that dimension only.
        search.change(Change::ToggleClassification(
            ClassificationKind::Agent,
            "Cursor",
        ));
        assert_eq!(search.view.query().unassigned_agents, None);
        assert_eq!(
            search.view.query().agents.as_deref(),
            Some(&["Cursor".into()][..])
        );
        search.change(Change::ToggleUnassigned(ClassificationKind::Model));
        assert_eq!(search.view.query().models, None);
        assert_eq!(search.view.query().unassigned_models, Some(true));

        // Plain rail select and Ctrl/Cmd rail combine preserve classification, keyword, and sort.
        search.change(Change::Page(50));
        search.change(Change::Select(Filter::Favorites));
        let query = search.view.query();
        assert_eq!(query.offset.unwrap_or_default(), 0);
        assert_eq!(query.is_favorite, Some(true));
        assert_eq!(query.agents.as_deref(), Some(&["Cursor".into()][..]));
        assert_eq!(query.unassigned_models, Some(true));
        assert_eq!(query.keyword.as_deref(), Some("atlas"));
        assert_eq!(query.sort_by, Some(SortField::Title));

        // Plain-clicking the sole active rail filter clears rail filters while keeping classification.
        search.change(Change::Select(Filter::Favorites));
        let query = search.view.query();
        assert!(!has_rail_filters(query));
        assert_eq!(query.agents.as_deref(), Some(&["Cursor".into()][..]));
        assert_eq!(query.unassigned_models, Some(true));
        assert_eq!(query.keyword.as_deref(), Some("atlas"));

        // Combine adds rail filters while preserving classification.
        search.change(Change::Combine(Filter::Folder("Studio")));
        search.change(Change::Combine(Filter::Tag("rust")));
        let query = search.view.query();
        assert_eq!(query.folder_id.as_deref(), Some("Studio"));
        assert_eq!(query.tags.as_deref(), Some(&["rust".into()][..]));
        assert_eq!(query.agents.as_deref(), Some(&["Cursor".into()][..]));
        assert_eq!(query.unassigned_models, Some(true));

        // Independent removals are idempotent and preserve everything else.
        search.change(Change::RemoveClassification(
            ClassificationKind::Agent,
            "cursor",
        ));
        search.change(Change::RemoveClassification(
            ClassificationKind::Agent,
            "cursor",
        ));
        assert_eq!(search.view.query().agents, None);
        assert_eq!(search.view.query().unassigned_models, Some(true));
        search.change(Change::RemoveUnassigned(ClassificationKind::Model));
        assert_eq!(search.view.query().unassigned_models, None);
        assert!(!has_classification_filters(search.view.query()));
        assert!(has_rail_filters(search.view.query()));

        // ClearFilters clears BOTH rail and classification filters while keeping keyword and sort.
        search.change(Change::ToggleClassification(
            ClassificationKind::Agent,
            "Codex",
        ));
        search.change(Change::ToggleUnassigned(ClassificationKind::Model));
        let (_, changed) = search.change_with_batch(Change::ClearFilters, true);
        assert!(changed);
        let query = search.view.query();
        assert!(!has_rail_filters(query));
        assert!(!has_classification_filters(query));
        assert_eq!(query.keyword.as_deref(), Some("atlas"));
        assert_eq!(query.sort_by, Some(SortField::Title));

        // EnterTrash clears classification filters too.
        search.change(Change::ToggleClassification(
            ClassificationKind::Agent,
            "Codex",
        ));
        search.change(Change::ToggleUnassigned(ClassificationKind::Model));
        search.change(Change::EnterTrash);
        assert!(!has_classification_filters(search.view.query()));
    }

    #[test]
    fn same_scope_compares_classification_case_insensitively_and_order_independently() {
        let a = SearchQuery {
            agents: Some(vec!["Claude Code".into(), "Codex".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            unassigned_agents: Some(false),
            unassigned_models: None,
            ..Default::default()
        };
        let b = SearchQuery {
            agents: Some(vec!["codex".into(), "claude code".into()]),
            models: Some(vec!["gpt-5.4".into()]),
            unassigned_agents: None,
            unassigned_models: Some(false),
            ..Default::default()
        };
        assert!(same_scope(&a, &b));
        assert!(same_query(&a, &b));

        let unassigned = SearchQuery {
            unassigned_agents: Some(true),
            models: Some(vec!["GPT-5.4".into()]),
            ..Default::default()
        };
        assert!(!same_scope(&a, &unassigned));

        let mut search = Search::default();
        let (_, changed) = search.change_with_batch(
            Change::ToggleClassification(ClassificationKind::Agent, "Codex"),
            true,
        );
        assert!(changed);
        let (_, unchanged) = search.change_with_batch(
            Change::RemoveClassification(ClassificationKind::Model, "nonexistent"),
            true,
        );
        assert!(!unchanged);
    }
}
