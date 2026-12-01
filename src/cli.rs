//! Command-line interface.

use crate::case::Case;
use crate::journal;
use crate::plan::{self, Rules, SortBy, Status};
use crate::preview;
use crate::template::Template;
use anyhow::{Context, Result, bail};
use clap::{Parser, ValueEnum};
use colored::Colorize;
use regex::RegexBuilder;
use serde::Serialize;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;

const EXAMPLES: &str = "\
Examples:
  bulkren -r 'IMG_(\\d+)' 'holiday-$1' *.jpg         regex replace (preview only)
  bulkren -r 'IMG_(\\d+)' 'holiday-$1' *.jpg --apply  ...and rename
  bulkren -t '{mtime}_{n:03}.{ext}' --sort mtime photos/
  bulkren --case kebab --lower-ext ~/Downloads/*
  bulkren -r ' +' '_' -r '[()]' '' -R music/         chained rules, recursive
  bulkren --case lower -F '\\.JPE?G$' -R photos/      only some files of a folder
  bulkren --undo                                     revert the last --apply
  bulkren --history                                  list past runs

Template placeholders: {name} {ext} {n} {n:03} {date} {date:%Y%m%d} {mtime} {parent} {orig}
Rules run in order: regex replacements → case → extension case → template.
Nothing is renamed without --apply.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorChoice {
    Auto,
    Always,
    Never,
}

/// Batch renamer: regex and template rules, colored preview, conflict detection and undo.
#[derive(Debug, Parser)]
#[command(name = "bulkren", version, about, after_help = EXAMPLES)]
pub struct Cli {
    /// Files, directories (their files) or glob patterns
    #[arg(required_unless_present_any = ["undo", "history"])]
    pub paths: Vec<String>,

    /// Regex replacement on the name (stem); repeatable, applied in order. Use $1 for groups
    #[arg(short, long = "regex", num_args = 2, value_names = ["PATTERN", "REPLACEMENT"], allow_hyphen_values = true)]
    pub regex: Vec<String>,

    /// Case-insensitive regexes
    #[arg(short, long)]
    pub ignore_case: bool,

    /// Apply regexes to the whole file name including the extension
    #[arg(short = 'e', long)]
    pub include_ext: bool,

    /// Change the case of the name (stem)
    #[arg(short, long, value_enum)]
    pub case: Option<Case>,

    /// Lowercase the extension (.JPG → .jpg)
    #[arg(long)]
    pub lower_ext: bool,

    /// Template for the new full name, e.g. '{date}_{n:03}_{name}.{ext}'
    #[arg(short, long)]
    pub template: Option<String>,

    /// First value of {n}
    #[arg(long, default_value_t = 1)]
    pub start: u64,

    /// Increment of {n}
    #[arg(long, default_value_t = 1)]
    pub step: u64,

    /// Order used for numbering
    #[arg(short, long, value_enum, default_value_t = SortBy::Name)]
    pub sort: SortBy,

    /// Descend into sub-directories
    #[arg(short = 'R', long)]
    pub recursive: bool,

    /// Include hidden files (names starting with '.')
    #[arg(long)]
    pub hidden: bool,

    /// Only rename files whose name matches this regex (handy with folders and -R)
    #[arg(short = 'F', long, value_name = "REGEX")]
    pub filter: Option<String>,

    /// Also list files whose name does not change
    #[arg(long)]
    pub show_unchanged: bool,

    /// Perform the renames (default is a preview)
    #[arg(short, long)]
    pub apply: bool,

    /// Print the plan as JSON
    #[arg(long)]
    pub json: bool,

    /// Revert the last applied run, or the run with this id
    #[arg(long, value_name = "ID", num_args = 0..=1, default_missing_value = "", conflicts_with_all = ["paths", "history"])]
    pub undo: Option<String>,

    /// List previous runs from the journal
    #[arg(long, conflicts_with = "paths")]
    pub history: bool,

    /// When to use colors
    #[arg(long, value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,
}

fn setup_colors(choice: ColorChoice) {
    let enabled = match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none(),
    };
    colored::control::set_override(enabled);
}

/// `~/…/last/two` style path for compact history output.
fn short_path(p: &std::path::Path) -> String {
    let mut s = p.display().to_string();
    if let Some(home) = dirs::home_dir().map(|h| h.display().to_string())
        && let Some(rest) = s.strip_prefix(&home)
    {
        s = format!("~{rest}");
    }
    let count = s.chars().count();
    if count > 48 {
        let tail: String = s.chars().skip(count - 47).collect();
        s = format!("…{tail}");
    }
    s
}

fn is_hidden(p: &std::path::Path) -> bool {
    plan::file_name(p).starts_with('.')
}

/// Expands arguments into a list of files (directories → their files, globs → matches).
pub fn collect_files(args: &[String], recursive: bool, hidden: bool) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for arg in args {
        let path = PathBuf::from(arg);
        if path.exists() {
            push_path(&path, recursive, hidden, true, &mut files)?;
        } else if arg.contains(['*', '?', '[']) {
            let mut matched = false;
            for entry in glob::glob(arg).with_context(|| format!("invalid pattern '{arg}'"))? {
                push_path(&entry?, recursive, hidden, false, &mut files)?;
                matched = true;
            }
            if !matched {
                bail!("no files match '{arg}'");
            }
        } else {
            bail!("no such file or directory: {arg}");
        }
    }
    let mut seen = std::collections::HashSet::new();
    files.retain(|f| seen.insert(std::path::absolute(f).unwrap_or_else(|_| f.clone())));
    Ok(files)
}

fn push_path(
    path: &PathBuf,
    recursive: bool,
    hidden: bool,
    explicit: bool,
    out: &mut Vec<PathBuf>,
) -> Result<()> {
    if path.is_file() {
        if explicit || hidden || !is_hidden(path) {
            out.push(path.clone());
        }
        return Ok(());
    }
    if path.is_dir() && (explicit || recursive) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(path)
            .with_context(|| format!("cannot read {}", path.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| hidden || !is_hidden(p))
            .collect();
        entries.sort();
        for p in entries {
            if p.is_file() {
                out.push(p);
            } else if recursive && p.is_dir() {
                push_path(&p, recursive, hidden, false, out)?;
            }
        }
    }
    Ok(())
}

fn build_rules(cli: &Cli) -> Result<Rules> {
    let mut replacements = Vec::new();
    for pair in cli.regex.chunks(2) {
        let re = RegexBuilder::new(&pair[0])
            .case_insensitive(cli.ignore_case)
            .build()
            .with_context(|| format!("invalid regex '{}'", pair[0]))?;
        replacements.push((re, pair[1].clone()));
    }
    let template = cli
        .template
        .as_deref()
        .map(Template::parse)
        .transpose()
        .context("invalid template")?;
    if replacements.is_empty() && cli.case.is_none() && !cli.lower_ext && template.is_none() {
        bail!("no rename rule given: use --regex, --template, --case or --lower-ext");
    }
    Ok(Rules {
        replacements,
        include_ext: cli.include_ext,
        case: cli.case,
        lower_ext: cli.lower_ext,
        template,
        start: cli.start,
        step: cli.step,
    })
}

#[derive(Serialize)]
struct JsonOp {
    from: String,
    to: String,
    status: &'static str,
    reason: Option<String>,
}

/// Runs the CLI and returns the exit code.
pub fn run(cli: Cli) -> Result<i32> {
    setup_colors(cli.color);
    let stdout = io::stdout();
    let mut out = stdout.lock();

    if cli.history {
        let entries = journal::history()?;
        if entries.is_empty() {
            writeln!(out, "{}", "No runs recorded yet.".dimmed())?;
        }
        for e in entries {
            let state = if e.undone {
                "undone".yellow()
            } else {
                "applied".green()
            };
            writeln!(
                out,
                "{}  {:>4} files  {}  {}",
                e.id.bold(),
                e.moves.len(),
                state,
                short_path(&e.cwd).dimmed()
            )?;
        }
        return Ok(0);
    }
    if let Some(id) = &cli.undo {
        let id = Some(id.as_str()).filter(|s| !s.is_empty());
        let entry = journal::undo(id)?;
        for m in &entry.moves {
            writeln!(
                out,
                "  {} {}  {}  {}",
                "↺".cyan(),
                plan::file_name(&m.to),
                "→".dimmed(),
                plan::file_name(&m.from).green()
            )?;
        }
        writeln!(
            out,
            "{} {} renames of run {}",
            "Undid".bold(),
            entry.moves.len(),
            entry.id
        )?;
        return Ok(0);
    }

    let rules = build_rules(&cli)?;
    let mut files = collect_files(&cli.paths, cli.recursive, cli.hidden)?;
    if let Some(pattern) = &cli.filter {
        let re = RegexBuilder::new(pattern)
            .case_insensitive(cli.ignore_case)
            .build()
            .with_context(|| format!("invalid --filter regex '{pattern}'"))?;
        files.retain(|f| re.is_match(&plan::file_name(f)));
    }
    if files.is_empty() {
        bail!("no files to rename");
    }
    plan::sort_files(&mut files, cli.sort);
    let ops = plan::build(&files, &rules, chrono::Local::now());
    let c = preview::counts(&ops);

    if cli.json {
        let list: Vec<JsonOp> = ops
            .iter()
            .map(|o| JsonOp {
                from: o.from.display().to_string(),
                to: o.to.display().to_string(),
                status: match o.status {
                    Status::Rename => "rename",
                    Status::Unchanged => "unchanged",
                    Status::Conflict(_) => "conflict",
                },
                reason: match &o.status {
                    Status::Conflict(r) => Some(r.clone()),
                    _ => None,
                },
            })
            .collect();
        writeln!(out, "{}", serde_json::to_string_pretty(&list)?)?;
    } else {
        preview::print_table(&mut out, &ops, cli.show_unchanged)?;
        writeln!(
            out,
            "\n{} to rename · {} unchanged · {}",
            c.rename.to_string().green().bold(),
            c.unchanged,
            if c.conflicts > 0 {
                format!("{} conflicts", c.conflicts).red().bold()
            } else {
                "no conflicts".normal()
            }
        )?;
    }

    if c.conflicts > 0 {
        if cli.apply {
            eprintln!(
                "{} fix the conflicts first; nothing was renamed",
                "error:".red().bold()
            );
        }
        return Ok(1);
    }
    if !cli.apply {
        if !cli.json && c.rename > 0 {
            writeln!(out, "{}", "Preview only. Add --apply to rename.".yellow())?;
        }
        return Ok(0);
    }
    let entry = journal::apply(&ops)?;
    if !cli.json {
        writeln!(
            out,
            "{} {} files. Undo with: {}",
            "Renamed".green().bold(),
            entry.moves.len(),
            "bulkren --undo".cyan()
        )?;
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_regex_pairs_and_undo() {
        let cli =
            Cli::try_parse_from(["bulkren", "-r", "a", "b", "-r", "-x", "", "f.txt"]).unwrap();
        assert_eq!(cli.regex, ["a", "b", "-x", ""]);
        assert_eq!(cli.paths, ["f.txt"]);
        let cli = Cli::try_parse_from(["bulkren", "--undo"]).unwrap();
        assert_eq!(cli.undo.as_deref(), Some(""));
        assert!(Cli::try_parse_from(["bulkren"]).is_err());
    }

    #[test]
    fn requires_a_rule() {
        let cli = Cli::try_parse_from(["bulkren", "x"]).unwrap();
        assert!(build_rules(&cli).is_err());
    }
}
