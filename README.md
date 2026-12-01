<div align="center">

# ✏️ bulkren

**Rename hundreds of files safely: regex and template rules, colored diff preview, conflict detection and undo.**

[![CI](https://github.com/IvanowGG/bulkren/actions/workflows/ci.yml/badge.svg)](https://github.com/IvanowGG/bulkren/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/IvanowGG/bulkren)](https://github.com/IvanowGG/bulkren/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/rust-1.88%2B-orange?logo=rust)

<img src="docs/screenshots/preview.png" alt="bulkren preview with character-level diff coloring" width="700">

</div>

## Features

- **Preview first**: every run is a dry run with a character-level **diff** (removed red, added green) until you add `--apply`
- **Rules**, applied in order:
  - `-r PATTERN REPLACEMENT` regex replacements (repeatable, `$1` groups, `-i` case-insensitive, `-e` to include the extension)
  - `--case lower|upper|title|sentence|snake|kebab|camel|pascal`
  - `--lower-ext` (`.JPG` → `.jpg`)
  - `-t` templates: `{name}` `{ext}` `{n}` `{n:03}` `{date}` `{date:%Y%m%d}` `{mtime}` `{parent}` `{orig}`
- **Numbering** in natural order (`img2` before `img10`), by modification time or size, with `--start` / `--step`
- **Conflict detection** before anything is touched: two files with the same new name (case-insensitive),
  targets that already exist, invalid characters, Windows reserved names (`CON`, `NUL`, ...)
- **Two-phase rename** through temporary names, so swaps (`a↔b`), cycles and case-only renames (`readme` → `README`)
  work even on case-insensitive file systems; a failure rolls everything back
- **Undo journal**: every `--apply` is recorded; `bulkren --undo` reverts the last run, `--history` lists runs
- Globs are expanded by bulkren itself (works in PowerShell/cmd too); `-R` recursive; `-F REGEX` picks files by name; hidden files opt-in
- `--json` plan for scripts; colors respect `NO_COLOR` and `--color`

## Quick start

```bash
cargo install --git https://github.com/IvanowGG/bulkren
bulkren -r 'IMG_(\d+)' 'holiday-$1' --lower-ext *.JPG          # preview
bulkren -r 'IMG_(\d+)' 'holiday-$1' --lower-ext *.JPG --apply  # rename (undo: bulkren --undo)
```

## Installation

**Release binary**: download the archive for your platform from the
[releases page](https://github.com/IvanowGG/bulkren/releases) (`x86_64-unknown-linux-gnu`,
`x86_64-unknown-linux-musl`, `x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`):

```bash
curl -LO https://github.com/IvanowGG/bulkren/releases/download/v1.1.0/bulkren-v1.1.0-x86_64-unknown-linux-musl.tar.gz
tar xzf bulkren-v1.1.0-x86_64-unknown-linux-musl.tar.gz
sudo mv bulkren-v1.1.0-x86_64-unknown-linux-musl/bulkren /usr/local/bin/
```

On Windows, unzip `bulkren-v1.1.0-x86_64-pc-windows-msvc.zip` and add the folder to `PATH`.

**With cargo** (Rust 1.88+): `cargo install --git https://github.com/IvanowGG/bulkren`

**From source**: `git clone https://github.com/IvanowGG/bulkren && cd bulkren && cargo build --release`

## Usage

```bash
bulkren -r 'IMG_(\d+)' 'holiday-$1' *.jpg                 # regex replace (preview only)
bulkren -t '{mtime}_{n:03}.{ext}' --sort mtime photos/    # date + counter, oldest first
bulkren --case kebab --lower-ext ~/Downloads/*            # "My File.PDF" → my-file.pdf
bulkren -r ' +' '_' -r '[()]' '' -R music/                # chained rules, recursive
bulkren -e -r '\.jpeg$' '.jpg' .                          # rules on the full name incl. extension
bulkren --lower-ext -F '\.(JPG|PNG)$' -R photos/          # only matching files of a folder tree
bulkren -t '{parent}-{n:02}.{ext}' --start 0 scans/       # scans-00.png, scans-01.png ...
bulkren --json -t '{n}.{ext}' . | jq '.[] | .to'          # the plan as JSON
bulkren --history                                         # past runs
bulkren --undo                                            # revert the last run
bulkren --undo 20261201-100749-016                        # revert a specific run
```

| Apply, history and undo | Conflicts are caught before renaming |
|-------------------------|--------------------------------------|
| <img src="docs/screenshots/apply-undo.png" width="460"> | <img src="docs/screenshots/conflicts.png" width="420"> |

### Template placeholders

| Placeholder | Value |
|-------------|-------|
| `{name}` | Stem after regex/case rules |
| `{ext}` | Extension (without the dot), after `--lower-ext` |
| `{orig}` | Original stem |
| `{parent}` | Name of the containing folder |
| `{n}`, `{n:03}` | Counter (zero-padded to 3), from `--start` by `--step` in `--sort` order |
| `{date}`, `{date:%Y%m%d}` | Today ([chrono format](https://docs.rs/chrono/latest/chrono/format/strftime/index.html), default `%Y-%m-%d`) |
| `{mtime}`, `{mtime:%H%M}` | File modification time |
| `{{` `}}` | Literal braces |

### Exit codes

| Code | Meaning |
|------|---------|
| `0` | Preview shown or renames applied |
| `1` | Conflicts found (nothing renamed) |
| `2` | Error: bad regex/template, missing file, undo not possible |

## Configuration

| Setting | Default |
|---------|---------|
| `BULKREN_HOME` | Journal location; default `<data dir>/bulkren` (`~/.local/share`, `~/Library/Application Support`, `%APPDATA%`) |
| `--color auto\|always\|never`, `NO_COLOR` | `auto` |

## How it works

```
args ─ expand globs / dirs (-R) ─ sort (natural | mtime | size)
  └─ plan.rs: regex → case → ext case → template   ─ per file new name
       └─ conflicts: invalid names · duplicate targets (case-insensitive) · existing files
            └─ preview.rs: char diff table (similar)            [default stops here]
                 └─ journal.rs: phase 1 rename → temp names, phase 2 temp → targets, rollback on error
                      └─ journal entry JSON → --history / --undo (same two-phase rename, reversed)
```

```
src/
├── main.rs       # entry point, exit codes
├── cli.rs        # clap options, file collection, run flow
├── plan.rs       # rules, natural sort, conflict detection
├── template.rs   # {placeholder} parser and renderer
├── case.rs       # word splitting and case styles
├── preview.rs    # colored diff table
└── journal.rs    # two-phase rename, rollback, undo journal
tests/cli.rs      # end-to-end tests in temporary folders
```

## Development

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Roadmap

- [ ] EXIF date placeholder for photos
- [ ] Interactive edit of the plan in `$EDITOR` (vidir-style)

## License

[MIT](LICENSE) © Ivailo Ivanov
