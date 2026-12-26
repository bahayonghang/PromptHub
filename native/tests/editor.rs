#[path = "../src/editor/session.rs"]
pub mod session;

use nsh_core::{
    element::{Runtime, create_root},
    keymap::{KeyBinding, Keymap, Keystroke},
    text_edit::{Composition, Model},
};
use prompthub_core::{
    commands::{
        folder::folder_create,
        prompt::{prompt_create, prompt_get, prompt_update},
        prompt_type::prompt_type_create,
        security::{security_lock, security_set_master_password, security_unlock},
        version::prompt_version_list,
    },
    models::{PromptMessage, Variable},
    services::{
        folder::CreateFolderInput,
        prompt::{PromptCreate, PromptUpdate},
        prompt_type::PromptTypeCreate,
    },
    state::AppState,
};
use session::{Action, Effect, Intent, Layer, Screen, Session, Status};

fn fixture(check: impl FnOnce(&mut Session, &AppState)) {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let runtime = Runtime::default();
    let _entered = runtime.enter();
    let (owner, mut editor) = create_root(Session::new);
    check(&mut editor, &state);
    owner.dispose();
}

fn perform(editor: &mut Session, state: &AppState, action: Action) -> Effect {
    let Effect::Run(job) = editor.act(action, state) else {
        panic!("expected database work");
    };
    let ticket = job.ticket;
    editor.complete(ticket, job.run(state), state)
}

#[test]
fn a_slow_first_save_keeps_later_typing_on_the_same_prompt() {
    fixture(|editor, state| {
        editor.act(Action::Go(Intent::New(None)), state);
        editor.title.set("Draft".into());
        editor.body.set("First version".into());
        let Effect::Run(job) = editor.act(Action::Save, state) else {
            panic!("creation did not start");
        };
        let ticket = job.ticket;
        editor.body.set("変更\n第二稿".into());
        assert!(matches!(editor.act(Action::Save, state), Effect::None));
        editor.complete(ticket, job.run(state), state);
        let id = editor.id().unwrap().to_owned();
        assert_eq!(
            prompt_get(id.clone(), state).unwrap().user_prompt,
            "First version"
        );
        assert_eq!(editor.body.get(), "変更\n第二稿");
        assert!(editor.dirty());
        perform(editor, state, Action::Save);
        assert_eq!(
            prompt_get(id.clone(), state).unwrap().user_prompt,
            "変更\n第二稿"
        );
        assert!(!editor.dirty());
        assert!(matches!(editor.act(Action::Save, state), Effect::None));
        assert_eq!(prompt_version_list(id, state).unwrap().len(), 2);
    });
}

fn create(state: &AppState, title: &str, private: bool) -> String {
    prompt_create(
        PromptCreate {
            title: title.into(),
            user_prompt: "交付報告\n".repeat(8192),
            system_prompt: Some("Check context".into()),
            notes: Some("Do not replace".into()),
            is_private: Some(private),
            ..Default::default()
        },
        state,
    )
    .unwrap()
    .id
}

#[test]
fn late_reads_cannot_overwrite_the_new_selection_or_restore_a_closed_draft() {
    fixture(|editor, state| {
        let first = create(state, "First", false);
        let second = create(state, "Second", false);
        let Effect::Run(job) = editor.act(Action::Go(Intent::Open(first)), state) else {
            panic!("first load did not start");
        };
        let ticket = job.ticket;
        let late = job.run(state);
        perform(editor, state, Action::Go(Intent::Open(second.clone())));
        editor.title.set("Editing second".into());
        editor.complete(ticket, late, state);
        assert_eq!(editor.id(), Some(second.as_str()));
        assert_eq!(editor.title.get(), "Editing second");
        editor.act(Action::Go(Intent::Close), state);
        assert!(editor.layer.get() == Layer::Changes);
        editor.act(Action::Escape, state);
        assert!(editor.layer.get() == Layer::None);
        assert!(editor.dirty());
        editor.act(Action::Go(Intent::Open("missing".into())), state);
        perform(editor, state, Action::Discard);
        assert!(editor.screen.get() == Screen::Failed);
        let Effect::Run(job) = editor.act(Action::Retry, state) else {
            panic!("failed load cannot retry");
        };
        assert!(matches!(
            editor.act(Action::Escape, state),
            Effect::Finish(false)
        ));
        let ticket = job.ticket;
        editor.complete(ticket, job.run(state), state);
        assert!(editor.screen.get() == Screen::Closed);
    });
}

