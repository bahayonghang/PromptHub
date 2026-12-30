use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use nsh_core::prelude::*;
use prompthub_core::{
    commands::{folder::folder_list, prompt::prompt_counts, prompt_type::prompt_type_list},
    error::AppError,
    models::{Folder, PromptCounts, PromptTypeDefinition},
    state::AppState,
};
use prompthub_native::publication::{LibraryView, Read};

use crate::controls::Panel;

/// These are library-wide, not query-scoped. Typing and paging must neither
/// revoke an outstanding aggregate nor launch another scan of the tags.
pub(super) struct Context {
    pub counts: Source<PromptCounts>,
    pub offset: Stored<f32>,
    // An older aggregate can still supply tags and folders. Its favorite
    // number must not overwrite a more recent committed change.
    pub favorite_count: Signal<Option<u64>>,
    favorite_epoch: Rc<Cell<u64>>,
    pub folders: Source<Arc<Vec<Folder>>>,
    pub types: Source<Vec<PromptTypeDefinition>>,
}

impl Context {
    pub fn new() -> Self {
        let favorite_count = signal(None);
        let favorite_epoch = Rc::new(Cell::new(0));
        Self {
            counts: Source::new(
                prompt_counts,
                Some((favorite_count, favorite_epoch.clone())),
            ),
            offset: stored(0.),
            favorite_count,
            favorite_epoch,
            folders: Source::new(|state| folder_list(state).map(Arc::new), None),
            types: Source::new(prompt_type_list, None),
        }
    }

    pub fn set_favorite_count(&self, count: u64) {
        self.favorite_epoch
            .set(self.favorite_epoch.get().wrapping_add(1));
        self.favorite_count.set(Some(count));
    }

    pub fn refresh(&self, panel: &Panel) {
        self.counts.refresh(panel);
        self.folders.refresh(panel);
        self.types.refresh(panel);
    }

    // A return to the same authorization can keep its live filter targets
    // while fresh aggregates are in flight. Never reuse them after a lock.
    pub fn revalidate(&self, panel: &Panel) {
        self.counts.read_again(panel, true);
        self.folders.read_again(panel, true);
        self.types.read_again(panel, true);
    }

    pub fn invalidate(&self) {
        self.counts.guard.borrow_mut().invalidate();
        self.folders.guard.borrow_mut().invalidate();
        self.types.guard.borrow_mut().invalidate();
    }

    pub fn clear(&self) {
        self.invalidate();
        self.favorite_epoch
            .set(self.favorite_epoch.get().wrapping_add(1));
        self.favorite_count.set(None);
        self.counts.value.set(Load::Loading);
        self.folders.value.set(Load::Loading);
        self.types.value.set(Load::Loading);
    }
}

pub(super) enum Load<T> {
    Loading,
    Failed,
    Ready(T),
}

type FavoriteCount = (Signal<Option<u64>>, Rc<Cell<u64>>);
type FavoriteSnapshot = (Signal<Option<u64>>, Rc<Cell<u64>>, u64);

pub(super) struct Source<T: 'static> {
    pub value: Signal<Load<T>>,
    guard: RefCell<LibraryView>,
    read: fn(&AppState) -> Result<T, AppError>,
    favorite: Option<FavoriteCount>,
}

struct Delivery<T: 'static> {
    target: Signal<Load<T>>,
    permit: Read,
    favorite: Option<FavoriteSnapshot>,
}

impl<T: Send + PartialEq + 'static> Source<T> {
    fn new(read: fn(&AppState) -> Result<T, AppError>, favorite: Option<FavoriteCount>) -> Self {
        Self {
            value: signal_with(Load::Loading, SignalEquals::Never),
            guard: RefCell::default(),
            read,
            favorite,
        }
    }

    pub fn replace(&self, value: T) {
        self.guard.borrow_mut().invalidate();
        self.value.set(Load::Ready(value));
    }

    fn begin(&self, state: &AppState) -> Result<Delivery<T>, AppError> {
        let (permit, _) = self.guard.borrow_mut().request(state)?;
        let favorite = self
            .favorite
            .as_ref()
            .map(|(signal, epoch)| (*signal, epoch.clone(), epoch.get()));
        Ok(Delivery {
            target: self.value,
            permit,
            favorite,
        })
    }

    pub fn refresh(&self, panel: &Panel) {
        self.read_again(panel, true);
    }

    fn read_again(&self, panel: &Panel, retain: bool) {
        if !retain {
            self.value.set(Load::Loading);
        }
        let Ok(delivery) = self.begin(&panel.state) else {
            return self.value.set(Load::Failed);
        };
        let state = panel.state.clone();
        let read = self.read;
        panel.owner.run(|| {
            spawn(async move {
                let worker = state.clone();
                let result = blocking(move || read(&worker))
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("Library metadata worker stopped")));
                delivery.finish(&state, result);
            });
        });
    }
}

