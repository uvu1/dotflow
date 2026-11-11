use crate::config::Config;
use crate::error::{Error, Result};
use crate::git::{git, git_spawn_detached, normalize_remote};
use crate::process::Runner;
use std::fs;
use std::path::Path;
use std::process::Output;
use std::time::{Duration, SystemTime};

const FETCH_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

fn fetch_due(last_fetch: Option<SystemTime>, now: SystemTime) -> bool {
    last_fetch.is_none_or(|t| now.duration_since(t).is_ok_and(|d| d >= FETCH_INTERVAL))
}
/// Anonymous HTTPS for GitHub avoids SSH keys, agents, and hardware tokens.
fn fetch_source(origin: &str) -> String {
    normalize_remote(origin).map_or_else(|| "origin".into(), |r| format!("https://{r}.git"))
}
fn notice(branch: &str, behind: u64) -> Option<String> {
    (behind > 0).then(|| {
        format!("dotfiles: origin/{branch} is {behind} commit(s) ahead — run \"dotflow update\"")
    })
}
fn text(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}
fn start_fetch_if_due(r: &mut Runner, repo: &Path, branch: &str) -> Result<()> {
    let fetch_head = repo.join(text(&git(
        r,
        repo,
        &["rev-parse", "--git-path", "FETCH_HEAD"],
    )?));
    let last_fetch = fs::metadata(fetch_head).and_then(|m| m.modified()).ok();
    if !fetch_due(last_fetch, SystemTime::now()) {
        return Ok(());
    }
    let origin = text(&git(r, repo, &["remote", "get-url", "origin"])?);
    let refspec = format!("+refs/heads/{branch}:refs/remotes/origin/{branch}");
    git_spawn_detached(
        repo,
        &[
            "fetch",
            "--quiet",
            "--no-tags",
            &fetch_source(&origin),
            &refspec,
        ],
        &[("GIT_TERMINAL_PROMPT", "0")],
    )
}
fn behind(r: &mut Runner, repo: &Path, branch: &str) -> Result<u64> {
    let range = format!("HEAD..refs/remotes/origin/{branch}");
    text(&git(r, repo, &["rev-list", "--count", &range])?)
        .parse()
        .map_err(|e| Error(format!("unexpected rev-list output: {e}")))
}
/// Reports locally known upstream commits without touching the network, then
/// refreshes the remote-tracking ref in the background for the next shell.
pub(crate) fn check(repo: &Path, cfg: &Config) -> Result<()> {
    let mut r = Runner::new(false);
    let branch = &cfg.repository.branch;
    let fetched = start_fetch_if_due(&mut r, repo, branch);
    if let Some(msg) = notice(branch, behind(&mut r, repo, branch)?) {
        eprintln!("{msg}");
    }
    fetched
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{cloned_remote, commit_file, git_cmd};
    use std::thread::sleep;
    use std::time::Instant;

    #[test]
    fn fetch_is_due_when_missing_or_stale_only() {
        let now = SystemTime::now();
        assert!(fetch_due(None, now));
        assert!(fetch_due(Some(now - FETCH_INTERVAL), now));
        assert!(!fetch_due(Some(now - FETCH_INTERVAL / 2), now));
        assert!(!fetch_due(Some(now + FETCH_INTERVAL), now));
    }
    #[test]
    fn github_origins_fetch_over_anonymous_https() {
        for origin in ["git@github.com:a/b.git", "https://github.com/a/b"] {
            assert_eq!(fetch_source(origin), "https://github.com/a/b.git");
        }
        assert_eq!(fetch_source("/srv/dotfiles.git"), "origin");
    }
    #[test]
    fn notice_only_when_behind() {
        assert_eq!(notice("master", 0), None);
        assert_eq!(
            notice("master", 2).unwrap(),
            "dotfiles: origin/master is 2 commit(s) ahead — run \"dotflow update\""
        );
    }
    #[test]
    fn behind_reflects_only_fetched_remote_commits() {
        let rem = cloned_remote();
        let mut r = Runner::new(false);
        assert_eq!(behind(&mut r, &rem.local, "master").unwrap(), 0);
        commit_file(&rem.seed, "two", "two");
        git_cmd(&rem.seed, &["push"]);
        assert_eq!(behind(&mut r, &rem.local, "master").unwrap(), 0);
        git_cmd(&rem.local, &["fetch"]);
        assert_eq!(behind(&mut r, &rem.local, "master").unwrap(), 1);
        git_cmd(&rem.local, &["merge", "--ff-only"]);
        assert_eq!(behind(&mut r, &rem.local, "master").unwrap(), 0);
    }
    #[test]
    fn stale_fetch_head_starts_background_fetch() {
        let rem = cloned_remote();
        let mut r = Runner::new(false);
        commit_file(&rem.seed, "two", "two");
        git_cmd(&rem.seed, &["push"]);
        start_fetch_if_due(&mut r, &rem.local, "master").unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while behind(&mut r, &rem.local, "master").unwrap() == 0 {
            assert!(Instant::now() < deadline, "background fetch did not finish");
            sleep(Duration::from_millis(50));
        }
    }
}
