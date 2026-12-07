//! "Push to GitHub" next to Export on an agent's Source tab: the project Export would write as a
//! zip (see [`super::built::export_files`], the one place that decides what leaves the app), put
//! in a GitHub repository. Import from GitHub reads it back.
//!
//! - **Where**: a new repository (private unless the person says otherwise) or one that exists.
//!   The destination is remembered per agent, so the next push is one click.
//! - **Never silently over something**: an empty or new repository gets the project on its
//!   default branch. A repository with content gets a new branch and a pull request by default;
//!   pushing straight to the default branch shows what changes first and needs the person's
//!   confirmation of exactly the state they were shown (a branch that moved meanwhile is refused).
//!   Files the app never pushed are never deleted.
//! - **No secrets from the person**: the token comes from the host ([`token`] on the desktop,
//!   an installation token in Graphrt Studio) and is only sent to `api.github.com`.
//!
//! All GitHub calls live in [`api`]; this module decides what to send and tells the page.

pub mod api;
/// The computer's GitHub sign-in: the desktop app only (Studio uses the team's GitHub App).
#[cfg(feature = "desktop")]
pub mod token;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sha1::{Digest as _, Sha1};

use self::api::{ApiError, Context, GithubClient, RepositoryInfo, TreeChange, TreeFiles};
use super::built::{self, ExportedProject};
use super::github::{normalize_subfolder, parse_repository};
use crate::error::AppResult;
use crate::storage::Database;

/// Agent setting key of the remembered destination.
pub const TARGET_KEY: &str = "github_push";

/// The most files one push sends (a project is a handful of files; this stops a runaway).
const MAX_FILES: usize = 500;

/// Why a push (or its preview) did not happen. The page words each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PublishFailure {
    /// This agent is one document: it has no project to push.
    NoProject,
    /// No GitHub sign-in on this computer, or the one there was refused.
    SignInNeeded,
    /// Neither `git` nor the GitHub CLI is installed, so there is no sign-in to use (desktop).
    ToolsMissing,
    InvalidName,
    InvalidRepository,
    InvalidFolder,
    /// No such repository, or the account cannot see it.
    NotFound,
    /// The account cannot write to it (or the app was not given write access).
    NoWriteAccess,
    /// A repository of that name exists already.
    NameTaken,
    /// A repository cannot be made here (an organization that forbids it, a personal account in Studio).
    CannotCreateRepository,
    /// Pushing to the default branch needs the person to confirm what was shown.
    NeedsConfirmation,
    /// The branch moved since the person looked: show the changes again.
    Changed,
    /// The default branch accepts pull requests only.
    BranchProtected,
    TooLarge,
    RateLimited,
    Network,
    Other,
}

/// Where the project goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Destination {
    /// A new repository; `owner` is the account or organization (`None`: the signed-in person).
    New {
        #[serde(default)]
        owner: Option<String>,
        name: String,
        #[serde(default = "private_by_default")]
        private: bool,
    },
    /// A repository that exists: `owner/repo` or a github.com address.
    Existing { repository: String },
}

const fn private_by_default() -> bool {
    true
}

/// How the project reaches a repository that has content.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// A new branch and a pull request: nothing changes until someone merges it.
    #[default]
    PullRequest,
    /// A commit on the default branch (the person confirmed the changes shown).
    DefaultBranch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
    pub destination: Destination,
    /// A folder of the repository to put the project in (empty: the top).
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub mode: Mode,
    /// The commit the person saw as the default branch's head, sent back to confirm a push to it.
    #[serde(default)]
    pub confirmed_base: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Added,
    Changed,
    Removed,
}

impl PublishRequest {
    /// The account or organization the destination belongs to, for a host that holds one
    /// connection per account (Graphrt Studio's GitHub App installations). `None` for a
    /// destination that does not say (a new repository of "the signed-in person").
    pub fn target_owner(&self) -> Option<String> {
        match &self.destination {
            Destination::Existing { repository } => parse_repository(repository).ok().map(|source| source.owner),
            Destination::New { owner, .. } => {
                owner.as_deref().map(str::trim).filter(|owner| !owner.is_empty()).map(str::to_owned)
            }
        }
    }

