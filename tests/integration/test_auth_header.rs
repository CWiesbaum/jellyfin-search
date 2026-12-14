//! Integration tests for `specs/005-modern-auth-header`: every request carries the
//! standard `Authorization: MediaBrowser …` header and no legacy auth form.

use std::process::Command;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Match, Mock, MockServer, Request, ResponseTemplate};

/// Exact `Authorization` header match (wiremock's `header` matcher splits on commas,
/// which the MediaBrowser scheme contains).
struct ExactAuth(String);

impl Match for ExactAuth {
    fn matches(&self, request: &Request) -> bool {
        request
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            == Some(self.0.as_str())
    }
}

fn header(_name: &str, value: &str) -> ExactAuth {
    ExactAuth(value.to_string())
}

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_jellyfin-catalog-export"))
}

async fn mount_standard_mocks(server: &MockServer, expected_auth: &str) {
    Mock::given(method("GET"))
        .and(path("/Library/VirtualFolders"))
        .and(header("Authorization", expected_auth))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "Name": "Movies", "ItemId": "lib-1", "CollectionType": "movies" }
        ])))
        .mount(server)
        .await;

    Mock::given(method("GET"))
        .and(path("/Items"))
        .and(header("Authorization", expected_auth))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Items": [
                { "Id": "1", "Name": "One", "ProductionYear": 2020, "Genres": ["Drama"],
                  "ImageTags": { "Primary": "tag-1" } },
                { "Id": "2", "Name": "Two", "ProductionYear": 2021, "Genres": ["Comedy"],
                  "ImageTags": { "Primary": "tag-2" } }
            ],
            "TotalRecordCount": 2
        })))
        .mount(server)
        .await;

    for id in ["1", "2"] {
        Mock::given(method("GET"))
            .and(path(format!("/Items/{id}/Images/Primary")))
            .and(header("Authorization", expected_auth))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Content-Type", "image/jpeg")
                    .set_body_bytes(vec![0xFFu8, 0xD8, 0xFF]),
            )
            .mount(server)
            .await;
    }
}

fn expected_header(key: &str) -> String {
    format!(
        r#"MediaBrowser Client="jellyfin-catalog-export", Version="{}", Token="{key}""#,
        env!("CARGO_PKG_VERSION")
    )
}

#[tokio::test]
async fn every_request_uses_standard_authorization_header() {
    let key = "test-key-123";
    let expected = expected_header(key);
    let server = MockServer::start().await;
    mount_standard_mocks(&server, &expected).await;

    let output_dir = tempfile::tempdir().unwrap();
    let out_path = output_dir.path().join("site");
    let status = binary()
        .args([
            "--server-url",
            &server.uri(),
            "--output-dir",
            out_path.to_str().unwrap(),
            "--api-key",
            key,
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let requests = server.received_requests().await.unwrap();
    assert!(requests.len() >= 4, "got {} requests", requests.len());
    for request in requests {
        assert_eq!(
            request
                .headers
                .get("authorization")
                .unwrap()
                .to_str()
                .unwrap(),
            expected
        );
        for (name, _) in request.headers.iter() {
            let name = name.as_str().to_ascii_lowercase();
            assert!(
                name != "x-emby-token"
                    && name != "x-mediabrowser-token"
                    && name != "x-emby-authorization"
                    && !name.starts_with("x-emby-")
                    && !name.starts_with("x-mediabrowser-"),
                "legacy auth header sent: {name}"
            );
        }
        for (k, _) in request.url.query_pairs() {
            let k = k.to_ascii_lowercase();
            assert!(k != "api_key" && k != "apikey", "legacy query auth: {k}");
        }
        assert!(!request.url.as_str().contains(key));
    }
}

#[tokio::test]
async fn api_key_from_env_var_is_sent_in_authorization_header() {
    let key = "env-key-456";
    let expected = expected_header(key);
    let server = MockServer::start().await;
    mount_standard_mocks(&server, &expected).await;

    let output_dir = tempfile::tempdir().unwrap();
    let out_path = output_dir.path().join("site");
    let status = binary()
        .args([
            "--server-url",
            &server.uri(),
            "--output-dir",
            out_path.to_str().unwrap(),
        ])
        .env("JELLYFIN_API_KEY", key)
        .status()
        .unwrap();
    assert!(status.success());

    for request in server.received_requests().await.unwrap() {
        assert!(
            request
                .headers
                .get("authorization")
                .unwrap()
                .to_str()
                .unwrap()
                .ends_with(r#"Token="env-key-456""#)
        );
    }
}
