//! Property 39: a desktop path preview selects the correct action without
//! changing any bytes. A nonempty directory without a valid database must
//! not be treated as a migration destination (Requirement 19.4).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use proptest::prelude::*;
use tempfile::TempDir;

use prompthub_core::commands::data_path::maintenance::{Action, Preview};
use prompthub_core::commands::startup::{run_startup, state_from_base};
use prompthub_core::services::data_path::DATABASE_FILE_NAME;
use prompthub_core::storage;

// ---------------------------------------------------------------------------
// Known PromptHub data markers
// ---------------------------------------------------------------------------

/// A representative set of the marker entries whose presence makes a directory
/// "hold PromptHub data" (mirrors `data_path::DATA_MARKERS`, which is private).
/// These accompany the valid database required for switching libraries.
const KNOWN_MARKERS: &[&str] = &[
    "data",
    "config",
    "backups",
    "logs",
    "images",
    "videos",
    "rules",
    "shortcuts.json",
    "shortcut-mode.json",
];

// ---------------------------------------------------------------------------
// Generators
// ---------------------------------------------------------------------------

/// A single "noise" file: a relative path built entirely from `noise_`-prefixed
/// segments (so it can never collide with a marker name) plus arbitrary content.
#[derive(Debug, Clone)]
struct NoiseFile {
    /// Relative path under the seeded directory, e.g. `noise_ab/noise_c.dat`.
    rel: String,
    content: Vec<u8>,
}

/// A relative file path of 1..3 `noise_` directory segments with a `.dat` leaf.
///
/// Every intermediate segment is a directory named `noise_*` (never carrying a
/// `.dat` suffix) and every leaf file ends in `.dat`, so seeding can never hit a
/// file/directory type clash, and no generated name equals a PromptHub marker.
fn noise_path() -> impl Strategy<Value = String> {
    prop::collection::vec("noise_[a-z]{1,4}".prop_map(String::from), 1..3)
        .prop_map(|segs| format!("{}.dat", segs.join("/")))
}

fn noise_file() -> impl Strategy<Value = NoiseFile> {
    (noise_path(), prop::collection::vec(any::<u8>(), 0..16))
        .prop_map(|(rel, content)| NoiseFile { rel, content })
}

/// A small random tree of non-marker files (possibly empty).
fn noise_tree() -> impl Strategy<Value = Vec<NoiseFile>> {
    prop::collection::vec(noise_file(), 0..4)
}

/// A non-empty subset of the known PromptHub markers, preserving list order.
fn markers_subset() -> impl Strategy<Value = Vec<String>> {
    let all: Vec<String> = KNOWN_MARKERS.iter().map(|s| s.to_string()).collect();
    prop::sample::subsequence(all, 1..=KNOWN_MARKERS.len())
}

/// The states a preview target can be in.
#[derive(Debug, Clone)]
enum TargetSpec {
    /// The target path does not exist on disk.
    NonExistent,
    /// The target exists but is an empty directory.
    Empty,
    /// The target exists and holds only non-marker files.
    NonMarker(Vec<NoiseFile>),
    /// The target exists and holds PromptHub data markers (plus optional noise).
    WithData(Vec<String>, Vec<NoiseFile>),
    /// The target *is* the active data directory.
    Active,
}

fn target_spec() -> impl Strategy<Value = TargetSpec> {
    prop_oneof![
        Just(TargetSpec::NonExistent),
        Just(TargetSpec::Empty),
        noise_tree().prop_map(TargetSpec::NonMarker),
        (markers_subset(), noise_tree()).prop_map(|(m, n)| TargetSpec::WithData(m, n)),
        Just(TargetSpec::Active),
    ]
}

/// A full scenario: how the active directory is seeded and what the target is.
#[derive(Debug, Clone)]
struct Scenario {
    /// Markers seeded into the active data directory (always non-empty, so the
    /// active directory genuinely holds PromptHub data).
    active_markers: Vec<String>,
    /// Extra non-marker files seeded into the active data directory.
    active_noise: Vec<NoiseFile>,
    target: TargetSpec,
}

fn scenario() -> impl Strategy<Value = Scenario> {
    (markers_subset(), noise_tree(), target_spec()).prop_map(
        |(active_markers, active_noise, target)| Scenario {
            active_markers,
            active_noise,
            target,
        },
    )
}

// ---------------------------------------------------------------------------
// Seeding + filesystem snapshot helpers
// ---------------------------------------------------------------------------

