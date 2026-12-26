//! One window owns all close requests, including those received before settings load.
use std::time::Duration;

use nsh_core::{
    LiveRegion,
    desktop::WindowMode,
    element::{after_render, desktop, modal, on_key_with},
    prelude::*,
};
use prompthub_core::services::window::{CloseAction, CloseDecision, parse_close_action};
use prompthub_native::routes::modal_keys;
use tokio::sync::mpsc;

use crate::{
    controls::{action, focus_ref},
    library::Surface,
    tray::{Event, Tray},
};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intent {
    Close,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Opening(Option<Intent>),
    Active,
    Hidden,
    Ask,
    Waiting,
    Draining,
    Blocked,
}

#[derive(Clone, Copy)]
pub struct Host {
    phase: Signal<Phase>,
    tray: Signal<bool>,
}

impl Host {
    pub fn new() -> Self {
        Self {
            phase: signal(Phase::Opening(None)),
            tray: signal(false),
        }
    }

    pub fn active(self) -> bool {
        self.phase.get() == Phase::Active
    }

    pub fn covers_content(self) -> bool {
        matches!(
            self.phase.get(),
            Phase::Ask | Phase::Waiting | Phase::Draining | Phase::Blocked
        )
    }

    /// The editor calls this only after successful persistence or explicit discard.
    pub fn approved(self) {
        if self.phase.get_untracked() == Phase::Active {
            self.phase.set(Phase::Waiting);
        }
    }
}

impl Surface {
    pub fn install_window(self, saving: Signal<bool>, maintenance: Signal<bool>) {
        let window = desktop::current_window();
        window.on_close_press(move |_| self.close());
        desktop::on_quit_request(move || self.quit());
        #[cfg(target_os = "macos")]
        desktop::on_reopen(move || self.activate());
        // Wait for already queued settings/file work before closing core admission.
        effect(move || {
            if self.host.phase.get() != Phase::Waiting || saving.get() || maintenance.get() {
                return;
            }
            self.host.phase.set(Phase::Draining);
            let Some(live) = self.session.get_untracked() else {
                return desktop::quit();
            };
            let state = live.panel.state.clone();
            live.panel.owner.run(|| {
                spawn(async move {
                    match blocking(move || state.drain_for_exit(Duration::from_secs(30))).await {
                        Ok(Ok(())) => desktop::quit(),
                        _ => {
                            prompthub_native::update::arm_restart(false);
                            self.host.phase.set(Phase::Blocked);
                        }
                    }
                })
            });
        });
    }

