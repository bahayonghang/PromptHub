use super::*;
use crate::copy::work::{Preview, Request, Values, complete_variables};
use prompthub_core::{
    models::Variable, services::prompt::PromptCopy, state::AuthorizationSnapshot,
};
use prompthub_native::publication::{LibraryView, Read};

#[derive(Clone, Copy)]
struct PreviewPane {
    reads: Stored<LibraryView>,
    values: Signal<Values>,
    variables: Signal<Vec<Variable>>,
    rendered: Signal<Option<String>>,
}

impl PreviewPane {
    fn new(values: Signal<Values>) -> Self {
        Self {
            reads: stored(LibraryView::default()),
            values,
            variables: signal(Vec::new()),
            rendered: signal(None),
        }
    }

    fn invalidate(self) {
        self.reads.with(LibraryView::invalidate);
        self.rendered.set(None);
    }

    fn edit(self, key: &str, value: &str) {
        self.invalidate();
        self.values.update(|values| {
            values.insert(key.into(), value.into());
        });
    }

    fn request(self, state: &AppState, access: AuthorizationSnapshot) -> Option<Read> {
        self.rendered.set(None);
        let (read, _) = self.reads.with(|view| view.request(state)).ok()?;
        (read.authorization() == access).then_some(read)
    }

    fn complete(
        self,
        state: &AppState,
        read: Read,
        result: Result<Preview, AppError>,
        failed: &'static str,
    ) {
        batch(|| {
            let _ = read.publish(state, || match result {
                Ok(preview) => {
                    self.variables.set(preview.variables);
                    self.rendered.set(Some(preview.text));
                }
                Err(_) => self.rendered.set(Some(failed.into())),
            });
        });
    }
}

impl Form {
    pub(super) fn variables(self) -> View {
        let fields = self.draft.variables;
        let count = computed(move || fields.with(Vec::len));
        let header = view()
            .min_w(px(0.))
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(self.section_heading(self.l.variables))
            .child(
                row()
                    .child(self.button("editor-discover", self.l.discover, move || {
                        let parts = PromptCopy {
                            user_prompt: self.draft.body.get_untracked(),
                            system_prompt: Some(self.draft.system.get_untracked()),
                            messages: self.draft.messages.get_untracked(),
                            unexpanded: vec![],
                        };
                        fields.update(|fields| complete_variables(&parts, fields));
                    }))
                    .child(self.button("editor-add-variable", self.l.add, move || {
                        fields.update(|fields| {
                            fields.push(Variable {
                                name: String::new(),
                                r#type: "text".into(),
                                default_value: None,
                                label: None,
                                options: None,
                                required: true,
                            })
                        });
                    })),
            );
        view()
            .test_id("editor-variables-pane")
            .min_w(px(0.))
            .flex_col()
            .gap_4()
            .child(header)
            .child(dynamic(move || {
                let mut items = view().min_w(px(0.)).flex_col().gap_4();
                for index in 0..count.get() {
                    if index > 0 {
                        items = items.child(self.divider());
                    }
                    items = items.child(self.variable(index));
                }
                items
            }))
    }

