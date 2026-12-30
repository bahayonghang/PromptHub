//! One window owns all close requests, including those received before settings load.
mod exit;
pub(crate) mod frost;
mod material;
#[cfg(test)]
mod tests;

pub(crate) use exit::Exit;
use exit::{Intent, Phase, Quit};
#[cfg(windows)]
pub(crate) use material::system_high_contrast;
pub(crate) use material::{BackdropPreference, Material};
use std::time::Duration;

use nsh_core::{
    LiveRegion,
    desktop::{MainWindowOptions, WindowMode},
    element::{after_render, desktop, modal, on_key_with},
    prelude::*,
};
use prompthub_core::services::window::{CloseAction, parse_close_action};
use prompthub_native::routes::modal_keys;
use tokio::sync::{mpsc, oneshot};

use crate::{
    controls::{FocusMemory, Panel, action, focus_ref},
    library::Surface,
    tray::{Event, Tray},
};

pub(crate) fn main_options() -> MainWindowOptions {
    let mut options = MainWindowOptions::default();
    options.default_size = Some(size(px(1200.), px(800.)));
    options.attributes.title = Some("PromptHub".into());
    options.attributes.min_size = Some(Some(size(px(720.), px(600.))));
    // OS close, taskbar close and Alt+F4 must all go through the draft guard.
    options.attributes.close_on_press = Some(false);
    options
}

pub(crate) fn main_window() -> desktop::Window {
    // In NSH's v2 model the app root is hidden. Set the content size and
    // attributes on the window GPUI actually opens, with its system frame.
    let options = main_options();
    desktop::window()
        .id("main")
        .default_size(options.default_size.unwrap())
        .attributes(options.attributes)
}

crate::catalog!(
    Words,
    "window",
    heading,
    explain,
    hide,
    minimize,
    maximize,
    restore,
    fullscreen,
    leave_fullscreen,
    close,
    cancel,
    waiting,
    blocked,
    no_tray
);

pub(crate) fn window_mode() -> Memo<WindowMode> {
    let window = desktop::current_window();
    computed(move || window.state().map(|s| s.mode).unwrap_or_default())
}

impl Words {
    pub(crate) fn mode_labels(&self, mode: WindowMode) -> (&'static str, &'static str) {
        let maximize = if mode == WindowMode::Maximized {
            self.restore
        } else {
            self.maximize
        };
        let fullscreen = if mode == WindowMode::FullScreen {
            self.leave_fullscreen
        } else {
            self.fullscreen
        };
        (maximize, fullscreen)
    }
}

#[derive(Clone, Copy)]
pub struct Host {
    pub(crate) material: Signal<Material>,
    pub(crate) backdrop_supported: Signal<bool>,
    #[cfg(windows)]
    pub(crate) frost: Signal<bool>,
    pub(crate) authorization: Signal<Option<prompthub_core::state::AuthorizationSnapshot>>,
    phase: Signal<Phase>,
    confirming: Signal<bool>,
    tray: Signal<bool>,
    submitted: Signal<usize>,
    exit_epoch: Stored<u64>,
}

impl Panel {
    /// Count from submission, before the worker can acquire its core lease.
    /// Pane disposal and authorization changes may suppress delivery, not persistence.
    pub(crate) fn submit(&self, job: impl Future<Output = ()> + 'static) {
        let tracked = self.host.track(job);
        self.owner.run(|| {
            spawn(tracked);
        });
    }

    /// Release the queue barrier when core owns the request lease, not when
    /// the network finishes. A rejected worker drops the sender instead.
    pub(crate) fn pending_admission(&self) -> oneshot::Sender<()> {
        let (tx, rx) = oneshot::channel();
        self.submit(async move {
            let _ = rx.await;
        });
        tx
    }
}

impl Host {
    pub fn new() -> Self {
        Self {
            material: signal(Material::Solid),
            backdrop_supported: signal(false),
            #[cfg(windows)]
            frost: signal(false),
            authorization: signal(None),
            phase: signal(Phase::Opening(None)),
            confirming: signal(false),
            tray: signal(false),
            submitted: signal(0),
            exit_epoch: stored(0),
        }
    }

