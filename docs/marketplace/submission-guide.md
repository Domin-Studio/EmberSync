# Submitting to the Marketplace

Submissions happen in **[Domin-Studio/EmberSync-Marketplace](https://github.com/Domin-Studio/EmberSync-Marketplace)**
by pull request. Step-by-step guides:

- Plugins: [plugins/README.md](https://github.com/Domin-Studio/EmberSync-Marketplace/blob/main/plugins/README.md)
- Themes: [themes/README.md](https://github.com/Domin-Studio/EmberSync-Marketplace/blob/main/themes/README.md)

## Summary

1. Host the source in your own public GitHub repository.
2. Publish the `.emberplugin` / `.embertheme` as a GitHub Release asset.
3. Add one entry to `plugins/catalogue.json` or `themes/catalogue.json` with the asset's SHA-256
   and size.
4. The pull-request workflow checks the JSON, downloads the asset and compares checksum and size.
5. A maintainer reviews: the package validates, permissions are justified, the description is
   honest, and the work is yours to publish.

## Listing statuses

| Status | Meaning |
|---|---|
| `verified` | Built and maintained by Domin Studio |
| `community` | Third party; the listed release was reviewed when added — **not a security audit** |
| `unverified` | Listed without review; EmberSync shows a warning |

## Removal

Listings are removed for broken packages, misleading descriptions, unneeded permissions, copied
work, or anything that attempts to bypass EmberSync's sandbox or safety checks. Report a listing
from inside EmberSync (*Report this listing*) or by
[opening an issue](https://github.com/Domin-Studio/EmberSync-Marketplace/issues/new?labels=report).
