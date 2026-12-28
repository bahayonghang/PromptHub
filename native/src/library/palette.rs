use super::{Change, Origin, Screen, Session};
use crate::{prompt_list::Layout, return_point::Invoker};

impl Session {
    /// A second selection inside an editor must keep the original return
    /// point, even when its save is refused or fails.
    pub(crate) fn open_suggestion(&self, id: String, target: Invoker) {
        if self.visible.get() && !self.editor.active() {
            let row = self.surface.selected.with_untracked(|selected| {
                let selected = selected.as_deref()?;
                self.surface.display.with_untracked(|screen| {
                    let Screen::Ready { page, .. } = screen else {
                        return None;
                    };
                    let index = page.items.iter().position(|item| item.id == selected)?;
                    let ids = page
                        .items
                        .iter()
                        .map(|item| item.id.clone().into())
                        .collect();
                    Some((index, ids))
                })
            });
            self.origin.replace(Some(Origin {
                target: Some(target),
                row,
                viewport: self.viewport.get(),
            }));
        }
        self.editor.open(id);
    }

    pub(crate) fn show_favorites(&self) {
        self.away.set(None);
        // This is a destination, not the rail's on/off filter. Repeating it
        // must not leave Favorites or resurrect a hidden filter.
        self.search.borrow_mut().view.scope(Default::default());
        if self.visible.get() {
            self.change(Change::Favorites);
        } else {
            // The upcoming route change fetches the first page once.
            self.search.borrow_mut().change(Change::Favorites);
            self.surface.selected.set(None);
        }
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
