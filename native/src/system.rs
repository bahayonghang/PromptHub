#[cfg(all(test, not(target_os = "macos")))]
#[path = "system/macos.rs"]
mod macos;
#[cfg(windows)]
#[path = "system/windows.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "system/macos.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "system/linux.rs"]
mod platform;
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
#[path = "system/unsupported.rs"]
mod platform;
mod work;

use std::{cell::RefCell, rc::Rc};

use nsh_core::{
    Checked, LiveRegion,
    element::{Owner, after_render},
    prelude::*,
};
use prompthub_core::{
    commands::{self, system},
    error::{AppError, ErrorCode},
    models::Settings,
    services::window::{self, CloseAction, PlatformFeature, RuntimePathsReport},
    state::{AppState, AuthorizationSnapshot},
};
use prompthub_native::publication::LibraryView;

use crate::{
    controls::{Panel, action, focus_ref},
    design::Palette,
    preferences::{
        index::{CopyText, Item},
        row,
    },
    workbench::rail::Icon,
};

crate::catalog!(
    Words,
    "system",
    version,
    platform,
    refresh,
    close,
    ask,
    minimize,
    exit,
    login,
    on,
    off,
    login_hint,
    conflict,
    notifications,
    test,
    sample,
    submitted,
    denied,
    paths,
    data,
    database,
    media,
    rule,
    backup,
    log,
    open,
    reveal,
    opened,
    cache,
    clear,
    confirm,
    cancel,
    cleared,
    working,
    saved,
    failed,
    unavailable,
);

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Data,
    Database,
    Media,
    Rules,
    Backup,
    Log,
}

