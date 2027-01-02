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
    let items: Vec<_> = page
        .items
        .into_iter()
        .map(|item| {
            json!({
                "id": item.id, "title": item.title, "tags": item.tags,
                "agents": item.agents, "models": item.models, "currentVersion": item.current_version
            })
        })
        .collect();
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
        "messages": item.messages, "tags": item.tags,
        "agents": item.agents, "models": item.models, "currentVersion": item.current_version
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

    #[test]
    fn helper_reads_project_and_filter_classification_within_non_private_active_scope() {
        let db = Connection::open_in_memory().unwrap();
        storage::init_schema(&db).unwrap();
        storage::fts::init_fts(&db).unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        security::set_initial_master_password(&db, &encryption, "fixture-password").unwrap();

        let p_codex_gpt = prompt::create(
            &db,
            prompt::PromptCreate {
                title: "Codex GPT".into(),
                user_prompt: "body 1".into(),
                tags: Some(vec!["dev".into()]),
                agents: Some(vec!["codex".into()]),
                models: Some(vec!["gpt-5.4".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        let p_claude_sonnet = prompt::create(
            &db,
            prompt::PromptCreate {
                title: "Claude Sonnet".into(),
                user_prompt: "body 2".into(),
                tags: Some(vec!["dev".into()]),
                agents: Some(vec!["claude code".into()]),
                models: Some(vec!["claude sonnet 4.6".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        let p_unassigned_models = prompt::create(
            &db,
            prompt::PromptCreate {
                title: "Codex Only".into(),
                user_prompt: "body 3".into(),
                agents: Some(vec!["Codex".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        let p_unassigned_both = prompt::create(
            &db,
            prompt::PromptCreate {
                title: "Unclassified".into(),
                user_prompt: "body 4".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let p_private = prompt::create_secure(
            &db,
            &encryption,
            prompt::PromptCreate {
                title: "Private Classified".into(),
                user_prompt: "secret".into(),
                agents: Some(vec!["Codex".into()]),
                models: Some(vec!["GPT-5.4".into()]),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let p_trashed = prompt::create(
            &db,
            prompt::PromptCreate {
                title: "Trashed Classified".into(),
                user_prompt: "trashed".into(),
                agents: Some(vec!["Codex".into()]),
                models: Some(vec!["GPT-5.4".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        prompt::move_to_trash(&db, &p_trashed.id, true).unwrap();

        // Within-dimension OR on agents, cross-dimension AND with tags, excluding private & trashed.
        let or_page = search(
            &db,
            SearchQuery {
                tags: Some(vec!["dev".into()]),
                agents: Some(vec!["CODEX".into(), "claude code".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(or_page["total"], 2);
        let items = or_page["items"].as_array().unwrap();
        assert!(items.contains(&json!({
            "id": p_codex_gpt.id,
            "title": "Codex GPT",
            "tags": ["dev"],
            "agents": ["Codex"],
            "models": ["GPT-5.4"],
            "currentVersion": 1
        })));
        assert!(items.contains(&json!({
            "id": p_claude_sonnet.id,
            "title": "Claude Sonnet",
            "tags": ["dev"],
            "agents": ["Claude Code"],
            "models": ["Claude Sonnet 4.6"],
            "currentVersion": 1
        })));

        // Cross-dimension AND: specific agents + unassignedModels.
        let cross = search(
            &db,
            SearchQuery {
                agents: Some(vec!["codex".into()]),
                unassigned_models: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(cross["total"], 1);
        assert_eq!(cross["items"][0]["id"], p_unassigned_models.id);
        assert_eq!(cross["items"][0]["agents"], json!(["Codex"]));
        assert_eq!(cross["items"][0]["models"], json!([]));

        // Unassigned agents returns only active non-private prompt without agents.
        let unassigned = search(
            &db,
            SearchQuery {
                unassigned_agents: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(unassigned["total"], 1);
        assert_eq!(unassigned["items"][0]["id"], p_unassigned_both.id);

        // Per-dimension mutual exclusion returns VALIDATION.
        assert_eq!(
            search(
                &db,
                SearchQuery {
                    agents: Some(vec!["Codex".into()]),
                    unassigned_agents: Some(true),
                    ..Default::default()
                },
            )
            .unwrap_err()
            .code_str(),
            "VALIDATION"
        );
        assert_eq!(
            search(
                &db,
                SearchQuery {
                    models: Some(vec!["GPT-5.4".into()]),
                    unassigned_models: Some(true),
                    ..Default::default()
                },
            )
            .unwrap_err()
            .code_str(),
            "VALIDATION"
        );

        // get includes agents/models and hides private and trashed rows identically.
        let fetched = get(&db, &p_codex_gpt.id).unwrap();
        assert_eq!(fetched["agents"], json!(["Codex"]));
        assert_eq!(fetched["models"], json!(["GPT-5.4"]));
        assert_eq!(get(&db, &p_private.id).unwrap_err().code_str(), "NOT_FOUND");
        assert_eq!(get(&db, &p_trashed.id).unwrap_err().code_str(), "NOT_FOUND");
    }
}
