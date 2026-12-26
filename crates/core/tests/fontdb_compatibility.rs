//! Deterministic coverage for the fontdb APIs used by settings font enumeration.
//!
//! Tuffy.ttf and LICENSE.txt are copied unchanged from fontdb 0.24.0:
//! https://static.crates.io/crates/fontdb/fontdb-0.24.0.crate
//! Font SHA-256: b97cd5005278b24aabb69b8b6ead98860955599558f6e8119483b575a5fdce98
//! License SHA-256: b84fdd2c3da5db56385cdbb639795e90aa3e035c53bc3591135f18df3331451f
//! The adjacent license dedicates the font to the public domain.
//!
//! fontdb 0.24 vendors a minimal subset of ttf-parser 0.25.1. These tests cover
//! compatibility and malformed-input rejection. They do not prove parser safety
//! or native system-font discovery.

use std::sync::Arc;

use fontdb::{Database, Source};

const TUFFY: &[u8] = include_bytes!("fixtures/fonts/Tuffy.ttf");

#[test]
fn tuffy_preserves_family_enumeration_contract() {
    let mut db = Database::new();
    let ids = db.load_font_source(Source::Binary(Arc::new(TUFFY.to_vec())));

    assert_eq!(ids.len(), 1);
    assert_eq!(db.faces().count(), 1);
    let face = db.face(ids[0]).expect("Tuffy face must be present");
    assert_eq!(
        face.families.first().map(|(name, _)| name.as_str()),
        Some("Tuffy")
    );

    let duplicate_ids = db.load_font_source(Source::Binary(Arc::new(TUFFY.to_vec())));
    assert_eq!(duplicate_ids.len(), 1);
    assert_eq!(db.faces().count(), 2);

    let mut names: Vec<String> = db
        .faces()
        .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
        .collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names, vec!["Tuffy".to_string()]);
}

#[test]
fn invalid_font_bytes_do_not_add_faces() {
    let mut db = Database::new();
    let ids = db.load_font_source(Source::Binary(Arc::new(b"invalid font".to_vec())));

    assert!(ids.is_empty());
    assert_eq!(db.faces().count(), 0);
}

#[test]
fn truncated_font_header_does_not_add_faces() {
    let mut db = Database::new();
    // Keep the valid SFNT header but remove all declared table records.
    let ids = db.load_font_source(Source::Binary(Arc::new(TUFFY[..12].to_vec())));

    assert!(ids.is_empty());
    assert_eq!(db.faces().count(), 0);
}
