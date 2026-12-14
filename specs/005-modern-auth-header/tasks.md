---

description: "Task list for 005-modern-auth-header"
---

# Tasks: Standard Jellyfin Authorization Header (no legacy auth)

**Input**: Design documents from `/specs/005-modern-auth-header/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md,
contracts/jellyfin-request-auth.md, quickstart.md

**Tests**: Included. Constitution Principle I (Test-First, NON-NEGOTIABLE) applies, and spec
acceptance criteria SC-001/SC-002/SC-004 are defined as automated tests. Every test task
below MUST be written and seen failing (where it targets new behaviour) before its
implementation task.

**Organization**: Tasks are grouped by user story from spec.md.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (US1, US2, US3)

## Path Conventions

Single project (unchanged since `001-remote-movie-catalog`). Integration tests live in
`tests/integration/` and are registered as `#[path = "integration/<file>.rs"] mod <name>;`
entries in `tests/integration.rs`. They drive the real binary via
`Command::new(env!("CARGO_BIN_EXE_jellyfin-catalog-export"))` against a `wiremock::MockServer`,
following `tests/integration/test_credential_leakage.rs` as the template (mocks for
`GET /Library/VirtualFolders`, `GET /Items`, `GET /Items/{id}/Images/Primary`).

---

## Phase 1: Setup

- [X] T001 Bump the package version from `0.1.0` to `0.1.1` in `Cargo.toml` and refresh `Cargo.lock` (`cargo update -p jellyfin-catalog-export --offline` or `cargo build`); the `Version="…"` field of the new header is taken from `env!("CARGO_PKG_VERSION")`, so tests in later phases expect `0.1.1`

---

## Phase 2: Foundational

**Not applicable** — every story changes `src/jellyfin/client.rs`, but each change is small and
self-contained; there is no shared prerequisite beyond T001.

---

## Phase 3: User Story 1 - Nightly export keeps working with legacy authorization off (Priority: P1) 🎯 MVP

**Goal**: Every request carries `Authorization: MediaBrowser Client="jellyfin-catalog-export", Version="0.1.1", Token="<key>"` and no legacy auth form (FR-001, FR-002).

**Independent Test**: `cargo test --test integration test_auth_header` passes; a mock server
that only answers requests with the standard header serves a full export (exit 0).

### Tests for User Story 1 ⚠️ write first, confirm they FAIL

- [X] T002 [US1] Create `tests/integration/test_auth_header.rs` with test `every_request_uses_standard_authorization_header`: start a `MockServer`; mount the three standard mocks (one library `{ "Name": "Movies", "ItemId": "lib-1", "CollectionType": "movies" }`, two items each with `ImageTags.Primary`, image responses with `Content-Type: image/jpeg`) each additionally constrained with `wiremock::matchers::header("Authorization", r#"MediaBrowser Client="jellyfin-catalog-export", Version="0.1.1", Token="test-key-123""#)`; run the binary with `--server-url <uri> --output-dir <tempdir>/site --api-key test-key-123`; assert exit success; then iterate `server.received_requests().await.unwrap()` and assert for each request: (a) the `Authorization` header equals the expected value exactly, (b) no header whose lowercase name is `x-emby-token`, `x-mediabrowser-token` or `x-emby-authorization`, or starts with `x-emby-` / `x-mediabrowser-`, (c) `request.url.query_pairs()` contains no key equal (case-insensitive) to `api_key` or `apikey`, (d) the full URL string does not contain `test-key-123`; also assert at least 4 requests were recorded (VirtualFolders, Items, 2 images)
- [X] T003 [US1] Add a second test in `tests/integration/test_auth_header.rs`, `api_key_from_env_var_is_sent_in_authorization_header`: same setup but pass the key via `.env("JELLYFIN_API_KEY", "env-key-456")` (and `.env_remove` nothing else; no `--api-key`), assert success and that every recorded request's `Authorization` header ends with `Token="env-key-456"` (FR-004: env var unchanged)
- [X] T004 [US1] Register the module in `tests/integration.rs`: `#[path = "integration/test_auth_header.rs"] mod test_auth_header;`; run `cargo test --test integration test_auth_header` and confirm both tests FAIL (0.1.0 sends `X-Emby-Token`)

