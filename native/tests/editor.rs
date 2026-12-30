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
        prompt::{prompt_copy, prompt_create, prompt_get, prompt_update, reference_list},
        prompt_type::prompt_type_create,
        security::{security_lock, security_set_master_password, security_unlock},
        version::prompt_version_list,
    },
    models::{PromptMessage, PromptType, Variable},
    services::{
        folder::CreateFolderInput,
        prompt::{PromptCreate, PromptUpdate},
        prompt_type::PromptTypeCreate,
    },
    state::AppState,
};
use session::{
    Action, Effect, Finish, Intent, Layer, Outcome, Screen, Session, Status, TrashReceipt,
};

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
fn authoring_linked_text_can_round_trip_an_edit_but_independent_legacy_slots_cannot() {
    fixture(|editor, state| {
        editor.act(Action::Go(Intent::New(None)), state);
        editor.body.set("Draft".into());
        editor.switch_mode(true);
        editor
            .messages
            .update(|rows| rows[0].content = "Edited".into());
        assert!(editor.switch_mode(false));
        assert_eq!(editor.body.get(), "Edited");
        editor.act(Action::Go(Intent::Close), state);
        editor.act(Action::Discard, state);

        let hybrid = prompt_create(
            PromptCreate {
                title: "Hybrid".into(),
                user_prompt: "Original".into(),
                messages: Some(vec![
                    PromptMessage {
                        role: "user".into(),
                        content: "Original".into(),
                    },
                    PromptMessage {
                        role: "user".into(),
                        content: "Last".into(),
                    },
                ]),
                ..Default::default()
            },
            state,
        )
        .unwrap();
        perform(editor, state, Action::Go(Intent::Open(hybrid.id)));
        editor.messages.update(|rows| {
            rows.remove(0);
        });
        assert!(!editor.switch_mode(false));
        assert_eq!(editor.body.get(), "Original");
        assert_eq!(editor.messages.get()[0].content, "Last");
    });
}

#[test]
fn authoring_new_chat_uses_legacy_projection_but_never_rewrites_a_hybrid_import() {
    fixture(|editor, state| {
        editor.initial_mode(true);
        editor.act(Action::Go(Intent::New(None)), state);
        assert!(editor.chat.get());
        assert!(!editor.dirty());
        assert!(editor.switch_mode(false));
        assert!(!editor.dirty(), "an empty mode choice is not a prompt edit");
        assert!(editor.switch_mode(true));
        editor.title.set("説明".into());
        editor.messages.set(vec![
            PromptMessage {
                role: "system".into(),
                content: "规则".into(),
            },
            PromptMessage {
                role: "user".into(),
                content: "before".into(),
            },
            PromptMessage {
                role: "assistant".into(),
                content: "réponse".into(),
            },
            PromptMessage {
                role: "user".into(),
                content: "after".into(),
            },
        ]);
        perform(editor, state, Action::Save);
        let id = editor.id().unwrap().to_owned();
        let first = prompt_get(id.clone(), state).unwrap();
        assert_eq!(first.user_prompt, "after");
        assert_eq!(first.system_prompt.as_deref(), Some("规则"));
        prompt_update(
            id.clone(),
            PromptUpdate {
                user_prompt: Some("legacy".into()),
                system_prompt: Some("old".into()),
                ..Default::default()
            },
            state,
        )
        .unwrap();
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        editor
            .messages
            .update(|items| items[3].content = "edited".into());
        perform(editor, state, Action::Save);
        let hybrid = prompt_get(id, state).unwrap();
        assert_eq!(hybrid.user_prompt, "legacy");
        assert_eq!(hybrid.system_prompt.as_deref(), Some("old"));
        assert_eq!(hybrid.messages[3].content, "edited");
    });
}

