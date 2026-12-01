//! Test harness: a throwaway real jj repo. Proof tier — requires the `jj`
//! binary on PATH; runs everywhere jj exists (CI installs it).
//!
//! shortcut: `allow(dead_code)` — this module is included per test crate and
//! each crate only exercises part of the harness; per-crate dead-code
//! analysis cannot know that. Remove helpers nobody uses when a milestone
//! lands.

// Per-crate dead-code analysis can't see which helper each test crate uses.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

/// A fresh jj repo in a temp directory, cleaned up on drop.
pub struct TempRepo {
    dir: TempDir,
    config_path: PathBuf,
}

impl TempRepo {
    /// `jj git init repo` with an isolated author config (`JJ_CONFIG`), so
    /// tests never touch the developer's real jj config.
    pub fn init() -> Self {
        Self::init_with(&[])
    }

    /// Same, `--no-colocate`: the host carries no `.git`, so jj gives the
    /// workspaces created from it no Git worktree unless asked (issue #7).
    pub fn init_non_colocated() -> Self {
        Self::init_with(&["--no-colocate"])
    }

    fn init_with(colocation: &[&str]) -> Self {
        let dir = TempDir::new().expect("tempdir for test repo");
        let config_path = dir.path().join("jj-config.toml");
        std::fs::write(
            &config_path,
            "[user]\nname = \"Tatami Tests\"\nemail = \"tatami-tests@example.com\"\n",
        )
        .expect("write jj test config");

        let repo_path = dir.path().join("repo");
        let output = Command::new("jj")
            .arg("git")
            .arg("init")
            .args(colocation)
            .arg(&repo_path)
            // The repo dir does not exist yet; run from the temp dir itself.
            .current_dir(dir.path())
            .env("JJ_CONFIG", &config_path)
            .output()
            .expect("jj binary must be installed and on PATH");
        assert!(
            output.status.success(),
            "jj git init failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        Self { dir, config_path }
    }

    fn run_jj(&self, args: &[&str]) {
        let output = Command::new("jj")
            .args(args)
            .current_dir(self.dir.path().join("repo"))
            .env("JJ_CONFIG", &self.config_path)
            .output()
            .expect("jj binary must be installed and on PATH");
        assert!(
            output.status.success(),
            "jj {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// Runs jj inside a given workspace and returns trimmed stdout.
    pub fn capture_jj_in(&self, workspace: &Path, args: &[&str]) -> String {
        let output = Command::new("jj")
            .args(args)
            .current_dir(workspace)
            .env("JJ_CONFIG", &self.config_path)
            .output()
            .expect("jj binary must be installed and on PATH");
        assert!(
            output.status.success(),
            "jj {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// Runs jj and returns trimmed stdout (for inspecting repo state).
    pub fn capture_jj(&self, args: &[&str]) -> String {
        self.capture_jj_in(&self.dir.path().join("repo"), args)
    }

    /// Runs git inside a workspace and returns trimmed stdout (needs the
    /// `git` binary) — the Git-side view of what colocation buys.
    pub fn capture_git_in(&self, workspace: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(workspace)
            .output()
            .expect("git binary must be installed and on PATH");
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// Root of the freshly created repo. Canonicalized because jj resolves
    /// symlinks in the paths it prints (macOS `/var` → `/private/var`).
    pub fn path(&self) -> PathBuf {
        // Canonicalize resolves the macOS /tmp → /private/tmp mapping (so
        // expected paths match jj's recorded roots) — but canonicalized
        // paths are verbatim on Windows (`\\?\C:\…`) and tatami/jj speak
        // plain paths: simplify.
        dunce::simplified(&self.dir.path().join("repo").canonicalize().unwrap()).to_path_buf()
    }

    /// Directory hosting the repo — itself not a repo (for "outside a repo"
    /// cases).
    pub fn outside_dir(&self) -> &Path {
        self.dir.path()
    }

    /// The isolated jj config file passed as `JJ_CONFIG` — share it with any
    /// subprocess (shells, the tatami binary itself) so tests stay hermetic.
    pub fn jj_config_path(&self) -> &Path {
        &self.config_path
    }

    /// Describes the current workspace's working-copy commit.
    pub fn describe_working_copy(&self, message: &str) {
        self.run_jj(&["describe", "-m", message]);
    }

    /// Adds a secondary workspace as a sibling directory of the repo root.
    pub fn add_workspace(&self, name: &str) {
        self.add_workspace_with(name, &[]);
    }

    /// Same, with extra `jj workspace add` flags (`--colocate`,
    /// `--no-colocate`).
    pub fn add_workspace_with(&self, name: &str, flags: &[&str]) {
        let path = self.outside_dir().join(name);
        let path_str = path.to_str().expect("utf-8 temp path");
        let mut args = vec!["workspace", "add"];
        args.extend(flags);
        args.push(path_str);
        self.run_jj(&args);
    }

    /// Publishes `bookmark` to a throwaway `origin` (needs the `git` binary).
    /// The push records `<bookmark>@origin` — the remote bookmark a forge
    /// merge followed by a fetch leaves behind — so everything reachable from
    /// `main@origin` becomes immutable under jj's default `immutable_heads()`
    /// (`trunk()`).
    pub fn publish(&self, bookmark: &str) {
        let origin = self.dir.path().join("origin.git");
        let output = Command::new("git")
            .args(["init", "--bare", "--quiet"])
            .arg(&origin)
            .output()
            .expect("git binary must be installed and on PATH");
        assert!(
            output.status.success(),
            "git init --bare failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let origin = origin.to_str().expect("utf-8 temp path");
        self.run_jj(&["git", "remote", "add", "origin", origin]);
        self.run_jj(&["git", "push", "--bookmark", bookmark]);
    }
}
