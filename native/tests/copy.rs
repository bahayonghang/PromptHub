#[path = "../src/copy/feedback.rs"]
pub mod feedback;
#[path = "../src/copy/work.rs"]
pub mod work;

use prompthub_core::{
    commands::{
        dashboard::dashboard_stats,
        prompt::{prompt_create, prompt_get, prompt_update},
        prompt_copy::Source,
        security::{security_lock, security_set_master_password, security_unlock},
        version::prompt_version_list,
    },
    error::AppError,
    models::{PromptMessage, Variable},
    services::{
        data_path::resolve_runtime_paths,
        prompt::{PromptCreate, PromptUpdate},
    },
    state::AppState,
    storage::{create_memory_pool, init_schema},
};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use work::{Payload, Request, Step, Usage};

fn saved(state: &AppState, id: String) -> Request {
    Request::new(state.authorization_snapshot().unwrap(), Source::Saved(id))
}

fn ready(request: &Request, state: &AppState) -> Box<Payload> {
    let Step::Ready(payload) = request.resolve(state, Default::default()).unwrap() else {
        panic!("unexpected missing input");
    };
    payload
}

fn stage(text: &str) -> Result<String, AppError> {
    Ok(text.to_owned())
}

fn events(state: &AppState) -> u64 {
    dashboard_stats(state)
        .unwrap()
        .usage_trend
        .iter()
        .map(|day| day.count)
        .sum()
}

fn message(role: &str, content: &str) -> PromptMessage {
    PromptMessage {
        role: role.into(),
        content: content.into(),
    }
}

fn variable(name: &str, default: Option<&str>) -> Variable {
    Variable {
        name: name.into(),
        r#type: "text".into(),
        label: None,
        default_value: default.map(str::to_owned),
        options: None,
        required: true,
    }
}

