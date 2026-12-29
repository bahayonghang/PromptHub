use super::*;
use prompthub_core::commands::{
    security::security_unlock,
    sync::{sync_backup_create, sync_backup_list},
};
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::oneshot;

#[derive(Clone, Default)]
pub(super) struct Submissions(Arc<AtomicUsize>);

impl Submissions {
    pub(super) fn observe(&self, panel: &Panel) {
        let submitted = self.0.clone();
        let busy = panel.maintenance_busy;
        let saving = panel.saving;
        let host = panel.host;
        effect(move || {
            if busy.get() || saving.get() || host.has_submissions() {
                submitted.fetch_add(1, Ordering::Relaxed);
            }
        });
    }

    pub(super) fn count(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

fn delayed(window: &mut Window, rx: &mpsc::Receiver<oneshot::Sender<()>>) -> oneshot::Sender<()> {
    let release = Cell::new(None);
    window.until(|_| {
        rx.try_recv().is_ok_and(|sender| {
            release.set(Some(sender));
            true
        })
    });
    release.take().unwrap()
}

fn settings(state: Arc<AppState>, context: EngineContext) -> Window {
    let mut window = Window::with_context(
        state,
        SearchQuery::default(),
        context
            .with(commands::WatchAccess)
            .with(commands::Workbench(nsh_core::element::Environment {
                os: nsh_core::platform::Os::Windows,
                idiom: nsh_core::platform::Idiom::Desktop,
                screen_reader: true,
                ..Default::default()
            })),
    );
    window.press("nav-settings");
    window
}

fn jump(window: &mut Window, query: &str, item: &str) {
    window.type_text("settings-search", query, 1);
    window.press(&format!("settings-result-{item}"));
    assert_eq!(
        window.label("nav-data-backups"),
        window.label("workbench-content")
    );
}

fn focus(window: &mut Window, name: &str) {
    let id = window.id(name);
    window
        .core
        .set_states(id, nsh_core::tailwind::state::FOCUSED);
    window
        .core
        .component_event(id, EventKind::Focus, &EventPayload::None);
    window.focus = Some(id);
    window.render();
}

#[test]
fn late_backup_search_cannot_take_focus_from_the_provider() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (release, gate) = tokio::sync::watch::channel(false);
    let mut window = settings(
        state.state.clone(),
        EngineContext::default().with(crate::maintenance::HoldBackupList(gate)),
    );
    jump(&mut window, "Create backup", "create");
    assert!(window.find("backup-create").is_none());
    focus(&mut window, "remote-endpoint");
    release.send(true).unwrap();
    window.until(|w| w.find("backup-create").is_some());
    assert_eq!(window.focus, Some(window.id("remote-endpoint")));

    for move_focus in [false, true] {
        focus(&mut window, "backup-create");
        window.command("mod+k");
        release.send(false).unwrap();
        window.command("escape");
        assert!(window.find("backup-create").is_none());
        assert_ne!(window.focus, Some(window.id("nav-commands")));
        let expected = if move_focus {
            focus(&mut window, "remote-endpoint");
            "remote-endpoint"
        } else {
            "backup-create"
        };
        release.send(true).unwrap();
        window.until(|w| w.find("backup-create").is_some());
        assert_eq!(window.focus, Some(window.id(expected)));
    }
    assert!(sync_backup_list(&state).unwrap().is_empty());
}

#[test]
fn commands_restore_provider_and_maintenance_controls_without_running_them() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let before = settings_get(&state).unwrap();
    let submissions = Submissions::default();
    let mut window = settings(
        state.state.clone(),
        EngineContext::default().with(submissions.clone()),
    );
    window.press("nav-data-backups");
    for name in [
        "remote-endpoint",
        "remote-s3",
        "remote-test",
        "remote-save",
        "bundle-choose",
        "zip-export",
        "backup-create",
        "path-destination",
        "path-preview",
    ] {
        window.until(|w| w.find(name).is_some());
        focus(&mut window, name);
        window.command("mod+k");
        assert_eq!(window.focus, Some(window.id("commands-input")));
        window.command("escape");
        window.until(|w| w.find(name).is_some());
        assert_eq!(window.focus, Some(window.id(name)), "{name}");
        assert!(window.find("remote-username").is_some());
        assert!(window.find("maintenance-confirmation").is_none());
        assert_eq!(window.text[&window.id("remote-status")], "");
    }
    window.press("remote-s3");
    for name in ["remote-bucket", "remote-endpoint", "remote-secretkey"] {
        focus(&mut window, name);
        window.command("mod+k");
        window.command("escape");
        assert_eq!(window.focus, Some(window.id(name)), "{name}");
        assert!(window.find("remote-username").is_none());
    }
    assert_eq!(submissions.count(), 0);
    assert_eq!(settings_get(&state).unwrap(), before);
    assert!(sync_backup_list(&state).unwrap().is_empty());
    assert!(!state.config_path.exists());
}

