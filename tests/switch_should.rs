//! Proof tier: `tt switch` against a real jj repo.

mod common;

use common::TempRepo;
use std::io::Cursor;
use std::path::Path;
use tatami::cmd::switch::{self, SwitchArgs};
use tatami::config::schema::{ProjectConfig, UserConfig};
use tatami::hook::{Hooks, NoGate};
use tatami::jj::CliJj;
use tatami::state::{FileState, WorkspaceState};

static NO_HOOKS: Hooks<'static> = Hooks {
    user: None,
    project: None,
};

fn args<'a>(root: &'a Path, name: Option<&'a str>, create: bool) -> SwitchArgs<'a> {
    SwitchArgs {
        name,
        create,
        colocate: None,
        hooks: &NO_HOOKS,
        current_root: root,
        home: Path::new("/home/u"),
        logs_dir: None,
    }
}

/// `tt switch -c <name>` with the given colocation flag and hook sources.
fn creating<'a>(
    root: &'a Path,
    name: &'a str,
    colocate: Option<bool>,
    hooks: &'a Hooks<'a>,
) -> SwitchArgs<'a> {
    SwitchArgs {
        name: Some(name),
        create: true,
        colocate,
        hooks,
        current_root: root,
        home: Path::new("/home/u"),
        logs_dir: None,
    }
}

#[test]
fn creates_a_colocated_workspace_when_the_flag_asks_for_it() {
    // Issue #7, end to end: from a workspace jj does not colocate, the flag
    // alone decides — no config key is set anywhere.
    let repo = TempRepo::init_non_colocated();

    let jj = CliJj::at(repo.path().clone());
    let state = FileState::for_workspace(&repo.path()).unwrap();
    let mut menu = Vec::new();

    let dest = switch::run(
        &jj,
        creating(&repo.path(), "feature", Some(true), &NO_HOOKS),
        &state,
        &mut menu,
        &mut Cursor::new(String::new()),
        &mut NoGate,
    )
    .expect("switch -c feature --colocate");

    assert!(
        dest.join(".git").exists(),
        "the new workspace must carry a `.git`: {}",
        dest.display()
    );
}

/// `tt switch -c feature` under the given raw user/project configs, from a
/// fresh repo; returns whether the new workspace carries a `.git`.
fn created_workspace_is_colocated(
    repo: &TempRepo,
    user_toml: Option<&str>,
    project_toml: Option<&str>,
) -> bool {
    let user: Option<UserConfig> = user_toml.map(|raw| toml::from_str(raw).unwrap());
    let project: Option<ProjectConfig> = project_toml.map(|raw| toml::from_str(raw).unwrap());
    let hooks = Hooks {
        user: user.as_ref(),
        project: project.as_ref(),
    };

    let jj = CliJj::at(repo.path().clone());
    let state = FileState::for_workspace(&repo.path()).unwrap();
    let mut menu = Vec::new();
    let dest = switch::run(
        &jj,
        creating(&repo.path(), "feature", None, &hooks),
        &state,
        &mut menu,
        &mut Cursor::new(String::new()),
        &mut NoGate,
    )
    .expect("switch -c feature");

    dest.join(".git").exists()
}

#[test]
fn lets_the_user_setting_decide_the_default() {
    // The setting half of issue #7: no flag, the user's key speaks.
    let non_colocated = TempRepo::init_non_colocated();
    assert!(
        created_workspace_is_colocated(&non_colocated, Some("workspace-colocate = true"), None),
        "`true` must colocate from a host that is not"
    );

    let colocated = TempRepo::init();
    assert!(
        !created_workspace_is_colocated(&colocated, Some("workspace-colocate = false"), None),
        "`false` must keep a workspace from inheriting its host's colocation"
    );
}

