//! User config loading: schema (see [`schema`]) and resolution order.
//!
//! Resolution: tatami's own user config first, worktrunk's as fallback. The
//! full layering (project config, env vars, `--config-set`) lands with the
//! milestones that consume those layers.

pub mod schema;

pub use schema::{CommandSpec, ProjectConfig, UserConfig};

use std::fs;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::jj::Colocate;
use crate::paths::{ConfigEnv, UserConfigSource};

/// The user config as loaded: which file won, where it lives, and its parsed
/// content. `source: None` means no config file exists anywhere — a missing
/// config is normal (defaults apply), a broken one is not.
#[derive(Debug)]
pub struct LoadedUserConfig {
    pub source: Option<UserConfigSource>,
    pub path: Option<PathBuf>,
    pub config: UserConfig,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("cannot read config file {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot parse config file {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("cannot write the output: {source}")]
    OutputWrite {
        #[source]
        source: std::io::Error,
    },
}

/// Loads the first existing user config candidate. A file that exists but
/// fails to parse is an error — never a silent fallback to the next candidate.
pub fn load_user_config(env: &ConfigEnv) -> Result<LoadedUserConfig, ConfigError> {
    for (source, path) in env.user_config_candidates() {
        if !path.is_file() {
            continue;
        }
        let raw = fs::read_to_string(&path).map_err(|source| ConfigError::Read {
            path: path.clone(),
            source,
        })?;
        let config = toml::from_str(&raw).map_err(|source| ConfigError::Parse {
            path: path.clone(),
            source,
        })?;
        return Ok(LoadedUserConfig {
            source: Some(source),
            path: Some(path),
            config,
        });
    }
    Ok(LoadedUserConfig {
        source: None,
        path: None,
        config: UserConfig::default(),
    })
}

/// Which config file a setting came from — shared by user and project
/// configs (tatami's own file first, worktrunk's as fallback).
pub use crate::paths::UserConfigSource as ConfigSource;

/// The project config as loaded from the workspace.
#[derive(Debug)]
pub struct LoadedProjectConfig {
    pub source: Option<ConfigSource>,
    pub path: Option<PathBuf>,
    pub config: ProjectConfig,
}

/// Loads the project config from `workspace_root/.config/`: tatami's file
/// first, worktrunk's `wt.toml` as fallback. No file = defaults (the loaded
/// value mirrors [`load_user_config`]).
pub fn load_project_config(workspace_root: &Path) -> Result<LoadedProjectConfig, ConfigError> {
    let dir = workspace_root.join(".config");
    let candidates = [
        (ConfigSource::Tatami, dir.join("tatami.toml")),
        (ConfigSource::WorktrunkFallback, dir.join("wt.toml")),
    ];
    for (source, path) in candidates {
        if !path.is_file() {
            continue;
        }
        let raw = fs::read_to_string(&path).map_err(|source| ConfigError::Read {
            path: path.clone(),
            source,
        })?;
        let config = toml::from_str(&raw).map_err(|source| ConfigError::Parse {
            path: path.clone(),
            source,
        })?;
        return Ok(LoadedProjectConfig {
            source: Some(source),
            path: Some(path),
            config,
        });
    }
    Ok(LoadedProjectConfig {
        source: None,
        path: None,
        config: ProjectConfig::default(),
    })
}

/// The colocation choice for a new workspace (issue #7): the command-line
/// flag wins, then the project config, then the user config; unset
/// everywhere leaves the decision to jj ([`Colocate::Undecided`]).
pub fn resolve_colocate(flag: Option<bool>, project: Option<bool>, user: Option<bool>) -> Colocate {
    match flag.or(project).or(user) {
        Some(true) => Colocate::Yes,
        Some(false) => Colocate::No,
        None => Colocate::Undecided,
    }
}

/// `tt config show` — prints the resolved user config location, its source,
/// and the effective workspace location template.
pub fn config_show(env: &ConfigEnv, out: &mut dyn std::io::Write) -> Result<(), ConfigError> {
    let loaded = load_user_config(env)?;
    match (&loaded.source, &loaded.path) {
        (Some(source), Some(path)) => {
            writeln!(out, "user config: {} ({})", path.display(), source.label())
        }
        (None, _) => writeln!(out, "user config: none (defaults)"),
        (Some(_), None) => unreachable!("a loaded config always knows its file"),
    }
    .map_err(|source| ConfigError::OutputWrite { source })?;
    match loaded.config.workspace_path() {
        Some(template) => writeln!(out, "workspace-path: {template}"),
        None => writeln!(out, "workspace-path: not set"),
    }
    .map_err(|source| ConfigError::OutputWrite { source })?;
    match loaded.config.workspace_colocate {
        Some(choice) => writeln!(out, "workspace-colocate: {choice}"),
        None => writeln!(out, "workspace-colocate: not set (jj decides)"),
    }
    .map_err(|source| ConfigError::OutputWrite { source })?;
    match loaded.config.trash_retention() {
        Some(retention) => writeln!(out, "trash-retention: {retention}"),
        None => writeln!(out, "trash-retention: not set (kept forever)"),
    }
    .map_err(|source| ConfigError::OutputWrite { source })?;
    Ok(())
}

#[cfg(test)]
mod config_show_should {
    use super::*;
    use crate::config::config_test_support::{env_for, write};

