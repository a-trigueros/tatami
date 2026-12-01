//! Proof tier: `tt switch --create` against a real jj repo.

mod common;

use common::TempRepo;
use std::fs;
use std::path::Path;
use tatami::cmd::create::{self, CreateArgs};
use tatami::config::schema::UserConfig;
use tatami::hook::{HookParts, Hooks, NoGate};
use tatami::jj::{CliJj, Colocate, Jj};

fn hooks_for(config: &UserConfig) -> Hooks<'_> {
    Hooks {
        user: Some(config),
        project: None,
    }
}

fn write_user_config(home: &Path, content: &str) -> UserConfig {
    let dir = home.join(".config/tatami");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("config.toml"), content).unwrap();
    toml::from_str(content).unwrap()
}

#[test]
fn creates_a_workspace_and_its_namesake_bookmark() {
    let repo = TempRepo::init();
    repo.describe_working_copy("main workspace");

    let jj = CliJj::at(repo.path().clone());
    let dest = create::run(
        &jj,
        CreateArgs {
            name: "feature",
            template: None,
            colocate: Colocate::Undecided,
        },
        &repo.path(),
        Path::new("/home/u"),
        HookParts::none(),
        &mut NoGate,
    )
    .expect("create feature");

    // Worktrunk-parity default: a sibling of the repo dir named
    // `<repo>.<workspace>` (here the repo dir is literally `repo`).
    assert_eq!(dest, repo.path().parent().unwrap().join("repo.feature"));
}

#[test]
fn the_created_workspace_is_listed_with_a_bookmark() {
    let repo = TempRepo::init();

    let jj = CliJj::at(repo.path().clone());
    let dest = create::run(
        &jj,
        CreateArgs {
            name: "feature",
            template: None,
            colocate: Colocate::Undecided,
        },
        &repo.path(),
        Path::new("/home/u"),
        HookParts::none(),
        &mut NoGate,
    )
    .unwrap();

    let workspaces = jj.workspaces().unwrap();
    let feature = workspaces
        .iter()
        .find(|w| w.name == "feature")
        .expect("created workspace listed");
    assert_eq!(feature.root, Some(dest));

    // The namesake bookmark points at the new workspace's @.
    let bookmarks = repo.capture_jj(&["bookmark", "list"]);
    assert!(
        bookmarks.starts_with("feature:"),
        "bookmark list was: {bookmarks:?}"
    );
}

#[test]
fn an_in_repo_template_does_not_pollute_the_main_snapshot() {
    let repo = TempRepo::init();

    let jj = CliJj::at(repo.path().clone());
    let dest = create::run(
        &jj,
        CreateArgs {
            name: "inner",
            template: Some(".wt/{{ workspace }}"),
            colocate: Colocate::Undecided,
        },
        &repo.path(),
        Path::new("/home/u"),
        HookParts::none(),
        &mut NoGate,
    )
    .expect("create with in-repo template");
    assert_eq!(dest, repo.path().join(".wt/inner"));

    // jj auto-excludes nested workspaces (verified on 0.47.1): the main
    // working copy must stay clean.
    let status = repo.capture_jj(&["st"]);
    assert!(
        status.contains("no changes"),
        "main working copy polluted: {status:?}"
    );
}

#[test]
fn creating_from_a_secondary_workspace_lands_in_the_repo_named_directory() {
    // Issue #1: `tt switch -c fix/emergency` run from inside a workspace of
    // `$HOME/myrepo` produced `~/factory/feat-myfeat1/fix-emergency`; the
    // repo name must come from the root repository, so
    // `~/factory/myrepo/fix-emergency`.
    let repo = TempRepo::init();
    let home = tempfile::tempdir().unwrap();
    let config = write_user_config(
        home.path(),
        "workspace-path = \"~/factory/{{ repo }}/{{ branch | sanitize }}\"\n",
    );

    repo.add_workspace("feat-myfeat1");
    let current_workspace = repo.outside_dir().join("feat-myfeat1");

    let jj = CliJj::at(current_workspace.clone());
    let dest = create::run(
        &jj,
        CreateArgs {
            name: "fix/emergency",
            template: config.workspace_path(),
            colocate: Colocate::Undecided,
        },
        &current_workspace,
        home.path(),
        HookParts::none(),
        &mut NoGate,
    )
    .expect("create from a secondary workspace");

    let repo_dir = repo.path();
    let repo_name = repo_dir.file_name().unwrap().to_str().unwrap();
    assert_eq!(
        dest,
        home.path()
            .join("factory")
            .join(repo_name)
            .join("fix-emergency")
    );
    // The workspace is real and where the template said. jj records
    // canonical roots (macOS `/var` → `/private/var`): canonicalize the
    // returned path before comparing, matching TempRepo::path's convention.
    let recorded = dunce::simplified(&dest.canonicalize().unwrap()).to_path_buf();
    let listed = jj
        .workspaces()
        .unwrap()
        .into_iter()
        .find(|w| w.name == "fix/emergency")
        .expect("created workspace listed");
    assert_eq!(listed.root, Some(recorded));
}

#[test]
fn runs_the_start_hooks_in_the_new_workspace() {
    let repo = TempRepo::init();
    let home = tempfile::tempdir().unwrap();
    let config = write_user_config(
        home.path(),
        "pre-start = \"echo {{ workspace }} > pre.txt\"\n",
    );

    let jj = CliJj::at(repo.path().clone());
    let dest = create::run(
        &jj,
        CreateArgs {
            name: "feature",
            template: None,
            colocate: Colocate::Undecided,
        },
        &repo.path(),
        Path::new("/home/u"),
        HookParts {
            hooks: &hooks_for(&config),
            logs_dir: None,
        },
        &mut NoGate,
    )
    .expect("create with hooks");

    // pre-start ran inside the fresh workspace (its cwd), after creation.
    let pre = fs::read_to_string(dest.join("pre.txt")).unwrap();
    assert_eq!(pre, "feature\n");
}

