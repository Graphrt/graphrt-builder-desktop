//! Push to GitHub against a stateful stand-in of GitHub's REST API (no network, no model).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value as Json};

use super::api::GithubClient;
use super::*;
use crate::conversations::channels::fake_http::{FakeRequest, FakeResponse, FakeServer};
use crate::storage::models::{AgentKind, NewAgent};

const TOKEN: &str = "ghs_test_token_value";

// ---- the made-up GitHub ----------------------------------------------------------------

#[derive(Default, Clone)]
struct Repo {
    private: bool,
    default_branch: String,
    can_push: bool,
    blobs: HashMap<String, String>,
    trees: HashMap<String, BTreeMap<String, String>>,
    /// commit -> (tree, parents)
    commits: HashMap<String, (String, Vec<String>)>,
    refs: BTreeMap<String, String>,
    pulls: Vec<Json>,
}

#[derive(Default)]
struct World {
    repos: BTreeMap<String, Repo>,
    counter: u32,
    /// Answer every write with this status (a 403 for a read-only connection).
    refuse_writes: Option<u16>,
}

impl World {
    fn next_id(&mut self, kind: &str) -> String {
        self.counter += 1;
        git_blob_sha(&format!("{kind}-{}", self.counter))
    }

    fn files_of(&self, name: &str, branch: &str) -> BTreeMap<String, String> {
        let repo = &self.repos[name];
        let (tree, _) = &repo.commits[&repo.refs[branch]];
        repo.trees[tree].iter().map(|(path, blob)| (path.clone(), repo.blobs[blob].clone())).collect()
    }

    /// A repository with `files` committed on its default branch.
    fn add_repo(&mut self, name: &str, files: &[(&str, &str)], can_push: bool) {
        let mut repo = Repo { default_branch: "main".into(), can_push, private: true, ..Repo::default() };
        let mut tree = BTreeMap::new();
        for (path, text) in files {
            let blob = git_blob_sha(text);
            repo.blobs.insert(blob.clone(), (*text).to_owned());
            tree.insert((*path).to_owned(), blob);
        }
        if !files.is_empty() {
            self.counter += 1;
            let (tree_id, commit_id) = (format!("tree{}", self.counter), format!("commit{}", self.counter));
            repo.trees.insert(tree_id.clone(), tree);
            repo.commits.insert(commit_id.clone(), (tree_id, Vec::new()));
            repo.refs.insert("main".into(), commit_id);
        }
        self.repos.insert(name.to_owned(), repo);
    }
}

fn ok(body: &Json) -> FakeResponse {
    FakeResponse::json(200, body)
}

fn error(status: u16, message: &str) -> FakeResponse {
    FakeResponse::json(status, &json!({ "message": message }))
}

fn repo_json(name: &str, repo: &Repo) -> Json {
    json!({ "full_name": name, "private": repo.private, "default_branch": repo.default_branch, "permissions": { "pull": true, "push": repo.can_push } })
}

fn handle(world: &Mutex<World>, request: &FakeRequest) -> FakeResponse {
    let mut world = world.lock().expect("world");
    let bearer = request.header("authorization").unwrap_or_default().to_owned();
    if bearer != format!("Bearer {TOKEN}") {
        return error(401, "Bad credentials");
    }
    let path = request.path.split('?').next().unwrap_or_default().to_owned();
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let is_write = request.method != "GET";
    if is_write && !(parts[0] == "user" || parts[0] == "orgs") {
        if let Some(status) = world.refuse_writes {
            return error(status, "Resource not accessible by integration");
        }
    }
    match (request.method.as_str(), parts.as_slice()) {
        ("GET", ["user"]) => ok(&json!({ "login": "ana" })),
        ("GET", ["user", "orgs"]) => ok(&json!([{ "login": "acme" }])),
        ("GET", ["user", "repos"]) => {
            let list: Vec<Json> = world.repos.iter().map(|(name, repo)| repo_json(name, repo)).collect();
            ok(&Json::Array(list))
        }
        ("POST", ["user", "repos"]) | ("POST", ["orgs", _, "repos"]) => {
            let owner = if parts[0] == "orgs" { parts[1] } else { "ana" };
            let body = request.json();
            let name = format!("{owner}/{}", body["name"].as_str().unwrap_or_default());
            if world.repos.contains_key(&name) {
                return error(422, "name already exists on this account");
            }
            let private = body["private"].as_bool().unwrap_or(false);
            world.repos.insert(
                name.clone(),
                Repo { private, default_branch: "main".into(), can_push: true, ..Repo::default() },
            );
            ok(&repo_json(&name, &world.repos[&name]))
        }
        ("GET", [owner, repo]) | ("GET", ["repos", owner, repo]) => {
            let name = format!("{owner}/{repo}");
            match world.repos.get(&name) {
                Some(found) => ok(&repo_json(&name, found)),
                None => error(404, "Not Found"),
            }
        }
        (method, ["repos", owner, repo, rest @ ..]) => {
            let name = format!("{owner}/{repo}");
            let Some(found) = world.repos.get(&name).cloned() else { return error(404, "Not Found") };
            repo_call(&mut world, &name, found, method, rest, request)
        }
        _ => error(404, "Not Found"),
    }
}

