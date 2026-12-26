use prompthub_core::{error::ErrorCode, services::window::ShortcutMode};

use super::plan::Action;

prompthub_native::catalog!(
    Words,
    "shortcuts",
    title,
    hint,
    action,
    show,
    new_prompt,
    dashboard,
    scope,
    local,
    global,
    accelerator,
    add,
    edit,
    save,
    cancel,
    remove,
    pending,
    applied,
    invalid,
    conflict,
    denied,
    unavailable,
    failed,
    triggered,
    active,
    limit,
);

impl Words {
    pub fn name(&self, action: Action) -> &'static str {
        match action {
            Action::Show => self.show,
            Action::NewPrompt => self.new_prompt,
            Action::Dashboard => self.dashboard,
        }
    }

    pub fn mode(&self, scope: ShortcutMode) -> &'static str {
        match scope {
            ShortcutMode::Local => self.local,
            ShortcutMode::Global => self.global,
        }
    }

    pub fn failure(&self, code: ErrorCode) -> String {
        let message = match code {
            ErrorCode::Validation => self.invalid,
            ErrorCode::Conflict => self.conflict,
            ErrorCode::Unauthorized => self.denied,
            ErrorCode::CapabilityUnavailable => self.unavailable,
            _ => self.failed,
        };
        format!("{message} ({code})")
    }
}