    pub(crate) fn background(self, colors: crate::design::Palette) -> Rgba {
        self.material.get().background(colors.window())
    }

    fn track(self, job: impl Future<Output = ()>) -> impl Future<Output = ()> {
        self.submitted.update(|n| *n += 1);
        async move {
            job.await;
            self.submitted.update(|n| *n -= 1);
        }
    }

    #[cfg(test)]
    pub(crate) fn has_submissions(self) -> bool {
        self.submitted.get() != 0
    }

    fn begin_drain(self, saving: bool, maintenance: bool) -> Option<Exit> {
        let exit = self
            .phase
            .get()
            .drain(saving, maintenance, self.submitted.get())?;
        self.phase.set(Phase::Draining);
        Some(exit)
    }

    pub fn active(self) -> bool {
        self.phase.get() == Phase::Active && !self.confirming.get()
    }

    pub fn covers_content(self) -> bool {
        self.confirming.get() || self.phase.get().covers_content()
    }

    // An asynchronous preview can finish while the OS close prompt is up.
    // NSH orders dialogs by presentation time, not position in the tree.
    // Wait to present a new one, but never unmount a form already in use.
    pub(crate) fn present(self, draw: impl Fn() -> Dialog + 'static) -> AnyElement {
        if self.accepts_dialog_input() {
            return draw().into_element();
        }
        let presented = std::cell::Cell::new(false);
        when(
            move || {
                if self.phase.get() == Phase::Active {
                    presented.set(true);
                }
                presented.get()
            },
            draw,
        )
        .into_element()
    }

    pub(crate) fn accepts_dialog_input(self) -> bool {
        self.phase.get_untracked() == Phase::Active
    }

    // Settings confirmations are local to their section, but shortcuts are
    // window-wide. The dialog owner releases the gate even on pane disposal.
    pub(crate) fn confirmation(
        self,
        panel: View,
        owner: &Panel,
        cancel: impl Fn() + Copy + 'static,
    ) -> Dialog {
        self.confirming.set(true);
        cleanup(move || self.confirming.set(false));
        effect(move || {
            if self.phase.get() == Phase::Active {
                on_key_with("escape", modal_keys(), move |_| cancel());
            }
        });
        modal()
            .animation(ModalAnimation::None)
            .close_on_escape(false)
            .close_on_backdrop_press(false)
            .on_cancel(cancel)
            .child(
                owner
                    .blocking(panel, move || self.phase.get() == Phase::Active)
                    .p_5(),
            )
    }

    pub(crate) fn exit_epoch(self) -> u64 {
        self.exit_epoch.get()
    }

    // A late install must not revive an intervening close, even after dismissal.
    fn supersede_install(self) {
        self.exit_epoch
            .replace(self.exit_epoch.get().wrapping_add(1));
    }

    /// The editor calls this only after successful persistence or explicit discard.
    pub(crate) fn approved(self, exit: Exit) {
        if self.phase.get_untracked() == Phase::Active
            && !matches!(exit, Exit::Restart(epoch) if epoch != self.exit_epoch())
        {
            self.phase.set(Phase::Waiting(exit));
        }
    }
}