### Implementation for User Story 1

- [X] T005 [US1] In `src/jellyfin/client.rs`: delete `const API_TOKEN_HEADER: &str = "X-Emby-Token";`; replace the `api_key: String` field of `JellyfinClient` with `auth_header: reqwest::header::HeaderValue` (doc comment: "Pre-built `Authorization` header value; marked sensitive so it is redacted from `Debug` output (research.md §2)"); in `JellyfinClient::new`, build `format!(r#"MediaBrowser Client="jellyfin-catalog-export", Version="{}", Token="{api_key}""#, env!("CARGO_PKG_VERSION"))`, convert with `HeaderValue::from_str`, call `set_sensitive(true)`, and store it. For now `.expect()` on conversion is NOT acceptable (it would panic with the value) — use a temporary `unwrap_or_else(|_| panic!("invalid API key"))` only until T013 makes `new` fallible, or do T013 together with this task. Do not send `Device`/`DeviceId`
- [X] T006 [US1] In `JellyfinClient::get` in `src/jellyfin/client.rs`, replace `.header(API_TOKEN_HEADER, &self.api_key)` with `.header(reqwest::header::AUTHORIZATION, self.auth_header.clone())`; leave `.query(query)` unchanged (no query parameter carries the key)
- [X] T007 [US1] Add a unit test module `#[cfg(test)] mod tests` at the bottom of `src/jellyfin/client.rs` asserting that a client built with key `abc` has `auth_header.to_str().unwrap() == r#"MediaBrowser Client="jellyfin-catalog-export", Version="0.1.1", Token="abc""#` (use `env!("CARGO_PKG_VERSION")` in the expectation) and `auth_header.is_sensitive()` is true, and that `format!("{:?}", auth_header)` does not contain `abc`
- [X] T008 [US1] Update the doc comments of `JellyfinClient` and `JellyfinClient::new` in `src/jellyfin/client.rs` to say the key is sent in the standard `Authorization: MediaBrowser …` header (see `specs/005-modern-auth-header/contracts/jellyfin-request-auth.md`); run `cargo test` — T002/T003/T007 and all pre-existing tests pass

**Checkpoint**: US1 complete — 0.1.1 authenticates with legacy authorization off. This alone unblocks the upgrade.

---

## Phase 4: User Story 2 - A rejected key is diagnosed clearly and safely (Priority: P2)

**Goal**: 401/403 on any request → exit 2, stderr names status + endpoint path + "rejected the API key", no key/headers/body; malformed key → exit 1 without echoing it (FR-005, research.md §3–§5).

**Independent Test**: `cargo test --test integration test_auth_rejected` passes.

### Tests for User Story 2 ⚠️ write first, confirm they FAIL

- [X] T009 [P] [US2] Create `tests/integration/test_auth_rejected.rs` with test `unauthorized_library_listing_exits_2_with_clear_message`: mock `GET /Library/VirtualFolders` → `ResponseTemplate::new(401).set_body_string("body-marker-should-not-be-printed")`; run binary with `--api-key secret-key-401`; assert exit code `2`, stdout empty, stderr contains `401`, `/Library/VirtualFolders` and `rejected the API key`, and stderr contains neither `secret-key-401`, `MediaBrowser`, `Authorization`, nor `body-marker-should-not-be-printed`
- [X] T010 [P] [US2] Add test `forbidden_items_request_exits_2_with_clear_message` in `tests/integration/test_auth_rejected.rs`: VirtualFolders returns the movie library (200), `GET /Items` → 403; assert exit `2`, stderr contains `403`, `/Items`, `rejected the API key`, and not the key
- [X] T011 [P] [US2] Add test `unauthorized_thumbnail_is_fatal_and_leaves_previous_output` in `tests/integration/test_auth_rejected.rs`: pre-create `<tempdir>/site/index.html` with content `previous`; VirtualFolders and Items succeed (one item with `ImageTags.Primary`), `GET /Items/1/Images/Primary` → 401; assert exit `2`, stderr contains `401`, `/Items/1/Images/Primary` and `rejected the API key`, and `<tempdir>/site/index.html` still reads `previous` and no staging directory remains next to it (compare with `site::generator::staging_dir_for` naming as used in `tests/integration/test_us3_resilience.rs`)
- [X] T012 [P] [US2] Add test `malformed_api_key_exits_1_without_echoing_it` in `tests/integration/test_auth_rejected.rs`: run with `--api-key 'bad"key\u{7}x'` (contains a double quote and a control char) against a mock server; assert exit code `1`, stderr contains `not allowed in an HTTP header`, stderr does not contain `bad"key`, and the mock server received 0 requests
- [X] T013 [US2] Register `#[path = "integration/test_auth_rejected.rs"] mod test_auth_rejected;` in `tests/integration.rs`; run `cargo test --test integration test_auth_rejected` and confirm T009–T012 FAIL

