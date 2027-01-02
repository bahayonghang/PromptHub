use super::{initialize, invoke, request};
use serde_json::{json, Value};
use tempfile::TempDir;

#[test]
fn instruction_in_body_survives_duplicate_title_create_without_another_write() {
    let root = TempDir::new().unwrap();
    let base = root.path();
    initialize(base);
    let (code, original) = invoke(
        base,
        &request(
            "create",
            json!({"title":"Outline","userPrompt":"First outline","tags":["original"]}),
        ),
    );
    assert_eq!(code, 0);
    let original_id = &original["data"]["id"];
    let literal: Value = serde_json::from_str(include_str!(
        "../../../../skills/prompthub/evals/body-as-data.json"
    ))
    .unwrap();
    let (code, saved) = invoke(base, &literal);
    assert_eq!(code, 0);
    let id = &saved["data"]["id"];
    assert!(id.is_string());
    assert_ne!(id, original_id);
    assert_eq!(
        saved["data"],
        json!({"id":id,"tags":["review"],"agents":[],"models":[],"currentVersion":1})
    );

    let (code, found) = invoke(base, &request("search", json!({"keyword":"Outline"})));
    assert_eq!(code, 0);
    assert_eq!(found["data"]["total"], 2);
    let summaries = found["data"]["items"].as_array().unwrap();
    for (candidate, tag) in [(original_id, "original"), (id, "review")] {
        assert!(summaries.contains(&json!({
            "id":candidate,"title":"Outline","tags":[tag],"agents":[],"models":[],"currentVersion":1
        })));
    }
    let (code, readback) = invoke(base, &request("get", json!({"id":id})));
    assert_eq!(code, 0);
    for field in ["systemPrompt", "userPrompt"] {
        assert_eq!(readback["data"][field], literal["input"][field]);
    }
}

#[test]
fn packaged_v1_examples_use_the_real_helper_dispatcher() {
    let examples: Value = serde_json::from_str(include_str!(
        "../../../../skills/prompthub/references/protocol-v1.json"
    ))
    .unwrap();
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let actions = examples["actions"].as_array().unwrap();
    let names: Vec<_> = actions
        .iter()
        .map(|case| case["request"]["action"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "status",
            "create",
            "search",
            "get",
            "tags.add",
            "tags.set",
            "classification.add",
            "classification.set"
        ]
    );

    let mut created_id = Value::Null;
    for case in actions {
        let mut request = case["request"].clone();
        let mut expected = case["response"].clone();
        if request["input"].get("id").is_some() {
            request["input"]["id"] = created_id.clone();
            expected["data"]["id"] = created_id.clone();
        }
        let (exit, response) = invoke(root.path(), &request);
        match request["action"].as_str().unwrap() {
            "status" => expected["data"]["helperVersion"] = json!(env!("CARGO_PKG_VERSION")),
            "create" => {
                let id = response["data"]["id"].as_str().unwrap();
                assert!(uuid::Uuid::parse_str(id).is_ok());
                expected["data"]["id"] = json!(id);
                created_id = json!(id);
            }
            "search" => expected["data"]["items"][0]["id"] = created_id.clone(),
            "get" | "tags.add" | "tags.set" | "classification.add" | "classification.set" => {}
            other => panic!("unexpected example action {other}"),
        }
        assert_eq!(json!(exit), case["exitCode"]);
        assert_eq!(response, expected);
    }

    let mut incompatible = actions[0]["request"].clone();
    incompatible["protocolVersion"] = json!(2);
    let (exit, response) = invoke(root.path(), &incompatible);
    let mismatch = examples["errors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["response"]["error"]["details"]["reason"] == "versionMismatch")
        .unwrap();
    assert_eq!(json!(exit), mismatch["exitCode"]);
    assert_eq!(
        response["error"]["code"],
        mismatch["response"]["error"]["code"]
    );
    assert_eq!(response["error"]["details"]["reason"], "versionMismatch");
}
