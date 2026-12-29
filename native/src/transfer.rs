pub(crate) mod bundle;
mod provider;

use std::{rc::Rc, time::Duration};

use nsh_core::{Checked, LiveRegion, prelude::*};
use prompthub_core::{
    commands::sync::{ExportCancellation, begin_export},
    error::ErrorCode,
    services::sync::ExportScope,
    state::AccessPhase,
};

use crate::{
    controls::{Panel, action, focus_ref},
    design::Design,
    maintenance,
    preferences::{
        group, groups,
        index::{CopyText, Item},
    },
};
pub(crate) use provider::Provider;
use provider::{Draft, TestOutcome};

crate::catalog!(
    TransferText,
    "transfer",
    provider,
    active,
    endpoint,
    username,
    password,
    region,
    bucket,
    access_key,
    secret_key,
    stored,
    replacement,
    test,
    save,
    saving,
    saved,
    rejected,
    locked,
    reenter,
    testing,
    connected,
    invalid,
    blocked,
    denied,
    redirect,
    timeout,
    failed,
    export_title,
    export_hint,
    data,
    media,
    rule,
    included,
    excluded,
    choose,
    export,
    cancel,
    exporting,
    cancelling,
    cancelled,
    exported,
    conflict,
    export_failed,
);

pub fn section(panel: Panel, on_import: impl Fn() + 'static) -> AnyElement {
    let current = panel.settings.get_untracked();
    let selected = signal(Item::returning_provider().unwrap_or_else(|| {
        match current.sync.as_ref().map(|sync| sync.provider.as_str()) {
            Some("s3") => Provider::S3,
            _ => Provider::WebDav,
        }
    }));
    let webdav = Form::new(Draft::load(Provider::WebDav, &current));
    let s3 = Form::new(Draft::load(Provider::S3, &current));
    let export = Export::new();
    let bundle = bundle::Bundle::new(panel.clone(), export.running, on_import);
    if let Ok(mut changes) = panel.state.subscribe_authorization() {
        let preview = bundle.clone();
        spawn(async move {
            while let Ok(epoch) = changes.changed().await {
                batch(|| {
                    preview.revoke(epoch);
                    if export.running.with_untracked(Option::is_none) {
                        export.status.set(Archive::Idle);
                    }
                    for form in [webdav, s3] {
                        form.secret.set(String::new());
                        form.probe.set(None);
                        form.feedback.set(Feedback::Idle);
                    }
                });
            }
        });
    }
    let design = panel.design;
    let language = panel.language;
    let copy = move || TransferText::for_tag(language.get());
    let (backups, directory) = maintenance::groups(panel.clone(), bundle.active());
    let portable = group(design, move || bundle::Words::for_tag(language.get()).title)
        .test_id("data-portable")
        .child(dynamic(move || bundle.controls(design, copy())));
    let zip_panel = panel.clone();
    let zip = group(design, move || copy().export_title)
        .test_id("data-zip")
        .child(dynamic(move || export.controls(&zip_panel, copy(), design)));
    let remote = group(design, move || copy().provider)
        .test_id("data-remote")
        .child(dynamic(move || {
            let copy = copy();
            let settings = panel.clone();
            let mut providers = view().flex_row().flex_wrap().gap_2();
            let buttons = [focus_ref(), focus_ref()];
            Item::Provider.resolve(move |hit| {
                let index = hit
                    .option
                    .unwrap_or_else(|| usize::from(selected.get() == Provider::S3));
                Ok(buttons[index])
            });
            for ((name, provider), target) in [("WebDAV", Provider::WebDav), ("S3", Provider::S3)]
                .into_iter()
                .zip(buttons)
            {
                Item::Provider.remember(target, Some(provider.key()));
                providers = providers.child(
                    action(name, name, design, move || selected.set(provider))
                        .test_id(match provider {
                            Provider::WebDav => "remote-webdav",
                            Provider::S3 => "remote-s3",
                        })
                        .element_ref(&target)
                        .accessibility_state(move || AccessibilityState {
                            pressed: Some(checked(selected.get() == provider)),
                            ..Default::default()
                        })
                        .flex_row()
                        .gap_2()
                        .child(dynamic(move || {
                            if selected.get() == provider {
                                text(copy.active).into_element()
                            } else {
                                view().into_element()
                            }
                        })),
                );
            }
            view()
                .flex_col()
                .gap_3()
                .child(text(copy.replacement).text_color(move || rgb(design.get().colors.muted)))
                .child(providers)
                .child(dynamic(move || {
                    let form = match selected.get() {
                        Provider::WebDav => webdav,
                        Provider::S3 => s3,
                    };
                    form.fields(&settings, copy, design)
                }))
        }));
    view()
        .flex_col()
        .gap_6()
        .child(groups(design, [portable, zip, remote, backups]))
        .child(directory)
        .into_element()
}

