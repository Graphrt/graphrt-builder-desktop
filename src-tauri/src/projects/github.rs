//! "From GitHub" on Home › Agents › Import: a shallow copy of a GitHub repository in the app's
//! data folder, which then goes through the same Check and Import steps as a folder chosen on
//! this computer.
//!
//! - The address is checked here (`https://github.com/owner/repo`, `github.com/owner/repo`,
//!   `owner/repo`, `git@github.com:owner/repo.git`, a `/tree/<branch>/<folder>` link), and the
//!   clone always uses the plain `https://github.com/<owner>/<repo>.git` built from it: no token
//!   or other address is ever passed to `git` from the page.
//! - Private repositories use what the computer already has: git's own credential helpers and,
//!   when the GitHub CLI is installed, `gh auth git-credential`. Nothing asks for a token and
//!   nothing is stored by the app; prompts are turned off, so a missing sign-in fails with a
//!   plain message instead of waiting.
//! - Nothing from the repository runs: no hooks (`core.hooksPath` points at a folder that does
//!   not exist), no submodules, no Git LFS filters, symbolic links are written as plain files
//!   (so a link cannot make the app read a file outside the copy), and only `https` is allowed.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;

/// Where the copies live, under the app's data folder.
pub const GITHUB_PROJECTS_DIR: &str = "projects/github";

/// Where the zips unpacked in Graphrt Studio live, beside the GitHub copies.
pub const UPLOADED_PROJECTS_DIR: &str = "projects/uploaded";

/// Both folders of project copies, for cleaning up.
pub const PROJECT_COPY_DIRS: [&str; 2] = [GITHUB_PROJECTS_DIR, UPLOADED_PROJECTS_DIR];

/// A clone that takes longer than this is stopped (a huge repository or a stalled network).
const CLONE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// A download of a repository archive that takes longer is stopped.
const ARCHIVE_TIMEOUT: Duration = Duration::from_secs(120);

/// The longest detail line shown under a failure.
const MAX_DETAIL_CHARS: usize = 300;

/// A GitHub repository the person named, with the optional branch and folder inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubSource {
    pub owner: String,
    pub repo: String,
    pub branch: Option<String>,
    pub subfolder: Option<String>,
}

impl GithubSource {
    /// The only address the app clones from.
    pub fn clone_url(&self) -> String {
        format!("https://github.com/{}/{}.git", self.owner, self.repo)
    }

    /// Where GitHub gives the zip of the repository: the default branch (`HEAD`) or the branch
    /// named. The names were checked ([`parse_repository`], [`check_branch`]), so none holds
    /// anything but letters, digits and `-_./+`.
    pub fn archive_url(&self) -> String {
        let reference = match &self.branch {
            Some(branch) => format!("refs/heads/{branch}"),
            None => "HEAD".to_owned(),
        };
        format!("https://github.com/{}/{}/archive/{reference}.zip", self.owner, self.repo)
    }

    /// `owner/repo`, as shown to the person.
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }
}

/// Why a GitHub import could not give a project folder. The page words each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CloneFailure {
    /// Not a GitHub repository address.
    InvalidUrl,
    /// The branch name cannot be a git branch.
    InvalidBranch,
    /// The folder is absolute or leaves the repository (`..`).
    InvalidSubfolder,
    /// `git` is not installed (or not found).
    GitMissing,
    /// No such repository, or the signed-in account cannot open it.
    NotFound,
    /// A private repository and no GitHub sign-in on this computer that works for it.
    SignInNeeded,
    BranchNotFound,
    SubfolderNotFound,
    /// The copy has no graphrt.yaml and no workflow file.
    NoProject,
    /// GitHub could not be reached.
    Network,
    TimedOut,
    /// Not a zip file, or one that cannot be read (Studio: an uploaded zip, a downloaded one).
    ArchiveInvalid,
    /// A zip with a file name that leaves the folder, or a link (Studio).
    ArchiveUnsafe,
    /// A zip over the size limits: the file, what is in it, or how many files (Studio).
    ArchiveTooLarge,
    Other,
}

