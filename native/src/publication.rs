//! A read belongs to one live view, one request and one authorization snapshot.
use std::rc::{Rc, Weak};

use prompthub_core::{
    error::AppError,
    models::SearchQuery,
    state::{AppState, AuthorizationSnapshot},
};

#[derive(Default)]
pub struct LibraryView {
    query: SearchQuery,
    selection: Option<String>,
    pending: Option<Rc<()>>,
}

impl LibraryView {
    pub fn scope(&mut self, query: SearchQuery) {
        if self.query != query {
            self.query = query;
            self.invalidate();
        }
    }

    pub fn select(&mut self, id: Option<String>) {
        if self.selection != id {
            self.selection = id;
            self.invalidate();
        }
    }

    pub fn invalidate(&mut self) {
        self.pending = None;
    }

    pub fn request(&mut self, state: &AppState) -> Result<(Read, SearchQuery), AppError> {
        let current = self.pending.insert(Rc::new(()));
        let permit = Read {
            active: Rc::downgrade(current),
            authorization: state.authorization_snapshot()?,
        };
        Ok((permit, self.query.clone()))
    }
}

pub struct Read {
    // Only the UI thread owns the strong token. Changing scope, selection,
    // refreshing or dropping the view revokes all earlier completions.
    active: Weak<()>,
    authorization: AuthorizationSnapshot,
}

impl Read {
    /// Called on the view's thread. Only swap state in `commit`: do not
    /// call back into the core while it holds the authorization mutex.
    pub fn publish(self, state: &AppState, commit: impl FnOnce()) -> Result<bool, AppError> {
        if self.active.strong_count() == 0 {
            return Ok(false);
        }
        state.publish_if_current(self.authorization, commit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prompthub_core::{
        commands::{
            prompt::{prompt_create, prompt_search},
            security::*,
        },
        services::prompt::PromptCreate,
    };

    #[test]
    fn changed_scope_selection_closed_view_and_superseded_requests_cannot_publish() {
        let dir = tempfile::tempdir().unwrap();
        let state = crate::startup::open(dir.path()).unwrap();
        let mut view = LibraryView::default();
        let (old, _) = view.request(&state).unwrap();
        let (latest, _) = view.request(&state).unwrap();
        let mut delivered = Vec::new();
        old.publish(&state, || delivered.push(1)).unwrap();
        latest.publish(&state, || delivered.push(2)).unwrap();
        let (selected, _) = view.request(&state).unwrap();
        view.select(Some("next".into()));
        selected.publish(&state, || delivered.push(3)).unwrap();
        let (unsorted, _) = view.request(&state).unwrap();
        view.scope(SearchQuery {
            keyword: Some("library".into()),
            ..Default::default()
        });
        unsorted.publish(&state, || delivered.push(4)).unwrap();
        let (closed, _) = view.request(&state).unwrap();
        drop(view);
        closed.publish(&state, || delivered.push(5)).unwrap();
        assert_eq!(delivered, [2]);
    }

    #[test]
    fn revocation_inside_a_running_sqlite_read_invalidates_both_the_read_and_its_delivery() {
        let dir = tempfile::tempdir().unwrap();
        let state = crate::startup::open(dir.path()).unwrap();
        let pool = state.pool.lock().unwrap().clone().unwrap();
        // Keep all but one connection checked out so the real query runs on
        // the instrumented connection, with no timers or scheduling guesses.
        let mut connections: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        let db = connections.pop().unwrap();
        let mut owner = Some(state.clone());
        db.progress_handler(
            1,
            Some(move || {
                if let Some(state) = owner.take() {
                    security_lock(&state).unwrap();
                }
                false
            }),
        );
        drop(db);
        let mut view = LibraryView::default();
        let (permit, query) = view.request(&state).unwrap();
        assert_eq!(
            prompt_search(query, &state).unwrap_err().code_str(),
            "UNAUTHORIZED"
        );
        let mut updated = false;
        permit.publish(&state, || updated = true).unwrap();
        assert!(!updated);
    }

    #[test]
    fn delayed_private_page_is_not_published_after_lock_and_immediate_unlock() {
        let dir = tempfile::tempdir().unwrap();
        let state = crate::startup::open(dir.path()).unwrap();
        let password = "temporary test passphrase";
        security_set_master_password(password.into(), &state).unwrap();
        prompt_create(
            PromptCreate {
                title: "Private title".into(),
                user_prompt: "synthetic".into(),
                is_private: Some(true),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
        let mut view = LibraryView::default();
        let mut subscription = state.subscribe_authorization().unwrap();
        let (pending, query) = view.request(&state).unwrap();
        let page = prompt_search(query, &state).unwrap();
        assert_eq!(page.items[0].title, "Private title");
        security_lock(&state).unwrap();
        security_unlock(password.into(), &state).unwrap();
        assert!(!subscription.is_current());
        assert!(subscription.load().is_unlocked());
        let mut titles = Vec::new();
        pending
            .publish(&state, || titles.push(page.items[0].title.clone()))
            .unwrap();
        assert!(titles.is_empty());
        let (next, query) = view.request(&state).unwrap();
        let fresh = prompt_search(query, &state).unwrap();
        next.publish(&state, || titles.push(fresh.items[0].title.clone()))
            .unwrap();
        assert_eq!(titles, ["Private title"]);
    }
}