#[test]
fn authoring_custom_name_limit_and_mismatched_base_are_atomic() {
    fixture(|editor, state| {
        let create_type = |name: String, kind: &str| {
            prompt_type_create(
                PromptTypeCreate {
                    name,
                    base_kind: kind.into(),
                },
                state,
            )
        };
        let name = format!("É{}", "旅".repeat(99));
        let kind = create_type(format!(" {name}  "), "image").unwrap();
        assert_eq!(kind.name, name);
        assert_eq!(
            create_type(name.to_lowercase(), "text")
                .unwrap_err()
                .code_str(),
            "CONFLICT"
        );
        assert_eq!(
            create_type(format!("{name}x"), "video")
                .unwrap_err()
                .code_str(),
            "VALIDATION"
        );
        let id = create(state, "First", false);
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        editor.custom.set(Some(kind.id.clone()));
        editor.title.set("Second".into());
        perform(editor, state, Action::Save);
        assert!(editor.status.get() == Status::SaveFailed && editor.dirty());
        let prior = prompt_get(id.clone(), state).unwrap();
        assert_eq!(prior.title, "First");
        assert_eq!(prior.current_version, 1);
        assert!(prior.type_definition_id.is_none());
        editor.kind.set(PromptType::Image);
        perform(editor, state, Action::Save);
        let after = prompt_get(id.clone(), state).unwrap();
        assert_eq!(after.type_definition_id.as_ref(), Some(&kind.id));
        assert_eq!(after.title, "Second");
        editor.custom.set(None);
        editor.kind.set(PromptType::Video);
        perform(editor, state, Action::Save);
        assert!(prompt_get(id, state).unwrap().type_definition_id.is_none());
        assert_eq!(
            prompthub_core::commands::prompt_type::prompt_type_list(state).unwrap(),
            [kind]
        );
    });
}

