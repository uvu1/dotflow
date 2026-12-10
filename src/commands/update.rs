use super::{rebuild::apply_environment, stage};
use crate::config::Config;
use crate::error::Result;
use crate::git::validate_repo;
use crate::platform::select_profile;
use crate::process::Runner;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;

pub(crate) fn update(repo: &Path, cfg: &Config, profile: &str, dry: bool) -> Result<u8> {
    let mut preflight = Runner::new(false);
    stage("preflight", || {
        validate_repo(&mut preflight, repo, cfg, true)?;
        preflight.capture("git", [OsStr::new("--version")], None, &BTreeMap::new())?;
        if cfg.profiles[profile].rebuild.is_none() {
            preflight.capture("mise", [OsStr::new("--version")], None, &BTreeMap::new())?;
        }
        Ok(())
    })?;
    let mut r = Runner::new(dry);
    let branch = &cfg.repository.branch;
    stage("pull", || {
        let mut a = vec![OsString::from("-C"), repo.as_os_str().to_os_string()];
        a.extend(
            ["pull", "--ff-only", "origin", branch]
                .into_iter()
                .map(OsString::from),
        );
        r.inherit("git", a, None, &BTreeMap::new())
    })?;
    let refreshed = (!dry)
        .then(|| stage("reload config", || Config::load(repo)))
        .transpose()?;
    let refreshed = refreshed.as_ref().unwrap_or(cfg);
    stage("select refreshed profile", || {
        select_profile(refreshed, Some(profile))
    })?;
    apply_environment(&mut r, repo, refreshed, profile)?;
    r.print_dry_run();
    Ok(0)
}
