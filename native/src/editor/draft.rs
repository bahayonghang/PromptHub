use std::collections::HashSet;

use nsh_core::prelude::*;
use prompthub_core::{
    models::{Prompt, PromptMessage, PromptType, Variable},
    services::prompt::{EditorGuard, PromptCreate, PromptUpdate},
};

// One list for every durable field: compare without allocating on a keystroke,
// capture on submission, and merge the receipt only into untouched controls.
macro_rules! fields {
    ($($name:ident: $ty:ty),+ $(,)?) => {
        #[derive(Default)]
        pub(super) struct Snapshot { $(pub $name: $ty,)+ }

        #[derive(Clone, Copy)]
        pub struct Draft { $(pub $name: Signal<$ty>,)+ }

        impl Draft {
            pub(super) fn new() -> Self {
                Self { $($name: signal(<$ty>::default()),)+ }
            }

            pub(super) fn capture(self) -> Snapshot {
                Snapshot { $($name: self.$name.get_untracked(),)+ }
            }

            pub(super) fn changed(self, saved: &Snapshot) -> bool {
                $(self.$name.with(|live| *live != saved.$name))||+
            }

            pub(super) fn present(self, saved: &Snapshot, submitted: Option<&Snapshot>) {
                $(if submitted.is_none_or(|before| {
                    before.$name != saved.$name && self.$name.with_untracked(|live| *live == before.$name)
                }) {
                    self.$name.set(saved.$name.clone());
                })+
            }
        }
    };
}

fields! {
    private: bool, pinned: bool, favorite: bool,
    title: String, description: String, body: String, system: String,
    messages: Vec<PromptMessage>, variables: Vec<Variable>,
    kind: PromptType, custom: Option<String>, folder: Option<String>,
    tags: Vec<String>, agents: Vec<String>, models: Vec<String>,
    images: Vec<String>, videos: Vec<String>,
    notes: String, source: String,
}

impl From<Prompt> for Snapshot {
    fn from(p: Prompt) -> Self {
        Self {
            private: p.is_private,
            pinned: p.is_pinned,
            favorite: p.is_favorite,
            title: p.title,
            description: p.description.unwrap_or_default(),
            body: p.user_prompt,
            system: p.system_prompt.unwrap_or_default(),
            messages: p.messages,
            variables: p.variables,
            kind: p.prompt_type,
            custom: p.type_definition_id,
            folder: p.folder_id,
            tags: p.tags,
            agents: p.agents,
            models: p.models,
            images: p.images,
            videos: p.videos,
            notes: p.notes.unwrap_or_default(),
            source: p.source.unwrap_or_default(),
        }
    }
}

pub fn kind_name(kind: PromptType) -> &'static str {
    match kind {
        PromptType::Text => "text",
        PromptType::Image => "image",
        PromptType::Video => "video",
    }
}

fn changed<T: PartialEq + Clone>(value: &T, before: &T) -> Option<T> {
    (value != before).then(|| value.clone())
}

fn optional(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_owned())
}

impl Snapshot {
    // Legacy clients read the first system / last user projection. Only
    // maintain a linked slot: an imported chat may carry independent text.
    fn projected(&self) -> (&str, &str) {
        let first_system = self.messages.iter().find(|m| m.role == "system");
        let last_user = self.messages.iter().rfind(|m| m.role == "user");
        (
            first_system.map_or("", |m| m.content.as_str()),
            last_user.map_or("", |m| m.content.as_str()),
        )
    }

    fn linked_slots(&self) -> (bool, bool) {
        if self.messages.is_empty() {
            return (true, true);
        }
        let (system, user) = self.projected();
        (self.system == system, self.body == user)
    }

    fn legacy_slots(&self, old: Option<&Self>) -> (&str, &str) {
        if self.messages.is_empty() || old.is_some_and(|before| self.messages == before.messages) {
            return (&self.system, &self.body);
        }
        let (system, user) = self.projected();
        let (link_system, link_user) = old.map_or((true, true), Self::linked_slots);
        (
            if link_system { system } else { &self.system },
            if link_user { user } else { &self.body },
        )
    }

