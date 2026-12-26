use super::*;
use nsh_core::{
    element::after_render,
    keymap::{Key, Keystroke},
};
use prompthub_core::models::EvaluationCell;
use std::sync::LazyLock;

const PAGE: usize = 8;

#[derive(Clone, Copy)]
struct Cells {
    matrix: Matrix,
    detail: Stored<Rc<EvaluationRunDetail>>,
    selected: Signal<usize>,
    page: Memo<usize>,
    last: usize,
}

impl Matrix {
    pub(super) fn results(self, detail: Rc<EvaluationRunDetail>) -> View {
        let play = self.play;
        let run = &detail.run;
        let w = self.words;
        let mut body = column()
            .child(
                label(self.summary(run))
                    .test_id("matrix-summary")
                    .accessibility_live_region(|| LiveRegion::Polite),
            )
            .child(text(format!(
                "{} · {} · {}",
                run.started_at, run.id, run.runtime_version
            )));
        if let Some(id) = self.source.with(|source| source.clone()) {
            body = body.child(text(format!("{}: {id}", w.retry_of)).test_id("matrix-source"));
        }
        let catalog = self.catalog.with(|data| data.clone());
        let set = catalog.sets.iter().find(|s| s.id == run.test_set_id);
        let mut controls = row().child(
            play.form
                .button("matrix-back", w.back, move || {
                    if !play.busy.get_untracked() {
                        play.clear();
                        self.detail.set(None);
                    }
                })
                .disabled(play.busy),
        );
        if let Some(set) = set {
            let changed = set.updated_at > run.started_at;
            let context = text(format!(
                "{}: {} · {}: {}",
                if changed { w.changed } else { w.test_set },
                set.name,
                w.cases,
                set.cases.len()
            ));
            body = body.child(if changed {
                context.test_id("matrix-changed")
            } else {
                context
            });
            if run.status != "running" && !set.cases.is_empty() {
                let count = run.prompt_revision_ids.len()
                    * run.profile_revision_ids.len()
                    * set.cases.len();
                let id = run.id.clone();
                controls = controls.child(
                    play.form
                        .button("matrix-retry", w.retry, move || {
                            self.start(Some(id.clone()), count);
                        })
                        .disabled(play.busy),
                );
            }
        }
        body = play.profiles.with_untracked(|profiles| {
            for profile in profiles
                .iter()
                .filter(|p| run.profile_revision_ids.contains(&p.id))
            {
                if let Some(endpoint) = &profile.endpoint {
                    body = body.child(text(format!(
                        "{} v{} · {} · {endpoint}",
                        profile.name, profile.revision, profile.model
                    )));
                }
            }
            body
        });
        body = body.child(controls);
        let Some(last) = detail.cells.len().checked_sub(1) else {
            return body;
        };
        let selected = signal(0);
        let cells = Cells {
            matrix: self,
            detail: stored(detail),
            selected,
            page: computed(move || selected.get() / PAGE),
            last,
        };
        body.child(text(w.navigate))
            .child(dynamic(move || cells.rows()))
            .child(dynamic(move || cells.evidence()))
            .child(play.detail())
    }

    fn caption(self, run: &EvaluationRun, cell: &EvaluationCell) -> String {
        let w = self.words;
        let data = self.catalog.with(|data| data.clone());
        let version = data
            .revisions
            .iter()
            .find(|r| r.id == cell.prompt_revision_id)
            .map(|r| format!("v{}", r.version))
            .unwrap_or_else(|| cell.prompt_revision_id.clone());
        let profile = self.play.profiles.with_untracked(|profiles| {
            profiles
                .iter()
                .find(|p| p.id == cell.profile_revision_id)
                .map(|p| format!("{} v{}", p.name, p.revision))
                .unwrap_or_else(|| cell.profile_revision_id.clone())
        });
        // Test sets can be edited in place. Never present a renamed case as
        // historical evidence; its recorded ID remains authoritative.
        let case = data
            .sets
            .iter()
            .find(|s| s.id == run.test_set_id && s.updated_at <= run.started_at)
            .and_then(|s| s.cases.iter().find(|c| c.id == cell.test_case_id))
            .map(|c| &c.name)
            .unwrap_or(&cell.test_case_id);
        let mut caption = format!(
            "{}. {version} · {profile} · {case} · {}",
            cell.sort_order + 1,
            self.status(&cell.status)
        );
        if cell
            .results
            .iter()
            .any(|result| result.passed == Some(false))
        {
            caption.push_str(&format!(" · {}", w.failed));
        }
        if cell.cache_hit {
            caption.push_str(&format!(" · {}", w.reused));
        }
        caption
    }
}

