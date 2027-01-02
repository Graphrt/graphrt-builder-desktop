//! Finding the local CLI binaries and what they support.
//!
//! GUI apps on macOS (and some Linux desktops) do not inherit the shell `PATH`, so
//! besides `PATH` the common install folders are searched, and on macOS/Linux the
//! user's login shell is asked once for its `PATH`. Only the binaries' own
//! `--version`, `--help` and sign-in status commands are run: none of them spends
//! usage, and their output is never logged (status commands print account details).

use std::collections::{BTreeSet, HashMap};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::process::{run_quick, QuickOutput};
use super::{LocalCli, SignInState};

/// How long a detection result is reused before looking again.
const DETECTION_TTL: Duration = Duration::from_secs(5 * 60);
const QUICK_COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(5);
/// Marker in front of the login shell's `PATH`, so profile scripts printing text do not confuse it.
const PATH_MARKER: &str = "__GRAPHRT_PATH__";

/// What was found about one CLI.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detection {
    /// The binary, when found.
    pub binary: Option<PathBuf>,
    /// First line of `--version`, when it ran fine.
    pub version: Option<String>,
    /// Why the found binary does not work, in plain words (its `--version` failed).
    pub problem: Option<String>,
    pub sign_in: SignInState,
    /// The CLI's own settings send calls to a gateway or token account, and without them a
    /// plan is signed in (Claude Code; found with its status command, no settings file is read).
    pub plan_behind_gateway: bool,
    /// `PATH` for the CLI's process (npm-installed CLIs need `node` from it).
    pub child_path: Option<OsString>,
    /// Every `--flag` the CLI's help lists (Claude Code: `claude --help`; Codex: `codex exec --help`).
    pub flags: BTreeSet<String>,
    /// Model aliases Claude Code's help names for `--model` (e.g. `sonnet`, `opus`).
    pub model_aliases: Vec<String>,
}

impl Detection {
    /// Whether the help lists `flag` (e.g. `--safe-mode`).
    pub fn supports(&self, flag: &str) -> bool {
        self.flags.contains(flag)
    }
}

/// Where to look for binaries.
#[derive(Debug, Clone, Default)]
pub struct Locator {
    /// The process `PATH`.
    pub path_var: Option<OsString>,
    /// The login shell's `PATH` (macOS/Linux GUI apps), when known.
    pub login_shell_path: Option<OsString>,
    /// Common install folders, searched after both `PATH`s.
    pub extra_dirs: Vec<PathBuf>,
}

impl Locator {
    /// The real environment: process `PATH`, the login shell's `PATH` and common folders.
    pub fn from_environment() -> Self {
        let home = home_dir();
        Self {
            path_var: crate::child_env::host_var("PATH"),
            login_shell_path: login_shell_path(),
            extra_dirs: home.as_deref().map(common_install_dirs).unwrap_or_default(),
        }
    }