#[test]
fn saving_only_edited_fields_preserves_concurrent_changes_and_duplicate_history() {
    fixture(|editor, state| {
        let source = create(state, "Original", false);
        perform(editor, state, Action::Go(Intent::Open(source.clone())));
        prompt_update(
            source.clone(),
            PromptUpdate {
                title: Some("Renamed elsewhere".into()),
                tags: Some(vec!["保留".into()]),
                ..Default::default()
            },
            state,
        )
        .unwrap();
        editor.body.set("Shorter".into());
        editor.act(Action::Go(Intent::Duplicate), state);
        let Effect::Run(duplicate) = perform(editor, state, Action::Save) else {
            panic!("save did not continue duplication");
        };
        let ticket = duplicate.ticket;
        editor.complete(ticket, duplicate.run(state), state);
        let id = editor.id().unwrap().to_owned();
        assert_ne!(id, source);
        let copy = prompt_get(id.clone(), state).unwrap();
        assert_eq!(copy.user_prompt, "Shorter");
        assert_eq!(copy.system_prompt.as_deref(), Some("Check context"));
        assert_eq!(copy.notes.as_deref(), Some("Do not replace"));
        assert_eq!(copy.tags, ["保留"]);
        assert_eq!(copy.current_version, 1);
        assert_eq!(
            prompt_get(source.clone(), state).unwrap().title,
            "Renamed elsewhere"
        );
        assert_eq!(prompt_version_list(source.clone(), state).unwrap().len(), 3);
        editor.title.set("Uncommitted".into());
        editor.act(Action::Go(Intent::Delete), state);
        assert!(editor.layer.get() == Layer::Changes);
        editor.act(Action::Discard, state);
        assert!(editor.layer.get() == Layer::Delete);
        editor.act(Action::Escape, state);
        assert!(prompt_get(id.clone(), state).is_ok());
        editor.act(Action::Go(Intent::Delete), state);
        assert!(editor.layer.get() == Layer::Changes);
        editor.act(Action::Discard, state);
        assert!(matches!(
            perform(editor, state, Action::ConfirmDelete),
            Effect::Finish(true)
        ));
        assert_eq!(prompt_get(id, state).unwrap_err().code_str(), "NOT_FOUND");
        perform(editor, state, Action::Go(Intent::Open(source)));
        assert_eq!(editor.body.get(), "Shorter");
    });
}

#[test]
fn quit_during_an_admitted_mutation_waits_for_its_actual_result() {
    fixture(|editor, state| {
        let id = create(state, "Retained", false);
        perform(editor, state, Action::Go(Intent::Open(id)));
        let Effect::Run(job) = editor.act(Action::Go(Intent::Duplicate), state) else {
            panic!("expected duplication");
        };
        let ticket = job.ticket;
        assert!(matches!(
            editor.act(Action::Go(Intent::Quit), state),
            Effect::None
        ));
        assert!(matches!(
            editor.complete(ticket, job.run(state), state),
            Effect::Quit
        ));
        assert!(matches!(editor.screen.get(), Screen::Closed));
        assert_eq!(
            prompthub_core::commands::dashboard::dashboard_stats(state)
                .unwrap()
                .totals
                .prompts,
            2
        );
    });
}

