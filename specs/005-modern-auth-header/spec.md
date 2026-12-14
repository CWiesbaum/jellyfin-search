# Feature Specification: Standard Jellyfin Authorization Header (no legacy auth)

**Feature Branch**: `005-modern-auth-header`

**Created**: 2026-12-14

**Status**: Draft

**Input**: User description: "jellyfin-catalog-export without legacy auth headers — release 0.1.1 so the nightly export keeps working after the black-vault Jellyfin upgrade 10.11.11 → 12.4, which switches `EnableLegacyAuthorization` off." (Full requirements document: component `docker.io/cwiesbaum/jellyfin-catalog-export`, current 0.1.0, target 0.1.1, dated 2026-12-14.)

## Background

Jellyfin 12.0 disables "legacy authorization" by default, and a migration switches it off on
upgraded servers through the `EnableLegacyAuthorization` server setting (jellyfin/jellyfin
PR #15559, re-applied by #16992). The Jellyfin developers plan to remove the legacy methods
entirely in a later release. On black-vault the setting is currently `true`; the upgrade sets
it to `false`.

Version 0.1.0 of the export sends its API key only in the `X-Emby-Token` request header
(confirmed in source: `src/jellyfin/client.rs`, `API_TOKEN_HEADER`). Third-party clients report
that Jellyfin 12 rejects `X-Emby-Token`, `X-MediaBrowser-Token`, `X-Emby-Authorization` and the
`api_key` query parameter while legacy authorization is off. Jellyfin's release notes don't list
these forms, so this is strong evidence rather than confirmed fact. The fix moves to the
standard header regardless, so the diagnosis is not verified separately; SC-003 verifies
the fix on Jellyfin 12.4.

Expected effect without this change: after the upgrade every API call fails with 401, the
nightly `jellyfin-search-run.service` fails before rclone runs, and the published search site
stops updating.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Nightly export keeps working with legacy authorization off (Priority: P1)

The operator of black-vault upgrades Jellyfin to 12.4. The nightly export job keeps
producing a fresh catalogue, and the published
search site keeps showing the current library, without any change to how the job is invoked.

**Why this priority**: This is the whole point of the release — it unblocks the Jellyfin
upgrade. Without it, the search site silently goes stale.

**Independent Test**: Run the export against a mock Jellyfin server that only accepts the
standard `Authorization: MediaBrowser Token="…"` header; it succeeds. Then run it against
black-vault's Jellyfin 12.4; it succeeds.

**Acceptance Scenarios**:

1. **Given** Jellyfin 12.4 (legacy authorization off) and a valid API key, **When**
   the export runs with the same arguments and environment as 0.1.0, **Then** it exits 0 and
   writes the full catalogue to the output directory.
2. **Given** any run of the export, **When** a mock server records every request, **Then**
   every request carries `Authorization: MediaBrowser Token="<key>"` and none carries
   `X-Emby-Token`, `X-MediaBrowser-Token`, `X-Emby-Authorization`, or an `api_key`/`ApiKey`
   query parameter.

---

### User Story 2 - A rejected key is diagnosed clearly and safely (Priority: P2)

When the server rejects the API key (revoked, wrong, or an auth scheme mismatch), the
operator reads the systemd journal and immediately sees that the key was rejected, by which
endpoint, with which status — without the key itself ever being written to the journal.

**Why this priority**: The upgrade is exactly the moment an auth failure is most likely; a
clear message turns an outage into a one-line diagnosis. Not leaking the key is a hard
security requirement.

**Independent Test**: Run against a mock server returning 401 (and separately 403) and
check the exit code and stderr.

**Acceptance Scenarios**:

1. **Given** a server that answers 401, **When** the export runs, **Then** it exits with the
   existing connection/authentication exit code (2), and stderr names the status (401), the
   endpoint path, and states that the API key was rejected.
2. **Given** the same setup with 403, **Then** the same behaviour applies with status 403.
3. **Given** any auth failure, **Then** neither the API key nor any request header appears in
   stdout or stderr, and the previously published output directory is left untouched.

---

### User Story 3 - The key never leaks into logs or output (Priority: P2)

The operator may raise `RUST_LOG` to `trace` while debugging, and the generated site is
published publicly. In neither place does the API key appear.

**Why this priority**: The site is public and journal logs are long-lived; a leaked key grants
full Jellyfin API access.

**Independent Test**: Run a full export with `RUST_LOG=trace` and a distinctive key; search
stdout, stderr and every file under the output directory for the key.

**Acceptance Scenarios**:

1. **Given** `RUST_LOG=trace`, **When** a full export runs, **Then** the key does not appear
   in stdout or stderr (including HTTP client debug output).
2. **Given** a completed export, **When** every generated file (HTML, JSON, images) is
   searched for the key, **Then** nothing is found.

---

### Edge Cases

- Thumbnail download rejected with 401/403 after the library listing succeeded: treated as an
  authentication failure (exit 2, previous output untouched), not as a skipped thumbnail —
  it means the key is not accepted.
- API key containing characters that are not valid in an HTTP header value (e.g. control
  characters or a `"`): the export exits with the configuration error code (1) and a message
  saying the key is malformed, without printing it.
- Server returns 401 with a response body: the body is not needed for diagnosis and is not
  printed (it could echo request data).
- Non-auth HTTP errors (404, 500): reported exactly as in 0.1.0.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Every HTTP request to the Jellyfin server MUST send
  `Authorization: MediaBrowser Token="<JELLYFIN_API_KEY>"`. The header MAY also carry
  `Client="jellyfin-catalog-export"` and `Version="<crate version>"`. If `Device`/`DeviceId`
  are sent, they MUST be fixed values so no new device entry is created per run.
- **FR-002**: The export MUST NOT send the `X-Emby-Token`, `X-MediaBrowser-Token` or
  `X-Emby-Authorization` headers, and MUST NOT send the API key as a query parameter
  (`api_key` or `ApiKey`) on any request.
- **FR-003**: The generated site (HTML, JSON, image files and image URLs) MUST NOT contain the
  API key. Images MUST be served from the generated output, not from authenticated Jellyfin
  URLs. (Verified for 0.1.0: posters are already downloaded into the output directory and
  referenced by relative path; this requirement is kept as a regression guard.)
- **FR-004**: The external interface MUST stay unchanged: CLI arguments (`--server-url`,
  `--output-dir`, `--library-name`, `--api-key` and its `JELLYFIN_API_KEY` env var),
  `RUST_LOG` handling, exit codes, and output directory layout. The black-vault run script
  `jellyfin-search-run.sh.j2` MUST keep working without changes.
- **FR-005**: When any request gets 401 or 403, the export MUST exit non-zero (exit code 2,
  per the existing contract) with a message that names the status and the endpoint and says
  the API key was rejected. The message MUST NOT include the key or request headers.

### Non-Functional Requirements

- **NFR-001 (Secrets)**: The API key MUST NOT appear in logs at any `RUST_LOG` level,
  including `trace` and HTTP client debug output.
- **NFR-002 (Compatibility)**: The export MUST work against Jellyfin 12.4 with
  `EnableLegacyAuthorization=false`.
- **NFR-003 (Image)**: Base image, architectures and container user handling stay the same as
  0.1.0. The release is published as the immutable tag `0.1.1`; `0.1.0` MUST NOT be
  overwritten.

### Key Entities

- **API key**: The secret supplied via `--api-key` / `JELLYFIN_API_KEY`. Used only to build
  the `Authorization` header; never logged, never written to output.
- **Authorization header**: The single credential-carrying element of every request, in
  Jellyfin's standard `MediaBrowser` scheme.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In the automated test suite, 100% of requests to the mock server carry the
  standard authorization header, and 0 carry any legacy header or key query parameter.
- **SC-002**: Searching all generated output for the API key yields 0 matches.
- **SC-003**: On Jellyfin 12.4 after the upgrade, the nightly service succeeds and the
  published site shows the current catalogue.
- **SC-004**: A full run with `RUST_LOG=trace` produces 0 occurrences of the API key in
  stdout/stderr.
- **SC-005**: The black-vault run script works with 0.1.1 with no edits other than the image
  tag variable.

## Rollout

1. Release `docker.io/cwiesbaum/jellyfin-catalog-export:0.1.1` (this repo: version bump +
   `v0.1.1` tag through the existing publish workflow).
2. Set `jellyfin_search_export_image` in
   `ansible/black-vault/jellyfin_search/defaults/main.yaml` to
   `docker.io/cwiesbaum/jellyfin-catalog-export:0.1.1`.
3. Run the playbook.
4. Upgrade Jellyfin to `lscr.io/linuxserver/jellyfin:12.4ubu2604-ls63` (Wave 3 of the
   container update plan), run `jellyfin-search-run.service` and verify SC-003.

## Out of Scope

- Moving from the API key to user login or Quick Connect.
- Any change to the rclone sync step or the search site's front end.
- Switching `EnableLegacyAuthorization` back on permanently (only a short-term fallback if
  0.1.1 isn't ready when the upgrade happens).

## Assumptions

- The `ansible/black-vault/...` files live in the infrastructure repository, not in this one;
  rollout steps 2–4 and SC-003 are performed and verified there by the operator.
- Jellyfin 10.11.x already accepts the `MediaBrowser Token="…"` header form (it has been the
  documented standard since 10.x), so deploying 0.1.1 before the upgrade does not interrupt
  the nightly runs. This is not verified separately.
- `Device`/`DeviceId` are omitted: they are optional with API-key auth, and omitting them
  avoids any device-entry churn.
- "Architecture (amd64)" in the requirements describes what black-vault consumes; the existing
  multi-arch (amd64 + arm64) publishing stays as it is, which satisfies "unchanged".
- This is a PATCH release (0.1.0 → 0.1.1): no public interface changes.
