use super::*;
use prompthub_core::{
    commands::{
        prompt::{prompt_create, prompt_favorite_at},
        security::{security_lock, security_set_master_password},
    },
    models::SearchQuery,
    services::prompt::PromptCreate,
};

#[test]
fn locked_favorite_keeps_its_state_without_disclosing_content_or_counting_a_copy() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    security_set_master_password("synthetic fixture".into(), &state).unwrap();
    let prompt = prompt_create(
        PromptCreate {
            title: "Pinned private card".into(),
            is_private: Some(true),
            is_pinned: Some(true),
            description: Some("private summary".into()),
            user_prompt: "private body".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let auth = state.authorization_snapshot().unwrap();
    let change = prompt_favorite_at(&prompt.id, true, auth, &state).unwrap();
    assert_eq!(change.favorites, 1);
    let retry = prompt_favorite_at(&prompt.id, true, auth, &state).unwrap();
    assert_eq!(retry.current_version, change.current_version);
    security_lock(&state).unwrap();
    for authorization in [auth, state.authorization_snapshot().unwrap()] {
        let error = prompt_favorite_at(&prompt.id, false, authorization, &state).unwrap_err();
        assert_eq!(error.code_str(), "UNAUTHORIZED");
    }
    let favorites = fetch_page(
        SearchQuery {
            is_favorite: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    assert_eq!(favorites.total, 1);
    let item = &favorites.items[0];
    assert_eq!(item.id, prompt.id);
    assert!(item.is_locked && item.is_pinned && item.is_favorite);
    assert!(item.description.is_none());
    assert_eq!(item.usage_count, 0);
    assert_eq!(item.current_version, prompt.current_version + 1);
    assert_eq!(item.updated_at, change.updated_at);
    assert_eq!(item.current_version, change.current_version);
}

mod mounted;
