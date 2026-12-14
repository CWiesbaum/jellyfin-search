# Quickstart: Validating the Standard Authorization Header (0.1.1)

## 1. Automated checks (this repo)

```sh
cargo test
cargo clippy --all-targets -- -D warnings
```

Expected: all tests pass, including the new ones listed in
[contracts/jellyfin-request-auth.md](./contracts/jellyfin-request-auth.md#verification).
These cover spec SC-001, SC-002 and SC-004 and the FR-005 error message.

Before implementation, `test_auth_header`, `test_auth_rejected` and the thumbnail-401 case
must fail (Constitution I).

## 2. Manual smoke test against a mock or dev server

```sh
KEY=leak-check-$(date +%s)
RUST_LOG=trace JELLYFIN_API_KEY=$KEY \
  cargo run -- --server-url http://<jellyfin>:8096 --output-dir /tmp/site 2> /tmp/stderr.log
grep -c "$KEY" /tmp/stderr.log            # expect 0 (SC-004)
grep -rc "$KEY" /tmp/site | grep -v ':0'  # expect no output (SC-002)
```

With an invalid key, expect exit code `2` and a stderr line containing
`Jellyfin rejected the API key: HTTP 401`.

## 3. Release

1. Merge the PR with `Cargo.toml` at `0.1.1`.
2. `git tag v0.1.1 && git push origin v0.1.1`.
3. The "Publish Docker image" workflow verifies the version, refuses to overwrite an existing
   tag, smoke-tests, and pushes `docker.io/cwiesbaum/jellyfin-catalog-export:0.1.1`.
4. Check that `0.1.0` still has its old digest:
   `docker buildx imagetools inspect docker.io/cwiesbaum/jellyfin-catalog-export:0.1.0`.

## 4. Rollout on black-vault (infrastructure repo)

1. Set `jellyfin_search_export_image: docker.io/cwiesbaum/jellyfin-catalog-export:0.1.1` in
   `ansible/black-vault/jellyfin_search/defaults/main.yaml`; leave
   `templates/jellyfin-search-run.sh.j2` unchanged (SC-005). Run the playbook.
2. **SC-003**: upgrade to `lscr.io/linuxserver/jellyfin:12.4ubu2604-ls63` (Wave 3). Run
   `systemctl start jellyfin-search-run.service`; it succeeds (check
   `journalctl -u jellyfin-search-run.service`), rclone runs, and the published site shows the
   current catalogue (e.g. a recently added movie is searchable).
3. On the published site, grep the downloaded HTML for the API key → no match.

**Fallback** if 0.1.1 is not ready at upgrade time: temporarily set
`EnableLegacyAuthorization=true` on 12.4 (out of scope as a permanent state).
