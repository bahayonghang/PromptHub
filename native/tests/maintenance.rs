#[path = "../src/maintenance/work.rs"]
pub mod work;

use prompthub_core::{
    commands::{data_path::maintenance::Action, prompt::prompt_create},
    services::prompt::PromptCreate,
};
use work::{Job, Page, Section};

#[test]
fn reopened_sections_read_pending_restart_from_the_library() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let Page::Ready { backups, .. } = Job::Create.run(Section::Backup, &state, false).unwrap()
    else {
        panic!("missing backup list");
    };
    let id = backups[0].id.clone();
    prompt_create(
        PromptCreate {
            title: "Added afterwards".into(),
            user_prompt: "fixture".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let Page::Review(review) = Job::Backup(id, Action::Restore)
        .run(Section::Backup, &state, false)
        .unwrap()
    else {
        panic!("restore must ask before changing the library");
    };
    assert_eq!(review.action(), Action::Restore);
    Job::Confirm(review)
        .run(Section::Backup, &state, false)
        .unwrap();
    for section in [Section::Path, Section::Backup] {
        let Page::Ready { status, .. } = Job::Load.run(section, &state, false).unwrap() else {
            panic!("missing reopened status");
        };
        assert!(status.restart_required);
    }
}

#[test]
fn scan_does_not_hide_a_host_denial() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let Err(error) = Job::Scan.run(Section::Path, &state, false) else {
        panic!("scan must respect the desktop capability");
    };
    assert_eq!(error.code_str(), "CAPABILITY_UNAVAILABLE");
}
