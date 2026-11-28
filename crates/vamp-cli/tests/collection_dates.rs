use serde_json::{Value, json};
use std::{path::Path, process::Command};

fn vamp(home: &Path, args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_vamp"))
        .arg("--home")
        .arg(home)
        .args(args)
        .env_remove("VAMP_CONTEXT")
        .env("VAMP_ACTOR", "agent:test")
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}: {}", args, String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

fn folder<'a>(rows: &'a Value, id: &str) -> &'a Value {
    rows.as_array().unwrap().iter().find(|row| row["id"] == id).unwrap()
}

#[test]
fn listings_use_the_native_folder_date_including_descendant_changes() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    vamp(home, &["init", "fixture", "--no-extras"]);
    let exploration = vamp(home, &["explore", "ensure", "fixture", "--brief", "Initial brief"]);
    let id = exploration["folder_id"].as_str().unwrap();
    let subfolder = vamp(home, &["collections", "create", "Child", "--parent", id]);
    let child_id = subfolder["id"].as_str().unwrap();
    vamp(home, &["collections", "describe", child_id, "Later change"]);

    let collections = vamp(home, &["collections", "list"]);
    let explorations = vamp(home, &["explore", "list"]);
    let listed = folder(&collections, id);
    let child = folder(&collections, child_id);
    assert_eq!(listed["asset_ids"], json!([]));
    let explore = &explorations["explorations"][0];
    assert_eq!(explore["folder_id"], id);
    for key in ["created_at", "touched_at", "modified_at"] {
        assert!(listed[key].is_string(), "{key}: {listed}");
        assert_eq!(listed[key], explore[key]);
    }
    assert_eq!(listed["modified_at"], child["touched_at"]);
    assert!(listed["modified_at"].as_str().unwrap() > listed["touched_at"].as_str().unwrap());

    let native = vamp_core::native::request(
        serde_json::from_value(json!({"home": home, "operation": "collections"})).unwrap(),
    ).unwrap();
    for key in ["created_at", "modified_at"] {
        assert_eq!(listed[key], folder(&native, id)[key]);
    }
}
