use crate::config::Config;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

pub(crate) fn config(profiles: &str) -> Config {
    toml::from_str(&format!("schema_version=1\n[repository]\nbranch='master'\norigin='git@github.com:a/b.git'\n{profiles}")).unwrap()
}
pub(crate) fn git_cmd(dir: &Path, args: &[&str]) {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}
fn configure_identity(dir: &Path) {
    git_cmd(dir, &["config", "user.name", "Test"]);
    git_cmd(dir, &["config", "user.email", "test@example.invalid"]);
    git_cmd(dir, &["config", "commit.gpgsign", "false"]);
}
pub(crate) fn commit_file(dir: &Path, name: &str, content: &str) {
    fs::write(dir.join(name), content).unwrap();
    git_cmd(dir, &["add", name]);
    git_cmd(dir, &["commit", "-m", name]);
}
pub(crate) fn repository() -> (TempDir, Config) {
    let t = TempDir::new().unwrap();
    git_cmd(t.path(), &["init", "-b", "master"]);
    configure_identity(t.path());
    commit_file(t.path(), "tracked", "one");
    git_cmd(
        t.path(),
        &["remote", "add", "origin", "https://github.com/a/b"],
    );
    (t, config("[profiles.host]\nplatform='linux'"))
}
/// A bare remote, a `seed` clone that pushes to it, and a `local` clone of it.
pub(crate) struct ClonedRemote {
    _temp: TempDir,
    pub(crate) seed: PathBuf,
    pub(crate) local: PathBuf,
}
pub(crate) fn cloned_remote() -> ClonedRemote {
    let temp = TempDir::new().unwrap();
    let remote = temp.path().join("remote.git");
    let seed = temp.path().join("seed");
    let local = temp.path().join("local");
    fs::create_dir(&remote).unwrap();
    fs::create_dir(&seed).unwrap();
    git_cmd(&remote, &["init", "--bare", "-b", "master"]);
    git_cmd(&seed, &["init", "-b", "master"]);
    configure_identity(&seed);
    commit_file(&seed, "file", "one");
    git_cmd(
        &seed,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git_cmd(&seed, &["push", "-u", "origin", "master"]);
    git_cmd(
        temp.path(),
        &["clone", remote.to_str().unwrap(), local.to_str().unwrap()],
    );
    configure_identity(&local);
    ClonedRemote {
        _temp: temp,
        seed,
        local,
    }
}