fn repo_call(
    world: &mut World,
    name: &str,
    mut repo: Repo,
    method: &str,
    rest: &[&str],
    request: &FakeRequest,
) -> FakeResponse {
    let body = request.json();
    let answer = match (method, rest) {
        ("GET", ["git", "ref", "heads", branch @ ..]) => match repo.refs.get(&branch.join("/")) {
            Some(sha) => ok(&json!({ "object": { "sha": sha } })),
            None if repo.refs.is_empty() => error(409, "Git Repository is empty."),
            None => error(404, "Not Found"),
        },
        ("GET", ["git", "commits", sha]) => match repo.commits.get(*sha) {
            Some((tree, _)) => ok(&json!({ "sha": sha, "tree": { "sha": tree } })),
            None => error(404, "Not Found"),
        },
        ("GET", ["git", "trees", sha]) => match repo.trees.get(*sha) {
            Some(tree) => {
                let entries: Vec<Json> =
                    tree.iter().map(|(path, blob)| json!({ "path": path, "type": "blob", "sha": blob })).collect();
                ok(&json!({ "tree": entries, "truncated": false }))
            }
            None => error(404, "Not Found"),
        },
        ("POST", ["git", "blobs"]) => {
            if repo.refs.is_empty() {
                return error(409, "Git Repository is empty.");
            }
            let text = body["content"].as_str().unwrap_or_default().to_owned();
            let sha = git_blob_sha(&text);
            repo.blobs.insert(sha.clone(), text);
            ok(&json!({ "sha": sha }))
        }
        ("POST", ["git", "trees"]) => {
            let mut tree =
                body["base_tree"].as_str().and_then(|base| repo.trees.get(base).cloned()).unwrap_or_default();
            for entry in body["tree"].as_array().cloned().unwrap_or_default() {
                let path = entry["path"].as_str().unwrap_or_default().to_owned();
                match entry["sha"].as_str() {
                    Some(blob) => tree.insert(path, blob.to_owned()),
                    None => tree.remove(&path),
                };
            }
            let id = world.next_id("tree");
            repo.trees.insert(id.clone(), tree);
            ok(&json!({ "sha": id }))
        }
        ("POST", ["git", "commits"]) => {
            let parents: Vec<String> = body["parents"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|parent| parent.as_str().map(str::to_owned))
                .collect();
            let id = world.next_id("commit");
            repo.commits.insert(id.clone(), (body["tree"].as_str().unwrap_or_default().to_owned(), parents));
            ok(&json!({ "sha": id }))
        }
        ("PATCH", ["git", "refs", "heads", branch @ ..]) => {
            let branch = branch.join("/");
            let new = body["sha"].as_str().unwrap_or_default().to_owned();
            let old = repo.refs.get(&branch).cloned().unwrap_or_default();
            let parents = repo.commits.get(&new).map(|(_, parents)| parents.clone()).unwrap_or_default();
            if !parents.contains(&old) {
                return error(422, "Update is not a fast forward");
            }
            repo.refs.insert(branch, new);
            ok(&json!({}))
        }
        ("POST", ["git", "refs"]) => {
            let reference = body["ref"].as_str().unwrap_or_default().trim_start_matches("refs/heads/").to_owned();
            repo.refs.insert(reference, body["sha"].as_str().unwrap_or_default().to_owned());
            ok(&json!({}))
        }
        ("POST", ["pulls"]) => {
            repo.pulls.push(body.clone());
            let number = repo.pulls.len();
            ok(&json!({ "html_url": format!("https://github.com/{name}/pull/{number}") }))
        }
        ("PUT", ["contents", path @ ..]) => {
            if !repo.refs.is_empty() {
                return error(422, "sha wasn't supplied");
            }
            use base64::Engine as _;
            let text = base64::engine::general_purpose::STANDARD
                .decode(body["content"].as_str().unwrap_or_default())
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default();
            let blob = git_blob_sha(&text);
            repo.blobs.insert(blob.clone(), text);
            let (tree_id, commit_id) = (world.next_id("tree"), world.next_id("commit"));
            repo.trees.insert(tree_id.clone(), BTreeMap::from([(path.join("/"), blob)]));
            repo.commits.insert(commit_id.clone(), (tree_id, Vec::new()));
            repo.refs.insert(repo.default_branch.clone(), commit_id.clone());
            ok(&json!({ "commit": { "sha": commit_id } }))
        }
        _ => return error(404, "Not Found"),
    };
    world.repos.insert(name.to_owned(), repo);
    answer
}

