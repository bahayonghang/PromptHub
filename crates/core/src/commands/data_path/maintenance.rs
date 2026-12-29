//! In-process confirmations. The UI can display or drop a preview, but cannot
//! change the operation, substitute another target or replay it after failure.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::commands::{ensure_ready, read_operation, write_operation};
use crate::error::AppError;
use crate::services::data_path::{self, DataMarker, RecoverySource};
use crate::services::sync;
use crate::state::{AppState, AuthorizationSnapshot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Current,
    Migrate,
    Switch,
    Overwrite,
    Recover,
    Restore,
    Delete,
}

fn require_recovery(state: &AppState, available: bool) -> Result<(), AppError> {
    ensure_ready(state)?;
    if !available {
        return Err(AppError::capability_unavailable(
            "Data recovery unavailable",
        ));
    }
    Ok(())
}

pub fn scan(state: &AppState, available: bool) -> Result<Vec<RecoverySource>, AppError> {
    require_recovery(state, available)?;
    let _lease = read_operation(state)?;
    data_path::recovery_scan(&state.paths.data, &super::known_recovery_locations(state))
}

pub struct Preview {
    action: Action,
    active: PathBuf,
    target: PathBuf,
    markers: Vec<DataMarker>,
    owner: AuthorizationSnapshot,
    consumed: AtomicBool,
}

impl Preview {
    pub fn action(&self) -> Action {
        self.action
    }

    pub fn target(&self) -> &Path {
        &self.target
    }

    pub fn active(&self) -> &Path {
        &self.active
    }

    pub fn markers(&self) -> &[DataMarker] {
        &self.markers
    }

    pub fn path(state: &AppState, target: &Path, overwrite: bool) -> Result<Self, AppError> {
        let _lease = read_operation(state)?;
        let target = absolute(target)?;
        let action = if target == absolute(&state.paths.data)? {
            Action::Current
        } else if overwrite {
            Action::Overwrite
        } else if empty(&target)? {
            Action::Migrate
        } else {
            Action::Switch
        };
        Self::issue(state, target, action)
    }

    pub fn recovery(state: &AppState, source: &Path, available: bool) -> Result<Self, AppError> {
        require_recovery(state, available)?;
        let _lease = read_operation(state)?;
        Self::issue(state, absolute(source)?, Action::Recover)
    }

    pub fn backup(state: &AppState, id: &str, action: Action) -> Result<Self, AppError> {
        let _lease = read_operation(state)?;
        if !matches!(action, Action::Restore | Action::Delete) {
            return Err(AppError::validation("Invalid backup action"));
        }
        let target = sync::backup_directory(&state.paths.backup, id)?;
        Self::issue(state, target, action)
    }

    fn issue(state: &AppState, target: PathBuf, action: Action) -> Result<Self, AppError> {
        let mut preview = Self {
            action,
            active: absolute(&state.paths.data)?,
            target,
            markers: Vec::new(),
            owner: state.authorization_snapshot()?,
            consumed: AtomicBool::new(false),
        };
        preview.validate(state)?;
        if !matches!(action, Action::Restore | Action::Delete) {
            preview.markers = data_path::discover_markers(&preview.target);
        }
        Ok(preview)
    }

    fn backup_id(&self) -> Result<&str, AppError> {
        self.target
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| AppError::validation("Invalid backup identifier"))
    }

    fn validate(&self, state: &AppState) -> Result<(), AppError> {
        if self.owner != state.authorization_snapshot()? {
            return Err(AppError::unauthorized("Library access changed"));
        }
        // A missing pointer selects the default, not a previously selected
        // custom path. Never publish over a selection changed outside the app.
        let configured = data_path::read_configured_path(&state.config_path)?;
        let selected = configured
            .as_deref()
            .or_else(|| state.config_path.parent())
            .ok_or_else(|| AppError::validation("Missing bootstrap directory"))?;
        if self.active != absolute(&state.paths.data)?
            || self.target != absolute(&self.target)?
            || self.active != absolute(selected)?
        {
            return Err(AppError::validation("Library selection changed"));
        }
        data_path::validate_fixed_roots(&state.paths, &self.active)?;
        if self.action == Action::Current {
            return Ok(());
        }
        data_path::validate_separate_paths(&self.active, &self.target)?;
        if matches!(self.action, Action::Restore | Action::Delete) {
            if sync::backup_directory(&state.paths.backup, self.backup_id()?)? != self.target {
                return Err(AppError::validation("Backup selection changed"));
            }
            if self.action == Action::Restore {
                let data = self.target.join("data");
                if absolute(&data)? != data {
                    return Err(AppError::validation("Backup data is redirected"));
                }
                data_path::validate_database_directory(&data)?;
            }
        } else {
            data_path::validate_fixed_roots(&state.paths, &self.target)?;
            if self.action == Action::Migrate {
                if !empty(&self.target)? {
                    return Err(AppError::validation("A move needs an empty destination"));
                }
            } else {
                data_path::validate_database_directory(&self.target)?;
            }
        }
        Ok(())
    }

    /// Run on a blocking worker. Recheck identity after draining, without
    /// retaining any registry guard or shared operation lease during the wait.
    pub fn confirm(&self, state: &AppState, recovery_available: bool) -> Result<(), AppError> {
        if self.consumed.swap(true, Ordering::AcqRel) {
            return Err(AppError::validation("Confirmation already used"));
        }
        let change =
            |name| super::handoff_change(state, &self.target, name, || self.validate(state));
        match self.action {
            Action::Current => Err(AppError::validation("Already the active directory")),
            Action::Migrate => change("migrate"),
            Action::Switch => change("switch"),
            Action::Overwrite => change("overwrite"),
            Action::Delete => {
                let _lease = write_operation(state)?;
                self.validate(state)?;
                sync::backup_delete(&state.paths.backup, self.backup_id()?)
            }
            Action::Restore | Action::Recover => {
                if self.action == Action::Recover {
                    require_recovery(state, recovery_available)?;
                }
                let snapshot = (self.action == Action::Restore).then(|| self.target.join("data"));
                let source = snapshot.as_deref().unwrap_or(&self.target);
                super::replace_checked(
                    state,
                    || self.validate(state),
                    || data_path::replace_data_directory(source, &self.active),
                )
            }
        }
    }
}

fn absolute(path: &Path) -> Result<PathBuf, AppError> {
    if !path.is_absolute() {
        return Err(AppError::validation("Expected an absolute directory"));
    }
    data_path::canonical_target(path)
}

fn empty(target: &Path) -> Result<bool, AppError> {
    match target.read_dir() {
        Ok(mut entries) => Ok(entries.next().is_none()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(AppError::io(format!("Cannot inspect destination: {e}"))),
    }
}
