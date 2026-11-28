//! Folder times reach replicas: with the first sync, again for a mirror cataloged before the
//! fields existed, and `modified_at` follows later item edits the replica replays.
use serde_json::{Value, json};
use std::sync::Arc;
use vamp_core::{Library, native, with_actor};

fn op(home: &std::path::Path, value: Value) -> anyhow::Result<Value> {
    let mut value = value;
    value["home"] = json!(home);
    native::request(serde_json::from_value(value)?)
}

fn folder(home: &std::path::Path, name: &str) -> Value {
    op(home, json!({"operation":"collections"}))
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no folder {name}"))
        .clone()
}

#[test]
fn replicas_mirror_folder_times_and_follow_item_edits() {
    let authority_home = tempfile::tempdir().unwrap();
    let replica_home = tempfile::tempdir().unwrap();
    let library = Library::init(authority_home.path(), "main", None, None).unwrap();
    let a = authority_home.path();
    let item = with_actor(Some("agent:test".into()), || {
        op(a, json!({"operation":"explore_ensure","slug":"old","title":"Old one","brief":"b"})).unwrap();
        let added = op(a, json!({"operation":"explore_add","slug":"old","name":"first","kind":"note"})).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        op(a, json!({"operation":"explore_ensure","slug":"new","title":"New one","brief":"b"})).unwrap();
        op(a, json!({"operation":"explore_add","slug":"new","name":"second","kind":"note"})).unwrap();
        added["asset"]["id"].as_str().unwrap().to_owned()
    });
    let token = vamp_server::token(&library.state_dir).unwrap();
    let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
    let url = format!("http://{}", server.server_addr());
    let app = vamp_server::App::new(library, "main").unwrap();
    let serving = {
        let server = server.clone();
        std::thread::spawn(move || vamp_server::serve(server, app, 2))
    };

    let r = replica_home.path();
    op(r, json!({"operation":"remote_attach","name":"lab","remote_url":url,"token":token})).unwrap();
    for name in ["Old one", "New one"] {
        let (on_authority, on_replica) = (folder(a, name), folder(r, name));
        assert!(on_replica["created_at"].is_string(), "{on_replica}");
        assert_eq!(on_authority["created_at"], on_replica["created_at"]);
        assert_eq!(on_authority["modified_at"], on_replica["modified_at"]);
    }
    assert!(folder(r, "New one")["modified_at"].as_str() > folder(r, "Old one")["modified_at"].as_str());

    // A mirror from before the fields: the next sync fetches the times once.
    let state = Library::open(r, Some("lab")).unwrap().state_dir.clone();
    let catalog = rusqlite::Connection::open(state.join("catalog.sqlite3")).unwrap();
    catalog
        .execute_batch(
            "UPDATE collections SET created_at=NULL, touched_at=NULL;
             DELETE FROM replica_state WHERE key='collection_times';",
        )
        .unwrap();
    op(r, json!({"operation":"sync"})).unwrap();
    assert_eq!(folder(r, "Old one")["created_at"], folder(a, "Old one")["created_at"]);
    assert_eq!(folder(r, "Old one")["modified_at"], folder(a, "Old one")["modified_at"]);
    let marked: i64 = catalog
        .query_row("SELECT count(*) FROM replica_state WHERE key='collection_times'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(marked, 1);

    // Rating an item inside the old exploration moves it ahead; the replica replays the edit.
    std::thread::sleep(std::time::Duration::from_millis(10));
    op(a, json!({"operation":"update","asset_id":item,"metadata":{"rating":4}})).unwrap();
    op(r, json!({"operation":"sync"})).unwrap();
    assert!(folder(r, "Old one")["modified_at"].as_str() > folder(r, "New one")["modified_at"].as_str());
    assert_eq!(folder(r, "Old one")["modified_at"], folder(a, "Old one")["modified_at"]);

    for _ in 0..2 {
        server.unblock();
    }
    serving.join().unwrap();
}
