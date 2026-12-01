# Contributing to bulkren

Thanks for helping improve bulkren!

## Setup

Install Rust 1.88 or newer via [rustup](https://rustup.rs), then:

```bash
git clone https://github.com/IvanowGG/bulkren.git
cd bulkren
cargo test
```

Set `BULKREN_HOME` to a scratch folder while experimenting so your real undo journal stays clean.

## Before opening a pull request

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
```

- Unit tests live next to the code; end-to-end tests in `tests/cli.rs` rename files in temporary folders.
- Safety rules: nothing may be renamed without `--apply`; every conflict must block the whole run;
  every applied run must be recorded in the journal.
- Add an entry under `## [Unreleased]` in `CHANGELOG.md` and use [Conventional Commits](https://www.conventionalcommits.org/).

## Reporting bugs

Please include `bulkren --version`, your OS and file system, the exact command and the preview output.