struct Github {
    server: FakeServer,
    world: Arc<Mutex<World>>,
}

impl Github {
    async fn start(setup: impl FnOnce(&mut World)) -> Self {
        let world = Arc::new(Mutex::new(World::default()));
        setup(&mut world.lock().expect("world"));
        let shared = world.clone();
        let server = FakeServer::start(move |request| handle(&shared, request)).await;
        Self { server, world }
    }

    fn client(&self) -> GithubClient {
        GithubClient::for_test(&self.server.base_url, TOKEN)
    }

    fn files(&self, repo: &str, branch: &str) -> BTreeMap<String, String> {
        self.world.lock().expect("world").files_of(repo, branch)
    }

    fn writes(&self) -> usize {
        self.server.requests().iter().filter(|request| request.method != "GET").count()
    }
}

// ---- the agent --------------------------------------------------------------------------

fn built_agent(db: &Database, data: &Path) -> crate::storage::models::Agent {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent_builder/config_split/fixtures");
    let name = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .find(|name| name.starts_with("p2-eval2-gpt-5-4-mini-t5"))
        .unwrap();
    let yaml = std::fs::read_to_string(folder.join(name)).unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "CRM monthly report".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: yaml,
        })
        .unwrap();
    assert!(built::attach(db, data, &agent).unwrap().is_some());
    agent
}

fn new_repo(name: &str) -> PublishRequest {
    PublishRequest {
        destination: Destination::New { owner: None, name: name.into(), private: true },
        folder: String::new(),
        mode: Mode::PullRequest,
        confirmed_base: None,
    }
}

fn existing(repository: &str, mode: Mode, confirmed_base: Option<&str>) -> PublishRequest {
    PublishRequest {
        destination: Destination::Existing { repository: repository.into() },
        folder: String::new(),
        mode,
        confirmed_base: confirmed_base.map(str::to_owned),
    }
}

fn pushed(outcome: &Outcome) -> (&str, Option<&str>) {
    match outcome {
        Outcome::Pushed { branch, pull_request_url, .. } => (branch.as_str(), pull_request_url.as_deref()),
        other => panic!("not pushed: {other:?}"),
    }
}

fn failure(outcome: &Outcome) -> PublishFailure {
    match outcome {
        Outcome::Failed { reason, .. } => *reason,
        other => panic!("did not fail: {other:?}"),
    }
}

// ---- tests ------------------------------------------------------------------------------

