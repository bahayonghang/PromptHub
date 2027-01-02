use super::*;
use crate::controls::focus_ref;
use std::fmt::Write;

crate::catalog!(
    ReviewText,
    "review",
    pick,
    selected,
    cell,
    outputs,
    inputs,
    checks,
    unavailable,
    pending,
    pass,
    fail,
    missing,
    failed
);

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Cell,
    Outputs,
    Inputs,
    Checks,
}

pub(super) struct Compared {
    cell: EvaluationCell,
    child: Option<PromptRun>,
}

impl Cells {
    // Play::task fences delivery to the mounted editor and its authorization.
    // Invalidate the comparison on read errors, including after a committed write.
    pub(super) fn load<T: Send + 'static>(
        self,
        work: impl FnOnce(&AppState) -> Result<T, AppError> + Send + 'static,
        finish: impl FnOnce(T) + 'static,
    ) {
        self.matrix.play.task(
            move |state| Ok(work(state)),
            move |result| match result {
                Ok(value) => finish(value),
                Err(_) => self.unavailable(),
            },
        );
    }

    pub(super) fn unavailable(self) {
        self.matrix.play.clear();
        self.matrix.play.notice.set(self.words.missing.into());
        self.matrix.detail.set(None);
    }

    pub(super) fn pick(self, index: usize, target: ElementRef) {
        let play = self.matrix.play;
        if play.busy.get_untracked() || !play.form.live() || play.form.composing.get_untracked() {
            return;
        }
        self.select(index, Some(target));
        self.picks.update(|pair| {
            let [first, second] = *pair;
            *pair = if first == Some(index) {
                [second, None]
            } else if second == Some(index) {
                [first, None]
            } else if first.is_none() {
                [Some(index), None]
            } else {
                [second.or(first), Some(index)]
            };
        });
    }

    pub(super) fn switcher(self) -> View {
        let w = self.words;
        let play = self.matrix.play;
        let mut mode_track = play.form.segmented_track().test_id("review-mode-segmented");
        for (id, caption, mode) in [
            ("review-cell", w.cell, Mode::Cell),
            ("review-outputs", w.outputs, Mode::Outputs),
            ("review-inputs", w.inputs, Mode::Inputs),
            ("review-checks", w.checks, Mode::Checks),
        ] {
            mode_track = mode_track.child(
                play.form
                    .segment(
                        id,
                        caption,
                        move || self.mode.get() == mode,
                        move || {
                            if !play.busy.get_untracked() {
                                self.show(mode);
                            }
                        },
                    )
                    .disabled(move || {
                        play.busy.get() || (mode != Mode::Cell && self.picks.get()[0].is_none())
                    }),
            );
        }
        row()
            .child(
                text(move || {
                    let ids = self
                        .picks
                        .get()
                        .into_iter()
                        .flatten()
                        .map(|i| (i + 1).to_string())
                        .collect::<Vec<_>>();
                    format!(
                        "{}: {}",
                        w.selected,
                        if ids.is_empty() {
                            play.form.l.none.into()
                        } else {
                            ids.join(", ")
                        }
                    )
                })
                .text_sm()
                .tabular_nums()
                .test_id("review-picked")
                .accessibility_live_region(|| LiveRegion::Polite),
            )
            .child(mode_track)
    }

    pub(super) fn show(self, mode: Mode) {
        let play = self.matrix.play;
        play.clear();
        self.compared.set(None);
        self.mode.set(mode);
        if mode == Mode::Cell {
            return;
        }
        let (matrix_id, ids) = self.detail.with(|data| {
            let ids = self
                .picks
                .get_untracked()
                .map(|index| index.map(|i| data.cells[i].id.clone()));
            (data.run.id.clone(), ids)
        });
        // Resolve the recorded cell and child together. A deleted selection must
        // never slide onto the next row or inherit an earlier comparison.
        self.load(
            move |state| {
                let mut detail = api::matrix_get(matrix_id, state)?;
                let mut pair = Vec::with_capacity(2);
                for id in ids.into_iter().flatten() {
                    let index = detail
                        .cells
                        .iter()
                        .position(|cell| cell.id == id)
                        .ok_or_else(|| AppError::not_found("missing comparison cell"))?;
                    let cell = detail.cells.swap_remove(index);
                    let child = cell
                        .prompt_run_id
                        .as_ref()
                        .map(|id| api::run_get(id.clone(), state))
                        .transpose()?;
                    if child.as_ref().is_some_and(|run| {
                        run.prompt_revision_id != cell.prompt_revision_id
                            || run.profile_revision_id != cell.profile_revision_id
                    }) {
                        return Err(AppError::not_found("mismatched comparison run"));
                    }
                    pair.push(Compared { cell, child });
                }
                Ok(pair)
            },
            move |pair| self.compared.set(Some(Rc::new(pair))),
        );
    }

    pub(super) fn comparison(self, mode: Mode) -> View {
        let mut body = view().flex_row().flex_wrap().gap_3();
        let Some(pair) = self.compared.get() else {
            return body;
        };
        let form = self.matrix.play.form;
        let prefix = match mode {
            Mode::Outputs => "output",
            Mode::Inputs => "input",
            Mode::Checks => "check",
            Mode::Cell => unreachable!(),
        };
        let picks = self.picks.get().into_iter().flatten();
        for (index, (item, selected)) in pair.iter().zip(picks).enumerate() {
            let value = SharedString::from(self.readout(mode, item));
            let keys = [Key::PageUp, Key::PageDown, Key::Home, Key::End];
            let open = form
                .button(
                    &format!("review-cell-{index}"),
                    format!("{} · {}", self.words.cell, selected + 1),
                    move || {
                        let target = (self.page.get_untracked() == selected / PAGE)
                            .then(|| self.targets.with(|targets| targets[selected % PAGE]));
                        self.select(selected, target);
                    },
                )
                .disabled(self.matrix.play.busy);
            body = body.child(
                form.lane().child(row().child(open)).child(
                    form.reading_well()
                        .test_id(&format!("review-{prefix}-{index}"))
                        .accessible(true)
                        .role(AccessibilityRole::Text)
                        .label(value.clone())
                        .element_ref(&focus_ref())
                        .focusable(true)
                        .focus_visible(|s| {
                            s.outline(px(2.))
                                .outline_offset(px(2.))
                                .outline_color(move || rgb(form.design.get().colors.focus()))
                        })
                        .capture_keys(KeyCapture::keys(keys.into_iter().map(|key| Keystroke {
                            key,
                            modifiers: Default::default(),
                        })))
                        .on_key_down(move |event: &KeyEvent| {
                            if !event.default_prevented || event.is_composing || !form.live() {
                                return;
                            }
                            let next = match event.key.as_str() {
                                "PageUp" => (form.offset.get() - 160.).max(0.),
                                "PageDown" => form.offset.get() + 160.,
                                "Home" => 0.,
                                "End" => return form.scroll.scroll_to_end(false),
                                _ => return,
                            };
                            form.scroll.scroll_to(point(px(0.), px(next)), false);
                        })
                        .p_3()
                        .child(text(value).font_family(CODE_FONT).max_w_full()),
                ),
            );
        }
        body
    }

    fn readout(self, mode: Mode, item: &Compared) -> String {
        let matrix = self.matrix;
        let cell = &item.cell;
        let mut value = self.detail.with(|d| matrix.caption(&d.run, cell));
        matrix.play.profiles.with_untracked(|profiles| {
            if let Some(profile) = profiles.iter().find(|p| p.id == cell.profile_revision_id) {
                let _ = write!(value, "\n{} · {}", profile.provider, profile.model);
                if let Some(endpoint) = &profile.endpoint {
                    let _ = write!(value, " · {endpoint}");
                }
            }
        });
        if let Some(message) = &cell.error {
            let _ = write!(value, "\n{}", matrix.play.w.failure(message));
        }
        let Some(child) = &item.child else {
            let _ = write!(value, "\n{}", matrix.words.no_child);
            return value;
        };
        let _ = write!(value, "\n{} · {}", child.started_at, child.id);
        match mode {
            Mode::Outputs => {
                let output = child.output.as_deref().unwrap_or(self.words.unavailable);
                let _ = write!(value, "\n\n{output}");
            }
            Mode::Inputs => {
                for (key, input) in &child.inputs {
                    let _ = write!(value, "\n{key}: {input}");
                }
                for message in &child.rendered_messages {
                    let _ = write!(value, "\n\n{}: {}", message.role, message.content);
                }
            }
            Mode::Checks => {
                if cell.results.is_empty() {
                    let _ = write!(value, "\n{}", matrix.play.form.l.none);
                }
                for result in &cell.results {
                    let _ = write!(
                        value,
                        "\n\n{}\n{}",
                        matrix.assessment(result),
                        matrix.evidence_text(result)
                    );
                }
            }
            Mode::Cell => unreachable!(),
        }
        value
    }
}