    /// Every folder to search, in order, without duplicates.
    fn search_dirs(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let path_dirs = [&self.path_var, &self.login_shell_path]
            .into_iter()
            .flatten()
            .flat_map(|path_var| std::env::split_paths(path_var).collect::<Vec<_>>());
        for dir in path_dirs.chain(self.extra_dirs.iter().cloned()) {
            if !dir.as_os_str().is_empty() && !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        dirs
    }

    /// `PATH` for a CLI process: the binary's folder first, then every searched folder.
    pub(crate) fn child_path(&self, binary: &Path) -> Option<OsString> {
        let mut dirs = self.search_dirs();
        if let Some(binary_dir) = binary.parent() {
            dirs.retain(|dir| dir != binary_dir);
            dirs.insert(0, binary_dir.to_path_buf());
        }
        std::env::join_paths(dirs).ok()
    }
}

/// Finds and inspects `cli`.
pub fn detect(cli: LocalCli, locator: &Locator) -> Detection {
    let adapter = cli.adapter();
    for binary in find_binaries(cli, locator) {
        let child_path = locator.child_path(&binary);
        let path_env = child_path.as_deref();
        let help = run_quick(&binary, adapter.help_args(), path_env, QUICK_COMMAND_TIMEOUT)
            .map(|output| format!("{}\n{}", output.stdout, output.stderr))
            .unwrap_or_default();
        let file_name = binary.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        if !adapter.is_own_binary(&file_name, &help) {
            continue;
        }
        let version_output = run_quick(&binary, &["--version"], path_env, QUICK_COMMAND_TIMEOUT);
        let (version, problem) = read_version(&file_name, version_output.as_ref());
        let (sign_in, plan_behind_gateway) = read_sign_in(cli, &binary, path_env);
        let model_aliases = adapter.model_aliases_from_help(&help);
        return Detection {
            flags: help_flags(&help),
            binary: Some(binary),
            version,
            problem,
            sign_in,
            plan_behind_gateway,
            child_path,
            model_aliases,
        };
    }
    Detection::default()
}

/// Detections by CLI, with when each was made.
type DetectionCache = HashMap<LocalCli, (Instant, Arc<Detection>)>;

/// The cached detection of `cli`; `refresh` (or an expired entry) detects again.
pub fn cached(cli: LocalCli, refresh: bool) -> Arc<Detection> {
    // A server (Graphrt Studio) never runs the AI tools of the computer it runs on.
    if !cfg!(feature = "desktop") && !cfg!(test) {
        return Arc::new(Detection::default());
    }
    static CACHE: Mutex<Option<DetectionCache>> = Mutex::new(None);
    if !refresh {
        if let Ok(cache) = CACHE.lock() {
            let fresh = cache
                .as_ref()
                .and_then(|entries| entries.get(&cli))
                .filter(|(detected_at, _)| detected_at.elapsed() < DETECTION_TTL);
            if let Some((_, detection)) = fresh {
                return detection.clone();
            }
        }
    }
    // Tests never run the real CLIs of the computer they run on.
    let locator = if cfg!(test) { Locator::default() } else { Locator::from_environment() };
    let detection = Arc::new(detect(cli, &locator));
    log::info!(
        "{}: {}",
        cli.display_name(),
        if detection.binary.is_some() { "found on this computer" } else { "not installed" }
    );
    if let Ok(mut cache) = CACHE.lock() {
        cache.get_or_insert_with(HashMap::new).insert(cli, (Instant::now(), detection.clone()));
    }
    detection
}

/// The first executable named like `cli` in the locator's folders.
pub fn find_binary(cli: LocalCli, locator: &Locator) -> Option<PathBuf> {
    find_binaries(cli, locator).into_iter().next()
}

/// The first executable called `binary_name` in the locator's folders, for a program
/// that is not one of the local CLIs (e.g. `ollama`).
pub fn find_named_binary(binary_name: &str, locator: &Locator) -> Option<PathBuf> {
    let dirs = locator.search_dirs();
    executable_names(binary_name)
        .into_iter()
        .flat_map(|name| dirs.iter().map(move |dir| dir.join(&name)))
        .find(|candidate| is_executable(candidate))
}

/// Every executable named like `cli`: each of its names in turn (Cursor's `cursor-agent`
/// before the generic `agent`), each through the locator's folders in order.
fn find_binaries(cli: LocalCli, locator: &Locator) -> Vec<PathBuf> {
    let dirs = locator.search_dirs();
    cli.binary_names()
        .iter()
        .flat_map(|binary_name| executable_names(binary_name))
        .flat_map(|name| dirs.iter().map(move |dir| dir.join(&name)))
        .filter(|candidate| is_executable(candidate))
        .collect()
}

fn executable_names(binary_name: &str) -> Vec<String> {
    if cfg!(windows) {
        vec![format!("{binary_name}.exe"), format!("{binary_name}.cmd")]
    } else {
        vec![binary_name.to_owned()]
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
}

/// Folders the official installers and package managers put CLIs in (`~/.local/bin`:
/// Claude Code, Cursor CLI; `~/.opencode/bin`: the OpenCode installer).
pub fn common_install_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![
        home.join(".claude").join("local"),
        home.join(".local").join("bin"),
        home.join(".npm-global").join("bin"),
        home.join(".bun").join("bin"),
        home.join(".opencode").join("bin"),
        home.join(".volta").join("bin"),
    ];
    if cfg!(windows) {
        if let Some(app_data) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(app_data).join("npm"));
        }
    } else {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
        dirs.extend(nvm_node_bin_dirs(home));
    }
    dirs
}

