use super::*;
use nsh_core::element::after_render;
use prompthub_core::{services::evaluation::EvaluationEventSink, state::RequestHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;

// The queued admission owns cancellation until the mounted view accepts it.
// Closing the view on either side of that handoff still signals this request.
pub(super) struct Cancel(RequestHandle);
impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

enum Event {
    Admitted(Cancel),
    Child(String),
    Progress {
        run: String,
        completed: i64,
        total: i64,
        cell: String,
    },
    Finished(Result<Box<EvaluationRunDetail>, AppError>),
}

struct Sink {
    tx: mpsc::UnboundedSender<Event>,
    streaming: AtomicBool,
}

impl EvaluationEventSink for Sink {
    fn emit_run_chunk(&self, id: &str, _: &str) {
        // Never enqueue provider text or publish a chunk as a completed cell.
        if !self.streaming.swap(true, Ordering::Relaxed) {
            let _ = self.tx.send(Event::Child(id.into()));
        }
    }

    fn emit_run_terminal(&self, _: &str, _: &str) {
        self.streaming.store(false, Ordering::Relaxed);
    }

    fn emit_matrix_progress(&self, run: &str, completed: i64, total: i64, cell: &str) {
        let _ = self.tx.send(Event::Progress {
            run: run.into(),
            completed,
            total,
            cell: cell.into(),
        });
    }
}

impl Matrix {
    pub(super) fn running(self) -> View {
        let play = self.play;
        let cancel = crate::controls::focus_ref();
        after_render(move || cancel.focus());
        column()
            .child(
                row()
                    .child(text(move || {
                        if self.stopping.get() {
                            play.w.stopping
                        } else {
                            play.w.running
                        }
                    }))
                    .child(
                        play.form
                            .button("matrix-cancel", play.form.w.cancel, move || {
                                self.stopping.set(true);
                                self.cancel.replace(None);
                            })
                            .element_ref(&cancel)
                            .disabled(self.stopping),
                    ),
            )
            .child(
                text(move || self.progress.get())
                    .test_id("matrix-progress")
                    .accessibility_live_region(|| LiveRegion::Polite),
            )
            .child(dynamic(move || {
                self.child
                    .get()
                    .map(|id| text(format!("{} · {id}", play.w.run)).test_id("matrix-active-child"))
            }))
    }

    pub(super) fn start(self, retry: Option<String>, count: usize) {
        let play = self.play;
        if play.busy.get_untracked() {
            return;
        }
        let input = retry.is_none().then(|| self.input());
        let (state, queued) = play
            .editor
            .with(|e| (e.panel.state.clone(), e.panel.pending_admission()));
        let access = play.access;
        play.clear();
        play.busy.set(true);
        self.stopping.set(false);
        self.progress
            .set(format!("{}: 0/{count}", self.words.processed));
        self.active.set(true);
        self.detail.set(None);
        self.source.replace(retry.clone());
        let (tx, mut rx) = mpsc::unbounded_channel();
        let worker = state.clone();
        let sink = Sink {
            tx: tx.clone(),
            streaming: AtomicBool::new(false),
        };
        self.owner.run(|| {
            // Dropping the UI receiver must not abort the lease or final SQL.
            let job = blocking(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| AppError::internal("matrix runtime unavailable"))?;
                let admitted = |handle| {
                    let _ = queued.send(());
                    let _ = sink.tx.send(Event::Admitted(Cancel(handle)));
                };
                if let Some(id) = retry {
                    runtime.block_on(api::matrix_retry_at(access, id, &worker, &sink, admitted))
                } else {
                    runtime.block_on(api::matrix_run_at(
                        access,
                        input.unwrap(),
                        &worker,
                        &sink,
                        admitted,
                    ))
                }
            });
            spawn(async move {
                let result = job
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("matrix worker stopped")));
                let _ = tx.send(Event::Finished(result.map(Box::new)));
            });
            // A new channel for every click isolates retries even when messages
            // from an earlier worker are still queued at disposal.
            spawn(async move {
                let mut current = None;
                let mut events = Vec::with_capacity(64);
                while rx.recv_many(&mut events, 64).await != 0 {
                    let mut finished = false;
                    let delivered = batch(|| {
                        state.publish_if_current(access, || {
                            for event in events.drain(..) {
                                match event {
                                    Event::Admitted(cancel) => {
                                        if !self.stopping.get_untracked() {
                                            self.cancel.replace(Some(cancel));
                                        }
                                    }
                                    Event::Child(id) => self.child.set(Some(id)),
                                    Event::Progress {
                                        run,
                                        completed,
                                        total,
                                        cell,
                                    } => {
                                        if current.as_ref().is_none_or(|id| id == &run) {
                                            self.child.set(None);
                                            self.progress.set(format!(
                                                "{}: {completed}/{total} · {run} · {cell}",
                                                self.words.processed
                                            ));
                                            current.get_or_insert(run);
                                        }
                                    }
                                    Event::Finished(result) => {
                                        finished = true;
                                        self.cancel.replace(None);
                                        self.child.set(None);
                                        self.active.set(false);
                                        play.busy.set(false);
                                        match result {
                                            Ok(detail)
                                                if current
                                                    .as_ref()
                                                    .is_none_or(|id| id == &detail.run.id) =>
                                            {
                                                self.records.with(|records| {
                                                    records.insert(0, detail.run.clone())
                                                });
                                                self.detail.set(Some(Rc::from(detail)));
                                            }
                                            Ok(_) => play.notice.set(play.w.failed.into()),
                                            Err(error) => play.error(error),
                                        }
                                    }
                                }
                            }
                        })
                    });
                    if finished || !matches!(delivered, Ok(true)) {
                        return;
                    }
                }
            });
        });
    }
}
