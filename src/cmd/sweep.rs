//! The automatic trash sweep (issue #6): every command run inside a
//! workspace first purges the trash entries older than the user's
//! `trash-retention`.
//!
//! Housekeeping, never the reason a command fails: the sweep reports on the
//! writer (stderr — `tt switch` prints a path on stdout that the wrapper
//! cds into) and every failure is a warning, after which the command
//! proceeds.

use std::io::Write;
use std::path::Path;

use crate::config::load_user_config;
use crate::paths::ConfigEnv;
use crate::state;

/// Sweeps the trash of the repo reachable from `cwd`, as `trash-retention`
/// in the user config directs. Silent when nothing is configured or when
/// `cwd` is not inside a workspace: there is nothing to sweep, and the
/// commands that need a workspace report that themselves.
pub fn run(env: &ConfigEnv, cwd: &Path, now_millis: u64, out: &mut dyn Write) {
    let loaded = match load_user_config(env) {
        Ok(loaded) => loaded,
        Err(error) => {
            // Housekeeping never fails the command; the commands that read
            // the config report the same error themselves.
            let _ = writeln!(out, "tatami: warning: trash retention not applied: {error}");
            return;
        }
    };
    let Some(retention) = loaded.config.trash_retention() else {
        return;
    };
    let Ok(state_dir) = state::state_dir(cwd) else {
        return;
    };
    let report = state::sweep_trash(&state_dir, retention, now_millis);
    // Reports are best effort too: a closed stderr must not fail the command.
    for entry in &report.purged {
        let _ = writeln!(out, "trash: purged {}", entry.display());
    }
    for failure in &report.failed {
        let _ = writeln!(out, "tatami: warning: {failure}");
    }
}

#[cfg(test)]
mod sweep_should {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const DAY: u64 = 24 * 60 * 60 * 1_000;
    /// A realistic clock: November 2026.
    const NOW: u64 = 1_796_000_000_000;

    /// A workspace hosting the shared storage, so its state dir is
    /// `<root>/.jj/tatami`.
    fn workspace() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".jj/repo")).unwrap();
        root
    }

    /// A trashed workspace directory as `tt remove` leaves it. Joined
    /// component by component: a `/` inside a segment survives verbatim on
    /// Windows, while the sweep reports native separators.
    fn trashed(ws: &Path, at: u64) -> PathBuf {
        let entry = ws
            .join(".jj")
            .join("tatami")
            .join("trash")
            .join(format!("ws-{at}"));
        fs::create_dir_all(&entry).unwrap();
        fs::write(entry.join(".env"), "SECRET=1").unwrap();
        entry
    }

    fn user_config(home: &Path, content: &str) -> ConfigEnv {
        let dir = home.join(".config/tatami");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.toml"), content).unwrap();
        ConfigEnv::for_test(home.to_path_buf(), None, None)
    }

    #[test]
    fn purges_nothing_and_says_nothing_when_no_retention_is_configured() {
        let home = tempfile::tempdir().unwrap();
        let env = ConfigEnv::for_test(home.path().to_path_buf(), None, None);
        let ws = workspace();
        let ancient = trashed(ws.path(), 0);
        let mut out = Vec::new();

        run(&env, ws.path(), NOW, &mut out);

        assert!(ancient.exists(), "kept forever, unasked");
        assert!(out.is_empty(), "nothing to report");
    }

    #[test]
    fn stays_silent_outside_any_workspace() {
        let home = tempfile::tempdir().unwrap();
        let env = user_config(home.path(), "trash-retention = \"0d\"\n");
        let nowhere = tempfile::tempdir().unwrap();
        let mut out = Vec::new();

        run(&env, nowhere.path(), NOW, &mut out);

        assert!(out.is_empty(), "no workspace, no trash, no word");
    }

    #[test]
    fn warns_about_a_broken_config_instead_of_sweeping() {
        // An unknowable retention purges nothing — and says why, so the user
        // learns the policy is not applied.
        let home = tempfile::tempdir().unwrap();
        let env = user_config(home.path(), "trash-retention = \"7 days\"\n");
        let ws = workspace();
        let ancient = trashed(ws.path(), NOW - 2 * DAY);
        let mut out = Vec::new();

        run(&env, ws.path(), NOW, &mut out);

        assert!(
            ancient.exists(),
            "nothing is purged under an invalid policy"
        );
        let said = String::from_utf8(out).unwrap();
        assert!(
            said.contains("tatami: warning: trash retention not applied: "),
            "got: {said}"
        );
        assert!(
            said.contains("invalid trash retention `7 days`"),
            "the cause must be visible, got: {said}"
        );
    }

    #[test]
    #[cfg(unix)]
    fn warns_about_an_entry_that_resisted_removal() {
        use std::os::unix::fs::PermissionsExt;

        let home = tempfile::tempdir().unwrap();
        let env = user_config(home.path(), "trash-retention = \"1d\"\n");
        let ws = workspace();
        let stuck = trashed(ws.path(), NOW - 2 * DAY);
        // Read-only directory: its child cannot be unlinked.
        fs::set_permissions(&stuck, fs::Permissions::from_mode(0o555)).unwrap();
        let mut out = Vec::new();

        run(&env, ws.path(), NOW, &mut out);

        // Let the temp dir clean itself up.
        fs::set_permissions(&stuck, fs::Permissions::from_mode(0o755)).unwrap();
        let said = String::from_utf8(out).unwrap();
        assert!(
            said.contains(&format!(
                "tatami: warning: cannot remove expired trash entry {}",
                stuck.display()
            )),
            "got: {said}"
        );
    }

    #[test]
    fn purges_an_expired_entry_and_reports_it() {
        let home = tempfile::tempdir().unwrap();
        let env = user_config(home.path(), "trash-retention = \"1d\"\n");
        let ws = workspace();
        let expired = trashed(ws.path(), NOW - 2 * DAY);
        let mut out = Vec::new();

        run(&env, ws.path(), NOW, &mut out);

        assert!(!expired.exists(), "purged");
        assert_eq!(
            String::from_utf8(out).unwrap(),
            format!("trash: purged {}\n", expired.display())
        );
    }
}