    /// The repository of an existing destination (`name` only), to limit a token to it.
    pub fn target_repository(&self) -> Option<String> {
        match &self.destination {
            Destination::Existing { repository } => parse_repository(repository).ok().map(|source| source.repo),
            Destination::New { .. } => None,
        }
    }

    /// Whether the push makes a repository (the token then needs the permission to).
    pub fn makes_repository(&self) -> bool {
        matches!(self.destination, Destination::New { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlannedChange {
    /// Relative to the project (the folder in the repository is not part of it).
    pub path: String,
    pub change: Change,
}

/// What a push would do; nothing is written to GitHub to make it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Preview {
    #[serde(rename_all = "camelCase")]
    Ready {
        /// "owner/repo" (for a new repository, the one that would be made).
        repository: String,
        /// Nothing exists there yet: a new repository, or an empty one.
        fresh: bool,
        private: bool,
        default_branch: Option<String>,
        folder: Option<String>,
        changes: Vec<PlannedChange>,
        unchanged: usize,
        /// Files of the repository (in that folder) the push leaves alone.
        others_kept: usize,
        /// The default branch's head as seen now; send it back as `confirmedBase`.
        base: Option<String>,
    },
    Failed {
        reason: PublishFailure,
        detail: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    #[serde(rename_all = "camelCase")]
    Pushed {
        repository: String,
        branch: String,
        commit_url: String,
        pull_request_url: Option<String>,
        /// What to type into Import > From GitHub to get the project back.
        import_address: String,
        created_repository: bool,
        changed: usize,
    },
    /// The repository already holds exactly this project.
    #[serde(rename_all = "camelCase")]
    NothingToPush {
        repository: String,
        import_address: String,
    },
    Failed {
        reason: PublishFailure,
        detail: Option<String>,
    },
}

/// A push that stopped: why, and GitHub's own words when it gave any.
type Refusal = (PublishFailure, Option<String>);

/// The destination of the last push of an agent, for the next one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RememberedTarget {
    /// "owner/repo".
    pub repository: String,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub private: bool,
    /// The paths (relative to the project) the app pushed last, so a file the project no longer
    /// has can be removed and a file that is not the app's never is.
    #[serde(default)]
    pub pushed: Vec<String>,
    pub pushed_at: String,
}

/// The remembered destination of `agent_id`, if it was pushed before.
///
/// # Errors
/// Storage errors.
pub fn remembered(db: &Database, agent_id: &str) -> AppResult<Option<RememberedTarget>> {
    let Some(value) = db.get_agent_setting(agent_id, TARGET_KEY)? else { return Ok(None) };
    Ok(serde_json::from_value(value).ok())
}

fn remember(db: &Database, agent_id: &str, target: &RememberedTarget) -> AppResult<()> {
    db.set_agent_setting(agent_id, TARGET_KEY, &serde_json::to_value(target)?)
}

/// An account a new repository may be made under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Owner {
    pub login: String,
    /// The person's own account (the others are organizations).
    pub personal: bool,
    /// A repository can be made under it (false: pick an existing one instead).
    pub can_create: bool,
}

/// What the wizard's first screen needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// There is a GitHub connection to push with.
    pub available: bool,
    /// Why not, when it is not.
    pub problem: Option<PublishFailure>,
    pub account: Option<String>,
    pub owners: Vec<Owner>,
    pub remembered: Option<RememberedTarget>,
    /// Graphrt Studio: where the team connects GitHub (or approves the permission to write).
    pub connect_url: Option<String>,
    /// The signed-in person may use `connect_url` (an owner of the team).
    pub can_connect: bool,
}

impl Status {
    /// The status when there is no usable connection.
    pub fn unavailable(problem: PublishFailure, remembered: Option<RememberedTarget>) -> Self {
        Self {
            available: false,
            problem: Some(problem),
            account: None,
            owners: Vec::new(),
            remembered,
            connect_url: None,
            can_connect: false,
        }
    }
}

/// Status for a signed-in person: their account and organizations may all get a new repository.
pub async fn person_status(client: &GithubClient, db: &Database, agent_id: &str) -> AppResult<Status> {
    let remembered = remembered(db, agent_id)?;
    let account = match client.account().await {
        Ok(account) => account,
        Err(error) => return Ok(Status::unavailable(error.failure(Context::Read), remembered)),
    };
    let organizations = client.organizations().await.unwrap_or_default();
    let owners = account
        .iter()
        .map(|login| Owner { login: login.clone(), personal: true, can_create: true })
        .chain(organizations.into_iter().map(|login| Owner { login, personal: false, can_create: true }))
        .collect();
    Ok(Status { available: true, problem: None, account, owners, remembered, connect_url: None, can_connect: false })
}

/// The repositories to pick from, or why there are none to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Repositories {
    pub repositories: Vec<RepositoryInfo>,
    pub problem: Option<PublishFailure>,
}