#[test]
fn authoring_video_and_image_prompts_keeps_missing_attachments_when_saving() {
    fixture(|editor, state| {
        for kind in ["image", "video"] {
            let original = prompt_create(
                PromptCreate {
                    title: "夜景".into(),
                    user_prompt: "灯火".repeat(4096),
                    prompt_type: Some(kind.into()),
                    images: Some(vec!["missing.png".into()]),
                    videos: Some(vec!["missing.webm".into()]),
                    ..Default::default()
                },
                state,
            )
            .unwrap();
            perform(editor, state, Action::Go(Intent::Open(original.id.clone())));
            assert!(matches!(editor.screen.get(), Screen::Form(_)));
            editor.title.set("街灯".into());
            perform(editor, state, Action::Save);
            let saved = prompt_get(original.id, state).unwrap();
            assert_eq!(saved.title, "街灯");
            assert_eq!(saved.user_prompt, original.user_prompt);
            assert_eq!(saved.images, original.images);
            assert_eq!(saved.videos, original.videos);
            assert_eq!(saved.prompt_type, original.prompt_type);
        }
    });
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
fn authoring_references_follow_ids_through_renames_and_guard_navigation() {
    fixture(|editor, state| {
        let target = prompt_create(
            PromptCreate {
                title: "Detail".into(),
                user_prompt: "元".into(),
                ..Default::default()
            },
            state,
        )
        .unwrap();
        let source = prompt_create(
            PromptCreate {
                title: "Source".into(),
                user_prompt: "@@Detail@@\n@@Detail".into(),
                ..Default::default()
            },
            state,
        )
        .unwrap();
        prompt_update(
            target.id.clone(),
            PromptUpdate {
                title: Some("Renamed".into()),
                ..Default::default()
            },
            state,
        )
        .unwrap();
        create(state, "Detail", false);
        perform(editor, state, Action::Go(Intent::Open(source.id.clone())));
        editor.body.set("1 @@Detail@@\n2 @@Detail".into());
        let open = Action::Go(Intent::Open(target.id.clone()));
        editor.act(open.clone(), state);
        assert!(editor.layer.get() == Layer::Changes);
        editor.act(Action::Escape, state);
        assert_eq!(editor.id(), Some(source.id.as_str()));
        assert!(editor.dirty());
        editor.act(open, state);
        let Effect::Run(load) = perform(editor, state, Action::Save) else {
            panic!("navigation lost")
        };
        editor.complete(load.ticket, load.run(state), state);
        assert_eq!(editor.title.get(), "Renamed");
        let refs = reference_list(source.id.clone(), state).unwrap();
        assert_eq!(refs.outgoing[0].target_prompt_id.as_ref(), Some(&target.id));
        assert_eq!(
            reference_list(target.id, state).unwrap().incoming[0].source_prompt_id,
            source.id
        );
        assert_eq!(
            prompt_copy(source.id, Default::default(), state)
                .unwrap()
                .user_prompt,
            "1 元\n2 元"
        );
    });
}

#[test]
fn authoring_historical_tokens_never_make_edges_just_from_open_or_copy() {
    fixture(|editor, state| {
        let target = create(state, "Historical", false);
        let old = prompt_create(
            PromptCreate {
                title: "Imported".into(),
                user_prompt: "@@Historical@@".into(),
                ..Default::default()
            },
            state,
        )
        .unwrap();
        let db = state.pool.lock().unwrap().as_ref().unwrap().get().unwrap();
        db.execute(
            "DELETE FROM prompt_references WHERE source_prompt_id=?1",
            [&old.id],
        )
        .unwrap();
        drop(db);
        perform(editor, state, Action::Go(Intent::Open(old.id.clone())));
        assert_eq!(
            prompt_copy(old.id.clone(), Default::default(), state)
                .unwrap()
                .user_prompt,
            "@@Historical@@"
        );
        assert!(reference_list(target, state).unwrap().incoming.is_empty());
        assert!(reference_list(old.id, state).unwrap().outgoing.is_empty());
    });
}

#[test]
fn authoring_invalid_message_and_variable_do_not_commit_partial_metadata() {
    fixture(|editor, state| {
        let id = create(state, "Original", false);
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        editor.title.set("New".into());
        editor.switch_mode(true);
        editor
            .messages
            .update(|rows| rows[0].role = "invalid".into());
        assert!(matches!(editor.act(Action::Save, state), Effect::None));
        assert!(editor.status.get() == Status::RequiredBody);
        editor
            .messages
            .update(|rows| rows[0].role = "system".into());
        editor.variables.set(vec![
            Variable {
                name: "duplicate".into(),
                r#type: "text".into(),
                required: true,
                label: None,
                default_value: None,
                options: None
            };
            2
        ]);
        assert!(matches!(editor.act(Action::Save, state), Effect::None));
        assert!(editor.status.get() == Status::RequiredVariable);
        let original = prompt_get(id, state).unwrap();
        assert_eq!(original.title, "Original");
        assert_eq!(original.current_version, 1);
    });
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
            Effect::Finish(Finish {
                changed: false,
                trashed: None,
            })
        ));
        let ticket = job.ticket;
        editor.complete(ticket, job.run(state), state);
        assert!(editor.screen.get() == Screen::Closed);
    });
}