/// What [`clone_project`] gives the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CloneOutcome {
    #[serde(rename_all = "camelCase")]
    Cloned {
        /// The project folder (the copy, or the folder inside it the person named).
        folder: String,
        /// `owner/repo`.
        repository: String,
        branch: Option<String>,
    },
    Failed {
        reason: CloneFailure,
        /// git's own last words, for the "details" line (never holds a secret: the address has none).
        detail: Option<String>,
    },
}

impl CloneOutcome {
    fn failed(reason: CloneFailure) -> Self {
        Self::Failed { reason, detail: None }
    }
}

/// Reads a repository address: `https://github.com/owner/repo(.git)`, the same without the
/// scheme or with `www.`, `owner/repo`, `git@github.com:owner/repo(.git)`, or a browser link
/// `https://github.com/owner/repo/tree/<branch>/<folder>` (the branch is taken as one path
/// segment; give a branch with a `/` in the branch field instead).
///
/// # Errors
/// [`CloneFailure::InvalidUrl`] for anything else (another host, a missing repository name,
/// characters GitHub does not allow in names).
pub fn parse_repository(input: &str) -> Result<GithubSource, CloneFailure> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return Err(CloneFailure::InvalidUrl);
    }
    let path = match trimmed.strip_prefix("git@github.com:") {
        Some(rest) => rest,
        None => {
            let scheme_less = strip_prefix_ignoring_case(trimmed, "https://")
                .or_else(|| strip_prefix_ignoring_case(trimmed, "http://"));
            let rest = scheme_less.unwrap_or(trimmed);
            match strip_prefix_ignoring_case(rest, "github.com/")
                .or_else(|| strip_prefix_ignoring_case(rest, "www.github.com/"))
            {
                Some(path) => path,
                // `https://` with another host.
                None if scheme_less.is_some() => return Err(CloneFailure::InvalidUrl),
                // `owner/repo`; `gitlab.com/owner/repo` fails the owner name check below.
                None => rest,
            }
        }
    };
    let path = path.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    let mut segments = path.split('/');
    let owner = segments.next().unwrap_or_default();
    let repo = segments.next().unwrap_or_default();
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    if !is_owner_name(owner) || !is_repo_name(repo) {
        return Err(CloneFailure::InvalidUrl);
    }
    let rest: Vec<&str> = segments.collect();
    let (branch, subfolder) = match rest.as_slice() {
        [] => (None, None),
        ["tree" | "blob", branch, folder @ ..] if !branch.is_empty() => {
            let folder = folder.join("/");
            (Some((*branch).to_owned()), (!folder.is_empty()).then_some(folder))
        }
        _ => return Err(CloneFailure::InvalidUrl),
    };
    Ok(GithubSource { owner: owner.to_owned(), repo: repo.to_owned(), branch, subfolder })
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

/// GitHub user and organization names: letters, digits and single `-`, not at either end.
fn is_owner_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 39
        && name.chars().all(|character| character.is_ascii_alphanumeric() || character == '-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}

/// GitHub repository names: letters, digits, `-`, `_`, `.`; not `.` or `..`.
fn is_repo_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name != "."
        && name != ".."
        && name.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'))
}

/// A branch name git accepts (`git check-ref-format --branch`, the common subset), and one
/// that cannot be read as an option.
///
/// # Errors
/// [`CloneFailure::InvalidBranch`].
pub fn check_branch(branch: &str) -> Result<(), CloneFailure> {
    let allowed =
        |character: char| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '/' | '+');
    let valid = !branch.is_empty()
        && branch.len() <= 255
        && branch.chars().all(allowed)
        && !branch.starts_with(['-', '/', '.'])
        && !branch.ends_with(['/', '.'])
        && !branch.ends_with(".lock")
        && !branch.contains("..")
        && !branch.contains("//")
        && !branch.contains("/.");
    if valid {
        Ok(())
    } else {
        Err(CloneFailure::InvalidBranch)
    }
}