/// Seeds the named markers into `dir`. Names with an extension become files;
/// the rest become directories — either form is recognized as a marker.
fn seed_markers(dir: &Path, markers: &[String]) {
    fs::create_dir_all(dir).unwrap();
    for name in markers {
        let path = dir.join(name);
        if name.contains('.') {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, b"x").unwrap();
        } else {
            fs::create_dir_all(&path).unwrap();
        }
    }
}

/// Seeds a tree of non-marker files into `dir`.
fn seed_noise(dir: &Path, tree: &[NoiseFile]) {
    fs::create_dir_all(dir).unwrap();
    for file in tree {
        let path = dir.join(&file.rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, &file.content).unwrap();
    }
}

/// A captured filesystem node: a directory, or a file with its exact bytes.
#[derive(Debug, PartialEq, Eq)]
enum Node {
    Dir,
    File(Vec<u8>),
}

/// Recursively captures every entry under `root` as a `{ relative_path -> Node }`
/// map, recording file contents so the snapshot detects any modification — a new
/// or removed entry, or a single changed byte.
fn snapshot(root: &Path) -> BTreeMap<String, Node> {
    fn walk(base: &Path, dir: &Path, map: &mut BTreeMap<String, Node>) {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(_) => return,
        };
        for entry in entries {
            let entry = entry.unwrap();
            let path = entry.path();
            let rel = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let file_type = entry.file_type().unwrap();
            if file_type.is_dir() {
                map.insert(rel, Node::Dir);
                walk(base, &path, map);
            } else {
                map.insert(rel, Node::File(fs::read(&path).unwrap()));
            }
        }
    }
    let mut map = BTreeMap::new();
    walk(root, root, &mut map);
    map
}

// ---------------------------------------------------------------------------
// Property 39: Data-path preview is read-only and well-formed
// ---------------------------------------------------------------------------

proptest! {
    // Each case performs filesystem IO (builds a tree, snapshots it twice), so
    // the case count is kept modest.
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// **Property 39: Data-path preview is read-only and well-formed.**
    ///
    /// **Validates: Requirements 19.4**
    #[test]
    fn preview_is_read_only_and_well_formed(scenario in scenario()) {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        let state = state_from_base(&root.join("app"));
        run_startup(&state).unwrap();
        let active = &state.paths.data;
        seed_markers(active, &scenario.active_markers);
        seed_noise(active, &scenario.active_noise);

        let mut target = root.join("target");
        let expected = match &scenario.target {
            TargetSpec::NonExistent => Some(Action::Migrate),
            TargetSpec::Empty => {
                fs::create_dir(&target).unwrap();
                Some(Action::Migrate)
            }
            TargetSpec::NonMarker(noise) => {
                seed_noise(&target, noise);
                noise.is_empty().then_some(Action::Migrate)
            }
            TargetSpec::WithData(markers, noise) => {
                seed_markers(&target, markers);
                seed_noise(&target, noise);
                let database = rusqlite::Connection::open(target.join(DATABASE_FILE_NAME)).unwrap();
                storage::init_schema(&database).unwrap();
                Some(Action::Switch)
            }
            TargetSpec::Active => {
                target.clone_from(active);
                Some(Action::Current)
            }
        };

        let before = snapshot(root);
        let result = Preview::path(&state, &target, false);
        prop_assert!(before == snapshot(root), "preview changed library files");
        let Some(action) = expected else {
            prop_assert_eq!(result.err().unwrap().code_str(), "VALIDATION");
            return Ok(());
        };
        let preview = result.unwrap();
        prop_assert_eq!(preview.action(), action);
        let resolved = if target.exists() {
            target.canonicalize().unwrap()
        } else {
            root.canonicalize().unwrap().join("target")
        };
        prop_assert_eq!(preview.target(), resolved.as_path());
        let names = match &scenario.target {
            TargetSpec::WithData(markers, _) => markers.as_slice(),
            TargetSpec::Active => scenario.active_markers.as_slice(),
            _ => &[],
        };
        let markers = preview.markers();
        if names.is_empty() {
            prop_assert!(markers.is_empty());
        } else {
            prop_assert_eq!(markers.len(), names.len() + 1);
            prop_assert!(markers.iter().any(|m| m.name == DATABASE_FILE_NAME));
            for name in names {
                prop_assert!(markers.iter().any(|m| m.name == *name));
            }
        }
    }
}