#[test]
fn authoring_chat_keeps_legacy_text_and_guards_lossy_conversion_and_stale_tags() {
    fixture(|editor, state| {
        let original = create(state, "保存", false);
        perform(editor, state, Action::Go(Intent::Open(original.clone())));
        let body = editor.body.get();
        assert!(editor.switch_mode(true));
        assert_eq!(editor.messages.get()[1].content, body);
        assert!(editor.switch_mode(false));
        assert_eq!(editor.body.get(), body);
        assert!(!editor.dirty());
        editor.switch_mode(true);
        editor.messages.update(|messages| {
            messages.push(PromptMessage {
                role: "assistant".into(),
                content: "{{reply}}".into(),
            })
        });
        assert!(!editor.switch_mode(false));
        editor.variables.set(vec![Variable {
            name: "reply".into(),
            r#type: "textarea".into(),
            label: Some("Answer".into()),
            default_value: Some("回答".into()),
            required: true,
            options: None,
        }]);
        editor.pinned.set(true);
        editor.tags.set(vec!["A".into()]);
        editor.notes.set("First note".into());
        editor.kind.set(PromptType::Video);
        editor.source.set("日本語".into());
        let Effect::Run(save) = editor.act(Action::Save, state) else {
            panic!("submit")
        };
        editor.notes.set("Second note".into());
        editor.complete(save.ticket, save.run(state), state);
        assert!(editor.dirty());
        assert_eq!(editor.notes.get(), "Second note");
        perform(editor, state, Action::Save);
        perform(editor, state, Action::Go(Intent::Open(original.clone())));
        let saved = prompt_get(original.clone(), state).unwrap();
        assert_eq!(saved.notes.as_deref(), Some("Second note"));
        assert_eq!(saved.source.as_deref(), Some("日本語"));
        assert!(saved.is_pinned);
        assert_eq!(saved.prompt_type, PromptType::Video);
        assert_eq!(saved.user_prompt, body);
        assert_eq!(saved.messages[2].role, "assistant");
        assert_eq!(saved.variables[0].default_value.as_deref(), Some("回答"));
        assert_eq!(editor.messages.get(), saved.messages);
        editor.tags.set(vec!["B".into()]);
        editor.notes.set("Conflict".into());
        let Effect::Run(save) = editor.act(Action::Save, state) else {
            panic!("submit")
        };
        prompt_update(
            original.clone(),
            PromptUpdate {
                tags: Some(vec!["A".into(), "helper".into()]),
                ..Default::default()
            },
            state,
        )
        .unwrap();
        editor.complete(save.ticket, save.run(state), state);
        assert!(editor.dirty() && editor.status.get() == Status::TagConflict);
        let saved = prompt_get(original, state).unwrap();
        assert_eq!(saved.tags, ["A", "helper"]);
        assert_eq!(saved.notes.as_deref(), Some("Second note"));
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
        assert!(editor.layer.get() == Layer::Changes);
        let Effect::Run(save) = editor.act(Action::Save, state) else {
            panic!("save did not continue duplication");
        };
        editor.complete(save.ticket, save.run(state), state);
        assert!(editor.layer.get() == Layer::Duplicate);
        assert_eq!(editor.saved_title(), "Renamed elsewhere");
        let Effect::Run(duplicate) =
            editor.act(Action::ConfirmDuplicate("  Copied  ".into()), state)
        else {
            panic!("confirming duplicate did not run");
        };
        let ticket = duplicate.ticket;
        editor.complete(ticket, duplicate.run(state), state);
        assert!(editor.status.get() == Status::Duplicated);
        let id = editor.id().unwrap().to_owned();
        assert_ne!(id, source);
        let copy = prompt_get(id.clone(), state).unwrap();
        assert_eq!(copy.title, "Copied");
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
        assert!(editor.layer.get() == Layer::Delete);
        editor.act(Action::Escape, state);
        assert_eq!(editor.title.get(), "Uncommitted");
        assert!(editor.dirty());
        assert!(prompt_get(id.clone(), state).is_ok());
        editor.act(Action::Go(Intent::Delete), state);
        assert!(editor.layer.get() == Layer::Delete);
        let Effect::Finish(Finish {
            changed: true,
            trashed: Some(receipt),
        }) = perform(editor, state, Action::ConfirmDelete)
        else {
            panic!("expected Finish with TrashReceipt");
        };
        assert_eq!(receipt.id, id);
        assert_eq!(receipt.title, "Copied");
        assert_eq!(
            prompt_get(id.clone(), state).unwrap_err().code_str(),
            "NOT_FOUND"
        );
        assert_eq!(
            prompthub_core::commands::prompt::prompt_counts(state)
                .unwrap()
                .trash,
            1
        );
        perform(editor, state, Action::Go(Intent::Open(source)));
        assert_eq!(editor.body.get(), "Shorter");
        // Clean prompt moves to Trash immediately without Layer::Delete.
        let Effect::Finish(Finish {
            changed: true,
            trashed: Some(clean_receipt),
        }) = perform(editor, state, Action::Go(Intent::Delete))
        else {
            panic!("expected immediate Trash receipt on clean editor");
        };
        assert_eq!(clean_receipt.title, "Renamed elsewhere");
        let _: TrashReceipt = clean_receipt;
        assert!(editor.layer.get() == Layer::None);
    });
}

