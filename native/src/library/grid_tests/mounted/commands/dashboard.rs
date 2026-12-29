use super::*;

#[test]
fn recorded_days_lifetime_totals_and_revisions_have_distinct_scopes() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let prompt = prompt_create(
        PromptCreate {
            title: "Midnight".into(),
            user_prompt: "Synthetic".into(),
            usage_count: Some(9_876_543_210),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let db = pool.get().unwrap();
    // Use SQLite's local calendar independently of the Rust bucketing and formatting code.
    let (midnight, before, after, start, end): (i64, String, String, String, String) = db
        .query_row(
            "SELECT unixepoch('now', 'localtime', 'start of day', '-2 days', 'utc') * 1000,
                    date('now', 'localtime', '-3 days'), date('now', 'localtime', '-2 days'),
                    date('now', 'localtime', '-29 days'), date('now', 'localtime')",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .unwrap();
    db.execute(
        "INSERT INTO prompt_usage_events (id, prompt_id, used_at)
         VALUES ('before', ?1, ?2 - 1), ('at', ?1, ?2), ('after', ?1, ?2 + 1)",
        (&prompt.id, midnight),
    )
    .unwrap();
    db.execute(
        "UPDATE prompt_versions SET created_at = ?1 - 1 WHERE prompt_id = ?2",
        (midnight, &prompt.id),
    )
    .unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-dashboard");
    window.until(|w| w.find("dashboard-leaders").is_some());
    assert_eq!(window.label("dashboard-uses"), "Lifetime uses: 9876543210");
    assert_eq!(window.label("dashboard-favorites"), "Favorites: 0");
    assert_eq!(window.label("dashboard-versions"), "Versions: 1");
    assert_eq!(
        window.label("dashboard-period"),
        format!("Recorded uses in 30 days: 3 · {start} – {end}")
    );
    let range = format!("{start} – {end}");
    assert!(window.text.values().any(|s| s == &range));
    let leader = window.label("dashboard-leader-0");
    assert!(leader.contains("Midnight · Text · Lifetime uses: 9876543210"));
    assert!(leader.contains(&format!("{before}: 1 · {after}: 2")));

    window.key("dashboard-leaders", "ArrowRight");
    let trend = window.id("dashboard-trend");
    assert_eq!(window.focus, Some(trend));
    assert!(window.nodes[&trend].accessibility.state.selected);
    for (date, count) in [(&before, 1), (&after, 2), (&end, 0)] {
        assert_eq!(
            window.label(&format!("dashboard-day-{date}")),
            format!("{date} · Daily usage: {count}")
        );
    }
    window
        .core
        .set_states(trend, nsh_core::tailwind::state::FOCUSED);
    window.render();
    window.command("mod+k");
    window.command("escape");
    window.until(|w| {
        w.find("dashboard-trend")
            .is_some_and(|id| w.focus == Some(id))
    });
    assert!(
        window.nodes[&window.id("dashboard-trend")]
            .accessibility
            .state
            .selected
    );
    window.key("dashboard-trend", "End");
    assert_eq!(window.focus, Some(window.id("dashboard-edits")));
    assert_eq!(
        window.label("dashboard-edit-0"),
        format!("Midnight: {before} · Created")
    );
}

#[test]
fn empty_loading_and_failed_reads_never_look_like_zero_activity() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-dashboard");
    window.until(|w| w.find("dashboard-refresh").is_some());
    assert!(window.text.values().any(|s| s == "No prompts yet"));
    assert!(window.find("dashboard-period").is_none());
    assert!(window.find("dashboard-prompts").is_none());

    add(&state, "First prompt");
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    window.press("dashboard-refresh");
    assert!(window.text.values().any(|s| s == "Loading activity…"));
    assert!(window.find("dashboard-period").is_none());
    // Shadow just the event table on the worker's connection to force an actual read error.
    let db = held.pop().unwrap();
    db.execute_batch("CREATE TEMP TABLE prompt_usage_events (broken INTEGER)")
        .unwrap();
    drop(db);
    window.until(|w| w.find("dashboard-retry").is_some());
    assert!(
        window
            .text
            .values()
            .any(|s| s == "Could not load activity · INTERNAL")
    );
    assert!(window.find("dashboard-uses").is_none());
    pool.get()
        .unwrap()
        .execute_batch("DROP TABLE temp.prompt_usage_events")
        .unwrap();
    drop(held);
    window.press("dashboard-retry");
    window.until(|w| w.find("dashboard-period").is_some());
    assert_eq!(window.label("dashboard-uses"), "Lifetime uses: 0");
    assert!(
        window
            .label("dashboard-period")
            .starts_with("No recorded uses in 30 days.")
    );
    window.press("dashboard-trend");
    assert!(window.titles("dashboard-day-").is_empty());
    assert!(window.text.values().any(|s| s.contains("undated uses")));
    window.key("dashboard-trend", "Home");
    assert_eq!(window.focus, Some(window.id("dashboard-leaders")));
    press_label(&mut window, "Back to library");
    assert!(window.find("search-input").is_some());
    assert!(window.find("dashboard-period").is_none());
}

#[test]
fn zoom_reflows_a_large_total_without_losing_the_invoking_tab() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    prompt_create(
        PromptCreate {
            title: "Large imported total".into(),
            user_prompt: "Synthetic".into(),
            usage_count: Some(i64::MAX),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let (updates, reading) = tokio::sync::watch::channel(Reading::default());
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(reading),
    );
    window.core.set_viewport(size(px(761.), px(600.)));
    window.press("nav-dashboard");
    window.until(|w| w.find("dashboard-distribution").is_some());
    window.press("dashboard-distribution");
    let tab = window.id("dashboard-distribution");
    window
        .core
        .set_states(tab, nsh_core::tailwind::state::FOCUSED);
    window.render();
    window.command("mod+k");
    updates
        .send(Reading {
            percent: 150,
            contrast: true,
        })
        .unwrap();
    window.render();
    window.command("escape");
    window.until(|w| {
        w.find("dashboard-distribution")
            .is_some_and(|id| w.focus == Some(id))
    });
    let active = window.id("dashboard-distribution");
    assert_eq!(window.focus, Some(active));
    assert!(window.nodes[&active].accessibility.state.selected);
    assert_eq!(
        window.label("dashboard-uses"),
        "Lifetime uses: 9223372036854775807"
    );
    let content = window.core.measure(window.id("workbench-content")).unwrap();
    for name in [
        "dashboard-uses",
        "dashboard-period",
        "dashboard-distribution",
        "dashboard-refresh",
    ] {
        let rect = window.core.measure(window.id(name)).unwrap();
        assert!(rect.page.x.0 >= content.page.x.0, "{name}");
        assert!(rect.frame.size.width.0 > 0., "{name}");
        assert!(rect.page.x.0 + rect.frame.size.width.0 <= 761., "{name}");
    }
}