fn write_blocker(panel: &Panel) -> Memo<Option<&'static str>> {
    let state = panel.state.clone();
    let maintenance = panel.maintenance_busy;
    let language = panel.language;
    computed(move || {
        let w = maintenance::Words::for_tag(language.get());
        if maintenance.get() {
            return Some(w.working);
        }
        match state.access_phase() {
            AccessPhase::Running => None,
            AccessPhase::Quiescing => Some(w.working),
            AccessPhase::PendingRestart => Some(w.restart),
            AccessPhase::FailedClosed => Some(w.closed),
        }
    })
}

fn destination(
    item: Item,
    provider: Option<Provider>,
    target: ElementRef,
    reason: impl Fn() -> Option<&'static str> + 'static,
) -> ElementRef {
    item.remember_transfer(target, provider);
    item.resolve(move |_| reason().map_or(Ok(target), Err));
    target
}

fn checked(value: bool) -> Checked {
    if value { Checked::True } else { Checked::False }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Feedback {
    Idle,
    Testing,
    Tested(TestOutcome),
    Saving,
    Saved,
    Rejected(ErrorCode),
}

impl Feedback {
    fn message(self, copy: &TransferText) -> &'static str {
        match self {
            Self::Idle => "",
            Self::Saving => copy.saving,
            Self::Saved => copy.saved,
            Self::Rejected(ErrorCode::Locked) => copy.locked,
            Self::Rejected(ErrorCode::Unauthorized) => copy.reenter,
            Self::Rejected(ErrorCode::Conflict) => copy.conflict,
            Self::Rejected(_) => copy.rejected,
            Self::Testing => copy.testing,
            Self::Tested(outcome) => match outcome {
                TestOutcome::Connected => copy.connected,
                TestOutcome::Invalid => copy.invalid,
                TestOutcome::Blocked => copy.blocked,
                TestOutcome::Denied => copy.denied,
                TestOutcome::Redirect => copy.redirect,
                TestOutcome::Timeout => copy.timeout,
                TestOutcome::Failed => copy.failed,
            },
        }
    }
}

#[derive(Clone, Copy)]
struct Form {
    owner: Owner,
    provider: Provider,
    endpoint: Signal<String>,
    username: Signal<String>,
    secret: Signal<String>,
    region: Signal<String>,
    bucket: Signal<String>,
    probe: Signal<Option<Rc<tokio::sync::oneshot::Sender<()>>>>,
    feedback: Signal<Feedback>,
}

impl Form {
    fn new(draft: Draft) -> Self {
        Self {
            owner: Owner::current(),
            provider: draft.provider,
            endpoint: signal(draft.endpoint),
            username: signal(draft.username),
            secret: signal(draft.secret),
            region: signal(draft.region),
            bucket: signal(draft.bucket),
            probe: signal_with(None, SignalEquals::Never),
            feedback: signal(Feedback::Idle),
        }
    }

    fn draft(self) -> Draft {
        Draft {
            provider: self.provider,
            endpoint: self.endpoint.get_untracked(),
            username: self.username.get_untracked(),
            secret: self.secret.get_untracked(),
            region: self.region.get_untracked(),
            bucket: self.bucket.get_untracked(),
        }
    }