#[test]
fn authoring_preview_and_copy_agree_after_expansion_defaults_and_fill() {
    let dir = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(dir.path()).unwrap();
    save(&state, "Intro", "説明: {{what}}");
    let prompt = prompt_create(
        PromptCreate {
            title: "Script".into(),
            messages: Some(vec![
                message("system", "@@Intro@@"),
                message("user", "{{who}}"),
                message("assistant", "完"),
            ]),
            variables: Some(vec![variable("who", Some("世界"))]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let request = saved(&state, prompt.id);
    let preview = request.preview(&state, Default::default()).unwrap();
    assert_eq!(
        preview.text,
        "[System]\n説明: {{what}}\n\n[User]\n世界\n\n[Assistant]\n完"
    );
    assert_eq!(preview.variables[1].name, "what");
    let values = work::Values::from([("what".to_owned(), "朝".to_owned())]);
    let preview = request.preview(&state, values.clone()).unwrap();
    assert_eq!(events(&state), 0);
    let Step::Ready(payload) = request.resolve(&state, values).unwrap() else {
        panic!("missing")
    };
    let receipt = payload
        .write(&state, stage, |text| {
            assert_eq!(
                text,
                "[System]\n説明: 朝\n\n[User]\n世界\n\n[Assistant]\n完"
            );
            assert_eq!(text, preview.text);
            Ok(())
        })
        .unwrap();
    assert_eq!(receipt.usage, Usage::Recorded(1));
    assert_eq!(events(&state), 1);
}

#[test]
fn required_values_block_copy_and_cancel_leaves_usage_untouched() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let prompt = prompt_create(
        PromptCreate {
            title: "Greeting".into(),
            user_prompt: "{{hello}} {{name}}".into(),
            variables: Some(vec![
                variable("hello", Some("Hallo")),
                variable("name", None),
            ]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let request = saved(&state, prompt.id.clone());
    let Step::Fill(fields, _) = request.resolve(&state, Default::default()).unwrap() else {
        panic!("required input must not yield a writable clipboard payload");
    };
    assert_eq!(fields[0].name, "name");
    // A person may leave a form open indefinitely. Do not monopolize an
    // admission lease or a database connection while waiting for them.
    drop(state.begin_handoff(std::time::Duration::ZERO).unwrap());
    request.cancel();
    let values = [("name".to_owned(), "Ada".to_owned())].into();
    assert!(request.resolve(&state, values).is_err());
    assert_eq!(prompt_get(prompt.id, &state).unwrap().usage_count, 0);
}

#[test]
fn only_one_confirmed_transfer_counts_even_with_repeated_activation() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let prompt = prompt_create(
        PromptCreate {
            title: "Ordered".into(),
            user_prompt: "not the message list".into(),
            messages: Some(vec![
                message("system", "Brief"),
                message("user", "{{name}}"),
                message("assistant", "Yes"),
                message("user", "More"),
            ]),
            variables: Some(vec![variable("name", Some("Ada"))]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let history = prompt_version_list(prompt.id.clone(), &state).unwrap();
    let activate = || saved(&state, prompt.id.clone());
    let denied = ready(&activate(), &state).write(&state, stage, |_| Err(AppError::io("denied")));
    assert!(denied.is_err());
    assert_eq!(events(&state), 0);

    let request = activate();
    let first = ready(&request, &state);
    let repeated = ready(&request, &state);
    let mut clipboard = String::new();
    let result = first
        .write(&state, stage, |text| {
            clipboard = text;
            Ok(())
        })
        .unwrap();
    assert_eq!(
        clipboard,
        "[System]\nBrief\n\n[User]\nAda\n\n[Assistant]\nYes\n\n[User]\nMore"
    );
    assert_eq!(result.usage, Usage::Recorded(1));
    assert!(
        repeated
            .write(&state, stage, |_| panic!("duplicate transfer"))
            .is_err()
    );
    let next = ready(&activate(), &state)
        .write(&state, stage, |_| {
            assert!(state.begin_handoff(std::time::Duration::ZERO).is_err());
            Ok(())
        })
        .unwrap();
    assert_eq!(next.usage, Usage::Recorded(2));
    assert_eq!(events(&state), 2);
    let stored = prompt_get(prompt.id.clone(), &state).unwrap();
    assert_eq!(stored.usage_count, 2);
    assert_eq!(stored.updated_at, prompt.updated_at);
    assert_eq!(prompt_version_list(prompt.id, &state).unwrap(), history);
}

fn save(state: &AppState, title: &str, body: &str) -> String {
    prompt_create(
        PromptCreate {
            title: title.into(),
            user_prompt: body.into(),
            ..Default::default()
        },
        state,
    )
    .unwrap()
    .id
}

#[test]
fn fill_after_expansion_keeps_preview_values_and_resolves_by_saved_id() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let target = save(&state, "Original", "{{who}} {{ topic:example }}");
    let source = prompt_create(
        PromptCreate {
            title: "Letter".into(),
            system_prompt: Some("{{tone}}".into()),
            user_prompt: "@@Original@@ / {{who}}".into(),
            variables: Some(vec![
                variable("tone", Some("Direct")),
                variable("who", None),
            ]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    prompt_update(
        target.clone(),
        PromptUpdate {
            title: Some("Renamed".into()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    save(&state, "Original", "wrong target");
    let request = saved(&state, source.id.clone());
    let preview = [("who".into(), "Ada".into())].into();
    let Step::Fill(fields, mut values) = request.resolve(&state, preview).unwrap() else {
        panic!("reference introduced a missing variable");
    };
    assert_eq!(fields[0].name, "topic");
    values.insert("topic".into(), "{{who}}".into());
    let Step::Ready(payload) = request.resolve(&state, values).unwrap() else {
        panic!("all values were provided");
    };
    let mut clipboard = String::new();
    let receipt = payload
        .write(&state, stage, |text| {
            clipboard = text;
            Ok(())
        })
        .unwrap();
    assert_eq!(clipboard, "[System]\nDirect\n\n[User]\nAda {{who}} / Ada");
    assert!(receipt.warnings.is_empty());
    assert_eq!(prompt_get(target, &state).unwrap().usage_count, 0);
    assert_eq!(prompt_get(source.id, &state).unwrap().usage_count, 1);
}

#[test]
fn depth_cycles_ambiguity_and_missing_edges_stay_literal_with_warnings() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    save(&state, "D", "too deep");
    save(&state, "C", "C @@D");
    save(&state, "B", "B @@C");
    save(&state, "A", "A @@B");
    save(&state, "Twin", "first");
    save(&state, "Twin", "second");
    let loop_id = save(&state, "Loop", "before");
    let source = save(&state, "Root", "@@A@@\n@@Absent@@\n@@Twin@@\n@@Loop");
    prompt_update(
        loop_id,
        PromptUpdate {
            user_prompt: Some("@@Root@@".into()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let request = saved(&state, source);
    let mut clipboard = String::new();
    let result = ready(&request, &state)
        .write(&state, stage, |text| {
            clipboard = text;
            Ok(())
        })
        .unwrap();
    assert_eq!(clipboard, "A B C @@D\n@@Absent@@\n@@Twin@@\n@@Root@@");
    assert_eq!(result.warnings, ["depth", "missing", "ambiguous", "cycle"]);
}

#[test]
fn locked_private_draft_cannot_open_a_variable_preview_or_supply_clipboard_text() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    for body in ["synthetic text", "{{fixture}}"] {
        let request = Request::new(
            state.authorization_snapshot().unwrap(),
            Source::Draft(Box::new(PromptCreate {
                title: "Private draft".into(),
                user_prompt: body.into(),
                is_private: Some(true),
                ..Default::default()
            })),
        );
        assert!(matches!(
            request.resolve(&state, Default::default()),
            Err(error) if error.code_str() == "UNAUTHORIZED"
        ));
    }
    assert_eq!(events(&state), 0);
}

#[test]
fn private_preview_from_a_public_prompt_expires_even_if_the_saved_row_is_still_copyable() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let password = "synthetic preview fixture";
    security_set_master_password(password.into(), &state).unwrap();
    let id = save(&state, "Shared", "original");
    let draft = || {
        Request::new(
            state.authorization_snapshot().unwrap(),
            Source::Draft(Box::new(PromptCreate {
                title: "Shared".into(),
                is_private: Some(true),
                user_prompt: "{{fixture}}".into(),
                ..Default::default()
            })),
        )
    };
    let pending = draft();
    assert!(matches!(
        pending.resolve(&state, Default::default()),
        Ok(Step::Fill(..))
    ));
    security_lock(&state).unwrap();
    assert!(
        matches!(draft().resolve(&state, Default::default()), Err(error) if error.code_str() == "UNAUTHORIZED")
    );
    let public = saved(&state, id.clone());
    ready(&public, &state)
        .write(&state, stage, |value| {
            assert!(value == "original");
            Ok(())
        })
        .unwrap();
    security_unlock(password.into(), &state).unwrap();
    let input = [("fixture".to_owned(), "synthetic input".into())].into();
    assert!(
        matches!(pending.resolve(&state, input), Err(error) if error.code_str() == "UNAUTHORIZED")
    );
    assert_eq!(prompt_get(id, &state).unwrap().usage_count, 1);
}

#[test]
fn revocation_between_staging_and_transfer_fences_even_a_later_unlock() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    security_set_master_password("isolated fixture".into(), &state).unwrap();
    let private = prompt_create(
        PromptCreate {
            title: "Restricted".into(),
            user_prompt: "not for disclosure".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let source = save(&state, "Public", "@@Restricted");
    let request = saved(&state, source.clone());
    let payload = ready(&request, &state);
    let denied = payload.write(
        &state,
        |_| {
            security_lock(&state)?;
            security_unlock("isolated fixture".into(), &state)?;
            Ok(())
        },
        |_| panic!("stale transfer"),
    );
    assert!(denied.is_err());
    assert_eq!(events(&state), 0);
    security_lock(&state).unwrap();
    let locked = saved(&state, private.id);
    assert!(locked.resolve(&state, Default::default()).is_err());
    let fresh = saved(&state, source);
    let mut clipboard = String::new();
    let result = ready(&fresh, &state)
        .write(&state, stage, |text| {
            clipboard = text;
            Ok(())
        })
        .unwrap();
    assert_eq!(clipboard, "@@Restricted");
    assert_eq!(result.warnings, ["locked"]);
    assert_eq!(events(&state), 1);
}

#[test]
fn expansion_failure_stops_copy_but_an_event_failure_rolls_back_only_usage() {
    let root = tempfile::tempdir().unwrap();
    let state = AppState::new(resolve_runtime_paths(root.path()));
    let pool = create_memory_pool().unwrap();
    init_schema(&pool.get().unwrap()).unwrap();
    state.set_pool(pool.clone()).unwrap();
    state.set_ready(true);
    save(&state, "Target", "expanded");
    let source = save(&state, "Source", "@@Target");
    let request = saved(&state, source.clone());
    pool.get()
        .unwrap()
        .authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
            AuthAction::Read {
                table_name: "prompt_references",
                ..
            } => Authorization::Deny,
            _ => Authorization::Allow,
        }));
    assert!(request.resolve(&state, Default::default()).is_err());
    assert_eq!(events(&state), 0);
    pool.get()
        .unwrap()
        .authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
            AuthAction::Insert {
                table_name: "prompt_usage_events",
            } => Authorization::Deny,
            _ => Authorization::Allow,
        }));
    let mut clipboard = String::new();
    let request = saved(&state, source.clone());
    let receipt = ready(&request, &state)
        .write(&state, stage, |text| {
            clipboard = text;
            Ok(())
        })
        .unwrap();
    assert_eq!(clipboard, "expanded");
    assert_eq!(receipt.usage, Usage::Failed);
    assert_eq!(prompt_get(source, &state).unwrap().usage_count, 0);
    assert_eq!(events(&state), 0);
}

#[test]
fn user_only_draft_has_no_role_labels_or_usage_and_keeps_optional_literals() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let draft = PromptCreate {
        messages: Some(vec![
            message("user", "{{hello}}"),
            message("user", "{{optional}}"),
        ]),
        variables: Some(vec![
            variable("hello", Some("你好")),
            Variable {
                required: false,
                ..variable("optional", None)
            },
        ]),
        ..Default::default()
    };
    let request = Request::new(
        state.authorization_snapshot().unwrap(),
        Source::Draft(Box::new(draft)),
    );
    let mut clipboard = String::new();
    let receipt = ready(&request, &state)
        .write(&state, stage, |text| {
            clipboard = text;
            Ok(())
        })
        .unwrap();
    assert_eq!(clipboard, "你好\n\n{{optional}}");
    assert_eq!(receipt.usage, Usage::Draft);
    assert_eq!(events(&state), 0);
}

#[test]
fn cancellation_after_expansion_and_embedded_nulls_never_reach_the_clipboard() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let id = save(&state, "Text", "{{value}}");
    for (value, cancel) in [("partial\0lost", false), ("cancelled", true)] {
        let request = saved(&state, id.clone());
        let values = [("value".into(), value.into())].into();
        let Step::Ready(payload) = request.resolve(&state, values).unwrap() else {
            panic!("unexpected missing input");
        };
        if cancel {
            request.cancel();
        }
        let result = payload.write(&state, stage, |_| panic!("clipboard should not change"));
        assert!(result.is_err());
    }
    assert_eq!(events(&state), 0);
    assert_eq!(prompt_get(id, &state).unwrap().usage_count, 0);
}

#[test]
fn an_older_copy_timeout_cannot_clear_a_newer_warning_or_its_recorded_count() {
    use feedback::{Feedback, Outcome, Words};
    use nsh_core::element::{Runtime, create_root};
    use work::Receipt;

    let runtime = Runtime::default();
    let _entered = runtime.enter();
    let (owner, group) = create_root(Feedback::default);
    let words = Words::for_tag("en");
    let expired = group.replace("earlier".into(), Outcome::Denied);
    assert_eq!(group.caption("earlier", words), words.failed);
    let newest = group.replace(
        "later".into(),
        Outcome::Copied(Receipt {
            usage: Usage::Recorded(3),
            warnings: vec!["missing".into()],
        }),
    );
    expired();
    assert_eq!(group.caption("earlier", words), words.copy);
    assert_eq!(group.caption("later", words), words.copied);
    let warning = group.message(words).unwrap();
    assert!(warning.contains(words.success) && warning.contains(words.missing));
    newest();
    assert!(group.message(words).is_none());
    assert_eq!(group.count("later", 2), 3);
    let dismiss = group.replace(
        "later".into(),
        Outcome::Copied(Receipt {
            usage: Usage::Failed,
            warnings: Vec::new(),
        }),
    );
    let message = group.message(words).unwrap();
    assert!(message.contains(words.success) && message.contains(words.usage_failed));
    assert_eq!(group.caption("later", words), words.copied);
    assert_eq!(group.count("later", 2), 3);
    group.revoke();
    dismiss();
    assert_eq!(group.count("later", 2), 2);
    owner.dispose();
}