/// A folder inside the repository: relative, `/` or `\` separated, without `.` or `..` parts.
///
/// # Errors
/// [`CloneFailure::InvalidSubfolder`].
pub fn normalize_subfolder(folder: &str) -> Result<Option<String>, CloneFailure> {
    let trimmed = folder.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.starts_with(['/', '\\']) || trimmed.contains(':') {
        return Err(CloneFailure::InvalidSubfolder);
    }
    let parts: Vec<&str> = trimmed.split(['/', '\\']).filter(|part| !part.is_empty()).collect();
    if parts.iter().any(|part| *part == "." || *part == ".." || *part == ".git") {
        return Err(CloneFailure::InvalidSubfolder);
    }
    Ok((!parts.is_empty()).then(|| parts.join("/")))
}

/// The repository, branch and folder from the page's three fields; a branch or folder typed in
/// a field wins over one in a `/tree/...` link.
///
/// # Errors
/// The [`CloneFailure`] of the first field that is not valid.
pub fn read_source(
    repository: &str,
    branch: Option<&str>,
    subfolder: Option<&str>,
) -> Result<GithubSource, CloneFailure> {
    let mut source = parse_repository(repository)?;
    if let Some(branch) = branch.map(str::trim).filter(|branch| !branch.is_empty()) {
        source.branch = Some(branch.to_owned());
    }
    if let Some(branch) = &source.branch {
        check_branch(branch)?;
    }
    let typed_folder = subfolder.map(str::trim).filter(|folder| !folder.is_empty());
    source.subfolder = normalize_subfolder(typed_folder.or(source.subfolder.as_deref()).unwrap_or_default())?;
    Ok(source)
}

/// Sorts git's error output into a [`CloneFailure`].
pub fn classify_git_error(stderr: &str) -> CloneFailure {
    let text = stderr.to_ascii_lowercase();
    let has = |needle: &str| text.contains(needle);
    if has("remote branch") && has("not found") {
        CloneFailure::BranchNotFound
    } else if has("could not read username")
        || has("could not read password")
        // `credential.interactive=never` with no helper that knows the account.
        || has("unable to get password")
        || has("unable to get username")
        || has("authentication failed")
        || has("terminal prompts disabled")
        || has("invalid username or password")
        || has("permission denied")
    {
        CloneFailure::SignInNeeded
    } else if has("repository not found") || has("not found") && has("repository") || has("error: 404") {
        CloneFailure::NotFound
    } else if has("could not resolve host")
        || has("failed to connect")
        || has("connection timed out")
        || has("connection refused")
        || has("network is unreachable")
        || has("operation timed out")
        || has("ssl")
        || has("tls")
        || has("proxy")
        || has("early eof")
        || has("unable to access")
    {
        CloneFailure::Network
    } else {
        CloneFailure::Other
    }
}

/// The last meaningful line git printed (no progress lines), shortened.
fn detail_of(stderr: &str) -> Option<String> {
    let line = stderr.lines().map(str::trim).rfind(|line| !line.is_empty() && !line.starts_with("Cloning into"))?;
    let mut detail: String = line.chars().take(MAX_DETAIL_CHARS).collect();
    if line.chars().count() > MAX_DETAIL_CHARS {
        detail.push('…');
    }
    Some(detail)
}

/// Whether `folder` holds a project [`super::inspect`] can read: a graphrt.yaml, or a
/// workflow file in it or its `workflows/` folder.
fn has_project(folder: &Path) -> bool {
    match super::config::find(folder) {
        Ok(Some(_)) => true,
        // An invalid graphrt.yaml is still a project: Check explains what is wrong with it.
        Err(_) => true,
        Ok(None) => super::workflows::find_workflows(folder, &super::workflow_folders(folder, None))
            .map(|found| !found.is_empty())
            .unwrap_or(false),
    }
}

/// How to start `git`: the program and the `PATH` it gets (the login shell's too, so a GUI app
/// on macOS finds Homebrew's git, `gh` and credential helpers).
pub struct GitTools {
    pub git: PathBuf,
    pub gh: Option<PathBuf>,
    pub path_env: Option<OsString>,
}

