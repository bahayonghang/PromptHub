use super::*;

impl Cells {
    pub(super) fn pending(self) -> View {
        let pending = self.detail.with(|detail| {
            detail
                .cells
                .iter()
                .filter(|cell| {
                    cell.results
                        .iter()
                        .any(|result| result.kind == "manual" && result.skipped)
                })
                .count()
        });
        row().child(
            text(format!("{}: {pending}", self.words.pending))
                .test_id("review-pending")
                .accessibility_live_region(|| LiveRegion::Polite),
        )
    }

    pub(super) fn manual(
        self,
        cell: &EvaluationCell,
        result: &EvaluationResult,
        index: usize,
    ) -> View {
        let play = self.matrix.play;
        let form = play.form;
        let decision = signal(None);
        let context = self.matrix.catalog.with(|catalog| {
            let name = catalog
                .evaluators
                .iter()
                .find(|e| e.id == result.evaluator_id)
                .map(|e| &e.name)
                .unwrap_or(&result.evaluator_id);
            format!("{} · {name}", cell.sort_order + 1)
        });
        let mut decision_track = form
            .segmented_track()
            .test_id(&format!("review-decision-{index}"));
        for (id, caption, passed) in [
            ("pass", self.words.pass, true),
            ("fail", self.words.fail, false),
        ] {
            decision_track = decision_track.child(
                form.segment(
                    &format!("review-{id}-{index}"),
                    caption,
                    move || decision.get() == Some(passed),
                    move || {
                        if !play.busy.get_untracked() {
                            decision.set(Some(passed));
                        }
                    },
                )
                .label(format!("{caption} · {context}"))
                .disabled(play.busy),
            );
        }
        let cell_id = cell.id.clone();
        let evaluator = result.evaluator_id.clone();
        let disabled = move || play.busy.get() || decision.get().is_none();
        row()
            .child(decision_track)
            .child(
                form.primary_button(&format!("review-save-{index}"), form.w.save, move || {
                    if let Some(passed) = decision.get_untracked()
                        && !play.busy.get_untracked()
                    {
                        self.save(cell_id.clone(), evaluator.clone(), passed);
                    }
                })
                .label(format!("{} · {context}", form.w.save))
                .disabled(disabled),
            )
            .child(
                form.button(
                    &format!("review-cancel-{index}"),
                    form.w.cancel,
                    move || {
                        if !play.busy.get_untracked() {
                            decision.set(None);
                            play.notice.set(String::new());
                            // Cancel is now disabled. Keep keyboard navigation in the matrix.
                            let slot = self.selected.get_untracked() % PAGE;
                            self.targets.with(|targets| targets[slot].focus());
                        }
                    },
                )
                .label(format!("{} · {context}", form.w.cancel))
                .disabled(disabled),
            )
    }

    fn save(self, cell: String, evaluator: String, passed: bool) {
        let matrix = self.matrix;
        let play = matrix.play;
        let access = play.access;
        play.task(
            move |state| {
                Ok(api::manual_result_at(
                    cell, evaluator, passed, access, state,
                ))
            },
            move |result| match result {
                Ok(saved) => self.load(
                    move |state| api::matrix_get(saved.evaluation_run_id, state),
                    move |detail| self.refresh(detail),
                ),
                Err(error)
                    if matches!(
                        error.code,
                        ErrorCode::NotFound | ErrorCode::Unauthorized | ErrorCode::Locked
                    ) =>
                {
                    self.unavailable()
                }
                Err(_) => play.notice.set(self.words.failed.into()),
            },
        );
    }

    fn refresh(self, detail: EvaluationRunDetail) {
        let matrix = self.matrix;
        let selected = self.selected.get_untracked();
        let picks = self.picks.get_untracked();
        let retained = self.detail.with(|previous| {
            detail.run.id == previous.run.id
                && std::iter::once(selected)
                    .chain(picks.into_iter().flatten())
                    .all(|index| {
                        detail
                            .cells
                            .get(index)
                            .is_some_and(|cell| cell.id == previous.cells[index].id)
                    })
        });
        if !retained {
            return self.unavailable();
        }
        matrix.records.with(|records| {
            if let Some(item) = records.iter_mut().find(|run| run.id == detail.run.id) {
                *item = detail.run.clone();
            }
        });
        matrix.play.clear();
        matrix.restore.replace(Selection {
            current: selected,
            picks,
        });
        matrix.detail.set(Some(Rc::new(detail)));
    }
}
