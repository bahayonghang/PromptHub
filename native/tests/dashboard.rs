use prompthub_core::{
    commands::{
        dashboard::dashboard_stats,
        prompt::{prompt_delete_permanent_at, prompt_trash_at},
    },
    services::{dashboard, prompt},
};
use rusqlite::{
    Connection,
    hooks::{AuthAction, AuthContext, Authorization},
};

#[test]
fn a_copy_between_sections_never_tears_the_report_and_deletion_removes_its_event() {
    let root = tempfile::tempdir().unwrap();
    let state = prompthub_native::startup::open(root.path()).unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let reader = pool.get().unwrap();
    let writer = Connection::open(reader.path().unwrap()).unwrap();
    let id = prompt::create(
        &reader,
        prompt::PromptCreate {
            title: "Imported".into(),
            user_prompt: "Synthetic".into(),
            usage_count: Some(30),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    let mut copy = Some(id.clone());
    // Race a real second connection against the first event query, after totals.
    reader.authorizer(Some(move |ctx: AuthContext<'_>| {
        if matches!(
            ctx.action,
            AuthAction::Read {
                table_name: "prompt_usage_events",
                ..
            }
        ) && let Some(id) = copy.take()
        {
            prompt::increment_usage(&writer, &id).unwrap();
        }
        Authorization::Allow
    }));
    let before = dashboard::stats(&reader).unwrap();
    assert_eq!(before.totals.total_usage, 30);
    assert_eq!(before.usage_top[0].recent_daily, [0; 7]);
    assert!(before.usage_trend.iter().all(|point| point.count == 0));
    drop(reader);
    let after = dashboard_stats(&state).unwrap();
    assert_eq!(after.totals.total_usage, 31);
    assert_eq!(
        after.usage_trend.iter().map(|day| day.count).sum::<u64>(),
        1
    );
    assert_eq!(after.usage_top[0].recent_daily.iter().sum::<u64>(), 1);
    let access = state.authorization_snapshot().unwrap();
    prompt_trash_at(id.clone(), access, &state).unwrap();
    let trashed = dashboard_stats(&state).unwrap();
    assert_eq!(trashed.totals.prompts, 0);
    assert!(trashed.usage_trend.iter().all(|day| day.count == 0));
    prompt_delete_permanent_at(id, access, &state).unwrap();
    let deleted = dashboard_stats(&state).unwrap();
    assert_eq!(deleted.totals.prompts, 0);
    assert!(deleted.usage_trend.iter().all(|day| day.count == 0));
}
