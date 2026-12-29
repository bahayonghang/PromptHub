use super::*;
use nsh_core::{
    ROOT_ID,
    file_dialog::{FileRequest, OpenDialogKind},
};
use prompthub_core::commands::{
    portable::{prepare_bundle, prompt_bundle_export},
    sync::sync_backup_list,
};
use std::path::PathBuf;

fn data_backups(state: Arc<AppState>) -> Window {
    let context =
        EngineContext::default().with(commands::Workbench(nsh_core::element::Environment {
            os: nsh_core::platform::Os::Windows,
            idiom: nsh_core::platform::Idiom::Desktop,
            file_requests: true,
            screen_reader: true,
            ..Default::default()
        }));
    let mut window = Window::with_context(state, SearchQuery::default(), context);
    window.press("nav-settings");
    window.press("nav-data-backups");
    window
}

#[test]
fn delayed_auto_save_keeps_the_result_and_retry_on_the_destination() {
    use prompthub_core::commands::settings::settings_get;

    for destination in ["Same page", "Appearance", "Search", "Back to library"] {
        for fail in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let desktop = startup::open(root.path()).unwrap();
            let original = settings_get(&desktop).unwrap().auto_save;
            let mut window = Window::with_context(
                desktop.state.clone(),
                SearchQuery::default(),
                EngineContext::default().with(commands::Workbench(
                    nsh_core::element::Environment {
                        os: nsh_core::platform::Os::Windows,
                        idiom: nsh_core::platform::Idiom::Desktop,
                        screen_reader: true,
                        ..Default::default()
                    },
                )),
            );
            window.press("nav-settings");
            // Withhold every connection until focus or the destination has changed.
            let pool = desktop.pool.lock().unwrap().clone().unwrap();
            let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
            let db = held.pop().unwrap();
            db.execute_batch(
                "CREATE TEMP TABLE writes(n INTEGER);
                 CREATE TEMP TRIGGER count_save AFTER INSERT ON settings
                 BEGIN INSERT INTO writes VALUES(1); END;",
            )
            .unwrap();
            if fail {
                db.execute_batch(
                    "CREATE TEMP TRIGGER deny_save BEFORE INSERT ON settings
                     BEGIN SELECT RAISE(ABORT, 'write failed'); END;",
                )
                .unwrap();
            }
            press_label(&mut window, "Auto-save");
            let shows = |w: &Window, text: &str| w.text.values().any(|v| v == text);
            assert!(shows(&window, "Saving…"));
            if destination == "Same page" {
                let target = window.id("nav-data-backups");
                window
                    .core
                    .set_states(target, nsh_core::tailwind::state::FOCUSED);
                window
                    .core
                    .component_event(target, EventKind::Focus, &EventPayload::None);
                window.render();
            } else if destination == "Search" {
                window.type_text("settings-search", "Zoom for this window", 1);
                window.press("settings-result-zoom");
                assert!(
                    window.nodes[&window.focus.unwrap()]
                        .accessibility
                        .label
                        .as_deref()
                        .unwrap()
                        .starts_with("Zoom for this window:")
                );
            } else {
                press_label(&mut window, destination);
            }
            let focus = window.focus;
            assert!(shows(&window, "Saving…") && shows(&window, "Auto-save"));
            drop(db);
            if fail {
                window.until(|w| shows(w, "Change not saved. Previous setting still applies."));
                assert!(shows(&window, "Auto-save") && !shows(&window, "Saved"));
                assert_eq!(window.focus, focus);
                assert_eq!(settings_get(&desktop).unwrap().auto_save, original);
                pool.get()
                    .unwrap()
                    .execute_batch("DROP TRIGGER deny_save")
                    .unwrap();
                press_label(&mut window, "Retry saving this preference");
            }
            window.until(|w| shows(w, "Saved"));
            assert_eq!(window.focus, focus);
            let count: i64 = pool
                .get()
                .unwrap()
                .query_row("SELECT count(*) FROM writes", [], |row| row.get(0))
                .unwrap();
            assert_eq!(count, 1);
            drop(held);
            drop(pool);
            drop(window);
            drop(desktop);
            let reopened = startup::open(root.path()).unwrap();
            assert_eq!(settings_get(&reopened).unwrap().auto_save, !original);
        }
    }
}

fn pick(window: &mut Window, paths: Vec<PathBuf>) {
    // Answer the actual platform request without opening a system dialog.
    assert!(window.core.component_event(
        window.id("bundle-choose"),
        EventKind::Press,
        &EventPayload::None
    ));
    let request = window
        .core
        .commit()
        .unwrap()
        .items
        .into_iter()
        .find_map(|item| {
            if let MountItem::Command {
                command: Command::FileRequest { id, request },
                ..
            } = item
            {
                return Some((id, *request));
            }
            None
        });
    let Some((id, FileRequest::OpenDialog(dialog))) = request else {
        panic!("expected file picker")
    };
    assert_eq!(dialog.kind, OpenDialogKind::Files);
    assert!(!dialog.multiple);
    assert_eq!(dialog.filters[0].extensions, ["prompthub"]);
    assert!(window.core.component_event(
        ROOT_ID,
        EventKind::FileRequest,
        &EventPayload::file_answer(id, paths)
    ));
    window.render();
}