impl GitTools {
    /// Looks for `git` and `gh` like the app looks for local CLIs.
    pub fn find() -> Option<Self> {
        let locator = crate::local_cli::detect::Locator::from_environment();
        let git = crate::local_cli::detect::find_named_binary("git", &locator)?;
        let gh = crate::local_cli::detect::find_named_binary("gh", &locator);
        let path_env = locator.child_path(&git);
        Some(Self { git, gh, path_env })
    }
}

/// The arguments of the clone, safe settings first (see the module docs).
fn clone_arguments(source: &GithubSource, target: &Path, no_hooks: &Path, gh: Option<&Path>) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = Vec::new();
    let mut config = |setting: String| {
        arguments.push("-c".into());
        arguments.push(setting.into());
    };
    config("protocol.allow=never".into());
    config("protocol.https.allow=always".into());
    config("core.symlinks=false".into());
    config(format!("core.hooksPath={}", no_hooks.display()));
    config("submodule.recurse=false".into());
    config("credential.interactive=never".into());
    if let Some(gh) = gh {
        // Tried after the computer's own credential helpers; gh says nothing when not signed in.
        config(format!(
            "credential.https://github.com.helper=!\"{}\" auth git-credential",
            gh.display().to_string().replace('\\', "/")
        ));
    }
    for argument in ["clone", "--depth", "1", "--single-branch", "--no-tags", "--quiet"] {
        arguments.push(argument.into());
    }
    if let Some(branch) = &source.branch {
        arguments.push("--branch".into());
        arguments.push(branch.into());
    }
    arguments.push("--".into());
    arguments.push(source.clone_url().into());
    arguments.push(target.as_os_str().to_owned());
    arguments
}

/// A new folder name for a copy: `owner-repo-<time>-<random>`, so importing the same repository
/// again never touches the copy an earlier agent reads.
fn copy_folder_name(source: &GithubSource) -> String {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let random = uuid::Uuid::new_v4().simple().to_string();
    let short = random.get(..6).unwrap_or("copy");
    format!("{}-{}-{stamp}-{short}", source.owner, source.repo).to_ascii_lowercase()
}

/// Copies the repository into `<projects_dir>/<new folder>` and returns the project folder,
/// or why not (the partial copy is removed then).
pub async fn clone_project(source: &GithubSource, projects_dir: &Path, tools: Option<GitTools>) -> CloneOutcome {
    let Some(tools) = tools else {
        return CloneOutcome::failed(CloneFailure::GitMissing);
    };
    if let Err(error) = tokio::fs::create_dir_all(projects_dir).await {
        log::warn!("github import: could not make {}: {error}", projects_dir.display());
        return CloneOutcome::Failed { reason: CloneFailure::Other, detail: Some(error.to_string()) };
    }
    let target = projects_dir.join(copy_folder_name(source));
    let no_hooks = projects_dir.join(".no-hooks");
    let mut command = tokio::process::Command::new(&tools.git);
    crate::child_env::apply_tokio(&mut command);
    command
        .args(clone_arguments(source, &target, &no_hooks, tools.gh.as_deref()))
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(path_env) = &tools.path_env {
        command.env("PATH", path_env);
    }
    hide_console_window(&mut command);
    log::info!("github import: cloning {} (branch {:?})", source.full_name(), source.branch);
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return CloneOutcome::failed(CloneFailure::GitMissing)
        }
        Err(error) => return CloneOutcome::Failed { reason: CloneFailure::Other, detail: Some(error.to_string()) },
    };
    let output = match tokio::time::timeout(CLONE_TIMEOUT, child.wait_with_output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => {
            remove_copy(&target).await;
            return CloneOutcome::Failed { reason: CloneFailure::Other, detail: Some(error.to_string()) };
        }
        Err(_) => {
            remove_copy(&target).await;
            return CloneOutcome::failed(CloneFailure::TimedOut);
        }
    };
    if !output.status.success() {
        remove_copy(&target).await;
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = classify_git_error(&stderr);
        log::info!("github import: clone of {} failed ({reason:?})", source.full_name());
        return CloneOutcome::Failed { reason, detail: detail_of(&stderr) };
    }
    match project_folder_in(&target, source.subfolder.as_deref()) {
        Ok(folder) => CloneOutcome::Cloned { folder, repository: source.full_name(), branch: source.branch.clone() },
        Err(reason) => {
            remove_copy(&target).await;
            CloneOutcome::failed(reason)
        }
    }
}