#[test]
fn nested_search_reveals_without_selecting_a_provider_or_activating_a_control() {
    for tag in prompthub_native::locale::LANGUAGES {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let before = settings_get(&state).unwrap().sync;
        let submissions = Submissions::default();
        let mut window = settings(
            state.state.clone(),
            EngineContext::default().with(tag).with(submissions.clone()),
        );
        let provider = crate::transfer::TransferText::for_tag(tag);
        let maintenance = crate::maintenance::Words::for_tag(tag);
        jump(&mut window, provider.bucket, "bucket");
        assert_eq!(window.focus, Some(window.id("settings-prerequisite")));
        assert!(window.label("settings-prerequisite").contains("S3"));
        assert!(window.find("remote-username").is_some());
        assert!(window.find("remote-bucket").is_none());
        jump(&mut window, maintenance.restore, "restore");
        window.until(|w| w.find("settings-prerequisite").is_some());
        assert!(
            window
                .label("settings-prerequisite")
                .contains(maintenance.empty)
        );
        jump(&mut window, maintenance.preview, "preview");
        window.until(|w| w.focus == w.find("path-preview") && w.focus.is_some());
        assert!(window.find("maintenance-confirmation").is_none());
        window.press("remote-s3");
        jump(&mut window, provider.bucket, "bucket");
        let bucket = window.id("remote-bucket");
        assert_eq!(window.focus, Some(bucket));
        window.type_text("remote-bucket", "draft-bucket", 1);
        window.type_text("path-destination", "draft-path", 1);
        let path = window.id("path-destination");
        for width in [1600., 800., 1600.] {
            window.core.set_viewport(size(px(width), px(600.)));
            window.render();
            let measure = |name| window.core.measure(window.id(name)).unwrap();
            for (left, right) in [
                ("data-portable", "data-zip"),
                ("data-remote", "data-backups"),
            ] {
                let (a, b) = (measure(left), measure(right));
                if width == 1600. {
                    assert_eq!(a.page.y, b.page.y);
                    assert!(a.page.x + a.frame.size.width < b.page.x);
                } else {
                    assert_eq!(a.page.x, b.page.x);
                    assert!(a.page.y + a.frame.size.height < b.page.y);
                }
            }
            assert_eq!(window.id("remote-bucket"), bucket);
            assert_eq!(window.id("path-destination"), path);
            assert_eq!(window.focus, Some(bucket));
        }
        window.type_text("settings-search", "draft-bucket", 2);
        assert!(window.find("settings-empty").is_some());
        assert_eq!(submissions.count(), 0);
        assert_eq!(settings_get(&state).unwrap().sync, before);
        assert_eq!(std::fs::read_dir(&state.paths.backup).unwrap().count(), 0);
        assert!(!state.config_path.exists());
    }
}

