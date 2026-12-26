use super::*;
use prompthub_core::commands::evaluation::{evaluator_list, test_set_list};
use serde_json::json;

fn open_sets(state: Arc<AppState>, id: &str) -> Window {
    let mut window = Window::new(state, by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-playground").is_some());
    window.press("editor-playground");
    window.until(|w| w.find("play-profiles").is_some());
    window.press("play-sets");
    window.until(|w| w.find("sets-name").is_some() && w.find("play-notice").is_none());
    window
}

#[test]
fn sets_reorder_and_edit_without_losing_exact_outputs_or_a_malformed_case() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = seed(&state, 1).pop().unwrap();
    let mut window = open_sets(state.state.clone(), &id);
    window.type_value("sets-name", "Greetings");
    window.type_value("sets-case-name", "Japanese");
    window.type_value("sets-inputs", r#"{"who":"旅人"}"#);
    window.type_value("sets-expected", "  旅人\n");
    window.type_value("sets-annotations", r#"{"tags":["朝"],"rank":2}"#);
    window.press("sets-add");
    window.type_value("sets-case-name", "Silent");
    window.type_value("sets-inputs", r#"{"who":false}"#);
    window.press("sets-up");
    window.press("sets-save");
    assert!(window.text[&window.id("play-notice")].contains("strings"));
    assert!(test_set_list(&state).unwrap().is_empty());
    window.press("sets-next");
    window.press("sets-prev");
    assert_eq!(window.text[&window.id("sets-inputs")], r#"{"who":false}"#);
    window.type_value("sets-inputs", "{}");
    window.press("sets-save");
    window.until(|w| w.find("sets-select-0").is_some());
    let original = test_set_list(&state).unwrap().pop().unwrap();
    assert_eq!(original.cases[0].name, "Silent");
    assert_eq!(original.cases[0].expected_output, None);
    let case = &original.cases[1];
    assert_eq!(case.sort_order, 1);
    assert_eq!(case.name, "Japanese");
    assert_eq!(case.inputs["who"], "旅人");
    assert_eq!(case.expected_output.as_deref(), Some("  旅人\n"));
    assert_eq!(case.annotations, json!({"tags":["朝"],"rank":2}));
    drop(window);
    let mut window = open_sets(state.state.clone(), &id);
    window.press("sets-select-0");
    window.press("sets-next");
    window.type_value("sets-annotations", "[1]");
    window.press("sets-save");
    assert!(window.text[&window.id("play-notice")].contains("annotations"));
    assert_eq!(
        test_set_list(&state).unwrap().as_slice(),
        std::slice::from_ref(&original)
    );
    window.type_value("sets-annotations", r#"{"edited":true}"#);
    window.type_value("sets-expected", "");
    window.press("sets-save");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    let updated = test_set_list(&state).unwrap();
    assert_eq!(updated.len(), 1);
    assert_eq!(updated[0].id, original.id);
    assert_eq!(updated[0].cases[1].id, case.id);
    assert_eq!(updated[0].cases[1].expected_output.as_deref(), Some(""));
    assert_eq!(updated[0].cases[1].annotations["edited"], true);
}

#[test]
fn sets_export_and_repair_an_import_without_replacing_saved_cases() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = seed(&state, 1).pop().unwrap();
    let mut window = open_sets(state.state.clone(), &id);
    window.type_value("sets-name", "Source");
    window.type_value("sets-case-name", "One");
    window.type_value("sets-expected", "  \n");
    window.type_value("sets-annotations", r#"{"source":"作者"}"#);
    window.press("sets-add");
    window.type_value("sets-case-name", "Two");
    window.press("sets-empty");
    window.press("sets-save");
    window.until(|w| w.find("sets-select-0").is_some());
    let original = test_set_list(&state).unwrap().pop().unwrap();
    window.press("sets-export");
    let input = window.id("sets-json");
    window.until(|w| w.text.get(&input).is_some_and(|s| s.starts_with('{')));
    let mut json: serde_json::Value = serde_json::from_str(&window.text[&input]).unwrap();
    assert_eq!(json["id"], original.id);
    assert_eq!(json["cases"][0]["expectedOutput"], "  \n");
    assert_eq!(json["cases"][1]["expectedOutput"], "");
    json["name"] = "Reordered".into();
    json["cases"].as_array_mut().unwrap().reverse();
    json["cases"][1]["annotations"] = false.into();
    for broken in ["{".to_owned(), json.to_string()] {
        window.type_value("sets-json", &broken);
        window.press("sets-import");
        window.until(|w| w.text.values().any(|s| s.contains("Nothing was imported")));
        assert_eq!(window.id("sets-json"), input);
        assert_eq!(
            test_set_list(&state).unwrap().as_slice(),
            std::slice::from_ref(&original)
        );
    }
    json["cases"][1]["annotations"] = json!({"source":"作者"});
    window.type_value("sets-json", &json.to_string());
    window.press("sets-import");
    window.until(|w| w.find("sets-select-1").is_some());
    let saved = test_set_list(&state).unwrap();
    assert_eq!(saved.len(), 2);
    assert!(saved.contains(&original));
    let copy = saved.iter().find(|s| s.id != original.id).unwrap();
    assert_eq!(copy.name, "Reordered");
    assert_eq!(copy.cases.len(), 2);
    for (i, (case, source)) in copy
        .cases
        .iter()
        .zip(original.cases.iter().rev())
        .enumerate()
    {
        assert_ne!(case.id, source.id);
        assert_eq!(case.sort_order, i as i64);
        assert_eq!(case.name, source.name);
        assert_eq!(case.expected_output, source.expected_output);
        assert_eq!(case.annotations, source.annotations);
    }
}

#[test]
fn sets_create_all_evaluators_and_keep_invalid_settings_editable() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = seed(&state, 1).pop().unwrap();
    let mut window = open_sets(state.state.clone(), &id);
    window.press("sets-evaluator");
    window.press("sets-kind-regex");
    window.type_value("sets-eval-name", "Match");
    let pattern = window.id("sets-pattern");
    window.type_value("sets-pattern", "(");
    window.press("sets-create");
    window.until(|w| {
        w.text
            .values()
            .any(|s| s.contains("valid, nonempty regular expression"))
    });
    assert_eq!(window.id("sets-pattern"), pattern);
    assert!(evaluator_list(&state).unwrap().is_empty());
    window.type_value("sets-pattern", "^旅.+$");
    window.press("sets-create");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    window.press("sets-kind-numeric");
    window.type_value("sets-eval-name", "Speed");
    window.press("sets-operator-lte");
    for invalid in ["", "NaN", "1e999", "2ms"] {
        window.type_value("sets-threshold", invalid);
        window.press("sets-create");
        assert!(window.text[&window.id("play-notice")].contains("finite number"));
    }
    assert_eq!(evaluator_list(&state).unwrap().len(), 1);
    window.press("sets-evaluator");
    window.press("sets-evaluator");
    assert_eq!(window.text[&window.id("sets-threshold")], "2ms");
    window.type_value("sets-threshold", "1.25");
    window.press("sets-create");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    for (kind, name) in [
        ("manual", "Human"),
        ("exact", "Expected"),
        ("contains", "Greeting"),
    ] {
        window.press(&format!("sets-kind-{kind}"));
        window.type_value("sets-eval-name", name);
        if kind == "contains" {
            window.press("sets-use-expected");
            window.type_value("sets-value", "  Hello\n");
        }
        window.press("sets-create");
        window.until(|w| w.text.values().any(|s| s == "Saved"));
    }
    let evaluators = evaluator_list(&state).unwrap();
    assert_eq!(evaluators.len(), 5);
    for (kind, name, config) in [
        ("manual", "Human", json!({})),
        ("exact", "Expected", json!({})),
        ("contains", "Greeting", json!({"value":"  Hello\n"})),
        ("regex", "Match", json!({"pattern":"^旅.+$"})),
        (
            "numeric",
            "Speed",
            json!({"operator":"lte","threshold":1.25}),
        ),
    ] {
        let saved = evaluators.iter().find(|item| item.kind == kind).unwrap();
        assert_eq!(saved.name, name);
        assert_eq!(saved.config, config);
    }
    window.type_value("sets-eval-name", "   ");
    window.press("sets-create");
    assert!(window.text[&window.id("play-notice")].contains("Enter a name"));
    assert_eq!(evaluator_list(&state).unwrap(), evaluators);
}

#[test]
fn sets_tab_moves_between_multiline_case_inputs_without_saving() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = seed(&state, 1).pop().unwrap();
    let mut window = open_sets(state.state.clone(), &id);
    let input = window.id("sets-inputs");
    window
        .core
        .component_event(input, EventKind::Focus, &EventPayload::None);
    window.render();
    window.type_value("sets-inputs", "{");
    window.editor_command("tab");
    assert_eq!(window.focus, Some(window.id("sets-expected")));
    window.editor_command("shift+tab");
    assert_eq!(window.focus, Some(window.id("sets-case-name")));
    assert!(test_set_list(&state).unwrap().is_empty());
}
