# Changelog

## Unreleased

### Added

- Owned Rust page scenes with checked target dimensions, CPU rasterization and rectangular viewport requests.
- A CLI that draws an original Chinese circle-and-chord page to a new PNG.
- A reproducible static font subset, rendering tests, contribution guides and continuous integration.

### Known limits

- The fixture uses manually positioned text. No external document importer is included.
- The target pixel limit is independent of auxiliary allocations. No stable public API or release has been declared.
