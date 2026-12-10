#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn failure(out: Output, message: &str) {
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains(message), "missing {message:?}: {stderr}");
}

struct Fixture {
    temp: TempDir,
    repo: PathBuf,
    bin: PathBuf,
    log: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = TempDir::new().unwrap();
        let repo = temp.path().join("repo");
        let bin = temp.path().join("bin");
        let log = temp.path().join("log");
        let remote = temp.path().join("remote.git");
        fs::create_dir_all(repo.join("backend")).unwrap();
        fs::create_dir(&bin).unwrap();
        git(&repo, &["init", "-b", "master"]);
        git(
            &repo,
            &["init", "--bare", "-b", "master", remote.to_str().unwrap()],
        );
        git(&repo, &["config", "user.name", "Test"]);
        git(&repo, &["config", "user.email", "test@example.invalid"]);
        git(&repo, &["config", "commit.gpgsign", "false"]);
        let config = format!(
            "schema_version=1\n[repository]\nbranch='master'\norigin={:?}\nmise_dir='backend'\n[common]\ntargets=['base']\n[profiles.host]\nplatform={:?}\nadd_environment='editing'\n[[profiles.host.environments]]\nmise_environment='one'\ntargets=['first']\n[[profiles.host.environments]]\nmise_environment='two'\ntargets=['second']\n[[profiles.host.after_sync]]\nprogram='hook'\nargs=['after','{{backend}}']\n[[profiles.host.before_install]]\nprogram='hook'\nargs=['before']\n",
            remote.to_string_lossy(),
            dotflow::detected_platform().to_string()
        );
        fs::write(repo.join(".dotflow.toml"), config).unwrap();
        fs::write(repo.join("backend/mise.toml"), "").unwrap();
        fs::write(repo.join("backend/mise.one.toml"), "").unwrap();
        fs::write(repo.join("backend/mise.two.toml"), "").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "initial"]);
        git(
            &repo,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        git(&repo, &["push", "-u", "origin", "master"]);
        let script = "#!/bin/sh\nprintf '%s|%s|%s\\n' \"$(basename \"$0\")\" \"$PWD\" \"$*\" >>\"$DOTFLOW_LOG\"\nif [ \"${DOTFLOW_FAIL_MATCH-}\" != '' ] && printf '%s' \"$*\" | grep -F -- \"$DOTFLOW_FAIL_MATCH\" >/dev/null; then printf 'drift output\\n'; printf 'drift error\\n' >&2; exit 1; fi\n";
        for name in ["mise", "hook"] {
            let path = bin.join(name);
            fs::write(&path, script).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        Self {
            temp,
            repo,
            bin,
            log,
        }
    }

    fn run(&self, args: &[&str], fail: Option<&str>) -> Output {
        self.command()
            .arg("--repo")
            .arg(&self.repo)
            .args(args)
            .envs(fail.map(|pattern| ("DOTFLOW_FAIL_MATCH", pattern)))
            .output()
            .unwrap()
    }

    fn command(&self) -> Command {
        let path = format!("{}:{}", self.bin.display(), std::env::var("PATH").unwrap());
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_dotflow"));
        cmd.current_dir(self.temp.path())
            .env("PATH", path)
            .env("DOTFLOW_LOG", &self.log)
            .env("XDG_CONFIG_HOME", self.temp.path().join("config"))
            .env_remove("DOTFLOW_FAIL_MATCH")
            .env_remove("DOTFLOW_REPO");
        cmd
    }

    fn run_registered(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }

    fn set_rebuild_profiles(&self) {
        let path = self.repo.join(".dotflow.toml");
        let mut config = fs::read_to_string(&path).unwrap();
        for name in ["darwin-personal", "darwin-work", "wsl", "vm"] {
            config.push_str(&format!(
                "\n[profiles.{name}]\nplatform={:?}\n[[profiles.{name}.rebuild]]\nprogram='hook'\nargs=['{name}', '{{repo}}/backend/mise.toml']\n",
                dotflow::detected_platform().to_string(),
            ));
        }
        fs::write(&path, config).unwrap();
        git(&self.repo, &["commit", "-am", "configure rebuild profiles"]);
        git(&self.repo, &["push"]);
    }

    fn init_env(&self, name: &str) -> Output {
        self.command()
            .current_dir(&self.repo)
            .args(["init", "--env", name])
            .output()
            .unwrap()
    }

    fn locator(&self) -> PathBuf {
        self.temp.path().join("config/dotflow/config.toml")
    }

    fn upstream_clone(&self) -> PathBuf {
        let clone = self.temp.path().join("upstream");
        git(self.temp.path(), &["clone", "remote.git", "upstream"]);
        git(&clone, &["config", "user.name", "Test"]);
        git(&clone, &["config", "user.email", "test@example.invalid"]);
        git(&clone, &["config", "commit.gpgsign", "false"]);
        clone
    }

    fn lines(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn add_edit_apply_and_status_route_exact_environments() {
    let f = Fixture::new();
    assert!(f.run(&["add", "base-target"], None).status.success());
    assert!(
        f.run(&["add", "--profile", "host", "profile-target"], None)
            .status
            .success()
    );
    assert!(f.run(&["edit", "editable"], None).status.success());
    assert!(f.run(&["apply"], None).status.success());
    let lines = f.lines();
    assert!(lines[0].ends_with("backend dotfiles add base-target"));
    assert!(lines[1].ends_with("backend -E editing dotfiles add profile-target"));
    assert!(lines[2].ends_with("backend -E editing dotfiles edit editable"));
    assert!(
        lines
            .iter()
            .any(|x| x.ends_with("backend -E one dotfiles apply --yes first"))
    );
    assert!(
        lines
            .iter()
            .any(|x| x.ends_with("backend -E two dotfiles apply --yes second"))
    );
    assert!(
        lines
            .iter()
            .any(|x| x.ends_with("backend -E one dotfiles status --missing first"))
    );
    assert!(
        lines
            .iter()
            .any(|x| x.ends_with("backend -E two dotfiles status second"))
    );
    let normal = f.run(&["status"], Some("--missing"));
    assert!(normal.status.success());
    assert!(String::from_utf8_lossy(&normal.stdout).contains("drift output"));
    let check = f.run(&["status", "--check"], Some("--missing"));
    assert_eq!(check.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&check.stderr).contains("drift error"));
    assert!(
        !f.lines()
            .iter()
            .any(|x| x.ends_with("dotfiles status --missing") || x.ends_with("dotfiles status"))
    );
}

#[test]
fn update_dry_run_executes_only_read_only_preflight_and_applies_before_install() {
    let f = Fixture::new();
    let out = f.run(&["update", "--dry-run"], None);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = f.lines();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].ends_with("|--version"));
    let stdout = String::from_utf8_lossy(&out.stdout);
    for needle in [
        "\"git\" \"-C\"",
        "\"hook\" \"after\"",
        "\"mise\" \"trust\"",
        "\"hook\" \"before\"",
        "\"mise\" \"-C\"",
        "\"dotfiles\" \"status\" \"--missing\" \"first\"",
        "\"dotfiles\" \"status\" \"second\"",
    ] {
        assert!(stdout.contains(needle), "missing {needle}: {stdout}");
    }
    let at = |needle: &str| stdout.find(needle).unwrap();
    assert!(at("\"pull\"") < at("\"after\""));
    assert!(at("\"after\"") < at("\"trust\""));
    assert!(at("\"trust\"") < at("\"apply\""));
    assert!(at("\"apply\"") < at("\"before\""));
    assert!(at("\"before\"") < at("\"install\""));
}

