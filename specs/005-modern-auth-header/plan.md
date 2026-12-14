# Implementation Plan: Standard Jellyfin Authorization Header (no legacy auth)

**Branch**: `005-modern-auth-header` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/005-modern-auth-header/spec.md`

## Summary

Replace the single legacy `X-Emby-Token: <key>` header that `JellyfinClient::get` attaches to
every request with Jellyfin's standard
`Authorization: MediaBrowser Client="jellyfin-catalog-export", Version="<crate version>", Token="<key>"`
header, built once when the client is constructed and marked sensitive so it is redacted from
any `Debug`/log output. Add a dedicated `JellyfinError::Unauthorized { status, endpoint }`
variant for 401/403 that renders "API key rejected" with the status and endpoint path but no
body, and make a 401/403 on a thumbnail download fatal (exit 2) instead of a skipped poster.
Ship as PATCH release 0.1.1 through the existing tag-triggered publish workflow. No CLI,
exit-code, output-layout or image changes. Rollout on black-vault happens in the
infrastructure repo (see [quickstart.md](./quickstart.md) §4).

Single-file core change: `src/jellyfin/client.rs` (plus a small change in
`src/catalog/model.rs` to propagate auth errors from thumbnail downloads, and the version bump
in `Cargo.toml`/`Cargo.lock`).

## Technical Context

**Language/Version**: Rust, edition 2024 (unchanged).

**Primary Dependencies**: `reqwest` 0.13 (blocking), whose re-exported
`reqwest::header::HeaderValue` provides `set_sensitive(true)`; no new dependencies. Tests use
the existing `wiremock` + `tokio` + `tempfile` dev-dependencies.

**Storage**: N/A (files in `--output-dir`, unchanged).

**Testing**: `cargo test` — new integration tests in `tests/integration/` driving the real
binary against a `wiremock` mock server (same pattern as `test_credential_leakage.rs`); unit
test for header-value construction in `src/jellyfin/client.rs`.

**Target Platform**: Linux container (Alpine, static musl binary; amd64 + arm64 as today).

**Project Type**: CLI tool.

**Performance Goals**: N/A — one extra header per request; no measurable change.

**Constraints**: API key never in logs (any `RUST_LOG` level), stdout/stderr, or output files;
public CLI contract (`specs/001-remote-movie-catalog/contracts/cli-interface.md`) unchanged;
`v0.1.0` image tag must not be overwritten (already enforced by
`scripts/check-tag-not-published.sh`).

**Scale/Scope**: ~1 source file materially changed, ~3 new test files.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Assessment | Status |
|---|---|---|
| I. Test-First | Every behaviour change gets a failing test first: header present / legacy forms absent (fails today — 0.1.0 sends `X-Emby-Token`), 401/403 message (fails today — message is generic and includes body), `RUST_LOG=trace` leak test, thumbnail-401-is-fatal test. Existing leakage test kept as regression guard for FR-003. | PASS |
| II. Simplicity & YAGNI | Header built once as a `HeaderValue` field; no auth abstraction, no config flag for header style, no fallback to legacy header, no `Device`/`DeviceId`. | PASS |
| III. Code Review | Delivered as a PR referencing this spec. | PASS |
| IV. Observability | 401/403 now produce a specific, actionable error (status + endpoint + "API key rejected") instead of a generic HTTP error. | PASS |
| V. SemVer | Wire-level auth change with no public CLI/exit-code/output change → PATCH (0.1.0 → 0.1.1). The thumbnail-401 behaviour change only affects a case that previously produced a broken catalogue; treated as a fix. | PASS |

Post-design re-check (after Phase 1): unchanged — PASS. No Complexity Tracking entries.

## Project Structure

### Documentation (this feature)

```text
specs/005-modern-auth-header/
├── spec.md
├── plan.md              # This file
├── research.md          # Phase 0 output
├── data-model.md        # Phase 1 output
├── quickstart.md        # Phase 1 output
├── contracts/
│   └── jellyfin-request-auth.md   # Outbound auth wire contract + error-message contract
├── checklists/
│   └── requirements.md
└── tasks.md             # Phase 2 output (/speckit-tasks — not created here)
```

### Source Code (repository root)

```text
src/
├── jellyfin/
│   └── client.rs        # CHANGED: Authorization header, sensitive value, Unauthorized error
├── catalog/
│   └── model.rs         # CHANGED: 401/403 on thumbnail download propagates instead of warn+skip
└── lib.rs               # CHANGED (small): handle malformed-key error (exit 1) and the new
                         #   build_snapshot error path (exit 2); no exit-code meanings change

tests/
├── integration/
│   ├── test_auth_header.rs          # NEW: SC-001 — every request has the standard header,
│   │                                #   none has legacy headers / key query params
│   ├── test_auth_rejected.rs        # NEW: FR-005 — 401 and 403 (listing + thumbnail) → exit 2,
│   │                                #   message names status + endpoint, no key/headers/body
│   ├── test_trace_log_leakage.rs    # NEW: SC-004 — RUST_LOG=trace run, key absent from
│   │                                #   stdout/stderr
│   └── test_credential_leakage.rs   # UNCHANGED: SC-002 regression guard
└── integration.rs       # CHANGED: register the new test modules

Cargo.toml / Cargo.lock  # CHANGED: version 0.1.0 → 0.1.1
```

**Structure Decision**: Existing single-project layout; changes are confined to the Jellyfin
client module and its one caller that swallowed errors. No new modules.

## Implementation Approach

1. **Tests first** (red): add the three new integration test files. The header test mounts
   mocks that only match when `Authorization` equals the expected value (wiremock `header`
   matcher) and afterwards inspects `server.received_requests()` for forbidden headers and
   query params. Confirm they fail against the current code.
2. **Header** (`client.rs`): remove `API_TOKEN_HEADER`. In `JellyfinClient::new`, build
   `MediaBrowser Client="jellyfin-catalog-export", Version="{CARGO_PKG_VERSION}", Token="{key}"`
   as a `HeaderValue`, call `set_sensitive(true)`, and store it instead of the raw `api_key`
   `String`. `get` sends it via `.header(AUTHORIZATION, self.auth_header.clone())`. Query
   parameters stay exactly as today (none of them carry the key).
3. **Malformed key**: `new` becomes fallible (`Result<Self, InvalidApiKey>`) when the key
   contains `"` or bytes not valid in a header value; `run` maps that to `EXIT_CONFIG_ERROR`
   with a message that does not echo the key (research.md §4).
4. **Auth errors**: in `get`, map 401/403 to
   `JellyfinError::Unauthorized { status, endpoint }` where `endpoint` is the request path
   (`url.path()`, no query string), without reading the body. Display:
   `Jellyfin rejected the API key: HTTP 401 Unauthorized on /Library/VirtualFolders`. Other
   statuses keep the existing `Api { status, body }` path.
5. **Thumbnail auth failures**: `build_snapshot` returns `Result<Vec<_>, JellyfinError>`,
   returning early on `Unauthorized`; other thumbnail errors keep today's warn-and-skip.
   `run` maps the error to `EXIT_CONNECTION_ERROR` and removes the staging dir, so the
   published output stays untouched.
6. **Version bump**: `Cargo.toml` → `0.1.1`, refresh `Cargo.lock`. Release by pushing tag
   `v0.1.1`; the existing workflow's `check-version-matches-tag.sh` and
   `check-tag-not-published.sh` guarantee consistency and immutability (NFR-003).
7. `README.md` needs no change: it documents the CLI flags and exit codes, which stay the same,
   and says nothing about how the key is sent.

## Complexity Tracking

No violations — section intentionally empty.
