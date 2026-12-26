mod evaluator;

use super::*;
use prompthub_core::models::{TestCase, TestCaseInput, TestSet, TestSetInput};
use serde_json::Value;

crate::catalog!(
    CopyText,
    "sets",
    new_set,
    set_name,
    case,
    case_name,
    add_case,
    inputs,
    expected,
    empty,
    annotations,
    save,
    bad_inputs,
    bad_annotations,
    required,
    limit,
    invalid,
    json,
    export,
    import,
    bad_import,
    evaluator,
    eval_name,
    manual,
    exact,
    contains,
    regex,
    numeric,
    value,
    use_expected,
    pattern,
    operator,
    threshold,
    create,
    bad_regex,
    bad_number,
    bad_evaluator,
);

// Keep the raw objects until save. Moving between cases must not parse, reformat or discard them.
#[derive(Clone)]
struct Case {
    id: Option<String>,
    name: String,
    inputs: String,
    expected: Option<String>,
    annotations: String,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            id: None,
            name: String::new(),
            inputs: "{}".into(),
            expected: None,
            annotations: "{}".into(),
        }
    }
}

impl From<&TestCase> for Case {
    fn from(case: &TestCase) -> Self {
        Self {
            id: Some(case.id.clone()),
            name: case.name.clone(),
            inputs: serde_json::to_string(&case.inputs).expect("string map"),
            expected: case.expected_output.clone(),
            annotations: case.annotations.to_string(),
        }
    }
}

impl Case {
    fn input(&self, w: &CopyText) -> Result<TestCaseInput, &'static str> {
        if self.name.trim().is_empty() {
            return Err(w.required);
        }
        let inputs: BTreeMap<String, String> =
            serde_json::from_str(&self.inputs).map_err(|_| w.bad_inputs)?;
        if inputs.keys().any(|key| key.trim().is_empty()) {
            return Err(w.bad_inputs);
        }
        let annotations: Value =
            serde_json::from_str(&self.annotations).map_err(|_| w.bad_annotations)?;
        if !annotations.is_object() {
            return Err(w.bad_annotations);
        }
        Ok(TestCaseInput {
            id: self.id.clone(),
            name: self.name.clone(),
            inputs,
            expected_output: self.expected.clone(),
            annotations,
        })
    }
}

#[derive(Clone, Copy)]
struct Sets {
    play: Play,
    w: &'static CopyText,
    list: Signal<Vec<TestSet>>,
    selected: Signal<Option<usize>>,
    name: Signal<String>,
    cases: Signal<Vec<Case>>,
    current: Signal<usize>,
    edits: Signal<u64>,
}

impl Play {
    pub(super) fn sets(self) -> View {
        let sets = Sets {
            play: self,
            w: self
                .editor
                .with(|editor| CopyText::for_tag(editor.panel.language.get())),
            list: signal(Vec::new()),
            selected: signal(None),
            name: signal(String::new()),
            cases: signal_with(vec![Case::default()], SignalEquals::Never),
            current: signal(0),
            edits: signal(0),
        };
        self.task(api::test_set_list, move |items| sets.list.set(items));
        column()
            .child(sets.evaluator())
            .child(sets.picker())
            .child(
                self.form
                    .input("sets-name", sets.w.set_name, sets.name, 0., move |value| {
                        sets.name.set(value.to_owned());
                        sets.changed();
                    }),
            )
            .child(sets.navigation())
            .child(sets.fields())
            .child(
                row().child(
                    self.form
                        .button("sets-save", sets.w.save, move || sets.save())
                        .disabled(self.busy)
                        .bg(rgb(self.form.design.colors.rail)),
                ),
            )
            .child(sets.exchange())
    }
}

impl Sets {
    fn changed(self) {
        self.edits.update(|n| *n += 1);
        if !self.play.busy.get_untracked() {
            self.play.notice.set(String::new());
        }
    }

