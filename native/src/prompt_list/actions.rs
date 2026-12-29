use super::{ListText, ListView, Row};
use crate::{
    controls::{choice_feedback, focus_ref},
    copy::CopyStatus,
    workbench::rail::{Icon, tooltip},
};
use nsh_core::{
    Checked,
    element::keystroke_label,
    keymap::{Key, Keystroke},
    prelude::*,
};

pub(super) const BUTTON: f32 = 36.;

impl ListText {
    pub(super) fn count(&self, usage: i64) -> String {
        self.compact.replace("{n}", &usage.to_string())
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Favorite,
    Edit,
    Info,
    Copy,
}

impl Action {
    pub(super) fn disabled(self, busy: bool, batch: bool, locked: bool) -> bool {
        busy || (matches!(self, Self::Edit | Self::Info) && batch) || (self == Self::Copy && locked)
    }

    fn icon(self, ink: u32, starred: bool, status: Option<CopyStatus>) -> AnyElement {
        let icon = match self {
            Self::Favorite => return Icon::favorite(ink, starred).into_element(),
            Self::Edit => Icon::Edit,
            Self::Info => Icon::Info,
            Self::Copy => match status {
                Some(CopyStatus::Copied) => Icon::Check,
                Some(CopyStatus::Failed) => Icon::Failed,
                None => Icon::Copy,
            },
        };
        icon.draw(ink).into_element()
    }
}

impl ListView {
    pub(super) fn usage_count(self, row: &Row, usage: Memo<i64>) -> View {
        let words = self.words;
        let count = text(move || words.count(usage.get()))
            .test_id(&format!("prompt-usage-{}", row.id))
            .text_sm()
            .text_color(rgb(self.design.colors.muted))
            .tabular_nums()
            .truncate();
        view()
            .test_id(&format!("prompt-count-{}", row.id))
            .accessible(true)
            .role(AccessibilityRole::Cell)
            .label(move || format!("{}: {}", words.uses, usage.get()))
            .child(if self.geometry.grid() {
                count
            } else {
                count.text_right()
            })
    }

    pub(super) fn actions(self, index: usize, row: &Row, busy: Memo<bool>) -> [View; 3] {
        let open = if row.locked {
            Action::Info
        } else {
            Action::Edit
        };
        [Action::Favorite, open, Action::Copy].map(|action| self.button(action, index, row, busy))
    }

    fn button(self, action: Action, index: usize, row: &Row, busy: Memo<bool>) -> View {
        let colors = self.design.colors;
        let words = self.words;
        let (grid, batch, edit, copy) = self.session.with(|s| {
            (
                s.grid_words(),
                s.organize.batch,
                s.editor.edit_label(),
                s.copy.words(),
            )
        });
        let locked = row.locked;
        let starred = row.favorite;
        let (name, label, shortcut) = match action {
            Action::Favorite if locked => ("favorite", grid.unlock, None),
            Action::Favorite => (
                "favorite",
                if starred { grid.remove } else { grid.add },
                Some("f"),
            ),
            Action::Edit => ("edit", edit, Some("enter")),
            Action::Info => ("show-info", words.info, Some("enter")),
            Action::Copy if locked => ("copy", copy.locked, None),
            Action::Copy => ("copy", copy.copy, Some("mod+enter")),
        };
        let shortcut = shortcut.map(|key| {
            Keystroke::parse_with(key, cfg!(target_os = "macos")).expect("prompt action shortcut")
        });
        // Capture the same extra shortcut that the hint and tooltip advertise.
        let keys = KeyCapture::keys(super::activation_keys().chain(shortcut.filter(|stroke| {
            !nsh_core::input::presses_focused_control(stroke.key, stroke.modifiers)
        })));
        let shortcut = shortcut.map(keystroke_label);
        let disabled = move || action.disabled(busy.get(), batch.get(), locked);
        let hint = computed(move || {
            if matches!(action, Action::Edit | Action::Info) && batch.get() {
                return words.exit_batch.to_owned();
            }
            if !disabled()
                && let Some(key) = &shortcut
            {
                return format!("{label} · {key}");
            }
            label.to_owned()
        });
        let target = match self.restoring_action {
            Some((i, key, target)) if (i, key) == (index, action) => target,
            _ => focus_ref(),
        };
        let ink = if action == Action::Favorite && starred {
            colors.accent
        } else {
            colors.muted
        };
        let activate = move || {
            self.clicks.replace(Default::default());
            if disabled() {
                return;
            }
            match action {
                Action::Favorite => self.favorite(index),
                Action::Edit | Action::Info => self.open(index, target),
                Action::Copy => self.copy(index, target),
            }
        };
        let button = view()
            .test_id(&format!("prompt-{name}-{}", row.id))
            .element_ref(&target)
            .on_focus(move || {
                self.remember_cursor(super::Cursor {
                    index,
                    action: Some(action),
                });
            })
            .accessible(true)
            .role(AccessibilityRole::Button)
            .hint(move || hint.get())
            .tooltip(tooltip(move || hint.get(), colors))
            .accessibility_state(move || AccessibilityState {
                pressed: (action == Action::Favorite).then_some(if starred {
                    Checked::True
                } else {
                    Checked::False
                }),
                busy: busy.get(),
                disabled: disabled(),
                ..Default::default()
            })
            .focusable(true)
            .disabled(disabled)
            .map(|button| crate::workbench::rail::disabled_mark(button, colors))
            .capture_keys(keys.clone())
            .on_key_down(move |event: &KeyEvent| {
                if event.default_prevented && !event.is_composing && !event.repeat {
                    let key = match event.key.as_str() {
                        "Enter" => Key::Enter,
                        " " => Key::Char(' '),
                        "f" | "F" => Key::Char('f'),
                        _ => return,
                    };
                    if !keys.captures_key(Some(&Keystroke {
                        key,
                        modifiers: event.modifiers,
                    })) {
                        return;
                    }
                    activate();
                }
            })
            .on_press(activate)
            .flex_none()
            .size(px(BUTTON))
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .map(|button| choice_feedback(button, colors));
        let name = format!("{label}: {}", row.title);
        if action != Action::Copy || locked {
            return button.label(name).child(action.icon(ink, starred, None));
        }
        // Keep the named button and its focus stable while only its mark changes.
        let id = row.id.clone();
        let status = computed(move || self.session.with(|s| s.copy.status(&id)));
        button
            .label(move || match status.get() {
                Some(result) => format!("{name} · {}", result.caption(copy)),
                None => name.clone(),
            })
            .child(dynamic(move || action.icon(ink, false, status.get())))
    }
}
