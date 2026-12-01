//! Tatami config schema — strictly worktrunk-compatible (same keys, same
//! shapes), parsed leniently.
//!
//! Lenient means: unknown keys are ignored. A shared worktrunk config keeps
//! loading while tatami implements sections progressively; a typed model is
//! added when a milestone first consumes the section it models.

use std::collections::BTreeMap;

use serde::Deserialize;

/// A hook or alias value, in one of worktrunk's three shapes (PLAN §4):
/// one command string, named concurrent commands, or an ordered pipeline of
/// steps (concurrent within a step; a failed step stops the pipeline).
/// TOML cannot mix the table and array-of-tables shapes for one key, so a
/// given hook always has exactly one shape.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum CommandSpec {
    Single(String),
    Concurrent(BTreeMap<String, String>),
    Pipeline(Vec<BTreeMap<String, String>>),
}

/// The shared, checked-in project config (`.config/tatami.toml`, fallback
/// `.config/wt.toml`). Deliberately narrower than [`UserConfig`]: no
/// `workspace-path` — the repository does not dictate personal layout. What
/// it carries is what makes approvals necessary: shared hooks — plus the one
/// setting a project's tooling may require of every workspace: colocation.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct ProjectConfig {
    /// Whether new workspaces get a Git worktree (issue #7) — a project
    /// whose tooling reads Git branches requires it. Wins over the user's
    /// `workspace-colocate`; `tt switch -c --colocate/--no-colocate` wins
    /// over both.
    #[serde(rename = "workspace-colocate")]
    pub workspace_colocate: Option<bool>,
    #[serde(rename = "pre-switch")]
    pre_switch: Option<CommandSpec>,
    #[serde(rename = "post-switch")]
    post_switch: Option<CommandSpec>,
    #[serde(rename = "pre-start")]
    pre_start: Option<CommandSpec>,
    #[serde(rename = "post-start")]
    post_start: Option<CommandSpec>,
    #[serde(rename = "pre-remove")]
    pre_remove: Option<CommandSpec>,
    #[serde(rename = "post-remove")]
    post_remove: Option<CommandSpec>,
    #[serde(rename = "pre-merge")]
    pre_merge: Option<CommandSpec>,
    #[serde(rename = "post-merge")]
    post_merge: Option<CommandSpec>,
    #[serde(rename = "pre-commit")]
    pre_commit: Option<CommandSpec>,
    #[serde(rename = "post-commit")]
    post_commit: Option<CommandSpec>,
    /// Shared aliases, gated by approval like project hooks.
    pub aliases: Option<BTreeMap<String, CommandSpec>>,
    /// Sections tatami does not execute yet (list, forge, step…).
    #[serde(flatten)]
    unparsed: BTreeMap<String, toml::Value>,
}

impl ProjectConfig {
    pub fn hook(&self, phase: crate::hook::HookPhase) -> Option<&CommandSpec> {
        match phase {
            crate::hook::HookPhase::PreSwitch => self.pre_switch.as_ref(),
            crate::hook::HookPhase::PostSwitch => self.post_switch.as_ref(),
            crate::hook::HookPhase::PreStart => self.pre_start.as_ref(),
            crate::hook::HookPhase::PostStart => self.post_start.as_ref(),
            crate::hook::HookPhase::PreRemove => self.pre_remove.as_ref(),
            crate::hook::HookPhase::PostRemove => self.post_remove.as_ref(),
            crate::hook::HookPhase::PreMerge => self.pre_merge.as_ref(),
            crate::hook::HookPhase::PostMerge => self.post_merge.as_ref(),
            crate::hook::HookPhase::PreCommit => self.pre_commit.as_ref(),
            crate::hook::HookPhase::PostCommit => self.post_commit.as_ref(),
        }
    }
}

