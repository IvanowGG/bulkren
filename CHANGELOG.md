# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.1.0] - 2026-12-01

### Added

- `-F, --filter <REGEX>` only renames files whose name matches (respects `-i`), handy with folders and `-R`.

## [1.0.0] - 2026-12-01

### Added

- Regex replacements, case styles, extension lowercasing and name templates with counters and dates.
- Preview table with character-level diff coloring; renames only with `--apply`.
- Conflict detection: duplicate targets, existing files, invalid and reserved names.
- Two-phase rename with rollback (swaps, cycles and case-only renames work).
- Undo journal with `--undo` and `--history`; JSON plan output.
- Release binaries for Linux (gnu, musl), macOS (x86_64, arm64) and Windows.

[Unreleased]: https://github.com/IvanowGG/bulkren/compare/v1.1.0...HEAD
[1.1.0]: https://github.com/IvanowGG/bulkren/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/IvanowGG/bulkren/releases/tag/v1.0.0