### Implementation for User Story 2

- [X] T014 [US2] Make `JellyfinClient::new` fallible in `src/jellyfin/client.rs`: add `#[derive(Debug)] pub struct InvalidApiKey;` with doc comment and a `Display` of `the Jellyfin API key contains characters that are not allowed in an HTTP header` (no key in the message; implement `std::error::Error`); `new` returns `Result<Self, InvalidApiKey>`, rejecting keys that contain `"` explicitly and any key for which `HeaderValue::from_str` fails; remove any temporary panic from T005
- [X] T015 [US2] In `src/lib.rs` `run`, replace `let client = JellyfinClient::new(base_url, api_key);` with a match that on `Err(e)` logs `log::error!("{e}")` and returns `EXIT_CONFIG_ERROR`
- [X] T016 [US2] Update `tests/unit/test_catalog_model.rs` helper `unused_client()` for the new `Result` return type of `JellyfinClient::new` (`.unwrap()` is fine in tests)
- [X] T017 [US2] Add variant `Unauthorized { status: u16, endpoint: String }` to `JellyfinError` in `src/jellyfin/client.rs`, with doc comments ("Jellyfin rejected the API key (HTTP 401 or 403)"; `endpoint` = "request URL path only — never the query string, headers or body"); `Display`: `Jellyfin rejected the API key: HTTP {status} {reason} on {endpoint}` where `reason` is `reqwest::StatusCode::from_u16(status).ok().and_then(|s| s.canonical_reason()).unwrap_or("")`
- [X] T018 [US2] In `JellyfinClient::get` in `src/jellyfin/client.rs`, capture `let endpoint = url.path().to_string();` before sending; when `response.status()` is `401` or `403`, return `JellyfinError::Unauthorized { status, endpoint }` WITHOUT reading the body; all other non-success statuses keep the existing `Api { status, body }` path
- [X] T019 [US2] Change `build_snapshot` in `src/catalog/model.rs` to return `Result<Vec<MovieEntry>, JellyfinError>`: convert the `filter_map` into a loop (or `map(...).collect::<Result<Vec<Option<_>>, _>>()`) so that an `Err(JellyfinError::Unauthorized { .. })` from `fetch_primary_image` returns early with that error, while every other thumbnail error keeps the existing `log::warn!("could not download thumbnail for '{}': {e}", …)` and omits the thumbnail; update the doc comment accordingly (auth rejection aborts, other failures are skipped)
- [X] T020 [US2] In `src/lib.rs` `run`, handle the new `build_snapshot` result: on `Err(e)` log `log::error!("could not download thumbnails from Jellyfin: {e}")`, remove the staging dir (`let _ = std::fs::remove_dir_all(&staging_dir);`) and return `EXIT_CONNECTION_ERROR`; update `tests/unit/test_catalog_model.rs` call sites of `build_snapshot` to `.unwrap()` the result
- [X] T021 [US2] Run `cargo test`; T009–T012 and all existing tests (notably `tests/integration/test_us3_resilience.rs`) pass

**Checkpoint**: US1 + US2 complete.

---

## Phase 5: User Story 3 - The key never leaks into logs or output (Priority: P2)

**Goal**: No occurrence of the key in stdout/stderr at `RUST_LOG=trace` or in generated files (NFR-001, FR-003).

