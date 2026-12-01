//! CLI definition (clap). Lives in the library so the shell-completion
//! generator and the binary share one source of truth.

use clap::{Parser, Subcommand, ValueEnum};
use std::ffi::OsString;

/// Output formats for commands that support `--format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ListFormat {
    Text,
    Json,
}

impl From<ListFormat> for crate::cmd::list::Format {
    fn from(value: ListFormat) -> Self {
        match value {
            ListFormat::Text => Self::Text,
            ListFormat::Json => Self::Json,
        }
    }
}

/// What the command line decided about colocation (issue #7). The parser
/// yields two flags that cancel each other out; the command layer wants one
/// choice — `None` meaning "nothing said, the config levels decide".
pub fn colocation(colocate: bool, no_colocate: bool) -> Option<bool> {
    if colocate {
        Some(true)
    } else if no_colocate {
        Some(false)
    } else {
        None
    }
}

impl Command {
    /// Whether running this command first sweeps expired trash entries
    /// (issue #6). Completion runs on every tab press and must never write
    /// a word; the shell integration prints a script to stdout and needs no
    /// repo — neither sweeps.
    pub fn sweeps_trash(&self) -> bool {
        !matches!(
            self,
            Command::Complete { .. }
                | Command::Config {
                    command: ConfigCommand::Shell { .. }
                }
        )
    }
}

#[derive(Parser, Debug)]
#[command(name = "tatami", version, about = "Tatami CLI")]
pub struct Cli {
    /// Skip approval prompts for project hooks (consent for this invocation)
    #[arg(long, short = 'y', global = true)]
    pub yes: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// List all workspaces with their working-copy status
    #[command(visible_alias = "ls")]
    List {
        /// Output format
        #[arg(long, value_enum, default_value = "text")]
        format: ListFormat,
    },
    /// Resolve the workspace to switch to (the shell wrapper performs the cd)
    #[command(visible_alias = "sw")]
    Switch {
        /// Workspace name, or `-` for the previous one; omitted for the picker
        name: Option<String>,
        /// Create the workspace (and its namesake bookmark) before switching
        #[arg(short = 'c', long)]
        create: bool,
        /// Create the new workspace with a Git worktree, so git-aware tools
        /// see its branches (requires --create; default: jj decides)
        #[arg(long, requires = "create", overrides_with = "no_colocate")]
        colocate: bool,
        /// Create the new workspace without a Git worktree (requires --create)
        #[arg(long = "no-colocate", requires = "create", overrides_with = "colocate")]
        no_colocate: bool,
    },
    /// Forget a workspace and move its directory to the tatami trash
    #[command(visible_alias = "rm")]
    Remove {
        /// Workspace to remove (cannot be the current one or the host of the
        /// shared repo storage)
        name: String,
        /// Keep the namesake bookmark (deleted by default)
        #[arg(long = "keep-bookmark")]
        keep_bookmark: bool,
    },
    /// Re-parent the current workspace's commits onto the target bookmark
    #[command(visible_alias = "rb")]
    Rebase {
        /// Target bookmark; defaults to main, then master, then trunk
        target: Option<String>,
    },
    /// (hidden) Print dynamic completion candidates for the completion scripts
    #[command(name = "__complete", hide = true)]
    Complete {
        /// Which command to complete: switch, remove, merge, rebase
        target: String,
    },
    /// Integrate the current workspace into the target bookmark (rebase if
    /// diverged, then fast-forward)
    #[command(visible_alias = "mg")]
    Merge {
        /// Target bookmark; defaults to main, then master, then trunk
        target: Option<String>,
        /// Also forget the merged workspace (the wrapper cds to the printed
        /// destination; without the wrapper, run from another workspace)
        #[arg(long)]
        remove: bool,
    },
    /// Building blocks, runnable one at a time
    Step {
        #[command(subcommand)]
        command: StepCommand,
    },
    /// Run a configured alias (`[aliases]` in the config) — everything else
    /// lands here as an external subcommand
    #[command(external_subcommand)]
    Unknown(Vec<OsString>),
    /// Inspect tatami configuration
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
}

#[derive(Subcommand, Debug)]
pub enum ConfigCommand {
    /// Print the resolved user config location, its source, and the effective
    /// workspace-path template
    Show,
    /// Manage the shell integration (wrapper `tt` + completions)
    Shell {
        #[command(subcommand)]
        command: ShellCommand,
    },
    /// Inspect or purge tatami's internal state (trash, logs)
    State {
        #[command(subcommand)]
        command: StateCommand,
    },
    /// Record a project-hook approval ahead of time (CI, unattended runs)
    Approvals {
        #[command(subcommand)]
        command: ApprovalsCommand,
    },
}

