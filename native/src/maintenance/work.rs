use std::{path::PathBuf, sync::Arc};

use prompthub_core::{
    commands::{
        data_path::{
            data_path_get_status,
            maintenance::{self, Action, Preview},
        },
        sync::{sync_backup_create, sync_backup_list},
    },
    error::AppError,
    services::{
        data_path::{DataPathStatus, RecoverySource},
        sync::BackupEntry,
    },
    state::AppState,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Backup,
    Path,
}

pub enum Job {
    Load,
    Create,
    Backup(String, Action),
    Inspect(PathBuf, bool),
    Scan,
    Recover(PathBuf),
    Confirm(Arc<Preview>),
}

pub enum Page {
    Waiting,
    Working,
    Review(Arc<Preview>),
    Failed(AppError),
    Ready {
        status: DataPathStatus,
        backups: Vec<BackupEntry>,
        sources: Option<Vec<RecoverySource>>,
        notice: Option<Notice>,
    },
}

#[derive(Clone, Copy)]
pub enum Notice {
    Created,
    Deleted,
}

impl Job {
    pub fn writes(&self) -> bool {
        matches!(self, Self::Create | Self::Confirm(_))
    }

    pub fn run(self, section: Section, state: &AppState, recovery: bool) -> Result<Page, AppError> {
        let mut notice = None;
        let mut sources = None;
        let review = |preview| Ok(Page::Review(Arc::new(preview)));
        match self {
            Self::Load => {}
            Self::Scan => sources = Some(maintenance::scan(state, recovery)?),
            Self::Create => {
                sync_backup_create(state)?;
                notice = Some(Notice::Created);
            }
            Self::Backup(id, action) => return review(Preview::backup(state, &id, action)?),
            Self::Inspect(path, overwrite) => {
                return review(Preview::path(state, &path, overwrite)?);
            }
            Self::Recover(path) => return review(Preview::recovery(state, &path, recovery)?),
            Self::Confirm(preview) => {
                preview.confirm(state, recovery)?;
                if preview.action() == Action::Delete {
                    notice = Some(Notice::Deleted);
                }
            }
        }
        let status = data_path_get_status(state)?;
        let backups = if section == Section::Backup {
            sync_backup_list(state)?
        } else {
            Vec::new()
        };
        Ok(Page::Ready {
            status,
            backups,
            sources,
            notice,
        })
    }
}
