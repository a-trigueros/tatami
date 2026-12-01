//! Tatami's internal state location (see PLAN.md §5).
//!
//! State is repo-global, so it lives in the `.jj/tatami/` directory of the
//! workspace **hosting** the shared jj repo storage:
//! - in the host workspace itself, `.jj/repo` is a directory;
//! - in secondary workspaces, `.jj/repo` is a pointer *file* whose content is
//!   a path relative to that workspace's `.jj` directory (jj-private format,
//!   verified empirically on jj 0.47.1).

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Deserializer};
use thiserror::Error;

/// Tatami's repo-global state, persisted under the host workspace's
/// `.jj/tatami/` directory. Faked in fast tests, proven against real repos in
/// integration tests.
pub trait WorkspaceState {
    /// The workspace a successful `tt switch -` goes back to.
    fn previous_workspace(&self) -> Result<Option<String>, StateError>;

    /// Records (or clears, with `None`) the previous workspace.
    fn set_previous_workspace(&self, name: Option<&str>) -> Result<(), StateError>;
}

/// File-backed [`WorkspaceState`] for the repo reachable from a workspace.
pub struct FileState {
    dir: PathBuf,
}

/// Name of the previous-workspace file inside the state directory.
const PREVIOUS_FILE: &str = "previous_workspace";

impl FileState {
    /// Resolves the state directory for `workspace_root` (see [`state_dir`]).
    /// The directory itself is created lazily, on first write.
    pub fn for_workspace(workspace_root: &Path) -> Result<Self, StateError> {
        Ok(Self {
            dir: state_dir(workspace_root)?,
        })
    }

    fn previous_path(&self) -> PathBuf {
        self.dir.join(PREVIOUS_FILE)
    }
}

impl WorkspaceState for FileState {
    fn previous_workspace(&self) -> Result<Option<String>, StateError> {
        let path = self.previous_path();
        match fs::read_to_string(&path) {
            Ok(name) => {
                let name = name.trim().to_string();
                if name.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(name))
                }
            }
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(StateError::ReadFile { path, source }),
        }
    }

    fn set_previous_workspace(&self, name: Option<&str>) -> Result<(), StateError> {
        let path = self.previous_path();
        fs::create_dir_all(&self.dir).map_err(|source| StateError::WriteDir {
            path: self.dir.clone(),
            source,
        })?;
        match name {
            Some(name) => fs::write(&path, format!("{name}\n"))
                .map_err(|source| StateError::WriteFile { path, source }),
            None => match fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(source) => Err(StateError::WriteFile { path, source }),
            },
        }
    }
}

/// The workspace hosting the shared repo storage, reachable from
/// `workspace_root`. Stable identity for the whole project across workspaces
/// (state, approvals).
pub fn host_root(workspace_root: &Path) -> Result<PathBuf, StateError> {
    let repo_probe = workspace_root.join(".jj").join("repo");
    if repo_probe.is_dir() {
        return Ok(dunce::simplified(workspace_root).to_path_buf());
    }
    if !repo_probe.is_file() {
        return Err(StateError::NoRepoStorage {
            root: workspace_root.to_path_buf(),
        });
    }

    let pointer = fs::read_to_string(&repo_probe).map_err(|source| StateError::ReadPointer {
        path: repo_probe.clone(),
        source,
    })?;
    let storage = workspace_root
        .join(".jj")
        .join(pointer.trim())
        .canonicalize()
        .map_err(|source| StateError::DanglingPointer {
            path: repo_probe.clone(),
            source,
        })?;
    let root = storage
        .parent()
        .and_then(|jj_dir| jj_dir.parent())
        .map(Path::to_path_buf)
        .map(|root| dunce::simplified(&root).to_path_buf())
        .ok_or_else(|| StateError::MalformedPointer {
            path: repo_probe.clone(),
        })?;
    Ok(root)
}

/// Absolute directory where tatami's repo-global state lives for the repo
/// reachable from `workspace_root`.
///
/// `workspace_root` must be an existing, canonical workspace root — the shape
/// jj itself reports (`jj workspace root` resolves symlinks). Non-canonical
/// inputs would leak symlink differences into the output.
pub fn state_dir(workspace_root: &Path) -> Result<PathBuf, StateError> {
    Ok(host_root(workspace_root)?.join(".jj").join("tatami"))
}

