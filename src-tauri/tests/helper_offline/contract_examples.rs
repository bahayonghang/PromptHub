use super::{initialize, invoke};
use serde_json::{json, Value};
use tempfile::TempDir;

#[test]
fn packaged_v1_examples_use_the_real_helper_dispatcher() {
    let examples: Value = serde_json::from_str(include_str!(
        "../../../skills/prompthub/references/protocol-v1.json"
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
        ["status", "create", "search", "get", "tags.add", "tags.set"]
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
            "get" | "tags.add" | "tags.set" => {}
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