/// The repositories the token can push to, for the "existing repository" list.
pub async fn repositories(client: &GithubClient) -> Repositories {
    match client.repositories().await {
        Ok(repositories) => Repositories { repositories, problem: None },
        Err(error) => Repositories { repositories: Vec::new(), problem: Some(error.failure(Context::Read)) },
    }
}

/// The git blob id of `text`: what GitHub's tree lists for a file with exactly this content.
pub fn git_blob_sha(text: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(format!("blob {}\0", text.len()).as_bytes());
    hasher.update(text.as_bytes());
    hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What a push changes in one folder of a repository. Pure.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Diff {
    pub changes: Vec<PlannedChange>,
    pub unchanged: usize,
    pub others_kept: usize,
}

fn in_repository(folder: Option<&str>, path: &str) -> String {
    folder.map_or_else(|| path.to_owned(), |folder| format!("{folder}/{path}"))
}

/// Compares the project's files with the repository's tree. A file is removed only when the app
/// pushed it before (`previously_pushed`) and the project no longer has it.
pub fn diff(
    files: &BTreeMap<String, String>,
    folder: Option<&str>,
    remote: &TreeFiles,
    previously_pushed: &BTreeSet<String>,
) -> Diff {
    let mut result = Diff::default();
    for (path, text) in files {
        match remote.get(&in_repository(folder, path)) {
            None => result.changes.push(PlannedChange { path: path.clone(), change: Change::Added }),
            Some(blob) if *blob == git_blob_sha(text) => result.unchanged += 1,
            Some(_) => result.changes.push(PlannedChange { path: path.clone(), change: Change::Changed }),
        }
    }
    let prefix = folder.map(|folder| format!("{folder}/"));
    for remote_path in remote.keys() {
        let relative = match &prefix {
            Some(prefix) => match remote_path.strip_prefix(prefix.as_str()) {
                Some(relative) => relative,
                None => continue,
            },
            None => remote_path.as_str(),
        };
        if files.contains_key(relative) {
            continue;
        }
        if previously_pushed.contains(relative) {
            result.changes.push(PlannedChange { path: relative.to_owned(), change: Change::Removed });
        } else {
            result.others_kept += 1;
        }
    }
    result.changes.sort_by(|left, right| left.path.cmp(&right.path));
    result
}

/// A valid GitHub account or organization name.
fn is_account_name(name: &str) -> bool {
    parse_repository(&format!("{name}/x")).is_ok() && !name.contains(['/', '.', '_'])
}

fn is_new_repository_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && parse_repository(&format!("x/{name}")).is_ok()
}

/// A destination checked and split: `(owner, repo)`.
struct Place {
    owner: String,
    repo: String,
    /// Made by this push.
    new: bool,
    private: bool,
    /// For a new repository: the account to make it under, `None` for the signed-in person.
    organization: Option<String>,
}

fn project_of(db: &Database, agent_id: &str) -> Result<ExportedProject, PublishFailure> {
    built::export_files(db, agent_id).map_err(|error| {
        log::info!("push to GitHub: no project: {error}");
        PublishFailure::NoProject
    })
}

