use std::rc::Rc;

use nsh_core::{
    LiveRegion,
    element::after_render,
    keymap::{Key, Keystroke},
    prelude::*,
};
use prompthub_core::{
    commands::portable::{PreparedBundle, apply_bundle, prepare_bundle, prompt_bundle_export},
    error::ErrorCode,
    services::portable::{
        BundlePreview, ImportConflictPolicy as Policy, PortableExportResult, PortableImportResult,
    },
    state::{AccessPhase, AuthorizationSnapshot},
};

use super::{ExportCancellation, Item, TransferText, checked};
use crate::{
    controls::{Panel, action, focus_ref},
    design::Design,
};

crate::catalog!(
    Words,
    "bundle",
    title,
    hint,
    export,
    exporting,
    exported,
    prompts,
    revisions,
    media,
    blocked,
    failed_export,
    choose,
    preview,
    reading,
    cancel,
    cancelled,
    folders,
    privates,
    private_revisions,
    additions,
    conflicts,
    types,
    new_types,
    type_conflicts,
    type_error,
    invalid,
    key,
    picker_error,
    policy,
    need_preview,
    skip,
    duplicate,
    replace,
    skip_hint,
    duplicate_hint,
    replace_hint,
    safety,
    confirm,
    importing,
    imported,
    added,
    skipped,
    replaced,
    backup,
    contents,
    stale,
    failed_import,
);

struct Counts {
    preview: BundlePreview,
    types: usize,
    private_revisions: usize,
}

impl Counts {
    fn new(bundle: &PreparedBundle) -> Self {
        Self {
            preview: bundle.preview.clone(),
            types: bundle.type_definitions,
            private_revisions: bundle.private_revisions,
        }
    }

    fn describe(&self, w: &Words) -> String {
        let p = &self.preview;
        format!(
            "{} v{}\n{}: {} · {}: {} · {}: {} · {}: {}\n{}: {} · {}: {}\n{}: {} · {}: {} · {}: {}\n{}: {} · {}: {}",
            w.contents,
            p.format_version,
            w.prompts,
            p.prompts,
            w.folders,
            p.folders,
            w.revisions,
            p.revisions,
            w.media,
            p.media_files,
            w.privates,
            p.private_prompts,
            w.private_revisions,
            self.private_revisions,
            w.types,
            self.types,
            w.new_types,
            p.type_definition_additions,
            w.type_conflicts,
            p.type_definition_conflicts,
            w.additions,
            p.additions,
            w.conflicts,
            p.conflicts,
        )
    }
}

struct Review {
    name: String,
    prepared: PreparedBundle,
    epoch: AuthorizationSnapshot,
}

impl Review {
    fn blocked(&self, w: &'static Words) -> Option<&'static str> {
        if self.prepared.preview.type_definition_conflicts > 0 {
            Some(w.type_error)
        } else if !self.epoch.is_unlocked()
            && (self.prepared.preview.private_prompts > 0 || self.prepared.private_revisions > 0)
        {
            Some(w.key)
        } else {
            None
        }
    }
}

enum Page {
    Idle,
    Exporting,
    Exported(PortableExportResult),
    Picking,
    Reading,
    Review(Review),
    Cancelled,
    Importing,
    Imported(PortableImportResult, Counts),
    Failed(Failure),
}

enum Failure {
    Picker,
    Preview(ErrorCode),
    Export(ErrorCode),
    Import(ErrorCode),
    Stale,
}

impl Page {
    fn active(&self) -> bool {
        matches!(
            self,
            Self::Picking | Self::Reading | Self::Review(_) | Self::Exporting | Self::Importing
        )
    }