#[test]
fn update_is_fail_fast_and_names_the_stage() {
    let f = Fixture::new();
    let out = f.run(&["update"], Some("after"));
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("stage after_sync hooks failed"));
    let lines = f.lines();
    assert!(lines.iter().any(|x| x.contains("|after ")));
    assert!(
        !lines
            .iter()
            .any(|x| x.contains("|before") || x.contains(" install") || x.contains(" dotfiles "))
    );
}

#[test]
fn init_registers_and_validates_the_environment_without_applying() {
    let f = Fixture::new();
    f.set_rebuild_profiles();
    let before = git(&f.repo, &["status", "--porcelain"]);
    failure(f.init_env("unknown"), "unknown profile: unknown");
    assert!(!f.locator().exists());
    success(f.run(&["init"], None));
    assert!(
        !fs::read_to_string(f.locator())
            .unwrap()
            .contains("environment")
    );
    success(f.init_env("darwin-work"));
    let registered = fs::read_to_string(f.locator()).unwrap();
    assert!(registered.contains("environment = \"darwin-work\""));
    failure(f.init_env("unknown"), "unknown profile: unknown");
    success(f.run(&["init"], None));
    assert_eq!(fs::read_to_string(f.locator()).unwrap(), registered);
    success(f.init_env("vm"));
    assert!(
        fs::read_to_string(f.locator())
            .unwrap()
            .contains("environment = \"vm\"")
    );
    assert!(f.lines().is_empty());
    assert_eq!(git(&f.repo, &["status", "--porcelain"]), before);
}