fn failed_preview(reason: PublishFailure, detail: Option<String>) -> Preview {
    Preview::Failed { reason, detail }
}

fn detail_of(error: &ApiError) -> Option<String> {
    (!error.message.is_empty()).then(|| error.message.chars().take(300).collect())
}

/// Reads the page's destination and folder.
fn read_place(request: &PublishRequest, account: Option<&str>) -> Result<(Place, Option<String>), PublishFailure> {
    let folder = normalize_subfolder(&request.folder).map_err(|_| PublishFailure::InvalidFolder)?;
    let place = match &request.destination {
        Destination::Existing { repository } => {
            let source = parse_repository(repository).map_err(|_| PublishFailure::InvalidRepository)?;
            Place { owner: source.owner, repo: source.repo, new: false, private: true, organization: None }
        }
        Destination::New { owner, name, private } => {
            let name = name.trim();
            if !is_new_repository_name(name) {
                return Err(PublishFailure::InvalidName);
            }
            let owner = owner.as_deref().map(str::trim).filter(|owner| !owner.is_empty());
            if let Some(owner) = owner {
                if !is_account_name(owner) {
                    return Err(PublishFailure::InvalidName);
                }
            }
            let personal = owner.is_none_or(|owner| account.is_some_and(|account| account.eq_ignore_ascii_case(owner)));
            let login =
                owner.map(str::to_owned).or_else(|| account.map(str::to_owned)).ok_or(PublishFailure::SignInNeeded)?;
            Place {
                owner: login.clone(),
                repo: name.to_owned(),
                new: true,
                private: *private,
                organization: (!personal).then_some(login),
            }
        }
    };
    Ok((place, folder))
}

/// What pushing `agent_id` as `request` would do. Reads GitHub, writes nothing.
pub async fn preview(client: &GithubClient, db: &Database, agent_id: &str, request: &PublishRequest) -> Preview {
    let project = match project_of(db, agent_id) {
        Ok(project) => project,
        Err(reason) => return failed_preview(reason, None),
    };
    if project.files.len() > MAX_FILES {
        return failed_preview(PublishFailure::TooLarge, None);
    }
    let account = match client.account().await {
        Ok(account) => account,
        Err(error) => return failed_preview(error.failure(Context::Read), detail_of(&error)),
    };
    let (place, folder) = match read_place(request, account.as_deref()) {
        Ok(read) => read,
        Err(reason) => return failed_preview(reason, None),
    };
    let repository = format!("{}/{}", place.owner, place.repo);
    if place.new {
        let changes =
            project.files.keys().map(|path| PlannedChange { path: path.clone(), change: Change::Added }).collect();
        return Preview::Ready {
            repository,
            fresh: true,
            private: place.private,
            default_branch: None,
            folder,
            changes,
            unchanged: 0,
            others_kept: 0,
            base: None,
        };
    }
    let state = match read_state(client, &place).await {
        Ok(state) => state,
        Err(error) => return failed_preview(error.failure(Context::Read), detail_of(&error)),
    };
    let previous = previously_pushed(db, agent_id, &repository, folder.as_deref());
    let diff = diff(&project.files, folder.as_deref(), &state.files, &previous);
    Preview::Ready {
        repository,
        fresh: state.head.is_none(),
        private: state.info.private,
        default_branch: Some(state.info.default_branch.clone()),
        folder,
        changes: diff.changes,
        unchanged: diff.unchanged,
        others_kept: diff.others_kept,
        base: state.head,
    }
}

/// The paths the app pushed to this very destination before.
fn previously_pushed(db: &Database, agent_id: &str, repository: &str, folder: Option<&str>) -> BTreeSet<String> {
    match remembered(db, agent_id) {
        Ok(Some(target))
            if target.repository.eq_ignore_ascii_case(repository) && target.folder.as_deref() == folder =>
        {
            target.pushed.into_iter().collect()
        }
        _ => BTreeSet::new(),
    }
}

/// An existing repository as it is now.
struct RepositoryState {
    info: RepositoryInfo,
    /// The default branch's head, `None` for an empty repository.
    head: Option<String>,
    tree: Option<String>,
    files: TreeFiles,
}