    fn fields(self, panel: &Panel, copy: &'static TransferText, colors: Memo<Design>) -> View {
        let saving = panel.saving;
        let maintenance = panel.maintenance_busy;
        let busy = computed(move || {
            maintenance.get() || saving.get() || self.feedback.get() == Feedback::Testing
        });
        let blocker = write_blocker(panel);
        let access = panel.host.authorization;
        let save_reason = move || {
            blocker.get().or_else(|| {
                if busy.get() {
                    Some(copy.conflict)
                } else if self.secret.with(|s| !s.is_empty())
                    && !access.get().is_some_and(|a| a.is_unlocked())
                {
                    Some(copy.locked)
                } else {
                    None
                }
            })
        };
        let line = |item: Item, label: &'static str, value: Signal<String>, secret: bool| {
            let target = destination(item, Some(self.provider), element_ref(), move || {
                busy.get().then_some(copy.conflict)
            });
            view().flex_col().gap_1().child(text(label)).child(
                item.data_input(label, colors, target)
                    .value(value)
                    .on_change(move |next: &str| {
                        self.probe.set(None);
                        self.feedback.set(Feedback::Idle);
                        value.set(next.to_owned());
                    })
                    .test_id(&format!("remote-{item:?}").to_ascii_lowercase())
                    .auto_correct(false)
                    .auto_capitalize(AutoCapitalize::None)
                    .masked(secret)
                    .disabled(busy),
            )
        };
        let mut fields = view().flex_col().gap_3().child(line(
            Item::Endpoint,
            copy.endpoint,
            self.endpoint,
            false,
        ));
        let hints = CopyText::for_tag(panel.language.get());
        let (identity, secret) = match self.provider {
            Provider::WebDav => {
                for item in [Item::AccessKey, Item::SecretKey, Item::Region, Item::Bucket] {
                    item.unavailable(hints.need_s3);
                }
                (
                    (Item::Username, copy.username),
                    (Item::Secret, copy.password),
                )
            }
            Provider::S3 => {
                Item::Username.unavailable(hints.need_webdav);
                Item::Secret.unavailable(hints.need_webdav);
                fields = fields
                    .child(line(Item::Region, copy.region, self.region, false))
                    .child(line(Item::Bucket, copy.bucket, self.bucket, false));
                (
                    (Item::AccessKey, copy.access_key),
                    (Item::SecretKey, copy.secret_key),
                )
            }
        };
        let test = panel.clone();
        let save = panel.clone();
        let settings = panel.settings;
        fields
            .child(line(identity.0, identity.1, self.username, false))
            .child(line(secret.0, secret.1, self.secret, true))
            .child(
                text(move || {
                    settings.with(|settings| {
                        let stored = settings.has_sync_password == Some(true)
                            && settings
                                .sync
                                .as_ref()
                                .is_some_and(|s| s.provider == self.provider.key());
                        SharedString::from(if stored { copy.stored } else { "" })
                    })
                })
                .text_color(move || rgb(colors.get().colors.muted)),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        action(copy.test, copy.test, colors, move || self.test(&test))
                            .test_id("remote-test")
                            .element_ref(&destination(
                                Item::Test,
                                Some(self.provider),
                                focus_ref(),
                                move || busy.get().then_some(copy.conflict),
                            ))
                            .disabled(busy),
                    )
                    .child(
                        action(copy.save, copy.save, colors, move || self.save(&save))
                            .test_id("remote-save")
                            .element_ref(&destination(
                                Item::Save,
                                Some(self.provider),
                                focus_ref(),
                                save_reason,
                            ))
                            .disabled(move || busy.get() || blocker.get().is_some()),
                    ),
            )
            .child(
                text(move || SharedString::from(self.feedback.get().message(copy)))
                    .test_id("remote-status")
                    .role(AccessibilityRole::Status)
                    .accessibility_live_region(|| LiveRegion::Polite),
            )
    }

    fn test(self, panel: &Panel) {
        if panel.maintenance_busy.get_untracked()
            || !untracked(|| panel.host.active())
            || panel.saving.get_untracked()
            || matches!(
                self.feedback.get_untracked(),
                Feedback::Testing | Feedback::Saving
            )
        {
            return;
        }
        let state = panel.state.clone();
        let Ok(epoch) = state.authorization_snapshot() else {
            self.feedback.set(Feedback::Tested(TestOutcome::Failed));
            return;
        };
        let draft = self.draft();
        // Editing, lock changes and owner disposal all drop this specific sender.
        let (live, closed) = tokio::sync::oneshot::channel::<()>();
        let live = Rc::new(live);
        let current = Rc::downgrade(&live);
        self.probe.set(Some(live));
        self.feedback.set(Feedback::Testing);
        self.owner.run(|| {
            spawn(async move {
                let worker = state.clone();
                let outcome = blocking(move || {
                    tokio::runtime::Handle::current().block_on(async {
                        tokio::select! {
                            _ = closed => TestOutcome::Failed,
                            result = draft.test(&worker, Duration::from_secs(30)) => result,
                        }
                    })
                })
                .await
                .unwrap_or(TestOutcome::Failed);
                if current.strong_count() != 0 {
                    self.probe.set(None);
                    batch(|| {
                        if !state
                            .publish_if_current(epoch, || {
                                self.feedback.set(Feedback::Tested(outcome))
                            })
                            .unwrap_or(false)
                        {
                            self.feedback.set(Feedback::Idle);
                        }
                    });
                }
            });
        });
    }

    fn save(self, panel: &Panel) {
        let saving = panel.saving;
        if saving.get_untracked()
            || !untracked(|| panel.host.active())
            || panel.maintenance_busy.get_untracked()
            || panel.state.access_phase() != AccessPhase::Running
            || self.feedback.get_untracked() == Feedback::Testing
        {
            return;
        }
        let settings = panel.settings;
        let state = panel.state.clone();
        let Ok(epoch) = state.authorization_snapshot() else {
            self.feedback.set(Feedback::Rejected(ErrorCode::Internal));
            return;
        };
        if !epoch.is_unlocked() && self.secret.with_untracked(|s| !s.is_empty()) {
            self.feedback.set(Feedback::Rejected(ErrorCode::Locked));
            return;
        }
        let draft = self.draft();
        saving.set(true);
        self.feedback.set(Feedback::Saving);
        panel.owner.run(|| {
            spawn(async move {
                let worker = state.clone();
                let result = blocking(move || draft.save(&worker))
                    .await
                    .map_err(|_| ErrorCode::Internal)
                    .and_then(|result| result.map_err(|error| error.code));
                let feedback = match result {
                    Ok(saved) => {
                        settings.set(Rc::new(saved));
                        Feedback::Saved
                    }
                    Err(code) => Feedback::Rejected(code),
                };
                batch(|| {
                    if self.owner.is_live() {
                        let delivered = state.publish_if_current(epoch, || {
                            if feedback == Feedback::Saved {
                                self.secret.set(String::new());
                            }
                            self.feedback.set(feedback);
                        });
                        if let Err(error) = delivered {
                            self.feedback.set(Feedback::Rejected(error.code));
                        }
                    }
                    saving.set(false);
                });
            });
        });
    }
}