impl<T: PartialEq> Delivery<T> {
    fn finish(self, state: &AppState, result: Result<T, AppError>) {
        batch(|| {
            if self
                .permit
                .publish(state, || {
                    if let Ok(value) = &result {
                        if let Some((favorite_count, epoch, started)) = &self.favorite
                            && epoch.get() == *started
                        {
                            favorite_count.set(None);
                        }
                        if self
                            .target
                            .with_untracked(|old| matches!(old, Load::Ready(v) if v == value))
                        {
                            return;
                        }
                    }
                    self.target.set(match result {
                        Ok(value) => Load::Ready(value),
                        Err(_) => Load::Failed,
                    });
                })
                .is_err()
            {
                self.target.set(Load::Failed);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::search::{Change, Search, fetch_library_page};
    use nsh_core::element::{Runtime, create_root};

    #[test]
    fn delayed_failed_and_retried_counts_never_replace_the_scoped_search_result() {
        let dir = tempfile::tempdir().unwrap();
        let state = prompthub_native::startup::open(dir.path()).unwrap();
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, context) = create_root(Context::new);
        let delayed = context.counts.begin(&state).unwrap();
        let mut search = Search::default();
        search.change(Change::Select(crate::library::search::Filter::Favorites));
        let (permit, query) = search.request(&state).unwrap();
        let result = fetch_library_page(query, &state).unwrap();
        let mut page = None;
        permit.publish(&state, || page = Some(result)).unwrap();
        assert_eq!(page.as_ref().unwrap().total, 0);
        context
            .counts
            .value
            .with(|v| assert!(matches!(v, Load::Loading)));
        delayed.finish(&state, Err(AppError::internal("offline")));
        context
            .counts
            .value
            .with(|v| assert!(matches!(v, Load::Failed)));
        let old = context.counts.begin(&state).unwrap();
        let retry = context.counts.begin(&state).unwrap();
        retry.finish(&state, prompt_counts(&state));
        old.finish(&state, Err(AppError::internal("late failure")));
        context
            .counts
            .value
            .with(|v| assert!(matches!(v, Load::Ready(c) if c.total == 0)));
        let folders = context.folders.begin(&state).unwrap();
        let types = context.types.begin(&state).unwrap();
        context.invalidate();
        folders.finish(&state, folder_list(&state).map(Arc::new));
        types.finish(&state, prompt_type_list(&state));
        context
            .folders
            .value
            .with(|v| assert!(matches!(v, Load::Loading)));
        context
            .types
            .value
            .with(|v| assert!(matches!(v, Load::Loading)));
        assert_eq!(page.unwrap().total, 0);
        owner.dispose();
    }

    #[test]
    fn favorite_count_survives_an_older_aggregate_and_clears_on_fresh_counts_or_clear() {
        let dir = tempfile::tempdir().unwrap();
        let state = prompthub_native::startup::open(dir.path()).unwrap();
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, context) = create_root(Context::new);
        let initial = context.counts.begin(&state).unwrap();
        initial.finish(&state, prompt_counts(&state));

        let older = context.counts.begin(&state).unwrap();
        context.set_favorite_count(3);
        older.finish(&state, prompt_counts(&state));
        assert_eq!(context.favorite_count.get(), Some(3));

        let fresh = context.counts.begin(&state).unwrap();
        fresh.finish(&state, prompt_counts(&state));
        assert_eq!(context.favorite_count.get(), None);

        context.set_favorite_count(4);
        let pending = context.counts.begin(&state).unwrap();
        context.clear();
        assert_eq!(context.favorite_count.get(), None);
        context
            .counts
            .value
            .with(|v| assert!(matches!(v, Load::Loading)));
        pending.finish(&state, prompt_counts(&state));
        context
            .counts
            .value
            .with(|v| assert!(matches!(v, Load::Loading)));
        owner.dispose();
    }
}