/// The user config file's content.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct UserConfig {
    /// Where tatami creates workspaces (template, expanded later).
    #[serde(rename = "workspace-path")]
    workspace_path: Option<String>,
    /// Legacy worktrunk key, honored when `workspace-path` is absent.
    #[serde(rename = "worktree-path")]
    worktree_path: Option<String>,
    /// Whether new workspaces get a Git worktree (issue #7): `true` forces
    /// colocation, `false` forbids it, unset leaves the decision to jj —
    /// which colocates when the current workspace is. Overridable per run
    /// with `tt switch -c --colocate/--no-colocate`.
    #[serde(rename = "workspace-colocate")]
    pub workspace_colocate: Option<bool>,
    /// How long removed workspace directories stay recoverable in the
    /// trash before the automatic sweep purges them (issue #6). Unset means
    /// forever — purging is opt-in, trashed directories hold ignored files
    /// that may exist nowhere else.
    #[serde(rename = "trash-retention")]
    trash_retention: Option<crate::state::Retention>,
    #[serde(rename = "pre-switch")]
    pre_switch: Option<CommandSpec>,
    #[serde(rename = "post-switch")]
    post_switch: Option<CommandSpec>,
    #[serde(rename = "pre-start")]
    pre_start: Option<CommandSpec>,
    #[serde(rename = "post-start")]
    post_start: Option<CommandSpec>,
    #[serde(rename = "pre-remove")]
    pre_remove: Option<CommandSpec>,
    #[serde(rename = "post-remove")]
    post_remove: Option<CommandSpec>,
    #[serde(rename = "pre-merge")]
    pre_merge: Option<CommandSpec>,
    #[serde(rename = "post-merge")]
    post_merge: Option<CommandSpec>,
    #[serde(rename = "pre-commit")]
    pre_commit: Option<CommandSpec>,
    #[serde(rename = "post-commit")]
    post_commit: Option<CommandSpec>,
    /// Personal aliases — trusted, no approval gate.
    pub aliases: Option<BTreeMap<String, CommandSpec>>,
    /// Sections tatami does not execute yet (list, forge, step, projects).
    /// shortcut: raw passthrough; each section gets a typed model in the
    /// milestone that first consumes it.
    #[serde(flatten)]
    unparsed: BTreeMap<String, toml::Value>,
}

impl UserConfig {
    /// The configured trash retention, if the user opted into purging.
    pub fn trash_retention(&self) -> Option<crate::state::Retention> {
        self.trash_retention
    }

    /// Workspace location template: `workspace-path`, else legacy
    /// `worktree-path`. Returned raw — variable expansion is a later
    /// milestone's job (M4), never the loader's.
    pub fn workspace_path(&self) -> Option<&str> {
        self.workspace_path
            .as_deref()
            .or(self.worktree_path.as_deref())
    }

    /// The hook configured for a lifecycle phase, if any.
    pub fn hook(&self, phase: crate::hook::HookPhase) -> Option<&CommandSpec> {
        match phase {
            crate::hook::HookPhase::PreSwitch => self.pre_switch.as_ref(),
            crate::hook::HookPhase::PostSwitch => self.post_switch.as_ref(),
            crate::hook::HookPhase::PreStart => self.pre_start.as_ref(),
            crate::hook::HookPhase::PostStart => self.post_start.as_ref(),
            crate::hook::HookPhase::PreRemove => self.pre_remove.as_ref(),
            crate::hook::HookPhase::PostRemove => self.post_remove.as_ref(),
            crate::hook::HookPhase::PreMerge => self.pre_merge.as_ref(),
            crate::hook::HookPhase::PostMerge => self.post_merge.as_ref(),
            crate::hook::HookPhase::PreCommit => self.pre_commit.as_ref(),
            crate::hook::HookPhase::PostCommit => self.post_commit.as_ref(),
        }
    }
}

#[cfg(test)]
mod workspace_path_should {
    use super::*;
    use pretty_assertions::assert_str_eq;

    fn parse(raw: &str) -> UserConfig {
        toml::from_str(raw).unwrap()
    }

    #[test]
    fn prefers_workspace_path_over_the_legacy_worktree_path() {
        let config = parse(
            "workspace-path = \".ws/{{ workspace }}\"\nworktree-path = \".wt/{{ branch }}\"\n",
        );
        assert_str_eq!(config.workspace_path().unwrap(), ".ws/{{ workspace }}");
    }

    #[test]
    fn uses_the_legacy_worktree_path_when_workspace_path_is_absent() {
        let config = parse("worktree-path = \".wt/{{ branch }}\"\n");
        assert_str_eq!(config.workspace_path().unwrap(), ".wt/{{ branch }}");
    }

    #[test]
    fn is_none_when_neither_key_is_set() {
        assert_eq!(parse("").workspace_path(), None);
    }

