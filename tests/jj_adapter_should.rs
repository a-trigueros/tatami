mod common;

use common::TempRepo;
use tatami::jj::{CliJj, Jj, JjError};

#[test]
fn reports_the_workspace_root_of_a_fresh_repo() {
    let repo = TempRepo::init();

    let jj = CliJj::at(repo.path().clone());
    let root = jj.workspace_root().unwrap();

    assert_eq!(root, repo.path());
}

#[test]
fn carries_jj_diagnosis_when_running_outside_a_repo() {
    let repo = TempRepo::init();

    let jj = CliJj::at(repo.outside_dir().to_path_buf());
    let error = jj.workspace_root().unwrap_err();

    match error {
        JjError::CommandFailed {
            command,
            stderr,
            status,
        } => {
            assert!(command.contains("workspace root"), "command was: {command}");
            assert!(stderr.contains("no jj repo"), "stderr was: {stderr}");
            assert!(!status.success());
        }
        other => panic!("expected CommandFailed, got: {other:?}"),
    }
}

#[test]
fn lists_workspaces_with_root_and_working_copy_status() {
    let repo = TempRepo::init();
    repo.describe_working_copy("hello main");
    repo.add_workspace("ws2");

    let jj = CliJj::at(repo.path().clone());
    let workspaces = jj.workspaces().unwrap();

    let default = workspaces
        .iter()
        .find(|w| w.name == "default")
        .expect("default workspace listed");
    assert!(default.is_current);
    assert_eq!(default.root, Some(repo.path()));
    assert!(default.wc.empty);
    assert_eq!(default.wc.description, "hello main");
    assert!(!default.wc.change.is_empty());

    let ws2 = workspaces
        .iter()
        .find(|w| w.name == "ws2")
        .expect("secondary workspace listed");
    assert!(!ws2.is_current);
    assert_eq!(ws2.root, Some(repo.path().parent().unwrap().join("ws2")));
    assert!(ws2.wc.empty);
    assert_eq!(ws2.wc.description, "");
}

#[test]
fn reports_whether_each_workspace_is_colocated() {
    // Issue #7. From a host jj does not colocate, each workspace's `.git`
    // follows the flag it was created with — a file for a bridged child.
    let repo = TempRepo::init_non_colocated();
    repo.add_workspace_with("bridged", &["--colocate"]);
    repo.add_workspace_with("plain", &["--no-colocate"]);

    let jj = CliJj::at(repo.path().clone());
    let mut colocation: Vec<(String, bool)> = jj
        .workspaces()
        .unwrap()
        .into_iter()
        .map(|w| (w.name, w.colocated))
        .collect();
    colocation.sort();

    assert_eq!(
        colocation,
        vec![
            ("bridged".to_string(), true),
            ("default".to_string(), false),
            ("plain".to_string(), false),
        ]
    );
}

#[test]
fn reports_a_colocated_host_and_its_inheriting_child_as_colocated() {
    // The host's `.git` is a directory, a child's a file: both count.
    let repo = TempRepo::init();
    repo.add_workspace("ws2");

    let jj = CliJj::at(repo.path().clone());
    let colocation: Vec<(String, bool)> = jj
        .workspaces()
        .unwrap()
        .into_iter()
        .map(|w| (w.name, w.colocated))
        .collect();

    assert_eq!(
        colocation,
        vec![("default".to_string(), true), ("ws2".to_string(), true),]
    );
}
