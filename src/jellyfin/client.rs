//! A blocking client for the small slice of the Jellyfin REST API this tool needs,
//! per `specs/001-remote-movie-catalog/research.md` §2. Deliberately uses
//! `reqwest::blocking` rather than an async runtime — see research.md §1.

use std::fmt;
use std::time::Duration;

use reqwest::Url;
use reqwest::blocking::Client;
use reqwest::header::HeaderValue;

use crate::jellyfin::models::{ItemsResponse, JellyfinItem, VirtualFolder};

const PAGE_SIZE: usize = 200;

/// Errors talking to a Jellyfin server.
#[derive(Debug)]
pub enum JellyfinError {
    /// The HTTP request itself failed (connection, TLS, timeout, etc.).
    Request(reqwest::Error),
    /// Jellyfin responded with a non-2xx HTTP status.
    Api {
        /// The HTTP status code Jellyfin returned.
        status: u16,
        /// The response body, if any, for diagnostic purposes.
        body: String,
    },
    /// Jellyfin rejected the API key (HTTP 401 or 403).
    Unauthorized {
        /// The HTTP status code Jellyfin returned (401 or 403).
        status: u16,
        /// Request URL path only — never the query string, headers or body.
        endpoint: String,
    },
    /// `--library-name` was given but no movie library with that name exists.
    LibraryNotFound(String),
    /// No movie library exists on the server at all.
    NoMovieLibrary,
}

impl fmt::Display for JellyfinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JellyfinError::Request(e) => write!(f, "request failed: {e}"),
            JellyfinError::Api { status, body } => {
                write!(f, "Jellyfin returned HTTP {status}: {body}")
            }
            JellyfinError::Unauthorized { status, endpoint } => {
                let reason = reqwest::StatusCode::from_u16(*status)
                    .ok()
                    .and_then(|s| s.canonical_reason())
                    .unwrap_or("");
                write!(
                    f,
                    "Jellyfin rejected the API key: HTTP {status} {reason} on {endpoint}"
                )
            }
            JellyfinError::LibraryNotFound(name) => {
                write!(f, "no movie library named '{name}' was found")
            }
            JellyfinError::NoMovieLibrary => {
                write!(f, "no movie library was found on the server")
            }
        }
    }
}

impl std::error::Error for JellyfinError {}

impl From<reqwest::Error> for JellyfinError {
    fn from(e: reqwest::Error) -> Self {
        JellyfinError::Request(e)
    }
}

/// The API key cannot be sent as an HTTP header value. Deliberately carries no detail,
/// so the key is never echoed.
#[derive(Debug)]
pub struct InvalidApiKey;

impl fmt::Display for InvalidApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the Jellyfin API key contains characters that are not allowed in an HTTP header"
        )
    }
}

impl std::error::Error for InvalidApiKey {}

/// A blocking Jellyfin REST API client, authenticated with an API key sent in the
/// standard `Authorization: MediaBrowser …` header (see
/// `specs/005-modern-auth-header/contracts/jellyfin-request-auth.md`).
pub struct JellyfinClient {
    base_url: Url,
    /// Pre-built `Authorization` header value; marked sensitive so it is redacted from
    /// `Debug` output (research.md §2).
    auth_header: HeaderValue,
    http: Client,
}

impl JellyfinClient {
    /// Builds a client for `base_url` (a trailing slash is recommended so relative
    /// request paths resolve correctly) authenticated with `api_key` via the standard
    /// `Authorization: MediaBrowser …` header. Fails if the key cannot be represented
    /// in an HTTP header.
    pub fn new(base_url: Url, api_key: String) -> Result<Self, InvalidApiKey> {
        if api_key.contains('"') {
            return Err(InvalidApiKey);
        }
        let mut auth_header = HeaderValue::from_str(&format!(
            r#"MediaBrowser Client="jellyfin-catalog-export", Version="{}", Token="{api_key}""#,
            env!("CARGO_PKG_VERSION")
        ))
        .map_err(|_| InvalidApiKey)?;
        auth_header.set_sensitive(true);

        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("failed to build the Jellyfin HTTP client");
        Ok(Self {
            base_url,
            auth_header,
            http,
        })
    }

