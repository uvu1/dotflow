use crate::error::{Error, Result};

/// Shell name, the `cd`-aware wrapper function, and the startup update check.
const SHELLS: [(&str, &str, &str); 4] = [
    (
        "bash",
        "dotflow() { if [ \"${1-}\" = cd ]; then shift; cd \"$(command dotflow root \"$@\")\"; else command dotflow \"$@\"; fi; }\n",
        POSIX_CHECK,
    ),
    (
        "zsh",
        "function dotflow { if [[ ${1-} == cd ]]; then shift; cd \"$(command dotflow root \"$@\")\"; else command dotflow \"$@\"; fi }\n",
        POSIX_CHECK,
    ),
    (
        "fish",
        "function dotflow; if test (count $argv) -gt 0; and test \"$argv[1]\" = cd; set -e argv[1]; cd (command dotflow root $argv); else; command dotflow $argv; end; end\n",
        POSIX_CHECK,
    ),
    (
        "powershell",
        "function dotflow { if ($args.Count -gt 0 -and $args[0] -eq 'cd') { Set-Location (& dotflow.exe root @($args | Select-Object -Skip 1)) } else { & dotflow.exe @args } }\n",
        "& dotflow.exe check\n",
    ),
];
const POSIX_CHECK: &str = "command dotflow check\n";

pub fn shell_init(shell: &str, check: bool) -> Result<String> {
    let (_, wrapper, check_line) = SHELLS
        .iter()
        .find(|(name, ..)| *name == shell)
        .ok_or_else(|| Error(format!("unsupported shell: {shell}")))?;
    Ok(if check {
        format!("{wrapper}{check_line}")
    } else {
        (*wrapper).into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_functions_handle_no_args() {
        for (s, ..) in SHELLS {
            let with = shell_init(s, true).unwrap();
            let without = shell_init(s, false).unwrap();
            assert!(without.contains("dotflow"));
            assert!(with.starts_with(&without));
            assert!(with.ends_with(" check\n"));
            assert!(!without.contains(" check"));
        }
        assert!(shell_init("nu", true).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn bash_wrapper_changes_parent_directory_and_handles_nounset() {
        use std::env;
        use std::fs;
        use std::process::Command;
        use tempfile::TempDir;

        if Command::new("bash").arg("--version").output().is_err() {
            return;
        }
        let t = TempDir::new().unwrap();
        let bin = t.path().join("dotflow");
        fs::write(
            &bin,
            "#!/bin/sh\nif [ \"$1\" = root ]; then printf '%s\\n' \"$DOTFLOW_TEST_ROOT\"; fi\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        let script = format!(
            "set -u; {} dotflow >/dev/null; dotflow cd; pwd",
            shell_init("bash", true).unwrap()
        );
        let o = Command::new("bash")
            .arg("-c")
            .arg(script)
            .env(
                "PATH",
                format!("{}:{}", t.path().display(), env::var("PATH").unwrap()),
            )
            .env("DOTFLOW_TEST_ROOT", t.path())
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(
            String::from_utf8_lossy(&o.stdout).trim(),
            t.path().to_string_lossy()
        );
    }
}
