# Research: Standard Jellyfin Authorization Header

All Technical Context items were known; this file records the design decisions and the
evidence behind them.

## §1 Header format

**Decision**: Send
`Authorization: MediaBrowser Client="jellyfin-catalog-export", Version="<CARGO_PKG_VERSION>", Token="<key>"`
on every request.

**Rationale**: This is the authorization scheme Jellyfin's own clients use and the one its
`AuthorizationContext` parses in both 10.x and 12.x. Jellyfin 12's
`EnableLegacyAuthorization=false` turns off only the legacy carriers (`X-Emby-Token`,
`X-MediaBrowser-Token`, `X-Emby-Authorization`, `api_key`/`ApiKey` query parameters); the
`Authorization: MediaBrowser …` header is the surviving standard form. `Client` and `Version`
are optional (FR-001) but cheap and make the export identifiable in Jellyfin's activity log.
Field order is irrelevant to Jellyfin's parser; `Token` is placed last by convention.

**Alternatives considered**:
- *Keep `X-Emby-Token` and also send `Authorization`*: rejected — FR-002 forbids legacy
  headers outright.
- *`Authorization: MediaBrowser Token="…"` only*: valid; rejected in favour of adding
  `Client`/`Version` for log identifiability at zero cost.
- *`Device`/`DeviceId`*: omitted. With an API key the server does not need them, and omitting
  them rules out per-run device entries (FR-001).

**Residual uncertainty**: That Jellyfin 12 rejects the legacy forms comes from third-party
reports, not release notes. This does not affect the design (the standard header works on
both versions either way). The diagnosis is not verified separately; SC-003 checks the fix on
Jellyfin 12.4.

## §2 Keeping the key out of logs (NFR-001)

**Decision**: Build the header once in `JellyfinClient::new` as a `reqwest::header::HeaderValue`,
call `set_sensitive(true)`, and store only that value (drop the raw `api_key: String` field).

**Rationale**:
- `HeaderValue`'s `Debug` impl prints `Sensitive` for sensitive values, so any `{:?}` of a
  request/headers (reqwest's own `log` output at debug/trace, or a future debug print) is
  redacted. HTTP/2 HPACK also never indexes sensitive values (irrelevant here, but correct).
- The project logs through `log` + `env_logger`. `hyper`/`h2` emit through `tracing`, and
  `tracing` is compiled without its `log` feature in `Cargo.lock`, so their events never reach
  `env_logger` at any `RUST_LOG` level. reqwest's own `log` lines contain the URL and status,
  never header values.
- The key never appears in URLs (no query parameter), so `reqwest::Error`'s `Display`, which
  includes the URL, cannot leak it.
- Not keeping a separate `String` copy removes the easiest way to leak it by accident later.

**Verification**: An integration test (`test_trace_log_leakage.rs`) runs the full binary with
`RUST_LOG=trace` and a distinctive key against a mock server, including a 401 run, and asserts
the key appears in neither stdout nor stderr. This catches regressions regardless of which
crate would log.

**Alternatives considered**: A custom redacting logger or wrapper type around the key —
rejected (YAGNI); `set_sensitive` plus the leak test cover the requirement.

## §3 Auth-failure reporting (FR-005)

**Decision**: New variant `JellyfinError::Unauthorized { status: u16, endpoint: String }`,
produced in `JellyfinClient::get` for 401 and 403. `endpoint` is `url.path()` (no query
string, no host). The response body is not read or printed. Display text:

```text
Jellyfin rejected the API key: HTTP 401 Unauthorized on /Library/VirtualFolders
```

(`403 Forbidden` analogous; reason phrase from `StatusCode::canonical_reason`.)
`run` logs it through the existing `log::error!` call sites, prefixed by their context
("could not find a movie library on the Jellyfin server: …"), and returns exit code 2 —
unchanged meaning per `contracts/cli-interface.md` ("API key rejected").

**Rationale**: Path only (no host) is enough to identify the endpoint and avoids printing
the operator's internal URL twice; the body can echo request data and adds nothing to the
diagnosis.

**Alternatives considered**: New dedicated exit code for auth errors — rejected (FR-004, exit
codes unchanged; 2 already means "connection or authentication error").

## §4 Malformed API key

**Decision**: If the key contains `"` or any byte not valid in a header value (control
characters, non-visible ASCII), `JellyfinClient::new` returns an error and `run` exits with
code 1 (configuration error), logging `the Jellyfin API key contains characters that are not
allowed in an HTTP header` — without the key.

**Rationale**: `HeaderValue::from_str` would otherwise fail (0.1.0 would have failed inside
reqwest at send time with a less clear error). A `"` would break the quoted-string syntax.
Jellyfin API keys are 32 hex characters, so this never triggers for a real key. Exit 1
matches the existing meaning "configuration/argument error".

## §5 Thumbnail requests and FR-003

**Finding**: 0.1.0 already downloads every poster through the authenticated client
(`fetch_primary_image`) and writes it to `images/<id>.<ext>` in the output; the HTML refers to
it by relative path. No Jellyfin URL and no token ends up in the output. The existing test
`tests/integration/test_credential_leakage.rs` already asserts the key is absent from every
generated file. FR-003 therefore needs no code change; the test stays as a regression guard.

**Decision on 401/403 during thumbnail download**: Fatal (exit 2, output untouched). Today a
failed thumbnail download is logged and skipped. For auth failures this would publish a
catalogue with no posters and exit 0, hiding the problem — contrary to FR-005 ("When a
request gets 401 or 403, the export exits non-zero"). Other thumbnail failures (404, 5xx,
network) keep the warn-and-skip behaviour.

## §6 Release and immutability (NFR-003)

**Decision**: Bump `Cargo.toml` to `0.1.1`; push tag `v0.1.1`. Nothing else in the pipeline
changes.

**Rationale**: The existing workflow (`specs/003-docker-image-publish/`) already builds the
same Alpine image with the same `nobody` user, verifies the tag matches `Cargo.toml`
(`scripts/check-version-matches-tag.sh`), refuses to overwrite an existing tag
(`scripts/check-tag-not-published.sh`), and publishes amd64 + arm64. `0.1.0` stays as is.
