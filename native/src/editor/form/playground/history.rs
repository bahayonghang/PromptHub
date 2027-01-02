use super::*;
use crate::controls::text_input;
use nsh_core::element::Composition;
use prompthub_core::services::evaluation::RunSummary;

crate::catalog!(
    FilterWords,
    "run_filters",
    all_statuses,
    all_profiles,
    all_versions,
    date,
    clear,
    no_runs,
);

const HISTORY_LIMIT: u32 = 500;
const PAGE: usize = 10;
const BLOCK: usize = 4096;

#[derive(Clone, Copy, Default)]
struct RunFilter<'a> {
    status: Option<&'a str>,
    profile: Option<&'a str>,
    version: Option<i64>,
    date: &'a str,
}

impl RunFilter<'_> {
    fn page(self, runs: &[RunSummary], offset: usize) -> impl Iterator<Item = &RunSummary> {
        runs.iter()
            .filter(move |run| {
                self.status.is_none_or(|s| run.status == s)
                    && self.profile.is_none_or(|p| run.profile_revision_id == p)
                    // Version is unique within the prompt selected by prompt_history.
                    && self.version.is_none_or(|v| run.version == v)
                    && (self.date.is_empty() || run.started_at.get(..10) == Some(self.date))
            })
            .skip(offset)
            .take(PAGE + 1)
    }
}

#[derive(Clone, Copy)]
struct History {
    play: Play,
    records: Signal<Option<Vec<RunSummary>>>,
    offset: Signal<usize>,
    status: Signal<Option<&'static str>>,
    profile: Signal<Option<usize>>,
    version: Signal<Option<i64>>,
    date: Signal<String>,
}

impl History {
    fn active(self) -> bool {
        !self.play.busy.get_untracked() && self.play.section.get_untracked() == Section::History
    }

    fn go(self, offset: usize) {
        self.play.clear();
        self.offset.set(offset);
    }

    fn refresh(self) {
        if !self.active() {
            return;
        }
        self.go(0);
        self.records.set(None);
        let prompt = self.play.prompt.with(|id| id.clone());
        self.play.task(
            move |state| api::prompt_history(&prompt, 0, HISTORY_LIMIT, state),
            move |runs| self.records.set(Some(runs)),
        );
    }