#[test]
fn competing_previews_keep_the_first_target_guard_and_focus_until_dismissed() {
    for path_first in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let pass = "synthetic test password";
        security_set_master_password(pass.into(), &state).unwrap();
        let id = sync_backup_create(&state).unwrap().id;
        let prompt = seed(&state, 1).pop().unwrap();
        let target = root.path().join("new-library");
        let (tx, rx) = mpsc::channel();
        let submissions = Submissions::default();
        let (theme, reading) = tokio::sync::watch::channel(Reading::default());
        let mut window = settings(
            state.state.clone(),
            EngineContext::default()
                .with(crate::maintenance::HoldPreview(tx))
                .with(submissions.clone())
                .with(reading),
        );
        for disposition in ["covered", "dismissed", "navigate", "reauthorize"] {
            window.press("nav-data-backups");
            window.until(|w| w.find("path-preview").is_some() && w.find("backup-create").is_some());
            window.type_text("path-destination", target.to_str().unwrap(), 1);
            jump(&mut window, "Restore backup", "restore");
            let backup_opener = window.focus.unwrap();
            let restore = format!("Restore backup: {id}");
            assert_eq!(
                window.nodes[&backup_opener].accessibility.label.as_deref(),
                Some(restore.as_str())
            );
            press_label(&mut window, &restore);
            let backup = delayed(&mut window, &rx);
            let path_opener = window.id("path-preview");
            window.press("path-preview");
            let path = delayed(&mut window, &rx);
            let (first, last, opener, caption, suffix) = if path_first {
                (path, backup, path_opener, "Copy and switch:", "new-library")
            } else {
                (backup, path, backup_opener, "Restore backup:", id.as_str())
            };
            first.send(()).unwrap();
            window.until(|w| w.find("maintenance-apply").is_some());
            let confirm = window.id("maintenance-apply");
            let cancel = window.id("maintenance-cancel");
            let label = window.label("maintenance-apply").to_owned();
            assert!(
                label.starts_with(caption) && label.ends_with(suffix),
                "{label}"
            );
            assert_eq!(window.label("maintenance-confirmation"), label);
            assert_eq!(window.focus, Some(cancel));
            if disposition == "covered" {
                let input = window.id("path-destination");
                let dialog = window.id("maintenance-confirmation");
                let old = window.core.measure(dialog).unwrap().frame.size.width;
                theme.send_replace(Reading {
                    percent: 150,
                    contrast: true,
                });
                window.until(|w| w.core.measure(dialog).unwrap().frame.size.width > old);
                window.core.set_viewport(size(px(800.), px(600.)));
                window.render();
                assert_eq!(window.id("path-destination"), input);
                window.press("backup-create");
                window.press("path-preview");
                last.send(()).unwrap();
                window.until(|w| !w.text.values().any(|s| s == "Working…"));
                assert_eq!(window.id("maintenance-apply"), confirm);
                assert_eq!(window.label("maintenance-apply"), label);
                assert_eq!(window.focus, Some(cancel));
                assert_eq!(window.titles("maintenance-confirm").len(), 1);
                window.command("escape");
                assert_eq!(window.focus, Some(opener));
            } else if disposition == "reauthorize" {
                security_lock(&state).unwrap();
                security_unlock(pass.into(), &state).unwrap();
                last.send(()).unwrap();
                window.until(|w| {
                    w.find("maintenance-confirmation").is_none()
                        && !w.text.values().any(|s| s == "Working…")
                });
                assert_eq!(window.focus, Some(opener));
            } else {
                window.press("maintenance-cancel");
                assert_eq!(window.focus, Some(opener));
                if disposition == "navigate" {
                    window.press("nav-security");
                    assert_eq!(window.label("workbench-content"), "Security");
                    assert!(window.find("path-preview").is_none());
                    window.press("nav-data-backups");
                    assert_eq!(window.label("workbench-content"), "Data & Backups");
                }
                let focus = window.focus;
                if !last.is_closed() {
                    last.send(()).unwrap();
                }
                if disposition == "navigate" {
                    // NSH culls the final group on a fresh, enlarged page.
                    let group = window.core.measure(window.id("data-directory")).unwrap();
                    let detail = window.core.measure(window.id("settings-detail")).unwrap();
                    window.scroll_to("settings-scroll", (group.page.y - detail.page.y).0 - 240.);
                }
                window.until(|w| {
                    w.find("backup-create").is_some()
                        && w.find("path-preview").is_some()
                        && !w.text.values().any(|s| s == "Working…")
                });
                assert_eq!(window.focus, focus);
            }
            assert!(
                window.find("maintenance-confirmation").is_none(),
                "{disposition}"
            );
            window
                .core
                .component_event(confirm, EventKind::Press, &EventPayload::None);
            window.render();
            window.command("mod+f");
            assert_eq!(window.focus, Some(window.id("settings-search")));
            assert_eq!(submissions.count(), 0);
            assert!(!target.exists() && !state.config_path.exists());
            assert_eq!(
                state.access_phase(),
                prompthub_core::state::AccessPhase::Running
            );
            let backups = sync_backup_list(&state).unwrap();
            assert_eq!(backups.len(), 1);
            assert_eq!(backups[0].id, id);
            let page = fetch_page(SearchQuery::default(), &state).unwrap();
            assert_eq!(page.total, 1);
            assert_eq!(page.items[0].id, prompt);
        }
    }
}