    fn picker(self) -> impl IntoElement {
        let f = self.play.form;
        let pending = signal(None::<Option<usize>>);
        let choose = move |index| {
            if !self.play.busy.get_untracked() && self.selected.get_untracked() != index {
                if self.edits.get_untracked() != 0 {
                    pending.set(Some(index));
                } else {
                    self.select(index);
                }
            }
        };
        dynamic(move || {
            if let Some(index) = pending.get() {
                return row()
                    .child(text(f.w.unsaved))
                    .child(f.button("sets-keep", f.w.keep, move || pending.set(None)))
                    .child(
                        f.button("sets-discard", f.w.discard, move || {
                            pending.set(None);
                            self.select(index);
                        })
                        .disabled(self.play.busy),
                    );
            }
            self.list.with(|items| {
                let mut choices = row().child(
                    f.choice(
                        "sets-new",
                        self.w.new_set,
                        move || self.selected.get().is_none(),
                        move || choose(None),
                    )
                    .disabled(self.play.busy),
                );
                for (i, item) in items.iter().enumerate() {
                    choices = choices.child(
                        f.choice(
                            &format!("sets-select-{i}"),
                            format!("{} ({})", item.name, item.cases.len()),
                            move || self.selected.get() == Some(i),
                            move || choose(Some(i)),
                        )
                        .disabled(self.play.busy),
                    );
                }
                choices
            })
        })
    }

    fn select(self, index: Option<usize>) {
        self.list.with_untracked(|items| {
            let set = index.map(|i| &items[i]);
            self.name
                .set(set.map(|s| s.name.clone()).unwrap_or_default());
            self.cases.set(match set {
                Some(s) if !s.cases.is_empty() => s.cases.iter().map(Case::from).collect(),
                _ => vec![Case::default()],
            });
        });
        self.selected.set(index);
        self.edits.set(0);
        self.current.set(0);
        self.play.notice.set(String::new());
    }

    fn navigation(self) -> View {
        let f = self.play.form;
        let current = self.current;
        let len = computed(move || self.cases.with(Vec::len));
        let mut buttons = row().child(
            text(move || format!("{} {} / {}", self.w.case, current.get() + 1, len.get()))
                .test_id("sets-position")
                .accessibility_live_region(|| LiveRegion::Polite),
        );
        for (id, caption, forward, reorder) in [
            ("sets-prev", f.l.previous, false, false),
            ("sets-next", f.l.next, true, false),
            ("sets-up", f.l.up, false, true),
            ("sets-down", f.l.down, true, true),
        ] {
            let blocked = move || {
                self.play.busy.get()
                    || if forward {
                        current.get() + 1 == len.get()
                    } else {
                        current.get() == 0
                    }
            };
            buttons = buttons.child(
                f.button(id, caption, move || {
                    if blocked() {
                        return;
                    }
                    let from = current.get_untracked();
                    let to = if forward { from + 1 } else { from - 1 };
                    if reorder {
                        self.cases.update(|items| items.swap(from, to));
                        self.changed();
                    }
                    current.set(to);
                })
                .disabled(blocked),
            );
        }
        buttons
            .child(
                f.button("sets-add", self.w.add_case, move || {
                    let index = len.get();
                    if self.play.busy.get_untracked() {
                        return;
                    }
                    if index == 1000 {
                        return self.play.notice.set(self.w.limit.into());
                    }
                    self.cases.update(|items| items.push(Case::default()));
                    current.set(index);
                    self.changed();
                })
                .disabled(self.play.busy),
            )
            .child(
                f.button("sets-remove", f.l.remove, move || {
                    let index = current.get_untracked();
                    if self.play.busy.get_untracked() || len.get() == 1 {
                        return;
                    }
                    current.set(index.min(len.get() - 2));
                    self.cases.update(|items| {
                        items.remove(index);
                    });
                    self.changed();
                })
                .disabled(move || self.play.busy.get() || len.get() == 1),
            )
    }

    fn fields(self) -> View {
        let f = self.play.form;
        let w = self.w;
        let field = move |id: &str,
                          caption: &'static str,
                          height: f32,
                          read: fn(&Case) -> String,
                          write: fn(&mut Case, &str)| {
            f.input(
                id,
                caption,
                move || self.cases.with(|items| read(&items[self.current.get()])),
                height,
                move |s| {
                    self.cases
                        .update(|items| write(&mut items[self.current.get_untracked()], s));
                    self.changed();
                },
            )
        };
        column()
            .child(field(
                "sets-case-name",
                w.case_name,
                0.,
                |c| c.name.clone(),
                |c, s| c.name = s.into(),
            ))
            .child(field(
                "sets-inputs",
                w.inputs,
                72.,
                |c| c.inputs.clone(),
                |c, s| c.inputs = s.into(),
            ))
            .child(field(
                "sets-expected",
                w.expected,
                72.,
                |c| c.expected.clone().unwrap_or_default(),
                |c, s| c.expected = Some(s.into()),
            ))
            .child(dynamic(move || {
                self.cases
                    .with(|items| {
                        items[self.current.get()]
                            .expected
                            .as_deref()
                            .is_none_or(str::is_empty)
                    })
                    .then(|| {
                        row().child(f.choice(
                            "sets-empty",
                            w.empty,
                            move || {
                                self.cases
                                    .with(|items| items[self.current.get()].expected.is_some())
                            },
                            move || {
                                self.cases.update(|items| {
                                    let value = &mut items[self.current.get_untracked()].expected;
                                    *value = value.is_none().then(String::new);
                                });
                                self.changed();
                            },
                        ))
                    })
            }))
            .child(field(
                "sets-annotations",
                w.annotations,
                72.,
                |c| c.annotations.clone(),
                |c, s| c.annotations = s.into(),
            ))
    }

