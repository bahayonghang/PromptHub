mod notices;

use std::{cell::RefCell, rc::Rc};

use nsh_core::{Checked, LiveRegion, prelude::*};
use prompthub_core::{
    commands::{self, settings::settings_update},
    identity,
    models::Settings,
    services::updater::get_platform,
};
use prompthub_native::{
    publication::LibraryView,
    update::{Channel, Failure, Progress, Release, Staged, Updater},
};

use crate::{
    controls::{Panel, action},
    editor::Editor,
    preferences::{index::Item, row},
    workbench::rail::Icon,
};

crate::catalog!(
    Words,
    "updates",
    installed,
    licenses,
    hide_licenses,
    read_licenses,
    channel,
    stable,
    preview,
    unavailable,
    ready,
    check,
    checking,
    current,
    available,
    download,
    downloading,
    verifying,
    verified,
    install,
    installing,
    transport,
    blocked,
    signature,
    metadata,
    integrity,
    failed,
    busy,
    retry,
    saving,
    saved,
    fixture
);

enum Job {
    Channel(Channel),
    Check(Channel),
    Download(Release),
    Install(Staged),
}

enum Done {
    Saved(Box<Settings>),
    Checked(Option<Release>),
    Verified(Staged),
    Requested,
}

#[derive(Clone, PartialEq)]
enum Phase {
    Loading,
    Idle,
    Saving,
    Saved,
    Checking,
    Current,
    Available(String),
    Downloading,
    Verified(String),
    Installing,
    Error(Failure),
}

impl Phase {
    fn busy(&self) -> bool {
        matches!(
            self,
            Self::Saving | Self::Checking | Self::Downloading | Self::Installing
        )
    }

    fn message(&self, w: &Words, progress: Signal<Progress>) -> String {
        match self {
            Self::Loading => return String::new(),
            Self::Idle => w.ready,
            Self::Saving => w.saving,
            Self::Saved => w.saved,
            Self::Checking => w.checking,
            Self::Current => w.current,
            Self::Available(v) => return format!("{}: {v}", w.available),
            Self::Downloading => match progress.get() {
                Progress::Verifying => w.verifying,
                Progress::Downloading { received, total } => {
                    return format!(
                        "{}: {}% ({received} / {total} B)",
                        w.downloading,
                        received * 100 / total
                    );
                }
            },
            Self::Verified(v) => return format!("{}: {v}", w.verified),
            Self::Installing => w.installing,
            Self::Error(failure) => match failure {
                Failure::Unavailable => w.unavailable,
                Failure::Transport => w.transport,
                Failure::Blocked => w.blocked,
                Failure::Signature => w.signature,
                Failure::Metadata => w.metadata,
                Failure::Integrity => w.integrity,
                Failure::Install => w.failed,
                Failure::Busy => w.busy,
            },
        }
        .to_owned()
    }
}

struct Session {
    panel: Panel,
    editor: Rc<Editor>,
    owner: Owner,
    phase: Signal<Phase>,
    progress: Signal<Progress>,
    next: RefCell<Option<Job>>,
    reads: RefCell<LibraryView>,
}

