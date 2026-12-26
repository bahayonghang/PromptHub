use std::{io::Write, rc::Rc};

use nsh_core::prelude::*;
use prompthub_core::{commands::ensure_ready, error::AppError, state::AppState};

use super::Editor;

const FILE: &str = "native-editor-mode";

// The browser preference was never part of a portable library. Keep this
// per-desktop choice beside the stable pointer, not in the shared settings.
fn read(state: &AppState) -> Result<bool, AppError> {
    ensure_ready(state)?;
    let _lease = state.admit(false)?;
    match std::fs::read(state.config_path.with_file_name(FILE)) {
        Ok(bytes) if bytes == b"text" => Ok(false),
        Ok(bytes) if bytes == b"chat" => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        _ => Err(AppError::io("could not read editor mode")),
    }
}

fn write(state: &AppState, chat: bool) -> Result<(), AppError> {
    ensure_ready(state)?;
    let _lease = state.admit(true)?;
    let path = state.config_path.with_file_name(FILE);
    let failure = |_| AppError::io("could not save editor mode");
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(failure)?;
    temp.write_all(if chat { b"chat" } else { b"text" })
        .map_err(failure)?;
    temp.as_file().sync_all().map_err(failure)?;
    temp.persist(path).map_err(|e| failure(e.error))?;
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct Preference {
    pub ready: Signal<bool>,
    pub writing: Signal<bool>,
    pub failed: Signal<bool>,
}

impl Preference {
    pub fn new() -> Self {
        Self {
            ready: signal(false),
            writing: signal(false),
            failed: signal(false),
        }
    }
}

impl Editor {
    pub(super) fn load_mode(self: &Rc<Self>) {
        let state = self.panel.state.clone();
        let editor = self.clone();
        spawn(async move {
            let result = blocking(move || read(&state)).await;
            batch(|| {
                editor.mode.failed.set(!matches!(result, Ok(Ok(_))));
                editor
                    .session
                    .borrow_mut()
                    .initial_mode(!matches!(result, Ok(Ok(false))));
                editor.mode.ready.set(true);
            });
        });
    }

    pub(super) fn choose_mode(self: &Rc<Self>, chat: bool) {
        if self.mode.writing.get_untracked()
            || !batch(|| self.session.borrow_mut().switch_mode(chat))
        {
            return;
        }
        let state = self.panel.state.clone();
        let mode = self.mode;
        mode.writing.set(true);
        let worker = blocking(move || write(&state, chat));
        self.panel.owner.run(|| {
            spawn(async move {
                let success = matches!(worker.await, Ok(Ok(())));
                mode.failed.set(!success);
                mode.writing.set(false);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_choice_survives_reopen_without_becoming_library_settings() {
        let dir = tempfile::tempdir().unwrap();
        for (before, after) in [(true, false), (false, true), (true, true)] {
            let state = prompthub_native::startup::open(dir.path()).unwrap();
            assert_eq!(read(&state).unwrap(), before);
            let settings = prompthub_core::commands::settings::settings_get(&state).unwrap();
            write(&state, after).unwrap();
            assert_eq!(
                settings,
                prompthub_core::commands::settings::settings_get(&state).unwrap()
            );
        }
    }
}