#[test]
fn a_failing_pre_start_rolls_back_the_fresh_workspace() {
    let repo = TempRepo::init();
    let home = tempfile::tempdir().unwrap();
    let config = write_user_config(home.path(), "pre-start = \"exit 1\"\n");

    let jj = CliJj::at(repo.path().clone());
    let error = create::run(
        &jj,
        CreateArgs {
            name: "feature",
            template: None,
            colocate: Colocate::Undecided,
        },
        &repo.path(),
        Path::new("/home/u"),
        HookParts {
            hooks: &hooks_for(&config),
            logs_dir: None,
        },
        &mut NoGate,
    )
    .expect_err("pre-start failure must abort");

    assert!(matches!(error, create::CreateError::Hook(_)), "{error:?}");

    // Rollback: forgotten in jj, directory gone.
    let names: Vec<_> = jj
        .workspaces()
        .unwrap()
        .into_iter()
        .map(|w| w.name)
        .collect();
    assert!(
        !names.contains(&"feature".to_string()),
        "workspaces: {names:?}"
    );
    assert!(!repo.path().parent().unwrap().join("repo.feature").exists());
}

#[test]
fn creates_no_git_worktree_when_asked_not_to_colocate() {
    // The host is colocated (`jj git init` default): left alone, jj would
    // bridge the new workspace. Not colocalizing must prevent it.
    let repo = TempRepo::init();

    let jj = CliJj::at(repo.path().clone());
    let dest = create::run(
        &jj,
        CreateArgs {
            name: "feature",
            template: None,
            colocate: Colocate::No,
        },
        &repo.path(),
        Path::new("/home/u"),
        HookParts::none(),
        &mut NoGate,
    )
    .expect("create feature without colocation");

    assert!(
        !dest.join(".git").exists(),
        "the workspace must carry no `.git`: {}",
        dest.display()
    );
}

#[test]
fn creates_a_git_worktree_from_a_non_colocated_workspace_when_asked_to_colocate() {
    // Issue #7: from a workspace jj does not colocate (an old
    // `jj git clone`, a pre-0.46 secondary workspace), a new workspace gets
    // no `.git` and git-aware tools are blind to it. Asked to colocate, it
    // gets one whatever the current workspace is.
    let repo = TempRepo::init_non_colocated();

    let jj = CliJj::at(repo.path().clone());
    let dest = create::run(
        &jj,
        CreateArgs {
            name: "feature",
            template: None,
            colocate: Colocate::Yes,
        },
        &repo.path(),
        Path::new("/home/u"),
        HookParts::none(),
        &mut NoGate,
    )
    .expect("create feature colocated");

    assert!(
        dest.join(".git").exists(),
        "the workspace must carry a `.git`: {}",
        dest.display()
    );
}

#[test]
fn exposes_the_namesake_bookmark_as_a_git_branch_once_colocated() {
    let repo = TempRepo::init_non_colocated();

    let jj = CliJj::at(repo.path().clone());
    let dest = create::run(
        &jj,
        CreateArgs {
            name: "feature",
            template: None,
            colocate: Colocate::Yes,
        },
        &repo.path(),
        Path::new("/home/u"),
        HookParts::none(),
        &mut NoGate,
    )
    .expect("create feature colocated");

    // What colocation buys — the reason of issue #7: read from inside the
    // workspace, the bookmark created by `tt switch -c` is a git branch.
    let branches = repo.capture_git_in(
        &dest,
        &["for-each-ref", "refs/heads", "--format=%(refname:short)"],
    );
    assert_eq!(branches, "feature");
}

#[test]
fn inherits_jjs_colocation_from_a_colocated_host_when_undecided() {
    // The contract the "unset = jj decides" default rests on (pinned
    // 0.47.1): a workspace created from a colocated one is colocated too.
    let repo = TempRepo::init();

    let jj = CliJj::at(repo.path().clone());
    let dest = create::run(
        &jj,
        CreateArgs {
            name: "feature",
            template: None,
            colocate: Colocate::Undecided,
        },
        &repo.path(),
        Path::new("/home/u"),
        HookParts::none(),
        &mut NoGate,
    )
    .expect("create feature");

    assert!(
        dest.join(".git").exists(),
        "jj must colocate a workspace created from a colocated one: {}",
        dest.display()
    );
}

#[test]
fn exposes_the_namesake_bookmark_as_a_git_branch_from_a_colocated_host_without_being_asked() {
    // jj exports after every command run from a colocated workspace (pinned
    // 0.47.1): the default path needs no explicit export — only a forced
    // colocation from a non-colocated caller does.
    let repo = TempRepo::init();

    let jj = CliJj::at(repo.path().clone());
    let dest = create::run(
        &jj,
        CreateArgs {
            name: "feature",
            template: None,
            colocate: Colocate::Undecided,
        },
        &repo.path(),
        Path::new("/home/u"),
        HookParts::none(),
        &mut NoGate,
    )
    .expect("create feature");

    let branches = repo.capture_git_in(
        &dest,
        &["for-each-ref", "refs/heads", "--format=%(refname:short)"],
    );
    assert_eq!(branches, "feature");
}
