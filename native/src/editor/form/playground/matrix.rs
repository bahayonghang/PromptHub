mod cells;
mod evidence;
mod execution;

use super::*;
use prompthub_core::models::{
    EvaluationMatrixInput, EvaluationRun, EvaluationRunDetail, EvaluatorConfig, TestSet,
};
use std::collections::BTreeSet;

crate::catalog!(
    MatrixText,
    "matrix",
    test_set,
    cases,
    checks,
    missing,
    choose,
    execute,
    cells,
    processed,
    failed,
    passed,
    skipped,
    pending,
    reused,
    child,
    no_child,
    score,
    navigate,
    history,
    retry,
    retry_of,
    back,
    changed,
    awaiting,
    no_expected,
    no_needle,
    exact_output,
    must_contain,
    observed,
    required,
    non_finite,
);

struct Catalog {
    revisions: Vec<Revision>,
    sets: Vec<TestSet>,
    evaluators: Vec<EvaluatorConfig>,
}

type Picks = Signal<BTreeSet<usize>>;

#[derive(Default)]
struct Selection {
    current: usize,
    picks: [Option<usize>; 2],
}

#[derive(Clone, Copy)]
struct Matrix {
    play: Play,
    owner: Owner,
    words: &'static MatrixText,
    catalog: Stored<Rc<Catalog>>,
    records: Stored<Vec<EvaluationRun>>,
    set: Signal<Option<usize>>,
    revisions: Picks,
    profiles: Picks,
    evaluators: Picks,
    active: Signal<bool>,
    stopping: Signal<bool>,
    cancel: Stored<Option<stream::Slot>>,
    progress: Signal<String>,
    child: Signal<Option<String>>,
    detail: Signal<Option<Rc<EvaluationRunDetail>>>,
    restore: Stored<Selection>,
    source: Stored<Option<String>>,
}

impl Play {
    pub(super) fn matrix(self) -> View {
        let words = self
            .editor
            .with(|editor| MatrixText::for_tag(editor.panel.language.get()));
        let prompt = self.prompt.with(|id| id.clone());
        let ready = signal_with(None, SignalEquals::Never);
        let records = stored(Vec::new());
        self.task(
            move |state| {
                let revisions = saved_versions(prompt, state)?;
                let mut history = api::matrix_list(state)?;
                history.retain(|run| {
                    run.prompt_revision_ids
                        .iter()
                        .all(|id| revisions.iter().any(|r| &r.id == id))
                });
                let catalog = Catalog {
                    revisions,
                    sets: api::test_set_list(state)?,
                    evaluators: api::evaluator_list(state)?,
                };
                Ok((catalog, history))
            },
            move |(catalog, history)| {
                records.replace(history);
                ready.set(Some(Rc::new(catalog)));
            },
        );
        column().child(dynamic(move || {
            ready.get().map(|catalog| {
                let matrix = Matrix {
                    play: self,
                    owner: Owner::current(),
                    words,
                    catalog: stored(catalog),
                    records,
                    set: signal(None),
                    revisions: signal(BTreeSet::new()),
                    profiles: signal(BTreeSet::new()),
                    evaluators: signal(BTreeSet::new()),
                    active: signal(false),
                    stopping: signal(false),
                    cancel: stored(None),
                    progress: signal(String::new()),
                    child: signal(None),
                    detail: signal_with(None, SignalEquals::Never),
                    restore: stored(Selection::default()),
                    source: stored(None),
                };
                column().child(dynamic(move || {
                    if matrix.active.get() {
                        matrix.running()
                    } else if let Some(detail) = matrix.detail.get() {
                        matrix.results(detail)
                    } else {
                        matrix.setup()
                    }
                }))
            })
        }))
    }
}

