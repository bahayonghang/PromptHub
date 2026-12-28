use super::divider::{DEFAULT, MIN};
use crate::controls::Panel;
use nsh_core::prelude::*;
use prompthub_core::{commands::ensure_ready, error::AppError, state::AppState};
use prompthub_native::locale::LibraryText;
use std::{fs, io::Write};

const FILE: &str = "native-navigation-width";

#[derive(Clone, Copy, PartialEq)]
enum Failure {
    Read,
    Save,
}

#[derive(Clone, Copy)]
pub(crate) struct NavigationWidth {
    preferred: Signal<f32>,
    failure: Signal<Option<Failure>>,
    pending: Stored<Option<f32>>,
}

impl NavigationWidth {
    pub fn new(saved: Result<f32, AppError>) -> Self {
        Self {
            failure: signal(saved.is_err().then_some(Failure::Read)),
            preferred: signal(saved.unwrap_or(DEFAULT)),
            pending: stored(None),
        }
    }

    pub(super) fn get(self) -> f32 {
        self.preferred.get()
    }

    pub(super) fn error(self, copy: &'static LibraryText) -> Option<&'static str> {
        Some(match self.failure.get()? {
            Failure::Read => copy.navigation_read_failed,
            Failure::Save => copy.navigation_save_failed,
        })
    }

    pub fn read(state: &AppState) -> Result<f32, AppError> {
        ensure_ready(state)?;
        let _lease = state.admit(false)?;
        let path = state.config_path.with_file_name(FILE);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(DEFAULT),
            Ok(m) if m.is_file() && m.len() <= 64 => {}
            _ => return Err(AppError::io("Could not read navigation width")),
        }
        fs::read_to_string(path)
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|width| width.is_finite() && *width >= MIN)
            .ok_or_else(|| AppError::io("Invalid navigation width"))
    }

    pub(super) fn save(self, panel: &Panel, width: f32) {
        self.preferred.set(width);
        // Serialize writes and coalesce keyboard repeat. Keep the active write
        // and the newest choice in the window's normal shutdown drain.
        if self.pending.replace(Some(width)).is_some() {
            return;
        }
        let state = panel.state.clone();
        panel.submit(async move {
            while let Some(width) = self.pending.get() {
                let state = state.clone();
                let saved = matches!(blocking(move || write(&state, width)).await, Ok(Ok(())));
                if self.pending.get() == Some(width) {
                    self.pending.replace(None);
                    self.failure.set((!saved).then_some(Failure::Save));
                }
            }
        });
    }
}

fn write(state: &AppState, width: f32) -> Result<(), AppError> {
    ensure_ready(state)?;
    let _lease = state.admit(true)?;
    let path = state.config_path.with_file_name(FILE);
    let failure = |_| AppError::io("Could not save navigation width");
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(failure)?;
    write!(temp, "{width}").map_err(failure)?;
    temp.as_file().sync_all().map_err(failure)?;
    temp.persist(path).map_err(|e| failure(e.error))?;
    Ok(())
}
