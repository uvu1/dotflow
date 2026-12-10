use crate::config::Config;
use crate::error::{Error, Result};
use crate::process::Runner;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

pub fn normalize_remote(value: &str) -> Option<String> {
    let mut s = value.trim().trim_end_matches('/');
    if let Some(v) = s.strip_suffix(".git") {
        s = v;
    }
    let rest = s
        .strip_prefix("git@github.com:")
        .or_else(|| s.strip_prefix("ssh://git@github.com/"))
        .or_else(|| s.strip_prefix("https://github.com/"))?;
    let parts: Vec<_> = rest.split('/').collect();
    (parts.len() == 2 && parts.iter().all(|x| !x.is_empty()))
        .then(|| format!("github.com/{}/{}", parts[0], parts[1]))
}
pub fn remotes_equal(actual: &str, expected: &str) -> bool {
    match (normalize_remote(actual), normalize_remote(expected)) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(&b),
        (None, None) => canonical_remote(actual) == canonical_remote(expected),
        _ => false,
    }
}
fn canonical_remote(value: &str) -> String {
    value.trim().trim_end_matches('/').to_owned()
}

fn git_args<'a>(repo: &'a Path, args: &'a [&'a str]) -> Vec<&'a OsStr> {
    let mut a = vec![OsStr::new("-C"), repo.as_os_str()];
    a.extend(args.iter().map(OsStr::new));
    a
}
pub fn git(r: &mut Runner, repo: &Path, args: &[&str]) -> Result<Output> {
    r.capture("git", git_args(repo, args), None, &BTreeMap::new())
}
/// Starts git in the background with null stdio and never waits for it.
pub fn git_spawn_detached(repo: &Path, args: &[&str], vars: &[(&str, &str)]) -> Result<()> {
    let mut cmd = Command::new("git");
    cmd.args(git_args(repo, args))
        .envs(vars.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Keep terminal signals such as Ctrl+C away from the background job.
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW keeps a hidden console that git's own children inherit;
        // DETACHED_PROCESS would cancel it and let them open visible consoles.
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    cmd.spawn()
        .map(drop)
        .map_err(|e| Error(format!("cannot run git: {e}")))
}
pub fn validate_repo(r: &mut Runner, repo: &Path, cfg: &Config, require_clean: bool) -> Result<()> {
    let top = git(r, repo, &["rev-parse", "--show-toplevel"])?;
    if fs::canonicalize(String::from_utf8_lossy(&top.stdout).trim()).ok()
        != fs::canonicalize(repo).ok()
    {
        return Err(Error("repository path is not the Git worktree root".into()));
    }
    let branch = git(r, repo, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .map_err(|e| Error(format!("expected an attached branch: {e}")))?;
    let actual_branch = String::from_utf8_lossy(&branch.stdout);
    let actual_branch = actual_branch.trim();
    if actual_branch != cfg.repository.branch {
        return Err(Error(format!(
            "expected branch {}, found {actual_branch}",
            cfg.repository.branch
        )));
    }
    let origin = git(r, repo, &["remote", "get-url", "origin"])?;
    let actual_origin = String::from_utf8_lossy(&origin.stdout);
    if !remotes_equal(actual_origin.trim(), &cfg.repository.origin) {
        return Err(Error(format!(
            "origin does not match configured repository: expected {:?}, found {:?}",
            cfg.repository.origin,
            actual_origin.trim()
        )));
    }
    let status = git(
        r,
        repo,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "--untracked-files=all",
        ],
    )?;
    if require_clean && !status.stdout.is_empty() {
        return Err(Error(format!(
            "worktree is not clean:\n{}",
            String::from_utf8_lossy(&status.stdout)
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{cloned_remote, commit_file, git_cmd, repository};

    #[test]
    fn remote_comparison_is_safe() {
        assert!(remotes_equal(
            "git@github.com:A/B.git",
            "https://github.com/a/b"
        ));
        assert!(remotes_equal("file:///one", "file:///one"));
        assert!(!remotes_equal(
            "https://one.invalid/a",
            "https://two.invalid/b"
        ));
        assert!(!remotes_equal(
            "https://github.com/a/b",
            "https://example.com/a/b"
        ));
    }
    #[test]
    fn validation_clean_dirty_untracked_branch_detached_origin() {
        let (t, c) = repository();
        validate_repo(&mut Runner::new(false), t.path(), &c, true).unwrap();
        fs::write(t.path().join("tracked"), "two").unwrap();
        assert!(validate_repo(&mut Runner::new(false), t.path(), &c, true).is_err());
        git_cmd(t.path(), &["restore", "tracked"]);
        fs::write(t.path().join("new"), "x").unwrap();
        assert!(validate_repo(&mut Runner::new(false), t.path(), &c, true).is_err());
        fs::remove_file(t.path().join("new")).unwrap();
        git_cmd(t.path(), &["switch", "-c", "other"]);
        assert!(validate_repo(&mut Runner::new(false), t.path(), &c, false).is_err());
        git_cmd(t.path(), &["switch", "master"]);
        git_cmd(t.path(), &["checkout", "--detach"]);
        assert!(validate_repo(&mut Runner::new(false), t.path(), &c, false).is_err());
    }
    #[test]
    fn real_git_ff_only_accepts_fast_forward_and_rejects_divergence() {
        let rem = cloned_remote();
        let (seed, local) = (&rem.seed, &rem.local);
        commit_file(seed, "file", "two");
        git_cmd(seed, &["push"]);
        git_cmd(local, &["pull", "--ff-only", "origin", "master"]);
        commit_file(local, "local", "local");
        commit_file(seed, "remote", "remote");
        git_cmd(seed, &["push"]);
        let diverged = Command::new("git")
            .arg("-C")
            .arg(local)
            .args(["pull", "--ff-only", "origin", "master"])
            .output()
            .unwrap();
        assert!(!diverged.status.success());
    }
}
