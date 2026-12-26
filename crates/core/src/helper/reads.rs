//! Read operations shared by the offline helper and the desktop handler.

use rusqlite::Connection;
use serde_json::{json, Value};

use crate::error::AppError;
use crate::models::SearchQuery;
use crate::services::prompt::{self, SearchScope};

pub(crate) fn search(conn: &Connection, query: SearchQuery) -> Result<Value, AppError> {
    // Count and fetch from one snapshot even when the desktop accepts concurrent writes.
    let tx = conn
        .unchecked_transaction()
        .map_err(|_| AppError::internal("PromptHub could not open a library snapshot."))?;
    let page = prompt::search_scoped(&tx, query, SearchScope::NonPrivate)
        .map_err(|error| AppError::new(error.code, "PromptHub could not search the library."))?;
    let items: Vec<_> = page.items.into_iter().map(|item| json!({
        "id": item.id, "title": item.title, "tags": item.tags, "currentVersion": item.current_version
    })).collect();
    Ok(json!({
        "items": items, "total": page.total, "limit": page.limit,
        "offset": page.offset, "hasMore": page.has_more
    }))
}

pub(crate) fn get(conn: &Connection, id: &str) -> Result<Value, AppError> {
    let item = prompt::get_non_private(conn, id)?;
    Ok(json!({
        "id": item.id, "title": item.title, "promptType": item.prompt_type,
        "systemPrompt": item.system_prompt, "userPrompt": item.user_prompt,
        "messages": item.messages, "tags": item.tags, "currentVersion": item.current_version
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::security;
    use crate::state::EncryptionState;
    use crate::storage;
    use std::sync::Mutex;

    #[test]
    fn desktop_private_cards_follow_lock_state_and_helper_reads_always_exclude_them() {
        let db = Connection::open_in_memory().unwrap();
        storage::init_schema(&db).unwrap();
        storage::fts::init_fts(&db).unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        security::set_initial_master_password(&db, &encryption, "fixture-password").unwrap();
        let private = prompt::create_secure(
            &db,
            &encryption,
            prompt::PromptCreate {
                title: "Private fixture".into(),
                user_prompt: "Private content".into(),
                description: Some("Private description".into()),
                tags: Some(vec!["private-only".into()]),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let wire = json!({
            "keyword":null,"tags":["private-only"],"folderId":null,"isFavorite":null,
            "sortBy":"updatedAt","sortOrder":"desc","offset":0,"limit":50
        });
        let query: SearchQuery = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(&query).unwrap(), wire);
        for locked in [false, true] {
            if locked {
                security::lock(&encryption).unwrap();
            }
            let page = prompt::search_secure(&db, &encryption, query.clone()).unwrap();
            assert_eq!(page.total, 1);
            let card = &page.items[0];
            assert_eq!(card.id, private.id);
            assert_eq!(card.is_locked, locked);
            assert_eq!(
                card.description.as_deref(),
                (!locked).then_some("Private description")
            );
            assert_eq!(
                search(&db, query.clone()).unwrap(),
                json!({
                    "items":[],"total":0,"limit":50,"offset":0,"hasMore":false
                })
            );
            let hidden = get(&db, &private.id).unwrap_err();
            let missing = get(&db, "absent").unwrap_err();
            assert_eq!(hidden.code.as_str(), "NOT_FOUND");
            assert_eq!(hidden.code, missing.code);
            assert_eq!(hidden.message, missing.message);
        }
    }
}