impl Surface {
    pub fn install_window(self, saving: Signal<bool>, maintenance: Signal<bool>) {
        #[cfg(windows)]
        material::install(
            self.design,
            self.settings,
            self.host.material,
            self.host.frost,
            self.host.backdrop_supported,
        );
        #[cfg(not(windows))]
        {
            self.host.material.set(Material::Unsupported);
            self.host.backdrop_supported.set(false);
        }
        desktop::on_quit_request(move || self.quit());
        #[cfg(target_os = "macos")]
        desktop::on_reopen(move || self.activate());
        effect(move || {
            let Some(exit) = self.host.begin_drain(saving.get(), maintenance.get()) else {
                return;
            };
            let Some(live) = self.session.get_untracked() else {
                return desktop::quit();
            };
            let state = live.panel.state.clone();
            live.panel.owner.run(|| {
                spawn(async move {
                    match blocking(move || state.drain_for_exit(Duration::from_secs(30))).await {
                        Ok(Ok(())) => {
                            if matches!(exit, Exit::Restart(_)) {
                                prompthub_native::update::arm_restart();
                            }
                            desktop::quit();
                        }
                        _ => self.host.phase.set(Phase::Blocked),
                    }
                })
            });
        });
    }

    // The shell can take time to acknowledge a status item. Until it does,
    // close-to-tray must take the same safe path as an unavailable tray.
    fn attach_tray(self, language: &'static str) {
        spawn(async move {
            #[cfg(not(target_os = "macos"))]
            let started = blocking(move || tray(language)).await;
            // AppKit status items must be created and dropped on the UI thread.
            #[cfg(target_os = "macos")]
            let started = nsh_core::element::run_on_main_thread(move || tray(language)).await;
            let Ok(Some((tray, events))) = started else {
                return;
            };
            if matches!(
                self.host.phase.get_untracked(),
                Phase::Waiting(_) | Phase::Draining
            ) {
                return;
            }
            effect(move || tray.language(self.language.get()));
            self.tray_events(events).await;
        });
    }

    pub(crate) async fn tray_events(self, mut events: mpsc::UnboundedReceiver<Event>) {
        self.host.tray.set(true);
        while let Some(event) = events.recv().await {
            match event {
                Event::Show => self.activate(),
                Event::Exit => self.quit(),
                Event::Unavailable => break,
            }
        }
        self.host.tray.set(false);
        if self.host.phase.get_untracked() == Phase::Hidden {
            self.activate();
        }
    }

    pub fn ready(self, tray_language: Option<&'static str>) {
        let Phase::Opening(queued) = self.host.phase.get_untracked() else {
            return;
        };
        self.host.phase.set(Phase::Active);
        if let Some(language) = tray_language
            && queued != Some(Intent::Quit)
        {
            self.attach_tray(language);
        }
        if std::env::var_os("PROMPTHUB_MANAGED_SLOT").is_some() {
            if self.session.get_untracked().is_none() {
                return self.quit();
            }
            spawn(async move {
                if !matches!(
                    blocking(prompthub_native::update::acknowledge).await,
                    Ok(Ok(()))
                ) {
                    self.quit();
                }
            });
        }
        match queued {
            Some(Intent::Quit) => self.quit(),
            Some(Intent::Close) => self.close(),
            None if self
                .settings
                .with_untracked(|s| s.minimize_on_launch == Some(true)) =>
            {
                desktop::current_window().minimize();
            }
            None => {}
        }
    }

    pub fn activate(self) {
        if self.host.phase.get_untracked() == Phase::Hidden {
            self.host.phase.set(Phase::Active);
        }
        desktop::current_window().focus();
    }

    fn close(self) {
        self.host.supersede_install();
        let phase = self.host.phase;
        match phase.get_untracked() {
            Phase::Opening(None) => phase.set(Phase::Opening(Some(Intent::Close))),
            Phase::Active => {
                let policy = self.settings.with_untracked(|s| {
                    s.close_action
                        .as_deref()
                        .and_then(|v| parse_close_action(v).ok())
                        .unwrap_or(CloseAction::Ask)
                });
                match policy {
                    CloseAction::Ask => phase.set(Phase::Ask),
                    CloseAction::Minimize => self.park(),
                    CloseAction::Exit => self.quit(),
                }
            }
            _ => {}
        }
    }

    fn park(self) {
        if self.host.tray.get_untracked() {
            self.host.phase.set(Phase::Hidden);
            desktop::current_window().hide();
        } else {
            self.host.phase.set(Phase::Active);
            desktop::current_window().minimize();
        }
    }