#[test]
fn legacy_init_still_generates_config_for_a_mise_repository() {
    let f = Fixture::new();
    let config = f.repo.join(".dotflow.toml");
    fs::rename(&config, f.temp.path().join("old-config.toml")).unwrap();
    fs::write(f.repo.join("mise.toml"), "").unwrap();
    failure(f.init_env("vm"), "init --env requires");
    assert!(!config.exists());
    assert!(!f.locator().exists());

    success(f.run(&["init"], None));
    let generated = dotflow::Config::load(&f.repo).unwrap();
    assert_eq!(generated.repository.mise_dir, Path::new("."));
    assert!(
        generated
            .profiles
            .contains_key(&dotflow::detected_platform().to_string())
    );
    assert!(f.locator().exists());
    assert!(f.lines().is_empty());
}

#[test]
fn rebuild_applies_dirty_worktree_without_running_git_or_changing_selection() {
    let f = Fixture::new();
    f.set_rebuild_profiles();
    success(f.init_env("darwin-work"));
    let path = f.repo.join(".dotflow.toml");
    let config = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        config.replace("'darwin-work',", "'worktree change',"),
    )
    .unwrap();
    fs::write(f.repo.join("untracked.nix"), "local").unwrap();
    let before = git(&f.repo, &["status", "--porcelain"]);
    let head = git(&f.repo, &["rev-parse", "HEAD"]);
    let blocked_git = f.bin.join("git");
    fs::write(
        &blocked_git,
        "#!/bin/sh\nprintf 'unexpected git\\n' >>\"$DOTFLOW_LOG\"\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(blocked_git, fs::Permissions::from_mode(0o755)).unwrap();
    let preview = success(f.run_registered(&["rebuild", "--dry-run"]));
    assert!(preview.contains("\"hook\" \"worktree change\""));
    assert!(f.lines().is_empty());
    success(f.run_registered(&["rebuild"]));
    success(f.run_registered(&["--profile", "darwin-personal", "rebuild"]));
    success(f.run_registered(&["rebuild"]));
    let repo = fs::canonicalize(&f.repo).unwrap();
    assert_eq!(
        f.lines(),
        ["worktree change", "darwin-personal", "worktree change"].map(|name| format!(
            "hook|{}|{name} {}/backend/mise.toml",
            repo.display(),
            repo.display()
        ))
    );
    assert_eq!(git(&f.repo, &["status", "--porcelain"]), before);
    assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), head);
}