    fn message(&self, w: &Words) -> SharedString {
        match self {
            Self::Idle | Self::Picking => "",
            Self::Cancelled => w.cancelled,
            Self::Reading => w.reading,
            Self::Exporting => w.exporting,
            Self::Exported(out) => {
                return format!(
                    "{}: {}\n{}: {} · {}: {} · {}: {}",
                    w.exported,
                    out.file_path,
                    w.prompts,
                    out.prompts,
                    w.revisions,
                    out.revisions,
                    w.media,
                    out.media_files
                )
                .into();
            }
            Self::Review(r) => {
                return format!(
                    "{}: {}\n{}",
                    w.preview,
                    r.name,
                    Counts::new(&r.prepared).describe(w)
                )
                .into();
            }
            Self::Importing => w.importing,
            Self::Imported(out, counts) => {
                return format!(
                    "{}\n{}: {} · {}: {} · {}: {}\n{}: {}\n{}",
                    w.imported,
                    w.added,
                    out.added,
                    w.skipped,
                    out.skipped,
                    w.replaced,
                    out.replaced,
                    w.backup,
                    out.backup_id,
                    counts.describe(w)
                )
                .into();
            }
            Self::Failed(failure) => match failure {
                Failure::Picker => w.picker_error,
                Failure::Stale | Failure::Import(ErrorCode::Conflict) => w.stale,
                Failure::Export(ErrorCode::Conflict) | Failure::Preview(ErrorCode::Conflict) => {
                    w.blocked
                }
                Failure::Import(ErrorCode::Unauthorized | ErrorCode::Locked)
                | Failure::Preview(ErrorCode::Unauthorized | ErrorCode::Locked) => w.key,
                Failure::Preview(_) => w.invalid,
                Failure::Export(_) => w.failed_export,
                Failure::Import(_) => w.failed_import,
            },
        }
        .into()
    }
}

pub(super) struct Bundle {
    panel: Panel,
    owner: Owner,
    page: Signal<Page>,
    archive: Signal<Option<ExportCancellation>>,
    choose: ElementRef,
    on_import: Box<dyn Fn()>,
}

impl Bundle {
    pub(super) fn new(
        panel: Panel,
        archive: Signal<Option<ExportCancellation>>,
        on_import: impl Fn() + 'static,
    ) -> Rc<Self> {
        Rc::new(Self {
            panel,
            archive,
            owner: Owner::current(),
            page: signal_with(Page::Idle, SignalEquals::Never),
            choose: focus_ref(),
            on_import: Box::new(on_import),
        })
    }

    pub(super) fn revoke(&self, epoch: AuthorizationSnapshot) {
        if self
            .page
            .with_untracked(|p| matches!(p, Page::Review(r) if r.epoch != epoch))
        {
            self.page.set(Page::Failed(Failure::Stale));
            self.return_focus();
        } else if self
            .page
            .with_untracked(|p| matches!(p, Page::Imported(..) | Page::Exported(_)))
        {
            self.page.set(Page::Idle);
        }
    }

    fn return_focus(&self) {
        let choose = self.choose;
        after_render(move || choose.focus());
    }

    pub(super) fn active(&self) -> Memo<bool> {
        let page = self.page;
        computed(move || page.with(Page::active))
    }

    fn busy(&self) -> bool {
        self.panel.maintenance_busy.get()
            || self.panel.saving.get()
            || self.archive.with(Option::is_some)
            || self.panel.state.access_phase() != AccessPhase::Running
    }

