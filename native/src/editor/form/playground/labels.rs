use super::*;
use crate::controls::focus_ref;
use nsh_core::{
    element::after_render,
    keymap::{Key, Keystroke},
};
use prompthub_core::models::{PromptLabel, PromptLabelHistory};
use std::collections::HashSet;

crate::catalog!(
    LabelWords,
    "labels",
    baseline,
    candidate,
    evaluated,
    empty,
    set_baseline,
    set_candidate,
    history,
    moved,
    rolled_back,
    restore,
    unset,
    unavailable,
    reload,
    write_failed,
    missing
);

const PAGE: usize = 8;

#[derive(Clone)]
struct Snapshot {
    targets: Vec<(String, i64)>,
    labels: Vec<PromptLabel>,
    history: Option<Vec<PromptLabelHistory>>,
}

impl Snapshot {
    fn load(id: String, access: AuthorizationSnapshot, state: &AppState) -> Result<Self, AppError> {
        let allowed: HashSet<_> = api::label_targets(id.clone(), state)?.into_iter().collect();
        let targets = prompt_version_list(id.clone(), state)?
            .into_iter()
            .rev()
            .filter(|v| (!v.is_private || access.is_unlocked()) && allowed.contains(&v.id))
            .map(|v| (v.id, v.version))
            .collect();
        Ok(Self {
            targets,
            labels: api::label_list(id.clone(), state)?,
            history: Some(api::label_history(id, state)?),
        })
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.targets.iter().position(|(target, _)| target == id)
    }

    fn current(&self, name: &str) -> Option<&str> {
        self.labels
            .iter()
            .find(|l| l.label == name)
            .map(|l| l.prompt_revision_id.as_str())
    }

    fn version(&self, id: Option<&str>, w: &LabelWords) -> String {
        let Some(id) = id else { return w.unset.into() };
        self.index(id).map_or_else(
            || w.unavailable.into(),
            |i| format!("v{}", self.targets[i].1),
        )
    }
}

#[derive(Clone, Copy)]
struct Labels {
    play: Play,
    w: &'static LabelWords,
    data: Signal<Option<Snapshot>>,
    selected: Signal<usize>,
    start: Signal<usize>,
}

impl Play {
    pub(super) fn labels(self) -> View {
        let pane = Labels {
            play: self,
            w: self
                .editor
                .with(|e| LabelWords::for_tag(e.panel.language.get())),
            data: signal_with(None, SignalEquals::Never),
            selected: signal(0),
            start: signal(0),
        };
        pane.load();
        column()
            .child(
                row().child(
                    self.form
                        .button("labels-refresh", self.w.refresh, move || pane.load())
                        .disabled(self.busy),
                ),
            )
            .child(dynamic(move || {
                pane.data
                    .with(|data| data.as_ref().map(|data| pane.body(data)))
            }))
    }
}

impl Labels {
    fn load(self) {
        let play = self.play;
        if play.busy.get_untracked() {
            return;
        }
        let id = play.prompt.with(|id| id.clone());
        let access = play.access;
        self.data.set(None);
        play.task(
            move |state| Snapshot::load(id, access, state),
            move |data| {
                let selected = data
                    .history
                    .as_ref()
                    .and_then(|history| history.first())
                    .and_then(|entry| data.index(&entry.to_revision_id));
                self.selected.set(selected.unwrap_or(0));
                self.start.set(0);
                self.data.set(Some(data));
            },
        );
    }

    fn write(self, name: &'static str, index: usize, rollback: bool) {
        let play = self.play;
        let Some(target) = self.data.with_untracked(|data| {
            let data = data.as_ref()?;
            let id = &data.targets.get(index)?.0;
            (data.current(name) != Some(id)).then(|| id.clone())
        }) else {
            return;
        };
        let id = play.prompt.with(|id| id.clone());
        let access = play.access;
        let update = if rollback {
            api::label_rollback_at
        } else {
            api::label_move_at
        };
        play.task(
            move |state| {
                // A read failure after commit must not restore the old pointer.
                Ok(update(id.clone(), name.into(), target, access, state)
                    .map(|committed| (committed, api::label_history(id, state))))
            },
            move |result| {
                let (committed, history) = match result {
                    Ok(saved) => saved,
                    Err(error) => {
                        let message = match error.code {
                            ErrorCode::Unauthorized | ErrorCode::Locked => {
                                self.data.set(None);
                                play.w.unlock
                            }
                            ErrorCode::NotFound | ErrorCode::Validation => {
                                self.data.set(None);
                                self.w.missing
                            }
                            _ => self.w.write_failed,
                        };
                        play.notice.set(message.into());
                        return;
                    }
                };
                self.selected.set(index);
                self.start.set(0);
                self.data.update(|data| {
                    let data = data.as_mut().unwrap();
                    data.labels.retain(|label| label.label != name);
                    data.labels.push(committed);
                    data.history = history.ok();
                });
            },
        );
    }