#[test]
fn update_reuses_the_saved_environment_with_the_fast_forwarded_config() {
    let f = Fixture::new();
    f.set_rebuild_profiles();
    success(f.init_env("darwin-work"));
    let upstream = f.upstream_clone();
    failure(
        f.command()
            .arg("--repo")
            .arg(&upstream)
            .arg("rebuild")
            .output()
            .unwrap(),
        "multiple profiles match",
    );
    let path = upstream.join(".dotflow.toml");
    let config = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        config.replace("'darwin-work',", "'new work config',"),
    )
    .unwrap();
    git(&upstream, &["commit", "-am", "change rebuild command"]);
    git(&upstream, &["push"]);

    let head = git(&f.repo, &["rev-parse", "HEAD"]);
    let preview = success(f.run_registered(&["update", "--dry-run"]));
    assert!(preview.contains("\"pull\" \"--ff-only\""));
    assert!(preview.contains("\"hook\" \"darwin-work\""));
    assert!(f.lines().is_empty());
    assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), head);
    success(f.run_registered(&["update"]));
    assert_eq!(
        git(&f.repo, &["rev-parse", "HEAD"]),
        git(&upstream, &["rev-parse", "HEAD"])
    );
    assert_eq!(
        fs::read(f.repo.join(".dotflow.toml")).unwrap(),
        fs::read(&path).unwrap()
    );
    assert_eq!(f.lines().len(), 1);
    assert!(f.lines()[0].contains("|new work config "));
    success(f.run_registered(&["update", "--profile", "darwin-personal"]));
    assert!(f.lines()[1].contains("|darwin-personal "));

    fs::write(
        &path,
        config.replace("profiles.darwin-work", "profiles.renamed"),
    )
    .unwrap();
    git(&upstream, &["commit", "-am", "rename saved profile"]);
    git(&upstream, &["push"]);
    failure(
        f.run_registered(&["update"]),
        "unknown profile: darwin-work",
    );
    assert_eq!(f.lines().len(), 2);
}

#[test]
fn update_blocks_dirty_wrong_branch_wrong_origin_and_divergent_worktrees() {
    let f = Fixture::new();
    f.set_rebuild_profiles();
    success(f.init_env("vm"));
    let upstream = f.upstream_clone();
    fs::write(upstream.join("backend/mise.toml"), "upstream").unwrap();
    git(&upstream, &["commit", "-am", "change upstream config"]);
    git(&upstream, &["push"]);
    let initial = git(&f.repo, &["rev-parse", "HEAD"]);

    fs::write(f.repo.join("backend/mise.toml"), "local").unwrap();
    failure(f.run_registered(&["update"]), "worktree is not clean");
    git(&f.repo, &["restore", "backend/mise.toml"]);
    let untracked = f.repo.join("untracked.nix");
    fs::write(&untracked, "local").unwrap();
    failure(f.run_registered(&["update"]), "worktree is not clean");
    fs::remove_file(untracked).unwrap();
    git(&f.repo, &["switch", "-c", "other"]);
    failure(f.run_registered(&["update"]), "expected branch master");
    git(&f.repo, &["switch", "master"]);
    let origin = git(&f.repo, &["remote", "get-url", "origin"]);
    git(&f.repo, &["remote", "set-url", "origin", "elsewhere"]);
    failure(f.run_registered(&["update"]), "origin does not match");
    git(&f.repo, &["remote", "set-url", "origin", origin.trim()]);
    assert_eq!(git(&f.repo, &["rev-parse", "origin/master"]), initial);

    fs::write(f.repo.join("backend/mise.toml"), "diverged").unwrap();
    git(&f.repo, &["commit", "-am", "diverge from upstream"]);
    let local = git(&f.repo, &["rev-parse", "HEAD"]);
    failure(f.run_registered(&["update"]), "stage pull failed");
    assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), local);
    assert!(f.lines().is_empty());
}
