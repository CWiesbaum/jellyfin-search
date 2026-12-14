# Changelog

## 0.1.1

**Improved authentication**

- The exporter now authenticates to Jellyfin with the standard, current authorization method. This keeps it working with the latest Jellyfin releases, including setups that have turned off legacy authentication.
- Authentication problems are now reported more clearly. If Jellyfin rejects the API key, the run stops with exit code `2` and a short message, and a previously published site is left untouched.
- The API key stays out of command output, logs and the generated site.

**Upgrading**

Nothing changes in how you run the tool. All flags, environment variables and exit codes work as before. Docker users can pull `0.1.1` or `latest`.
