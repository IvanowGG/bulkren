//! The preview table with character-level diff coloring.

use crate::plan::{Op, Status};
use colored::Colorize;
use similar::{ChangeTag, TextDiff};
use std::io::{self, Write};
use unicode_width_lite::width;

/// Old name with removed characters highlighted, new name with inserted characters highlighted.
pub fn colored_diff(old: &str, new: &str) -> (String, String) {
    let diff = TextDiff::from_chars(old, new);
    // Group consecutive characters with the same tag so each run gets one color sequence.
    let mut runs: Vec<(ChangeTag, String)> = Vec::new();
    for change in diff.iter_all_changes() {
        match runs.last_mut() {
            Some((tag, text)) if *tag == change.tag() => text.push_str(change.value()),
            _ => runs.push((change.tag(), change.value().to_string())),
        }
    }
    let (mut left, mut right) = (String::new(), String::new());
    for (tag, text) in runs {
        match tag {
            ChangeTag::Equal => {
                left.push_str(&text);
                right.push_str(&text);
            }
            ChangeTag::Delete => left.push_str(&text.red().bold().strikethrough().to_string()),
            ChangeTag::Insert => right.push_str(&text.green().bold().to_string()),
        }
    }
    (left, right)
}

/// Tiny display-width helper (no extra dependency): wide CJK/emoji count as 2 columns.
mod unicode_width_lite {
    pub fn width(s: &str) -> usize {
        s.chars()
            .map(|c| {
                let cp = c as u32;
                if (0x1100..=0x115F).contains(&cp)
                    || (0x2E80..=0xA4CF).contains(&cp)
                    || (0xAC00..=0xD7A3).contains(&cp)
                    || (0xF900..=0xFAFF).contains(&cp)
                    || (0xFE30..=0xFE4F).contains(&cp)
                    || (0xFF00..=0xFF60).contains(&cp)
                    || (0x1F300..=0x1FAFF).contains(&cp)
                {
                    2
                } else {
                    1
                }
            })
            .sum()
    }
}

/// Counts of each status.
#[derive(Debug, Default, PartialEq)]
pub struct Counts {
    pub rename: usize,
    pub unchanged: usize,
    pub conflicts: usize,
}

pub fn counts(ops: &[Op]) -> Counts {
    let mut c = Counts::default();
    for op in ops {
        match op.status {
            Status::Rename => c.rename += 1,
            Status::Unchanged => c.unchanged += 1,
            Status::Conflict(_) => c.conflicts += 1,
        }
    }
    c
}

/// Prints `old → new` rows. Unchanged files are listed only with `show_unchanged`.
pub fn print_table(out: &mut dyn Write, ops: &[Op], show_unchanged: bool) -> io::Result<()> {
    let visible: Vec<&Op> = ops
        .iter()
        .filter(|o| show_unchanged || o.status != Status::Unchanged)
        .collect();
    let old_w = visible
        .iter()
        .map(|o| width(&o.old_name()))
        .max()
        .unwrap_or(0)
        .min(60);
    for op in visible {
        let (old_name, new_name) = (op.old_name(), op.new_name());
        let pad = " ".repeat(old_w.saturating_sub(width(&old_name)));
        match &op.status {
            Status::Rename => {
                let (l, r) = colored_diff(&old_name, &new_name);
                writeln!(out, "  {} {l}{pad}  {}  {r}", "✓".green(), "→".dimmed())?;
            }
            Status::Unchanged => {
                writeln!(
                    out,
                    "  {} {}{pad}  {}",
                    "=".dimmed(),
                    old_name.dimmed(),
                    "(unchanged)".dimmed()
                )?;
            }
            Status::Conflict(reason) => {
                writeln!(
                    out,
                    "  {} {old_name}{pad}  {}  {}  {}",
                    "✗".red().bold(),
                    "→".dimmed(),
                    new_name.red(),
                    format!("({reason})").yellow()
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn op(from: &str, to: &str, status: Status) -> Op {
        Op {
            from: PathBuf::from(from),
            to: PathBuf::from(to),
            status,
        }
    }

    #[test]
    fn diff_marks_changes() {
        // The color override is process-global, so only the plain-text path is asserted here;
        // colored output is covered by the CLI tests with --color always.
        colored::control::set_override(false);
        let (l, r) = colored_diff("IMG_01.JPG", "img-01.jpg");
        assert_eq!((l.as_str(), r.as_str()), ("IMG_01.JPG", "img-01.jpg"));
    }

    #[test]
    fn table_rows() {
        colored::control::set_override(false);
        let ops = vec![
            op("a.txt", "b.txt", Status::Rename),
            op("same.txt", "same.txt", Status::Unchanged),
            op(
                "c.txt",
                "b.txt",
                Status::Conflict("same new name as a.txt".into()),
            ),
        ];
        let mut out = Vec::new();
        print_table(&mut out, &ops, false).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("✓ a.txt  →  b.txt"), "{text}");
        assert!(!text.contains("same.txt"));
        assert!(text.contains("✗ c.txt  →  b.txt  (same new name as a.txt)"));
        assert_eq!(
            counts(&ops),
            Counts {
                rename: 1,
                unchanged: 1,
                conflicts: 1
            }
        );
    }

    #[test]
    fn widths() {
        assert_eq!(width("abc"), 3);
        assert_eq!(width("写真"), 4);
    }
}
