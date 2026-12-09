//! The few GitHub REST calls Push to GitHub needs, behind one small client. The token is given
//! to [`GithubClient::new`] by the host (the computer's own sign-in on the desktop, a one-hour
//! installation token in Graphrt Studio) and is only ever sent to `api.github.com`; it is never
//! logged, stored or returned.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value as Json};

use super::PublishFailure;

const API_BASE: &str = "https://api.github.com";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// Pages of 100 repositories read for the "pick a repository" list.
const MAX_REPOSITORY_PAGES: u32 = 5;

/// Which repositories "pick a repository" lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listing {
    /// The signed-in person's own and shared repositories (a person's token).
    SignedInUser,
    /// The repositories one GitHub App installation can reach (an installation token).
    Installation,
}

/// A GitHub answer that was not a success.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    /// `0` when GitHub could not be reached at all.
    pub status: u16,
    /// GitHub's own message (never holds the token).
    pub message: String,
}

impl ApiError {
    fn network(message: impl Into<String>) -> Self {
        Self { status: 0, message: message.into() }
    }

    /// The failure the page words for this answer; `context` says what the call was about.
    pub fn failure(&self, context: Context) -> PublishFailure {
        let message = self.message.to_ascii_lowercase();
        match (self.status, context) {
            (0, _) => PublishFailure::Network,
            (401, _) => PublishFailure::SignInNeeded,
            (403 | 429, _) if message.contains("rate limit") => PublishFailure::RateLimited,
            (403, Context::Write) => PublishFailure::NoWriteAccess,
            (404, Context::Write) => PublishFailure::NoWriteAccess,
            (404, Context::Read) => PublishFailure::NotFound,
            (422, Context::CreateRepository) => PublishFailure::NameTaken,
            (403, Context::CreateRepository) => PublishFailure::CannotCreateRepository,
            (404, Context::CreateRepository) => PublishFailure::CannotCreateRepository,
            (409 | 422, Context::Write)
                if message.contains("not a fast forward") || message.contains("update is not") =>
            {
                PublishFailure::Changed
            }
            _ => PublishFailure::Other,
        }
    }
}

/// What a call was for, so a 404 or 403 is worded right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    Read,
    Write,
    CreateRepository,
}

/// A repository as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryInfo {
    /// "owner/repo".
    pub full_name: String,
    pub private: bool,
    pub default_branch: String,
    /// The token may push to it.
    pub can_push: bool,
}

#[derive(Debug, Deserialize)]
struct RawRepository {
    full_name: String,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    permissions: Option<RawPermissions>,
}

#[derive(Debug, Deserialize)]
struct RawPermissions {
    #[serde(default)]
    push: bool,
    #[serde(default)]
    pull: bool,
    #[serde(default)]
    triage: bool,
    #[serde(default)]
    maintain: bool,
    #[serde(default)]
    admin: bool,
}

impl RawPermissions {
    /// Whether the token may push. A person's token reports what they hold (at least `pull` for a repository they can
    /// read). An installation token's answer has every flag false, even for the repository it just wrote to
    /// (found on the first live Studio push, 2026-12-09), so all false means "not reported": the write call itself then
    /// says yes or no.
    fn may_push(&self) -> bool {
        self.push || !(self.pull || self.triage || self.maintain || self.admin)
    }
}

impl From<RawRepository> for RepositoryInfo {
    fn from(raw: RawRepository) -> Self {
        Self {
            full_name: raw.full_name,
            private: raw.private,
            default_branch: raw.default_branch.unwrap_or_else(|| "main".to_owned()),
            // An installation token's answer has no `permissions`, or all false: it only sees repositories the App was given.
            can_push: raw.permissions.is_none_or(|permissions| permissions.may_push()),
        }
    }
}

/// One entry of a commit's file tree.
pub type TreeFiles = BTreeMap<String, String>;

/// A change to a tree: a file's new blob, or `None` to delete it.
pub type TreeChange = (String, Option<String>);

pub struct GithubClient {
    http: reqwest::Client,
    base: String,
    token: Arc<str>,
    listing: Listing,
}

impl std::fmt::Debug for GithubClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("GithubClient").field("base", &self.base).finish_non_exhaustive()
    }
}