/// The project folder inside a finished copy: the copy, or the folder the person named in it
/// (which must exist, stay inside the copy and hold a project).
fn project_folder_in(copy: &Path, subfolder: Option<&str>) -> Result<String, CloneFailure> {
    let copy_root = std::fs::canonicalize(copy).map_err(|_| CloneFailure::Other)?;
    folder_in(&copy_root, &copy_root, subfolder)
}

/// `subfolder` of `base` (or `base` itself), which must stay inside `copy_root` and hold a project.
fn folder_in(copy_root: &Path, base: &Path, subfolder: Option<&str>) -> Result<String, CloneFailure> {
    let folder = match subfolder {
        Some(subfolder) => {
            let joined = subfolder.split('/').fold(base.to_path_buf(), |path, part| path.join(part));
            match std::fs::canonicalize(&joined) {
                Ok(folder) if folder.starts_with(copy_root) && folder.is_dir() => folder,
                _ => return Err(CloneFailure::SubfolderNotFound),
            }
        }
        None => base.to_path_buf(),
    };
    if !has_project(&folder) {
        return Err(CloneFailure::NoProject);
    }
    Ok(folder.to_string_lossy().into_owned())
}

/// A new folder name for an unpacked zip: the file's name made safe, time and random part.
fn zip_folder_name(file_name: &str) -> String {
    let stem = Path::new(file_name).file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let safe: String = stem
        .chars()
        .map(
            |character| {
                if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                    character
                } else {
                    '-'
                }
            },
        )
        .take(40)
        .collect();
    let safe = safe.trim_matches('-');
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let random = uuid::Uuid::new_v4().simple().to_string();
    let short = random.get(..6).unwrap_or("copy");
    format!("{}-{stamp}-{short}", if safe.is_empty() { "project" } else { safe }).to_ascii_lowercase()
}

/// Unpacks the zip at `archive` into a new folder of `projects_dir` and returns the project
/// folder in it (see [`super::archive`]); the folder is removed again when the zip is refused or
/// holds no project. `label` is what the page shows as the source (the file's name).
pub async fn unpack_project_zip(archive: &Path, label: &str, projects_dir: &Path) -> CloneOutcome {
    if let Err(error) = tokio::fs::create_dir_all(projects_dir).await {
        log::warn!("zip import: could not make {}: {error}", projects_dir.display());
        return CloneOutcome::Failed { reason: CloneFailure::Other, detail: Some(error.to_string()) };
    }
    let target = projects_dir.join(zip_folder_name(label));
    let (from, to) = (archive.to_path_buf(), target.clone());
    let unpacked = tokio::task::spawn_blocking(move || super::archive::unpack_file(&from, &to)).await;
    finish_unpacked(unpacked.unwrap_or(Err(CloneFailure::Other)), &target, label, None, None).await
}

/// What a finished unpack gives the page (the folder is removed when it failed or holds no project).
async fn finish_unpacked(
    unpacked: Result<(), CloneFailure>,
    target: &Path,
    repository: &str,
    branch: Option<String>,
    subfolder: Option<&str>,
) -> CloneOutcome {
    let outcome = unpacked.and_then(|()| {
        let copy_root = std::fs::canonicalize(target).map_err(|_| CloneFailure::Other)?;
        let base = super::archive::content_root(&copy_root);
        folder_in(&copy_root, &base, subfolder)
    });
    match outcome {
        Ok(folder) => CloneOutcome::Cloned { folder, repository: repository.to_owned(), branch },
        Err(reason) => {
            remove_copy(target).await;
            CloneOutcome::failed(reason)
        }
    }
}

