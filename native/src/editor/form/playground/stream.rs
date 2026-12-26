use super::*;
use nsh_core::element::after_render;
use prompthub_core::{services::evaluation::EvaluationEventSink, state::RequestHandle};
use tokio::sync::{mpsc, oneshot};

// One channel per admission. Never wait for the renderer inside a core sink:
// that callback runs under the same lock that revokes private content.
enum Event {
    Chunk(String, String),
    Terminal(String, String),
    Finished(Result<Box<PromptRun>, AppError>),
}

// Both single runs and matrices cancel on disposal, including queued delivery.
pub(super) struct Cancel(RequestHandle);
impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

// Only the mounted view owns the slot. If cancellation or disposal already
// released it, admission cancels synchronously before the provider can start.
pub(super) type Slot = std::sync::Arc<std::sync::OnceLock<Cancel>>;

pub(super) fn admission() -> (Slot, impl FnOnce(RequestHandle) + Send + 'static) {
    let slot = Slot::default();
    let destination = std::sync::Arc::downgrade(&slot);
    (slot, move |handle| {
        let cancel = Cancel(handle);
        if let Some(live) = destination.upgrade() {
            let _ = live.set(cancel);
        }
    })
}

#[test]
fn undelivered_admission_cancels_only_its_own_provider() {
    let dir = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(dir.path()).unwrap();
    for queued in [true, false] {
        let (slot, admit) = admission();
        let request = state.register_request("leaving").unwrap();
        let other = state.register_request("active").unwrap();
        if queued {
            admit(request.clone());
            assert!(!request.is_cancelled());
            drop(slot);
        } else {
            drop(slot);
            admit(request.clone());
        }
        assert!(request.is_cancelled());
        assert!(!other.is_cancelled());
    }
}

struct Sink(mpsc::UnboundedSender<Event>);
impl EvaluationEventSink for Sink {
    fn emit_run_chunk(&self, id: &str, chunk: &str) {
        let _ = self.0.send(Event::Chunk(id.into(), chunk.into()));
    }
    fn emit_run_terminal(&self, id: &str, status: &str) {
        let _ = self.0.send(Event::Terminal(id.into(), status.into()));
    }
    fn emit_matrix_progress(&self, _: &str, _: i64, _: i64, _: &str) {
        unreachable!("a single run never emits matrix events")
    }
}

#[derive(Clone, Copy)]
pub(super) struct Stream {
    pub(super) active: Signal<bool>,
    stopping: Signal<bool>,
    handle: Stored<Option<Slot>>,
    content: Signal<String>,
}

impl Stream {
    pub(super) fn new() -> Self {
        Self {
            active: signal(false),
            stopping: signal(false),
            handle: stored(None),
            content: signal_with(String::new(), SignalEquals::Never),
        }
    }

    fn stop(self) {
        if self.active.get_untracked() {
            self.stopping.set(true);
            self.content.set(String::new());
            self.handle.replace(None);
        }
    }
}

impl Play {
    pub(super) fn running(self) -> View {
        let stream = self.stream;
        let cancel = crate::controls::focus_ref();
        after_render(move || cancel.focus());
        column()
            .child(
                row()
                    .child(
                        text(move || {
                            SharedString::from(if stream.stopping.get() {
                                self.w.stopping
                            } else {
                                self.w.running
                            })
                        })
                        .accessibility_live_region(|| LiveRegion::Polite),
                    )
                    .child(
                        self.form
                            .button("play-cancel", self.form.w.cancel, move || stream.stop())
                            .element_ref(&cancel)
                            .disabled(stream.stopping),
                    ),
            )
            .child(self.output(super::history::Output::Stream(stream.content)))
    }

    pub(super) fn start(self, input: PromptRunInput) {
        let (state, queued) = self
            .editor
            .with(|editor| (editor.panel.state.clone(), editor.panel.pending_admission()));
        let access = self.access;
        let stream = self.stream;
        self.busy.set(true);
        let (slot, admit) = admission();
        stream.handle.replace(Some(slot));
        stream.stopping.set(false);
        stream.active.set(true);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let worker = state.clone();
        let sink = Sink(tx.clone());
        self.owner.run(|| {
            let job = blocking(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| AppError::internal("provider runtime unavailable"))?;
                runtime.block_on(api::run_at(access, input, &worker, &sink, |handle| {
                    admit(handle);
                    let _ = queued.send(());
                }))
            });
            // Dropping delivery never drops the worker's operation lease or
            // aborts the provider future before its one terminal write.
            spawn(async move {
                let result = job
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("execution worker stopped")));
                let _ = tx.send(Event::Finished(result.map(Box::new)));
            });
            spawn(async move {
                let mut run = None;
                let mut terminal = None;
                let mut events = Vec::with_capacity(64);
                while rx.recv_many(&mut events, 64).await != 0 {
                    let mut delta = String::new();
                    let mut finished = None;
                    for event in events.drain(..) {
                        match event {
                            Event::Chunk(id, chunk)
                                if terminal.is_none() && !stream.stopping.get_untracked() =>
                            {
                                if run.as_ref().is_none_or(|active| active == &id) {
                                    run.get_or_insert(id);
                                    if delta.is_empty() {
                                        delta = chunk;
                                    } else {
                                        delta.push_str(&chunk);
                                    }
                                }
                            }
                            Event::Chunk(_, _) => {}
                            Event::Terminal(id, status) => terminal = Some((id, status)),
                            Event::Finished(result) => finished = Some(result),
                        }
                    }
                    if !delta.is_empty() {
                        let delivered = batch(|| {
                            state.publish_if_current(access, || {
                                stream.content.update(|s| s.push_str(&delta));
                            })
                        });
                        if !matches!(delivered, Ok(true)) {
                            return;
                        }
                        // Give NSH a commit between bounded bursts, even when
                        // the provider sends all of its chunks in a single read.
                        let (send, next) = oneshot::channel();
                        after_render(move || {
                            let _ = send.send(());
                        });
                        let _ = next.await;
                    }
                    if let Some(result) = finished {
                        batch(|| {
                            let _ = state.publish_if_current(access, || {
                                stream.handle.replace(None);
                                stream.content.set(String::new());
                                stream.active.set(false);
                                self.busy.set(false);
                                match result {
                                    Ok(record)
                                        if run.as_ref().is_none_or(|id| *id == record.id)
                                            && terminal.as_ref().is_some_and(|(id, status)| {
                                                *id == record.id && *status == record.status
                                            }) =>
                                    {
                                        self.result.set(Some(Rc::from(record)));
                                    }
                                    Ok(_) => self.notice.set(self.w.failed.into()),
                                    Err(error) => self.error(error),
                                }
                            });
                        });
                        return;
                    }
                }
            });
        });
    }
}