    fn variable(self, index: usize) -> View {
        let fields = self.draft.variables;
        let l = self.l;
        let field = move |id: &str,
                          caption: &str,
                          height: f32,
                          read: fn(&Variable) -> String,
                          write: fn(&mut Variable, &str)| {
            self.input(
                &format!("editor-{id}-{index}"),
                format!("{caption} {}", index + 1),
                move || fields.with(|rows| rows.get(index).map(read).unwrap_or_default()),
                height,
                move |s| {
                    fields.update(|rows| {
                        if let Some(field) = rows.get_mut(index) {
                            write(field, s);
                        }
                    })
                },
            )
        };
        let mut kinds = self
            .segmented_track()
            .test_id(&format!("editor-variable-kind-group-{index}"));
        for (kind, caption) in [
            ("text", l.text_mode),
            ("textarea", l.multiline),
            ("number", l.number),
            ("select", l.select),
        ] {
            kinds = kinds.child(self.segment(
                &format!("editor-variable-{kind}-{index}"),
                caption,
                move || fields.with(|rows| rows.get(index).is_some_and(|f| f.r#type == kind)),
                move || fields.update(|rows| rows[index].r#type = kind.into()),
            ));
        }
        let controls = view()
            .min_w(px(0.))
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(kinds)
            .child(
                row()
                    .child(self.chip_toggle(
                        &format!("editor-required-{index}"),
                        l.required,
                        move || fields.with(|rows| rows.get(index).is_some_and(|f| f.required)),
                        move || fields.update(|rows| rows[index].required = !rows[index].required),
                    ))
                    .child(
                        self.quiet_action(
                            &format!("editor-remove-variable-{index}"),
                            l.remove,
                            true,
                            move || {
                                fields.update(|rows| {
                                    rows.remove(index);
                                })
                            },
                        )
                        .label(format!("{} {}", l.remove, index + 1)),
                    ),
            );
        let select = computed(move || {
            fields.with(|rows| rows.get(index).is_some_and(|f| f.r#type == "select"))
        });
        view()
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(
                row()
                    .items_start()
                    .gap_3()
                    .child(
                        field(
                            "name",
                            l.name,
                            0.,
                            |v| v.name.clone(),
                            |v, s| v.name = s.into(),
                        )
                        .flex_1()
                        .min_w(px(140.)),
                    )
                    .child(
                        field(
                            "label",
                            l.label,
                            0.,
                            |v| v.label.clone().unwrap_or_default(),
                            |v, s| v.label = (!s.is_empty()).then(|| s.into()),
                        )
                        .flex_1()
                        .min_w(px(140.)),
                    ),
            )
            .child(controls)
            .child(dynamic(move || {
                select.get().then(|| {
                    field(
                        "options",
                        l.options,
                        88.,
                        |v| v.options.as_ref().map(|v| v.join("\n")).unwrap_or_default(),
                        |v, s| v.options = Some(s.split('\n').map(str::to_owned).collect()),
                    )
                })
            }))
            .child(field(
                "default",
                l.default_value,
                72.,
                |v| v.default_value.clone().unwrap_or_default(),
                |v, s| v.default_value = (!s.is_empty()).then(|| s.into()),
            ))
    }

    pub(super) fn preview(self, editor: Rc<Editor>) -> View {
        let refresh = signal_with((), SignalEquals::Never);
        let pane = PreviewPane::new(editor.session.borrow().values);
        let loaded = editor.clone();
        let draft_note = dynamic(move || {
            let session = editor.session.borrow();
            (session.existing.get() && session.dirty())
                .then(|| self.muted_note(self.l.preview_note))
        });
        effect(move || {
            refresh.get();
            // A save may replace the draft source with a persisted ID and edges.
            let session = loaded.session.borrow();
            session.existing.get();
            if session.status.get().writing() {
                return pane.invalidate();
            }
            let Some(access) = loaded.authorization.get() else {
                return pane.invalidate();
            };
            let state = loaded.panel.state.clone();
            let Some(read) = pane.request(&state, access) else {
                return;
            };
            let source = session.source(true);
            let overrides = pane.values.get_untracked();
            // Read::publish checks both the request and the lock generation. Do
            // not nest it in Form::run, which already holds the authorization lock.
            let worker = state.clone();
            let task = blocking(move || {
                if worker.authorization_snapshot()? != access {
                    return Err(AppError::unauthorized("access changed"));
                }
                Request::new(access, source).preview(&worker, overrides)
            });
            spawn(async move {
                let result = task
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("editor worker stopped")));
                if self.screen.get_untracked() == Screen::Form(self.serial) {
                    pane.complete(&state, read, result, self.l.failed);
                }
            });
        });
        let controls = dynamic(move || {
            let variables = pane.variables.get();
            if variables.is_empty() {
                return None;
            }
            let mut inputs = view().min_w(px(0.)).flex_col().gap_2();
            for (i, variable) in variables.into_iter().enumerate() {
                let name = variable.name;
                let label = variable.label.unwrap_or_else(|| name.clone());
                let key = name.clone();
                let default = variable.default_value.unwrap_or_default();
                let height = if variable.r#type == "textarea" {
                    84.
                } else {
                    0.
                };
                let input = self.input(
                    &format!("editor-value-{i}"),
                    label,
                    {
                        let key = key.clone();
                        let default = default.clone();
                        move || {
                            pane.values
                                .with(|v| v.get(&key).unwrap_or(&default).clone())
                        }
                    },
                    height,
                    {
                        let key = name.clone();
                        move |s| pane.edit(&key, s)
                    },
                );
                let mut group = view().min_w(px(0.)).flex_col().gap_1().child(input);
                if let Some(options) = variable.options.filter(|_| variable.r#type == "select") {
                    let mut choices = row();
                    for (j, option) in options.into_iter().enumerate() {
                        let key = name.clone();
                        let check_key = name.clone();
                        let check_default = default.clone();
                        let check_option = option.clone();
                        choices = choices.child(self.chip_toggle(
                            &format!("editor-choice-{i}-{j}"),
                            option.clone(),
                            move || {
                                pane.values.with(|v| {
                                    v.get(&check_key)
                                        .map(String::as_str)
                                        .unwrap_or(&check_default)
                                        == check_option
                                })
                            },
                            move || {
                                pane.edit(&key, &option);
                                refresh.set(());
                            },
                        ));
                    }
                    group = group.child(choices);
                }
                inputs = inputs.child(group);
            }
            Some(
                scroll()
                    .flex_shrink_1()
                    .min_h(px(0.))
                    .max_h(move || px(220. * self.design.get().scale))
                    .child(inputs.flex_none().pr_1()),
            )
        });
        let header = view()
            .flex_none()
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(
                view()
                    .min_w(px(0.))
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(self.section_heading(self.l.preview))
                    .child(
                        self.button("editor-refresh-preview", self.l.refresh, move || {
                            pane.invalidate();
                            refresh.set(())
                        }),
                    ),
            )
            .child(draft_note);
        let output_well = self
            .reading_well()
            .test_id("editor-preview-well")
            .flex_col()
            .flex_1()
            .min_h(move || px(140. * self.design.get().scale))
            .child(
                self.scroll_pane(view().flex_none().min_w(px(0.)).p_3().child(dynamic(
                    move || {
                        pane.rendered.get().map(|s| {
                            text(s)
                                .test_id("editor-preview-text")
                                .max_w_full()
                                .text_color(move || rgb(self.design.get().colors.ink))
                        })
                    },
                ))),
            );
        view()
            .test_id("editor-preview-pane")
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .gap_3()
            .p_1()
            .child(header)
            .child(controls)
            .child(output_well)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::element::{Runtime, create_root};
    use prompthub_core::{
        commands::{
            prompt_copy::Source,
            security::{security_lock, security_set_master_password, security_unlock},
        },
        services::prompt::PromptCreate,
    };

    #[test]
    fn preview_only_publishes_the_latest_unedited_authorized_result() {
        let root = tempfile::tempdir().unwrap();
        let state = prompthub_native::startup::open(root.path()).unwrap();
        let password = "synthetic preview test";
        security_set_master_password(password.into(), &state).unwrap();
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, pane) = create_root(|| PreviewPane::new(signal(Values::new())));
        let access = state.authorization_snapshot().unwrap();
        let request = || pane.request(&state, access).unwrap();
        let render = |body: &str| {
            let draft = PromptCreate {
                user_prompt: body.into(),
                is_private: Some(true),
                ..Default::default()
            };
            Request::new(access, Source::Draft(Box::new(draft)))
                .preview(&state, pane.values.get_untracked())
                .unwrap()
        };
        let deliver = |read, result| pane.complete(&state, read, result, "failed");

        pane.edit("name", "one");
        let first = request();
        let result = render("Hello {{name}}");
        pane.edit("name", "two");
        deliver(first, Ok(result));
        assert_eq!(pane.rendered.get(), None);
        assert!(pane.variables.get().is_empty());

        let old = request();
        let outdated = render("Old {{other}}");
        let error = request();
        let latest = request();
        deliver(latest, Ok(render("Hello {{name}}")));
        assert_eq!(pane.rendered.get().as_deref(), Some("Hello two"));
        assert_eq!(pane.variables.get()[0].name, "name");
        deliver(error, Err(AppError::internal("stale")));
        deliver(old, Ok(outdated));
        assert_eq!(pane.rendered.get().as_deref(), Some("Hello two"));
        assert_eq!(pane.variables.get()[0].name, "name");

        let failed = request();
        deliver(failed, Err(AppError::internal("current")));
        assert_eq!(pane.rendered.get().as_deref(), Some("failed"));
        let pending = request();
        pane.edit("name", "three");
        deliver(pending, Err(AppError::internal("late")));
        assert_eq!(pane.rendered.get(), None);

        let revoked = request();
        let private = render("Hello {{name}}");
        security_lock(&state).unwrap();
        security_unlock(password.into(), &state).unwrap();
        deliver(revoked, Ok(private));
        assert_eq!(pane.rendered.get(), None);
        assert!(pane.request(&state, access).is_none());
        owner.dispose();
    }
}