/// `~/.nvm/versions/node/<version>/bin`, newest version first.
fn nvm_node_bin_dirs(home: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(home.join(".nvm").join("versions").join("node")) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path().join("bin")).collect();
    dirs.sort();
    dirs.reverse();
    dirs
}

/// The login shell's `PATH`, asked once per app start (macOS/Linux; not in tests).
fn login_shell_path() -> Option<OsString> {
    if cfg!(any(windows, test)) {
        return None;
    }
    static LOGIN_SHELL_PATH: OnceLock<Option<OsString>> = OnceLock::new();
    LOGIN_SHELL_PATH.get_or_init(read_login_shell_path).clone()
}

fn read_login_shell_path() -> Option<OsString> {
    let shell = std::env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|shell| shell.is_absolute())
        .unwrap_or_else(|| PathBuf::from(if cfg!(target_os = "macos") { "/bin/zsh" } else { "/bin/sh" }));
    let script = format!("printf '{PATH_MARKER}%s' \"$PATH\"");
    let output = run_quick(&shell, &["-lc", &script], None, LOGIN_SHELL_TIMEOUT)?;
    parse_login_shell_path(&output.stdout)
}

/// The `PATH` after the marker in a login shell's output.
pub fn parse_login_shell_path(output: &str) -> Option<OsString> {
    let path = output.rsplit_once(PATH_MARKER)?.1.lines().next()?.trim();
    (!path.is_empty()).then(|| OsString::from(path))
}

/// The version a `--version` run printed, or why the binary does not work.
///
/// Only a successful run counts: a binary that cannot start (missing libraries, a broken
/// `#!` interpreter) prints the error on stderr and exits non-zero, and that error is
/// never shown as a version. It is logged (first line only) to help support.
///
/// @param command_name - The binary's file name, for the message (e.g. `codex`)
/// @param output - The `--version` run, or `None` when it could not start or timed out
/// @returns (version, problem); at most one of them is set
pub fn read_version(command_name: &str, output: Option<&QuickOutput>) -> (Option<String>, Option<String>) {
    match output {
        Some(output) if output.success => (first_line(&output.stdout).or_else(|| first_line(&output.stderr)), None),
        Some(output) => {
            log::warn!(
                "`{command_name} --version` failed: {}",
                first_line(&output.stderr).or_else(|| first_line(&output.stdout)).unwrap_or_default()
            );
            (None, Some(version_problem(command_name)))
        }
        None => {
            log::warn!("`{command_name} --version` could not start or did not finish in time");
            (None, Some(version_problem(command_name)))
        }
    }
}

fn version_problem(command_name: &str) -> String {
    format!("Found, but it does not start. Run `{command_name} --version` in Terminal to see why")
}

fn first_line(text: &str) -> Option<String> {
    text.lines().map(str::trim).find(|line| !line.is_empty()).map(|line| line.chars().take(120).collect())
}

/// Every `--flag` named in a help text.
pub fn help_flags(help: &str) -> BTreeSet<String> {
    static FLAG: OnceLock<regex::Regex> = OnceLock::new();
    let flag = FLAG.get_or_init(|| regex::Regex::new(r"--[a-zA-Z][a-zA-Z0-9-]*").expect("flag pattern is valid"));
    flag.find_iter(help).map(|found| found.as_str().to_owned()).collect()
}

/// The CLI's own sign-in status command (anything unreadable, or no such command, is `Unknown`),
/// and whether a plan is signed in behind a gateway of the CLI's own settings.
fn read_sign_in(cli: LocalCli, binary: &Path, path_env: Option<&OsStr>) -> (SignInState, bool) {
    let adapter = cli.adapter();
    let status = |args: &[&str]| run_quick(binary, args, path_env, QUICK_COMMAND_TIMEOUT);
    let Some(output) = adapter.sign_in_args().and_then(status) else {
        return (SignInState::Unknown, false);
    };
    let sign_in = adapter.parse_sign_in(&output);
    let may_use_gateway = sign_in == SignInState::SignedIn && !adapter.is_plan_sign_in(&output);
    let plan_behind_gateway = may_use_gateway
        && adapter.plan_sign_in_args().and_then(status).is_some_and(|output| adapter.is_plan_sign_in(&output));
    (sign_in, plan_behind_gateway)
}
