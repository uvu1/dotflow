# dotflow

`dotflow` is a small, public MIT-licensed Rust CLI for applying local dotfiles and
updating their Git repository. It supports project-defined rebuild commands and
[mise](https://mise.jdx.dev/) profiles without evaluating a shell.

## Install

Rust 1.85 or newer is required when building from source:

```sh
cargo install --locked --path .
# After a release exists:
cargo install --locked dotflow
```

Release archives are produced for x86-64 Linux, Apple Silicon macOS, and x86-64
Windows. Crates.io publication is deliberately manual.

## Register a repository

In a project that already defines profiles in `.dotflow.toml`, register the clone
and choose the profile for this machine:

```sh
cd ~/dotfiles
dotflow init --env darwin-personal
# Or from another directory:
dotflow init ~/dotfiles --env darwin-personal
```

`init --env` validates the name against `[profiles]` and saves the repository path
and selected environment in `$XDG_CONFIG_HOME/dotflow/config.toml` (normally
`~/.config/dotflow/config.toml`) or `%APPDATA%\dotflow\config.toml` on Windows.
Registration alone applies nothing. Repeat `init --env` for the same clone to
change its saved environment. To override it for one invocation, use `--profile`.
Repository lookup uses `--repo`, then `DOTFLOW_REPO`, then the user locator, then
`~/dotfiles`. The saved environment applies only to the registered worktree.

The original `dotflow init [PATH]` still registers a clone and preserves any saved
environment. If `.dotflow.toml` is missing, this form can generate it from
`mise/mise.toml` or `mise.toml` in the clone.

## Configuration

### Rebuild commands

This `.dotflow.toml` example uses the four flake outputs from `uvu1/dotfiles` at
`138c4a8`. Each profile runs its `rebuild` commands in order. Commands use the same
`program`, `args`, `cwd`, and optional `env` fields and substitutions as hooks.
Rebuild commands default to the repository root as their working directory.

```toml
schema_version = 1

[repository]
branch = "master"
origin = "git@github.com:uvu1/dotfiles.git"

[profiles.darwin-personal]
platform = "macos"
arch = "aarch64"

[[profiles.darwin-personal.rebuild]]
program = "sudo"
args = ["darwin-rebuild", "switch", "--flake", "{repo}#uvu1-mac", "--no-update-lock-file"]
cwd = "{repo}"

[profiles.darwin-work]
platform = "macos"
arch = "aarch64"

[[profiles.darwin-work.rebuild]]
program = "sudo"
args = ["darwin-rebuild", "switch", "--flake", "{repo}#work-mac", "--no-update-lock-file"]
cwd = "{repo}"

[profiles.wsl]
platform = "wsl"

[[profiles.wsl.rebuild]]
program = "home-manager"
args = ["switch", "--flake", "{repo}#uvu1@arch-wsl", "--no-update-lock-file"]
cwd = "{repo}"

[profiles.vm]
platform = "linux"

[[profiles.vm.rebuild]]
program = "home-manager"
args = ["switch", "--flake", "{repo}#dev@pve-dev", "--no-update-lock-file"]
cwd = "{repo}"
```

On each machine, select its environment with `dotflow init --env <name>`. The
saved name distinguishes the two macOS profiles even though they share the same
platform and architecture. Without a saved or explicit choice, dotflow selects a
profile only when exactly one matches the current platform and architecture.

```sh
dotflow rebuild --dry-run  # Preview the commands for this worktree
dotflow rebuild            # Apply local edits, even with a dirty worktree
dotflow update --dry-run   # Validate a clean worktree and preview the update
dotflow update             # Fast-forward from origin and apply the saved environment
```

`rebuild` reads `.dotflow.toml` from the current worktree without fetching,
pulling, staging, stashing, or committing. A local Git flake such as
`{repo}#work-mac` sees working-tree edits to tracked files, including unstaged
edits. Nix excludes untracked files from this kind of flake reference. If a new
file is needed by the flake, add it to Git yourself before rebuilding. See the
[Nix flake reference manual](https://nix.dev/manual/nix/2.35/command-ref/new-cli/nix3-flake.html#types).

### Mise profiles

A profile without `rebuild` uses the existing mise workflow for both `rebuild`
and `update`. A profile with `rebuild` uses its configured commands in place of
that workflow. The separate `add`, `edit`, `apply`, and `status` commands use mise.

```toml
schema_version = 1
minimum_dotflow_version = "0.1.0"

[repository]
branch = "master"
origin = "git@github.com:owner/dotfiles.git"
mise_dir = "mise"

[common]
targets = ["~/.gitconfig"]

[profiles.work-wsl]
platform = "wsl"
arch = "x86_64" # optional
add_environment = "linux"

[[profiles.work-wsl.environments]]
mise_environment = "linux"
targets = ["~/.zshrc"]

[[profiles.work-wsl.after_sync]]
program = "home-manager"
args = ["switch", "--flake", "{repo}#me@wsl"]
cwd = "{repo}"

[[profiles.work-wsl.before_install]]
program = "tool"
args = ["--backend", "{backend}"]
[profiles.work-wsl.before_install.env]
DOTFILES_HOME = "{home}"

[profiles.windows-desktop]
platform = "windows"
add_environment = "windows"

[[profiles.windows-desktop.environments]]
mise_environment = "windows"
targets = ["~/AppData/Roaming/tool/config.toml"]

[[profiles.windows-desktop.environments]]
mise_environment = "pwsh"
targets = ["~/Documents/PowerShell/Microsoft.PowerShell_profile.ps1"]
```

Profile names are arbitrary. Auto-selection compares the required `platform` and
optional `arch` fields and requires exactly one match. A profile may contain any
number of mise environment tables. With none, the mise workflow uses `[common]`
once. Only a mise environment's `targets` are applied and checked;
dotfiles that the merged mise config manages but no environment lists are left
alone. Use `mise -C <mise_dir> -E <env> dotfiles status` for the full merged view.
`add` without an explicitly supplied `--profile` always uses
the base mise config; explicit profile add and `edit` use `add_environment`.
Only the selected profile's hooks run. Only `{repo}`, `{home}`, and `{backend}` are expanded in hook
arguments, cwd, environment values, and program; strings are passed directly as
argv and are never shell-evaluated. `{backend}` is the absolute repository
`mise_dir`. Schema and minimum-version checks fail early.

## Commands

```text
dotflow [--repo PATH] init [PATH] [--env ENVIRONMENT]
dotflow root                         print the repository root
dotflow cd                           print the root (use shell integration to cd)
dotflow [--profile PROFILE] add TARGET...
dotflow edit TARGET
dotflow status [--check]
dotflow apply [TARGET...]
dotflow rebuild [--dry-run]
dotflow update [--dry-run]
dotflow doctor
dotflow check                        report upstream commits (used at shell start)
dotflow completion <bash|zsh|fish|powershell>
dotflow shell-init [--no-check] <bash|zsh|fish|powershell>
```

`add` streams mise output and never stages Git. `edit`, apply/install operations,
and hooks inherit the terminal, including stdin. `apply` trusts the base config and
each selected environment config exactly once, applies the selected profile's
environments, then shows the status of the same targets it applied. It never pulls
or installs. `status` displays mise status output for each selected environment's
targets; `status --check` returns nonzero for a dirty repository or mise drift in
those targets (`mise dotfiles status --missing`).

For parent-shell `cd`, source the generated wrapper, for example:

```sh
eval "$(dotflow shell-init zsh)"
# bash: eval "$(dotflow shell-init bash)"
# fish: dotflow shell-init fish | source
```

PowerShell:

```powershell
Invoke-Expression (& dotflow shell-init powershell | Out-String)
```

The generated script also runs `dotflow check` once at shell start; pass
`--no-check` to omit it. `check` never touches the network in the foreground: it
counts the commits that the local `origin/<branch>` ref has beyond `HEAD` and, if
any, prints `dotfiles: origin/<branch> is N commit(s) ahead — run "dotflow update"`
to stderr. When `FETCH_HEAD` is missing or older than six hours, it starts a detached
background `git fetch` of that branch, so the result appears in the next shell.
GitHub origins are fetched anonymously over HTTPS so no SSH key, agent, or hardware
token is involved (this works for public repositories); other origins are fetched
from `origin`. Fetching never prompts (`GIT_TERMINAL_PROMPT=0`), and `check` prints
nothing on errors and always exits 0.

Generate static completion with `dotflow completion zsh` (or another shell).

## Safe updates

`dotflow update` validates the exact repository root, configured branch, origin,
and clean tracked and untracked state before pulling. After a successful
`git pull --ff-only origin <branch>`, it reloads `.dotflow.toml` and runs the same
application steps as `rebuild`. It keeps the profile selected before the pull
and stops before applying if that profile disappeared upstream.
dotflow does not run `nix flake update`. The Nix example uses
`--no-update-lock-file` to require the checked-in lock file during activation.

For legacy mise profiles, both commands run `after_sync`, trust the mise config,
apply and check the configured targets, run `before_install`, and install the
tools. Applying before installing lets `install` use a newly distributed mise
config. Failures stop the workflow immediately.

`dotflow update --dry-run` performs local validation, makes no network or filesystem
changes, and previews the ordered argv using the current local configuration.
`dotflow rebuild --dry-run` previews the application commands without running them.
GitHub SSH, `ssh://`, and HTTPS
origins are compared after normalization, with an optional `.git` suffix accepted.

Typical workflow:

```sh
dotflow doctor
dotflow status --check
dotflow update --dry-run
dotflow update
dotflow add ~/.config/tool/config.toml
git -C "$(dotflow root)" diff
```