impl Session {
    fn start(self: &Rc<Self>, job: Job) {
        let panel = &self.panel;
        if !self.owner.is_live()
            || self.phase.with_untracked(Phase::busy)
            || panel.saving.get_untracked()
            || panel.maintenance_busy.get_untracked()
            || !untracked(|| panel.host.active())
        {
            return;
        }
        let Ok((permit, _)) = self.reads.borrow_mut().request(&panel.state) else {
            self.phase.set(Phase::Error(Failure::Busy));
            return;
        };
        self.next.take();
        let initial = match &job {
            Job::Channel(_) => Phase::Saving,
            Job::Check(_) => Phase::Checking,
            Job::Download(release) => {
                self.progress.set(Progress::Downloading {
                    received: 0,
                    total: release.size(),
                });
                Phase::Downloading
            }
            Job::Install(_) => Phase::Installing,
        };
        let shared = match job {
            Job::Channel(_) => Some(panel.saving),
            Job::Install(_) => Some(panel.maintenance_busy),
            _ => None,
        };
        if let Some(flag) = shared {
            flag.set(true);
        }
        self.phase.set(initial);
        let state = panel.state.clone();
        let epoch = permit.authorization();
        let exit_epoch = panel.host.exit_epoch();
        let (tx, mut rx) = tokio::sync::watch::channel(None);
        let progress = self.progress;
        self.owner.run(|| {
            spawn(async move {
                while rx.changed().await.is_ok() {
                    if let Some(step) = *rx.borrow_and_update() {
                        progress.set(step);
                    }
                }
            })
        });
        let work = blocking(move || {
            commands::ensure_ready(&state).map_err(|_| Failure::Busy)?;
            if state.authorization_snapshot().ok() != Some(epoch) {
                return Err(Failure::Busy);
            }
            let updater = Updater::installed()?;
            let _lease = state
                .admit(matches!(job, Job::Install(_)))
                .map_err(|_| Failure::Busy)?;
            match job {
                Job::Channel(channel) => {
                    settings_update(&serde_json::json!({"updateChannel":channel.name()}), &state)
                        .map(|saved| Done::Saved(Box::new(saved)))
                        .map_err(|_| Failure::Busy)
                }
                Job::Check(channel) => updater.check(channel).map(Done::Checked),
                Job::Download(release) => updater
                    .download(release, |step| {
                        tx.send_replace(Some(step));
                    })
                    .map(Done::Verified),
                Job::Install(staged) => updater.request(staged).map(|_| Done::Requested),
            }
        });
        let session = self.clone();
        panel.owner.run(|| {
            spawn(async move {
                let result = work.await.unwrap_or(Err(Failure::Install));
                batch(|| {
                    if let Some(flag) = shared {
                        flag.set(false);
                    }
                    if let Ok(Done::Saved(saved)) = result {
                        session.panel.settings.set(Rc::new(*saved));
                        session.phase.try_set(Phase::Saved);
                        return;
                    }
                    if !session.owner.is_live() {
                        return;
                    }
                    let mut restart = false;
                    let committed = permit.publish(&session.panel.state, || {
                        session.phase.set(match result {
                            Ok(Done::Checked(None)) => Phase::Current,
                            Ok(Done::Checked(Some(release))) => {
                                let phase = Phase::Available(release.version().to_owned());
                                session.next.replace(Some(Job::Download(release)));
                                phase
                            }
                            Ok(Done::Verified(staged)) => {
                                let phase = Phase::Verified(staged.version().to_owned());
                                session.next.replace(Some(Job::Install(staged)));
                                phase
                            }
                            Ok(Done::Requested) => {
                                restart = true;
                                Phase::Idle
                            }
                            Ok(Done::Saved(_)) => unreachable!(),
                            Err(error) => Phase::Error(error),
                        });
                    });
                    if !committed.unwrap_or(false) {
                        session.phase.set(Phase::Error(Failure::Busy));
                    } else if restart
                        && session.panel.host.active()
                        && session.panel.host.exit_epoch() == exit_epoch
                    {
                        // The palette can open a draft while the request is being written.
                        // Only the editor can approve it, outside the authorization mutex.
                        session.editor.request_restart(epoch, exit_epoch);
                    }
                });
            })
        });
    }
}

