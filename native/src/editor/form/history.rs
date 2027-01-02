mod diff;

use super::*;
use crate::{controls::focus_ref, editor::Action};
use nsh_core::{
    LiveRegion,
    keymap::{Key, Keystroke},
};
use prompthub_core::{
    commands::version::prompt_version_list,
    models::{PromptRevisionSource, PromptVersion},
    services::version::MAX_NOTE_CHARS,
};

crate::catalog!(
    HistoryWords,
    "history",
    history,
    empty,
    missing,
    failed,
    locked,
    save_first,
    current,
    added,
    removed,
    same,
    message,
    response,
    custom,
    yes,
    no,
    created,
    edited,
    manual,
    restored,
    imported,
    replaced,
    parent,
    name,
    create,
    invalid,
    restore,
    confirm,
    notice,
    write_failed,
    conflict,
);

impl HistoryWords {
    fn origin(&self, source: PromptRevisionSource) -> &'static str {
        match source {
            PromptRevisionSource::Create => self.created,
            PromptRevisionSource::Save => self.edited,
            PromptRevisionSource::Manual => self.manual,
            PromptRevisionSource::Rollback => self.restored,
            PromptRevisionSource::Import => self.imported,
            PromptRevisionSource::Replace => self.replaced,
        }
    }
}

fn notice(id: &str, message: &'static str) -> Text {
    text(message)
        .test_id(id)
        .accessibility_live_region(|| LiveRegion::Polite)
}

