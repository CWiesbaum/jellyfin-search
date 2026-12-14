//! Regression guards for NFR-001 of `specs/005-modern-auth-header/spec.md`: the API key
//! never appears in stdout/stderr, even at `RUST_LOG=trace`.

use std::process::Command;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const KEY: &str = "trace-secret-7a6b5c4d";

fn run(server: &MockServer, out: &std::path::Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_jellyfin-catalog-export"))
        .args([
            "--server-url",
            &server.uri(),
            "--output-dir",
            out.to_str().unwrap(),
            "--api-key",
            KEY,
        ])
        .env("RUST_LOG", "trace")
        .output()
        .unwrap()
}

#[tokio::test]
async fn api_key_absent_from_trace_logs_on_success() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Library/VirtualFolders"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "Name": "Movies", "ItemId": "lib-1", "CollectionType": "movies" }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Items"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Items": [{ "Id": "1", "Name": "One", "ImageTags": { "Primary": "t" } }],
            "TotalRecordCount": 1
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Items/1/Images/Primary"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "image/jpeg")
                .set_body_bytes(vec![0xFFu8, 0xD8, 0xFF]),
        )
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let output = run(&server, &dir.path().join("site"));
    assert!(output.status.success());
    assert!(!output.stderr.is_empty(), "trace logging should be on");
    assert!(!String::from_utf8_lossy(&output.stdout).contains(KEY));
    assert!(!String::from_utf8_lossy(&output.stderr).contains(KEY));
}

#[tokio::test]
async fn api_key_absent_from_trace_logs_on_401() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Library/VirtualFolders"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let output = run(&server, &dir.path().join("site"));
    assert_eq!(output.status.code(), Some(2));
    assert!(!String::from_utf8_lossy(&output.stdout).contains(KEY));
    assert!(!String::from_utf8_lossy(&output.stderr).contains(KEY));
}