    pub fn quit(self) {
        self.host.supersede_install();
        let phase = self.host.phase;
        let live = self
            .session
            .get_untracked()
            .filter(|live| live.editor.active());
        match phase.get_untracked().quit(live.is_some()) {
            Quit::Queue => phase.set(Phase::Opening(Some(Intent::Quit))),
            Quit::Ignore => {}
            Quit::Guard => {
                phase.set(Phase::Active);
                self.activate();
                // An explicit exit hands input to the unsaved-work guard.
                // No pending variable form may open above that decision.
                let live = live.unwrap();
                live.copy.revoke();
                live.editor.request_quit();
            }
            Quit::Wait { restore } => {
                if restore {
                    self.activate();
                }
                phase.set(Phase::Waiting(Exit::Quit));
            }
        }
    }

    pub fn window_dialog(self) -> AnyElement {
        desktop::current_window().on_close_press(move |_| self.close());
        let focus = use_context::<FocusMemory>();
        dynamic(move || {
            let phase = self.host.phase.get();
            if !phase.covers_content() {
                return None;
            }
            let words = Words::for_tag(self.language.get());
            let design = self.design;
            let panel = element_ref();
            let origin = focus.and_then(|memory| memory.0.get());
            let (title, dismissible) = match phase {
                Phase::Ask => (words.heading, true),
                Phase::Blocked => (words.blocked, true),
                _ => (words.waiting, false),
            };
            let cancel = move || {
                if dismissible && self.host.phase.get_untracked() == phase {
                    if let Some(stop) = origin
                        && !stop.return_from(panel)
                        && let Some(live) = self.session.get_untracked()
                        && !live.modal_active()
                        && !self.host.confirming.get_untracked()
                    {
                        // A refresh can dispose the invoking row. Do not select
                        // a replacement or restore an obsolete search snapshot.
                        live.search_field.focus_back(panel);
                    }
                    self.host.phase.set(Phase::Active);
                }
            };
            let mut body = crate::design::overlay(design)
                .element_ref(&panel)
                .role(if dismissible {
                    AccessibilityRole::AlertDialog
                } else {
                    AccessibilityRole::Dialog
                })
                .label(title)
                .test_id("window-dialog")
                .flex_col()
                .gap_3()
                .p_5()
                .w_full()
                .max_w(move || px(496. * design.get().scale.max(1.)))
                .max_h_full()
                .text_color(move || rgb(design.get().colors.ink))
                .child(
                    text(title)
                        .role(AccessibilityRole::Header)
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .accessibility_live_region(|| LiveRegion::Polite),
                );
            if dismissible {
                on_key_with("escape", modal_keys(), move |_| cancel());
                let safe = focus_ref();
                after_render(move || safe.focus());
                let mut buttons = view().flex_row().flex_wrap().gap_2().justify_end().child(
                    action(words.cancel, words.cancel, design, cancel)
                        .test_id("window-cancel")
                        .element_ref(&safe),
                );
                if phase == Phase::Ask {
                    let label = move || {
                        if self.host.tray.get() {
                            words.hide
                        } else {
                            words.minimize
                        }
                    };
                    body = body.child(
                        scroll()
                            .min_h(px(0.))
                            .flex_shrink_1()
                            .child(text(words.explain)),
                    );
                    buttons = buttons.child(
                        action(label, untracked(label), design, move || self.park())
                            .label(label)
                            .test_id("window-park"),
                    );
                }
                let quit = self.copy().quit;
                body =
                    body.child(buttons.child(
                        action(quit, quit, design, move || self.quit()).test_id("window-exit"),
                    ));
            }
            let backdrop = match self.session.get() {
                Some(live) => live
                    .panel
                    .blocking(body, move || self.host.phase.get() == phase),
                None => crate::design::backdrop(design).child(body),
            };
            Some(
                modal()
                    .animation(ModalAnimation::None)
                    .close_on_escape(false)
                    .close_on_backdrop_press(false)
                    .on_cancel(cancel)
                    .child(backdrop.p_5()),
            )
        })
        .into_element()
    }