    pub(super) fn create(&self) -> PromptCreate {
        let (system, user) = self.legacy_slots(None);
        PromptCreate {
            title: self.title.clone(),
            description: optional(&self.description),
            is_private: Some(self.private),
            is_favorite: Some(self.favorite),
            is_pinned: Some(self.pinned),
            user_prompt: user.to_owned(),
            system_prompt: optional(system),
            messages: Some(self.messages.clone()),
            variables: Some(self.variables.clone()),
            prompt_type: Some(kind_name(self.kind).into()),
            type_definition_id: self.custom.clone(),
            folder_id: self.folder.clone(),
            tags: Some(self.tags.clone()),
            agents: Some(self.agents.clone()),
            models: Some(self.models.clone()),
            images: Some(self.images.clone()),
            videos: Some(self.videos.clone()),
            notes: optional(&self.notes),
            source: optional(&self.source),
            ..Default::default()
        }
    }

    pub(super) fn patch(&self, old: &Self) -> (PromptUpdate, EditorGuard) {
        let type_changed = self.kind != old.kind || self.custom != old.custom;
        let (system, user) = self.legacy_slots(Some(old));
        let guard = EditorGuard {
            previous_tags: changed(&old.tags, &self.tags),
            previous_agents: changed(&old.agents, &self.agents),
            previous_models: changed(&old.models, &self.models),
            clear_folder: self.folder.is_none() && old.folder.is_some(),
        };
        let patch = PromptUpdate {
            title: changed(&self.title, &old.title),
            description: changed(&self.description, &old.description),
            is_private: changed(&self.private, &old.private),
            is_pinned: changed(&self.pinned, &old.pinned),
            is_favorite: changed(&self.favorite, &old.favorite),
            user_prompt: (user != old.body).then(|| user.to_owned()),
            system_prompt: (system != old.system).then(|| system.to_owned()),
            messages: changed(&self.messages, &old.messages),
            variables: changed(&self.variables, &old.variables),
            prompt_type: type_changed.then(|| kind_name(self.kind).into()),
            type_definition_id: type_changed.then(|| self.custom.clone()),
            folder_id: changed(&self.folder, &old.folder).flatten(),
            tags: changed(&self.tags, &old.tags),
            agents: changed(&self.agents, &old.agents),
            models: changed(&self.models, &old.models),
            images: changed(&self.images, &old.images),
            videos: changed(&self.videos, &old.videos),
            notes: changed(&self.notes, &old.notes),
            source: changed(&self.source, &old.source),
            ..Default::default()
        };
        (patch, guard)
    }
}

impl Draft {
    pub fn valid_body(self) -> bool {
        self.messages.with(|rows| {
            if rows.is_empty() {
                self.body.with(|body| !body.trim().is_empty())
            } else {
                rows.iter().all(|row| {
                    matches!(row.role.as_str(), "system" | "user" | "assistant")
                        && !row.content.trim().is_empty()
                })
            }
        })
    }

    pub fn valid_variables(self) -> bool {
        self.variables.with(|fields| {
            let mut names = HashSet::new();
            fields.iter().all(|v| {
                !v.name.is_empty()
                    && v.name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                    && names.insert(&v.name)
                    && match v.r#type.as_str() {
                        "text" | "textarea" | "number" => true,
                        "select" => v.options.as_ref().is_some_and(|items| {
                            !items.is_empty() && items.iter().all(|item| !item.trim().is_empty())
                        }),
                        _ => false,
                    }
            })
        })
    }

    pub fn add_reference(self, title: &str) {
        let append = |body: &mut String| {
            if !body.is_empty() && !body.ends_with('\n') {
                body.push('\n');
            }
            body.push_str("@@");
            body.push_str(title);
            body.push_str("@@");
        };
        if self.messages.with_untracked(Vec::is_empty) {
            self.body.update(append);
        } else {
            self.messages
                .update(|rows| append(&mut rows.last_mut().unwrap().content));
        }
    }
}

impl Snapshot {
    /// Text has exactly one user slot and an optional preceding system slot.
    /// A hybrid import can contain independent legacy fields. Do not overwrite
    /// either such field when converting the ordered definition to text.
    pub(super) fn text_slots(&self, draft: Draft) -> Option<(String, String)> {
        draft.messages.with_untracked(|rows| {
            let (system, user) = match rows.as_slice() {
                [user] if user.role == "user" => ("", user.content.as_str()),
                [system, user] if system.role == "system" && user.role == "user" => {
                    (system.content.as_str(), user.content.as_str())
                }
                _ => return None,
            };
            let (link_system, link_user) = self.linked_slots();
            let safe = |field: Signal<String>, value: &str| {
                field.with_untracked(|text| text.is_empty() || text == value)
            };
            ((link_system || safe(draft.system, system)) && (link_user || safe(draft.body, user)))
                .then(|| (system.to_owned(), user.to_owned()))
        })
    }
}