/// True when `workspace_root` hosts the shared repo storage — the workspace
/// whose `.jj/repo` is the real directory, not a pointer file. Removing such
/// a workspace's directory would destroy the storage every other workspace
/// points to.
pub fn hosts_storage(workspace_root: &Path) -> bool {
    workspace_root.join(".jj").join("repo").is_dir()
}

/// Where removed workspace directories wait for disposal.
pub fn trash_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("trash")
}

/// Contents of the trash, oldest first. An absent trash directory is normal.
pub fn trash_entries(state_dir: &Path) -> Result<Vec<PathBuf>, StateError> {
    let dir = trash_dir(state_dir);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|source| StateError::ReadFile {
            path: dir.clone(),
            source,
        })?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    Ok(entries)
}

/// How long a trashed workspace directory stays recoverable before the
/// sweep purges it — `trash-retention` in the user config (issue #6).
/// Holds unix milliseconds: the unit of trash entry names and of the
/// injected clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention(u64);

const HOUR_MILLIS: u64 = 60 * 60 * 1_000;
const DAY_MILLIS: u64 = 24 * HOUR_MILLIS;

#[derive(Debug, Error)]
#[error("invalid trash retention `{raw}`: expected `<n>d` or `<n>h`, e.g. `7d`")]
pub struct RetentionError {
    raw: String,
}

/// Parsed through [`FromStr`], so an invalid value fails the config load
/// instead of being ignored.
impl<'de> Deserialize<'de> for Retention {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(serde::de::Error::custom)
    }
}

impl fmt::Display for Retention {
    /// Canonical `<n>d`, else `<n>h` — by construction a whole number of hours.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_multiple_of(DAY_MILLIS) {
            write!(f, "{}d", self.0 / DAY_MILLIS)
        } else {
            write!(f, "{}h", self.0 / HOUR_MILLIS)
        }
    }
}

impl Retention {
    /// The retention in unix milliseconds.
    pub fn as_millis(self) -> u64 {
        self.0
    }
}

impl FromStr for Retention {
    type Err = RetentionError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        // By last character, not by byte offset: a multi-byte suffix must
        // never split a char boundary.
        let mut characters = raw.chars();
        let unit_millis = match characters.next_back() {
            Some('d') => DAY_MILLIS,
            Some('h') => HOUR_MILLIS,
            Some(_) | None => return Err(invalid(raw)),
        };
        characters
            .as_str()
            .parse::<u32>()
            // No overflow: a u32 of days stays far below u64::MAX millis.
            .map(|amount| Self(u64::from(amount) * unit_millis))
            .map_err(|_| invalid(raw))
    }
}

fn invalid(raw: &str) -> RetentionError {
    RetentionError {
        raw: raw.to_string(),
    }
}

/// Outcome of a [`sweep_trash`]: what was purged, and what resisted. Best
/// effort — one entry stops none of the others.
#[derive(Debug, Default)]
pub struct SweepReport {
    pub purged: Vec<PathBuf>,
    pub failed: Vec<SweepFailure>,
}