    #[test]
    fn ignores_unknown_keys_so_worktrunk_configs_keep_loading() {
        // A realistic worktrunk user config: top-level kebab-case hooks,
        // concurrent tables, pipelines, aliases, per-project overrides.
        let config = parse(
            r#"
            worktree-path = ".worktrees/{{ branch | sanitize }}"

            pre-start = "npm install"

            [post-start]
            server = "npm run dev"

            [[post-commit]]
            install = "npm ci"

            [[post-commit]]
            build = "npm run build"

            [aliases]
            greet = "echo Hello from {{ branch }}"

            [switch]
            cd = true

            [merge]
            squash = true

            [projects."github.com/owner/repo"]
            worktree-path = ".worktrees/{{ branch | sanitize }}"
            "#,
        );
        assert_str_eq!(
            config.workspace_path().unwrap(),
            ".worktrees/{{ branch | sanitize }}"
        );
    }

    #[test]
    fn parses_hook_shapes_for_the_phases_tatami_executes() {
        let config = parse(
            r#"
            pre-start = "npm install"

            [post-start]
            server = "npm run dev"

            [[pre-remove]]
            archive = "tar czf backup.tgz ."

            [[pre-remove]]
            report = "echo done"
            "#,
        );

        assert_eq!(
            config.hook(crate::hook::HookPhase::PreStart),
            Some(&CommandSpec::Single("npm install".to_string()))
        );
        assert_eq!(
            config.hook(crate::hook::HookPhase::PostStart),
            Some(&CommandSpec::Concurrent(BTreeMap::from([(
                "server".to_string(),
                "npm run dev".to_string()
            )])))
        );
        assert_eq!(
            config.hook(crate::hook::HookPhase::PreRemove),
            Some(&CommandSpec::Pipeline(vec![
                BTreeMap::from([("archive".to_string(), "tar czf backup.tgz .".to_string())]),
                BTreeMap::from([("report".to_string(), "echo done".to_string())]),
            ]))
        );
    }

    #[test]
    fn parses_the_full_hook_lifecycle_typed() {
        let config = parse("pre-commit = \"cargo fmt\"");

        assert_eq!(
            config.hook(crate::hook::HookPhase::PreCommit),
            Some(&CommandSpec::Single("cargo fmt".to_string()))
        );
        assert!(
            !config.unparsed.contains_key("pre-commit"),
            "pre-commit is now a typed hook: {:?}",
            config.unparsed.keys().collect::<Vec<_>>()
        );
    }
}

#[cfg(test)]
mod workspace_colocate_should {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn reads_the_user_key_as_a_boolean_choice() {
        for (raw, expected) in [("true", true), ("false", false)] {
            let config: UserConfig =
                toml::from_str(&format!("workspace-colocate = {raw}\n")).unwrap();

            assert_eq!(
                config.workspace_colocate,
                Some(expected),
                "workspace-colocate = {raw}"
            );
        }
    }

    #[test]
    fn reads_the_project_key_as_a_boolean_choice() {
        for (raw, expected) in [("true", true), ("false", false)] {
            let config: ProjectConfig =
                toml::from_str(&format!("workspace-colocate = {raw}\n")).unwrap();

            assert_eq!(
                config.workspace_colocate,
                Some(expected),
                "workspace-colocate = {raw}"
            );
        }
    }

    #[test]
    fn leaves_the_choice_unset_when_the_key_is_absent() {
        let user: UserConfig = toml::from_str("").unwrap();
        let project: ProjectConfig = toml::from_str("").unwrap();

        assert_eq!(user.workspace_colocate, None);
        assert_eq!(project.workspace_colocate, None);
    }
}

#[cfg(test)]
mod trash_retention_should {
    use super::*;

    #[test]
    fn reads_a_textual_duration_from_the_user_config() {
        let config: UserConfig = toml::from_str("trash-retention = \"7d\"\n").unwrap();

        assert_eq!(
            config.trash_retention(),
            Some("7d".parse().expect("7d is a retention"))
        );
    }

    #[test]
    fn keeps_trashed_directories_forever_when_the_key_is_absent() {
        let config: UserConfig = toml::from_str("workspace-colocate = true\n").unwrap();

        assert_eq!(
            config.trash_retention(),
            None,
            "purging is opt-in: nothing is ever deleted unasked"
        );
    }

    #[test]
    fn fails_the_config_load_rather_than_ignoring_an_invalid_retention() {
        let error = toml::from_str::<UserConfig>("trash-retention = \"7 days\"\n").unwrap_err();

        assert!(
            error
                .to_string()
                .contains("invalid trash retention `7 days`"),
            "the user must learn what is wrong, got: {error}"
        );
    }
}