    fn body(self, data: &Snapshot) -> View {
        let w = self.w;
        let play = self.play;
        let mut status = row();
        let mut actions = row();
        for (key, title, set) in [
            ("baseline", w.baseline, w.set_baseline),
            ("candidate", w.candidate, w.set_candidate),
        ] {
            let current = data.current(key);
            let value = data.version(current, w);
            status = status.child(
                label(format!("{title}: {value}"))
                    .test_id(&format!("labels-{key}"))
                    .accessibility_live_region(|| LiveRegion::Polite),
            );
            let index = current.and_then(|id| data.index(id));
            actions = actions.child(
                play.form
                    .button(&format!("labels-set-{key}"), set, move || {
                        self.write(key, self.selected.get_untracked(), false);
                    })
                    .disabled(move || play.busy.get() || Some(self.selected.get()) == index),
            );
        }
        let mut body = view().min_w(px(0.)).flex_col().gap_4().child(status);
        if data.targets.is_empty() {
            body = body.child(play.form.muted_note(w.empty));
        } else {
            body = body.child(
                view()
                    .min_w(px(0.))
                    .flex_col()
                    .gap_2()
                    .child(self.picker(data))
                    .child(actions),
            );
        }
        body.child(play.form.divider()).child(
            view()
                .min_w(px(0.))
                .flex_col()
                .gap_2()
                .child(play.form.section_heading(w.history))
                .child(dynamic(move || {
                    self.data
                        .with(|data| data.as_ref().map(|data| self.history(data)))
                })),
        )
    }

    fn picker(self, data: &Snapshot) -> View {
        let play = self.play;
        let count = data.targets.len();
        let targets = stored((0..count).map(|_| focus_ref()).collect::<Vec<_>>());
        let select = move |next: usize| {
            if play.form.live()
                && !play.form.composing.get_untracked()
                && !play.busy.get_untracked()
            {
                play.clear();
                self.selected.set(next);
                targets.with(|items| items[next].focus());
            }
        };
        let keys = KeyCapture::keys(
            [Key::Left, Key::Right, Key::Home, Key::End]
                .into_iter()
                .map(|key| Keystroke {
                    key,
                    modifiers: Default::default(),
                }),
        );
        let mut track = play.form.segmented_track().test_id("labels-revisions");
        for (i, (_, version)) in data.targets.iter().enumerate() {
            let target = targets.with(|items| items[i]);
            if self.selected.get_untracked() == i {
                after_render(move || target.focus());
            }
            track = track.child(
                play.form
                    .segment(
                        &format!("labels-v{version}"),
                        format!("v{version}"),
                        move || self.selected.get() == i,
                        move || select(i),
                    )
                    .element_ref(&target)
                    .disabled(play.busy)
                    .capture_keys(keys.clone())
                    .on_key_down(move |event: &KeyEvent| {
                        if event.default_prevented && !event.is_composing {
                            match event.key.as_str() {
                                "ArrowLeft" => select(i.saturating_sub(1)),
                                "ArrowRight" => select((i + 1).min(count - 1)),
                                "Home" => select(0),
                                "End" => select(count - 1),
                                _ => {}
                            }
                        }
                    }),
            );
        }
        row()
            .child(play.form.section_heading(self.w.evaluated))
            .child(track)
    }

    fn history(self, data: &Snapshot) -> View {
        let play = self.play;
        let w = self.w;
        let Some(history) = &data.history else {
            return column().child(text(w.reload));
        };
        if history.is_empty() {
            return column().child(text(play.form.l.none));
        }
        let start = self.start.get();
        let total = history.len();
        let end = (start + PAGE).min(total);
        let mut body = column();
        if total > PAGE {
            body = body.child(
                row()
                    .child(
                        play.form
                            .button("labels-prev", play.form.l.previous, move || {
                                self.start.set(start.saturating_sub(PAGE))
                            })
                            .disabled(move || start == 0 || play.busy.get()),
                    )
                    .child(text(format!("{}–{end} / {total}", start + 1)))
                    .child(
                        play.form
                            .button("labels-next", play.form.l.next, move || self.start.set(end))
                            .disabled(move || end == total || play.busy.get()),
                    ),
            );
        }
        for (i, entry) in history.iter().enumerate().take(end).skip(start) {
            let (key, title) = if entry.label == "baseline" {
                ("baseline", w.baseline)
            } else {
                ("candidate", w.candidate)
            };
            let action = if entry.action == "rollback" {
                w.rolled_back
            } else {
                w.moved
            };
            let from = data.version(entry.from_revision_id.as_deref(), w);
            let to = data.version(Some(&entry.to_revision_id), w);
            let mut line = row().child(
                text(format!(
                    "{title} · {action} · {from} → {to} · {}",
                    entry.created_at
                ))
                .test_id(&format!("labels-history-{i}")),
            );
            if let Some(index) = data.index(&entry.to_revision_id)
                && data.current(key) != Some(&entry.to_revision_id)
            {
                line = line.child(
                    play.form
                        .button(
                            &format!("labels-rollback-{i}"),
                            format!("{} · {title}: {to}", w.restore),
                            move || {
                                self.write(key, index, true);
                            },
                        )
                        .disabled(play.busy),
                );
            }
            body = body.child(line);
        }
        body
    }
}
