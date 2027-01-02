//! Editor transitions run on the UI thread. Only a Job crosses to the worker.
#[path = "draft.rs"]
mod draft;
use draft::Snapshot;
pub use draft::{Draft, kind_name};
use nsh_core::prelude::*;
use prompthub_core::{
    commands::{
        prompt::{
            prompt_create_at, prompt_duplicate_at, prompt_get, prompt_trash_at,
            prompt_update_fields_at,
        },
        prompt_copy::Source,
        security::security_lock,
        version::{prompt_version_create_at, prompt_version_rollback_at},
    },
    error::AppError,
    models::{Prompt, PromptListItem, PromptMessage},
    services::prompt::{EditorGuard, PromptCreate, PromptUpdate},
    state::{AppState, AuthorizationSnapshot},
};
use prompthub_native::publication::{LibraryView, Read};
use std::collections::HashMap;

#[derive(Clone)]
pub enum Action {
    Go(Intent),
    TogglePrivate,
    Copy,
    Save,
    Escape,
    Discard,
    ConfirmDuplicate(String),
    ConfirmDelete,
    Snapshot(String, AuthorizationSnapshot),
    Restore(i64, bool, AuthorizationSnapshot),
    ConfirmRestore,
    Retry,
}

#[derive(Clone)]
pub enum Intent {
    New(Option<String>),
    Open(String),
    Close,
    Lock,
    Quit,
    Restart(AuthorizationSnapshot, u64),
    Duplicate,
    Delete,
}

