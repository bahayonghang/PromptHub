use super::*;
use crate::editor::{Action, Intent};
use prompthub_core::{
    commands::prompt::{prompt_search, reference_list},
    models::SearchQuery,
    services::reference::ReferenceList,
};

impl Form {
    pub(super) fn references(self, editor: Rc<Editor>) -> View {
        let l = self.l;
        let stored = signal(None::<Result<ReferenceList, ()>>);
        let load = editor.clone();
        let picker = self.picker(editor.clone());
        effect(move || {
            let session = load.session.borrow();
            session.existing.get();
            if session.status.get().writing() {
                return;
            }
            if let Some(id) = session.id().map(str::to_owned) {
                stored.set(None);
                self.run(
                    &load,
                    move |state| reference_list(id, state),
                    move |result| stored.set(Some(result.map_err(|_| ()))),
                );
            } else {
                stored.set(Some(Ok(ReferenceList {
                    incoming: Vec::new(),
                    outgoing: Vec::new(),
                })));
            }
        });
        let links = dynamic(move || {
            let refs = match stored.get() {
                Some(Ok(refs)) => refs,
                Some(Err(())) => return column().child(text(l.failed)),
                None => return column().child(text(l.loading)),
            };
            let open = |id: String, title: String, direction: &str| {
                let target = editor.clone();
                self.button(&format!("editor-{direction}-{id}"), title, move || {
                    target.act(Action::Go(Intent::Open(id.clone())))
                })
            };
            let mut links = column().child(label(l.outgoing));
            if refs.outgoing.is_empty() {
                links = links.child(text(l.none));
            }
            for entry in refs.outgoing {
                if let (Some(id), Some(title)) = (entry.target_prompt_id, entry.target_title) {
                    let name = if entry.token_title == title {
                        title
                    } else {
                        format!("@@{}@@ → {title}", entry.token_title)
                    };
                    links = links.child(open(id, name, "outgoing"));
                } else {
                    let reason = if entry.resolution == "ambiguous" {
                        l.ambiguous
                    } else {
                        l.missing
                    };
                    links = links.child(text(format!("@@{}@@ · {reason}", entry.token_title)));
                }
            }
            links = links.child(label(l.incoming));
            if refs.incoming.is_empty() {
                links = links.child(text(l.none));
            }
            for entry in refs.incoming {
                links = links.child(open(entry.source_prompt_id, entry.source_title, "incoming"));
            }
            links
        });
        column().child(links).child(picker)
    }

    fn picker(self, editor: Rc<Editor>) -> View {
        let keyword = signal(String::new());
        let offset = signal(0u32);
        let query = signal_with((), SignalEquals::Never);
        let results = signal(None::<Result<(Vec<(String, String)>, bool), ()>>);
        effect(move || {
            query.get();
            let keyword = keyword.get_untracked();
            let page = SearchQuery {
                keyword: (!keyword.trim().is_empty()).then_some(keyword),
                limit: Some(12),
                offset: Some(offset.get()),
                ..Default::default()
            };
            let current = editor.session.borrow().id().map(str::to_owned);
            results.set(None);
            self.run(
                &editor,
                move |state| {
                    let page = prompt_search(page, state)?;
                    let titles = page
                        .items
                        .into_iter()
                        .filter(|item| {
                            Some(&item.id) != current.as_ref()
                                && !item.title.contains(['\n', '\r'])
                                && !item.title.contains("@@")
                        })
                        .map(|p| (p.id, p.title))
                        .collect();
                    Ok((titles, page.has_more))
                },
                move |result| results.set(Some(result.map_err(|_| ()))),
            );
        });
        column()
            .child(self.field("editor-reference-search", self.l.search, keyword, 0.))
            .child(
                row().child(self.button("editor-find", self.l.search, move || {
                    batch(|| {
                        offset.set(0);
                        query.set(());
                    })
                })),
            )
            .child(dynamic(move || {
                let (items, more) = match results.get() {
                    Some(Ok(items)) => items,
                    Some(Err(())) => return column().child(text(self.l.failed)),
                    None => return column().child(text(self.l.loading)),
                };
                let mut list = column();
                for (id, title) in items {
                    list = list.child(self.button(
                        &format!("editor-insert-{id}"),
                        format!("{}: {title}", self.l.insert),
                        move || {
                            self.draft.add_reference(&title);
                            self.page.set(Page::Definition);
                        },
                    ));
                }
                let mut paging = row();
                if offset.get() > 0 {
                    paging = paging.child(self.button(
                        "editor-reference-prev",
                        self.l.previous,
                        move || offset.update(|v| *v -= 12),
                    ));
                }
                if more {
                    paging = paging.child(self.button(
                        "editor-reference-next",
                        self.l.next,
                        move || offset.update(|v| *v += 12),
                    ));
                }
                list.child(paging)
            }))
    }
}