impl GithubClient {
    /// A client for `api.github.com` with `token` (a person's token or an installation token).
    ///
    /// # Errors
    /// `Internal` when the HTTP client cannot be built.
    pub fn new(token: String, listing: Listing) -> crate::error::AppResult<Self> {
        Self::build(API_BASE.to_owned(), token, listing, true)
    }

    /// A client for another GitHub API address: GitHub Enterprise, or the local stand-in of
    /// GitHub the Studio server's tests run. `http://` is accepted only for a loopback address.
    ///
    /// # Errors
    /// `Internal` when the HTTP client cannot be built.
    pub fn with_base(base: &str, token: String, listing: Listing) -> crate::error::AppResult<Self> {
        let loopback =
            ["http://127.0.0.1", "http://localhost", "http://[::1]"].iter().any(|prefix| base.starts_with(prefix));
        Self::build(base.trim_end_matches('/').to_owned(), token, listing, !loopback)
    }

    /// A client for a local stand-in of GitHub (tests only).
    #[cfg(test)]
    pub fn for_test(base: &str, token: &str) -> Self {
        Self::with_base(base, token.to_owned(), Listing::SignedInUser).expect("a test client")
    }

    fn build(base: String, token: String, listing: Listing, https_only: bool) -> crate::error::AppResult<Self> {
        crate::plugins::download::install_crypto_provider();
        let http = reqwest::Client::builder()
            .https_only(https_only)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .user_agent(concat!("graphrt-desktop/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| crate::error::AppError::Internal(format!("could not build the GitHub client: {error}")))?;
        Ok(Self { http, base, token: token.into(), listing })
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Json>) -> Result<Json, ApiError> {
        let mut request = self
            .http
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(&*self.token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.map_err(|error| ApiError::network(error.without_url().to_string()))?;
        let status = response.status();
        let bytes = response.bytes().await.map_err(|error| ApiError::network(error.without_url().to_string()))?;
        let parsed: Json = serde_json::from_slice(&bytes).unwrap_or(Json::Null);
        if status.is_success() {
            return Ok(parsed);
        }
        let message = parsed.get("message").and_then(Json::as_str).unwrap_or("").to_owned();
        Err(ApiError { status: status.as_u16(), message })
    }

    /// The login of the signed-in account (`None` for an installation token, which has no user).
    pub async fn account(&self) -> Result<Option<String>, ApiError> {
        if self.listing == Listing::Installation {
            return Ok(None);
        }
        let user = self.call(reqwest::Method::GET, "/user", None).await?;
        Ok(user.get("login").and_then(Json::as_str).map(str::to_owned))
    }

    /// The organizations the signed-in person belongs to (where a new repository may be made).
    pub async fn organizations(&self) -> Result<Vec<String>, ApiError> {
        if self.listing == Listing::Installation {
            return Ok(Vec::new());
        }
        let orgs = self.call(reqwest::Method::GET, "/user/orgs?per_page=100", None).await?;
        Ok(orgs
            .as_array()
            .map(|list| {
                list.iter().filter_map(|org| org.get("login").and_then(Json::as_str).map(str::to_owned)).collect()
            })
            .unwrap_or_default())
    }

    /// The repositories the token can push to, newest activity first (at most 500).
    pub async fn repositories(&self) -> Result<Vec<RepositoryInfo>, ApiError> {
        let mut found = Vec::new();
        for page in 1..=MAX_REPOSITORY_PAGES {
            let path = match self.listing {
                Listing::SignedInUser => format!(
                    "/user/repos?per_page=100&page={page}&sort=pushed&affiliation=owner,collaborator,organization_member"
                ),
                Listing::Installation => format!("/installation/repositories?per_page=100&page={page}"),
            };
            let answer = self.call(reqwest::Method::GET, &path, None).await?;
            let list = match self.listing {
                Listing::SignedInUser => answer,
                Listing::Installation => answer.get("repositories").cloned().unwrap_or(Json::Null),
            };
            let raw: Vec<RawRepository> = serde_json::from_value(list).unwrap_or_default();
            let count = raw.len();
            found.extend(raw.into_iter().map(RepositoryInfo::from).filter(|repository| repository.can_push));
            if count < 100 {
                break;
            }
        }
        Ok(found)
    }

    pub async fn repository(&self, owner: &str, repo: &str) -> Result<RepositoryInfo, ApiError> {
        let answer = self.call(reqwest::Method::GET, &format!("/repos/{owner}/{repo}"), None).await?;
        let raw: RawRepository =
            serde_json::from_value(answer).map_err(|error| ApiError::network(error.to_string()))?;
        Ok(raw.into())
    }

    /// Makes an empty repository for the signed-in person (`owner` is `None`) or in an organization.
    pub async fn create_repository(
        &self,
        owner: Option<&str>,
        name: &str,
        private: bool,
        description: &str,
    ) -> Result<RepositoryInfo, ApiError> {
        let path = owner.map_or_else(|| "/user/repos".to_owned(), |owner| format!("/orgs/{owner}/repos"));
        let body = json!({ "name": name, "private": private, "description": description, "auto_init": false });
        let answer = self.call(reqwest::Method::POST, &path, Some(body)).await?;
        let raw: RawRepository =
            serde_json::from_value(answer).map_err(|error| ApiError::network(error.to_string()))?;
        Ok(raw.into())
    }

    /// The commit a branch points at, `None` when the branch (or, for an empty repository, every
    /// branch) does not exist.
    pub async fn branch_head(&self, owner: &str, repo: &str, branch: &str) -> Result<Option<String>, ApiError> {
        match self.call(reqwest::Method::GET, &format!("/repos/{owner}/{repo}/git/ref/heads/{branch}"), None).await {
            Ok(answer) => Ok(answer.pointer("/object/sha").and_then(Json::as_str).map(str::to_owned)),
            Err(error) if error.status == 404 || error.status == 409 => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub async fn commit_tree(&self, owner: &str, repo: &str, commit: &str) -> Result<String, ApiError> {
        let answer =
            self.call(reqwest::Method::GET, &format!("/repos/{owner}/{repo}/git/commits/{commit}"), None).await?;
        answer
            .pointer("/tree/sha")
            .and_then(Json::as_str)
            .map(str::to_owned)
            .ok_or_else(|| ApiError::network("GitHub's answer has no tree"))
    }

    /// Every file of a tree: path to blob id. A tree GitHub cut short is an error (a repository
    /// too large to compare is not pushed to blindly).
    pub async fn tree_files(&self, owner: &str, repo: &str, tree: &str) -> Result<TreeFiles, ApiError> {
        let answer = self
            .call(reqwest::Method::GET, &format!("/repos/{owner}/{repo}/git/trees/{tree}?recursive=1"), None)
            .await?;
        if answer.get("truncated").and_then(Json::as_bool).unwrap_or(false) {
            return Err(ApiError { status: 413, message: "the repository has too many files to compare".into() });
        }
        let mut files = TreeFiles::new();
        for entry in answer.get("tree").and_then(Json::as_array).into_iter().flatten() {
            if entry.get("type").and_then(Json::as_str) != Some("blob") {
                continue;
            }
            if let (Some(path), Some(sha)) =
                (entry.get("path").and_then(Json::as_str), entry.get("sha").and_then(Json::as_str))
            {
                files.insert(path.to_owned(), sha.to_owned());
            }
        }
        Ok(files)
    }

    pub async fn create_blob(&self, owner: &str, repo: &str, text: &str) -> Result<String, ApiError> {
        let body = json!({ "content": text, "encoding": "utf-8" });
        let answer = self.call(reqwest::Method::POST, &format!("/repos/{owner}/{repo}/git/blobs"), Some(body)).await?;
        answer.get("sha").and_then(Json::as_str).map(str::to_owned).ok_or_else(|| ApiError::network("no blob id"))
    }

    pub async fn create_tree(
        &self,
        owner: &str,
        repo: &str,
        base_tree: Option<&str>,
        changes: &[TreeChange],
    ) -> Result<String, ApiError> {
        let entries: Vec<Json> = changes
            .iter()
            .map(|(path, blob)| json!({ "path": path, "mode": "100644", "type": "blob", "sha": blob }))
            .collect();
        let mut body = json!({ "tree": entries });
        if let (Some(base), Some(map)) = (base_tree, body.as_object_mut()) {
            map.insert("base_tree".into(), json!(base));
        }
        let answer = self.call(reqwest::Method::POST, &format!("/repos/{owner}/{repo}/git/trees"), Some(body)).await?;
        answer.get("sha").and_then(Json::as_str).map(str::to_owned).ok_or_else(|| ApiError::network("no tree id"))
    }

    /// Returns the commit's id and its page on GitHub.
    pub async fn create_commit(
        &self,
        owner: &str,
        repo: &str,
        message: &str,
        tree: &str,
        parent: Option<&str>,
    ) -> Result<(String, String), ApiError> {
        let parents: Vec<&str> = parent.into_iter().collect();
        let body = json!({ "message": message, "tree": tree, "parents": parents });
        let answer =
            self.call(reqwest::Method::POST, &format!("/repos/{owner}/{repo}/git/commits"), Some(body)).await?;
        let sha = answer.get("sha").and_then(Json::as_str).ok_or_else(|| ApiError::network("no commit id"))?.to_owned();
        let url = format!("https://github.com/{owner}/{repo}/commit/{sha}");
        Ok((sha, url))
    }

    /// Moves a branch forward to `commit`; GitHub refuses when that is not a fast-forward.
    pub async fn fast_forward(&self, owner: &str, repo: &str, branch: &str, commit: &str) -> Result<(), ApiError> {
        let body = json!({ "sha": commit, "force": false });
        self.call(reqwest::Method::PATCH, &format!("/repos/{owner}/{repo}/git/refs/heads/{branch}"), Some(body))
            .await?;
        Ok(())
    }

    pub async fn create_branch(&self, owner: &str, repo: &str, branch: &str, commit: &str) -> Result<(), ApiError> {
        let body = json!({ "ref": format!("refs/heads/{branch}"), "sha": commit });
        self.call(reqwest::Method::POST, &format!("/repos/{owner}/{repo}/git/refs"), Some(body)).await?;
        Ok(())
    }

    /// Opens a pull request and returns its page.
    pub async fn open_pull_request(
        &self,
        owner: &str,
        repo: &str,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
    ) -> Result<String, ApiError> {
        let payload = json!({ "title": title, "head": head, "base": base, "body": body });
        let answer = self.call(reqwest::Method::POST, &format!("/repos/{owner}/{repo}/pulls"), Some(payload)).await?;
        answer
            .get("html_url")
            .and_then(Json::as_str)
            .map(str::to_owned)
            .ok_or_else(|| ApiError::network("no pull request page"))
    }

    /// Makes the first commit of an empty repository (the Git data calls refuse an empty one) by
    /// writing one file through the contents call; returns the commit id and the branch it made.
    pub async fn seed_empty_repository(
        &self,
        owner: &str,
        repo: &str,
        path: &str,
        text: &str,
        message: &str,
    ) -> Result<String, ApiError> {
        use base64::Engine as _;
        let body = json!({
            "message": message,
            "content": base64::engine::general_purpose::STANDARD.encode(text.as_bytes()),
        });
        let answer =
            self.call(reqwest::Method::PUT, &format!("/repos/{owner}/{repo}/contents/{path}"), Some(body)).await?;
        answer
            .pointer("/commit/sha")
            .and_then(Json::as_str)
            .map(str::to_owned)
            .ok_or_else(|| ApiError::network("no commit id"))
    }
}

#[cfg(test)]
mod permission_tests {
    use super::*;

    fn can_push(permissions: Json) -> bool {
        let raw: RawRepository =
            serde_json::from_value(json!({ "full_name": "acme/shop", "permissions": permissions })).unwrap();
        RepositoryInfo::from(raw).can_push
    }

    /// A person's token says what they hold; an installation token says nothing (every flag false), and then the
    /// write call decides.
    #[test]
    fn only_a_reported_read_only_permission_blocks_a_push() {
        assert!(can_push(json!({ "admin": false, "maintain": false, "push": true, "triage": true, "pull": true })));
        assert!(!can_push(json!({ "admin": false, "maintain": false, "push": false, "triage": false, "pull": true })));
        assert!(!can_push(json!({ "admin": false, "maintain": false, "push": false, "triage": true, "pull": true })));
        // An installation token: all false, or no field at all.
        assert!(can_push(json!({ "admin": false, "maintain": false, "push": false, "triage": false, "pull": false })));
        let raw: RawRepository = serde_json::from_value(json!({ "full_name": "acme/shop" })).unwrap();
        assert!(RepositoryInfo::from(raw).can_push);
    }
}
