//! Proof tier: the automatic trash sweep through the real binary (issue #6).

mod common;

use common::TempRepo;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 24 * 60 * 60 * 1_000;

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// An isolated home whose tatami config sets `trash-retention`. Passed as
/// `TATAMI_CONFIG_PATH` too: on Windows `home::home_dir` reads `USERPROFILE`,
/// not `HOME`.
fn home_with(retention: &str) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    fs::write(
        home.path().join("config.toml"),
        format!("trash-retention = \"{retention}\"\n"),
    )
    .unwrap();
    home
}

/// A trashed workspace directory as `tt remove` leaves it, `days` old. Joined
/// component by component: a `/` inside a segment survives verbatim on
/// Windows, while the binary reports native separators.
fn trashed_days_ago(repo: &TempRepo, days: u64) -> PathBuf {
    let entry = repo
        .path()
        .join(".jj")
        .join("tatami")
        .join("trash")
        .join(format!("ws-{}", now_millis() - days * DAY));
    fs::create_dir_all(&entry).unwrap();
    fs::write(entry.join(".env"), "SECRET=1").unwrap();
    entry
}

fn tatami(repo: &TempRepo, home: &tempfile::TempDir, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tatami"))
        .args(args)
        .current_dir(repo.path())
        .env("JJ_CONFIG", repo.jj_config_path())
        .env("HOME", home.path())
        .env("TATAMI_CONFIG_PATH", home.path().join("config.toml"))
        .output()
        .unwrap_or_else(|error| panic!("run tatami {}: {error}", args.join(" ")))
}

#[test]
fn sweeps_the_trash_before_the_command_and_keeps_stdout_clean() {
    let repo = TempRepo::init();
    let home = home_with("1d");
    let expired = trashed_days_ago(&repo, 2);

    let output = tatami(&repo, &home, &["list"]);

    assert!(
        output.status.success(),
        "list failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!expired.exists(), "purged before the command runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("trash: purged {}", expired.display())),
        "the purge is reported on stderr, got: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("trash"),
        "stdout belongs to the command, got: {stdout}"
    );
}

/// Completion runs on every tab press: it never sweeps, never speaks.
#[test]
fn completion_never_sweeps_the_trash() {
    let repo = TempRepo::init();
    let home = home_with("1d");
    let expired = trashed_days_ago(&repo, 2);

    let output = tatami(&repo, &home, &["__complete", "switch"]);

    assert!(expired.exists(), "tab completion must not delete anything");
    assert!(
        output.stderr.is_empty(),
        "tab completion must not write a word, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The switch contract the wrapper relies on: tatami prints the destination
/// path — and nothing else — on stdout, sweep or no sweep.
#[test]
fn switch_prints_only_the_destination_on_stdout_while_sweeping() {
    let repo = TempRepo::init();
    repo.add_workspace("ws2");
    let home = home_with("1d");
    let expired = trashed_days_ago(&repo, 2);

    let output = tatami(&repo, &home, &["switch", "ws2"]);

    assert!(
        output.status.success(),
        "switch failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!expired.exists(), "the sweep did happen");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut lines = stdout.lines();
    let destination = lines.next().unwrap_or_default();
    assert!(
        lines.next().is_none(),
        "exactly one line on stdout, got: {stdout}"
    );
    assert!(
        !stdout.contains("trash"),
        "stdout belongs to the wrapper, got: {stdout}"
    );
    assert_eq!(
        fs::canonicalize(destination).unwrap(),
        fs::canonicalize(repo.outside_dir().join("ws2")).unwrap(),
    );
}
