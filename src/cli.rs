use crate::commands::{apply, check, doctor, dotfiles, init, rebuild, status, update};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::locator::{registered_environment, resolve_repo};
use crate::mise::trust;
use crate::platform::select_profile;
use crate::process::Runner;
use crate::shell::shell_init;
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use clap_complete::{Shell, generate};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(version, about)]
pub(crate) struct Cli {
    #[arg(long, global = true)]
    repo: Option<PathBuf>,
    #[arg(long, global = true)]
    profile: Option<String>,
    #[command(subcommand)]
    command: Cmd,
}
#[derive(Subcommand)]
pub(crate) enum Cmd {
    Init {
        path: Option<PathBuf>,
        /// Save this configured profile as the environment for this machine.
        #[arg(long)]
        env: Option<String>,
    },
    Root,
    Cd,
    Add {
        #[arg(required = true)]
        target: Vec<String>,
    },
    Edit {
        target: String,
    },
    Status {
        #[arg(long)]
        check: bool,
    },
    Apply {
        target: Vec<String>,
    },
    /// Apply the selected environment from the local worktree.
    Rebuild {
        #[arg(long)]
        dry_run: bool,
    },
    Update {
        #[arg(long)]
        dry_run: bool,
    },
    Doctor,
    /// Report upstream commits already fetched; refresh in the background. Always exits 0.
    Check,
    Completion {
        shell: CompletionShell,
    },
    ShellInit {
        shell: String,
        /// Omit the startup `dotflow check`.
        #[arg(long)]
        no_check: bool,
    },
}
#[derive(Clone, ValueEnum)]
pub(crate) enum CompletionShell {
    Bash,
    Zsh,
    Fish,
    Powershell,
}

pub fn run() -> Result<u8> {
    let matches = Cli::command().get_matches();
    let cli = Cli::from_arg_matches(&matches).map_err(|e| Error(e.to_string()))?;
    match &cli.command {
        Cmd::Init { path, env } => init::init(path.clone().or(cli.repo.clone()), env.as_deref()),
        Cmd::Completion { shell } => {
            let mut c = Cli::command();
            generate(
                match shell {
                    CompletionShell::Bash => Shell::Bash,
                    CompletionShell::Zsh => Shell::Zsh,
                    CompletionShell::Fish => Shell::Fish,
                    CompletionShell::Powershell => Shell::PowerShell,
                },
                &mut c,
                "dotflow",
                &mut io::stdout(),
            );
            Ok(0)
        }
        Cmd::ShellInit { shell, no_check } => {
            print!("{}", shell_init(shell, !no_check)?);
            Ok(0)
        }
        Cmd::Check => {
            // Runs on every shell start: never fail it and never print errors.
            let _ = resolve_repo(cli.repo.clone())
                .and_then(|repo| check::check(&repo, &Config::load(&repo)?));
            Ok(0)
        }
        _ => {
            let repo = resolve_repo(cli.repo.clone())?;
            let cfg = Config::load(&repo)?;
            let requested = match &cli.profile {
                Some(profile) => Some(profile.clone()),
                None => registered_environment(&repo),
            };
            let profile = select_profile(&cfg, requested.as_deref())?;
            dispatch(&cli, &repo, &cfg, &profile)
        }
    }
}
fn dispatch(cli: &Cli, repo: &Path, cfg: &Config, profile: &str) -> Result<u8> {
    match &cli.command {
        Cmd::Root | Cmd::Cd => {
            println!("{}", repo.display());
            Ok(0)
        }
        Cmd::Add { target } => dotfiles::add(repo, cfg, profile, cli.profile.is_some(), target),
        Cmd::Edit { target } => dotfiles::edit(repo, cfg, profile, target),
        Cmd::Apply { target } => {
            let mut r = Runner::new(false);
            trust(&mut r, repo, cfg, profile)?;
            apply::apply(&mut r, repo, cfg, profile, target)?;
            Ok(0)
        }
        Cmd::Status { check } => status::status(repo, cfg, profile, *check),
        Cmd::Doctor => doctor::doctor(repo, cfg, profile),
        Cmd::Rebuild { dry_run } => rebuild::rebuild(repo, cfg, profile, *dry_run),
        Cmd::Update { dry_run } => update::update(repo, cfg, profile, *dry_run),
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clap_accepts_global_profile_on_both_sides_and_only_once() {
        for args in [
            ["dotflow", "--profile", "x", "add", "a"],
            ["dotflow", "add", "--profile", "x", "a"],
        ] {
            let m = Cli::command().try_get_matches_from(args).unwrap();
            assert!(m.value_source("profile").is_some());
        }
        let help = Cli::command().render_long_help().to_string();
        assert_eq!(help.matches("--profile").count(), 1);
    }
    #[test]
    fn completions_generate() {
        for shell in [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::PowerShell] {
            let mut out = vec![];
            generate(shell, &mut Cli::command(), "dotflow", &mut out);
            assert!(!out.is_empty());
        }
    }
}