/// What the sweep could not do, with the filesystem's reason.
#[derive(Debug, Error)]
pub enum SweepFailure {
    #[error("cannot sweep the trash: {source}")]
    List {
        #[source]
        source: StateError,
    },
    #[error("cannot remove expired trash entry {entry}: {source}")]
    Remove {
        entry: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Purges every trash entry at least `retention` old at `now_millis`.
pub fn sweep_trash(state_dir: &Path, retention: Retention, now_millis: u64) -> SweepReport {
    let mut report = SweepReport {
        purged: Vec::new(),
        failed: Vec::new(),
    };
    let entries = trash_entries(state_dir).unwrap_or_else(|source| {
        report.failed.push(SweepFailure::List { source });
        Vec::new()
    });
    for entry in entries {
        if !trashed_at(&entry)
            .is_some_and(|at| now_millis.saturating_sub(at) >= retention.as_millis())
        {
            continue;
        }
        match remove_entry(&entry) {
            Ok(()) => report.purged.push(entry),
            Err(source) => report.failed.push(SweepFailure::Remove { entry, source }),
        }
    }
    report
}

/// A trash entry is whatever sits in the directory: a directory tatami
/// moved there, or a stray file — both go the same way.
fn remove_entry(entry: &Path) -> std::io::Result<()> {
    if entry.is_dir() {
        fs::remove_dir_all(entry)
    } else {
        fs::remove_file(entry)
    }
}

/// When the entry was trashed, read from the `<millis>` suffix `tt remove`
/// gives it. `None` for anything not named that way: an entry that cannot be
/// dated cannot be proven expired, so it is never purged.
fn trashed_at(entry: &Path) -> Option<u64> {
    let at = entry
        .file_name()?
        .to_str()?
        .rsplit_once('-')?
        .1
        .parse()
        .ok()?;
    (at >= EARLIEST_TRASHED_AT).then_some(at)
}

/// September 2001 in unix millis. Nothing tatami trashed can predate it, so
/// a smaller number is part of a hand-made name (`backup-2024`), not a clock.
const EARLIEST_TRASHED_AT: u64 = 1_000_000_000_000;

/// Empties the trash — destructive: trashed directories hold files that may
/// exist nowhere else (ignored files like `.env`). Callers must guard.
pub fn clear_trash(state_dir: &Path) -> Result<(), StateError> {
    let dir = trash_dir(state_dir);
    if !dir.is_dir() {
        return Ok(());
    }
    fs::remove_dir_all(&dir).map_err(|source| StateError::WriteDir { path: dir, source })
}

#[derive(Debug, Error)]
pub enum StateError {
    /// Not a workspace at all (no `.jj/repo`, neither directory nor pointer).
    #[error("no jj repo storage under {root}")]
    NoRepoStorage { root: PathBuf },
    #[error("cannot read jj repo pointer {path}: {source}")]
    ReadPointer {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The pointer file exists but its target storage is gone — typically the
    /// host workspace directory was removed.
    #[error("jj repo pointer {path} leads to missing storage: {source}")]
    DanglingPointer {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("jj repo pointer {path} does not lead to a workspace root")]
    MalformedPointer { path: PathBuf },
    #[error("cannot create tatami state directory {path}: {source}")]
    WriteDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot write tatami state file {path}: {source}")]
    WriteFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot read tatami state file {path}: {source}")]
    ReadFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[cfg(test)]
mod state_dir_should {
    use super::*;
    use pretty_assertions::assert_eq;

    fn mkdir_all(path: &Path) {
        fs::create_dir_all(path).unwrap();
    }

    #[test]
    fn returns_the_local_tatami_dir_when_this_workspace_hosts_the_storage() {
        let root = tempfile::tempdir().unwrap();
        mkdir_all(&root.path().join(".jj/repo"));

        let state = state_dir(root.path()).unwrap();

        assert_eq!(state, root.path().join(".jj/tatami"));
    }

    #[test]
    fn follows_the_pointer_file_to_the_host_workspace() {
        let parent = tempfile::tempdir().unwrap();
        mkdir_all(&parent.path().join("main/.jj/repo"));
        mkdir_all(&parent.path().join("ws2/.jj"));
        fs::write(parent.path().join("ws2/.jj/repo"), "../../main/.jj/repo").unwrap();
        // The contract requires canonical workspace roots (as jj reports).
        // Canonicalize, then simplify: verbatim (`\\?\…`) on Windows, plain
        // elsewhere — matching what state_dir returns.
        let main =
            dunce::simplified(&parent.path().join("main").canonicalize().unwrap()).to_path_buf();
        let ws2 =
            dunce::simplified(&parent.path().join("ws2").canonicalize().unwrap()).to_path_buf();

        let state = state_dir(&ws2).unwrap();

        assert_eq!(state, main.join(".jj/tatami"));
    }

    #[test]
    fn fails_when_there_is_no_repo_storage_at_all() {
        let root = tempfile::tempdir().unwrap();

        let error = state_dir(root.path()).unwrap_err();

        assert!(
            matches!(error, StateError::NoRepoStorage { .. }),
            "expected NoRepoStorage, got: {error:?}"
        );
    }

    #[test]
    fn fails_when_the_pointer_leads_to_removed_storage() {
        let parent = tempfile::tempdir().unwrap();
        let ws2 = parent.path().join("ws2");
        mkdir_all(&ws2.join(".jj"));
        fs::write(ws2.join(".jj/repo"), "../../gone/.jj/repo").unwrap();

        let error = state_dir(&ws2).unwrap_err();

        assert!(
            matches!(error, StateError::DanglingPointer { .. }),
            "expected DanglingPointer, got: {error:?}"
        );
    }
}

#[cfg(test)]
mod hosts_storage_should {
    use super::*;

    fn mkdir_all(path: &Path) {
        fs::create_dir_all(path).unwrap();
    }

    #[test]
    fn recognizes_the_hosting_workspace_by_its_real_repo_dir() {
        let parent = tempfile::tempdir().unwrap();
        let main = parent.path().join("main");
        let ws2 = parent.path().join("ws2");
        mkdir_all(&main.join(".jj/repo"));
        mkdir_all(&ws2.join(".jj"));
        fs::write(ws2.join(".jj/repo"), "../main/.jj/repo").unwrap();

        assert!(hosts_storage(&main));
        assert!(!hosts_storage(&ws2));
    }

    #[test]
    fn answers_false_outside_any_workspace() {
        let empty = tempfile::tempdir().unwrap();
        assert!(!hosts_storage(empty.path()));
    }
}

#[cfg(test)]
mod file_state_should {
    use super::*;
    use pretty_assertions::assert_eq;

    fn mkdir_all(path: &Path) {
        fs::create_dir_all(path).unwrap();
    }

    /// A workspace-shaped temp dir: hosts its own repo storage, so the state
    /// dir is `<root>/.jj/tatami`.
    fn workspace() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        mkdir_all(&root.path().join(".jj/repo"));
        root
    }

    #[test]
    fn round_trips_the_previous_workspace() {
        let root = workspace();
        let state = FileState::for_workspace(root.path()).unwrap();

        state.set_previous_workspace(Some("ws2")).unwrap();

        assert_eq!(state.previous_workspace().unwrap(), Some("ws2".to_string()));
    }

    #[test]
    fn answers_none_when_nothing_was_recorded() {
        let root = workspace();
        let state = FileState::for_workspace(root.path()).unwrap();

        assert_eq!(state.previous_workspace().unwrap(), None);
    }

    #[test]
    fn clears_the_previous_workspace() {
        let root = workspace();
        let state = FileState::for_workspace(root.path()).unwrap();
        state.set_previous_workspace(Some("ws2")).unwrap();

        state.set_previous_workspace(None).unwrap();

        assert_eq!(state.previous_workspace().unwrap(), None);
    }

    #[test]
    fn stores_the_state_in_the_host_workspaces_tatami_dir() {
        let root = workspace();
        let state = FileState::for_workspace(root.path()).unwrap();

        state.set_previous_workspace(Some("ws2")).unwrap();

        assert_eq!(
            fs::read_to_string(root.path().join(".jj/tatami/previous_workspace")).unwrap(),
            "ws2\n"
        );
    }

    #[test]
    fn treats_an_empty_state_file_as_unrecorded() {
        let root = workspace();
        let state = FileState::for_workspace(root.path()).unwrap();
        fs::create_dir_all(root.path().join(".jj/tatami")).unwrap();
        fs::write(root.path().join(".jj/tatami/previous_workspace"), "  \n").unwrap();

        assert_eq!(state.previous_workspace().unwrap(), None);
    }
}

#[cfg(test)]
mod trash_should {
    use super::*;
    use pretty_assertions::assert_eq;

    fn mkdir_all(path: &Path) {
        fs::create_dir_all(path).unwrap();
    }

    #[test]
    fn lists_trash_entries_sorted_and_tolerates_an_absent_directory() {
        let state = tempfile::tempdir().unwrap();
        assert_eq!(trash_entries(state.path()).unwrap(), Vec::<PathBuf>::new());

        let trash = state.path().join("trash");
        mkdir_all(&trash.join("b"));
        fs::write(trash.join("b/.env"), "SECRET=1").unwrap();
        mkdir_all(&trash.join("a"));

        let entries = trash_entries(state.path()).unwrap();
        assert_eq!(
            entries,
            vec![trash.join("a"), trash.join("b")],
            "oldest name first"
        );
    }

    #[test]
    fn clear_trash_removes_every_entry_and_tolerates_an_absent_directory() {
        let state = tempfile::tempdir().unwrap();
        clear_trash(state.path()).unwrap();

        mkdir_all(&state.path().join("trash/ws1"));
        fs::write(state.path().join("trash/ws1/.env"), "SECRET=1").unwrap();

        clear_trash(state.path()).unwrap();

        assert_eq!(trash_entries(state.path()).unwrap(), Vec::<PathBuf>::new());
    }
}

#[cfg(test)]
mod sweep_trash_should {
    use super::*;
    use pretty_assertions::assert_eq;

    const DAY: u64 = 24 * 60 * 60 * 1_000;
    /// A realistic clock: November 2026.
    const NOW: u64 = 1_796_000_000_000;

    /// Any directory dropped in the trash, under the exact `name` given.
    fn entry(state: &Path, name: &str) -> PathBuf {
        let entry = trash_dir(state).join(name);
        fs::create_dir_all(&entry).unwrap();
        fs::write(entry.join(".env"), "SECRET=1").unwrap();
        entry
    }

    /// A trashed workspace directory as `tt remove` leaves it, named with the
    /// millis of its removal.
    fn trashed(state: &Path, name: &str, at: u64) -> PathBuf {
        entry(state, &format!("{name}-{at}"))
    }

    #[test]
    fn purges_an_entry_older_than_the_retention() {
        let state = tempfile::tempdir().unwrap();
        let expired = trashed(state.path(), "ws", NOW - DAY - 1);

        let report = sweep_trash(state.path(), "1d".parse().unwrap(), NOW);

        assert_eq!(report.purged, vec![expired.clone()]);
        assert!(!expired.exists(), "the directory is gone");
    }

    #[test]
    fn keeps_an_entry_younger_than_the_retention() {
        let state = tempfile::tempdir().unwrap();
        let fresh = trashed(state.path(), "ws", NOW - DAY + 1);

        let report = sweep_trash(state.path(), "1d".parse().unwrap(), NOW);

        assert_eq!(report.purged, Vec::<PathBuf>::new());
        assert!(fresh.join(".env").exists(), "still recoverable");
    }

    #[test]
    fn purges_an_entry_exactly_at_the_retention() {
        // The retention is an expiry, not a grace period: reached means purged.
        let state = tempfile::tempdir().unwrap();
        let reached = trashed(state.path(), "ws", NOW - DAY);

        let report = sweep_trash(state.path(), "1d".parse().unwrap(), NOW);

        assert_eq!(report.purged, vec![reached]);
    }

    #[test]
    fn never_purges_an_entry_whose_name_carries_no_timestamp() {
        // Not produced by `tt remove`: undatable, so not provably expired —
        // even under a zero retention.
        let state = tempfile::tempdir().unwrap();
        for undatable in ["manual-copy", "ws", "ws-not-a-date", "123"] {
            entry(state.path(), undatable);
        }

        let report = sweep_trash(state.path(), "0d".parse().unwrap(), NOW);

        assert_eq!(report.purged, Vec::<PathBuf>::new());
        assert_eq!(trash_entries(state.path()).unwrap().len(), 4, "all kept");
    }

    #[test]
    fn never_purges_an_entry_whose_suffix_is_not_a_unix_timestamp() {
        // A hand-made `backup-2024` parses as an integer: read as millis it
        // would date from 1970 and be purged on sight.
        let state = tempfile::tempdir().unwrap();
        for handmade in ["backup-2024", "ws-456", "ws-000000000000000999"] {
            entry(state.path(), handmade);
        }

        let report = sweep_trash(state.path(), "0d".parse().unwrap(), NOW);

        assert_eq!(report.purged, Vec::<PathBuf>::new());
        assert_eq!(trash_entries(state.path()).unwrap().len(), 3, "all kept");
    }

    #[test]
    fn purges_every_dated_entry_under_a_zero_retention() {
        // `"0d"` is the opt-in out of the trash: the next command removes
        // what the previous one trashed, however recent.
        let state = tempfile::tempdir().unwrap();
        let just_now = trashed(state.path(), "ws", NOW);

        let report = sweep_trash(state.path(), "0d".parse().unwrap(), NOW);

        assert_eq!(report.purged, vec![just_now]);
    }

    #[test]
    fn purges_a_stray_file_past_the_retention_like_any_entry() {
        let state = tempfile::tempdir().unwrap();
        fs::create_dir_all(trash_dir(state.path())).unwrap();
        let stray = trash_dir(state.path()).join(format!("notes-{}", NOW - 2 * DAY));
        fs::write(&stray, "left by hand").unwrap();

        let report = sweep_trash(state.path(), "1d".parse().unwrap(), NOW);

        assert_eq!(report.purged, vec![stray.clone()]);
        assert!(!stray.exists());
    }

    #[test]
    #[cfg(unix)]
    fn reports_an_entry_that_resists_removal_and_still_purges_the_others() {
        use std::os::unix::fs::PermissionsExt;

        let state = tempfile::tempdir().unwrap();
        let stuck = trashed(state.path(), "stuck", NOW - 2 * DAY);
        let expired = trashed(state.path(), "ws", NOW - 2 * DAY);
        // Read-only directory: its child cannot be unlinked.
        fs::set_permissions(&stuck, fs::Permissions::from_mode(0o555)).unwrap();

        let report = sweep_trash(state.path(), "1d".parse().unwrap(), NOW);

        // Let the temp dir clean itself up.
        fs::set_permissions(&stuck, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            report.purged,
            vec![expired],
            "one stuck entry stops nothing"
        );
        assert!(matches!(
            report.failed[..],
            [SweepFailure::Remove { ref entry, .. }] if entry == &stuck
        ));
    }

    #[test]
    #[cfg(unix)]
    fn reports_a_trash_directory_it_cannot_list() {
        use std::os::unix::fs::PermissionsExt;

        let state = tempfile::tempdir().unwrap();
        fs::create_dir_all(trash_dir(state.path())).unwrap();
        // Writable but unreadable: listing it fails.
        fs::set_permissions(trash_dir(state.path()), fs::Permissions::from_mode(0o333)).unwrap();

        let report = sweep_trash(state.path(), "1d".parse().unwrap(), NOW);

        // Let the temp dir clean itself up.
        fs::set_permissions(trash_dir(state.path()), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(report.purged.is_empty());
        assert!(matches!(
            report.failed[..],
            [SweepFailure::List {
                source: StateError::ReadFile { ref path, .. }
            }] if path == &trash_dir(state.path())
        ));
    }
}

#[cfg(test)]
mod retention_should {
    use super::*;

    #[test]
    fn refuses_a_retention_without_a_unit() {
        let error = "7".parse::<Retention>().unwrap_err();

        assert!(
            error.to_string().contains("expected `<n>d` or `<n>h`"),
            "the error must tell the user the expected shape, got: {error}"
        );
    }

    #[test]
    fn reads_days_as_milliseconds() {
        assert_eq!(
            "7d".parse::<Retention>().unwrap().as_millis(),
            7 * 24 * 60 * 60 * 1_000
        );
    }

    #[test]
    fn reads_hours_as_milliseconds() {
        assert_eq!(
            "12h".parse::<Retention>().unwrap().as_millis(),
            12 * 60 * 60 * 1_000
        );
    }

    #[test]
    fn refuses_retentions_outside_the_number_and_unit_shape() {
        for raw in ["", "-1d", "99999999999d", "7D", " 7d", "7days"] {
            assert!(
                raw.parse::<Retention>().is_err(),
                "`{raw}` must be refused, not guessed"
            );
        }
    }

    #[test]
    fn reads_zero_as_a_retention_that_purges_at_the_next_command() {
        assert_eq!("0d".parse::<Retention>().unwrap().as_millis(), 0);
    }

    #[test]
    fn refuses_a_retention_whose_amount_is_not_a_number() {
        assert!(
            "xd".parse::<Retention>().is_err(),
            "the unit alone does not make a retention"
        );
    }
}
