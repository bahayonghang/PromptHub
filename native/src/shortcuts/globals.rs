use std::collections::HashMap;

use nsh_core::keymap::Keystroke;
use prompthub_core::error::AppError;

use super::plan::{Action, Plan};

/// Leases never leave the registering thread. One id per VK and modifier
/// combination also prevents a queued WM_HOTKEY from firing a different key.
pub struct Hotkeys<L>(HashMap<i32, (Action, L)>);

impl<L> Default for Hotkeys<L> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<L> Hotkeys<L> {
    pub fn replace(
        &mut self,
        plan: &Plan,
        register: impl Fn(i32, Keystroke) -> Result<L, AppError>,
    ) -> Result<(), AppError> {
        let mut desired = HashMap::new();
        let mut additions = HashMap::new();
        for row in plan.global() {
            let id = hotkey_id(row.stroke)?;
            desired.insert(id, row.action);
            if !self.0.contains_key(&id) {
                // On error, dropping just the staged leases rolls back the batch.
                additions.insert(id, (row.action, register(id, row.stroke)?));
            }
        }
        self.0.retain(|id, (action, _)| {
            if let Some(new) = desired.get(id) {
                *action = *new;
                true
            } else {
                false
            }
        });
        self.0.extend(additions);
        Ok(())
    }

    pub fn action(&self, id: i32) -> Option<Action> {
        self.0.get(&id).map(|(action, _)| *action)
    }
}

fn hotkey_id(stroke: Keystroke) -> Result<i32, AppError> {
    let m = stroke.modifiers;
    let vk = stroke
        .key
        .virtual_key()
        .ok_or_else(|| AppError::validation("Unsupported virtual key"))?;
    Ok(i32::from(vk)
        | (i32::from(m.alt) << 8)
        | (i32::from(m.ctrl) << 9)
        | (i32::from(m.shift) << 10)
        | (i32::from(m.cmd) << 11))
}
