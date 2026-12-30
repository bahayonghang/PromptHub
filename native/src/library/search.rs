use prompthub_core::{
    commands::prompt::prompt_search,
    error::AppError,
    models::{PromptPage, SearchQuery, SortField, SortOrder},
    state::AppState,
};
use prompthub_native::publication::{LibraryView, Read};

#[derive(Default)]
pub(super) struct Search {
    pub view: LibraryView,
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

fn same_scope(a: &SearchQuery, b: &SearchQuery) -> bool {
    let a_tags = a.tags.as_deref().unwrap_or_default();
    let b_tags = b.tags.as_deref().unwrap_or_default();
    // FTS splits on whitespace. Tags are exact conjuncts, not an ordered list.
    a.folder_id == b.folder_id
        && a.is_favorite == b.is_favorite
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

pub(super) enum Change<'a> {
    Text(&'a str),
    Composition(bool),
    Clear,
    Favorites,
    ShowFavorites,
    Recent,
    Folder(&'a str),
    Tag(&'a str),
    Sort(SortField),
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
    // Compare the final predicate, not individual edits inside a command or
    // composition. Paging and ordering have no effect on membership.
    pub fn change_with_batch(&mut self, change: Change<'_>, checked: bool) -> (Dispatch, bool) {
        let previous = match change {
            Change::Composition(true) => None,
            Change::Text(_) if self.composing => None,
            Change::Page(_) | Change::Sort(_) if self.pending_text.is_none() => None,
            _ => checked.then(|| self.view.query().clone()),
        };
        let dispatch = self.change(change);
        let changed = previous.is_some_and(|old| !same_scope(&old, self.view.query()));
        (dispatch, changed)
    }

    pub fn input(&self) -> &str {
        self.pending_text
            .as_deref()
            .or(self.view.query().keyword.as_deref())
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
        let query = self.view.edit_query();
        let changed = !same_keyword(query.keyword.as_deref().unwrap_or_default(), &text);
        if changed {
            query.offset = None;
        }
        query.keyword = (!text.is_empty()).then_some(text);
        changed
    }

    pub fn change(&mut self, change: Change<'_>) -> Dispatch {
        self.view.select(None);
        if !matches!(change, Change::Composition(true)) {
            self.commit_pending();
        }
        let typing = matches!(change, Change::Text(_) | Change::Composition(_));
        if !typing {
            self.cancel_composition();
        }
        let query = self.view.edit_query();
        if !typing {
            query.offset = None;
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
                self.pending_text = Some(text.to_owned());
                if self.composing {
                    return Dispatch::Hold;
                }
                if !removes_selection(query.keyword.as_deref().unwrap_or_default(), text) {
                    self.commit_pending();
                }
                return Dispatch::Debounce;
            }
            Change::Clear => query.keyword = None,
            Change::Favorites => {
                if query.is_favorite == Some(true) {
                    query.is_favorite = None;
                } else {
                    query.is_favorite = Some(true);
                    query.folder_id = None;
                    query.tags = None;
                }
            }
            Change::ShowFavorites => {
                *query = SearchQuery {
                    is_favorite: Some(true),
                    ..Default::default()
                };
            }
            Change::Recent => {
                *query = SearchQuery {
                    keyword: query.keyword.take(),
                    ..Default::default()
                };
            }
            Change::Folder(id) => {
                query.folder_id = (query.folder_id.as_deref() != Some(id)).then(|| id.to_owned());
            }
            Change::Tag(tag) => {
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
            Change::Sort(field) => {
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
            Change::Page(offset) => query.offset = Some(offset),
            Change::Reset => *query = SearchQuery::default(),
        }
        Dispatch::Now
    }

    pub fn request(&mut self, state: &AppState) -> Result<(Read, SearchQuery), AppError> {
        self.commit_pending();
        self.view.request(state)
    }
}

/// Worker only. If the page disappeared, the next read must contribute
/// both rows and total. Every retry strictly decreases the offset.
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
        assert_eq!(query.keyword.as_deref(), Some("a中国"));
        assert_eq!(search.change(Change::Text("")), Dispatch::Debounce);
        let (clear, query) = search.request(&state).unwrap();
        assert_eq!(query.keyword, None);
        let mut visible = "loading";
        clear.publish(&state, || visible = "all").unwrap();
        committed.publish(&state, || visible = "error").unwrap();
        assert_eq!(visible, "all");
    }

    #[test]
    fn combined_scope_and_independent_removals_reset_page_without_losing_the_keyword() {
        let mut search = Search::default();
        search.change(Change::Text("atlas \"中国\""));
        search.change(Change::Favorites);
        search.change(Change::Folder("Studio"));
        search.change(Change::Tag("export"));
        search.change(Change::Tag("exported"));
        let query = search.view.query();
        assert_eq!(query.is_favorite, Some(true));
        assert_eq!(query.folder_id.as_deref(), Some("Studio"));
        assert_eq!(query.tags.as_ref().unwrap(), &["export", "exported"]);
        search.change(Change::Page(50));
        search.change(Change::Tag("export"));
        assert_eq!(search.view.query().offset.unwrap_or_default(), 0);
        assert_eq!(search.view.query().tags.as_ref().unwrap(), &["exported"]);
        search.change(Change::Folder("Studio"));
        assert_eq!(search.view.active_folder(), None);
        assert_eq!(search.view.query().is_favorite, Some(true));
        search.change(Change::Folder("Drafts"));
        search.change(Change::Favorites);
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
        search.change(Change::Recent);
        let query = search.view.query();
        assert_eq!(query.keyword.as_deref(), Some("atlas \"中国\""));
        assert_eq!(query.sort_by.unwrap_or_default(), SortField::UpdatedAt);
        assert_eq!(query.sort_order.unwrap_or_default(), SortOrder::Desc);
        assert_eq!(
            (&query.tags, &query.folder_id, query.is_favorite),
            (&None, &None, None)
        );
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
        let result = fetch_page(query, &state);
        security_lock(&state).unwrap();
        security_unlock(password.into(), &state).unwrap();
        Screen::deliver(pre_lock, &state, display, result, false, |_| {
            panic!("revoked page")
        });
        assert_eq!(message(), copy.loading);

        let (late, query) = search.request(&state).unwrap();
        let result = fetch_page(query, &state);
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
        let result = fetch_page(query, &state);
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
            fetch_page(query, &state),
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
}