#[test]
fn quit_during_an_admitted_mutation_waits_for_its_actual_result() {
    fixture(|editor, state| {
        let id = create(state, "Retained", false);
        perform(editor, state, Action::Go(Intent::Open(id)));
        assert!(matches!(
            editor.act(Action::Go(Intent::Duplicate), state),
            Effect::None
        ));
        assert!(editor.layer.get() == Layer::Duplicate);
        let Effect::Run(job) = editor.act(Action::ConfirmDuplicate("Retained copy".into()), state)
        else {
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
fn duplicate_dialog_validates_reverts_on_discard_and_handles_failure() {
    fixture(|editor, state| {
        let source = create(state, "Source", false);
        perform(editor, state, Action::Go(Intent::Open(source.clone())));
        assert_eq!(editor.saved_title(), "Source");

        // Opening Duplicate never writes immediately and restricts shortcuts.
        assert!(matches!(
            editor.act(Action::Go(Intent::Duplicate), state),
            Effect::None
        ));
        assert!(editor.layer.get() == Layer::Duplicate);
        assert!(!editor.duplicate_error.get());
        assert_eq!(session::shortcuts(true, Layer::Duplicate).count(), 0);
        assert_eq!(
            session::shortcuts(false, Layer::Duplicate)
                .map(|(key, _)| key)
                .collect::<Vec<_>>(),
            ["escape"]
        );
        assert_eq!(
            prompthub_core::commands::dashboard::dashboard_stats(state)
                .unwrap()
                .totals
                .prompts,
            1
        );

        // Empty or whitespace-only titles keep the dialog open without writing.
        for blank in ["", "   \t "] {
            assert!(matches!(
                editor.act(Action::ConfirmDuplicate(blank.into()), state),
                Effect::None
            ));
            assert!(editor.layer.get() == Layer::Duplicate);
            assert!(editor.duplicate_error.get());
        }
        assert_eq!(
            prompthub_core::commands::dashboard::dashboard_stats(state)
                .unwrap()
                .totals
                .prompts,
            1
        );
        editor.act(Action::Escape, state);
        assert!(editor.layer.get() == Layer::None && !editor.duplicate_error.get());

        // Save -> Duplicate dialog -> Escape keeps the saved source only.
        editor.title.set("Saved title".into());
        editor.act(Action::Go(Intent::Duplicate), state);
        assert!(editor.layer.get() == Layer::Changes);
        perform(editor, state, Action::Save);
        assert!(editor.layer.get() == Layer::Duplicate);
        assert_eq!(editor.saved_title(), "Saved title");
        editor.act(Action::Escape, state);
        assert!(editor.layer.get() == Layer::None && !editor.dirty());
        assert_eq!(editor.id(), Some(source.as_str()));
        assert_eq!(
            prompthub_core::commands::dashboard::dashboard_stats(state)
                .unwrap()
                .totals
                .prompts,
            1
        );

        // Discard reverts immediately before opening Duplicate so Escape leaves
        // the committed source clean.
        let saved_body = editor.body.get();
        editor.title.set("Dirty title".into());
        editor.body.set("Dirty body".into());
        editor.act(Action::Go(Intent::Duplicate), state);
        assert!(editor.layer.get() == Layer::Changes);
        editor.act(Action::Discard, state);
        assert!(editor.layer.get() == Layer::Duplicate);
        assert!(!editor.dirty());
        assert_eq!(editor.title.get(), "Saved title");
        assert_eq!(editor.body.get(), saved_body);
        assert!(editor.status.get() == Status::Idle);
        editor.act(Action::Escape, state);
        assert!(!editor.dirty() && editor.title.get() == "Saved title");

        // Discard -> ConfirmDuplicate failure leaves the committed source clean.
        let db = state.pool.lock().unwrap().as_ref().unwrap().get().unwrap();
        db.execute_batch(
            "CREATE TRIGGER reject_dup BEFORE INSERT ON prompts BEGIN SELECT RAISE(ABORT, 'fixture'); END;",
        )
        .unwrap();
        editor.title.set("Another dirty title".into());
        editor.act(Action::Go(Intent::Duplicate), state);
        editor.act(Action::Discard, state);
        assert!(editor.layer.get() == Layer::Duplicate && !editor.dirty());
        perform(
            editor,
            state,
            Action::ConfirmDuplicate("Failed copy".into()),
        );
        assert!(editor.status.get() == Status::DuplicateFailed);
        assert!(editor.layer.get() == Layer::None && !editor.dirty());
        assert_eq!(editor.id(), Some(source.as_str()));
        assert_eq!(editor.title.get(), "Saved title");
        db.execute_batch("DROP TRIGGER reject_dup").unwrap();

        // Confirming switches to the new Duplicate and reports Status::Duplicated.
        editor.act(Action::Go(Intent::Duplicate), state);
        perform(
            editor,
            state,
            Action::ConfirmDuplicate("  Final Copy  ".into()),
        );
        assert!(editor.status.get() == Status::Duplicated);
        assert!(!editor.dirty());
        let copy_id = editor.id().unwrap().to_owned();
        assert_ne!(copy_id, source);
        assert_eq!(prompt_get(copy_id, state).unwrap().title, "Final Copy");
    });
}

#[test]
fn duplicate_enforces_authorization_across_open_confirm_and_complete() {
    fixture(|editor, state| {
        let key = "isolated duplicate auth fixture";
        security_set_master_password(key.into(), state).unwrap();
        let source = create(state, "Private", true);

        // Lock then immediately unlock while Duplicate dialog is open clears it.
        perform(editor, state, Action::Go(Intent::Open(source.clone())));
        editor.act(Action::Go(Intent::Duplicate), state);
        assert!(editor.layer.get() == Layer::Duplicate);
        security_lock(state).unwrap();
        security_unlock(key.into(), state).unwrap();
        editor.revoke(state);
        assert!(editor.screen.get() == Screen::Revoked && editor.layer.get() == Layer::None);
        assert!(matches!(
            editor.act(Action::ConfirmDuplicate("Blocked".into()), state),
            Effect::None
        ));
        assert_eq!(
            prompthub_core::commands::dashboard::dashboard_stats(state)
                .unwrap()
                .totals
                .prompts,
            1
        );

        // Locking before ConfirmDuplicate without an intervening UI revoke still
        // denies confirmation and clears to Screen::Revoked.
        perform(editor, state, Action::Go(Intent::Open(source.clone())));
        editor.act(Action::Go(Intent::Duplicate), state);
        security_lock(state).unwrap();
        assert!(matches!(
            editor.act(Action::ConfirmDuplicate("Blocked 2".into()), state),
            Effect::None
        ));
        assert!(editor.screen.get() == Screen::Revoked && editor.layer.get() == Layer::None);
        security_unlock(key.into(), state).unwrap();

        // Late completion after lock and immediate unlock never publishes.
        perform(editor, state, Action::Go(Intent::Open(source)));
        editor.act(Action::Go(Intent::Duplicate), state);
        let Effect::Run(job) = editor.act(Action::ConfirmDuplicate("Late copy".into()), state)
        else {
            panic!("authorized duplicate was rejected");
        };
        let ticket = job.ticket;
        let late = job.run(state);
        security_lock(state).unwrap();
        security_unlock(key.into(), state).unwrap();
        editor.revoke(state);
        editor.complete(ticket, late, state);
        assert!(editor.screen.get() == Screen::Revoked && editor.id().is_none());
        assert!(editor.title.get().is_empty() && editor.body.get().is_empty());
    });
}

#[test]
fn restart_after_opening_a_draft_requires_a_fresh_decision_after_keep_or_failed_save() {
    fixture(|editor, state| {
        let access = state.authorization_snapshot().unwrap();
        let restart = || Action::Go(Intent::Restart(access, 1));
        let id = create(state, "Original", false);
        perform(editor, state, Action::Go(Intent::Open(id.clone())));
        editor.title.set("Still editing".into());

        assert!(matches!(editor.act(restart(), state), Effect::None));
        assert!(editor.layer.get() == Layer::Changes);
        assert!(matches!(editor.act(Action::Escape, state), Effect::None));
        assert!(editor.dirty());
        assert_eq!(editor.title.get(), "Still editing");

        let pool = state.pool.lock().unwrap().clone().unwrap();
        let db = pool.get().unwrap();
        db.execute_batch("CREATE TRIGGER reject_save BEFORE UPDATE ON prompts BEGIN SELECT RAISE(ABORT, 'read only'); END;").unwrap();
        assert!(matches!(editor.act(restart(), state), Effect::None));
        assert!(matches!(perform(editor, state, Action::Save), Effect::None));
        assert!(editor.status.get() == Status::SaveFailed);
        assert_eq!(editor.title.get(), "Still editing");
        assert_eq!(prompt_get(id.clone(), state).unwrap().title, "Original");

        db.execute_batch("DROP TRIGGER reject_save").unwrap();
        assert!(matches!(perform(editor, state, Action::Save), Effect::None));
        assert_eq!(prompt_get(id, state).unwrap().title, "Still editing");
        assert!(matches!(
            editor.act(Action::Go(Intent::Quit), state),
            Effect::Quit
        ));
    });
}

#[test]
fn restart_waits_for_the_final_draft_and_never_replays_after_later_typing() {
    fixture(|editor, state| {
        let access = state.authorization_snapshot().unwrap();
        let restart = || Action::Go(Intent::Restart(access, 1));
        editor.act(Action::Go(Intent::New(None)), state);
        editor.title.set("Unsaved".into());
        editor.body.set("First draft".into());
        let Effect::Run(job) = editor.act(Action::Save, state) else {
            panic!("expected save");
        };
        assert!(matches!(editor.act(restart(), state), Effect::None));
        editor.body.set("Later draft".into());
        assert!(matches!(
            editor.complete(job.ticket, job.run(state), state),
            Effect::None
        ));
        assert!(editor.dirty());
        assert_eq!(editor.body.get(), "Later draft");
        let id = editor.id().unwrap().to_owned();
        assert!(matches!(editor.act(restart(), state), Effect::None));
        assert!(matches!(
            perform(editor, state, Action::Save),
            Effect::Restart(1)
        ));
        assert!(editor.screen.get() == Screen::Closed);
        assert_eq!(prompt_get(id, state).unwrap().user_prompt, "Later draft");
    });
}

#[test]
fn explicit_quit_replaces_restart_before_and_during_a_guarded_save() {
    for while_saving in [true, false] {
        fixture(|editor, state| {
            let id = create(state, "Initial", false);
            perform(editor, state, Action::Go(Intent::Open(id.clone())));
            editor.title.set("Final".into());
            let access = state.authorization_snapshot().unwrap();
            editor.act(Action::Go(Intent::Restart(access, 1)), state);
            let quit = || Action::Go(Intent::Quit);
            if !while_saving {
                assert!(matches!(editor.act(quit(), state), Effect::None));
                assert!(editor.layer.get() == Layer::Changes);
            }
            let Effect::Run(job) = editor.act(Action::Save, state) else {
                panic!("expected save");
            };
            if while_saving {
                assert!(matches!(editor.act(quit(), state), Effect::None));
            }
            assert!(matches!(
                editor.complete(job.ticket, job.run(state), state),
                Effect::Quit
            ));
            assert_eq!(prompt_get(id, state).unwrap().title, "Final");
        });
    }
}

#[test]
fn stale_restart_cannot_discard_a_draft_after_authorization_changes() {
    fixture(|editor, state| {
        let key = "isolated restart fixture";
        security_set_master_password(key.into(), state).unwrap();
        let access = state.authorization_snapshot().unwrap();
        editor.act(Action::Go(Intent::New(None)), state);
        editor.title.set("Public draft".into());
        let restart = |access| Action::Go(Intent::Restart(access, 2));
        assert!(matches!(editor.act(restart(access), state), Effect::None));
        security_lock(state).unwrap();
        security_unlock(key.into(), state).unwrap();
        assert!(matches!(editor.act(Action::Discard, state), Effect::None));
        assert_eq!(editor.title.get(), "Public draft");
        assert!(editor.dirty());
        let fresh = state.authorization_snapshot().unwrap();
        assert!(matches!(editor.act(restart(fresh), state), Effect::None));
        assert!(matches!(
            editor.act(Action::Discard, state),
            Effect::Restart(2)
        ));
        assert!(editor.screen.get() == Screen::Closed);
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
        assert!(matches!(&pending, Ok(Outcome::Prompt(prompt)) if prompt.description.is_some()));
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
        editor.switch_mode(true);
        editor.values.update(|values| {
            values.insert("subject".into(), "hidden".into());
        });
        editor.tags.set(vec!["private tag".into()]);
        editor.act(Action::TogglePrivate, state);
        editor.act(Action::Go(Intent::Lock), state);
        assert!(editor.layer.get() == Layer::Changes);
        security_lock(state).unwrap();
        security_unlock(key.into(), state).unwrap();
        assert!(matches!(editor.act(Action::Save, state), Effect::None));
        assert!(editor.layer.get() == Layer::None && !editor.dirty());
        assert!(editor.body.get().is_empty() && editor.description.get().is_empty());
        assert!(editor.messages.get().is_empty() && editor.values.get().is_empty());
        assert!(editor.tags.get().is_empty() && editor.notes.get().is_empty());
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
    let hit = table.find(Keystroke::parse_with(key, apple).unwrap(), true, false);
    let fired = hit.fired()?;
    assert!(hit.consumed(), "{key} leaked into the input");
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
            let copy = if apple { "cmd+enter" } else { "ctrl+enter" };
            assert!(matches!(
                shortcut(copy, apple, false, Layer::None),
                Some(Action::Copy)
            ));
            assert!(shortcut(copy, apple, false, Layer::Changes).is_none());
            for key in ["enter", new, save, copy, "escape"] {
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

#[test]
fn clean_delete_and_lock_unlock_completion_enforce_receipt_publication_contract() {
    fixture(|editor, state| {
        let key = "Test-Passphrase-93";
        security_set_master_password(key.into(), state).unwrap();
        security_unlock(key.into(), state).unwrap();
        let original = create(state, "Original", true);
        let original_auth = state.authorization_snapshot().unwrap();
        perform(editor, state, Action::Go(Intent::Open(original.clone())));

        // Lock then immediately unlock while the Trash worker result is in flight.
        let Effect::Run(job) = editor.act(Action::Go(Intent::Delete), state) else {
            panic!("clean delete must skip confirmation");
        };
        assert!(editor.layer.get() == Layer::None);
        let ticket = job.ticket;
        let result = job.run(state);
        assert!(result.is_ok());
        security_lock(state).unwrap();
        security_unlock(key.into(), state).unwrap();
        assert_ne!(state.authorization_snapshot().unwrap(), original_auth);
        assert!(matches!(
            editor.complete(ticket, result, state),
            Effect::None
        ));
        assert!(editor.screen.get() == Screen::Revoked);

        // Clean delete under a live snapshot emits the exact prompt ID, title, and auth snapshot.
        let live_auth = state.authorization_snapshot().unwrap();
        let second = create(state, "Live Target", false);
        perform(editor, state, Action::Go(Intent::Open(second.clone())));
        let Effect::Finish(Finish {
            changed: true,
            trashed: Some(receipt),
        }) = perform(editor, state, Action::Go(Intent::Delete))
        else {
            panic!("expected Finish with TrashReceipt");
        };
        assert_eq!(receipt.id, second);
        assert_eq!(receipt.title, "Live Target");
        assert_eq!(receipt.authorization, live_auth);
        assert_ne!(receipt.id, original);
    });
}