    pub fn ready(self, tray: Option<(Tray, mpsc::UnboundedReceiver<Event>)>) {
        if let Some((tray, mut events)) = tray {
            self.host.tray.set(true);
            effect(move || tray.language(self.language.get()));
            spawn(async move {
                while let Some(event) = events.recv().await {
                    match event {
                        Event::Show => self.activate(),
                        Event::Exit => self.quit(),
                        Event::Unavailable => {
                            self.host.tray.set(false);
                            if self.host.phase.get_untracked() == Phase::Hidden {
                                self.activate();
                            }
                            break;
                        }
                    }
                }
            });
        }
        let Phase::Opening(queued) = self.host.phase.get_untracked() else {
            return;
        };
        self.host.phase.set(Phase::Active);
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
                match policy.decision() {
                    CloseDecision::EmitCloseRequested => phase.set(Phase::Ask),
                    CloseDecision::Hide => self.park(),
                    CloseDecision::Terminate => self.quit(),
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
        let phase = self.host.phase;
        match phase.get_untracked() {
            Phase::Opening(_) => return phase.set(Phase::Opening(Some(Intent::Quit))),
            Phase::Waiting | Phase::Draining => return,
            Phase::Ask | Phase::Blocked => phase.set(Phase::Active),
            Phase::Hidden | Phase::Active => {}
        }
        if let Some(live) = self.session.get_untracked()
            && live.editor.active()
        {
            self.activate();
            live.editor.request_quit();
        } else {
            phase.set(Phase::Waiting);
        }
    }

    pub fn window_dialog(self) -> AnyElement {
        dynamic(move || {
            if !self.host.covers_content() {
                return None;
            }
            let phase = self.host.phase.get();
            let words = Words::for_tag(self.language.get());
            let colors = self.design.get().colors;
            let (title, dismissible) = match phase {
                Phase::Ask => (words.heading, true),
                Phase::Blocked => (words.blocked, true),
                _ => (words.waiting, false),
            };
            let cancel = move || {
                if dismissible {
                    self.host.phase.set(Phase::Active);
                }
            };
            let mut body = view()
                .role(AccessibilityRole::Dialog)
                .label(title)
                .test_id("window-dialog")
                .flex_col()
                .gap_3()
                .p_5()
                .w_full()
                .max_w(px(496.))
                .bg(rgb(colors.sheet))
                .text_color(rgb(colors.ink))
                .border_1()
                .border_color(rgb(colors.muted))
                .child(
                    text(title)
                        .font_weight(FontWeight::SEMIBOLD)
                        .accessibility_live_region(|| LiveRegion::Polite),
                );
            if dismissible {
                on_key_with("escape", modal_keys(), move |_| cancel());
                let safe = focus_ref();
                after_render(move || safe.focus());
                let mut buttons = view().flex_row().flex_wrap().gap_2().justify_end().child(
                    action(words.cancel, words.cancel, colors, cancel)
                        .test_id("window-cancel")
                        .element_ref(&safe),
                );
                if phase == Phase::Ask {
                    let label = if self.host.tray.get() {
                        words.hide
                    } else {
                        words.minimize
                    };
                    body = body.child(text(words.explain));
                    buttons = buttons.child(
                        action(label, label, colors, move || self.park()).test_id("window-park"),
                    );
                }
                let quit = self.copy().quit;
                body =
                    body.child(buttons.child(
                        action(quit, quit, colors, move || self.quit()).test_id("window-exit"),
                    ));
            }
            Some(
                modal()
                    .animation(ModalAnimation::None)
                    .close_on_escape(false)
                    .close_on_backdrop_press(false)
                    .on_cancel(cancel)
                    .child(
                        view()
                            .size_full()
                            .items_center()
                            .justify_center()
                            .p_5()
                            .child(body),
                    ),
            )
        })
        .into_element()
    }

    pub fn window_controls(self) -> AnyElement {
        let window = desktop::current_window();
        dynamic(move || {
            let colors = self.design.get().colors;
            let w = Words::for_tag(self.language.get());
            let mode = window.state().map(|s| s.mode).unwrap_or_default();
            let full = mode == WindowMode::FullScreen;
            let max = mode == WindowMode::Maximized;
            let fullscreen = if full {
                w.leave_fullscreen
            } else {
                w.fullscreen
            };
            let maximize = if max { w.restore } else { w.maximize };
            let mut group = view().flex_col().gap_2().child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        action(w.minimize, w.minimize, colors, || {
                            desktop::current_window().minimize()
                        })
                        .test_id("window-minimize"),
                    )
                    .child(
                        action(maximize, maximize, colors, toggle_maximize)
                            .test_id("window-maximize"),
                    )
                    .child(
                        action(fullscreen, fullscreen, colors, move || {
                            desktop::current_window().set_mode(if full {
                                WindowMode::Normal
                            } else {
                                WindowMode::FullScreen
                            })
                        })
                        .test_id("window-fullscreen"),
                    )
                    .child(
                        action(w.close, w.close, colors, move || self.close())
                            .test_id("window-close"),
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
fn toggle_maximize() {
    use windows::{
        Win32::{
            Foundation::{LPARAM, WPARAM},
            UI::WindowsAndMessaging::{
                FindWindowExW, GetWindowThreadProcessId, IsWindowVisible, IsZoomed, PostMessageW,
                SC_MAXIMIZE, SC_RESTORE, WM_SYSCOMMAND,
            },
        },
        core::{PCWSTR, w},
    };

    // GPUI Fast 0.1.23 implements zoom_window as SW_MAXIMIZE even when
    // NSH is restoring. Dispatch the same command as the OS title bar.
    // UIA can invoke this button when GetActiveWindow() is null.
    // SAFETY: target only this process's visible content window, not the
    // hidden NSH host, a tray popup or a different installation.
    unsafe {
        let mut previous = None;
        while let Ok(hwnd) = FindWindowExW(None, previous, PCWSTR::null(), w!("PromptHub")) {
            previous = Some(hwnd);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() && IsWindowVisible(hwnd).as_bool() {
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
                break;
            }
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

pub fn tray(language: &'static str) -> Option<(Tray, mpsc::UnboundedReceiver<Event>)> {
    let (sender, receiver) = mpsc::unbounded_channel();
    Tray::start(language, sender)
        .ok()
        .map(|tray| (tray, receiver))
}
