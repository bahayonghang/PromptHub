use super::*;
use crate::copy::work::{Request, complete_variables};
use prompthub_core::{models::Variable, services::prompt::PromptCopy};

impl Form {
    pub(super) fn variables(self) -> View {
        let fields = self.draft.variables;
        let count = computed(move || fields.with(Vec::len));
        let buttons = row()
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
            }));
        column().child(buttons).child(dynamic(move || {
            let mut items = column();
            for index in 0..count.get() {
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
        let mut kinds = row();
        for (kind, caption) in [
            ("text", l.text_mode),
            ("textarea", l.multiline),
            ("number", l.number),
            ("select", l.select),
        ] {
            kinds = kinds.child(self.choice(
                &format!("editor-variable-{kind}-{index}"),
                caption,
                move || fields.with(|rows| rows.get(index).is_some_and(|f| f.r#type == kind)),
                move || fields.update(|rows| rows[index].r#type = kind.into()),
            ));
        }
        kinds = kinds
            .child(self.choice(
                &format!("editor-required-{index}"),
                l.required,
                move || fields.with(|rows| rows.get(index).is_some_and(|f| f.required)),
                move || fields.update(|rows| rows[index].required = !rows[index].required),
            ))
            .child(
                self.button(
                    &format!("editor-remove-variable-{index}"),
                    l.remove,
                    move || {
                        fields.update(|rows| {
                            rows.remove(index);
                        })
                    },
                )
                .label(format!("{} {}", l.remove, index + 1)),
            );
        let select = computed(move || {
            fields.with(|rows| rows.get(index).is_some_and(|f| f.r#type == "select"))
        });
        column()
            .child(
                row()
                    .child(
                        field(
                            "name",
                            l.name,
                            0.,
                            |v| v.name.clone(),
                            |v, s| v.name = s.into(),
                        )
                        .flex_1()
                        .min_w(px(160.)),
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
                        .min_w(px(160.)),
                    ),
            )
            .child(kinds)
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
        let rendered = signal(None::<String>);
        let variables = signal(Vec::<Variable>::new());
        let values = editor.session.borrow().values;
        let loaded = editor.clone();
        let draft_note = dynamic(move || {
            let session = editor.session.borrow();
            (session.existing.get() && session.dirty()).then(|| text(self.l.preview_note))
        });
        effect(move || {
            refresh.get();
            // A save may replace the draft source with a persisted ID and edges.
            let session = loaded.session.borrow();
            session.existing.get();
            if session.status.get().writing() {
                return;
            }
            let Some(access) = loaded.authorization.get() else {
                return;
            };
            let source = session.source(true);
            let overrides = values.get_untracked();
            rendered.set(None);
            self.run(
                &loaded,
                move |state| Request::new(access, source).preview(state, overrides),
                move |result| match result {
                    Ok(preview) => {
                        variables.set(preview.variables);
                        rendered.set(Some(preview.text));
                    }
                    Err(_) => rendered.set(Some(self.l.failed.into())),
                },
            );
        });
        let controls = dynamic(move || {
            let mut inputs = column();
            for (i, variable) in variables.get().into_iter().enumerate() {
                let name = variable.name;
                let label = variable.label.unwrap_or_else(|| name.clone());
                let key = name.clone();
                let default = variable.default_value.unwrap_or_default();
                let height = if variable.r#type == "textarea" {
                    96.
                } else {
                    0.
                };
                let input = self.input(
                    &format!("editor-value-{i}"),
                    label,
                    move || values.with(|v| v.get(&key).unwrap_or(&default).clone()),
                    height,
                    {
                        let key = name.clone();
                        move |s| {
                            values.update(|v| {
                                v.insert(key.clone(), s.into());
                            });
                            rendered.set(None);
                        }
                    },
                );
                inputs = inputs.child(input);
                if let Some(options) = variable.options.filter(|_| variable.r#type == "select") {
                    let mut choices = row();
                    for (j, option) in options.into_iter().enumerate() {
                        let key = name.clone();
                        choices = choices.child(self.button(
                            &format!("editor-choice-{i}-{j}"),
                            option.clone(),
                            move || {
                                values.update(|v| {
                                    v.insert(key.clone(), option.clone());
                                });
                                refresh.set(());
                            },
                        ));
                    }
                    inputs = inputs.child(choices);
                }
            }
            inputs
        });
        column()
            .child(draft_note)
            .child(controls)
            .child(row().child(
                self.button("editor-refresh-preview", self.l.refresh, move || {
                    refresh.set(())
                }),
            ))
            .child(dynamic(move || {
                rendered
                    .get()
                    .map(|s| text(s).test_id("editor-preview-text"))
            }))
    }
}
