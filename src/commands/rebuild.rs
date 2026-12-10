use super::{apply::apply, stage};
use crate::config::Config;
use crate::error::Result;
use crate::hooks::{run_hooks, run_hooks_in};
use crate::mise::{mise_inherit, selected_environments, trust};
use crate::process::Runner;
use std::path::Path;

pub(crate) fn rebuild(repo: &Path, cfg: &Config, profile: &str, dry: bool) -> Result<u8> {
    let mut runner = Runner::new(dry);
    apply_environment(&mut runner, repo, cfg, profile)?;
    runner.print_dry_run();
    Ok(0)
}

pub(super) fn apply_environment(
    runner: &mut Runner,
    repo: &Path,
    cfg: &Config,
    profile: &str,
) -> Result<()> {
    let selected = &cfg.profiles[profile];
    let backend = repo.join(&cfg.repository.mise_dir);
    if let Some(commands) = &selected.rebuild {
        return stage("rebuild", || {
            run_hooks_in(runner, commands, repo, &backend, Some(repo))
        });
    }
    stage("after_sync hooks", || {
        run_hooks(runner, &selected.after_sync, repo, &backend)
    })?;
    stage("trust", || trust(runner, repo, cfg, profile))?;
    stage("apply", || apply(runner, repo, cfg, profile, &[]))?;
    stage("before_install hooks", || {
        run_hooks(runner, &selected.before_install, repo, &backend)
    })?;
    stage("install", || {
        for environment in selected_environments(cfg, profile)? {
            mise_inherit(runner, repo, cfg, environment, &["install"])?;
        }
        Ok(())
    })
}
