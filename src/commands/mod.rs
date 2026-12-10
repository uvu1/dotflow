pub(crate) mod apply;
pub(crate) mod check;
pub(crate) mod doctor;
pub(crate) mod dotfiles;
pub(crate) mod init;
pub(crate) mod rebuild;
pub(crate) mod status;
pub(crate) mod update;

use crate::error::{Error, Result};

fn stage<T>(name: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
    println!("==> {name}");
    f().map_err(|e| Error(format!("stage {name} failed: {e}")))
}