    fn show(home: &Path) -> String {
        let mut out = Vec::new();
        config_show(&env_for(home), &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn reports_the_user_colocation_setting() {
        let home = tempfile::tempdir().unwrap();
        write(home.path(), "tatami", "workspace-colocate = true\n");

        assert!(
            show(home.path()).contains("workspace-colocate: true"),
            "a set key must be reported"
        );
    }

    #[test]
    fn reports_the_trash_retention() {
        let home = tempfile::tempdir().unwrap();
        write(home.path(), "tatami", "trash-retention = \"7d\"\n");

        assert!(
            show(home.path()).contains("trash-retention: 7d"),
            "a set key must be reported"
        );
    }

    #[test]
    fn says_so_when_the_trash_retention_is_unset() {
        let home = tempfile::tempdir().unwrap();

        assert!(
            show(home.path()).contains("trash-retention: not set (kept forever)"),
            "an unset key must say what that means: nothing is ever purged"
        );
    }

    #[test]
    fn says_so_when_the_user_colocation_setting_is_unset() {
        let home = tempfile::tempdir().unwrap();

        assert!(
            show(home.path()).contains("workspace-colocate: not set"),
            "an unset key must be reported as such"
        );
    }
}

/// Config files laid out under a fake home, shared by the test modules.
#[cfg(test)]
mod config_test_support {
    use super::*;

    pub(super) fn env_for(home: &Path) -> ConfigEnv {
        ConfigEnv::for_test(home.to_path_buf(), None, None)
    }

    pub(super) fn write(home: &Path, tool: &str, content: &str) {
        let dir = home.join(".config").join(tool);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.toml"), content).unwrap();
    }
}

#[cfg(test)]
mod resolve_colocate_should {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn lets_the_flag_decide_over_every_config() {
        assert_eq!(
            resolve_colocate(Some(true), Some(false), Some(false)),
            Colocate::Yes
        );
        assert_eq!(
            resolve_colocate(Some(false), Some(true), Some(true)),
            Colocate::No
        );
    }

    #[test]
    fn lets_the_project_decide_over_the_user() {
        assert_eq!(
            resolve_colocate(None, Some(true), Some(false)),
            Colocate::Yes
        );
        assert_eq!(
            resolve_colocate(None, Some(false), Some(true)),
            Colocate::No
        );
    }

    #[test]
    fn lets_the_user_decide_when_flag_and_project_are_silent() {
        assert_eq!(resolve_colocate(None, None, Some(true)), Colocate::Yes);
        assert_eq!(resolve_colocate(None, None, Some(false)), Colocate::No);
    }

    #[test]
    fn leaves_the_decision_to_jj_when_everything_is_silent() {
        // Today's behaviour, preserved: no flag reaches `jj workspace add`.
        assert_eq!(resolve_colocate(None, None, None), Colocate::Undecided);
    }
}

#[cfg(test)]
mod load_project_config_should {
    use super::*;
    use crate::paths::UserConfigSource as Source;

    #[test]
    fn loads_the_tatami_project_file_when_it_exists() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(".config");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("tatami.toml"),
            "[post-start]\nserver = \"npm run dev\"\n",
        )
        .unwrap();
        fs::write(dir.join("wt.toml"), "pre-start = \"never\"\n").unwrap();

        let loaded = load_project_config(root.path()).unwrap();

        assert_eq!(loaded.source, Some(Source::Tatami));
        assert!(
            loaded
                .config
                .hook(crate::hook::HookPhase::PostStart)
                .is_some(),
            "the tatami file wins, not the worktrunk one"
        );
        assert!(
            loaded
                .config
                .hook(crate::hook::HookPhase::PreStart)
                .is_none(),
            "fallback keys must not leak in"
        );
    }