async fn read_state(client: &GithubClient, place: &Place) -> Result<RepositoryState, ApiError> {
    let info = client.repository(&place.owner, &place.repo).await?;
    let head = client.branch_head(&place.owner, &place.repo, &info.default_branch).await?;
    let (tree, files) = match &head {
        Some(head) => {
            let tree = client.commit_tree(&place.owner, &place.repo, head).await?;
            let files = client.tree_files(&place.owner, &place.repo, &tree).await?;
            (Some(tree), files)
        }
        None => (None, TreeFiles::new()),
    };
    Ok(RepositoryState { info, head, tree, files })
}

fn import_address(repository: &str, branch: &str, folder: Option<&str>) -> String {
    match folder {
        Some(folder) if !branch.contains('/') => format!("https://github.com/{repository}/tree/{branch}/{folder}"),
        _ => format!("https://github.com/{repository}"),
    }
}

fn branch_name_for(project_folder: &str) -> String {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    format!("graphrt-{project_folder}-{stamp}")
}

fn pull_request_body(changes: &[PlannedChange]) -> String {
    let mut body = String::from("Pushed from Graphrt. Review the changes, then merge when they look right.\n\n");
    for planned in changes {
        let word = match planned.change {
            Change::Added => "added",
            Change::Changed => "changed",
            Change::Removed => "removed",
        };
        body.push_str(&format!("- `{}` ({word})\n", planned.path));
    }
    body
}

/// Puts the project in the repository as `request` says, and remembers the destination.
/// Nothing is written before the checks pass; a branch that moved since the person looked
/// ([`PublishRequest::confirmed_base`]) is refused instead of overwritten.
pub async fn run(client: &GithubClient, db: &Database, agent_id: &str, request: &PublishRequest) -> Outcome {
    match run_checked(client, db, agent_id, request).await {
        Ok(outcome) => outcome,
        Err((reason, detail)) => Outcome::Failed { reason, detail },
    }
}