#[test]
fn locked_credentials_and_search_cannot_save_connect_or_expose_draft_values() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let password = "synthetic test password";
    security_set_master_password(password.into(), &state).unwrap();
    security_lock(&state).unwrap();
    let access = state.authorization_snapshot().unwrap();
    let before = settings_get(&state).unwrap();
    let submissions = Submissions::default();
    let mut window = settings(
        state.state.clone(),
        EngineContext::default().with(submissions.clone()),
    );
    jump(&mut window, "Test connection", "test");
    assert_eq!(window.focus, Some(window.id("remote-test")));
    assert_eq!(window.text[&window.id("remote-status")], "");
    window.press("remote-test");
    window.until(|w| w.text[&w.id("remote-status")].contains("required credentials"));
    window.type_text("remote-endpoint", "https://example.invalid/dav", 1);
    window.type_text("remote-username", "synthetic-account", 1);
    window.type_text("remote-secret", "synthetic-secret", 1);
    for query in ["example.invalid", "synthetic-account", "synthetic-secret"] {
        window.type_text("settings-search", query, 1);
        assert!(window.find("settings-empty").is_some());
        assert!(window.nodes.values().all(|p| {
            p.accessibility
                .label
                .as_deref()
                .is_none_or(|label| !label.contains(query))
        }));
    }
    jump(&mut window, "Save settings", "save");
    assert_eq!(window.focus, Some(window.id("settings-prerequisite")));
    assert!(window.label("settings-prerequisite").contains("Unlock"));
    window.press("remote-save");
    window.until(|w| w.text[&w.id("remote-status")].contains("Unlock"));
    assert_eq!(submissions.count(), 0);
    assert_eq!(state.authorization_snapshot().unwrap(), access);
    assert_eq!(settings_get(&state).unwrap(), before);
    window.press("remote-s3");
    jump(&mut window, "Username", "username");
    assert!(window.label("settings-prerequisite").contains("WebDAV"));
    assert!(window.find("remote-secretkey").is_some());
    assert!(window.find("remote-secret").is_none());
    security_unlock(password.into(), &state).unwrap();
    window.until(|w| w.find("settings-prerequisite").is_none());
    window.press("remote-webdav");
    assert_eq!(window.text[&window.id("remote-secret")], "");
    assert_eq!(
        window.text[&window.id("remote-username")],
        "synthetic-account"
    );
    assert_eq!(window.text[&window.id("remote-status")], "");
}