#[test]
fn save_while_quitting_does_not_discard_typing_after_submission() {
    fixture(|editor, state| {
        editor.act(Action::Go(Intent::New(None)), state);
        editor.title.set("Final".into());
        editor.body.set("First".into());
        editor.act(Action::Go(Intent::Quit), state);
        let Effect::Run(job) = editor.act(Action::Save, state) else {
            panic!("expected save")
        };
        let ticket = job.ticket;
        editor.body.set("Still editing".into());
        assert!(matches!(
            editor.complete(ticket, job.run(state), state),
            Effect::None
        ));
        assert!(editor.dirty());
        assert_eq!(editor.body.get(), "Still editing");
        assert_eq!(
            prompt_get(editor.id().unwrap().to_owned(), state)
                .unwrap()
                .user_prompt,
            "First"
        );
    });
}

#[test]
fn failed_guarded_save_neither_exits_nor_erases_the_retryable_draft() {
    fixture(|editor, state| {
        let id = create(state, "Old title", false);
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        editor.title.set(" ".into());
        editor.act(Action::Go(Intent::Quit), state);
        assert!(matches!(editor.act(Action::Save, state), Effect::None));
        assert!(editor.status.get() == Status::RequiredTitle);
        editor.title.set("Edited".into());
        let pool = state.pool.lock().unwrap().clone().unwrap();
        let db = pool.get().unwrap();
        db.execute_batch("CREATE TRIGGER reject_save BEFORE UPDATE ON prompts BEGIN SELECT RAISE(ABORT, 'read only'); END;").unwrap();
        editor.act(Action::Go(Intent::Quit), state);
        assert!(matches!(perform(editor, state, Action::Save), Effect::None));
        assert!(editor.status.get() == Status::SaveFailed);
        assert_eq!(editor.title.get(), "Edited");
        assert_eq!(prompt_get(id.clone(), state).unwrap().title, "Old title");
        assert_eq!(prompt_version_list(id.clone(), state).unwrap().len(), 1);
        db.execute_batch("DROP TRIGGER reject_save").unwrap();
        editor.act(Action::Go(Intent::New(None)), state);
        let Effect::Run(job) = editor.act(Action::Save, state) else {
            panic!("retry did not start");
        };
        let ticket = job.ticket;
        editor.body.set("Later typing".into());
        editor.complete(ticket, job.run(state), state);
        assert_eq!(editor.id(), Some(id.as_str()));
        assert_eq!(editor.body.get(), "Later typing");
        assert!(editor.dirty());
        editor.act(Action::Go(Intent::Quit), state);
        assert!(matches!(perform(editor, state, Action::Save), Effect::Quit));
        assert_eq!(prompt_get(id, state).unwrap().user_prompt, "Later typing");
    });
}