#[derive(Clone, Copy)]
struct Export {
    owner: Owner,
    data: Signal<bool>,
    media: Signal<bool>,
    rule: Signal<bool>,
    running: Signal<Option<ExportCancellation>>,
    status: Signal<Archive>,
}

#[derive(PartialEq)]
enum Archive {
    Idle,
    Writing,
    Cancelling,
    Cancelled,
    Saved(String),
    Conflict,
    Failed,
}

impl Export {
    fn new() -> Self {
        let export = Self {
            owner: Owner::current(),
            data: signal(true),
            media: signal(true),
            rule: signal(true),
            running: signal_with(None, SignalEquals::Never),
            status: signal(Archive::Idle),
        };
        cleanup(move || {
            if let Some(Some(cancel)) = export.running.try_get() {
                cancel.cancel();
            }
        });
        export
    }

    fn controls(self, panel: &Panel, copy: &'static TransferText, colors: Memo<Design>) -> View {
        let active = computed(move || self.running.with(Option::is_some));
        let empty = computed(move || !self.data.get() && !self.media.get() && !self.rule.get());
        let mut scopes = view().flex_row().flex_wrap().gap_2();
        for (item, label, flag) in [
            (Item::Data, copy.data, self.data),
            (Item::Media, copy.media, self.media),
            (Item::Rule, copy.rule, self.rule),
        ] {
            scopes = scopes.child(
                action(label, label, colors, move || {
                    flag.update(|checked| *checked = !*checked);
                    self.status.set(Archive::Idle);
                })
                .element_ref(&destination(item, None, focus_ref(), move || {
                    active.get().then_some(copy.exporting)
                }))
                .role(AccessibilityRole::Checkbox)
                .accessibility_state(move || AccessibilityState {
                    checked: Some(checked(flag.get())),
                    ..Default::default()
                })
                .disabled(active)
                .flex_row()
                .gap_2()
                .child(text(move || {
                    SharedString::from(if flag.get() {
                        copy.included
                    } else {
                        copy.excluded
                    })
                })),
            );
        }
        let blocker = write_blocker(panel);
        let panel = panel.clone();
        let reason = move || {
            blocker.get().or_else(|| {
                if empty.get() {
                    Some(copy.choose)
                } else {
                    active.get().then_some(copy.exporting)
                }
            })
        };
        view()
            .flex_col()
            .gap_3()
            .child(text(copy.export_hint).text_color(move || rgb(colors.get().colors.muted)))
            .child(scopes)
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        action(copy.export, copy.export, colors, move || self.start(&panel))
                            .test_id("zip-export")
                            .element_ref(&destination(Item::Zip, None, focus_ref(), reason))
                            .disabled(move || reason().is_some()),
                    )
                    .child(
                        action(copy.cancel, copy.cancel, colors, move || {
                            if let Some(cancel) = self.running.get_untracked() {
                                cancel.cancel();
                                self.status.set(Archive::Cancelling);
                            }
                        })
                        .disabled(move || {
                            !active.get() || self.status.with(|s| *s == Archive::Cancelling)
                        }),
                    ),
            )
            .child(
                text(move || {
                    self.status.with(|status| {
                        SharedString::from(match status {
                            Archive::Idle if empty.get() => copy.choose,
                            Archive::Idle => "",
                            Archive::Writing => copy.exporting,
                            Archive::Cancelling => copy.cancelling,
                            Archive::Cancelled => copy.cancelled,
                            Archive::Saved(path) => {
                                return format!("{} {path}", copy.exported).into();
                            }
                            Archive::Conflict => copy.conflict,
                            Archive::Failed => copy.export_failed,
                        })
                    })
                })
                .role(AccessibilityRole::Status)
                .accessibility_live_region(|| LiveRegion::Polite)
                .selectable(true),
            )
    }

    fn start(self, panel: &Panel) {
        let scope = ExportScope {
            data: self.data.get_untracked(),
            media: self.media.get_untracked(),
            rule: self.rule.get_untracked(),
        };
        if panel.maintenance_busy.get_untracked()
            || !untracked(|| panel.host.active())
            || panel.state.access_phase() != AccessPhase::Running
            || scope == ExportScope::default()
            || self.running.with_untracked(Option::is_some)
        {
            return;
        }
        let state = panel.state.clone();
        let Ok(epoch) = state.authorization_snapshot() else {
            self.status.set(Archive::Failed);
            return;
        };
        let job = match begin_export(scope, &panel.state, &panel.runtime) {
            Ok(job) => job,
            Err(error) => {
                self.status.set(if error.code == ErrorCode::Conflict {
                    Archive::Conflict
                } else {
                    Archive::Failed
                });
                return;
            }
        };
        self.running.set(Some(job.cancellation()));
        self.status.set(Archive::Writing);
        panel.submit(async move {
            let status = match blocking(move || job.run()).await {
                Ok(Ok(result)) if result.canceled => Archive::Cancelled,
                Ok(Ok(result)) => result.file_path.map_or(Archive::Failed, Archive::Saved),
                _ => Archive::Failed,
            };
            if self.owner.is_live() {
                batch(|| {
                    match state.publish_if_current(epoch, || self.status.set(status)) {
                        Ok(true) => {}
                        Ok(false) => self.status.set(Archive::Idle),
                        Err(_) => self.status.set(Archive::Failed),
                    }
                    self.running.set(None);
                });
            }
        });
    }
}
