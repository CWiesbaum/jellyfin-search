//! Integration tests for `specs/005-modern-auth-header` User Story 2: a rejected or
//! malformed API key is diagnosed clearly without leaking the key.

use std::fs;
use std::process::{Command, Output};

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_jellyfin-catalog-export"))
}

fn run(server: &MockServer, out: &std::path::Path, key: &str) -> Output {
    binary()
        .args([
            "--server-url",
            &server.uri(),
            "--output-dir",
            out.to_str().unwrap(),
            "--api-key",
            key,
        ])
        .output()
        .unwrap()
}

async fn mount_library(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/Library/VirtualFolders"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "Name": "Movies", "ItemId": "lib-1", "CollectionType": "movies" }
        ])))
        .mount(server)
        .await;
}

#[tokio::test]
async fn unauthorized_library_listing_exits_2_with_clear_message() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Library/VirtualFolders"))
        .respond_with(
            ResponseTemplate::new(401).set_body_string("body-marker-should-not-be-printed"),
        )
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let output = run(&server, &dir.path().join("site"), "secret-key-401");
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(stderr.contains("401"), "{stderr}");
    assert!(stderr.contains("/Library/VirtualFolders"), "{stderr}");
    assert!(stderr.contains("rejected the API key"), "{stderr}");
    for forbidden in [
        "secret-key-401",
        "MediaBrowser",
        "Authorization",
        "body-marker-should-not-be-printed",
    ] {
        assert!(
            !stderr.contains(forbidden),
            "stderr leaked {forbidden}: {stderr}"
        );
    }
}

#[tokio::test]
async fn forbidden_items_request_exits_2_with_clear_message() {
    let server = MockServer::start().await;
    mount_library(&server).await;
    Mock::given(method("GET"))
        .and(path("/Items"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let output = run(&server, &dir.path().join("site"), "secret-key-403");
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("403"), "{stderr}");
    assert!(stderr.contains("/Items"), "{stderr}");
    assert!(stderr.contains("rejected the API key"), "{stderr}");
    assert!(!stderr.contains("secret-key-403"));
}

#[tokio::test]
async fn unauthorized_thumbnail_is_fatal_and_leaves_previous_output() {
    let server = MockServer::start().await;
    mount_library(&server).await;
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
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let site = dir.path().join("site");
    fs::create_dir_all(&site).unwrap();
    fs::write(site.join("index.html"), "previous").unwrap();

    let output = run(&server, &site, "secret-key-img");
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr.contains("401"), "{stderr}");
    assert!(stderr.contains("/Items/1/Images/Primary"), "{stderr}");
    assert!(stderr.contains("rejected the API key"), "{stderr}");
    assert_eq!(
        fs::read_to_string(site.join("index.html")).unwrap(),
        "previous"
    );

    let staging = jellyfin_catalog_export::site::generator::staging_dir_for(&site);
    assert!(!staging.exists(), "staging dir left behind");
}

#[tokio::test]
async fn malformed_api_key_exits_1_without_echoing_it() {
    let server = MockServer::start().await;
    mount_library(&server).await;

    let dir = tempfile::tempdir().unwrap();
    let output = run(&server, &dir.path().join("site"), "bad\"key\u{7}x");
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("not allowed in an HTTP header"), "{stderr}");
    assert!(!stderr.contains("bad\"key"));
    assert!(server.received_requests().await.unwrap().is_empty());
}