#[test]
fn private_creation_rejects_queued_work_even_after_a_fresh_unlock() {
    fixture(|editor, state| {
        let key = "isolated queued fixture";
        editor.act(Action::Go(Intent::New(None)), state);
        editor.act(Action::TogglePrivate, state);
        assert!(!editor.private.get());
        security_set_master_password(key.into(), state).unwrap();
        editor.act(Action::TogglePrivate, state);
        editor.title.set("Queued".into());
        editor.body.set("synthetic queued field".into());
        let Effect::Run(job) = editor.act(Action::Save, state) else {
            panic!("private create was not queued");
        };
        let ticket = job.ticket;
        security_lock(state).unwrap();
        security_unlock(key.into(), state).unwrap();
        let result = job.run(state);
        assert!(matches!(&result, Err(error) if error.code_str() == "UNAUTHORIZED"));
        editor.complete(ticket, result, state);
        assert!(editor.screen.get() == Screen::Revoked && !editor.dirty());
        assert!(editor.body.get().is_empty() && editor.id().is_none());
        assert!(
            prompthub_core::commands::prompt::prompt_list(state)
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn private_lock_resolves_edits_before_redacting_and_rechecks_typing_during_save() {
    fixture(|editor, state| {
        let key = "isolated guarded fixture";
        security_set_master_password(key.into(), state).unwrap();
        let id = create(state, "Protected", true);
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        editor.body.set("First change".into());
        editor.act(Action::Go(Intent::Lock), state);
        assert!(editor.layer.get() == Layer::Changes);
        assert!(state.authorization_snapshot().unwrap().is_unlocked());
        editor.act(Action::Escape, state);
        assert!(editor.dirty() && editor.layer.get() == Layer::None);
        editor.act(Action::Go(Intent::Lock), state);
        let Effect::Run(job) = editor.act(Action::Save, state) else {
            panic!("private save was not queued");
        };
        let ticket = job.ticket;
        editor.body.set("Later change".into());
        editor.complete(ticket, job.run(state), state);
        assert!(editor.layer.get() == Layer::Changes);
        assert!(state.authorization_snapshot().unwrap().is_unlocked());
        perform(editor, state, Action::Save);
        assert!(editor.screen.get() == Screen::Revoked && editor.body.get().is_empty());
        assert!(prompt_get(id.clone(), state).unwrap().is_locked);
        security_unlock(key.into(), state).unwrap();
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        assert!(editor.body.get() == "Later change");
        editor.body.set("Discard me".into());
        editor.act(Action::Go(Intent::Lock), state);
        editor.act(Action::Discard, state);
        assert!(!state.authorization_snapshot().unwrap().is_unlocked());
        assert!(editor.screen.get() == Screen::Revoked && editor.body.get().is_empty());
        security_unlock(key.into(), state).unwrap();
        assert!(prompt_get(id, state).unwrap().user_prompt == "Later change");
    });
}

#[test]
fn private_pending_detail_and_dirty_visibility_change_cannot_survive_revocation() {
    fixture(|editor, state| {
        let key = "isolated pending fixture";
        security_set_master_password(key.into(), state).unwrap();
        let id = create(state, "Open", false);
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        editor.act(Action::TogglePrivate, state);
        assert!(editor.dirty());
        editor
            .description
            .set("Synthetic hidden description".into());
        perform(editor, state, Action::Save);
        assert!(prompt_get(id.clone(), state).unwrap().is_private);
        let Effect::Run(load) = editor.act(Action::Go(Intent::Open(id.clone())), state) else {
            panic!("detail was not queued");
        };
        let ticket = load.ticket;
        let pending = load.run(state);
        assert!(matches!(&pending, Ok(Some(prompt)) if prompt.description.is_some()));
        editor.act(Action::Go(Intent::Lock), state);
        let locked = prompt_get(id.clone(), state).unwrap();
        assert!(locked.is_locked && locked.description.is_none());
        security_unlock(key.into(), state).unwrap();
        editor.complete(ticket, pending, state);
        assert!(editor.screen.get() == Screen::Revoked);
        assert!(
            editor.id().is_none()
                && editor.description.get().is_empty()
                && editor.body.get().is_empty()
        );
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        editor.act(Action::TogglePrivate, state);
        editor.act(Action::Go(Intent::Lock), state);
        assert!(editor.layer.get() == Layer::Changes);
        security_lock(state).unwrap();
        security_unlock(key.into(), state).unwrap();
        assert!(matches!(editor.act(Action::Save, state), Effect::None));
        assert!(editor.layer.get() == Layer::None && !editor.dirty());
        assert!(editor.body.get().is_empty() && editor.description.get().is_empty());
        assert!(prompt_get(id, state).unwrap().is_private);
        assert!(state.authorization_snapshot().unwrap().is_unlocked());
    });
}

#[test]
fn private_lock_failed_save_keeps_the_authorized_draft_and_never_publishes_it() {
    fixture(|editor, state| {
        security_set_master_password("isolated failure fixture".into(), state).unwrap();
        let id = create(state, "Public source", false);
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        editor.act(Action::TogglePrivate, state);
        editor.body.set("synthetic unsaved edit".into());
        let db = state.pool.lock().unwrap().as_ref().unwrap().get().unwrap();
        db.execute_batch("CREATE TRIGGER reject_change BEFORE UPDATE ON prompts BEGIN SELECT RAISE(ABORT, 'fixture'); END;").unwrap();
        editor.act(Action::Go(Intent::Lock), state);
        assert!(editor.locking() && editor.layer.get() == Layer::Changes);
        perform(editor, state, Action::Save);
        assert!(editor.status.get() == Status::SaveFailed && editor.dirty());
        assert!(!editor.locking() && editor.private.get());
        assert!(state.authorization_snapshot().unwrap().is_unlocked());
        let original = prompt_get(id.clone(), state).unwrap();
        assert!(!original.is_private && original.user_prompt != editor.body.get());
        db.execute_batch("DROP TRIGGER reject_change").unwrap();
        perform(editor, state, Action::Save);
        assert!(prompt_get(id.clone(), state).unwrap().is_private);
        editor.act(Action::TogglePrivate, state);
        assert!(editor.publishing());
        editor.act(Action::Go(Intent::Lock), state);
        editor.act(Action::Discard, state);
        assert!(prompt_get(id, state).unwrap().is_locked);
        assert!(editor.screen.get() == Screen::Revoked && editor.body.get().is_empty());
    });
}

#[test]
fn private_creation_never_falls_back_to_a_public_prompt() {
    fixture(|editor, state| {
        security_set_master_password("isolated creation fixture".into(), state).unwrap();
        editor.act(Action::Go(Intent::New(None)), state);
        editor.act(Action::TogglePrivate, state);
        assert!(editor.dirty());
        editor.title.set("Protected".into());
        editor.body.set("synthetic private content".into());
        perform(editor, state, Action::Save);
        let id = editor.id().unwrap().to_owned();
        security_lock(state).unwrap();
        let locked = prompt_get(id, state).unwrap();
        assert!(locked.is_private && locked.is_locked && locked.user_prompt.is_empty());
    });
}

#[test]
fn lock_and_immediate_unlock_redact_private_fields_and_cancel_stale_intents_only() {
    fixture(|editor, state| {
        let key = "isolated editor fixture";
        security_set_master_password(key.into(), state).unwrap();
        let id = create(state, "Private", true);
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        editor.title.set("New title".into());
        let Effect::Run(job) = editor.act(Action::Save, state) else {
            panic!("authorized save was rejected");
        };
        let ticket = job.ticket;
        let late = job.run(state);
        security_lock(state).unwrap();
        security_unlock(key.into(), state).unwrap();
        editor.revoke(state);
        assert!(editor.screen.get() == Screen::Revoked);
        assert!(editor.title.get().is_empty() && editor.body.get().is_empty());
        assert!(editor.system.get().is_empty() && editor.description.get().is_empty());
        editor.complete(ticket, late, state);
        assert!(editor.id().is_none() && editor.body.get().is_empty());
        assert!(matches!(editor.act(Action::Save, state), Effect::None));
        perform(editor, state, Action::Go(Intent::Open(id)));
        editor.body.set("Must not persist".into());
        editor.act(Action::Go(Intent::New(None)), state);
        security_lock(state).unwrap();
        assert!(matches!(editor.act(Action::Save, state), Effect::None));
        assert!(editor.screen.get() == Screen::Revoked && editor.layer.get() == Layer::None);
        editor.act(Action::Go(Intent::New(None)), state);
        assert!(editor.body.get().is_empty());
        editor.title.set("Public".into());
        editor.body.set("Unaffected".into());
        security_unlock(key.into(), state).unwrap();
        editor.revoke(state);
        assert!(editor.dirty());
        assert_eq!(editor.body.get(), "Unaffected");
        perform(editor, state, Action::Save);
        assert!(
            !prompt_get(editor.id().unwrap().to_owned(), state)
                .unwrap()
                .is_private
        );
    });
}

#[test]
fn editing_a_chat_title_preserves_its_definition_including_an_empty_user_prompt() {
    fixture(|editor, state| {
        let folder = folder_create(
            CreateFolderInput {
                name: "Review".into(),
                parent_id: None,
                icon: None,
            },
            state,
        )
        .unwrap();
        let custom = prompt_type_create(
            PromptTypeCreate {
                name: "Outline".into(),
                base_kind: "text".into(),
            },
            state,
        )
        .unwrap();
        let prompt = prompt_create(
            PromptCreate {
                title: "Chat".into(),
                type_definition_id: Some(custom.id),
                folder_id: Some(folder.id),
                images: Some(vec!["local/reference.png".into()]),
                variables: Some(vec![Variable {
                    name: "topic".into(),
                    r#type: "text".into(),
                    required: true,
                    label: None,
                    default_value: None,
                    options: None,
                }]),
                messages: Some(vec![
                    PromptMessage {
                        role: "system".into(),
                        content: "Explain".into(),
                    },
                    PromptMessage {
                        role: "user".into(),
                        content: "{{topic}}".into(),
                    },
                ]),
                ..Default::default()
            },
            state,
        )
        .unwrap();
        perform(editor, state, Action::Go(Intent::Open(prompt.id.clone())));
        editor.title.set("Renamed".into());
        perform(editor, state, Action::Save);
        let saved = prompt_get(prompt.id, state).unwrap();
        assert_eq!(saved.title, "Renamed");
        assert_eq!(saved.folder_id, prompt.folder_id);
        assert_eq!(saved.type_definition_id, prompt.type_definition_id);
        assert_eq!(saved.images, prompt.images);
        assert_eq!(saved.messages, prompt.messages);
        assert_eq!(saved.variables, prompt.variables);
        assert_eq!(saved.current_version, 2);
    });
}

fn shortcut(key: &str, apple: bool, composing: bool, layer: Layer) -> Option<Action> {
    let options = prompthub_native::routes::modal_keys();
    let actions: Vec<_> = session::shortcuts(composing, layer).collect();
    let table = Keymap::new(
        actions
            .iter()
            .enumerate()
            .map(|(i, (key, _))| {
                KeyBinding::new(
                    i as u32,
                    Keystroke::parse_with(key, apple).unwrap(),
                    options.when,
                    options.repeat,
                )
                .over_focused(options.over_focused)
            })
            .collect(),
    );
    let fired = table
        .find(Keystroke::parse_with(key, apple).unwrap(), true, false)
        .fired()?;
    Some(actions.into_iter().nth(fired as usize).unwrap().1)
}

#[test]
fn platform_shortcuts_leave_ime_commit_selection_and_undo_to_the_text_input() {
    fixture(|editor, state| {
        for (apple, new, save, undo, redo) in [
            (false, "ctrl+n", "ctrl+s", "ctrl+z", "ctrl+y"),
            (true, "cmd+n", "cmd+s", "cmd+z", "cmd+shift+z"),
        ] {
            let start = shortcut(new, apple, false, Layer::None).unwrap();
            editor.act(start, state);
            editor.title.set("Language".into());
            let mut model = Model::default();
            model.set_text("Résumé\n東京");
            editor.body.set(model.text().into());
            model.select("Résumé\n".len(), model.text().len());
            model.composition = Some(Composition::new("shanghai".into(), 8, None));
            for key in ["enter", new, save, "escape"] {
                assert!(shortcut(key, apple, model.composition.is_some(), Layer::None).is_none());
            }
            assert!(editor.id().is_none());
            model.composition = None;
            model.insert("上海", None);
            for key in [undo, redo, "enter"] {
                assert!(shortcut(key, apple, false, Layer::None).is_none());
            }
            assert!(model.undo());
            assert_eq!(model.selected(), "東京");
            assert!(model.redo());
            editor.body.set(model.text().into());
            let save_action = shortcut(save, apple, false, Layer::None).unwrap();
            perform(editor, state, save_action);
            let saved = prompt_get(editor.id().unwrap().to_owned(), state).unwrap();
            assert_eq!(saved.user_prompt, "Résumé\n上海");
            editor.title.set("Guard".into());
            editor.act(shortcut(new, apple, false, Layer::None).unwrap(), state);
            assert!(editor.layer.get() == Layer::Changes);
            assert!(shortcut(new, apple, false, Layer::Changes).is_none());
            editor.act(
                shortcut("escape", apple, false, Layer::Changes).unwrap(),
                state,
            );
            assert_eq!(editor.title.get(), "Guard");
            editor.act(Action::Go(Intent::Close), state);
            editor.act(Action::Discard, state);
        }
    });
}