/// "From GitHub" without git (Graphrt Studio's server has none, and no GitHub sign-in): the zip
/// GitHub makes of a public repository, downloaded over https from github.com only and unpacked
/// like an uploaded zip. A private repository answers "not found", as with an address that does
/// not exist.
pub async fn download_project(
    source: &GithubSource,
    projects_dir: &Path,
    downloader: &dyn crate::plugins::download::Downloader,
) -> CloneOutcome {
    if let Err(error) = tokio::fs::create_dir_all(projects_dir).await {
        log::warn!("github import: could not make {}: {error}", projects_dir.display());
        return CloneOutcome::Failed { reason: CloneFailure::Other, detail: Some(error.to_string()) };
    }
    let url = source.archive_url();
    log::info!("github import: downloading the archive of {} (branch {:?})", source.full_name(), source.branch);
    let bytes = match downloader.fetch(&url, super::archive::MAX_ARCHIVE_BYTES, ARCHIVE_TIMEOUT, None).await {
        Ok(bytes) => bytes,
        Err(error) => return download_failure(&error, source),
    };
    unpack_repository_archive(source, bytes, projects_dir).await
}

/// Unpacks the zip of a repository (`bytes`, as GitHub makes it) into a new folder of
/// `projects_dir` and gives the project folder in it, or why not. Both ways of getting the zip
/// end here: the public download above, and Graphrt Studio's download of a private repository
/// the team connected through the Graphrt GitHub App (the server fetches it with a short-lived
/// read-only token, which never reaches this function). Nothing in the zip runs.
pub async fn unpack_repository_archive(source: &GithubSource, bytes: Vec<u8>, projects_dir: &Path) -> CloneOutcome {
    if let Err(error) = tokio::fs::create_dir_all(projects_dir).await {
        log::warn!("github import: could not make {}: {error}", projects_dir.display());
        return CloneOutcome::Failed { reason: CloneFailure::Other, detail: Some(error.to_string()) };
    }
    let target = projects_dir.join(copy_folder_name(source));
    let to = target.clone();
    let unpacked = tokio::task::spawn_blocking(move || super::archive::unpack(std::io::Cursor::new(bytes), &to)).await;
    finish_unpacked(
        unpacked.unwrap_or(Err(CloneFailure::Other)),
        &target,
        &source.full_name(),
        source.branch.clone(),
        source.subfolder.as_deref(),
    )
    .await
}

/// Whether `message` is the downloader's "larger than the limit" answer.
fn is_too_large_message(message: &str) -> bool {
    matches!(
        crate::plugins::download::too_large(super::archive::MAX_ARCHIVE_BYTES),
        crate::error::AppError::InvalidInput(known) if known == message
    )
}

/// Sorts a failed download into a [`CloneFailure`] (the repository, or the branch when one was named).
fn download_failure(error: &crate::error::AppError, source: &GithubSource) -> CloneOutcome {
    use crate::error::AppError;
    let reason = match error {
        AppError::NotFound(_) if source.branch.is_some() => CloneFailure::BranchNotFound,
        AppError::NotFound(_) => CloneFailure::NotFound,
        AppError::InvalidInput(message) if is_too_large_message(message) => CloneFailure::ArchiveTooLarge,
        AppError::Internal(message) if message.ends_with("timed out") => CloneFailure::TimedOut,
        _ => CloneFailure::Network,
    };
    log::info!("github import: download of {} failed ({reason:?}): {error}", source.full_name());
    CloneOutcome::Failed { reason, detail: Some(error.to_string().chars().take(MAX_DETAIL_CHARS).collect()) }
}

async fn remove_copy(target: &Path) {
    if tokio::fs::metadata(target).await.is_ok() {
        if let Err(error) = tokio::fs::remove_dir_all(target).await {
            log::warn!("github import: could not remove the partial copy {}: {error}", target.display());
        }
    }
}

/// No console window flashing up on Windows for the clone.
#[cfg(windows)]
pub(crate) fn hide_console_window(command: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub(crate) fn hide_console_window(_command: &mut tokio::process::Command) {}

#[cfg(test)]
#[path = "github_tests.rs"]
mod tests;
