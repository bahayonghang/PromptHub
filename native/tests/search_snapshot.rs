use prompthub_core::{
    commands::prompt::prompt_search,
    models::{SearchQuery, SortField, SortOrder},
    services::prompt::{self, PromptCreate},
};
use rusqlite::{
    Connection,
    hooks::{AuthAction, AuthContext, Authorization},
};

fn create(conn: &Connection) -> String {
    prompt::create(
        conn,
        PromptCreate {
            title: "Same title".into(),
            user_prompt: "Synthetic".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

#[test]
fn a_commit_between_count_and_page_is_visible_only_on_refresh() {
    for delete in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let state = prompthub_native::startup::open(root.path()).unwrap();
        let pool = state.pool.lock().unwrap().clone().unwrap();
        let reader = pool.get().unwrap();
        let id = create(&reader);
        let writer = Connection::open(reader.path().unwrap()).unwrap();
        let mut victim = Some(id.clone());
        // Prepare the row projection after counting. Commit through a second WAL connection.
        reader.authorizer(Some(move |ctx: AuthContext<'_>| {
            if matches!(
                ctx.action,
                AuthAction::Read {
                    table_name: "prompts",
                    column_name: "title",
                }
            ) && let Some(id) = victim.take()
            {
                if delete {
                    prompt::move_to_trash(&writer, &id, false).unwrap();
                } else {
                    create(&writer);
                }
            }
            Authorization::Allow
        }));
        let page =
            prompt::search_secure(&reader, &state.encryption, SearchQuery::default()).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, id);
        drop(reader);
        let refreshed = prompt_search(SearchQuery::default(), &state).unwrap();
        assert_eq!(refreshed.total, if delete { 0 } else { 2 });
        assert_eq!(refreshed.items.len() as u64, refreshed.total);
    }
}

#[test]
fn sidebar_tag_counts_cannot_lose_a_row_included_in_the_favorites_total() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let reader = pool.get().unwrap();
    let writer = Connection::open(reader.path().unwrap()).unwrap();
    let favorite = prompt::create(
        &reader,
        PromptCreate {
            title: "Tagged".into(),
            user_prompt: "Synthetic".into(),
            tags: Some(vec!["shared".into()]),
            is_favorite: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let mut victim = Some(favorite.id);
    reader.authorizer(Some(move |ctx: AuthContext<'_>| {
        if matches!(
            ctx.action,
            AuthAction::Read {
                table_name: "prompts",
                column_name: "tags",
            }
        ) && let Some(id) = victim.take()
        {
            prompt::move_to_trash(&writer, &id, false).unwrap();
        }
        Authorization::Allow
    }));
    let counts = prompt::counts(&reader).unwrap();
    assert_eq!((counts.total, counts.favorites), (1, 1));
    assert_eq!(counts.tags.get("shared"), Some(&1));
    let after = prompt::counts(&reader).unwrap();
    assert_eq!((after.total, after.favorites), (0, 0));
    assert!(after.tags.is_empty());
}

#[test]
fn tied_titles_walk_five_complete_pages_in_id_order_in_both_directions() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let writer = pool.get().unwrap();
    let mut expected: Vec<_> = (0..250).map(|_| create(&writer)).collect();
    expected.sort();
    drop(writer);
    for order in [SortOrder::Asc, SortOrder::Desc] {
        for (index, ids) in expected.as_chunks::<50>().0.iter().enumerate() {
            let page = prompt_search(
                SearchQuery {
                    sort_by: Some(SortField::Title),
                    sort_order: Some(order),
                    offset: Some((index * 50) as u32),
                    ..Default::default()
                },
                &state,
            )
            .unwrap();
            assert_eq!(page.total, 250);
            assert_eq!(page.has_more, index < 4);
            assert!(page.items.iter().map(|row| &row.id).eq(ids));
        }
    }
}
