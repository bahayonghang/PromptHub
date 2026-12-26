// Standalone checks for the diagnostic-only recorder, not the scored build.
#[path = "probe.rs"]
mod probe;

#[test]
fn rejects_unmarked_roots_and_never_replaces_an_earlier_trace() {
    let root = std::env::temp_dir().join(format!("ph19-profile-test-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    assert!(!probe::start(&root));
    std::fs::write(root.join("fixture.json"), b"{}").unwrap();
    std::fs::create_dir(root.join("data")).unwrap();
    std::fs::File::create(root.join("data/prompthub.db")).unwrap();
    assert!(probe::start(&root));
    {
        let _outer = probe::Span::begin(probe::Kind::Search);
        let _inner = probe::Span::begin(probe::Kind::CountSql);
    }
    assert!(probe::finish());
    let trace = root.join("host-timing.csv");
    let data = std::fs::read_to_string(&trace).unwrap();
    let rows: Vec<_> = data.lines().collect();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[3], "complete");
    let frequency = rows[0]
        .strip_prefix("frequency,")
        .unwrap()
        .parse::<i64>()
        .unwrap();
    assert!(frequency > 0);
    let ticks = |row: &str, kind: &str| {
        let fields: Vec<_> = row.split(',').collect();
        assert_eq!(fields[0], kind);
        assert_eq!(fields.len(), 3);
        (
            fields[1].parse::<i64>().unwrap(),
            fields[2].parse::<i64>().unwrap(),
        )
    };
    let inner = ticks(rows[1], "CountSql");
    let outer = ticks(rows[2], "Search");
    assert!(0 < outer.0 && outer.0 <= inner.0 && inner.0 <= inner.1 && inner.1 <= outer.1);
    assert!(!probe::start(&root));
    assert!(!probe::finish());
    assert_eq!(std::fs::read_to_string(trace).unwrap(), data);
    std::fs::remove_dir_all(root).unwrap();
}