#[test]
fn lets_the_project_setting_win_over_the_user_one() {
    // A checked-in `.config/tatami.toml` overrides personal preferences —
    // in both directions, whatever the host.
    let non_colocated = TempRepo::init_non_colocated();
    assert!(
        created_workspace_is_colocated(
            &non_colocated,
            Some("workspace-colocate = false"),
            Some("workspace-colocate = true")
        ),
        "the project's `true` must win over the user's `false`"
    );

    let colocated = TempRepo::init();
    assert!(
        !created_workspace_is_colocated(
            &colocated,
            Some("workspace-colocate = true"),
            Some("workspace-colocate = false")
        ),
        "the project's `false` must win over the user's `true`"
    );
}

#[test]
fn lets_the_flag_win_over_the_settings() {
    let repo = TempRepo::init_non_colocated();
    let user: UserConfig = toml::from_str("workspace-colocate = false").unwrap();
    let hooks = Hooks {
        user: Some(&user),
        project: None,
    };
    let jj = CliJj::at(repo.path().clone());
    let state = FileState::for_workspace(&repo.path()).unwrap();
    let mut menu = Vec::new();

    let dest = switch::run(
        &jj,
        creating(&repo.path(), "feature", Some(true), &hooks),
        &state,
        &mut menu,
        &mut Cursor::new(String::new()),
        &mut NoGate,
    )
    .expect("switch -c feature --colocate");

    assert!(
        dest.join(".git").exists(),
        "`--colocate` must win over `workspace-colocate = false`: {}",
        dest.display()
    );
}

#[test]
fn switches_between_workspaces_and_records_the_previous_one() {
    let repo = TempRepo::init();
    repo.describe_working_copy("main workspace");
    repo.add_workspace("ws2");

    let jj = CliJj::at(repo.path().clone());
    let state = FileState::for_workspace(&repo.path()).unwrap();
    let mut menu = Vec::new();

    let dest = switch::run(
        &jj,
        args(&repo.path(), Some("ws2"), false),
        &state,
        &mut menu,
        &mut Cursor::new(String::new()),
        &mut NoGate,
    )
    .expect("switch to ws2");
    let ws2_root = repo.path().parent().unwrap().join("ws2");
    assert_eq!(dest, ws2_root);
    assert_eq!(
        state.previous_workspace().unwrap(),
        Some("default".to_string())
    );

    // The shell has now moved to ws2; tatami runs from there, and the state —
    // repo-global — is found again through the pointer file.
    let jj_from_ws2 = CliJj::at(ws2_root.clone());
    let state_from_ws2 = FileState::for_workspace(&ws2_root).unwrap();
    let dest = switch::run(
        &jj_from_ws2,
        args(&ws2_root, Some("-"), false),
        &state_from_ws2,
        &mut menu,
        &mut Cursor::new(String::new()),
        &mut NoGate,
    )
    .expect("switch back with -");
    assert_eq!(dest, repo.path());
    assert_eq!(
        state_from_ws2.previous_workspace().unwrap(),
        Some("ws2".to_string())
    );
}

#[test]
fn switches_in_place_without_touching_the_previous_state() {
    let repo = TempRepo::init();
    repo.add_workspace("ws2");

    let jj = CliJj::at(repo.path().clone());
    let state = FileState::for_workspace(&repo.path()).unwrap();
    let mut menu = Vec::new();

    // Establish `ws2` as the previous workspace first.
    switch::run(
        &jj,
        args(&repo.path(), Some("ws2"), false),
        &state,
        &mut menu,
        &mut Cursor::new(String::new()),
        &mut NoGate,
    )
    .unwrap();

    let dest = switch::run(
        &jj,
        args(&repo.path(), Some("default"), false),
        &state,
        &mut menu,
        &mut Cursor::new(String::new()),
        &mut NoGate,
    )
    .expect("switch to current workspace");

    assert_eq!(dest, repo.path());
    assert_eq!(
        state.previous_workspace().unwrap(),
        Some("default".to_string()),
        "switching in place must not overwrite the escape route"
    );
}