/// Only the active dialog owns bindings. Text insertion, selection, undo,
/// redo and IME commit are never editor commands.
pub fn shortcuts(composing: bool, layer: Layer) -> impl Iterator<Item = (&'static str, Action)> {
    [
        (!composing).then_some(("escape", Action::Escape)),
        (!composing && layer == Layer::None).then_some(("mod+n", Action::Go(Intent::New(None)))),
        (!composing && matches!(layer, Layer::None | Layer::Changes))
            .then_some(("mod+s", Action::Save)),
        (!composing && layer == Layer::None).then_some(("mod+enter", Action::Copy)),
    ]
    .into_iter()
    .flatten()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashReceipt {
    pub id: String,
    pub title: String,
    pub authorization: AuthorizationSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finish {
    pub changed: bool,
    pub trashed: Option<TrashReceipt>,
}

pub enum Outcome {
    Prompt(Box<Prompt>),
    Trashed(TrashReceipt),
}

pub enum Effect {
    None,
    Run(Job),
    Copy(Source, AuthorizationSnapshot),
    Finish(Finish),
    Quit,
    Restart(u64),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Screen {
    Closed,
    Loading,
    Failed,
    Revoked,
    Locked,
    Form(u64),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Layer {
    None,
    Changes,
    Duplicate,
    Delete,
    Restore(i64, bool, AuthorizationSnapshot),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Status {
    Idle,
    RequiredTitle,
    RequiredBody,
    RequiredVariable,
    ModeConflict,
    TagConflict,
    ClassificationConflict,
    Saving,
    Saved,
    SaveFailed,
    LockFailed,
    Duplicating,
    Duplicated,
    DuplicateFailed,
    Deleting,
    DeleteFailed,
    Snapshotting,
    Restoring,
    HistoryFailed,
    HistoryConflict,
}

impl Status {
    pub fn writing(self) -> bool {
        self == Self::Saving || self.frozen()
    }

    pub fn frozen(self) -> bool {
        matches!(
            self,
            Self::Duplicating | Self::Deleting | Self::Snapshotting | Self::Restoring
        )
    }
}

pub struct Job {
    pub ticket: u64,
    operation: Operation,
}

enum Operation {
    Load(String),
    Create(Box<PromptCreate>, AuthorizationSnapshot),
    Update(
        String,
        Box<PromptUpdate>,
        EditorGuard,
        AuthorizationSnapshot,
    ),
    Duplicate(String, Option<String>, AuthorizationSnapshot),
    Delete(TrashReceipt),
    Snapshot(String, String, i64, AuthorizationSnapshot),
    Restore(String, i64, i64, AuthorizationSnapshot),
}

impl Job {
    pub fn run(self, state: &AppState) -> Result<Outcome, AppError> {
        let result = match self.operation {
            Operation::Load(id) => prompt_get(id, state),
            Operation::Create(input, access) => prompt_create_at(*input, access, state),
            Operation::Update(id, patch, guard, access) => {
                prompt_update_fields_at(&id, *patch, guard, access, state)
            }
            Operation::Duplicate(id, title, access) => {
                prompt_duplicate_at(id, title, access, state)
            }
            Operation::Snapshot(id, name, expected, access) => {
                prompt_version_create_at(&id, name, expected, access, state)
            }
            Operation::Restore(id, version, expected, access) => {
                prompt_version_rollback_at(&id, version, expected, access, state)
            }
            Operation::Delete(receipt) => {
                return prompt_trash_at(receipt.id.clone(), receipt.authorization, state)
                    .map(|()| Outcome::Trashed(receipt));
            }
        };
        result.map(|prompt| Outcome::Prompt(Box::new(prompt)))
    }
}

#[derive(Clone, PartialEq)]
pub struct Record {
    pub id: String,
    pub updated: String,
    pub usage: i64,
}

pub struct Session {
    pub screen: Signal<Screen>,
    pub status: Signal<Status>,
    pub layer: Signal<Layer>,
    pub existing: Signal<bool>,
    pub version: Signal<i64>,
    pub record: Signal<Option<Record>>,
    pub duplicate_error: Signal<bool>,
    pub locked: Option<Box<PromptListItem>>,
    pub draft: Draft,
    pub chat: Signal<bool>,
    pub values: Signal<HashMap<String, String>>,
    pub preferred_chat: bool,
    id: Option<String>,
    saved: Snapshot,
    sequence: u64,
    reads: LibraryView,
    pending: Option<Read>,
    submitted: Option<Snapshot>,
    access: Option<AuthorizationSnapshot>,
    next: Option<Intent>,
    changed: bool,
}

impl std::ops::Deref for Session {
    type Target = Draft;

    fn deref(&self) -> &Draft {
        &self.draft
    }
}

impl Session {
    pub(crate) fn new() -> Self {
        Self {
            screen: signal(Screen::Closed),
            status: signal(Status::Idle),
            layer: signal(Layer::None),
            existing: signal(false),
            version: signal(0),
            record: signal(None),
            duplicate_error: signal(false),
            locked: None,
            draft: Draft::new(),
            chat: signal(false),
            preferred_chat: false,
            values: signal(HashMap::new()),
            id: None,
            saved: Snapshot::default(),
            sequence: 0,
            reads: LibraryView::default(),
            pending: None,
            submitted: None,
            access: None,
            next: None,
            changed: false,
        }
    }

    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    pub fn saved_title(&self) -> &str {
        &self.saved.title
    }

    pub fn dirty(&self) -> bool {
        self.draft.changed(&self.saved)
    }

    fn revert_draft(&mut self) {
        self.draft.present(&self.saved, None);
        self.chat.set(!self.messages.with_untracked(Vec::is_empty));
        self.status.set(Status::Idle);
    }

    pub fn initial_mode(&mut self, chat: bool) {
        self.preferred_chat = chat;
        if matches!(self.screen.get_untracked(), Screen::Form(_))
            && self.id.is_none()
            && !self.dirty()
        {
            self.switch_mode(chat);
        }
    }

    pub fn switch_mode(&mut self, chat: bool) -> bool {
        if chat != self.chat.get_untracked() {
            if chat {
                let mut rows = Vec::with_capacity(2);
                let system = self.system.get_untracked();
                if !system.is_empty() {
                    rows.push(PromptMessage {
                        role: "system".into(),
                        content: system,
                    });
                }
                rows.push(PromptMessage {
                    role: "user".into(),
                    content: self.body.get_untracked(),
                });
                self.messages.set(rows);
            } else {
                let Some((system, user)) = self.saved.text_slots(self.draft) else {
                    self.status.set(Status::ModeConflict);
                    return false;
                };
                self.system.set(system);
                self.body.set(user);
                self.messages.set(Vec::new());
            }
            self.chat.set(chat);
            // The default empty user row is a presentation choice, not a
            // reason to interrupt closing an otherwise untouched new draft.
            if self.id.is_none() {
                self.saved.messages = if chat {
                    vec![PromptMessage {
                        role: "user".into(),
                        content: String::new(),
                    }]
                } else {
                    Vec::new()
                };
            }
        }
        self.preferred_chat = chat;
        self.status.set(Status::Idle);
        true
    }

    pub fn source(&self, preview: bool) -> Source {
        if let Some(id) = &self.id
            && (!preview || !self.dirty())
        {
            return Source::Saved(id.clone());
        }
        Source::Draft(Box::new(PromptCreate {
            is_private: Some(self.private.get_untracked()),
            user_prompt: self.body.get_untracked(),
            system_prompt: Some(self.system.get_untracked()),
            messages: Some(self.messages.get_untracked()),
            variables: Some(self.variables.get_untracked()),
            ..Default::default()
        }))
    }

    pub fn catalog_changed(&mut self) {
        self.changed = true;
    }

    pub fn locking(&self) -> bool {
        matches!(self.next, Some(Intent::Lock))
    }

    pub fn publishing(&self) -> bool {
        !self.private.get() && self.saved.private
    }

    fn clear(&mut self, screen: Screen) {
        self.reads.invalidate();
        self.pending = None;
        self.submitted = None;
        self.access = None;
        self.next = None;
        self.layer.set(Layer::None);
        self.duplicate_error.set(false);
        self.status.set(Status::Idle);
        self.screen.set(screen);
        self.id = None;
        self.existing.set(false);
        self.version.set(0);
        self.record.set(None);
        self.locked = None;
        self.chat.set(false);
        self.values.set(HashMap::new());
        self.saved = Snapshot::default();
        self.draft.present(&self.saved, None);
    }

    pub fn revoke(&mut self, state: &AppState) {
        self.values.set(HashMap::new());
        self.check_access(state);
    }

    fn check_access(&mut self, state: &AppState) {
        // A public head can still have an unlocked private ancestor.
        if let Layer::Restore(_, _, access) = self.layer.get_untracked()
            && state.authorization_snapshot().ok() != Some(access)
        {
            self.layer.set(Layer::None);
        }
        if let Some(access) = self.access
            && state.authorization_snapshot().ok() != Some(access)
        {
            // The worker owns its lease even if we drop the publication permit.
            self.changed |= self.status.get_untracked().writing();
            self.clear(Screen::Revoked);
        }
    }

    pub fn act(&mut self, action: Action, state: &AppState) -> Effect {
        self.check_access(state);
        // Explicit Quit invalidates the install epoch, even while the user is
        // deciding what to save. It must still honor that decision and its result.
        if matches!(action, Action::Go(Intent::Quit))
            && matches!(self.next, Some(Intent::Restart(..)))
        {
            self.next = Some(Intent::Quit);
            return Effect::None;
        }
        if self.status.get_untracked().writing() {
            if self.next.is_none() {
                let saving = self.status.get_untracked() == Status::Saving;
                self.next = match action {
                    Action::Go(intent @ (Intent::Quit | Intent::Restart(..))) => Some(intent),
                    Action::Escape if saving => Some(Intent::Close),
                    Action::Go(intent) if saving => Some(intent),
                    _ => None,
                };
            }
            return Effect::None;
        }
        match (self.layer.get_untracked(), action) {
            (Layer::None, Action::TogglePrivate)
                if matches!(self.screen.get_untracked(), Screen::Form(_)) =>
            {
                if let Ok(access) = state.authorization_snapshot()
                    && access.is_unlocked()
                    && self.access.is_none_or(|old| old == access)
                {
                    // Once the draft has held protected text, even a pending
                    // change to public must be revoked with this generation.
                    self.access = Some(access);
                    self.private.set(!self.private.get_untracked());
                }
                Effect::None
            }
            (Layer::None, Action::Copy)
                if matches!(self.screen.get_untracked(), Screen::Form(_)) =>
            {
                if self.id.is_none() && !self.valid_body() {
                    self.status.set(Status::RequiredBody);
                    return Effect::None;
                }
                let Ok(access) = state.authorization_snapshot() else {
                    return Effect::None;
                };
                if self.access.is_some_and(|previous| previous != access) {
                    self.clear(Screen::Revoked);
                    return Effect::None;
                }
                Effect::Copy(self.source(false), access)
            }
            (Layer::None, Action::Go(intent)) => self.navigate(intent, state),
            (Layer::None, Action::Escape) => self.navigate(Intent::Close, state),
            (Layer::None, Action::Retry) if self.screen.get_untracked() == Screen::Failed => {
                let id = self.id.take().unwrap();
                self.proceed(Intent::Open(id), state)
            }
            (Layer::None | Layer::Changes, Action::Save) => {
                self.layer.set(Layer::None);
                let effect = self.save(state);
                if !matches!(effect, Effect::Run(_)) {
                    self.next = None;
                }
                effect
            }
            (Layer::Changes, Action::Discard) => {
                self.layer.set(Layer::None);
                let intent = self.next.take().unwrap();
                if matches!(intent, Intent::Duplicate) {
                    self.revert_draft();
                }
                self.proceed(intent, state)
            }
            (Layer::None, Action::Restore(version, private, access)) => {
                if self.existing.get_untracked()
                    && !self.dirty()
                    && state.authorization_snapshot().ok() == Some(access)
                    && (!private || access.is_unlocked())
                    && version < self.version.get_untracked()
                {
                    self.layer.set(Layer::Restore(version, private, access));
                }
                Effect::None
            }
            (Layer::Restore(version, _, access), Action::ConfirmRestore) => {
                self.layer.set(Layer::None);
                self.history_write(access, state, Status::Restoring, |id, expected| {
                    Operation::Restore(id, version, expected, access)
                })
            }
            (Layer::None, Action::Snapshot(name, access)) => {
                self.history_write(access, state, Status::Snapshotting, |id, expected| {
                    Operation::Snapshot(id, name, expected, access)
                })
            }
            (Layer::Duplicate, Action::ConfirmDuplicate(raw)) => {
                let title = raw.trim();
                if title.is_empty() {
                    self.duplicate_error.set(true);
                    return Effect::None;
                }
                self.duplicate_error.set(false);
                self.start_duplicate(title.to_owned(), state)
            }
            (Layer::Delete, Action::ConfirmDelete) => {
                self.layer.set(Layer::None);
                self.revert_draft();
                self.mutate(Status::Deleting, state)
            }
            (_, Action::Escape) => {
                self.layer.set(Layer::None);
                self.duplicate_error.set(false);
                self.next = None;
                Effect::None
            }
            _ => Effect::None,
        }
    }

    fn navigate(&mut self, intent: Intent, state: &AppState) -> Effect {
        if matches!(intent, Intent::Delete) {
            return self.proceed(intent, state);
        }
        if self.dirty() && (!matches!(intent, Intent::Lock) || self.access.is_some()) {
            self.next = Some(intent);
            self.layer.set(Layer::Changes);
            return Effect::None;
        }
        self.proceed(intent, state)
    }

    fn proceed(&mut self, intent: Intent, state: &AppState) -> Effect {
        match intent {
            Intent::New(folder) => {
                self.sequence += 1;
                self.clear(Screen::Form(self.sequence));
                self.saved.folder = folder;
                self.folder.set(self.saved.folder.clone());
                if self.preferred_chat {
                    self.switch_mode(true);
                }
            }
            Intent::Open(id) => {
                self.clear(Screen::Loading);
                self.id = Some(id.clone());
                let Ok((permit, _)) = self.reads.request(state) else {
                    self.screen.set(Screen::Failed);
                    return Effect::None;
                };
                self.access = Some(permit.authorization());
                return self.start(permit, Operation::Load(id));
            }
            Intent::Lock => {
                // Lock is an in-memory core operation. Redact before returning
                // from this UI batch, without waiting for the watch callback.
                if security_lock(state).is_err() {
                    self.status.set(Status::LockFailed);
                } else {
                    self.revoke(state);
                }
            }
            Intent::Close => {
                self.clear(Screen::Closed);
                return Effect::Finish(Finish {
                    changed: std::mem::take(&mut self.changed),
                    trashed: None,
                });
            }
            Intent::Quit => {
                self.clear(Screen::Closed);
                return Effect::Quit;
            }
            Intent::Restart(access, exit_epoch) => {
                // A decision may outlive the update worker's publication permit.
                return match state.publish_if_current(access, || self.clear(Screen::Closed)) {
                    Ok(true) => Effect::Restart(exit_epoch),
                    _ => Effect::None,
                };
            }
            Intent::Delete if self.existing.get_untracked() => {
                if self.dirty() {
                    self.layer.set(Layer::Delete);
                } else {
                    return self.mutate(Status::Deleting, state);
                }
            }
            Intent::Duplicate if self.existing.get_untracked() => {
                self.check_access(state);
                if self.existing.get_untracked() {
                    self.duplicate_error.set(false);
                    self.layer.set(Layer::Duplicate);
                }
            }
            Intent::Duplicate | Intent::Delete => {}
        }
        Effect::None
    }

    fn history_write(
        &mut self,
        access: AuthorizationSnapshot,
        state: &AppState,
        status: Status,
        operation: impl FnOnce(String, i64) -> Operation,
    ) -> Effect {
        if !self.existing.get_untracked() || self.dirty() {
            return Effect::None;
        }
        let Ok((permit, _)) = self.reads.request(state) else {
            self.failure(status);
            return Effect::None;
        };
        if permit.authorization() != access || self.access.is_some_and(|old| old != access) {
            self.failure(status);
            return Effect::None;
        }
        let operation = operation(self.id().unwrap().to_owned(), self.version.get_untracked());
        self.status.set(status);
        self.start(permit, operation)
    }

    fn start_duplicate(&mut self, title: String, state: &AppState) -> Effect {
        let Ok((permit, _)) = self.reads.request(state) else {
            self.layer.set(Layer::None);
            self.failure(Status::Duplicating);
            return Effect::None;
        };
        let access = permit.authorization();
        if self.access.is_some_and(|old| old != access) {
            self.clear(Screen::Revoked);
            return Effect::None;
        }
        self.layer.set(Layer::None);
        let id = self.id().unwrap().to_owned();
        self.status.set(Status::Duplicating);
        self.start(permit, Operation::Duplicate(id, Some(title), access))
    }

    fn mutate(&mut self, status: Status, state: &AppState) -> Effect {
        let Ok((permit, _)) = self.reads.request(state) else {
            self.failure(status);
            return Effect::None;
        };
        let access = permit.authorization();
        if self.access.is_some_and(|old| old != access) {
            self.clear(Screen::Revoked);
            return Effect::None;
        }
        let receipt = TrashReceipt {
            id: self.id().unwrap().to_owned(),
            title: self.saved.title.clone(),
            authorization: access,
        };
        self.status.set(status);
        self.start(permit, Operation::Delete(receipt))
    }

    fn start(&mut self, permit: Read, operation: Operation) -> Effect {
        self.sequence += 1;
        self.pending = Some(permit);
        Effect::Run(Job {
            ticket: self.sequence,
            operation,
        })
    }

    fn save(&mut self, state: &AppState) -> Effect {
        if !matches!(self.screen.get_untracked(), Screen::Form(_)) {
            return Effect::None;
        }
        if self.title.with_untracked(|s| s.trim().is_empty()) {
            self.status.set(Status::RequiredTitle);
            return Effect::None;
        }
        if !self.draft.valid_body() {
            self.status.set(Status::RequiredBody);
            return Effect::None;
        }
        if self
            .variables
            .with_untracked(|fields| *fields != self.saved.variables)
            && !self.draft.valid_variables()
        {
            self.status.set(Status::RequiredVariable);
            return Effect::None;
        }
        if !self.dirty() {
            self.status.set(Status::Saved);
            return Effect::None;
        }
        let Ok((permit, _)) = self.reads.request(state) else {
            self.status.set(Status::SaveFailed);
            return Effect::None;
        };
        let access = permit.authorization();
        if self.access.is_some_and(|old| old != access) {
            self.clear(Screen::Revoked);
            return Effect::None;
        }
        let submitted = self.draft.capture();
        let operation = if let Some(id) = &self.id {
            let (patch, guard) = submitted.patch(&self.saved);
            Operation::Update(id.clone(), Box::new(patch), guard, access)
        } else {
            Operation::Create(Box::new(submitted.create()), access)
        };
        self.status.set(Status::Saving);
        self.submitted = Some(submitted);
        self.start(permit, operation)
    }

    fn failure(&mut self, status: Status) {
        self.submitted = None;
        self.next = None;
        self.status.set(match status {
            Status::Saving => Status::SaveFailed,
            Status::Deleting => Status::DeleteFailed,
            Status::Duplicating => Status::DuplicateFailed,
            Status::Snapshotting | Status::Restoring => Status::HistoryFailed,
            _ => {
                self.access = None;
                self.screen.set(Screen::Failed);
                Status::Idle
            }
        });
    }

    pub fn complete(
        &mut self,
        ticket: u64,
        result: Result<Outcome, AppError>,
        state: &AppState,
    ) -> Effect {
        if self.sequence != ticket {
            return Effect::None;
        }
        self.check_access(state);
        let Some(permit) = self.pending.take() else {
            return Effect::None;
        };
        let status = self.status.get_untracked();
        let prompt = match result {
            Err(error) => {
                let conflict_field = (status == Status::Saving && error.code_str() == "CONFLICT")
                    .then(|| {
                        error
                            .details
                            .as_ref()
                            .and_then(|details| details.get("field"))
                            .and_then(|value| value.as_str())
                    })
                    .flatten();
                self.failure(status);
                if conflict_field == Some("tags") {
                    self.status.set(Status::TagConflict);
                } else if matches!(conflict_field, Some("agents" | "models")) {
                    self.status.set(Status::ClassificationConflict);
                } else if matches!(status, Status::Restoring | Status::Snapshotting)
                    && matches!(error.code_str(), "CONFLICT" | "NOT_FOUND")
                {
                    self.status.set(Status::HistoryConflict);
                }
                return Effect::None;
            }
            Ok(Outcome::Trashed(receipt)) => {
                self.changed = true;
                let mut delivered = None;
                let published = permit.publish(state, || {
                    delivered = Some(receipt);
                });
                if !matches!(published, Ok(true)) {
                    self.clear(Screen::Revoked);
                    return Effect::None;
                }
                let next = self.next.take().unwrap_or(Intent::Close);
                if matches!(next, Intent::Close) {
                    self.clear(Screen::Closed);
                    return Effect::Finish(Finish {
                        changed: std::mem::take(&mut self.changed),
                        trashed: delivered,
                    });
                }
                return self.proceed(next, state);
            }
            Ok(Outcome::Prompt(prompt)) => *prompt,
        };
        self.changed |= status.writing();
        let access = permit.authorization();
        let private = prompt.is_private;
        let receipt = prompt.id.clone();
        let published = permit.publish(state, || {
            if prompt.is_locked {
                // A public search title authorizes neither a draft nor a body.
                // Keep only the same metadata exposed by the locked Library row.
                self.clear(Screen::Locked);
                self.access = Some(access);
                self.locked = Some(Box::new(PromptListItem {
                    id: prompt.id,
                    title: prompt.title,
                    description: None,
                    prompt_type: prompt.prompt_type,
                    type_definition_id: prompt.type_definition_id,
                    tags: prompt.tags,
                    agents: prompt.agents,
                    models: prompt.models,
                    folder_id: prompt.folder_id,
                    is_favorite: prompt.is_favorite,
                    is_pinned: prompt.is_pinned,
                    is_private: prompt.is_private,
                    is_locked: true,
                    current_version: prompt.current_version,
                    usage_count: prompt.usage_count,
                    created_at: prompt.created_at,
                    updated_at: prompt.updated_at,
                    deleted_at: None,
                }));
                return;
            }
            self.access = private.then_some(access);
            self.version.set(prompt.current_version);
            self.record.set(Some(Record {
                id: prompt.id.clone(),
                updated: prompt.updated_at.clone(),
                usage: prompt.usage_count,
            }));
            if status == Status::Snapshotting {
                // Only the version pointer changed. Keep the history pane,
                // editor controls and preview overrides mounted.
                return;
            }
            self.id = Some(prompt.id.clone());
            self.existing.set(true);
            let saved = Snapshot::from(prompt);
            let submitted = self.submitted.take();
            self.draft.present(&saved, submitted.as_ref());
            self.chat.set(!self.messages.with_untracked(Vec::is_empty));
            if submitted.is_none() {
                self.values.set(HashMap::new());
                self.screen.set(Screen::Form(ticket));
            }
            self.saved = saved;
        });
        if !matches!(published, Ok(true)) {
            // A public create is not repeatable. Keep only its receipt and our
            // own snapshot. Do not publish the stale response's fields.
            if !private
                && self.access.is_none()
                && let Some(submitted) = self.submitted.take()
            {
                self.saved = submitted;
                self.existing.set(true);
                self.id = Some(receipt);
            } else {
                self.clear(Screen::Revoked);
                return Effect::None;
            }
        }
        if !matches!(self.screen.get_untracked(), Screen::Form(_)) {
            return Effect::None;
        }
        let clean = !self.dirty();
        self.status.set(
            if matches!(
                status,
                Status::Saving | Status::Restoring | Status::Snapshotting
            ) && clean
            {
                Status::Saved
            } else if status == Status::Duplicating && clean {
                Status::Duplicated
            } else {
                Status::Idle
            },
        );
        if let Some(intent) = self.next.take() {
            if clean {
                return self.proceed(intent, state);
            }
            if matches!(intent, Intent::Lock) {
                return self.navigate(intent, state);
            }
        }
        Effect::None
    }
}