#[derive(Clone, Copy, PartialEq)]
enum Job {
    Refresh,
    Close(CloseAction),
    Login(bool),
    Notify(&'static str),
    Open(Target),
    Clear(AuthorizationSnapshot),
}

enum Update {
    Report(
        RuntimePathsReport,
        Result<bool, ErrorCode>,
        Result<u64, ErrorCode>,
    ),
    Saved(Box<Settings>),
    Registered(bool),
    Cleared(u64),
    Dispatched,
}

impl Job {
    fn run(self, state: &AppState) -> Result<Update, AppError> {
        match self {
            Self::Refresh => {
                commands::ensure_ready(state)?;
                let _lease = state.admit(false)?;
                let paths = system::runtime_paths(state)?;
                let login = system::require_capability(
                    state,
                    window::probe_capabilities(),
                    PlatformFeature::AutoLaunch,
                )
                .and_then(|_| platform::login_status())
                .map_err(|e| e.code);
                let cache = system::cache_size(state).map_err(|e| e.code);
                Ok(Update::Report(paths, login, cache))
            }
            Self::Login(enabled) => {
                work::set_login(state, enabled, platform::set_login)?;
                Ok(Update::Registered(enabled))
            }
            Self::Close(action) => work::set_close(state, action)
                .map(Box::new)
                .map(Update::Saved),
            Self::Notify(body) => {
                work::notify(state, "PromptHub", body, platform::notify)?;
                Ok(Update::Dispatched)
            }
            Self::Open(target) => {
                let paths = &state.paths;
                let database;
                let path = match target {
                    Target::Data => &paths.data,
                    Target::Database => {
                        database = window::database_path(paths);
                        &database
                    }
                    Target::Media => &paths.media,
                    Target::Rules => &paths.rule,
                    Target::Backup => &paths.backup,
                    Target::Log => &paths.log,
                };
                work::open(state, path, platform::reveal)?;
                Ok(Update::Dispatched)
            }
            Self::Clear(snapshot) => {
                system::clear_cache_confirmed(state, snapshot).map(Update::Cleared)
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Working,
    Done,
    Failed(ErrorCode),
}

struct Session {
    panel: Panel,
    owner: Owner,
    reads: RefCell<LibraryView>,
    status: Signal<Option<(Job, Status)>>,
    paths: Signal<Option<Rc<RuntimePathsReport>>>,
    login: Signal<Option<Result<bool, ErrorCode>>>,
    cache: Signal<Option<Result<u64, ErrorCode>>>,
    confirmation: Signal<Option<AuthorizationSnapshot>>,
    clear_button: ElementRef,
    selected: ElementRef,
    login_button: ElementRef,
}

pub(crate) fn sections(panel: Panel) -> (AnyElement, AnyElement) {
    let session = Rc::new(Session {
        panel,
        owner: Owner::current(),
        reads: RefCell::default(),
        status: signal(None),
        paths: signal(None),
        login: signal(None),
        cache: signal(None),
        confirmation: signal(None),
        clear_button: focus_ref(),
        selected: focus_ref(),
        login_button: focus_ref(),
    });
    let mount = session.clone();
    effect(move || {
        if !mount.panel.maintenance_busy.get()
            && !mount.panel.saving.get()
            && mount.status.get_untracked().is_none()
        {
            mount.run(Job::Refresh);
        }
    });
    // Both groups share the same report, admission gate and job receipts.
    let design = session.panel.design;
    let language = session.panel.language;
    let group = move |title, hint, controls| row(design, Icon::Monitor, title, hint, controls);
    let startup = session.clone();
    let window = dynamic(move || {
        let session = &startup;
        let w = Words::for_tag(language.get());
        let t = CopyText::for_tag(language.get());
        let c = design.get().colors;
        let close = session.clone();
        let login = session.clone();
        view()
            .flex_col()
            .flex_none()
            .gap_2()
            .child(
                group(
                    w.close,
                    t.close_hint,
                    view().child(dynamic(move || close.close_choices(w, c))),
                )
                .child(session.feedback(w, |job| matches!(job, Job::Close(_)))),
            )
            .child(
                group(
                    w.login,
                    w.login_hint,
                    view().child(dynamic(move || login.registration(w, c))),
                )
                .child(session.feedback(w, |job| matches!(job, Job::Login(_)))),
            )
    });
    let tools = dynamic(move || {
        let w = Words::for_tag(language.get());
        let t = CopyText::for_tag(language.get());
        let c = design.get().colors;
        let cache = session.clone();
        let paths = session.clone();
        let dialog = session.clone();
        view()
            .flex_col()
            .flex_none()
            .gap_2()
            .child(
                flow()
                    .child(
                        session
                            .button(w.refresh, w.refresh, c, Job::Refresh)
                            .element_ref(&Item::SystemRefresh.target()),
                    )
                    .child(session.feedback(w, |job| job == Job::Refresh)),
            )
            .child(group(
                w.notifications,
                t.notify_hint,
                flow()
                    .child(
                        session
                            .button(w.test, w.test, c, Job::Notify(w.sample))
                            .test_id("notification-test")
                            .element_ref(&Item::Notifications.target()),
                    )
                    .child(session.feedback(w, |job| matches!(job, Job::Notify(_)))),
            ))
            .child(
                group(
                    w.cache,
                    t.cache_hint,
                    view().child(dynamic(move || cache.cache_controls(w, c))),
                )
                .child(session.feedback(w, |job| matches!(job, Job::Clear(_)))),
            )
            .child(
                group(w.paths, t.path_list_hint, view()).child(dynamic(move || {
                    let report = paths.paths.get();
                    if report.is_none()
                        && matches!(paths.status.get(), Some((Job::Refresh, Status::Failed(_))))
                    {
                        for item in [
                            Item::Login,
                            Item::Cache,
                            Item::DataFolder,
                            Item::Database,
                            Item::MediaFolder,
                            Item::RulesFolder,
                            Item::BackupsFolder,
                            Item::Logs,
                        ] {
                            item.unavailable(w.failed);
                        }
                    }
                    report.map(|report| paths.locations(w, c, &report))
                })),
            )
            .child(dynamic(move || {
                dialog.confirmation.get()?;
                let dialog = dialog.clone();
                Some(dialog.panel.host.present(move || dialog.dialog(w, c)))
            }))
    });
    (window.into_element(), tools.into_element())
}

impl Session {
    fn busy(&self) -> bool {
        self.panel.maintenance_busy.get()
            || self.panel.saving.get()
            || matches!(self.status.get(), Some((_, Status::Working)))
    }

    fn run(self: &Rc<Self>, job: Job) {
        if !self.owner.is_live() || untracked(|| self.busy()) {
            return;
        }
        let (permit, _) = match self.reads.borrow_mut().request(&self.panel.state) {
            Ok(request) => request,
            Err(e) => return self.fail(job, e.code),
        };
        let shared = match job {
            Job::Login(_) | Job::Close(_) => Some(self.panel.saving),
            Job::Clear(_) => Some(self.panel.maintenance_busy),
            _ => None,
        };
        batch(|| {
            self.status.set(Some((job, Status::Working)));
            if let Some(flag) = shared {
                flag.set(true);
            }
        });
        let state = self.panel.state.clone();
        let admitted = permit.authorization();
        let worker = blocking(move || {
            if admitted != state.authorization_snapshot()? {
                return Err(AppError::unauthorized("Library access changed"));
            }
            job.run(&state)
        });
        let session = self.clone();
        let owner = if shared.is_some() {
            self.panel.owner
        } else {
            self.owner
        };
        owner.run(|| {
            spawn(async move {
                let result = worker
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("System worker stopped")));
                batch(|| {
                    if let Some(flag) = shared {
                        flag.set(false);
                    }
                    let committed =
                        permit.publish(&session.panel.state, || session.apply(job, result));
                    if session.owner.is_live() {
                        match committed {
                            Ok(true) => {}
                            Ok(false) => session.fail(job, ErrorCode::Unauthorized),
                            Err(error) => session.fail(job, error.code),
                        }
                    }
                });
            });
        });
    }

    fn fail(&self, job: Job, code: ErrorCode) {
        match job {
            Job::Refresh => {
                self.login.set(None);
                self.cache.set(None);
                self.paths.set(None);
            }
            Job::Login(_) => self.login.set(Some(Err(code))),
            Job::Clear(_) => self.cache.set(Some(Err(code))),
            _ => {}
        }
        self.status.set(Some((job, Status::Failed(code))));
    }

    fn apply(&self, job: Job, result: Result<Update, AppError>) {
        // Accepted settings belong to the workspace even if the user left the pane.
        let live = self.owner.is_live();
        match result {
            Ok(Update::Saved(settings)) => {
                self.panel.settings.set(Rc::new(*settings));
                if !live {
                    return;
                }
                let focus = self.selected;
                after_render(move || focus.focus());
            }
            _ if !live => return,
            Ok(Update::Registered(enabled)) => {
                self.login.set(Some(Ok(enabled)));
                let focus = self.login_button;
                after_render(move || focus.focus());
            }
            Ok(Update::Report(paths, login, cache)) => {
                self.paths.set(Some(Rc::new(paths)));
                self.login.set(Some(login));
                self.cache.set(Some(cache));
            }
            Ok(Update::Cleared(size)) => {
                self.cache.set(Some(Ok(size)));
                let origin = self.clear_button;
                after_render(move || origin.focus());
            }
            Ok(Update::Dispatched) => {}
            Err(error) => return self.fail(job, error.code),
        }
        self.status.set(Some((job, Status::Done)));
    }

    fn button(
        self: &Rc<Self>,
        caption: impl IntoReactive<SharedString>,
        label: impl Into<SharedString>,
        c: Palette,
        job: Job,
    ) -> View {
        let session = self.clone();
        let disabled = self.clone();
        action(caption, label, c, move || session.run(job))
            .max_w_full()
            .disabled(move || disabled.busy())
    }

    fn feedback(&self, w: &'static Words, matches: impl Fn(Job) -> bool + 'static) -> AnyElement {
        let status = self.status;
        dynamic(move || {
            let (job, stage) = status.get().filter(|(job, _)| matches(*job))?;
            let message = match stage {
                Status::Working => w.working,
                Status::Done => match job {
                    Job::Refresh => return None,
                    Job::Notify(_) => w.submitted,
                    Job::Open(_) => w.opened,
                    Job::Clear(_) => w.cleared,
                    Job::Close(_) | Job::Login(_) => w.saved,
                },
                Status::Failed(code) => {
                    if matches!(job, Job::Login(_) | Job::Clear(_)) {
                        return None;
                    }
                    let message =
                        if matches!(job, Job::Notify(_)) && code == ErrorCode::Unauthorized {
                            w.denied
                        } else {
                            w.failed
                        };
                    return Some(failure(w, message, code));
                }
            };
            Some(announce(message))
        })
        .into_element()
    }

    fn choices<const N: usize>(
        self: &Rc<Self>,
        (item, title): (Item, &'static str),
        c: Palette,
        current: Job,
        focus: ElementRef,
        options: [(Job, &'static str); N],
    ) -> View {
        let targets = item.choice_targets(&options, current, focus);
        let buttons = options
            .into_iter()
            .zip(targets)
            .map(|((job, name), target)| {
                let chosen = current == job;
                let session = self.clone();
                self.button(name, format!("{title}: {name}"), c, job)
                    .element_ref(&target)
                    .accessibility_state(move || AccessibilityState {
                        pressed: Some(if chosen {
                            Checked::True
                        } else {
                            Checked::False
                        }),
                        disabled: session.busy(),
                        ..Default::default()
                    })
                    .map(|button| crate::workbench::rail::marked(button, move || chosen, c))
            });
        flow().children(buttons)
    }

    fn close_choices(self: &Rc<Self>, w: &'static Words, c: Palette) -> View {
        let saved = self.panel.settings.get();
        let current = saved
            .close_action
            .as_deref()
            .and_then(|value| window::parse_close_action(value).ok())
            .unwrap_or(CloseAction::Ask);
        self.choices(
            (Item::Close, w.close),
            c,
            Job::Close(current),
            self.selected,
            [
                (Job::Close(CloseAction::Ask), w.ask),
                (Job::Close(CloseAction::Minimize), w.minimize),
                (Job::Close(CloseAction::Exit), w.exit),
            ],
        )
    }

    fn registration(self: &Rc<Self>, w: &'static Words, c: Palette) -> View {
        let enabled = match self.login.get() {
            None => return view(),
            Some(Err(code)) => {
                let message = if code == ErrorCode::Conflict {
                    w.conflict
                } else {
                    w.failed
                };
                Item::Login.unavailable(if code == ErrorCode::CapabilityUnavailable {
                    w.unavailable
                } else {
                    message
                });
                return view().child(failure(w, message, code));
            }
            Some(Ok(enabled)) => enabled,
        };
        self.choices(
            (Item::Login, w.login),
            c,
            Job::Login(enabled),
            self.login_button,
            [(Job::Login(true), w.on), (Job::Login(false), w.off)],
        )
    }

    fn cache_controls(self: &Rc<Self>, w: &'static Words, c: Palette) -> View {
        let bytes = match self.cache.get() {
            None => return view(),
            Some(Err(code)) => {
                Item::Cache.unavailable(w.failed);
                return view().child(failure(w, w.failed, code));
            }
            Some(Ok(size)) => size,
        };
        let show = self.clone();
        let disabled = self.clone();
        flow().child(text(format!("{bytes} B"))).child(
            action(w.clear, w.clear, c, move || {
                if show.panel.host.active() && !show.busy() {
                    match show.panel.state.authorization_snapshot() {
                        Ok(snapshot) => show.confirmation.set(Some(snapshot)),
                        Err(error) => show.cache.set(Some(Err(error.code))),
                    }
                }
            })
            .test_id("cache-clear")
            .element_ref(&Item::Cache.bind(self.clear_button))
            .disabled(move || disabled.busy()),
        )
    }

    fn dialog(self: &Rc<Self>, w: &'static Words, c: Palette) -> Dialog {
        let confirmation = self.confirmation;
        let origin = self.clear_button;
        let panel = element_ref();
        let host = self.panel.host;
        let cancel = move || {
            if host.accepts_dialog_input() {
                origin.focus_back(panel);
                confirmation.set(None);
            }
        };
        let safe = focus_ref();
        after_render(move || safe.focus());
        let session = self.clone();
        let confirm = move || {
            if host.accepts_dialog_input()
                && let Some(snapshot) = confirmation.get_untracked()
            {
                confirmation.set(None);
                session.run(Job::Clear(snapshot));
            }
        };
        let content = crate::design::overlay(c)
            .element_ref(&panel)
            .test_id("cache-confirmation")
            .role(AccessibilityRole::AlertDialog)
            .label(w.confirm)
            .text_color(rgb(c.ink))
            .text_size(px(14.))
            .flex_col()
            .w_full()
            .max_w(px(480.))
            .p_5()
            .gap_4()
            .child(
                text(w.confirm)
                    .role(AccessibilityRole::Header)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                flow()
                    .justify_end()
                    .child(action(w.cancel, w.cancel, c, cancel).element_ref(&safe))
                    .child(action(w.clear, w.clear, c, confirm)),
            );
        host.confirmation(content, &self.panel, cancel)
    }

    fn locations(
        self: &Rc<Self>,
        w: &'static Words,
        c: Palette,
        paths: &RuntimePathsReport,
    ) -> View {
        let mut column = view().flex_col().gap_3();
        for (target, item, label, path) in [
            (Target::Data, Item::DataFolder, w.data, &paths.data),
            (
                Target::Database,
                Item::Database,
                w.database,
                &paths.database,
            ),
            (Target::Media, Item::MediaFolder, w.media, &paths.media),
            (Target::Rules, Item::RulesFolder, w.rule, &paths.rule),
            (Target::Backup, Item::BackupsFolder, w.backup, &paths.backup),
            (Target::Log, Item::Logs, w.log, &paths.log),
        ] {
            let caption = if target == Target::Database {
                w.reveal
            } else {
                w.open
            };
            let job = Job::Open(target);
            column = column.child(
                view()
                    .flex_col()
                    .flex_none()
                    .gap_1()
                    .child(
                        flow()
                            .child(text(label).font_weight(FontWeight::SEMIBOLD))
                            .child(
                                self.button(caption, format!("{caption}: {label}"), c, job)
                                    .element_ref(&item.target()),
                            )
                            .child(self.feedback(w, move |active| active == job)),
                    )
                    .child(text(path.clone()).text_color(rgb(c.muted))),
            );
        }
        column
    }
}

fn flow() -> View {
    view().flex_row().flex_wrap().items_center().gap_2()
}

fn announce(message: impl IntoReactive<SharedString>) -> Text {
    text(message)
        .role(AccessibilityRole::Status)
        .accessibility_live_region(|| LiveRegion::Polite)
}

fn failure(w: &Words, message: &str, code: ErrorCode) -> Text {
    let message = if code == ErrorCode::CapabilityUnavailable {
        w.unavailable
    } else {
        message
    };
    announce(format!("{message} ({code})"))
}
