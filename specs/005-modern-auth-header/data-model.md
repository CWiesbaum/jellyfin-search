# Data Model: Standard Jellyfin Authorization Header

No persisted data and no output-schema changes
(`specs/001-remote-movie-catalog/contracts/movie-data-schema.md` is unchanged). The
in-memory changes are:

## JellyfinClient (changed)

| Field | 0.1.0 | 0.1.1 |
|---|---|---|
| `base_url: Url` | unchanged | unchanged |
| `api_key: String` | raw key, sent as `X-Emby-Token` | **removed** |
| `auth_header: HeaderValue` | — | **new**: full `MediaBrowser Client="…", Version="…", Token="…"` value, `is_sensitive() == true` |
| `http: Client` | unchanged | unchanged |

**Validation**: constructed only through `JellyfinClient::new`, which rejects keys that
contain `"` or bytes invalid in a header value (research.md §4).

**Lifecycle**: built once per run; the key is never stored elsewhere in the client.

## JellyfinError (changed)

| Variant | Change | Display |
|---|---|---|
| `Request(reqwest::Error)` | unchanged | `request failed: …` |
| `Api { status, body }` | now only for non-2xx statuses other than 401/403 | unchanged |
| `Unauthorized { status: u16, endpoint: String }` | **new** | `Jellyfin rejected the API key: HTTP <status> <reason> on <endpoint>` |
| `LibraryNotFound(String)` | unchanged | unchanged |
| `NoMovieLibrary` | unchanged | unchanged |

`endpoint` = request URL path only (e.g. `/Items/abc/Images/Primary`); never the query
string, headers or body.

## Error → exit code mapping (unchanged meanings)

| Condition | Exit code |
|---|---|
| Key missing, or key malformed (new: research.md §4) | 1 |
| `Unauthorized` from library lookup, item fetch, **or thumbnail download** (thumbnail case new) | 2 |
| Any other Jellyfin/connection error during library lookup or item fetch | 2 |
| Non-auth thumbnail error | 0 (warning logged, thumbnail omitted — unchanged) |
| Output write error | 3 |