impl Form {
    pub(super) fn history(
        self,
        editor: Rc<Editor>,
        h: &'static HistoryWords,
        selected: Signal<Option<i64>>,
    ) -> View {
        let reload = signal_with((), SignalEquals::Never);
        let result = signal_with(None, SignalEquals::Never);
        let load = editor.clone();
        let version = editor.session.borrow().version;
        let note = signal(String::new());
        let invalid = signal(false);
        // Each request belongs to this mounted tab and this saved prompt. NSH
        // drops the old effect's delivery on retry, prompt replacement or lock.
        effect(move || {
            reload.get();
            version.get();
            note.set(String::new());
            invalid.set(false);
            let session = load.session.borrow();
            if !session.existing.get() {
                return;
            }
            let Some(id) = session.id().map(str::to_owned) else {
                return;
            };
            result.set(None);
            self.run(
                &load,
                move |state| prompt_version_list(id, state),
                move |rows| {
                    result.set(Some(rows.map(Rc::new)));
                },
            );
        });
        let existing = editor.session.borrow().existing;
        let Some(access) = editor.authorization.get_untracked() else {
            return view()
                .test_id("editor-history-pane")
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .min_w(px(0.))
                .p_1()
                .child(notice("history-failed", h.failed));
        };
        let unlocked = access.is_unlocked();
        let check = editor.clone();
        let dirty = computed(move || {
            // Saving replaces the baseline without echoing unchanged text
            // back to the native input. Compare against the new head too.
            version.get();
            check.session.borrow().dirty()
        });
        let conflict = computed(move || self.status.get() == Status::HistoryConflict);
        let create = editor.clone();
        let controls = dynamic(move || {
            if !existing.get() {
                return None;
            }
            if dirty.get() {
                return Some(
                    view()
                        .flex_none()
                        .min_w(px(0.))
                        .flex_col()
                        .child(notice("history-dirty", h.save_first)),
                );
            }
            let head = result.with(|result| {
                result
                    .as_ref()
                    .and_then(|r| r.as_ref().ok())
                    .map(|rows| rows.last().map_or(0, |r| r.version))
            })?;
            if conflict.get() || head != version.get() {
                return Some(
                    view()
                        .flex_none()
                        .min_w(px(0.))
                        .flex_col()
                        .child(notice("history-conflict", h.conflict)),
                );
            }
            let target = create.clone();
            let caption = if head == 0 {
                SharedString::from(h.create)
            } else {
                SharedString::from(format!("{} · {} v{head}", h.create, h.current))
            };
            Some(
                view()
                    .flex_none()
                    .min_w(px(0.))
                    .flex_col()
                    .gap_1()
                    .child(self.section_heading(h.name))
                    .child(
                        row()
                            .child(
                                self.input_sized(
                                    "history-note",
                                    h.name,
                                    note,
                                    InputSizing::SingleLine,
                                    false,
                                    move |name| {
                                        invalid.set(false);
                                        note.set(name.to_owned());
                                    },
                                )
                                .flex_1()
                                .min_w(px(160.)),
                            )
                            .child(
                                self.button("history-create", caption, move || {
                                    if note.with_untracked(|s| {
                                        s.trim().is_empty() || s.chars().count() > MAX_NOTE_CHARS
                                    }) {
                                        invalid.set(true);
                                        return;
                                    }
                                    target.act(Action::Snapshot(note.get_untracked(), access));
                                })
                                .disabled(move || self.status.get().writing()),
                            ),
                    )
                    .child(dynamic(move || {
                        invalid.get().then(|| notice("history-invalid", h.invalid))
                    })),
            )
        });
        view()
            .test_id("editor-history-pane")
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .gap_3()
            .p_1()
            .child(controls)
            .child(dynamic(move || {
                (self.status.get() == Status::HistoryFailed)
                    .then(|| notice("history-write-failed", h.write_failed).flex_none())
            }))
            .child(dynamic(move || {
                if !existing.get() {
                    return view()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .min_w(px(0.))
                        .child(notice("history-new", h.save_first));
                }
                result.with(|result| {
                    let rows = match result {
                        None => {
                            return view()
                                .flex_col()
                                .flex_1()
                                .min_h(px(0.))
                                .min_w(px(0.))
                                .child(notice("history-loading", self.l.loading));
                        }
                        Some(Err(e)) if e.code_str() == "NOT_FOUND" => {
                            return view()
                                .flex_col()
                                .flex_1()
                                .min_h(px(0.))
                                .min_w(px(0.))
                                .child(notice("history-missing", h.missing));
                        }
                        Some(Err(_)) => {
                            return view()
                                .flex_col()
                                .flex_1()
                                .min_h(px(0.))
                                .min_w(px(0.))
                                .gap_2()
                                .child(notice("history-failed", h.failed))
                                .child(row().child(self.button(
                                    "history-retry",
                                    self.w.retry,
                                    move || reload.set(()),
                                )));
                        }
                        Some(Ok(rows)) => rows,
                    };
                    let Some(latest) = rows.last() else {
                        return view()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.))
                            .min_w(px(0.))
                            .child(notice("history-empty", h.empty));
                    };
                    if latest.version != version.get() || conflict.get() {
                        return view().flex_col().flex_1().min_h(px(0.)).min_w(px(0.));
                    }
                    let start = selected
                        .get_untracked()
                        .and_then(|v| rows.binary_search_by_key(&v, |r| r.version).ok())
                        .unwrap_or(rows.len() - 1);
                    let index = signal(start);
                    let picker = self.revisions(rows, h, unlocked, index, selected);
                    let current = latest.version;
                    let restore = editor.clone();
                    let revisions = rows.clone();
                    let restore = dynamic(move || {
                        let revision = &revisions[index.get()];
                        let version = revision.version;
                        let private = revision.is_private;
                        if dirty.get() || version == current || (private && !unlocked) {
                            return None;
                        }
                        let target = restore.clone();
                        let origin = focus_ref();
                        let confirming = stored(false);
                        effect(move || {
                            if matches!(self.layer.get(), Layer::Restore(..)) {
                                confirming.replace(true);
                            } else if confirming.get() && !self.status.get().writing() {
                                confirming.replace(false);
                                after_render(move || origin.focus());
                            }
                        });
                        Some(
                            self.button(
                                "history-restore",
                                format!("{} v{version}", h.restore),
                                move || {
                                    target.act(Action::Restore(version, private, access));
                                },
                            )
                            .element_ref(&origin)
                            .disabled(move || self.status.get().writing()),
                        )
                    });
                    let toolbar = view()
                        .flex_none()
                        .min_w(px(0.))
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(picker)
                        .child(restore);
                    let rows = rows.clone();
                    view()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .min_w(px(0.))
                        .gap_3()
                        .child(self.divider())
                        .child(toolbar)
                        .child(dynamic(move || {
                            result_view(self, h, unlocked, current, index.get(), &rows)
                        }))
                })
            }))
    }

    fn revisions(
        self,
        rows: &[PromptVersion],
        h: &'static HistoryWords,
        unlocked: bool,
        index: Signal<usize>,
        selected: Signal<Option<i64>>,
    ) -> View {
        let targets = stored(
            rows.iter()
                .map(|r| (r.version, focus_ref()))
                .collect::<Vec<_>>(),
        );
        let count = rows.len();
        let mut list = self.segmented_track().test_id("history-revisions");
        for (i, revision) in rows.iter().enumerate() {
            let version = revision.version;
            let name = if revision.is_private && !unlocked {
                format!("v{version} · {}", self.w.private)
            } else if i + 1 == count {
                format!("v{version} · {}", h.current)
            } else {
                format!("v{version}")
            };
            let select = move |next: usize| {
                if self.live() && !self.composing.get_untracked() {
                    let (version, target) = targets.with(|targets| targets[next]);
                    selected.set(Some(version));
                    index.set(next);
                    after_render(move || target.focus());
                }
            };
            let keys = [Key::Left, Key::Right, Key::Home, Key::End];
            list = list.child(
                self.segment(
                    &format!("history-v{version}"),
                    name,
                    move || index.get() == i,
                    move || select(i),
                )
                .element_ref(&targets.with(|targets| targets[i].1))
                .capture_keys(KeyCapture::keys(keys.into_iter().map(|key| Keystroke {
                    key,
                    modifiers: Default::default(),
                })))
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
        list
    }
}

fn result_view(
    form: Form,
    h: &'static HistoryWords,
    unlocked: bool,
    current: i64,
    index: usize,
    rows: &[PromptVersion],
) -> View {
    let selected = &rows[index];
    let locked = |r: &PromptVersion| r.is_private && !unlocked;
    if locked(selected) {
        return view()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .child(notice("history-locked", h.locked));
    }
    let mut title = format!(
        "v{} · {} · {}",
        selected.version,
        h.origin(selected.source_action),
        selected.created_at
    );
    if let Some(id) = &selected.parent_revision_id
        && let Some(parent) = rows.iter().find(|r| r.id == *id)
    {
        title.push_str(&format!(" · {} v{}", h.parent, parent.version));
    }
    let mut meta = view().flex_none().min_w(px(0.)).flex_col().gap_1().child(
        text(title)
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .tabular_nums()
            .test_id("history-origin")
            .accessibility_live_region(|| LiveRegion::Polite),
    );
    if let Some(name) = &selected.note {
        meta = meta.child(form.muted_note(name.clone()).test_id("history-name"));
    }
    let before = if selected.version == current {
        index.checked_sub(1).map(|i| &rows[i])
    } else {
        rows.last()
    }
    .filter(|r| !locked(r));
    if let Some(old) = before {
        meta = meta.child(
            form.section_heading(format!("v{} → v{}", old.version, selected.version))
                .tabular_nums(),
        );
    }
    let diff_well = form
        .reading_well()
        .test_id("history-diff-well")
        .flex_col()
        .flex_1()
        .min_h(move || px(140. * form.design.get().scale))
        .child(form.scroll_pane(diff::changes(form, h, before, selected).flex_none().p_3()));
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .min_w(px(0.))
        .gap_2()
        .child(meta)
        .child(diff_well)
}