    fn chip<T: Copy + PartialEq + 'static>(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        selection: Signal<Option<T>>,
        value: Option<T>,
    ) -> View {
        self.play
            .form
            .chip_toggle(
                id,
                caption,
                move || selection.get() == value,
                move || {
                    if self.active() && selection.get_untracked() != value {
                        self.go(0);
                        selection.set(value);
                    }
                },
            )
            .disabled(self.play.busy)
    }

    fn status_segment(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        value: Option<&'static str>,
    ) -> View {
        self.play
            .form
            .segment(
                id,
                caption,
                move || self.status.get() == value,
                move || {
                    if self.active() && self.status.get_untracked() != value {
                        self.go(0);
                        self.status.set(value);
                    }
                },
            )
            .disabled(self.play.busy)
    }

    fn filters(self, w: &'static FilterWords) -> View {
        let play = self.play;
        let mut statuses = play
            .form
            .segmented_track()
            .test_id("play-status-segmented")
            .child(self.status_segment("play-status-all", w.all_statuses, None));
        for status in ["success", "error", "cancelled"] {
            statuses = statuses.child(self.status_segment(
                &format!("play-status-{status}"),
                play.status(status),
                Some(status),
            ));
        }
        let profiles = play.profiles.with_untracked(|items| {
            let mut choices = row().child(self.chip(
                "play-filter-profile-all",
                w.all_profiles,
                self.profile,
                None,
            ));
            for (i, p) in items.iter().enumerate() {
                choices = choices.child(self.chip(
                    &format!("play-filter-profile-{i}"),
                    format!("{} v{}", p.name, p.revision),
                    self.profile,
                    Some(i),
                ));
            }
            choices
        });
        let versions = play.revisions.with_untracked(|items| {
            let mut choices = row().child(self.chip(
                "play-filter-revision-all",
                w.all_versions,
                self.version,
                None,
            ));
            for (i, r) in items.iter().enumerate() {
                choices = choices.child(self.chip(
                    &format!("play-filter-revision-{i}"),
                    format!("v{}", r.version),
                    self.version,
                    Some(r.version),
                ));
            }
            choices
        });
        let target = element_ref();
        let date = text_input(w.date, play.form.design)
            .test_id("play-filter-date")
            .element_ref(&target)
            .value(self.date)
            .readonly(move || play.busy.get() || play.form.status.get().frozen())
            .on_composition_change(move |e: &Composition| play.form.composing.set(e.composing))
            .on_blur(move || play.form.composing.set(false))
            .on_change(move |s: &str| {
                if play.form.live() && target.node().is_some() && self.active() {
                    self.go(0);
                    self.date.set(s.to_owned());
                }
            });
        let clear = play
            .form
            .button("play-clear-filters", w.clear, move || {
                if self.active() {
                    self.go(0);
                    self.status.set(None);
                    self.profile.set(None);
                    self.version.set(None);
                    self.date.set(String::new());
                }
            })
            .disabled(play.busy);
        let refresh = play
            .form
            .button("play-refresh", play.w.refresh, move || self.refresh())
            .disabled(play.busy);
        view()
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(row().child(statuses))
            .child(profiles)
            .child(versions)
            .child(
                row()
                    .child(play.form.section_heading(w.date))
                    .child(
                        date.w(move || px(152. * play.form.design.get().scale))
                            .max_w_full(),
                    )
                    .child(clear)
                    .child(refresh),
            )
    }

    fn list(self, w: &'static FilterWords) -> View {
        self.records.with(|records| {
            let Some(items) = records else {
                return column();
            };
            self.play.profiles.with_untracked(|profiles| {
                self.date.with(|date| {
                    let filter = RunFilter {
                        status: self.status.get(),
                        profile: self.profile.get().map(|i| profiles[i].id.as_str()),
                        version: self.version.get(),
                        date,
                    };
                    self.rows(items, filter, w)
                })
            })
        })
    }

    fn rows(self, items: &[RunSummary], filter: RunFilter<'_>, w: &'static FilterWords) -> View {
        let play = self.play;
        let offset = self.offset.get();
        let mut body = view().min_w(px(0.)).flex_col().gap_1();
        let mut nav = row();
        if offset > 0 {
            nav = nav.child(
                play.form
                    .button("play-prev", play.form.l.previous, move || {
                        if self.active() {
                            self.go(offset - PAGE);
                        }
                    })
                    .disabled(play.busy),
            );
        }
        let mut runs = filter.page(items, offset).peekable();
        if runs.peek().is_none() {
            return body.child(play.form.muted_note(w.no_runs));
        }
        for (i, item) in runs.by_ref().take(PAGE).enumerate() {
            let title = format!(
                "{} · v{} · {} · {}",
                item.started_at,
                item.version,
                play.profile_name(&item.profile_revision_id),
                play.status(&item.status)
            );
            let id = stored(item.id.clone());
            body = body.child(
                play.form
                    .list_option(
                        &format!("play-record-{i}"),
                        title,
                        move || {
                            play.result.with(|record| {
                                record.as_ref().is_some_and(|r| id.with(|s| s == &r.id))
                            })
                        },
                        move || {
                            if !self.active() {
                                return;
                            }
                            let id = id.with(|id| id.clone());
                            play.result.set(None);
                            play.task(
                                move |state| api::run_get(id, state),
                                move |record| play.result.set(Some(Rc::new(record))),
                            );
                        },
                    )
                    .disabled(play.busy),
            );
        }
        let next = runs.next().is_some();
        if next {
            nav = nav.child(
                play.form
                    .button("play-next", play.form.l.next, move || {
                        if self.active() {
                            self.go(offset + PAGE);
                        }
                    })
                    .disabled(play.busy),
            );
        }
        if next || offset > 0 {
            column().child(nav).child(body)
        } else {
            body
        }
    }
}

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
    pub(super) fn status(self, status: &str) -> &'static str {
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
        let words = self
            .editor
            .with(|editor| FilterWords::for_tag(editor.panel.language.get()));
        let history = History {
            play: self,
            records: signal_with(None, SignalEquals::Never),
            offset: signal(0),
            status: signal(None),
            profile: signal(None),
            version: signal(None),
            date: signal(String::new()),
        };
        history.refresh();
        view()
            .min_w(px(0.))
            .flex_col()
            .gap_4()
            .child(history.filters(words))
            .child(self.form.divider())
            .child(dynamic(move || history.list(words)))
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
                let mut body = column().test_id("play-result").child(
                    text(status)
                        .tabular_nums()
                        .font_weight(FontWeight::SEMIBOLD)
                        .accessibility_live_region(|| LiveRegion::Polite),
                );
                if let Some(message) = &record.error {
                    body = body.child(text(self.w.failure(message)).test_id("play-error"));
                }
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
                body = body.child(self.messages(&record.rendered_messages)).child(
                    text(format!("{} · {}", record.started_at, record.id)).text_color(move || {
                        let colors = self.form.design.get().colors;
                        rgb(colors.panel_caption(colors.muted))
                    }),
                );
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
            .child(
                row()
                    .child(self.form.section_heading(self.w.output))
                    .child(dynamic(move || {
                        (count.get() > 1).then(|| {
                            row()
                                .child(
                                    self.form
                                        .button(
                                            "play-output-prev",
                                            self.form.l.previous,
                                            move || {
                                                page.set(Some(
                                                    index.get_untracked().saturating_sub(1),
                                                ))
                                            },
                                        )
                                        .disabled(move || index.get() == 0),
                                )
                                .child(
                                    text(format!("{}/{}", index.get() + 1, count.get()))
                                        .text_sm()
                                        .tabular_nums(),
                                )
                                .child(
                                    self.form
                                        .button("play-output-next", self.form.l.next, move || {
                                            let next = index.get_untracked() + 1;
                                            page.set(
                                                (next + 1 < count.get_untracked()).then_some(next),
                                            );
                                        })
                                        .disabled(move || index.get() + 1 >= count.get()),
                                )
                        })
                    })),
            )
            .child(
                text_input(self.w.output, self.form.design)
                    .test_id("play-output")
                    .readonly(true)
                    .multiline(true)
                    .value(value)
                    .font_family(CODE_FONT)
                    .h(move || px(224. * self.form.design.get().scale)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_filters_before_paging_and_matches_the_recorded_day() {
        let run = |id: &str, version, profile: &str, status: &str, started: &str| RunSummary {
            id: id.into(),
            version,
            profile_revision_id: profile.into(),
            status: status.into(),
            started_at: started.into(),
        };
        let day = "2026-12-25T23:59:59Z";
        let mut runs = vec![run("newer", 2, "p2", "success", "2026-12-26T00:00:00Z"); PAGE];
        runs.extend([
            run("other-profile", 2, "p1", "success", day),
            run("other-revision", 1, "p2", "success", day),
            run("cancelled", 2, "p2", "cancelled", day),
            run("first", 2, "p2", "success", day),
            run("second", 2, "p2", "success", "2026-12-25T00:00:00Z"),
        ]);
        let filter = RunFilter {
            status: Some("success"),
            profile: Some("p2"),
            version: Some(2),
            date: "2026-12-25",
        };
        let ids = |filter: RunFilter<'_>, offset| {
            filter
                .page(&runs, offset)
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(filter, 0), ["first", "second"]);
        assert_eq!(ids(filter, 1), ["second"]);
        assert_eq!(
            ids(RunFilter::default(), PAGE),
            [
                "other-profile",
                "other-revision",
                "cancelled",
                "first",
                "second"
            ]
        );
    }
}
