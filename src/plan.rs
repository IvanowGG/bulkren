//! Turning files + rules into a rename plan and finding conflicts.

use crate::case::{Case, convert};
use crate::template::{Context, Template};
use chrono::{DateTime, Local};
use regex::Regex;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Rename rules, applied in this order: regex replacements, case, extension case, template.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    pub replacements: Vec<(Regex, String)>,
    /// Apply regexes to the whole file name instead of the stem.
    pub include_ext: bool,
    pub case: Option<Case>,
    pub lower_ext: bool,
    pub template: Option<Template>,
    pub start: u64,
    pub step: u64,
}

/// Order in which files are numbered for `{n}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum SortBy {
    /// Natural name order (img2 before img10)
    Name,
    /// Modification time, oldest first
    Mtime,
    /// File size, smallest first
    Size,
    /// Order given on the command line
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Will be renamed.
    Rename,
    /// Name does not change.
    Unchanged,
    /// Cannot be renamed; the reason is shown to the user.
    Conflict(String),
}

#[derive(Debug, Clone)]
pub struct Op {
    pub from: PathBuf,
    pub to: PathBuf,
    pub status: Status,
}

impl Op {
    pub fn old_name(&self) -> String {
        file_name(&self.from)
    }
    pub fn new_name(&self) -> String {
        file_name(&self.to)
    }
}

pub fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Splits `archive.tar.gz` into (`archive.tar`, `gz`) and `.bashrc` into (`.bashrc`, ``).
pub fn split_name(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(0) | None => (name, ""),
        Some(i) => (&name[..i], &name[i + 1..]),
    }
}

/// Compares strings so that embedded numbers sort numerically.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut nx = String::new();
                while let Some(c) = ai.peek().copied().filter(char::is_ascii_digit) {
                    nx.push(c);
                    ai.next();
                }
                let mut ny = String::new();
                while let Some(c) = bi.peek().copied().filter(char::is_ascii_digit) {
                    ny.push(c);
                    bi.next();
                }
                let (tx, ty) = (nx.trim_start_matches('0'), ny.trim_start_matches('0'));
                let ord = tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase()).then(x.cmp(&y));
                if ord != Ordering::Equal {
                    return ord;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

pub fn sort_files(files: &mut [PathBuf], by: SortBy) {
    match by {
        SortBy::Name => files.sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b))),
        SortBy::Mtime => {
            files.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
        }
        SortBy::Size => files.sort_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)),
        SortBy::None => {}
    }
}

/// Computes the new file name for one file.
pub fn new_name(path: &Path, rules: &Rules, n: u64, now: DateTime<Local>) -> String {
    let original = file_name(path);
    let (orig_stem, orig_ext) = split_name(&original);
    let (mut stem, mut ext) = (orig_stem.to_string(), orig_ext.to_string());
    if rules.include_ext {
        let mut full = original.clone();
        for (re, rep) in &rules.replacements {
            full = re.replace_all(&full, rep.as_str()).into_owned();
        }
        let (s, e) = split_name(&full);
        (stem, ext) = (s.to_string(), e.to_string());
    } else {
        for (re, rep) in &rules.replacements {
            stem = re.replace_all(&stem, rep.as_str()).into_owned();
        }
    }
    if let Some(case) = rules.case {
        stem = convert(&stem, case);
    }
    if rules.lower_ext {
        ext = ext.to_lowercase();
    }
    match &rules.template {
        Some(t) => {
            let parent = path
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mtime = std::fs::metadata(path)
                .and_then(|m| m.modified())
                .ok()
                .map(DateTime::<Local>::from);
            t.render(&Context {
                name: &stem,
                ext: &ext,
                orig: orig_stem,
                parent: &parent,
                n,
                now,
                mtime,
            })
        }
        None if ext.is_empty() => stem,
        None => format!("{stem}.{ext}"),
    }
}

const WINDOWS_RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Returns why a name is not a valid file name on common file systems.
pub fn invalid_reason(name: &str) -> Option<String> {
    if name.is_empty() || name == "." || name == ".." {
        return Some("empty name".into());
    }
    if let Some(c) = name.chars().find(|c| {
        matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()
    }) {
        return Some(format!("invalid character {c:?}"));
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Some("ends with a space or dot".into());
    }
    let (stem, _) = split_name(name);
    if WINDOWS_RESERVED.contains(&stem.to_uppercase().as_str()) {
        return Some(format!("'{stem}' is a reserved name on Windows"));
    }
    if name.len() > 255 {
        return Some("name longer than 255 bytes".into());
    }
    None
}

