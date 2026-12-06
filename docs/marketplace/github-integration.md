# Marketplace: GitHub integration

Crate: `crates/embersync-market`. GitHub is the only host; there is no EmberSync server.

## Sources

| What | Where |
|---|---|
| Plugin catalogue | `https://raw.githubusercontent.com/Domin-Studio/EmberSync-Marketplace/main/plugins/catalogue.json` |
| Theme catalogue | `https://raw.githubusercontent.com/Domin-Studio/EmberSync-Marketplace/main/themes/catalogue.json` |
| Packages | GitHub Release assets in each author's own repository |
| Upstream release check | `https://api.github.com/repos/{owner}/{repo}/releases/latest` |
| Reports | issues on `Domin-Studio/EmberSync-Marketplace` |

## Network behaviour

- **On demand only.** The UI contacts GitHub when the user opens the Marketplace, presses Refresh
  or opens Updates. The background service never uses the network.
- **Allow-list.** Every request *and every redirect* must be `https://` to `github.com`,
  `api.github.com`, `raw.githubusercontent.com`, `objects.githubusercontent.com`,
  `release-assets.githubusercontent.com` or `avatars.githubusercontent.com`. Redirects are followed
  manually (max 5) after the check; URLs with credentials or ports are refused.
- **Caching.** Responses are cached in `%LOCALAPPDATA%\EmberSync\cache\market\` with their ETag.
  Within 15 minutes the cache is used without any request; after that the request carries
  `If-None-Match`, and a `304` reuses the cache (and doesn't count against GitHub's API limit).
- **Rate limits.** `403`/`429` with `x-ratelimit-remaining: 0` stores the reset time; until then no
  API request is sent and cached data is shown with a notice.
- **Retries.** Network errors and `5xx` retry 3 times with exponential backoff (~0.5 s, 1 s, 2 s)
  plus jitter.
- **No credentials.** No token is embedded or sent; only public repositories work.
- **TLS** via rustls with the Windows certificate store (platform verifier).

## Verified downloads

1. The catalogue entry pins `release.sha256` and `release.size`.
2. The download is capped at `size` (max 20 MB) and its SHA-256 must match before the bytes are used.
3. The package is then fully validated locally (see [plugins/sideloading.md](../plugins/sideloading.md)),
   and its manifest `id`/`version` must equal the listing's.
4. Only then does the user see the permission review.

Releases found upstream but not yet in the catalogue are only installable if GitHub publishes an
asset digest (`sha256:` in the API); otherwise EmberSync refuses them.

## Catalogue schema

```json
{ "schema": 1, "kind": "plugins" | "themes", "generated": "YYYY-MM-DD", "entries": [ Entry, … ] }
```

`Entry` fields: `id`, `name`, `author`, `description`, `category`, `repository` (`owner/repo`),
`status` (`verified` | `community` | `unverified`), `featured`, `tags`, `screenshots` (GitHub URLs),
`permissions`, `dependencies`, `min_embersync`, `release { version, tag, asset, sha256, size,
published, changelog }`, `install_notes`, `stars` (optional; the only popularity signal shown, and
only when present).

Malformed entries are dropped individually; one bad entry never hides the others. Duplicate IDs keep
the first.

## Tests

`crates/embersync-market/src/tests.rs` covers the allow-list, ETag/TTL caching, rate limits,
retries, redirect checks, checksum and size enforcement, network failure and catalogue sanitising,
all against a scripted mock of GitHub.