impl Matrix {
    fn status(self, status: &str) -> &'static str {
        match status {
            "pending" => self.words.pending,
            "skipped" => self.words.skipped,
            _ => self.play.status(status),
        }
    }

    fn summary(self, run: &EvaluationRun) -> String {
        format!(
            "{} · {}: {}/{} · {}: {}",
            self.status(&run.status),
            self.words.processed,
            run.completed_cells,
            run.total_cells,
            self.words.failed,
            run.failed_cells
        )
    }

    fn toggle(self, picks: Picks, index: usize, id: &str, caption: String) -> View {
        let play = self.play;
        play.form
            .chip_toggle(
                id,
                caption,
                move || picks.with(|p| p.contains(&index)),
                move || {
                    if !play.busy.get_untracked() {
                        picks.update(|p| {
                            if !p.remove(&index) {
                                p.insert(index);
                            }
                        });
                    }
                },
            )
            .disabled(play.busy)
    }

    fn setup(self) -> View {
        let play = self.play;
        let w = self.words;
        let mut body = view()
            .min_w(px(0.))
            .flex_col()
            .gap_4()
            .child(play.form.muted_note(play.w.saved_only));
        let catalog = self.catalog.with(|data| data.clone());
        let mut sets_row = row();
        for (i, set) in catalog.sets.iter().enumerate() {
            let empty = set.cases.is_empty();
            sets_row = sets_row.child(
                play.form
                    .chip_toggle(
                        &format!("matrix-set-{i}"),
                        format!("{} · {}: {}", set.name, w.cases, set.cases.len()),
                        move || self.set.get() == Some(i),
                        move || {
                            if !empty && !play.busy.get_untracked() {
                                self.set.set(Some(i));
                            }
                        },
                    )
                    .disabled(move || empty || play.busy.get()),
            );
        }
        let sets = view()
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(play.form.section_heading(w.test_set))
            .child(sets_row);
        let mut revisions_row = row();
        for (i, r) in catalog.revisions.iter().enumerate() {
            if r.private && !play.access.is_unlocked() {
                revisions_row = revisions_row.child(
                    play.form
                        .muted_note(format!("v{} · {}", r.version, play.w.unlock)),
                );
                continue;
            }
            revisions_row = revisions_row.child(self.toggle(
                self.revisions,
                i,
                &format!("matrix-revision-{i}"),
                format!("v{}", r.version),
            ));
        }
        let revisions = view()
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(play.form.section_heading(play.w.revision))
            .child(revisions_row);
        let profiles = play.profiles.with_untracked(|items| {
            let mut profiles_row = row();
            for (i, p) in items.iter().enumerate() {
                let destination = p.endpoint.as_deref().unwrap_or(play.w.offline);
                profiles_row = profiles_row.child(self.toggle(
                    self.profiles,
                    i,
                    &format!("matrix-profile-{i}"),
                    format!("{} v{} · {} · {destination}", p.name, p.revision, p.model),
                ));
            }
            view()
                .min_w(px(0.))
                .flex_col()
                .gap_2()
                .child(play.form.section_heading(play.w.profiles))
                .child(profiles_row)
        });
        let mut checks_row = row();
        for (i, evaluator) in catalog.evaluators.iter().enumerate() {
            checks_row = checks_row.child(self.toggle(
                self.evaluators,
                i,
                &format!("matrix-evaluator-{i}"),
                format!(
                    "{} · {} · {}",
                    evaluator.name,
                    self.kind(&evaluator.kind),
                    evaluator.config
                ),
            ));
        }
        let checks = view()
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(play.form.section_heading(w.checks))
            .child(checks_row);
        body = body
            .child(sets)
            .child(revisions)
            .child(profiles)
            .child(checks)
            .child(play.form.divider());
        if catalog.sets.iter().all(|s| s.cases.is_empty())
            || catalog.evaluators.is_empty()
            || play.profiles.with_untracked(Vec::is_empty)
        {
            body = body.child(play.form.muted_note(w.missing));
        } else {
            let count = computed(move || {
                let Some(set) = self.set.get() else { return 0 };
                if self.evaluators.with(BTreeSet::is_empty) {
                    return 0;
                }
                self.revisions.with(BTreeSet::len)
                    * self.profiles.with(BTreeSet::len)
                    * catalog.sets[set].cases.len()
            });
            body = body.child(
                row()
                    .child(
                        play.form
                            .primary_button("matrix-run", w.execute, move || {
                                if count.get_untracked() > 0 {
                                    self.start(None, count.get_untracked());
                                }
                            })
                            .disabled(move || play.busy.get() || count.get() == 0),
                    )
                    .child(
                        text(move || {
                            if count.get() == 0 {
                                w.choose.to_owned()
                            } else {
                                format!("{}: {}", w.cells, count.get())
                            }
                        })
                        .text_sm()
                        .tabular_nums(),
                    ),
            );
        }
        self.records.with(|records| {
            if !records.is_empty() {
                let mut history = view()
                    .min_w(px(0.))
                    .flex_col()
                    .gap_2()
                    .child(play.form.section_heading(w.history));
                for (index, run) in records.iter().enumerate() {
                    let id = run.id.clone();
                    let caption =
                        format!("{} · {} · {}", run.started_at, self.summary(run), run.id);
                    history = history.child(
                        play.form
                            .button(&format!("matrix-record-{index}"), caption, move || {
                                let id = id.clone();
                                play.task(
                                    move |state| api::matrix_get(id, state),
                                    move |record| {
                                        self.source.replace(None);
                                        self.detail.set(Some(Rc::new(record)));
                                    },
                                );
                            })
                            .w_full()
                            .justify_start()
                            .disabled(play.busy),
                    );
                }
                body = body.child(play.form.divider()).child(history);
            }
            body
        })
    }

    // Index order is the visible order, independent of the order of clicks.
    fn input(self) -> EvaluationMatrixInput {
        self.catalog.with(|data| EvaluationMatrixInput {
            test_set_id: data.sets[self.set.get_untracked().unwrap()].id.clone(),
            prompt_revision_ids: self.revisions.with_untracked(|picks| {
                picks
                    .iter()
                    .map(|&i| data.revisions[i].id.clone())
                    .collect()
            }),
            profile_revision_ids: self.play.profiles.with_untracked(|profiles| {
                self.profiles
                    .with_untracked(|picks| picks.iter().map(|&i| profiles[i].id.clone()).collect())
            }),
            evaluator_ids: self.evaluators.with_untracked(|picks| {
                picks
                    .iter()
                    .map(|&i| data.evaluators[i].id.clone())
                    .collect()
            }),
        })
    }
}
