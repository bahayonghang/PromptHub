use super::*;
use crate::editor::Intent;
use prompthub_core::{
    commands::prompt::{prompt_search, reference_list},
    models::SearchQuery,
    services::reference::ReferenceList,
};

impl Form {
    fn reference_link(
        self,
        editor: Rc<Editor>,
        id: &str,
        caption: impl Into<SharedString>,
        intent: Intent,
    ) -> View {
        let caption = caption.into();
        let origin = focus_ref();
        let owner = Owner::current();
        let pending = signal(false);
        let design = self.design;
        effect(move || {
            if pending.get() && self.layer.get() == Layer::None && !self.status.get().writing() {
                pending.set(false);
                after_render(move || origin.focus());
            }
        });
        view()
            .test_id(id)
            .element_ref(&origin)
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(caption.clone())
            .on_press(move |event: &PressEvent| {
                if event.clicks <= 1 && self.live() && !self.composing.get_untracked() {
                    editor.act(Action::Go(intent.clone()));
                    if owner.is_live() && self.layer.get_untracked() != Layer::None {
                        pending.set(true);
                    }
                }
            })
            .disabled(move || self.status.get().frozen())
            .w_full()
            .max_w_full()
            .flex_row()
            .items_center()
            .justify_start()
            .gap_2()
            .min_h(px(34.))
            .px_3()
            .py_1()
            .rounded(px(6.))
            .bg(move || {
                let c = design.get().colors;
                rgb(if c.high_contrast() {
                    c.sheet
                } else {
                    c.control()
                })
            })
            .map(|item| choice_feedback(item, design))
            .border_color(move || {
                let c = design.get().colors;
                rgb(if c.high_contrast() { c.edge() } else { c.line })
            })
            .hover(|s| {
                s.border_color(move || {
                    let c = design.get().colors;
                    rgb(if c.high_contrast() { c.edge() } else { c.line })
                })
            })
            .child(dynamic(move || {
                rail::Icon::References.small(design.get().colors.muted)
            }))
            .child(
                text(caption)
                    .text_sm()
                    .flex_1()
                    .min_w(px(0.))
                    .max_w_full()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || rgb(design.get().colors.ink)),
            )
    }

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
                Some(Err(())) => {
                    return view()
                        .min_w(px(0.))
                        .flex_col()
                        .child(self.muted_note(l.failed));
                }
                None => {
                    return view()
                        .min_w(px(0.))
                        .flex_col()
                        .child(self.muted_note(l.loading));
                }
            };
            let open = |id: String, title: String, direction: &str| {
                self.reference_link(
                    editor.clone(),
                    &format!("editor-{direction}-{id}"),
                    title,
                    Intent::Open(id),
                )
            };
            let mut outgoing = view()
                .min_w(px(0.))
                .flex_col()
                .gap_2()
                .child(self.section_heading(l.outgoing));
            if refs.outgoing.is_empty() {
                outgoing = outgoing.child(self.muted_note(l.none));
            }
            for entry in refs.outgoing {
                if let (Some(id), Some(title)) = (entry.target_prompt_id, entry.target_title) {
                    let name = if entry.token_title == title {
                        title
                    } else {
                        format!("@@{}@@ → {title}", entry.token_title)
                    };
                    outgoing = outgoing.child(open(id, name, "outgoing"));
                } else {
                    let reason = if entry.resolution == "ambiguous" {
                        l.ambiguous
                    } else {
                        l.missing
                    };
                    outgoing = outgoing
                        .child(self.muted_note(format!("@@{}@@ · {reason}", entry.token_title)));
                }
            }
            let mut incoming = view()
                .min_w(px(0.))
                .flex_col()
                .gap_2()
                .child(self.section_heading(l.incoming));
            if refs.incoming.is_empty() {
                incoming = incoming.child(self.muted_note(l.none));
            }
            for entry in refs.incoming {
                incoming =
                    incoming.child(open(entry.source_prompt_id, entry.source_title, "incoming"));
            }
            view()
                .min_w(px(0.))
                .flex_col()
                .gap_4()
                .child(outgoing)
                .child(self.divider())
                .child(incoming)
        });
        view()
            .test_id("editor-references-pane")
            .min_w(px(0.))
            .flex_col()
            .gap_4()
            .child(links)
            .child(self.divider())
            .child(picker)
    }

    fn picker(self, editor: Rc<Editor>) -> View {
        let design = self.design;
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
        view()
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(self.section_heading(self.l.search))
            .child(
                row()
                    .child(
                        self.input_sized(
                            "editor-reference-search",
                            self.l.search,
                            keyword,
                            InputSizing::SingleLine,
                            false,
                            move |s| keyword.set(s.to_owned()),
                        )
                        .flex_1()
                        .min_w(px(140.)),
                    )
                    .child(self.button("editor-find", self.l.search, move || {
                        batch(|| {
                            offset.set(0);
                            query.set(());
                        })
                    })),
            )
            .child(dynamic(move || {
                let (items, more) = match results.get() {
                    Some(Ok(items)) => items,
                    Some(Err(())) => {
                        return view()
                            .min_w(px(0.))
                            .flex_col()
                            .child(self.muted_note(self.l.failed));
                    }
                    None => {
                        return view()
                            .min_w(px(0.))
                            .flex_col()
                            .child(self.muted_note(self.l.loading));
                    }
                };
                let mut list = view().min_w(px(0.)).flex_col().gap_1();
                for (id, title) in items {
                    let caption = format!("{}: {title}", self.l.insert);
                    list = list.child(
                        view()
                            .test_id(&format!("editor-insert-{id}"))
                            .element_ref(&focus_ref())
                            .accessible(true)
                            .focusable(true)
                            .role(AccessibilityRole::Button)
                            .label(caption.clone())
                            .disabled(move || self.status.get().frozen())
                            .on_press(move || {
                                if self.live() && !self.composing.get_untracked() {
                                    self.draft.add_reference(&title);
                                    self.page.set(Page::Definition);
                                }
                            })
                            .w_full()
                            .max_w_full()
                            .flex_row()
                            .items_center()
                            .justify_start()
                            .gap_2()
                            .min_h(px(34.))
                            .px_3()
                            .py_1()
                            .rounded(px(6.))
                            .map(|item| choice_feedback(item, design))
                            .child(dynamic(move || {
                                rail::Icon::Create.small(design.get().colors.muted)
                            }))
                            .child(
                                text(caption)
                                    .text_sm()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .max_w_full()
                                    .text_color(move || rgb(design.get().colors.ink)),
                            ),
                    );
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
                if offset.get() > 0 || more {
                    list.child(paging.pt_2())
                } else {
                    list
                }
            }))
    }
}