#[test]
fn picking_and_cancelling_never_writes_until_confirmed_then_refreshes_the_library() {
    let source = tempfile::tempdir().unwrap();
    let source = startup::open(source.path()).unwrap();
    seed(&source, 1);
    let out = prompt_bundle_export(None, &source).unwrap();
    let path = source.paths.backup.join("迁移 テスト.prompthub");
    std::fs::rename(out.file_path, &path).unwrap();
    let root = tempfile::tempdir().unwrap();
    let target = startup::open(root.path()).unwrap();
    let mut window = data_backups(target.state.clone());

    pick(&mut window, vec![]);
    window.until(|w| w.text.values().any(|s| s.contains("Import cancelled")));
    assert!(window.find("bundle-confirm").is_none());

    pick(&mut window, vec![path.clone()]);
    window.until(|w| w.find("bundle-confirm").is_some());
    let preview = &window.text[&window.id("bundle-status")];
    for field in [
        "迁移 テスト.prompthub",
        "v2",
        "Prompts: 1",
        "Folders: 0",
        "Media files: 0",
        "Revisions: 1",
        "Private prompts: 0",
        "Private revisions: 0",
        "Custom types: 0",
        "New types: 0",
        "Type conflicts: 0",
        "New prompts: 1",
        "Prompt conflicts: 0",
    ] {
        assert!(preview.contains(field), "preview missing {field}");
    }
    window.press("bundle-duplicate");
    window.press("bundle-cancel");
    assert!(window.find("bundle-confirm").is_none());
    assert_eq!(
        fetch_page(SearchQuery::default(), &target).unwrap().total,
        0
    );
    assert!(sync_backup_list(&target).unwrap().is_empty());

    pick(&mut window, vec![path]);
    window.until(|w| w.find("bundle-confirm").is_some());
    window.press("bundle-skip");
    window.press("bundle-confirm");
    window.until(|w| w.text.values().any(|s| s.contains("Added: 1")));
    let backups = sync_backup_list(&target).unwrap();
    assert_eq!(backups.len(), 1);
    assert!(window.text[&window.id("bundle-status")].contains(&backups[0].id));
    press_label(&mut window, "Back to library");
    window.until(|w| w.titles("prompt-row-").len() == 1);
}

#[test]
fn conflict_search_requires_a_preview_and_never_selects_or_applies_the_policy() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    seed(&state, 1);
    let file = prompt_bundle_export(None, &state).unwrap().file_path;
    let submissions = data::Submissions::default();
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery::default(),
        EngineContext::default()
            .with(submissions.clone())
            .with(commands::Workbench(nsh_core::element::Environment {
                os: nsh_core::platform::Os::Windows,
                idiom: nsh_core::platform::Idiom::Desktop,
                file_requests: true,
                screen_reader: true,
                ..Default::default()
            })),
    );
    window.press("nav-settings");
    window.type_text("settings-search", "Previous versions stay", 1);
    window.press("settings-result-importpolicy");
    assert_eq!(window.focus, Some(window.id("settings-prerequisite")));
    assert!(window.label("settings-prerequisite").contains(".prompthub"));
    window.until(|w| w.find("backup-create").is_some());
    pick(&mut window, vec![file.into()]);
    window.until(|w| w.find("bundle-confirm").is_some());
    window.type_text("settings-search", "Previous versions stay", 2);
    window.press("settings-result-importpolicy");
    assert_eq!(window.focus, Some(window.id("bundle-replace")));
    assert_eq!(window.label("bundle-confirm"), "Confirm import: Skip");
    window.press("backup-create");
    window.press("bundle-cancel");
    assert_eq!(window.focus, Some(window.id("bundle-choose")));
    assert_eq!(submissions.count(), 0);
    assert!(sync_backup_list(&state).unwrap().is_empty());
    assert_eq!(fetch_page(SearchQuery::default(), &state).unwrap().total, 1);
}

