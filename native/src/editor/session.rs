//! Editor transitions run on the UI thread. Only a Job crosses to the worker.
use nsh_core::prelude::*;
use prompthub_core::{
    commands::{
        prompt::{
            prompt_create_at, prompt_delete_at, prompt_duplicate_at, prompt_get, prompt_update_at,
        },
        security::security_lock,
    },
    error::AppError,
    models::{Prompt, PromptType},
    services::prompt::{PromptCreate, PromptUpdate},
    state::{AppState, AuthorizationSnapshot},
};
use prompthub_native::publication::{LibraryView, Read};

#[derive(Clone)]
pub enum Action {
    Go(Intent),
    TogglePrivate,
    Save,
    Escape,
    Discard,
    ConfirmDelete,
    Retry,
}

#[derive(Clone)]
pub enum Intent {
    New(Option<String>),
    Open(String),
    Close,
    Lock,
    Quit,
    Duplicate,
    Delete,
}

/// Only the active dialog owns bindings. Text insertion, selection, undo,
/// redo and IME commit are never editor commands.
pub fn shortcuts(composing: bool, layer: Layer) -> impl Iterator<Item = (&'static str, Action)> {
    [
        (!composing).then_some(("escape", Action::Escape)),
        (!composing && layer == Layer::None).then_some(("mod+n", Action::Go(Intent::New(None)))),
        (!composing && layer != Layer::Delete).then_some(("mod+s", Action::Save)),
    ]
    .into_iter()
    .flatten()
}