    fn get(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<reqwest::blocking::Response, JellyfinError> {
        let url = self.base_url.join(path).map_err(|e| JellyfinError::Api {
            status: 0,
            body: format!("invalid request path '{path}': {e}"),
        })?;
        let endpoint = url.path().to_string();
        let response = self
            .http
            .get(url)
            .header(reqwest::header::AUTHORIZATION, self.auth_header.clone())
            .query(query)
            .send()?;

        if !response.status().is_success() {
            let status = response.status().as_u16();
            if status == 401 || status == 403 {
                return Err(JellyfinError::Unauthorized { status, endpoint });
            }
            let body = response.text().unwrap_or_default();
            return Err(JellyfinError::Api { status, body });
        }
        Ok(response)
    }

    /// Finds the movie library to export: the one named `library_name` if given,
    /// otherwise the first movie library on the server.
    pub fn find_movie_library(
        &self,
        library_name: Option<&str>,
    ) -> Result<VirtualFolder, JellyfinError> {
        let response = self.get("Library/VirtualFolders", &[])?;
        let folders: Vec<VirtualFolder> = response.json()?;
        let mut movie_folders = folders
            .into_iter()
            .filter(|f| f.collection_type.as_deref() == Some("movies"));

        match library_name {
            Some(name) => movie_folders
                .find(|f| f.name == name)
                .ok_or_else(|| JellyfinError::LibraryNotFound(name.to_string())),
            None => movie_folders.next().ok_or(JellyfinError::NoMovieLibrary),
        }
    }

    /// Fetches every movie item under the given library (parent item id), paginating
    /// as needed.
    pub fn fetch_all_movies(&self, parent_id: &str) -> Result<Vec<JellyfinItem>, JellyfinError> {
        let mut items = Vec::new();
        let mut start_index = 0usize;

        loop {
            let start_str = start_index.to_string();
            let limit_str = PAGE_SIZE.to_string();
            let response = self.get(
                "Items",
                &[
                    ("ParentId", parent_id),
                    ("IncludeItemTypes", "Movie"),
                    ("Recursive", "true"),
                    ("Fields", "Genres,ProductionYear,ImageTags"),
                    ("StartIndex", &start_str),
                    ("Limit", &limit_str),
                ],
            )?;
            let page: ItemsResponse = response.json()?;
            let fetched = page.items.len();
            items.extend(page.items);
            start_index += fetched;

            if fetched == 0 || (start_index as i64) >= page.total_record_count {
                break;
            }
        }

        Ok(items)
    }

    /// Downloads a movie's primary (poster/thumbnail) image, along with the
    /// `Content-Type` Jellyfin reported for it (used to pick a correct file
    /// extension — Jellyfin posters are not always JPEG). `tag` should be the item's
    /// `ImageTags.Primary` value, when known, passed as Jellyfin's `tag` query
    /// parameter for cache-busting/consistency (research.md §2).
    pub fn fetch_primary_image(
        &self,
        item_id: &str,
        tag: Option<&str>,
    ) -> Result<FetchedImage, JellyfinError> {
        let query: &[(&str, &str)] = match tag {
            Some(tag) => &[("tag", tag)],
            None => &[],
        };
        let response = self.get(&format!("Items/{item_id}/Images/Primary"), query)?;
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let bytes = response.bytes()?.to_vec();
        Ok(FetchedImage {
            bytes,
            content_type,
        })
    }
}

/// The bytes of a downloaded image plus the `Content-Type` the server reported for it.
#[derive(Debug, Clone)]
pub struct FetchedImage {
    /// The raw image bytes.
    pub bytes: Vec<u8>,
    /// The `Content-Type` response header, when the server sent one.
    pub content_type: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(key: &str) -> Result<JellyfinClient, InvalidApiKey> {
        JellyfinClient::new(Url::parse("http://127.0.0.1:1/").unwrap(), key.to_string())
    }

    #[test]
    fn auth_header_is_standard_and_sensitive() {
        let c = client("abc").unwrap();
        assert_eq!(
            c.auth_header.to_str().unwrap(),
            format!(
                r#"MediaBrowser Client="jellyfin-catalog-export", Version="{}", Token="abc""#,
                env!("CARGO_PKG_VERSION")
            )
        );
        assert!(c.auth_header.is_sensitive());
        assert!(!format!("{:?}", c.auth_header).contains("abc"));
    }

    #[test]
    fn malformed_keys_are_rejected() {
        assert!(client("bad\"key").is_err());
        assert!(client("bad\u{7}key").is_err());
    }
}