#[test]
fn a_blob_id_is_the_one_git_gives() {
    assert_eq!(git_blob_sha("hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
    assert_eq!(git_blob_sha(""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
}

#[test]
fn the_diff_removes_only_what_the_app_pushed_before() {
    let files: BTreeMap<String, String> = [("a.sql", "select 1"), ("b.sql", "select 2"), ("c.md", "new")]
        .map(|(path, text)| (path.to_owned(), text.to_owned()))
        .into();
    let remote: TreeFiles = [
        ("a.sql", git_blob_sha("select 1")),
        ("b.sql", git_blob_sha("old")),
        ("gone.sql", git_blob_sha("x")),
        ("notes.txt", git_blob_sha("someone else's")),
    ]
    .map(|(path, blob)| (path.to_owned(), blob))
    .into();
    let previous: BTreeSet<String> = ["a.sql".into(), "gone.sql".into()].into();
    let result = diff(&files, None, &remote, &previous);
    let listed: Vec<(&str, Change)> =
        result.changes.iter().map(|planned| (planned.path.as_str(), planned.change)).collect();
    assert_eq!(listed, [("b.sql", Change::Changed), ("c.md", Change::Added), ("gone.sql", Change::Removed)]);
    assert_eq!((result.unchanged, result.others_kept), (1, 1));
    // In a folder, files outside it are not the project's business.
    let inside: TreeFiles =
        [("proj/a.sql".to_owned(), git_blob_sha("select 1")), ("other/z".to_owned(), "1".into())].into();
    let result = diff(&files, Some("proj"), &inside, &BTreeSet::new());
    assert_eq!((result.unchanged, result.others_kept, result.changes.len()), (1, 0, 2));
}

#[tokio::test]
async fn a_new_private_repository_gets_exactly_what_export_writes_and_import_reads_it_back() {
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent = built_agent(&db, data.path());
    let github = Github::start(|_| {}).await;

    let outcome = run(&github.client(), &db, &agent.id, &new_repo("crm-monthly-report")).await;
    let (branch, pull_request) = pushed(&outcome);
    assert_eq!((branch, pull_request), ("main", None));
    let Outcome::Pushed { created_repository, import_address, .. } = &outcome else { unreachable!() };
    assert!(created_repository);
    assert_eq!(import_address, "https://github.com/ana/crm-monthly-report");
    assert!(github.world.lock().unwrap().repos["ana/crm-monthly-report"].private, "private is the default");

    // Same files as the zip: the zip is made by the same function, and holds the same text.
    let exported = built::export_files(&db, &agent.id).unwrap();
    let pushed_files = github.files("ana/crm-monthly-report", "main");
    assert_eq!(pushed_files, exported.files);
    let zip_path = data.path().join("out.zip");
    built::export_zip(&db, &agent.id, &zip_path).unwrap();
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
    let mut zipped = BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut entry, &mut text).unwrap();
        let name = entry.name().unwrap().split_once('/').map(|(_, rest)| rest.to_owned()).unwrap();
        zipped.insert(name, text);
    }
    assert_eq!(pushed_files, zipped);
    assert!(pushed_files.contains_key("graphrt.yaml") && pushed_files.contains_key("README.md"));
    assert!(pushed_files.keys().all(|path| !path.contains("example") && !path.ends_with(".csv")), "no example data");

    // Round trip: what the repository holds is a project Import reads.
    let checkout = tempfile::tempdir().unwrap();
    for (path, text) in &pushed_files {
        let target = checkout.path().join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, text).unwrap();
    }
    let plugins = crate::plugins::tests::Fixture::new();
    let credentials = crate::credentials::CredentialStore::in_memory();
    let summary =
        crate::projects::inspect(&checkout.path().to_string_lossy(), None, &plugins.service, &credentials, &db)
            .unwrap();
    assert!(summary.main.is_some(), "the pushed project has a main workflow");
    // The report project uses plugins that are not installed in this test: that is all Check has to say.
    assert!(
        summary.problems.iter().all(|problem| problem.contains("plugin") || problem.contains("unknown node type")),
        "{:?}",
        summary.problems
    );

    // The destination is remembered, with what was pushed.
    let target = remembered(&db, &agent.id).unwrap().unwrap();
    assert_eq!((target.repository.as_str(), target.private), ("ana/crm-monthly-report", true));
    assert_eq!(target.pushed.len(), exported.files.len());
}

#[tokio::test]
async fn pushing_again_with_nothing_new_pushes_nothing_and_a_change_goes_through_a_pull_request() {
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent = built_agent(&db, data.path());
    let github = Github::start(|_| {}).await;
    let client = github.client();
    pushed(&run(&client, &db, &agent.id, &new_repo("crm")).await);

    // The remembered destination, pushed again as it is.
    let again = existing("ana/crm", Mode::PullRequest, None);
    assert!(matches!(run(&client, &db, &agent.id, &again).await, Outcome::NothingToPush { .. }));

    // Someone edits a file in the repository: the push brings the project's text back as a pull request.
    let path =
        built::export_files(&db, &agent.id).unwrap().files.keys().find(|path| path.ends_with(".sql")).cloned().unwrap();
    {
        let mut world = github.world.lock().unwrap();
        let repo = world.repos.get_mut("ana/crm").unwrap();
        let blob = git_blob_sha("select 'edited by hand'");
        repo.blobs.insert(blob.clone(), "select 'edited by hand'".into());
        let head = repo.refs["main"].clone();
        let tree_id = repo.commits[&head].0.clone();
        let mut tree = repo.trees[&tree_id].clone();
        tree.insert(path.clone(), blob);
        repo.trees.insert("edited-tree".into(), tree);
        repo.commits.insert("edited-commit".into(), ("edited-tree".into(), vec![head]));
        repo.refs.insert("main".into(), "edited-commit".into());
    }
    let preview = preview(&client, &db, &agent.id, &again).await;
    let Preview::Ready { changes, base, fresh, .. } = &preview else { panic!("{preview:?}") };
    assert_eq!(changes, &[PlannedChange { path: path.clone(), change: Change::Changed }]);
    assert_eq!((base.as_deref(), *fresh), (Some("edited-commit"), false));

    let outcome = run(&client, &db, &agent.id, &again).await;
    let (branch, pull_request) = pushed(&outcome);
    assert!(branch.starts_with("graphrt-crm_monthly_report-"), "{branch}");
    assert_eq!(pull_request, Some("https://github.com/ana/crm/pull/1"));
    let world = github.world.lock().unwrap();
    // The default branch was not touched; the new branch holds the project's text.
    assert_eq!(world.repos["ana/crm"].refs["main"], "edited-commit");
    assert_ne!(world.files_of("ana/crm", branch)[&path], "select 'edited by hand'");
    assert_eq!(world.repos["ana/crm"].pulls[0]["base"], "main");
}

#[tokio::test]
async fn the_default_branch_is_pushed_to_only_after_the_person_confirmed_what_was_shown() {
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent = built_agent(&db, data.path());
    let github = Github::start(|world| world.add_repo("acme/ops", &[("notes.txt", "keep me")], true)).await;
    let client = github.client();

    let direct = existing("acme/ops", Mode::DefaultBranch, None);
    assert_eq!(failure(&run(&client, &db, &agent.id, &direct).await), PublishFailure::NeedsConfirmation);
    assert_eq!(github.writes(), 0, "nothing was written without the confirmation");

    let Preview::Ready { base, changes, others_kept, .. } = preview(&client, &db, &agent.id, &direct).await else {
        panic!()
    };
    assert!(changes.iter().all(|planned| planned.change == Change::Added) && !changes.is_empty());
    assert_eq!(others_kept, 1);
    let base = base.unwrap();

    // The branch moved after the person looked.
    {
        let mut world = github.world.lock().unwrap();
        let repo = world.repos.get_mut("acme/ops").unwrap();
        let tree = repo.commits[&base].0.clone();
        repo.commits.insert("moved".into(), (tree, vec![base.clone()]));
        repo.refs.insert("main".into(), "moved".into());
    }
    let stale = existing("acme/ops", Mode::DefaultBranch, Some(&base));
    assert_eq!(failure(&run(&client, &db, &agent.id, &stale).await), PublishFailure::Changed);
    assert_eq!(github.writes(), 0);
    github.world.lock().unwrap().repos.get_mut("acme/ops").unwrap().refs.insert("main".into(), base.clone());

    let confirmed = existing("acme/ops", Mode::DefaultBranch, Some(&base));
    let outcome = run(&client, &db, &agent.id, &confirmed).await;
    assert_eq!(pushed(&outcome), ("main", None));
    let files = github.files("acme/ops", "main");
    assert_eq!(files["notes.txt"], "keep me", "a file that is not the project's is kept");
    assert!(files.contains_key("graphrt.yaml"));
}

#[tokio::test]
async fn an_empty_repository_gets_the_project_on_its_default_branch_and_a_folder_keeps_projects_apart() {
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent = built_agent(&db, data.path());
    let github = Github::start(|world| {
        world.add_repo("acme/empty", &[], true);
        world.add_repo("acme/shared", &[("graphrt.yaml", "someone else's project")], true);
    })
    .await;
    let client = github.client();

    let outcome = run(&client, &db, &agent.id, &existing("acme/empty", Mode::PullRequest, None)).await;
    assert_eq!(pushed(&outcome), ("main", None), "nothing to overwrite, so no pull request");
    assert_eq!(github.files("acme/empty", "main"), built::export_files(&db, &agent.id).unwrap().files);

    let mut in_folder = existing("acme/shared", Mode::PullRequest, None);
    in_folder.folder = " reports/crm ".into();
    let Preview::Ready { changes, folder, .. } = preview(&client, &db, &agent.id, &in_folder).await else { panic!() };
    assert_eq!(folder.as_deref(), Some("reports/crm"));
    assert!(changes.iter().all(|planned| planned.change == Change::Added), "the other project's file is not touched");
    let outcome = run(&client, &db, &agent.id, &in_folder).await;
    let Outcome::Pushed { branch, import_address, .. } = &outcome else { panic!("{outcome:?}") };
    let files = github.files("acme/shared", branch);
    assert_eq!(files["graphrt.yaml"], "someone else's project");
    assert!(files.contains_key("reports/crm/graphrt.yaml"));
    assert_eq!(import_address, &format!("https://github.com/acme/shared/tree/{branch}/reports/crm"));
}

#[tokio::test]
async fn a_new_repository_can_be_made_in_an_organization_and_a_taken_name_is_said_so() {
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent = built_agent(&db, data.path());
    let github = Github::start(|world| world.add_repo("ana/taken", &[("a", "b")], true)).await;
    let client = github.client();

    let mut request = new_repo("team-report");
    request.destination = Destination::New { owner: Some("acme".into()), name: "team-report".into(), private: false };
    pushed(&run(&client, &db, &agent.id, &request).await);
    assert!(!github.world.lock().unwrap().repos["acme/team-report"].private, "public only when asked");

    assert_eq!(failure(&run(&client, &db, &agent.id, &new_repo("taken")).await), PublishFailure::NameTaken);
}

#[tokio::test]
async fn bad_input_and_refusals_are_named_and_write_nothing() {
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent = built_agent(&db, data.path());
    let github = Github::start(|world| {
        world.add_repo("acme/readonly", &[("a", "b")], false);
        world.add_repo("acme/writes-refused", &[("a", "b")], true);
    })
    .await;
    let client = github.client();

    for name in ["", "a/b", "has space", "..", "-x!"] {
        assert_eq!(
            failure(&run(&client, &db, &agent.id, &new_repo(name)).await),
            PublishFailure::InvalidName,
            "{name:?}"
        );
    }
    let mut bad_folder = existing("acme/readonly", Mode::PullRequest, None);
    bad_folder.folder = "../escape".into();
    assert_eq!(failure(&run(&client, &db, &agent.id, &bad_folder).await), PublishFailure::InvalidFolder);
    assert_eq!(
        failure(&run(&client, &db, &agent.id, &existing("not a repo", Mode::PullRequest, None)).await),
        PublishFailure::InvalidRepository
    );
    assert_eq!(
        failure(&run(&client, &db, &agent.id, &existing("acme/missing", Mode::PullRequest, None)).await),
        PublishFailure::NotFound
    );
    assert_eq!(
        failure(&run(&client, &db, &agent.id, &existing("acme/readonly", Mode::PullRequest, None)).await),
        PublishFailure::NoWriteAccess
    );
    github.world.lock().unwrap().refuse_writes = Some(403);
    assert_eq!(
        failure(&run(&client, &db, &agent.id, &existing("acme/writes-refused", Mode::PullRequest, None)).await),
        PublishFailure::NoWriteAccess
    );
    assert!(remembered(&db, &agent.id).unwrap().is_none(), "a failed push remembers nothing");

    // A refused sign-in, and an agent that is one document.
    let wrong = GithubClient::for_test(&github.server.base_url, "other-token");
    assert_eq!(failure(&run(&wrong, &db, &agent.id, &new_repo("x")).await), PublishFailure::SignInNeeded);
    let document = db
        .create_agent(NewAgent {
            name: "greeter".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: "name: greeter\ngraph:\n  nodes:\n    - id: start\n      type: start\n  edges: []\n".into(),
        })
        .unwrap();
    assert_eq!(failure(&run(&client, &db, &document.id, &new_repo("x")).await), PublishFailure::NoProject);
}

#[tokio::test]
async fn the_token_is_sent_to_github_only_and_never_comes_back_to_the_page() {
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent = built_agent(&db, data.path());
    let github = Github::start(|_| {}).await;
    let client = github.client();
    let outcome = run(&client, &db, &agent.id, &new_repo("crm")).await;
    let status = person_status(&client, &db, &agent.id).await.unwrap();
    let listed = repositories(&client).await;
    for shown in [
        serde_json::to_string(&outcome).unwrap(),
        serde_json::to_string(&status).unwrap(),
        serde_json::to_string(&listed).unwrap(),
        format!("{client:?}"),
    ] {
        assert!(!shown.contains(TOKEN), "{shown}");
    }
    assert!(github.server.requests().iter().all(|request| !request.body_text().contains(TOKEN)));
    assert_eq!(status.account.as_deref(), Some("ana"));
    assert_eq!(status.owners.iter().map(|owner| owner.login.as_str()).collect::<Vec<_>>(), ["ana", "acme"]);
    assert_eq!(status.remembered.unwrap().repository, "ana/crm");
    assert_eq!(listed.repositories.len(), 1);
}