#[test]
fn directory_error_and_overwrite_cancellation_keep_both_libraries_and_drafts() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = sync_backup_create(&state).unwrap().id;
    let target = root.path().join("another-directory-".repeat(6));
    let other = startup::open(&target).unwrap();
    let original = seed(&other, 1).pop().unwrap();
    let path = other.paths.data.clone();
    drop(other);
    let submissions = Submissions::default();
    let mut window = settings(
        state.state.clone(),
        EngineContext::default().with(submissions.clone()),
    );
    window.press("nav-data-backups");
    window.until(|w| w.find("path-preview").is_some() && w.find("backup-create").is_some());
    window.type_text("path-destination", "relative", 1);
    window.press("path-preview");
    window.until(|w| w.text.values().any(|s| s.contains("Check the path")));
    assert!(window.find("maintenance-confirmation").is_none());
    assert!(window.find("backup-create").is_some());
    window.type_text("path-destination", path.to_str().unwrap(), 2);
    window.press("path-preview");
    window.until(|w| w.find("path-review-overwrite").is_some());
    assert!(
        window
            .label("maintenance-apply")
            .starts_with("Use existing library:")
    );
    let switch = window.id("maintenance-apply");
    window.press("path-review-overwrite");
    window.until(|w| w.find("maintenance-apply").is_some());
    assert!(
        window
            .label("maintenance-apply")
            .starts_with("Overwrite destination:")
    );
    assert!(
        window
            .label("maintenance-apply")
            .ends_with(path.to_str().unwrap().trim_start_matches(r"\\?\"))
    );
    assert_eq!(window.focus, Some(window.id("maintenance-cancel")));
    window
        .core
        .component_event(switch, EventKind::Press, &EventPayload::None);
    window.command("escape");
    assert_eq!(window.focus, Some(window.id("path-preview")));
    jump(&mut window, "Delete backup", "delete");
    let opener = window.focus;
    press_label(&mut window, &format!("Delete backup: {id}"));
    window.until(|w| w.find("maintenance-apply").is_some());
    assert!(window.label("maintenance-apply").ends_with(&id));
    assert!(
        window
            .label("maintenance-apply")
            .starts_with("Delete backup:")
    );
    window.command("escape");
    assert_eq!(window.focus, opener);
    assert_eq!(submissions.count(), 0);
    assert!(!state.config_path.exists());
    assert_eq!(sync_backup_list(&state).unwrap()[0].id, id);
    let other = startup::open(&target).unwrap();
    let page = fetch_page(SearchQuery::default(), &other).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].id, original);
}

#[test]
fn accepted_migration_drains_after_navigation_and_reopens_all_groups_read_only() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let target = root.path().join("moved");
    let submissions = Submissions::default();
    let mut window = settings(
        state.state.clone(),
        EngineContext::default().with(submissions.clone()),
    );
    window.press("nav-data-backups");
    window.until(|w| w.find("path-preview").is_some());
    window.type_text("path-destination", target.to_str().unwrap(), 1);
    window.press("path-preview");
    window.until(|w| w.find("maintenance-apply").is_some());
    let read = state.admit(false).unwrap();
    window.press("maintenance-apply");
    window.press("nav-appearance");
    window.press("nav-data-backups");
    assert!(!state.config_path.exists());
    assert!(window.find("maintenance-confirmation").is_none());
    drop(read);
    window.until(|w| {
        w.text
            .values()
            .filter(|s| s.contains("Read-only until"))
            .count()
            == 2
    });
    assert_eq!(submissions.count(), 1);
    assert!(target.join("prompthub.db").is_file());
    assert_eq!(
        state.access_phase(),
        prompthub_core::state::AccessPhase::PendingRestart
    );
    assert!(window.find("backup-create").is_none() && window.find("path-preview").is_none());
    for id in [
        "bundle-export",
        "bundle-choose",
        "remote-save",
        "zip-export",
    ] {
        assert!(
            window.nodes[&window.id(id)].accessibility.state.disabled,
            "{id}"
        );
    }
    jump(&mut window, "Create backup", "create");
    assert!(
        window
            .label("settings-prerequisite")
            .contains("Read-only until")
    );
    jump(&mut window, "Save settings", "save");
    assert!(
        window
            .label("settings-prerequisite")
            .contains("Read-only until")
    );
    assert!(sync_backup_list(&state).unwrap().is_empty());
}