impl Cells {
    fn select(self, index: usize, target: Option<ElementRef>) {
        let play = self.matrix.play;
        if play.busy.get_untracked() || !play.form.live() || play.form.composing.get_untracked() {
            return;
        }
        if index != self.selected.get_untracked() {
            play.clear();
            self.selected.set(index);
        }
        if let Some(target) = target {
            target.focus();
        }
    }

    fn rows(self) -> View {
        static KEYS: LazyLock<KeyCapture> = LazyLock::new(|| {
            KeyCapture::keys(
                [
                    Key::Up,
                    Key::Down,
                    Key::PageUp,
                    Key::PageDown,
                    Key::Home,
                    Key::End,
                    Key::Enter,
                ]
                .into_iter()
                .map(|key| Keystroke {
                    key,
                    modifiers: Default::default(),
                }),
            )
        });
        let play = self.matrix.play;
        let start = self.page.get() * PAGE;
        let end = (start + PAGE).min(self.last + 1);
        let targets = stored(
            (start..end)
                .map(|_| crate::controls::focus_ref())
                .collect::<Vec<_>>(),
        );
        let focus = targets.with(|items| items[self.selected.get_untracked() - start]);
        after_render(move || focus.focus());
        let mut body = view().flex_col().gap_1();
        if self.last >= PAGE {
            body = body.child(
                row()
                    .child(
                        play.form
                            .button("matrix-prev", play.form.l.previous, move || {
                                self.select(start.saturating_sub(PAGE), None)
                            })
                            .disabled(move || start == 0 || play.busy.get()),
                    )
                    .child(text(format!("{}–{} / {}", start + 1, end, self.last + 1)))
                    .child(
                        play.form
                            .button("matrix-next", play.form.l.next, move || {
                                self.select(end.min(self.last), None)
                            })
                            .disabled(move || end > self.last || play.busy.get()),
                    ),
            );
        }
        for i in start..end {
            let target = targets.with(|items| items[i - start]);
            let caption = self
                .detail
                .with(|data| self.matrix.caption(&data.run, &data.cells[i]));
            body = body.child(
                play.form
                    .choice(
                        &format!("matrix-cell-{i}"),
                        caption,
                        move || self.selected.get() == i,
                        move || self.select(i, Some(target)),
                    )
                    .element_ref(&target)
                    .disabled(play.busy)
                    .capture_keys(KEYS.clone())
                    .on_key_down(move |event: &KeyEvent| {
                        if !event.default_prevented || event.is_composing {
                            return;
                        }
                        let next = match event.key.as_str() {
                            "ArrowDown" => (i + 1).min(self.last),
                            "ArrowUp" => i.saturating_sub(1),
                            "PageDown" => (i + PAGE).min(self.last),
                            "PageUp" => i.saturating_sub(PAGE),
                            "Home" => 0,
                            "End" => self.last,
                            "Enter" => i,
                            _ => return,
                        };
                        let target = (start..end)
                            .contains(&next)
                            .then(|| targets.with(|items| items[next - start]));
                        self.select(next, target);
                    }),
            );
        }
        body
    }

    fn evidence(self) -> View {
        let matrix = self.matrix;
        let play = matrix.play;
        let w = matrix.words;
        let index = self.selected.get();
        self.detail.with(|data| {
            let cell = &data.cells[index];
            let mut body = column()
                .child(label(matrix.caption(&data.run, cell)))
                .child(text(format!("{} · {}", cell.test_case_id, cell.id)));
            if let Some(message) = &cell.error {
                body = body.child(text(message.clone()).test_id("matrix-error"));
            }
            for (i, result) in cell.results.iter().enumerate() {
                let state = match result.passed {
                    Some(true) => w.passed,
                    Some(false) => w.failed,
                    None => w.skipped,
                };
                let name = matrix.catalog.with(|catalog| {
                    catalog
                        .evaluators
                        .iter()
                        .find(|e| e.id == result.evaluator_id)
                        .map(|e| e.name.clone())
                        .unwrap_or_else(|| result.evaluator_id.clone())
                });
                let mut status = format!("{name} · {} · {state}", result.kind);
                if let Some(score) = result.score {
                    status.push_str(&format!(" · {}: {score}", w.score));
                }
                body = body
                    .child(label(status).test_id(&format!("matrix-result-{i}")))
                    .child(text(result.evidence.clone()).test_id(&format!("matrix-evidence-{i}")));
            }
            if let Some(id) = &cell.prompt_run_id {
                let id = id.clone();
                body = body.child(
                    row().child(
                        play.form
                            .button("matrix-child", format!("{} · {id}", w.child), move || {
                                let id = id.clone();
                                play.task(
                                    move |state| api::run_get(id, state),
                                    move |child| play.result.set(Some(Rc::new(child))),
                                );
                            })
                            .disabled(play.busy),
                    ),
                );
            } else {
                body = body.child(text(w.no_child));
            }
            body
        })
    }
}