    pub fn window_controls(self) -> AnyElement {
        use crate::{
            preferences::{
                index::{CopyText, Item},
                row,
            },
            workbench::rail::Icon,
        };
        let mode = window_mode();
        dynamic(move || {
            let colors = self.design.get().colors;
            let w = Words::for_tag(self.language.get());
            let mode = mode.get();
            let (maximize, fullscreen) = w.mode_labels(mode);
            let t = CopyText::for_tag(self.language.get());
            let mut group = row(
                self.design,
                Icon::Monitor,
                t.window_title,
                t.window_hint,
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        action(w.minimize, w.minimize, colors, || {
                            desktop::current_window().minimize()
                        })
                        .test_id("window-minimize")
                        .element_ref(&Item::WindowMin.target()),
                    )
                    .child(
                        action(maximize, maximize, colors, toggle_maximize)
                            .test_id("window-maximize")
                            .element_ref(&Item::WindowMax.target()),
                    )
                    .child(
                        action(fullscreen, fullscreen, colors, move || {
                            desktop::current_window().set_mode(if mode == WindowMode::FullScreen {
                                WindowMode::Normal
                            } else {
                                WindowMode::FullScreen
                            })
                        })
                        .test_id("window-fullscreen")
                        .element_ref(&Item::Fullscreen.target()),
                    )
                    .child(
                        action(w.close, w.close, colors, move || self.close())
                            .test_id("window-close")
                            .element_ref(&Item::WindowClose.target()),
                    ),
            );
            if !self.host.tray.get() {
                group = group.child(text(w.no_tray));
            }
            group
        })
        .into_element()
    }
}

#[cfg(windows)]
fn visible_main_hwnd() -> Option<windows::Win32::Foundation::HWND> {
    use windows::{
        Win32::UI::WindowsAndMessaging::{
            FindWindowExW, GetWindowThreadProcessId, IsWindowVisible,
        },
        core::{PCWSTR, w},
    };

    // SAFETY: restrict both operations to our visible content window, never
    // the hidden NSH host, a tray popup or another installation. UIA can
    // invoke maximize even when GetActiveWindow() is null.
    unsafe {
        let mut previous = None;
        while let Ok(hwnd) = FindWindowExW(None, previous, PCWSTR::null(), w!("PromptHub")) {
            previous = Some(hwnd);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() && IsWindowVisible(hwnd).as_bool() {
                return Some(hwnd);
            }
        }
    }
    None
}

#[cfg(windows)]
fn toggle_maximize() {
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{IsZoomed, PostMessageW, SC_MAXIMIZE, SC_RESTORE, WM_SYSCOMMAND},
    };

    // GPUI Fast implements zoom_window as SW_MAXIMIZE even when
    // NSH is restoring. Dispatch the same command as the OS title bar.
    if let Some(hwnd) = visible_main_hwnd() {
        // SAFETY: the command carries no pointer or borrowed payload.
        unsafe {
            let command = if IsZoomed(hwnd).as_bool() {
                SC_RESTORE
            } else {
                SC_MAXIMIZE
            };
            let _ = PostMessageW(
                Some(hwnd),
                WM_SYSCOMMAND,
                WPARAM(command as usize),
                LPARAM(0),
            );
        }
    }
}

#[cfg(not(windows))]
fn toggle_maximize() {
    let window = desktop::current_window();
    let maximized = window
        .state()
        .is_some_and(|s| s.mode == WindowMode::Maximized);
    window.set_mode(if maximized {
        WindowMode::Normal
    } else {
        WindowMode::Maximized
    });
}

fn tray(language: &'static str) -> Option<(Tray, mpsc::UnboundedReceiver<Event>)> {
    let (sender, receiver) = mpsc::unbounded_channel();
    Tray::start(language, sender)
        .ok()
        .map(|tray| (tray, receiver))
}