async fn run_checked(
    client: &GithubClient,
    db: &Database,
    agent_id: &str,
    request: &PublishRequest,
) -> Result<Outcome, Refusal> {
    let fail = |error: ApiError, context: Context| -> Refusal { (error.failure(context), detail_of(&error)) };
    let project = project_of(db, agent_id).map_err(|reason| (reason, None))?;
    if project.files.len() > MAX_FILES {
        return Err((PublishFailure::TooLarge, None));
    }
    let agent_name = db.get_agent(agent_id).map(|agent| agent.name).map_err(|_| (PublishFailure::NoProject, None))?;
    let account = client.account().await.map_err(|error| fail(error, Context::Read))?;
    let (place, folder) = read_place(request, account.as_deref()).map_err(|reason| (reason, None))?;
    let repository = format!("{}/{}", place.owner, place.repo);

    if place.new {
        client
            .create_repository(place.organization.as_deref(), &place.repo, place.private, "")
            .await
            .map_err(|error| fail(error, Context::CreateRepository))?;
        log::info!("push to GitHub: made {repository}");
    }
    let mut state = read_state(client, &place).await.map_err(|error| fail(error, Context::Read))?;
    if !state.info.can_push {
        return Err((PublishFailure::NoWriteAccess, None));
    }
    let default_branch = state.info.default_branch.clone();
    let fresh = state.head.is_none();
    if fresh {
        // Git's own calls refuse an empty repository: the first file goes through the contents call.
        let (seed_path, seed_text) = project
            .files
            .get_key_value("README.md")
            .or_else(|| project.files.iter().next())
            .ok_or((PublishFailure::NoProject, None))?;
        let seed_path = in_repository(folder.as_deref(), seed_path);
        let message = format!("Add {agent_name} from Graphrt");
        client
            .seed_empty_repository(&place.owner, &place.repo, &seed_path, seed_text, &message)
            .await
            .map_err(|error| fail(error, Context::Write))?;
        state = read_state(client, &place).await.map_err(|error| fail(error, Context::Read))?;
    }
    let head = state.head.clone().ok_or((PublishFailure::Other, None))?;
    let tree = state.tree.clone().ok_or((PublishFailure::Other, None))?;

    let previous = previously_pushed(db, agent_id, &repository, folder.as_deref());
    let planned = diff(&project.files, folder.as_deref(), &state.files, &previous);
    let mode = if fresh || place.new { Mode::DefaultBranch } else { request.mode };
    if mode == Mode::DefaultBranch && !fresh && !place.new {
        match request.confirmed_base.as_deref() {
            None => return Err((PublishFailure::NeedsConfirmation, None)),
            Some(base) if base != head => return Err((PublishFailure::Changed, None)),
            Some(_) => {}
        }
    }
    let pushed: Vec<String> = project.files.keys().cloned().collect();
    let remember_target = |db: &Database| {
        let target = RememberedTarget {
            repository: repository.clone(),
            folder: folder.clone(),
            private: state.info.private,
            pushed: pushed.clone(),
            pushed_at: chrono::Utc::now().to_rfc3339(),
        };
        if let Err(error) = remember(db, agent_id, &target) {
            log::warn!("push to GitHub: could not remember the destination: {error}");
        }
    };
    if planned.changes.is_empty() {
        remember_target(db);
        return Ok(Outcome::NothingToPush {
            import_address: import_address(&repository, &default_branch, folder.as_deref()),
            repository,
        });
    }

    let mut tree_changes: Vec<TreeChange> = Vec::new();
    for planned_change in &planned.changes {
        let path = in_repository(folder.as_deref(), &planned_change.path);
        match planned_change.change {
            Change::Removed => tree_changes.push((path, None)),
            Change::Added | Change::Changed => {
                let Some(text) = project.files.get(&planned_change.path) else { continue };
                let blob = client
                    .create_blob(&place.owner, &place.repo, text)
                    .await
                    .map_err(|error| fail(error, Context::Write))?;
                tree_changes.push((path, Some(blob)));
            }
        }
    }
    let new_tree = client
        .create_tree(&place.owner, &place.repo, Some(&tree), &tree_changes)
        .await
        .map_err(|error| fail(error, Context::Write))?;
    let verb = if state.files.is_empty() || planned.changes.iter().all(|change| change.change == Change::Added) {
        "Add"
    } else {
        "Update"
    };
    let message = format!("{verb} {agent_name} from Graphrt");
    let (commit, commit_url) = client
        .create_commit(&place.owner, &place.repo, &message, &new_tree, Some(&head))
        .await
        .map_err(|error| fail(error, Context::Write))?;

    let (branch, pull_request_url) = match mode {
        Mode::DefaultBranch => {
            client
                .fast_forward(&place.owner, &place.repo, &default_branch, &commit)
                .await
                .map_err(|error| protected_or(&error, fail(error.clone(), Context::Write)))?;
            (default_branch.clone(), None)
        }
        Mode::PullRequest => {
            let branch = branch_name_for(&project.folder_name);
            client
                .create_branch(&place.owner, &place.repo, &branch, &commit)
                .await
                .map_err(|error| fail(error, Context::Write))?;
            let url = client
                .open_pull_request(
                    &place.owner,
                    &place.repo,
                    &branch,
                    &default_branch,
                    &message,
                    &pull_request_body(&planned.changes),
                )
                .await
                .map_err(|error| fail(error, Context::Write))?;
            (branch, Some(url))
        }
    };
    log::info!("push to GitHub: {} files to {repository} ({branch})", planned.changes.len());
    remember_target(db);
    Ok(Outcome::Pushed {
        import_address: import_address(&repository, &branch, folder.as_deref()),
        repository,
        branch,
        commit_url,
        pull_request_url,
        created_repository: place.new,
        changed: planned.changes.len(),
    })
}

/// A refused move of the default branch: say "protected" when GitHub did.
fn protected_or(error: &ApiError, otherwise: Refusal) -> Refusal {
    if error.message.to_ascii_lowercase().contains("protected")
        || error.message.to_ascii_lowercase().contains("required")
    {
        return (PublishFailure::BranchProtected, None);
    }
    otherwise
}