pub fn section(panel: Panel, editor: Rc<Editor>) -> AnyElement {
    let phase = signal(Phase::Loading);
    let progress = signal(Progress::Verifying);
    let session = Rc::new(Session {
        panel,
        editor,
        owner: Owner::current(),
        phase,
        progress,
        next: RefCell::default(),
        reads: RefCell::default(),
    });
    spawn(async move {
        let available = blocking(|| Updater::installed().is_ok())
            .await
            .unwrap_or(false);
        phase.set(if !available {
            Phase::Error(Failure::Unavailable)
        } else if std::env::var_os("PROMPTHUB_UPDATE_FAILED").is_some() {
            Phase::Error(Failure::Install)
        } else {
            Phase::Idle
        });
    });
    // The installed version and its reader must outlive updater probes and jobs.
    let version = notices::version(&session.panel);
    let updates = dynamic(move || {
        let panel = &session.panel;
        let w = Words::for_tag(panel.language.get());
        let colors = panel.design.get().colors;
        let selected = panel.settings.with(|s| {
            if s.update_channel.as_deref() == Some("preview") {
                Channel::Preview
            } else {
                Channel::Stable
            }
        });
        let status = phase.get();
        let mut body = view().flex_col().flex_none().gap_3();
        if cfg!(feature = "update-fixture") {
            body = body.child(text(w.fixture).text_color(rgb(colors.muted)));
        }
        let unavailable = matches!(status, Phase::Loading | Phase::Error(Failure::Unavailable));
        let busy = panel.saving.get() || panel.maintenance_busy.get() || status.busy();
        if matches!(status, Phase::Error(Failure::Unavailable)) {
            Item::Channel.unavailable(w.unavailable);
            Item::Check.unavailable(w.unavailable);
            return body.child(
                row(panel.design, Icon::Download, w.check, w.unavailable, view())
                    .role(AccessibilityRole::Status)
                    .accessibility_live_region(|| LiveRegion::Polite),
            );
        }
        if !unavailable {
            let mut channels = view().flex_row().flex_wrap().items_center().gap_2();
            let targets = [crate::controls::focus_ref(), crate::controls::focus_ref()];
            Item::Channel.resolve(move |hit| {
                Ok(
                    if hit.detail == w.preview
                        || (hit.detail != w.stable && selected == Channel::Preview)
                    {
                        targets[1]
                    } else {
                        targets[0]
                    },
                )
            });
            for (choice, label) in [(Channel::Stable, w.stable), (Channel::Preview, w.preview)] {
                let chosen = choice == selected;
                let change = session.clone();
                channels = channels.child(
                    action(
                        label,
                        format!("{}: {label}", w.channel),
                        colors,
                        move || {
                            if !chosen {
                                change.start(Job::Channel(choice));
                            }
                        },
                    )
                    .element_ref(&targets[usize::from(choice == Channel::Preview)])
                    .map(|button| crate::workbench::rail::marked(button, move || chosen, colors))
                    .disabled(busy)
                    .accessibility_state(AccessibilityState {
                        pressed: Some(if chosen {
                            Checked::True
                        } else {
                            Checked::False
                        }),
                        disabled: busy,
                        ..Default::default()
                    }),
                );
            }
            body = body.child(row(
                panel.design,
                Icon::Download,
                w.channel,
                w.ready,
                channels,
            ));
        }
        body = body.child(
            text(move || SharedString::from(phase.with(|s| s.message(w, progress))))
                .role(AccessibilityRole::Status)
                .accessibility_live_region(|| LiveRegion::Polite),
        );
        if !unavailable && !busy {
            let caption = match status {
                Phase::Available(_) => w.download,
                Phase::Verified(_) => w.install,
                Phase::Error(_) => w.retry,
                _ => w.check,
            };
            let target = crate::controls::focus_ref();
            Item::Check.resolve(move |hit| {
                // Only one step exists at a time. Explain the required step
                // rather than focusing a different action (notably Install).
                let requested = if hit.detail == w.ready {
                    w.check
                } else {
                    hit.detail
                };
                if requested == caption || (requested == w.check && caption == w.retry) {
                    Ok(target)
                } else {
                    Err(caption)
                }
            });
            let run = session.clone();
            body = body.child(
                view().flex_row().child(
                    action(caption, caption, colors, move || {
                        let job = run.next.take().unwrap_or(Job::Check(selected));
                        run.start(job);
                    })
                    .test_id("update-action")
                    .element_ref(&target),
                ),
            );
        } else if !unavailable {
            Item::Check.unavailable(w.busy);
        }
        body
    });
    view()
        .flex_col()
        .flex_none()
        .gap_3()
        .child(version)
        .child(updates)
        .into_element()
}