    pub(super) fn controls(self: &Rc<Self>, c: Memo<Design>, copy: &'static TransferText) -> View {
        let w = Words::for_tag(self.panel.language.get());
        let page = self.page;
        let live = self.clone();
        let busy = computed(move || live.busy());
        let disabled = computed(move || busy.get() || page.with(Page::active));
        let blocker = super::write_blocker(&self.panel);
        let reason = move || {
            blocker
                .get()
                .or_else(|| disabled.get().then_some(w.blocked))
        };
        let export = self.clone();
        let choose = self.clone();
        let review = self.clone();
        view()
            .flex_col()
            .gap_3()
            .child(text(w.hint).text_color(move || rgb(c.get().colors.muted)))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        action(w.export, w.export, c, move || export.export())
                            .test_id("bundle-export")
                            .element_ref(&super::destination(
                                Item::Bundle,
                                None,
                                focus_ref(),
                                reason,
                            ))
                            .disabled(disabled),
                    )
                    .child(
                        action(w.choose, w.choose, c, move || choose.pick(w))
                            .test_id("bundle-choose")
                            .element_ref(&super::destination(
                                Item::Import,
                                None,
                                self.choose,
                                reason,
                            ))
                            .disabled(disabled),
                    ),
            )
            .child(
                text(move || {
                    page.with(|p| {
                        if matches!(p, Page::Idle) && busy.get() {
                            w.blocked.into()
                        } else {
                            p.message(w)
                        }
                    })
                })
                .test_id("bundle-status")
                .role(AccessibilityRole::Status)
                .accessibility_live_region(|| LiveRegion::Polite)
                .tabular_nums()
                .selectable(true),
            )
            .child(dynamic(move || {
                page.with(|p| match p {
                    Page::Review(r) => Some(review.confirmation(r, w, copy.active, c, busy)),
                    _ => {
                        Item::ImportPolicy
                            .resolve(move |_| Err(blocker.get().unwrap_or(w.need_preview)));
                        None
                    }
                })
            }))
    }

    fn admission(&self) -> Option<AuthorizationSnapshot> {
        if untracked(|| self.busy() || self.panel.host.covers_content())
            || self.page.with_untracked(Page::active)
        {
            return None;
        }
        match self.panel.state.authorization_snapshot() {
            Ok(epoch) => Some(epoch),
            Err(_) => {
                self.page.set(Page::Failed(Failure::Stale));
                None
            }
        }
    }

    fn pick(self: &Rc<Self>, w: &'static Words) {
        let Some(epoch) = self.admission() else {
            return;
        };
        let answer = file_dialog()
            .title(w.choose)
            .button_label(w.preview)
            .filter(FileFilter::new(w.title, ["prompthub"]))
            .open_file();
        self.page.set(Page::Picking);
        let live = self.clone();
        self.owner.run(|| {
            spawn(async move {
                let next = match answer.await {
                    Err(_) => Page::Failed(Failure::Picker),
                    Ok(None) => Page::Cancelled,
                    Ok(Some(path)) => {
                        live.page.set(Page::Reading);
                        let state = live.panel.state.clone();
                        let name = path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        match blocking(move || prepare_bundle(path, &state)).await {
                            Ok(Ok(prepared)) => Page::Review(Review {
                                name,
                                prepared,
                                epoch,
                            }),
                            Ok(Err(error)) => Page::Failed(Failure::Preview(error.code)),
                            Err(_) => Page::Failed(Failure::Preview(ErrorCode::Internal)),
                        }
                    }
                };
                batch(|| live.publish(epoch, next));
                if !live.page.with_untracked(Page::active) {
                    live.return_focus();
                }
            })
        });
    }

    fn confirmation(
        self: &Rc<Self>,
        review: &Review,
        w: &'static Words,
        active: &'static str,
        c: Memo<Design>,
        busy: Memo<bool>,
    ) -> View {
        let blocked = review.blocked(w);
        let cancel = self.clone();
        let escape = self.clone();
        let safe = focus_ref();
        let mut body = view()
            .flex_col()
            .gap_2()
            .test_id("bundle-review")
            .capture_keys(KeyCapture::keys([Keystroke {
                key: Key::Escape,
                modifiers: Default::default(),
            }]))
            .on_key_down(move |event: &KeyEvent| {
                if event.default_prevented && !event.is_composing && event.key.as_str() == "Escape"
                {
                    escape.cancel();
                }
            });
        let mut buttons = view().flex_row().flex_wrap().gap_2().child(
            action(w.cancel, w.cancel, c, move || cancel.cancel())
                .test_id("bundle-cancel")
                .element_ref(&safe),
        );
        let first = if let Some(reason) = blocked {
            Item::ImportPolicy.unavailable(reason);
            body = body.child(text(reason).accessibility_live_region(|| LiveRegion::Polite));
            safe
        } else {
            let [first, duplicate, replace] = [focus_ref(), focus_ref(), focus_ref()];
            let selected = signal_with(Policy::Skip, SignalEquals::Never);
            Item::ImportPolicy.resolve(move |hit| {
                // The index lists the three names followed by their three hints.
                Ok(match hit.option {
                    Some(0 | 3) => first,
                    Some(1 | 4) => duplicate,
                    Some(2 | 5) => replace,
                    Some(_) => unreachable!("unknown import policy"),
                    None => match selected.get() {
                        Policy::Skip => first,
                        Policy::Duplicate => duplicate,
                        Policy::Replace => replace,
                    },
                })
            });
            let mut choices = view().flex_row().flex_wrap().gap_2();
            for (id, label, policy, target) in [
                ("bundle-skip", w.skip, Policy::Skip, first),
                (
                    "bundle-duplicate",
                    w.duplicate,
                    Policy::Duplicate,
                    duplicate,
                ),
                ("bundle-replace", w.replace, Policy::Replace, replace),
            ] {
                Item::ImportPolicy.remember(target, Some(id));
                let current = move || {
                    std::mem::discriminant(&selected.get()) == std::mem::discriminant(&policy)
                };
                let caption = move || {
                    if current() {
                        SharedString::from(format!("{label} · {active}"))
                    } else {
                        label.into()
                    }
                };
                let choice = action(caption, label, c, move || selected.set(policy))
                    .test_id(id)
                    .accessibility_state(move || AccessibilityState {
                        pressed: Some(checked(current())),
                        ..Default::default()
                    });
                choices = choices.child(choice.element_ref(&target));
            }
            body = body
                .child(text(w.policy).font_weight(FontWeight::SEMIBOLD))
                .child(choices)
                .child(
                    text(move || {
                        SharedString::from(match selected.get() {
                            Policy::Skip => w.skip_hint,
                            Policy::Duplicate => w.duplicate_hint,
                            Policy::Replace => w.replace_hint,
                        })
                    })
                    .accessibility_live_region(|| LiveRegion::Polite),
                )
                .child(text(w.safety).text_color(move || rgb(c.get().colors.muted)));
            let live = self.clone();
            let confirm = computed(move || {
                let policy = match selected.get() {
                    Policy::Skip => w.skip,
                    Policy::Duplicate => w.duplicate,
                    Policy::Replace => w.replace,
                };
                SharedString::from(format!("{}: {policy}", w.confirm))
            });
            buttons = buttons.child(
                action(confirm, w.confirm, c, move || {
                    live.apply(selected.get_untracked())
                })
                .label(confirm)
                .test_id("bundle-confirm")
                .disabled(busy),
            );
            first
        };
        after_render(move || first.focus());
        body.child(buttons)
    }

    fn cancel(&self) {
        if self.page.with_untracked(|p| matches!(p, Page::Review(_))) {
            self.page.set(Page::Cancelled);
            self.return_focus();
        }
    }

    fn export(self: &Rc<Self>) {
        let Some(epoch) = self.admission() else {
            return;
        };
        let state = self.panel.state.clone();
        self.write(epoch, Page::Exporting, move || {
            prompt_bundle_export(None, &state)
                .map(Page::Exported)
                .unwrap_or_else(|error| Page::Failed(Failure::Export(error.code)))
        });
    }

    fn apply(self: &Rc<Self>, policy: Policy) {
        if untracked(|| self.busy() || self.panel.host.covers_content()) {
            return;
        }
        let Some((epoch, prepared)) = self.page.with_untracked(|page| match page {
            Page::Review(r) => Some((r.epoch, r.prepared.clone())),
            _ => None,
        }) else {
            return;
        };
        let state = self.panel.state.clone();
        if state.authorization_snapshot().ok() != Some(epoch) {
            self.page.set(Page::Failed(Failure::Stale));
            self.return_focus();
            return;
        }
        self.write(epoch, Page::Importing, move || {
            let counts = Counts::new(&prepared);
            match apply_bundle(prepared, policy, &state) {
                Ok(out) => Page::Imported(out, counts),
                Err(error) => Page::Failed(Failure::Import(error.code)),
            }
        });
    }

    // The application owner must release the maintenance gate and refresh a
    // visible library even when navigation disposed the Data & Backups page.
    fn write(
        self: &Rc<Self>,
        epoch: AuthorizationSnapshot,
        pending: Page,
        run: impl FnOnce() -> Page + Send + 'static,
    ) {
        let busy = self.panel.maintenance_busy;
        let live = self.clone();
        let import = matches!(pending, Page::Importing);
        busy.set(true);
        self.page.set(pending);
        self.panel.owner.run(|| {
            spawn(async move {
                let result = blocking(run).await.unwrap_or(Page::Failed(if import {
                    Failure::Import(ErrorCode::Internal)
                } else {
                    Failure::Export(ErrorCode::Internal)
                }));
                let changed = matches!(result, Page::Imported(..));
                batch(|| {
                    live.publish(epoch, result);
                    busy.set(false);
                });
                if changed {
                    (live.on_import)();
                }
                if import && live.owner.is_live() {
                    live.return_focus();
                }
            });
        });
    }

    fn publish(&self, epoch: AuthorizationSnapshot, next: Page) {
        if self.owner.is_live()
            && !self
                .panel
                .state
                .publish_if_current(epoch, || self.page.set(next))
                .unwrap_or(false)
        {
            self.page.set(Page::Failed(Failure::Stale));
        }
    }
}