/// Builds the plan and marks conflicts:
/// invalid names, two files mapping to the same target (case-insensitively), and targets
/// that already exist and are not themselves being renamed away.
pub fn build(files: &[PathBuf], rules: &Rules, now: DateTime<Local>) -> Vec<Op> {
    let step = rules.step.max(1);
    let mut ops: Vec<Op> = files
        .iter()
        .enumerate()
        .map(|(i, from)| {
            let n = rules.start + i as u64 * step;
            let name = new_name(from, rules, n, now);
            let to = from.with_file_name(&name);
            let status = if name == file_name(from) {
                Status::Unchanged
            } else if let Some(reason) = invalid_reason(&name) {
                Status::Conflict(reason)
            } else {
                Status::Rename
            };
            Op {
                from: from.clone(),
                to,
                status,
            }
        })
        .collect();

    // Duplicate targets (case-insensitive, since Windows and macOS file systems are).
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    let mut by_target: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, op) in ops.iter().enumerate() {
        by_target.entry(key(&op.to)).or_default().push(i);
    }
    for indices in by_target.values().filter(|v| v.len() > 1) {
        for &i in indices {
            if ops[i].status == Status::Rename || ops[i].status == Status::Unchanged {
                let others: Vec<String> = indices
                    .iter()
                    .filter(|&&j| j != i)
                    .map(|&j| ops[j].old_name())
                    .collect();
                ops[i].status = Status::Conflict(format!("same new name as {}", others.join(", ")));
            }
        }
    }

    // Existing files in the way (unless that file is part of the plan and moves away).
    let sources: HashSet<String> = ops
        .iter()
        .filter(|o| o.status == Status::Rename)
        .map(|o| key(&o.from))
        .collect();
    for op in ops.iter_mut().filter(|o| o.status == Status::Rename) {
        let case_only = key(&op.to) == key(&op.from);
        if !case_only && op.to.exists() && !sources.contains(&key(&op.to)) {
            op.status = Status::Conflict("target already exists".into());
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::fs;

    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap()
    }

    fn rules() -> Rules {
        Rules {
            start: 1,
            step: 1,
            ..Default::default()
        }
    }

    #[test]
    fn splits_names() {
        assert_eq!(split_name("photo.JPG"), ("photo", "JPG"));
        assert_eq!(split_name("archive.tar.gz"), ("archive.tar", "gz"));
        assert_eq!(split_name(".bashrc"), (".bashrc", ""));
        assert_eq!(split_name("README"), ("README", ""));
    }

    #[test]
    fn natural_sort() {
        let mut v = vec!["img10.jpg", "img2.jpg", "Img1.jpg", "img02b.jpg"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["Img1.jpg", "img2.jpg", "img02b.jpg", "img10.jpg"]);
    }

    #[test]
    fn regex_case_and_ext() {
        let mut r = rules();
        r.replacements = vec![(Regex::new(r"IMG_(\d+)").unwrap(), "Photo $1".into())];
        r.case = Some(Case::Kebab);
        r.lower_ext = true;
        assert_eq!(
            new_name(Path::new("IMG_0042.JPG"), &r, 1, now()),
            "photo-0042.jpg"
        );
    }

    #[test]
    fn include_ext_applies_regex_to_full_name() {
        let mut r = rules();
        r.include_ext = true;
        r.replacements = vec![(Regex::new(r"\.jpeg$").unwrap(), ".jpg".into())];
        assert_eq!(new_name(Path::new("a.jpeg"), &r, 1, now()), "a.jpg");
    }

    #[test]
    fn template_with_counter() {
        let mut r = rules();
        r.template = Some(Template::parse("trip-{n:02}.{ext}").unwrap());
        let files: Vec<PathBuf> = ["b.png", "a.png"].iter().map(PathBuf::from).collect();
        let ops = build(&files, &r, now());
        assert_eq!(ops[0].new_name(), "trip-01.png");
        assert_eq!(ops[1].new_name(), "trip-02.png");
    }

    #[test]
    fn invalid_names() {
        assert!(invalid_reason("a:b").is_some());
        assert!(invalid_reason("con.txt").is_some());
        assert!(invalid_reason("ok name.txt").is_none());
        assert!(invalid_reason("trail.").is_some());
        assert!(invalid_reason("").is_some());
    }

    #[test]
    fn detects_duplicate_targets_and_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["a1.txt", "a2.txt", "b.txt", "taken.txt"] {
            fs::write(dir.path().join(n), n).unwrap();
        }
        let mut r = rules();
        r.replacements = vec![(Regex::new(r"\d").unwrap(), String::new())];
        let files = vec![dir.path().join("a1.txt"), dir.path().join("a2.txt")];
        let ops = build(&files, &r, now());
        assert!(ops.iter().all(|o| matches!(o.status, Status::Conflict(_))));

        r.replacements = vec![(Regex::new("^b$").unwrap(), "taken".into())];
        let ops = build(&[dir.path().join("b.txt")], &r, now());
        assert_eq!(
            ops[0].status,
            Status::Conflict("target already exists".into())
        );
    }

    #[test]
    fn swaps_and_case_only_renames_are_allowed() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("x.txt"), "x").unwrap();
        fs::write(dir.path().join("y.txt"), "y").unwrap();
        let mut r = rules();
        r.replacements = vec![
            (Regex::new("^x$").unwrap(), "TMP".into()),
            (Regex::new("^y$").unwrap(), "x".into()),
            (Regex::new("^TMP$").unwrap(), "y".into()),
        ];
        let files = vec![dir.path().join("x.txt"), dir.path().join("y.txt")];
        let ops = build(&files, &r, now());
        assert!(ops.iter().all(|o| o.status == Status::Rename), "{ops:?}");

        let mut r = rules();
        r.case = Some(Case::Upper);
        let ops = build(&[dir.path().join("x.txt")], &r, now());
        assert_eq!(ops[0].status, Status::Rename);
        assert_eq!(ops[0].new_name(), "X.txt");
    }
}