#[derive(Subcommand, Debug)]
pub enum StateCommand {
    /// Print the state directory and its trash contents
    Show,
    /// Empty the trash — destructive: trashed directories may hold ignored
    /// files that exist nowhere else
    Clear {
        /// Actually delete (without it, only lists what would go)
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum ApprovalsCommand {
    /// Approve a project hook command for the current project
    Add {
        /// Lifecycle phase (pre-switch, post-switch, pre-start, post-start,
        /// pre-remove, post-remove, pre-merge, post-merge, pre-commit,
        /// post-commit)
        phase: String,
        /// The hook command, exactly as written in the project config
        command: Vec<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum StepCommand {
    /// Describe the working copy and start a new empty one
    Commit {
        /// Commit description
        #[arg(short, long)]
        message: String,
    },
    /// Move the working-copy changes into the parent commit
    Squash,
    /// Re-parent the workspace commits onto a target (same as `tt rebase`)
    Rebase {
        /// Target bookmark; defaults to main, then master, then trunk
        target: Option<String>,
    },
    /// Push the workspace's namesake bookmark
    Push,
    /// Show the working-copy diff
    Diff,
    /// Run a command in every workspace
    ForEach {
        /// Command to run (executed via sh, cwd = each workspace)
        command: Vec<String>,
    },
    /// Remove workspaces whose commits are fully integrated
    Prune,
    /// Copy git-ignored files from one workspace to another
    CopyIgnored {
        /// Source workspace; defaults to the primary (host) workspace
        #[arg(long)]
        from: Option<String>,
        /// Destination workspace; defaults to the current one
        #[arg(long)]
        to: Option<String>,
        /// Overwrite destination files that already exist
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum ShellCommand {
    /// Print the shell integration block (wrapper `tt` + completions) to add
    /// to your rc file — tatami never writes rc files itself
    Init {
        /// Target shell (zsh, bash); defaults to $SHELL
        shell: Option<String>,
    },
    /// Print the completion script for the given shell
    Completion {
        /// Target shell (zsh, bash)
        shell: String,
    },
}

#[cfg(test)]
mod cli_should {
    use super::*;

    #[test]
    fn switch_accepts_c_as_the_short_form_of_create() {
        let cli = Cli::try_parse_from(["tatami", "switch", "-c", "toto"]).expect("parse -c");
        match cli.command {
            Command::Switch { name, create, .. } => {
                assert!(create, "-c must set create");
                assert_eq!(name.as_deref(), Some("toto"));
            }
            other => panic!("expected Switch, got: {other:?}"),
        }
    }

    #[test]
    fn colocate_flag_marks_the_created_workspace_as_colocated() {
        let cli = Cli::try_parse_from(["tatami", "switch", "-c", "toto", "--colocate"])
            .expect("parse --colocate");
        match cli.command {
            Command::Switch { colocate, .. } => {
                assert!(colocate, "--colocate must set colocate")
            }
            other => panic!("expected Switch, got: {other:?}"),
        }
    }

    #[test]
    fn no_colocate_flag_marks_the_created_workspace_as_not_colocated() {
        let cli = Cli::try_parse_from(["tatami", "switch", "-c", "toto", "--no-colocate"])
            .expect("parse --no-colocate");
        match cli.command {
            Command::Switch { no_colocate, .. } => {
                assert!(no_colocate, "--no-colocate must set no_colocate")
            }
            other => panic!("expected Switch, got: {other:?}"),
        }
    }

    #[test]
    fn refuses_a_colocation_flag_without_create() {
        for flag in ["--colocate", "--no-colocate"] {
            let error = Cli::try_parse_from(["tatami", "switch", "toto", flag])
                .expect_err("a colocation flag applies to a workspace being created");
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::MissingRequiredArgument,
                "`{flag}` alone must be refused for lacking --create"
            );
        }
    }

    #[test]
    fn lets_the_last_colocation_flag_win() {
        fn parses(argv: &[&str]) -> (bool, bool) {
            match Cli::try_parse_from(std::iter::once("tatami").chain(argv.iter().copied()))
                .unwrap_or_else(|error| panic!("`tt {}` must parse: {error}", argv.join(" ")))
                .command
            {
                Command::Switch {
                    colocate,
                    no_colocate,
                    ..
                } => (colocate, no_colocate),
                other => panic!("expected Switch, got: {other:?}"),
            }
        }

        assert_eq!(
            parses(&["switch", "-c", "toto", "--colocate", "--no-colocate"]),
            (false, true)
        );
        assert_eq!(
            parses(&["switch", "-c", "toto", "--no-colocate", "--colocate"]),
            (true, false)
        );
    }

    #[test]
    fn combines_the_colocation_flags_into_one_choice() {
        assert_eq!(colocation(false, false), None);
        assert_eq!(colocation(true, false), Some(true));
        assert_eq!(colocation(false, true), Some(false));
    }

    #[test]
    fn remove_deletes_the_bookmark_by_default_and_keep_bookmark_opts_out() {
        let cli = Cli::try_parse_from(["tatami", "remove", "ws2"]).expect("parse remove");
        match cli.command {
            Command::Remove { keep_bookmark, .. } => {
                assert!(!keep_bookmark, "the bookmark is deleted by default");
            }
            other => panic!("expected Remove, got: {other:?}"),
        }

        let cli = Cli::try_parse_from(["tatami", "remove", "ws2", "--keep-bookmark"])
            .expect("parse --keep-bookmark");
        match cli.command {
            Command::Remove { keep_bookmark, .. } => {
                assert!(keep_bookmark, "--keep-bookmark must keep it");
            }
            other => panic!("expected Remove, got: {other:?}"),
        }
    }

    #[test]
    fn sweeps_the_trash_before_every_other_command() {
        let commands: &[&[&str]] = &[
            &["ls"],
            &["sw", "ws2"],
            &["rm", "ws2"],
            &["rb"],
            &["mg", "main"],
            &["step", "squash"],
            &["config", "show"],
            &["config", "state", "show"],
            &["config", "approvals", "add", "pre-start", "make"],
            &["my-alias"],
        ];
        for argv in commands {
            let cli = Cli::try_parse_from(std::iter::once("tatami").chain(argv.iter().copied()))
                .unwrap_or_else(|error| panic!("`tt {}` must parse: {error}", argv.join(" ")));
            assert!(
                cli.command.sweeps_trash(),
                "`tt {}` must sweep the trash first",
                argv.join(" ")
            );
        }
    }

    #[test]
    fn never_sweeps_the_trash_for_completion_or_shell_integration() {
        // Completion runs on every tab press and must never write a word;
        // the shell integration prints a script to stdout and needs no repo.
        let commands: &[&[&str]] = &[
            &["__complete", "switch"],
            &["config", "shell", "init"],
            &["config", "shell", "completion", "zsh"],
        ];
        for argv in commands {
            let cli = Cli::try_parse_from(std::iter::once("tatami").chain(argv.iter().copied()))
                .unwrap_or_else(|error| panic!("`tt {}` must parse: {error}", argv.join(" ")));
            assert!(
                !cli.command.sweeps_trash(),
                "`tt {}` must stay silent and sweep nothing",
                argv.join(" ")
            );
        }
    }

    #[test]
    fn shortcuts_resolve_to_their_canonical_subcommand() {
        fn parses(argv: &[&str]) -> Command {
            Cli::try_parse_from(std::iter::once("tatami").chain(argv.iter().copied()))
                .unwrap_or_else(|error| panic!("`tt {}` must parse: {error}", argv.join(" ")))
                .command
        }
        assert!(matches!(parses(&["ls"]), Command::List { .. }));
        assert!(matches!(
            parses(&["sw", "ws2"]),
            Command::Switch { ref name, .. } if name.as_deref() == Some("ws2")
        ));
        assert!(matches!(
            parses(&["rm", "ws2"]),
            Command::Remove { ref name, .. } if name == "ws2"
        ));
        assert!(matches!(parses(&["mg", "main"]), Command::Merge { .. }));
        assert!(matches!(parses(&["rb", "main"]), Command::Rebase { .. }));
    }

    #[test]
    fn shortcuts_are_listed_in_the_help() {
        use clap::CommandFactory as _;
        let command = Cli::command();
        for (subcommand, alias) in [
            ("list", "ls"),
            ("switch", "sw"),
            ("remove", "rm"),
            ("merge", "mg"),
            ("rebase", "rb"),
        ] {
            let aliases = command
                .find_subcommand(subcommand)
                .unwrap_or_else(|| panic!("{subcommand} must exist"))
                .get_visible_aliases()
                .collect::<Vec<_>>();
            assert!(
                aliases.contains(&alias),
                "`{alias}` must be a visible alias of `{subcommand}`, got: {aliases:?}"
            );
        }
    }
}