**Independent Test**: `cargo test --test integration test_trace_log_leakage test_credential_leakage` passes.

### Tests for User Story 3

- [X] T022 [P] [US3] Create `tests/integration/test_trace_log_leakage.rs` with test `api_key_absent_from_trace_logs_on_success`: full successful export (standard three mocks, one item with image) run with `.env("RUST_LOG", "trace")` and `--api-key trace-secret-7a6b5c4d`, capturing output via `.output()`; assert success, that stderr is non-empty (sanity: trace logging is on), and that neither stdout nor stderr contains `trace-secret-7a6b5c4d`
- [X] T023 [P] [US3] Add test `api_key_absent_from_trace_logs_on_401` in `tests/integration/test_trace_log_leakage.rs`: `GET /Library/VirtualFolders` → 401, `RUST_LOG=trace`, same key; assert exit `2` and the key is absent from stdout and stderr
- [X] T024 [US3] Register `#[path = "integration/test_trace_log_leakage.rs"] mod test_trace_log_leakage;` in `tests/integration.rs`; run the tests. They are expected to PASS given US1's `set_sensitive(true)` (they are regression guards for NFR-001); if either fails, find the logging source with `RUST_LOG=trace` output and fix it in `src/jellyfin/client.rs` before continuing
- [X] T025 [US3] Verify `tests/integration/test_credential_leakage.rs` (FR-003/SC-002 regression guard) still passes unchanged; add a one-line module doc note referencing `specs/005-modern-auth-header/spec.md` FR-003 alongside the existing plan.md reference

**Checkpoint**: All user stories complete.

---

## Phase 6: Polish & Release

- [X] T026 Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`; fix any findings
- [X] T027 [P] Check `README.md` and `specs/001-remote-movie-catalog/contracts/cli-interface.md` still describe the behaviour accurately (exit code 2 already covers "API key rejected"; no edits expected) and confirm no remaining reference to `X-Emby-Token` with `grep -rn "X-Emby" src tests README.md`
- [X] T028 Build the image locally and run `scripts/docker-smoke-test.sh linux/amd64` to confirm NFR-003 (same base image, `nobody` user, entrypoint)
- [ ] T029 Open a PR referencing `specs/005-modern-auth-header/spec.md`; after merge, tag `v0.1.1` and push it so `.github/workflows/docker-publish.yml` publishes `docker.io/cwiesbaum/jellyfin-catalog-export:0.1.1` (quickstart.md §3); confirm `0.1.0` digest is unchanged
- [ ] T030 Hand off rollout to the infrastructure repo per `specs/005-modern-auth-header/quickstart.md` §4: set `jellyfin_search_export_image` to `:0.1.1`, run the playbook, then Wave 3 upgrade to Jellyfin 12.4, run `jellyfin-search-run.service` and verify SC-003 (operator task, outside this repo)

---

## Dependencies & Execution Order

- **T001** first (tests assert `Version="0.1.1"`).
- **US1 (T002–T008)** depends on T001. MVP.
- **US2 (T009–T021)** depends on US1 (edits the same `client.rs` code; T014 replaces T005's temporary error handling).
- **US3 (T022–T025)** depends on US1 (the sensitive header) and, for T023, on US2's 401 handling; test writing (T022/T023) can start in parallel with US2.
- **Polish (T026–T030)** after all stories; T029 → T030 strictly sequential.

Within each story: tests → confirm failing → implementation → green.

## Parallel Opportunities

- T009–T012 are all in one new file but independent test functions; one author can write them together, or split by function.
- T022/T023 (new file) can be written in parallel with US2 implementation (T014–T020).
- T027 is independent of T028.

```text
# Example: while US2 implementation (T014–T020) is in progress
Agent A: T017–T018 (client.rs error variant + mapping)
Agent B: T022–T023 (tests/integration/test_trace_log_leakage.rs)
```

## Implementation Strategy

1. **MVP = US1** (T001–T008): already enough to unblock the Jellyfin upgrade; could be released alone as 0.1.1 if time is short, but the planned release includes all three stories.
2. Add US2 for clean diagnostics, then US3 regression guards.
3. Release once (`v0.1.1`); `0.1.0` stays published unchanged.