    #[test]
    fn falls_back_to_worktrunks_wt_toml() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(".config");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("wt.toml"), "pre-start = \"npm install\"\n").unwrap();

        let loaded = load_project_config(root.path()).unwrap();

        assert_eq!(loaded.source, Some(Source::WorktrunkFallback));
        assert!(
            loaded
                .config
                .hook(crate::hook::HookPhase::PreStart)
                .is_some()
        );
    }

    #[test]
    fn uses_defaults_when_no_project_file_exists() {
        let root = tempfile::tempdir().unwrap();

        let loaded = load_project_config(root.path()).unwrap();

        assert_eq!(loaded.source, None);
        assert_eq!(loaded.path, None);
    }

    #[test]
    fn fails_when_a_project_file_is_invalid() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(".config");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("tatami.toml"), "[[[ nope\n").unwrap();
        let dir_wt = root.path().join(".config");
        fs::write(dir_wt.join("wt.toml"), "pre-start = \"never\"\n").unwrap();

        let error = load_project_config(root.path()).unwrap_err();

        assert!(
            matches!(error, ConfigError::Parse { .. }),
            "invalid project file must not silently fall back: {error:?}"
        );
    }
}

#[cfg(test)]
mod load_user_config_should {
    use super::*;
    use crate::config::config_test_support::{env_for, write};
    use crate::paths::UserConfigSource as Source;
    use pretty_assertions::{assert_eq, assert_str_eq};

    #[test]
    fn loads_the_tatami_config_when_it_exists() {
        let home = tempfile::tempdir().unwrap();
        write(
            home.path(),
            "tatami",
            "workspace-path = \".ws/{{ workspace }}\"\n",
        );
        write(
            home.path(),
            "worktrunk",
            "worktree-path = \".wt/{{ branch }}\"\n",
        );

        let loaded = load_user_config(&env_for(home.path())).unwrap();

        assert_eq!(loaded.source, Some(Source::Tatami));
        assert_eq!(
            loaded.path.as_deref(),
            Some(
                home.path()
                    .join(".config")
                    .join("tatami")
                    .join("config.toml")
                    .as_path()
            )
        );
        assert_str_eq!(
            loaded.config.workspace_path().unwrap(),
            ".ws/{{ workspace }}"
        );
    }

    #[test]
    fn falls_back_to_the_worktrunk_config_when_tatami_is_absent() {
        let home = tempfile::tempdir().unwrap();
        write(
            home.path(),
            "worktrunk",
            "worktree-path = \".wt/{{ branch }}\"\n",
        );

        let loaded = load_user_config(&env_for(home.path())).unwrap();

        assert_eq!(loaded.source, Some(Source::WorktrunkFallback));
        assert_str_eq!(loaded.config.workspace_path().unwrap(), ".wt/{{ branch }}");
    }

    #[test]
    fn uses_defaults_when_no_config_exists() {
        let home = tempfile::tempdir().unwrap();

        let loaded = load_user_config(&env_for(home.path())).unwrap();

        assert_eq!(loaded.source, None);
        assert_eq!(loaded.path, None);
        assert_eq!(loaded.config.workspace_path(), None);
    }

    #[test]
    fn fails_rather_than_falling_back_when_the_tatami_config_is_invalid() {
        let home = tempfile::tempdir().unwrap();
        write(home.path(), "tatami", "[[[ not toml ]]\n");
        write(
            home.path(),
            "worktrunk",
            "worktree-path = \".wt/{{ branch }}\"\n",
        );

        let error = load_user_config(&env_for(home.path())).unwrap_err();

        assert!(
            matches!(error, ConfigError::Parse { .. }),
            "expected a parse error, got: {error:?}"
        );
    }
}