    fn save(self) {
        let name = self.name.get_untracked();
        if name.trim().is_empty() {
            return self
                .play
                .notice
                .set(format!("{}: {}", self.w.set_name, self.w.required));
        }
        let cases = self.cases.with_untracked(|items| {
            items
                .iter()
                .enumerate()
                .map(|(i, c)| c.input(self.w).map_err(|e| (i, e)))
                .collect::<Result<Vec<_>, _>>()
        });
        let cases = match cases {
            Ok(cases) => cases,
            Err((index, message)) => {
                self.current.set(index);
                return self
                    .play
                    .notice
                    .set(format!("{} {}: {message}", self.w.case, index + 1));
            }
        };
        let selected = self.selected.get_untracked();
        let id = selected.map(|index| self.list.with_untracked(|items| items[index].id.clone()));
        let edits = self.edits.get_untracked();
        self.submit(
            self.w.invalid,
            move |state| api::test_set_save(TestSetInput { id, name, cases }, state),
            move |saved| {
                // Structural actions are disabled while saving. New keystrokes still belong to this set.
                self.cases.update(|items| {
                    for (draft, case) in items.iter_mut().zip(&saved.cases) {
                        draft.id = Some(case.id.clone());
                    }
                });
                self.list.update(|items| match selected {
                    Some(index) => items[index] = saved,
                    None => {
                        self.selected.set(Some(items.len()));
                        items.push(saved);
                    }
                });
                let status = if self.edits.get_untracked() == edits {
                    self.edits.set(0);
                    self.play.form.w.saved
                } else {
                    self.play.form.w.unsaved
                };
                self.play.notice.set(status.into());
            },
        );
    }

    fn exchange(self) -> View {
        let f = self.play.form;
        let json = signal(String::new());
        let edited = signal(false);
        let export = f
            .button("sets-export", self.w.export, move || {
                let Some(index) = self.selected.get_untracked() else {
                    return;
                };
                let id = self.list.with_untracked(|items| items[index].id.clone());
                edited.set(false);
                self.play.task(
                    move |state| api::test_set_export(id, state),
                    move |raw| {
                        // Never replace JSON typed or pasted while the export was being read.
                        if !edited.get_untracked() {
                            json.set(raw);
                        }
                    },
                );
            })
            .disabled(move || self.play.busy.get() || self.selected.get().is_none());
        let import = f
            .button("sets-import", self.w.import, move || {
                let raw = json.get_untracked();
                self.submit(
                    self.w.bad_import,
                    move |state| api::test_set_import(raw, state),
                    move |saved| {
                        let index = self.list.with_untracked(Vec::len);
                        self.list.update(|items| items.push(saved));
                        if self.edits.get_untracked() == 0 {
                            self.select(Some(index));
                        }
                        self.play.notice.set(f.w.saved.into());
                    },
                );
            })
            .disabled(self.play.busy);
        column()
            .child(f.input("sets-json", self.w.json, json, 128., move |value| {
                edited.set(true);
                json.set(value.to_owned());
            }))
            .child(row().child(export).child(import))
    }

    fn submit<T: Send + 'static>(
        self,
        invalid: &'static str,
        work: impl FnOnce(&AppState) -> Result<T, AppError> + Send + 'static,
        finish: impl FnOnce(T) + 'static,
    ) {
        self.play.task(
            move |state| match work(state) {
                Err(error) if error.code == ErrorCode::Validation => Ok(None),
                result => result.map(Some),
            },
            move |result| match result {
                Some(value) => finish(value),
                None => self.play.notice.set(invalid.into()),
            },
        );
    }
}
