use super::*;
use crate::controls::text_input;
use prompthub_core::services::evaluation::RunSummary;

const PAGE: usize = 10;
const BLOCK: usize = 4096;

#[derive(Clone, Copy)]
pub(super) enum Output {
    Stream(Signal<String>),
    Record(Stored<Rc<PromptRun>>),
}

impl Output {
    fn with<T>(self, read: impl FnOnce(&str) -> T) -> T {
        match self {
            Self::Stream(content) => content.with(|s| read(s)),
            Self::Record(record) => record.with(|r| read(r.output.as_deref().unwrap_or_default())),
        }
    }
}

impl Play {
    fn status(self, status: &str) -> &'static str {
        match status {
            "success" => self.w.success,
            "cancelled" => self.w.cancelled,
            "running" => self.w.running,
            _ => self.w.error,
        }
    }

    fn profile_name(self, id: &str) -> String {
        self.profiles.with_untracked(|items| {
            items
                .iter()
                .find(|p| p.id == id)
                .map(|p| format!("{} v{}", p.name, p.revision))
                .unwrap_or_else(|| id.to_owned())
        })
    }

    pub(super) fn history(self) -> View {
        let page = signal_with(0usize, SignalEquals::Never);
        let records = signal(Vec::<RunSummary>::new());
        effect(move || {
            let offset = page.get();
            let prompt = self.prompt.with(|id| id.clone());
            self.clear();
            self.task(
                move |state| api::prompt_history(&prompt, offset as u32, (PAGE + 1) as u32, state),
                move |runs| records.set(runs),
            );
        });
        column()
            .child(dynamic(move || {
                records.with(|items| {
                    let offset = page.get();
                    let mut body = column();
                    let mut nav = row().child(
                        self.form
                            .button("play-refresh", self.w.refresh, move || page.set(offset))
                            .disabled(self.busy),
                    );
                    if offset > 0 {
                        nav = nav.child(
                            self.form
                                .button("play-prev", self.form.l.previous, move || {
                                    page.set(offset - PAGE)
                                })
                                .disabled(self.busy),
                        );
                    }
                    if items.len() > PAGE {
                        nav = nav.child(
                            self.form
                                .button("play-next", self.form.l.next, move || {
                                    page.set(offset + PAGE)
                                })
                                .disabled(self.busy),
                        );
                    }
                    body = body.child(nav);
                    if items.is_empty() && !self.busy.get() {
                        body = body.child(text(self.form.l.none));
                    }
                    for (i, item) in items.iter().take(PAGE).enumerate() {
                        let title = format!(
                            "{} · v{} · {} · {}",
                            item.started_at,
                            item.version,
                            self.profile_name(&item.profile_revision_id),
                            self.status(&item.status)
                        );
                        let id = stored(item.id.clone());
                        body = body.child(
                            self.form
                                .choice(
                                    &format!("play-record-{i}"),
                                    title,
                                    move || {
                                        self.result.with(|record| {
                                            record.as_ref().is_some_and(|r| id.with(|s| s == &r.id))
                                        })
                                    },
                                    move || {
                                        let id = id.with(|id| id.clone());
                                        self.result.set(None);
                                        self.task(
                                            move |state| api::run_get(id, state),
                                            move |record| self.result.set(Some(Rc::new(record))),
                                        );
                                    },
                                )
                                .disabled(self.busy),
                        );
                    }
                    body
                })
            }))
            .child(self.detail())
    }

    pub(super) fn detail(self) -> View {
        column().child(dynamic(move || {
            self.result.get().map(|record| {
                let revision = self
                    .revisions
                    .with(|items| items.iter().position(|r| r.id == record.prompt_revision_id));
                if !self.access.is_unlocked()
                    && revision.is_some_and(|i| self.revisions.with(|items| items[i].private))
                {
                    // Redacted inputs are not an empty set of reusable run settings.
                    return column().child(text(self.w.unlock).test_id("play-locked"));
                }
                let version = revision
                    .map(|i| {
                        self.revisions
                            .with(|items| format!("v{}", items[i].version))
                    })
                    .unwrap_or_else(|| record.prompt_revision_id.clone());
                let profile = self.profile_name(&record.profile_revision_id);
                let mut status = format!("{} · {version} · {profile}", self.status(&record.status));
                if let Some(ms) = record.duration_ms {
                    status.push_str(&format!(" · {ms} ms"));
                }
                let mut body = column()
                    .test_id("play-result")
                    .child(
                        text(status)
                            .font_weight(FontWeight::SEMIBOLD)
                            .accessibility_live_region(|| LiveRegion::Polite),
                    )
                    .child(text(format!("{} · {}", record.started_at, record.id)));
                if record.output.is_some() {
                    body = body.child(self.output(Output::Record(stored(record.clone()))));
                }
                if let Some(usage) = &record.usage {
                    body = body.child(text(format!("{}: {usage}", self.w.usage)));
                }
                if !record.inputs.is_empty() {
                    body = body.child(label(self.w.inputs));
                    for (name, value) in &record.inputs {
                        body = body.child(text(format!("{name}: {value}")));
                    }
                }
                body = body.child(self.messages(&record.rendered_messages));
                if let Some(i) = revision
                    && self.section.get_untracked() == Section::History
                    && let Some(p) = self.profiles.with_untracked(|profiles| {
                        profiles
                            .iter()
                            .position(|p| p.id == record.profile_revision_id)
                    })
                {
                    body = body.child(row().child(self.form.button(
                        "play-again",
                        self.w.again,
                        move || {
                            self.clear();
                            self.profile.set(Some(p));
                            self.selected.set(i);
                            self.inputs.set(record.inputs.clone());
                            self.section.set(Section::Setup);
                        },
                    )));
                }
                body
            })
        }))
    }

    // Bound text layout and copying per frame. Follow the newest block until
    // the user pages back; keep every earlier byte available for inspection.
    pub(super) fn output(self, source: Output) -> View {
        let page = signal(match source {
            Output::Stream(_) => None,
            Output::Record(_) => Some(0usize),
        });
        let count = computed(move || source.with(|s| s.len().div_ceil(BLOCK).max(1)));
        let index = computed(move || page.get().unwrap_or(count.get() - 1).min(count.get() - 1));
        let value = move || {
            source.with(|s| {
                let start = index.get() * BLOCK;
                s[s.floor_char_boundary(start)..s.floor_char_boundary(start + BLOCK)].to_owned()
            })
        };
        column()
            .child(row().child(label(self.w.output)).child(dynamic(move || {
                (count.get() > 1).then(|| {
                    row()
                        .child(
                            self.form
                                .button("play-output-prev", self.form.l.previous, move || {
                                    page.set(Some(index.get_untracked().saturating_sub(1)))
                                })
                                .disabled(move || index.get() == 0),
                        )
                        .child(text(format!("{}/{}", index.get() + 1, count.get())))
                        .child(
                            self.form
                                .button("play-output-next", self.form.l.next, move || {
                                    let next = index.get_untracked() + 1;
                                    page.set((next + 1 < count.get_untracked()).then_some(next));
                                })
                                .disabled(move || index.get() + 1 >= count.get()),
                        )
                })
            })))
            .child(
                text_input(self.w.output, self.form.design.colors)
                    .test_id("play-output")
                    .readonly(true)
                    .multiline(true)
                    .value(value)
                    .h(px(144. * self.form.design.scale)),
            )
    }
}
