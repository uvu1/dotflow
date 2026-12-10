use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

pub fn locator_path() -> Result<PathBuf> {
    #[cfg(windows)]
    if let Some(v) = env::var_os("APPDATA") {
        return Ok(PathBuf::from(v).join("dotflow/config.toml"));
    }
    if let Some(v) = env::var_os("XDG_CONFIG_HOME") {
        return Ok(PathBuf::from(v).join("dotflow/config.toml"));
    }
    home_dir().map(|p| p.join(".config/dotflow/config.toml"))
}
pub fn home_dir() -> Result<PathBuf> {
    dirs::home_dir().ok_or_else(|| Error("home directory is unavailable".into()))
}
#[derive(Deserialize, Serialize)]
pub(crate) struct Locator {
    pub repo: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
}

impl Locator {
    pub fn load(path: &Path) -> Result<Option<Self>> {
        let content = match fs::read_to_string(path) {
            Ok(content) => content,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Error(format!("cannot read {}: {e}", path.display()))),
        };
        let mut locator: Self = toml::from_str(&content)
            .map_err(|e| Error(format!("invalid {}: {e}", path.display())))?;
        locator.repo = fs::canonicalize(&locator.repo).unwrap_or(locator.repo);
        Ok(Some(locator))
    }

    pub fn write(&self, path: &Path, replace: bool) -> Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| Error(format!("invalid locator path: {}", path.display())))?;
        let content = toml::to_string(self).map_err(|e| Error(e.to_string()))?;
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(parent)?;
            let mut file = NamedTempFile::new_in(parent)?;
            file.write_all(content.as_bytes())?;
            if replace {
                file.persist(path)?;
            } else {
                file.persist_noclobber(path)?;
            }
            Ok(())
        };
        write().map_err(|e| Error(format!("cannot write {}: {e}", path.display())))
    }
}

pub(crate) fn registered_environment(repo: &Path) -> Option<String> {
    // Repository resolution already validates the locator when using it to find the repo.
    // An explicit repository can still be used if the locator cannot be read.
    Locator::load(&locator_path().ok()?)
        .ok()
        .flatten()
        .filter(|loc| loc.repo == repo)
        .and_then(|loc| loc.environment)
}
pub fn resolve_repo_from(
    cli: Option<PathBuf>,
    env_repo: Option<PathBuf>,
    locator: Option<PathBuf>,
    fallback: PathBuf,
) -> Result<PathBuf> {
    resolve_repo_with(cli, env_repo, || Ok(locator), || Ok(fallback))
}
fn resolve_repo_with<L, F>(
    cli: Option<PathBuf>,
    env_repo: Option<PathBuf>,
    locator: L,
    fallback: F,
) -> Result<PathBuf>
where
    L: FnOnce() -> Result<Option<PathBuf>>,
    F: FnOnce() -> Result<PathBuf>,
{
    let path = if let Some(p) = cli {
        p
    } else if let Some(p) = env_repo {
        p
    } else if let Some(loc) = locator()?
        .as_deref()
        .map(Locator::load)
        .transpose()?
        .flatten()
    {
        loc.repo
    } else {
        fallback()?
    };
    Ok(fs::canonicalize(&path).unwrap_or(path))
}
pub fn resolve_repo(cli: Option<PathBuf>) -> Result<PathBuf> {
    resolve_repo_with(
        cli,
        env::var_os("DOTFLOW_REPO").map(PathBuf::from),
        || locator_path().map(Some),
        || home_dir().map(|path| path.join("dotfiles")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn repository_precedence_is_explicit_and_race_free() {
        let t = TempDir::new().unwrap();
        let loc = t.path().join("locator");
        fs::write(
            &loc,
            format!("repo={:?}", t.path().join("located").to_string_lossy()),
        )
        .unwrap();
        assert_eq!(
            resolve_repo_from(
                Some(t.path().join("cli")),
                Some(t.path().join("env")),
                Some(loc.clone()),
                t.path().join("fallback")
            )
            .unwrap(),
            t.path().join("cli")
        );
        assert_eq!(
            resolve_repo_from(
                None,
                Some(t.path().join("env")),
                Some(loc.clone()),
                t.path().join("fallback")
            )
            .unwrap(),
            t.path().join("env")
        );
        assert_eq!(
            resolve_repo_from(None, None, Some(loc), t.path().join("fallback")).unwrap(),
            t.path().join("located")
        );
    }
    #[test]
    fn explicit_repository_does_not_discover_lower_precedence_paths() {
        let path = PathBuf::from("explicit");
        assert_eq!(
            resolve_repo_with(
                Some(path.clone()),
                None,
                || panic!("locator must not be evaluated"),
                || panic!("home fallback must not be evaluated"),
            )
            .unwrap(),
            path
        );
    }
    #[test]
    fn environment_repository_does_not_discover_lower_precedence_paths() {
        let path = PathBuf::from("environment");
        assert_eq!(
            resolve_repo_with(
                None,
                Some(path.clone()),
                || panic!("locator must not be evaluated"),
                || panic!("home fallback must not be evaluated"),
            )
            .unwrap(),
            path
        );
    }
    #[test]
    fn locator_repository_does_not_require_home() {
        let t = TempDir::new().unwrap();
        let located = t.path().join("located");
        let locator = t.path().join("config.toml");
        fs::write(&locator, format!("repo={:?}", located.to_string_lossy())).unwrap();
        assert_eq!(
            resolve_repo_with(
                None,
                None,
                || Ok(Some(locator)),
                || Err(Error("home directory is unavailable".into())),
            )
            .unwrap(),
            located
        );
    }
    #[test]
    fn home_is_required_only_for_the_final_fallback() {
        let error = resolve_repo_with(
            None,
            None,
            || Ok(None),
            || Err(Error("home directory is unavailable".into())),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "home directory is unavailable");
    }
}
