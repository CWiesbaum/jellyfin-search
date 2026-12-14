# Contract: Outbound Jellyfin Request Authentication

Applies to **every** HTTP request the export sends to `--server-url` (currently
`GET Library/VirtualFolders`, `GET Items`, `GET Items/{id}/Images/Primary`, and any future
endpoint).

## MUST send

```text
Authorization: MediaBrowser Client="jellyfin-catalog-export", Version="<crate version>", Token="<JELLYFIN_API_KEY>"
```

- `<crate version>` is the `Cargo.toml` package version (`0.1.1` for this release).
- `<JELLYFIN_API_KEY>` is the value of `--api-key`, or `JELLYFIN_API_KEY` if the flag is absent.
- No `Device` or `DeviceId` fields.

## MUST NOT send

| Form | Kind |
|---|---|
| `X-Emby-Token` | header |
| `X-MediaBrowser-Token` | header |
| `X-Emby-Authorization` | header |
| `api_key`, `ApiKey` (any case) | query parameter |

The API key MUST NOT appear anywhere in the request URL.

## Response handling for authentication failures

| Response | Behaviour |
|---|---|
| `401` or `403` on any request | Abort the run; exit code `2`; `--output-dir` untouched |

stderr carries one `error`-level line of the form:

```text
[… ERROR jellyfin_catalog_export] <context>: Jellyfin rejected the API key: HTTP 401 Unauthorized on /Library/VirtualFolders
```

The line MUST contain the status code, the endpoint path and the words "rejected the API
key". It MUST NOT contain the API key, any request header, or the response body. stdout
stays empty (per `specs/001-remote-movie-catalog/contracts/cli-interface.md`).

## Logging

At every `RUST_LOG` level, including `trace`, neither stdout nor stderr contains the API key.

## Unchanged

CLI arguments, `RUST_LOG` handling, exit-code meanings and output layout are defined by
`specs/001-remote-movie-catalog/contracts/cli-interface.md` and
`contracts/movie-data-schema.md` and do not change in this feature.

## Verification

| Clause | Test |
|---|---|
| MUST send / MUST NOT send | `tests/integration/test_auth_header.rs` |
| 401/403 handling | `tests/integration/test_auth_rejected.rs` |
| Logging | `tests/integration/test_trace_log_leakage.rs` |
| Output contains no key | `tests/integration/test_credential_leakage.rs` (existing) |
