use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

struct Env {
    dir: TempDir,
    home: TempDir,
}

impl Env {
    fn new(files: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        for f in files {
            let p = dir.path().join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, f).unwrap();
        }
        Env {
            dir,
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn cmd(&self) -> Command {
        let mut cmd = Command::cargo_bin("bulkren").unwrap();
        cmd.current_dir(self.dir.path())
            .env("BULKREN_HOME", self.home.path())
            .args(["--color", "never"]);
        cmd
    }

    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    fn content(&self, name: &str) -> String {
        fs::read_to_string(self.dir.path().join(name)).unwrap()
    }
}

fn exists(dir: &Path, name: &str) -> bool {
    dir.join(name).exists()
}

#[test]
fn help_has_examples() {
    Command::cargo_bin("bulkren")
        .unwrap()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Examples:"))
        .stdout(predicate::str::contains("{n:03}"));
}

#[test]
fn preview_is_default_and_changes_nothing() {
    let env = Env::new(&["IMG_001.JPG", "IMG_002.JPG"]);
    env.cmd()
        .args(["-r", r"IMG_(\d+)", "beach-$1", "--lower-ext", "."])
        .assert()
        .success()
        .stdout(predicate::str::contains("IMG_001.JPG  →  beach-001.jpg"))
        .stdout(predicate::str::contains(
            "2 to rename · 0 unchanged · no conflicts",
        ))
        .stdout(predicate::str::contains("Preview only"));
    assert_eq!(env.names(), ["IMG_001.JPG", "IMG_002.JPG"]);
}

#[test]
fn apply_renames_and_undo_restores() {
    let env = Env::new(&["IMG_001.JPG", "IMG_002.JPG", "notes.txt"]);
    env.cmd()
        .args([
            "-r",
            r"IMG_(\d+)",
            "beach-$1",
            "--lower-ext",
            "--apply",
            ".",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Renamed 2 files"));
    assert_eq!(env.names(), ["beach-001.jpg", "beach-002.jpg", "notes.txt"]);
    assert_eq!(env.content("beach-001.jpg"), "IMG_001.JPG");

    env.cmd()
        .arg("--history")
        .assert()
        .success()
        .stdout(predicate::str::contains("2 files  applied"));
    env.cmd()
        .arg("--undo")
        .assert()
        .success()
        .stdout(predicate::str::contains("Undid 2 renames"));
    assert_eq!(env.names(), ["IMG_001.JPG", "IMG_002.JPG", "notes.txt"]);
    env.cmd()
        .arg("--undo")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("nothing to undo"));
}

#[test]
fn template_numbers_in_natural_order() {
    let env = Env::new(&["shot10.png", "shot2.png", "shot1.png"]);
    env.cmd()
        .args(["-t", "trip-{n:02}-{name}.{ext}", "--apply", "."])
        .assert()
        .success();
    assert_eq!(
        env.names(),
        [
            "trip-01-shot1.png",
            "trip-02-shot2.png",
            "trip-03-shot10.png"
        ]
    );
}

#[test]
fn case_conversion_and_glob() {
    let env = Env::new(&["My Holiday Photo.jpeg", "Other File.TXT"]);
    env.cmd()
        .args(["--case", "kebab", "--apply", "*.jpeg"])
        .assert()
        .success();
    assert_eq!(env.names(), ["Other File.TXT", "my-holiday-photo.jpeg"]);
}

#[test]
fn conflicts_block_apply() {
    let env = Env::new(&["a1.txt", "a2.txt", "b.txt"]);
    env.cmd()
        .args(["-r", r"\d", "", "--apply", "a1.txt", "a2.txt"])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("same new name as"))
        .stdout(predicate::str::contains("2 conflicts"))
        .stderr(predicate::str::contains("nothing was renamed"));
    assert_eq!(env.names(), ["a1.txt", "a2.txt", "b.txt"]);
    // Existing target that is not being renamed away.
    env.cmd()
        .args(["-r", "a1", "b", "a1.txt"])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("target already exists"));
}

#[test]
fn swap_two_files() {
    let env = Env::new(&["left.txt", "right.txt"]);
    env.cmd()
        .args([
            "-r", "^left$", "TMP", "-r", "^right$", "left", "-r", "^TMP$", "right",
        ])
        .args(["--apply", "left.txt", "right.txt"])
        .assert()
        .success();
    assert_eq!(env.content("left.txt"), "right.txt");
    assert_eq!(env.content("right.txt"), "left.txt");
}

#[test]
fn case_only_rename() {
    let env = Env::new(&["readme.md"]);
    env.cmd()
        .args(["--case", "upper", "--apply", "readme.md"])
        .assert()
        .success();
    assert_eq!(env.names(), ["README.md"]);
}

#[test]
fn recursive_and_hidden() {
    let env = Env::new(&["a b.txt", "sub/c d.txt", ".hidden e.txt"]);
    env.cmd()
        .args(["-r", " ", "_", "-R", "--apply", "."])
        .assert()
        .success()
        .stdout(predicate::str::contains("Renamed 2 files"));
    assert!(exists(env.dir.path(), "a_b.txt"));
    assert!(exists(&env.dir.path().join("sub"), "c_d.txt"));
    assert!(exists(env.dir.path(), ".hidden e.txt"));
}

#[test]
fn json_plan() {
    let env = Env::new(&["x.txt", "y.txt"]);
    let out = env
        .cmd()
        .args(["-r", "x", "z", "--json", "--show-unchanged", "."])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let v: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(v[0]["status"], "rename");
    assert!(v[0]["to"].as_str().unwrap().ends_with("z.txt"));
    assert_eq!(v[1]["status"], "unchanged");
}

#[test]
fn colored_diff_output() {
    let env = Env::new(&["IMG_1.JPG"]);
    let mut cmd = Command::cargo_bin("bulkren").unwrap();
    cmd.current_dir(env.dir.path())
        .env("BULKREN_HOME", env.home.path())
        .args(["--color", "always", "--lower-ext", "IMG_1.JPG"])
        .assert()
        .success()
        .stdout(predicate::str::contains("\u{1b}["));
}

#[test]
fn errors_are_reported() {
    let env = Env::new(&["a.txt"]);
    env.cmd()
        .arg("a.txt")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("no rename rule"));
    env.cmd()
        .args(["-r", "(", "x", "a.txt"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid regex"));
    env.cmd()
        .args(["-t", "{bogus}", "a.txt"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("unknown placeholder"));
    env.cmd()
        .args(["--case", "upper", "missing.txt"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("no such file"));
    env.cmd()
        .args(["-r", "a", "b:c", "a.txt"])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("invalid character"));
}

#[test]
fn filter_selects_files_by_regex() {
    let env = Env::new(&["IMG_1.JPG", "IMG_2.jpeg", "notes.TXT", "sub/IMG_3.JPG"]);
    env.cmd()
        .args([
            "--case",
            "lower",
            "--lower-ext",
            "-F",
            r"\.jpe?g$",
            "-i",
            "-R",
            "--apply",
            ".",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Renamed 3 files"));
    assert_eq!(env.names(), ["img_1.jpg", "img_2.jpeg", "notes.TXT", "sub"]);
    assert!(exists(&env.dir.path().join("sub"), "img_3.jpg"));
    env.cmd()
        .args(["--case", "upper", "-F", "nomatch", "."])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("no files to rename"));
    env.cmd()
        .args(["--case", "upper", "-F", "(", "."])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid --filter regex"));
}
