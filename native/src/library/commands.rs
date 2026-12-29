use super::{Change, Session};
use crate::prompt_list::Layout;

impl Session {
    pub(crate) fn show_favorites(&self) {
        self.away.set(None);
        // This is a destination, not the rail's on/off filter. Repeating it
        // must not leave Favorites or resurrect a hidden filter.
        self.change(Change::ShowFavorites);
    }

    pub(crate) fn toggle_view(&self) {
        // A different layout owns different row geometry. Carry the identity
        // and authorization, not an old scroll offset or search focus.
        if let Some(mut visit) = self.away.get() {
            visit.resume.viewport = Default::default();
            visit.search = false;
            self.away.set(Some(visit));
        }
        self.layout.set(match self.layout.get_untracked() {
            Layout::List => Layout::Grid,
            Layout::Grid => Layout::List,
        });
    }
}