#[test]
fn confirmation_names_the_selected_policy_and_keeps_the_replaced_prompt_history() {
    use prompthub_core::commands::version::prompt_version_list;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let original = seed(&state, 1).pop().unwrap();
    let file = prompt_bundle_export(None, &state).unwrap().file_path;
    let mut window = data_backups(state.state.clone());
    for (id, policy, outcome, versions, total) in [
        ("bundle-skip", "Skip", "Skipped: 1", 1, 1),
        ("bundle-replace", "Replace", "Replaced: 1", 2, 1),
        ("bundle-duplicate", "Duplicate", "Added: 1", 2, 2),
    ] {
        pick(&mut window, vec![PathBuf::from(&file)]);
        window.until(|w| w.find("bundle-confirm").is_some());
        assert!(window.text[&window.id("bundle-status")].contains("Prompt conflicts: 1"));
        window.press(id);
        assert_eq!(
            window.label("bundle-confirm"),
            format!("Confirm import: {policy}")
        );
        assert_eq!(
            window.nodes[&window.id(id)].accessibility.state.pressed,
            Some(Checked::True)
        );
        window.press("bundle-confirm");
        window.until(|w| w.text[&w.id("bundle-status")].contains(outcome));
        assert_eq!(
            prompt_version_list(original.clone(), &state).unwrap().len(),
            versions
        );
        assert_eq!(
            fetch_page(SearchQuery::default(), &state).unwrap().total,
            total
        );
    }
}

#[test]
fn unsafe_previews_offer_a_safe_retry_without_private_data_or_a_write_action() {
    use prompthub_core::{
        commands::prompt_type::prompt_type_create, services::prompt_type::PromptTypeCreate,
    };
    let source_dir = tempfile::tempdir().unwrap();
    let source = startup::open(source_dir.path()).unwrap();
    security_set_master_password("synthetic file passphrase".into(), &source).unwrap();
    let kind = prompt_type_create(
        PromptTypeCreate {
            name: "Story".into(),
            base_kind: "image".into(),
        },
        &source,
    )
    .unwrap();
    prompt_create(
        PromptCreate {
            title: "Private fixture title".into(),
            user_prompt: "Private fixture body".into(),
            prompt_type: Some("image".into()),
            type_definition_id: Some(kind.id),
            is_private: Some(true),
            ..Default::default()
        },
        &source,
    )
    .unwrap();
    let file = PathBuf::from(prompt_bundle_export(None, &source).unwrap().file_path);

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = data_backups(state.state.clone());
    pick(
        &mut window,
        vec![root.path().join("sensitive-missing.prompthub")],
    );
    window.until(|w| w.text.values().any(|s| s.contains("Cannot preview")));
    assert!(window.find("bundle-confirm").is_none());
    assert!(
        window
            .text
            .values()
            .all(|s| !s.contains("sensitive-missing"))
    );
    assert_eq!(window.focus, Some(window.id("bundle-choose")));

    pick(&mut window, vec![file.clone()]);
    window.until(|w| w.find("bundle-cancel").is_some());
    assert!(window.text.values().any(|s| s.contains("original key")));
    let summary = &window.text[&window.id("bundle-status")];
    for count in ["Private prompts: 1", "Private revisions: 1", "New types: 1"] {
        assert!(summary.contains(count));
    }
    assert!(window.find("bundle-confirm").is_none());
    assert_eq!(window.focus, Some(window.id("bundle-cancel")));
    window.key("bundle-review", "Escape");
    assert!(window.find("bundle-cancel").is_none());
    assert_eq!(window.focus, Some(window.id("bundle-choose")));

    prompt_type_create(
        PromptTypeCreate {
            name: "story".into(),
            base_kind: "text".into(),
        },
        &state,
    )
    .unwrap();
    pick(&mut window, vec![file]);
    window.until(|w| w.find("bundle-cancel").is_some());
    assert!(window.text[&window.id("bundle-status")].contains("Type conflicts: 1"));
    assert!(window.text.values().any(|s| s.contains("different format")));
    assert!(window.find("bundle-confirm").is_none());
    assert!(
        window
            .text
            .values()
            .all(|s| !s.contains("Private fixture") && !s.contains("ENC::"))
    );
    assert!(sync_backup_list(&state).unwrap().is_empty());
    assert_eq!(fetch_page(SearchQuery::default(), &state).unwrap().total, 0);
}

#[test]
fn export_saves_a_portable_library_in_the_backup_folder_and_reports_its_location() {
    let root = tempfile::tempdir().unwrap();
    let desktop = startup::open(root.path()).unwrap();
    seed(&desktop, 2);
    let mut window = data_backups(desktop.state.clone());
    window.press("bundle-export");
    window.until(|w| {
        w.text
            .values()
            .any(|s| s.contains(".prompthub") && s.contains("Prompts: 2"))
    });
    let path = std::fs::read_dir(&desktop.paths.backup)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|p| p.extension().is_some_and(|ext| ext == "prompthub"))
        .unwrap();
    let path = path.to_str().unwrap();
    assert!(
        window
            .text
            .values()
            .any(|s| s.contains(path) && s.contains("Revisions: 2"))
    );
    let preview = prepare_bundle(path.into(), &desktop).unwrap().preview;
    assert_eq!((preview.format_version, preview.prompts), (2, 2));
}
