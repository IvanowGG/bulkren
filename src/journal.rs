//! Applying a plan safely (two-phase rename) and the undo journal.

use crate::plan::{Op, Status};
use anyhow::{Context, Result, bail};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// One rename that was performed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// A journal file: everything one `bulkren --apply` run did.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub created: String,
    pub cwd: PathBuf,
    pub moves: Vec<Move>,
    #[serde(default)]
    pub undone: bool,
}

/// Where journals are kept: `$BULKREN_HOME` or `<data dir>/bulkren/journal`.
pub fn journal_dir() -> PathBuf {
    match std::env::var_os("BULKREN_HOME") {
        Some(home) => PathBuf::from(home).join("journal"),
        None => dirs::data_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("bulkren")
            .join("journal"),
    }
}

fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Renames all `moves` in two phases so that swaps, cycles and case-only renames work:
/// every source first gets a unique temporary name in its directory, then the final name.
/// On failure, the renames done so far are rolled back.
pub fn rename_all(moves: &[Move]) -> Result<()> {
    let tag = format!(
        "{}-{}",
        std::process::id(),
        Local::now().timestamp_nanos_opt().unwrap_or(0)
    );
    let temps: Vec<PathBuf> = moves
        .iter()
        .enumerate()
        .map(|(i, m)| m.from.with_file_name(format!(".bulkren-{tag}-{i}")))
        .collect();

    for (i, m) in moves.iter().enumerate() {
        if let Err(e) = fs::rename(&m.from, &temps[i]) {
            for j in (0..i).rev() {
                let _ = fs::rename(&temps[j], &moves[j].from);
            }
            return Err(e).with_context(|| format!("cannot rename {}", m.from.display()));
        }
    }
    for (i, m) in moves.iter().enumerate() {
        let blocked = m.to.exists();
        let result = if blocked {
            Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "target appeared while renaming",
            ))
        } else {
            fs::rename(&temps[i], &m.to)
        };
        if let Err(e) = result {
            // Roll back: finished targets and pending temps go back to their sources.
            for done in &moves[..i] {
                let _ = fs::rename(&done.to, &done.from);
            }
            for (temp, pending) in temps[i..].iter().zip(&moves[i..]) {
                let _ = fs::rename(temp, &pending.from);
            }
            return Err(e).with_context(|| format!("cannot rename to {}", m.to.display()));
        }
    }
    Ok(())
}

/// Applies the `Rename` operations of a plan and records them in a new journal entry.
pub fn apply(ops: &[Op]) -> Result<Entry> {
    if ops.iter().any(|o| matches!(o.status, Status::Conflict(_))) {
        bail!("the plan has conflicts; nothing was renamed");
    }
    let moves: Vec<Move> = ops
        .iter()
        .filter(|o| o.status == Status::Rename)
        .map(|o| Move {
            from: absolute(&o.from),
            to: absolute(&o.to),
        })
        .collect();
    rename_all(&moves)?;
    let now = Local::now();
    let entry = Entry {
        id: now.format("%Y%m%d-%H%M%S-%3f").to_string(),
        created: now.to_rfc3339(),
        cwd: std::env::current_dir().unwrap_or_default(),
        moves,
        undone: false,
    };
    if !entry.moves.is_empty() {
        save(&entry)?;
    }
    Ok(entry)
}

fn path_for(id: &str) -> PathBuf {
    journal_dir().join(format!("{id}.json"))
}

pub fn save(entry: &Entry) -> Result<()> {
    let dir = journal_dir();
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let path = path_for(&entry.id);
    fs::write(&path, serde_json::to_string_pretty(entry)?)
        .with_context(|| format!("cannot write journal {}", path.display()))
}

/// All journal entries, newest first.
pub fn history() -> Result<Vec<Entry>> {
    let dir = journal_dir();
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for f in fs::read_dir(&dir)? {
        let path = f?.path();
        if path.extension().is_some_and(|e| e == "json") {
            let text = fs::read_to_string(&path)?;
            match serde_json::from_str::<Entry>(&text) {
                Ok(e) => entries.push(e),
                Err(e) => eprintln!(
                    "warning: skipping unreadable journal {}: {e}",
                    path.display()
                ),
            }
        }
    }
    entries.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(entries)
}

/// Reverts a journal entry (the newest one that is not undone yet when `id` is None).
pub fn undo(id: Option<&str>) -> Result<Entry> {
    let entries = history()?;
    let mut entry = match id {
        Some(id) => entries
            .into_iter()
            .find(|e| e.id == id)
            .with_context(|| format!("no journal entry '{id}' (see --history)"))?,
        None => entries
            .into_iter()
            .find(|e| !e.undone)
            .context("nothing to undo")?,
    };
    if entry.undone {
        bail!("journal entry {} was already undone", entry.id);
    }
    let reverse: Vec<Move> = entry
        .moves
        .iter()
        .map(|m| Move {
            from: m.to.clone(),
            to: m.from.clone(),
        })
        .collect();
    let missing: Vec<String> = reverse
        .iter()
        .filter(|m| !m.from.exists())
        .map(|m| m.from.display().to_string())
        .collect();
    if !missing.is_empty() {
        bail!(
            "cannot undo: files were moved or deleted since: {}",
            missing.join(", ")
        );
    }
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    let sources: std::collections::HashSet<String> =
        reverse.iter().map(|m| lower(&m.from)).collect();
    if let Some(m) = reverse
        .iter()
        .find(|m| m.to.exists() && !sources.contains(&lower(&m.to)))
    {
        bail!("cannot undo: {} exists again", m.to.display());
    }
    rename_all(&reverse)?;
    entry.undone = true;
    save(&entry)?;
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_phase_swap() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();
        rename_all(&[
            Move {
                from: a.clone(),
                to: b.clone(),
            },
            Move {
                from: b.clone(),
                to: a.clone(),
            },
        ])
        .unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "B");
        assert_eq!(fs::read_to_string(&b).unwrap(), "A");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn failure_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let blocker = dir.path().join("exists");
        fs::write(&a, "A").unwrap();
        fs::write(&blocker, "X").unwrap();
        let err = rename_all(&[Move {
            from: a.clone(),
            to: blocker.clone(),
        }]);
        assert!(err.is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "A");
        assert_eq!(fs::read_to_string(&blocker).unwrap(), "X");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