pub enum Effect {
    None,
    Run(Job),
    Finish(bool),
    Quit,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Screen {
    Closed,
    Loading,
    Failed,
    Unsupported,
    Revoked,
    Form(u64),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Layer {
    None,
    Changes,
    Delete,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Status {
    Idle,
    RequiredTitle,
    RequiredBody,
    Saving,
    Saved,
    SaveFailed,
    LockFailed,
    Duplicating,
    DuplicateFailed,
    Deleting,
    DeleteFailed,
}

impl Status {
    pub fn writing(self) -> bool {
        matches!(self, Self::Saving | Self::Duplicating | Self::Deleting)
    }
}

pub struct Job {
    pub ticket: u64,
    operation: Operation,
}

enum Operation {
    Load(String),
    Create(Box<PromptCreate>, AuthorizationSnapshot),
    Update(String, Box<PromptUpdate>, AuthorizationSnapshot),
    Duplicate(String, AuthorizationSnapshot),
    Delete(String, AuthorizationSnapshot),
}

impl Job {
    pub fn run(self, state: &AppState) -> Result<Option<Prompt>, AppError> {
        let result = match self.operation {
            Operation::Load(id) => prompt_get(id, state),
            Operation::Create(input, access) => prompt_create_at(*input, access, state),
            Operation::Update(id, patch, access) => prompt_update_at(id, *patch, access, state),
            Operation::Duplicate(id, access) => prompt_duplicate_at(id, access, state),
            Operation::Delete(id, access) => {
                return prompt_delete_at(id, access, state).map(|()| None);
            }
        };
        result.map(Some)
    }
}

#[derive(Default)]
struct Text {
    private: bool,
    title: String,
    body: String,
    system: String,
    description: String,
}

impl From<Prompt> for Text {
    fn from(prompt: Prompt) -> Self {
        Self {
            private: prompt.is_private,
            title: prompt.title,
            body: prompt.user_prompt,
            system: prompt.system_prompt.unwrap_or_default(),
            description: prompt.description.unwrap_or_default(),
        }
    }
}

pub struct Session {
    pub screen: Signal<Screen>,
    pub status: Signal<Status>,
    pub layer: Signal<Layer>,
    pub existing: Signal<bool>,
    pub private: Signal<bool>,
    pub chat: Signal<bool>,
    pub title: Signal<String>,
    pub body: Signal<String>,
    pub system: Signal<String>,
    pub description: Signal<String>,
    id: Option<String>,
    folder: Option<String>,
    saved: Text,
    sequence: u64,
    reads: LibraryView,
    pending: Option<Read>,
    submitted: Option<Text>,
    access: Option<AuthorizationSnapshot>,
    next: Option<Intent>,
    changed: bool,
}

impl Session {
    pub(crate) fn new() -> Self {
        Self {
            screen: signal(Screen::Closed),
            status: signal(Status::Idle),
            layer: signal(Layer::None),
            existing: signal(false),
            private: signal(false),
            chat: signal(false),
            title: signal(String::new()),
            body: signal(String::new()),
            system: signal(String::new()),
            description: signal(String::new()),
            id: None,
            folder: None,
            saved: Text::default(),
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

    pub fn dirty(&self) -> bool {
        self.private.get() != self.saved.private
            || self.title.with(|s| *s != self.saved.title)
            || self.body.with(|s| *s != self.saved.body)
            || self.system.with(|s| *s != self.saved.system)
            || self.description.with(|s| *s != self.saved.description)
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
        self.status.set(Status::Idle);
        self.screen.set(screen);
        self.id = None;
        self.folder = None;
        self.existing.set(false);
        self.private.set(false);
        self.chat.set(false);
        self.saved = Text::default();
        self.title.set(String::new());
        self.system.set(String::new());
        self.description.set(String::new());
        self.body.set(String::new());
    }

    pub fn revoke(&mut self, state: &AppState) {
        if let Some(access) = self.access
            && state.authorization_snapshot().ok() != Some(access)
        {
            // The worker owns its lease even if we drop the publication permit.
            self.changed |= self.status.get_untracked().writing();
            self.clear(Screen::Revoked);
        }
    }

    pub fn act(&mut self, action: Action, state: &AppState) -> Effect {
        self.revoke(state);
        if self.status.get_untracked().writing() {
            if self.next.is_none() {
                let saving = self.status.get_untracked() == Status::Saving;
                self.next = match action {
                    Action::Go(Intent::Quit) => Some(Intent::Quit),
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
                self.proceed(intent, state)
            }
            (Layer::Delete, Action::ConfirmDelete) => {
                self.layer.set(Layer::None);
                self.mutate(Status::Deleting, state)
            }
            (_, Action::Escape) => {
                self.layer.set(Layer::None);
                self.next = None;
                Effect::None
            }
            _ => Effect::None,
        }
    }

    fn navigate(&mut self, intent: Intent, state: &AppState) -> Effect {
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
                self.folder = folder;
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
                return Effect::Finish(std::mem::take(&mut self.changed));
            }
            Intent::Quit => {
                self.clear(Screen::Closed);
                return Effect::Quit;
            }
            Intent::Delete if self.existing.get_untracked() => self.layer.set(Layer::Delete),
            Intent::Duplicate if self.existing.get_untracked() => {
                return self.mutate(Status::Duplicating, state);
            }
            Intent::Duplicate | Intent::Delete => {}
        }
        Effect::None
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
        let id = self.id().unwrap().to_owned();
        self.status.set(status);
        let operation = if status == Status::Deleting {
            Operation::Delete(id, access)
        } else {
            Operation::Duplicate(id, access)
        };
        self.start(permit, operation)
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
        if !self.chat.get_untracked() && self.body.with_untracked(|s| s.trim().is_empty()) {
            self.status.set(Status::RequiredBody);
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
        let submitted = Text {
            private: self.private.get_untracked(),
            title: self.title.get_untracked(),
            body: self.body.get_untracked(),
            system: self.system.get_untracked(),
            description: self.description.get_untracked(),
        };
        let operation = if let Some(id) = &self.id {
            let patch = PromptUpdate {
                is_private: (submitted.private != self.saved.private).then_some(submitted.private),
                title: changed(&submitted.title, &self.saved.title),
                user_prompt: changed(&submitted.body, &self.saved.body),
                system_prompt: changed(&submitted.system, &self.saved.system),
                description: changed(&submitted.description, &self.saved.description),
                ..Default::default()
            };
            Operation::Update(id.clone(), Box::new(patch), access)
        } else {
            let input = PromptCreate {
                is_private: Some(submitted.private),
                title: submitted.title.clone(),
                user_prompt: submitted.body.clone(),
                system_prompt: changed(&submitted.system, ""),
                description: changed(&submitted.description, ""),
                folder_id: self.folder.clone(),
                ..Default::default()
            };
            Operation::Create(Box::new(input), access)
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
        result: Result<Option<Prompt>, AppError>,
        state: &AppState,
    ) -> Effect {
        if self.sequence != ticket {
            return Effect::None;
        }
        self.revoke(state);
        let Some(permit) = self.pending.take() else {
            return Effect::None;
        };
        let status = self.status.get_untracked();
        let prompt = match result {
            Err(_) => {
                self.failure(status);
                return Effect::None;
            }
            Ok(None) => {
                self.changed = true;
                let next = self.next.take().unwrap_or(Intent::Close);
                return self.proceed(next, state);
            }
            Ok(Some(prompt)) => prompt,
        };
        self.changed |= status.writing();
        let access = permit.authorization();
        let private = prompt.is_private;
        let receipt = prompt.id.clone();
        let published = permit.publish(state, || {
            if prompt.is_locked {
                self.clear(Screen::Revoked);
                return;
            }
            if prompt.prompt_type != PromptType::Text {
                self.clear(Screen::Unsupported);
                return;
            }
            self.access = private.then_some(access);
            self.private.set(private);
            self.chat.set(!prompt.messages.is_empty());
            self.folder = prompt.folder_id.clone();
            self.id = Some(prompt.id.clone());
            self.existing.set(true);
            let saved = Text::from(prompt);
            if let Some(submitted) = self.submitted.take() {
                merge(self.title, &submitted.title, &saved.title);
                merge(self.body, &submitted.body, &saved.body);
                merge(self.system, &submitted.system, &saved.system);
                merge(self.description, &submitted.description, &saved.description);
            } else {
                self.title.set(saved.title.clone());
                self.body.set(saved.body.clone());
                self.system.set(saved.system.clone());
                self.description.set(saved.description.clone());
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
        self.status.set(if status == Status::Saving && clean {
            Status::Saved
        } else {
            Status::Idle
        });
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

fn changed(value: &str, before: &str) -> Option<String> {
    (value != before).then(|| value.to_owned())
}

fn merge(field: Signal<String>, submitted: &str, saved: &str) {
    if submitted != saved && field.with_untracked(|live| live == submitted) {
        field.set(saved.to_owned());
    }
}
