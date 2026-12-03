//! Tests of "From GitHub": reading the address, branch and folder, sorting git's errors, the
//! clone's safe arguments and the project folder in a finished copy. A real clone from GitHub
//! is the ignored `real_github_clone` test.

use std::path::Path;

use super::*;

fn source(owner: &str, repo: &str, branch: Option<&str>, subfolder: Option<&str>) -> GithubSource {
    GithubSource {
        owner: owner.into(),
        repo: repo.into(),
        branch: branch.map(Into::into),
        subfolder: subfolder.map(Into::into),
    }
}

#[test]
fn reads_every_usual_form_of_a_repository_address() {
    let plain = source("Graphrt", "corner-shop", None, None);
    for input in [
        "https://github.com/Graphrt/corner-shop",
        "https://github.com/Graphrt/corner-shop.git",
        "https://github.com/Graphrt/corner-shop/",
        "http://github.com/Graphrt/corner-shop",
        "https://www.github.com/Graphrt/corner-shop",
        "HTTPS://GitHub.com/Graphrt/corner-shop",
        "github.com/Graphrt/corner-shop",
        "Graphrt/corner-shop",
        "  Graphrt/corner-shop  ",
        "git@github.com:Graphrt/corner-shop.git",
        "https://github.com/Graphrt/corner-shop?tab=readme#top",
    ] {
        assert_eq!(parse_repository(input), Ok(plain.clone()), "{input}");
    }
}

#[test]
fn reads_branch_and_folder_from_a_browser_link() {
    assert_eq!(
        parse_repository("https://github.com/acme/projects/tree/dev/shops/corner"),
        Ok(source("acme", "projects", Some("dev"), Some("shops/corner")))
    );
    assert_eq!(
        parse_repository("https://github.com/acme/projects/tree/v2"),
        Ok(source("acme", "projects", Some("v2"), None))
    );
}

#[test]
fn refuses_what_is_not_a_github_repository() {
    for input in [
        "",
        "   ",
        "corner-shop",
        "https://gitlab.com/acme/shop",
        "gitlab.com/acme/shop",
        "https://github.com/acme",
        "https://github.com/acme/shop/issues/3",
        "acme/shop extra",
        "-acme/shop",
        "acme-/shop",
        "ac--me/shop",
        "acme/..",
        "acme/sh op",
        "acme/shop;rm",
        "file:///etc/acme/shop",
        "ssh://git@github.com/acme/shop",
        "https://user:token@github.com/acme/shop",
        "git@gitlab.com:acme/shop.git",
    ] {
        assert_eq!(parse_repository(input), Err(CloneFailure::InvalidUrl), "{input:?}");
    }
}

#[test]
fn checks_branch_names_like_git() {
    for branch in ["main", "release/1.2", "feature_x", "v1.0.3", "a+b"] {
        assert_eq!(check_branch(branch), Ok(()), "{branch}");
    }
    for branch in [
        "",
        "-delete",
        "--upload-pack=x",
        "a..b",
        "a b",
        "ends/",
        "ends.",
        "x.lock",
        "/start",
        "a//b",
        "a/.b",
        "a~1",
        "a^",
        "a:b",
        "a\\b",
    ] {
        assert_eq!(check_branch(branch), Err(CloneFailure::InvalidBranch), "{branch:?}");
    }
}

#[test]
fn keeps_folders_inside_the_repository() {
    assert_eq!(normalize_subfolder(""), Ok(None));
    assert_eq!(normalize_subfolder("  "), Ok(None));
    assert_eq!(normalize_subfolder("shops/corner"), Ok(Some("shops/corner".into())));
    assert_eq!(normalize_subfolder("shops\\corner\\"), Ok(Some("shops/corner".into())));
    assert_eq!(normalize_subfolder("shops//corner"), Ok(Some("shops/corner".into())));
    assert_eq!(normalize_subfolder(".github/workflows"), Ok(Some(".github/workflows".into())));
    for folder in ["/etc", "\\share", "C:\\x", "../outside", "shops/../../x", "./shops", ".git/hooks"] {
        assert_eq!(normalize_subfolder(folder), Err(CloneFailure::InvalidSubfolder), "{folder}");
    }
}

#[test]
fn typed_branch_and_folder_win_over_the_link() {
    let read = read_source("https://github.com/acme/projects/tree/dev/a", Some(" main "), Some("b/c"));
    assert_eq!(read, Ok(source("acme", "projects", Some("main"), Some("b/c"))));
    let from_link = read_source("https://github.com/acme/projects/tree/dev/a", Some(""), None);
    assert_eq!(from_link, Ok(source("acme", "projects", Some("dev"), Some("a"))));
    assert_eq!(read_source("acme/projects", Some("-x"), None), Err(CloneFailure::InvalidBranch));
    assert_eq!(read_source("acme/projects", None, Some("../x")), Err(CloneFailure::InvalidSubfolder));
    assert_eq!(read_source("not a repo", None, None), Err(CloneFailure::InvalidUrl));
}

#[test]
fn the_clone_address_is_always_plain_github_https() {
    let parsed = parse_repository("git@github.com:acme/shop.git").unwrap();
    assert_eq!(parsed.clone_url(), "https://github.com/acme/shop.git");
    assert_eq!(parsed.full_name(), "acme/shop");
}

#[test]
fn sorts_git_errors_into_plain_reasons() {
    let cases = [
        ("remote: Repository not found.\nfatal: repository 'https://github.com/acme/nope.git/' not found", CloneFailure::NotFound),
        ("fatal: could not read Username for 'https://github.com': terminal prompts disabled", CloneFailure::SignInNeeded),
        ("fatal: unable to get password from user", CloneFailure::SignInNeeded),
        ("remote: Invalid username or password.\nfatal: Authentication failed for 'https://github.com/acme/x.git/'", CloneFailure::SignInNeeded),
        ("warning: Could not find remote branch nope to clone.\nfatal: Remote branch nope not found in upstream origin", CloneFailure::BranchNotFound),
        ("fatal: unable to access 'https://github.com/acme/x.git/': Could not resolve host: github.com", CloneFailure::Network),
        ("fatal: unable to access 'https://github.com/acme/x.git/': Failed to connect to github.com port 443", CloneFailure::Network),
        ("error: RPC failed; curl 92 HTTP/2 stream 5 was not closed cleanly\nfatal: early EOF", CloneFailure::Network),
        ("fatal: something nobody expected", CloneFailure::Other),
    ];
    for (stderr, expected) in cases {
        assert_eq!(classify_git_error(stderr), expected, "{stderr}");
    }
}

#[test]
fn the_detail_is_git_last_line_shortened() {
    assert_eq!(
        detail_of("Cloning into 'x'...\nfatal: Remote branch nope not found\n\n"),
        Some("fatal: Remote branch nope not found".into())
    );
    assert_eq!(detail_of(""), None);
    let long = "x".repeat(400);
    let detail = detail_of(&long).unwrap();
    assert_eq!(detail.chars().count(), MAX_DETAIL_CHARS + 1);
    assert!(detail.ends_with('…'));
}

#[test]
fn clone_arguments_are_shallow_and_run_nothing_from_the_repository() {
    let parsed = source("acme", "shop", Some("dev"), None);
    let arguments: Vec<String> =
        clone_arguments(&parsed, Path::new("/data/copy"), Path::new("/data/.no-hooks"), Some(Path::new("/usr/bin/gh")))
            .into_iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
    for setting in [
        "protocol.allow=never",
        "protocol.https.allow=always",
        "core.symlinks=false",
        "core.hooksPath=/data/.no-hooks",
        "submodule.recurse=false",
        "credential.https://github.com.helper=!\"/usr/bin/gh\" auth git-credential",
    ] {
        assert!(arguments.iter().any(|argument| argument == setting), "missing {setting} in {arguments:?}");
    }
    let clone_at = arguments.iter().position(|argument| argument == "clone").unwrap();
    assert_eq!(
        &arguments[clone_at..],
        [
            "clone",
            "--depth",
            "1",
            "--single-branch",
            "--no-tags",
            "--quiet",
            "--branch",
            "dev",
            "--",
            "https://github.com/acme/shop.git",
            "/data/copy"
        ]
    );
    let without_gh = clone_arguments(&source("acme", "shop", None, None), Path::new("/c"), Path::new("/h"), None);
    assert!(!without_gh.iter().any(|argument| argument.to_string_lossy().contains("helper")));
    assert!(!without_gh.iter().any(|argument| argument == "--branch"));
}

#[test]
fn a_new_copy_folder_each_time() {
    let parsed = source("Acme", "Shop", None, None);
    let (first, second) = (copy_folder_name(&parsed), copy_folder_name(&parsed));
    assert!(first.starts_with("acme-shop-"), "{first}");
    assert_ne!(first, second);
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

const WORKFLOW: &str = "name: hello\ngraph:\n  start: say\n  nodes:\n    say:\n      type: llm\n      prompt: hi\n";

#[test]
fn finds_the_project_folder_in_a_copy() {
    let copy = tempfile::tempdir().unwrap();
    write(&copy.path().join("graphrt.yaml"), "workflows: workflows\n");
    write(&copy.path().join("shops/corner/workflows/main.yaml"), WORKFLOW);
    write(&copy.path().join("docs/readme.md"), "# docs");

    let root = project_folder_in(copy.path(), None).unwrap();
    assert_eq!(Path::new(&root), std::fs::canonicalize(copy.path()).unwrap());
    let corner = project_folder_in(copy.path(), Some("shops/corner")).unwrap();
    assert!(corner.ends_with("corner"), "{corner}");
    assert_eq!(project_folder_in(copy.path(), Some("docs")), Err(CloneFailure::NoProject));
    assert_eq!(project_folder_in(copy.path(), Some("nope")), Err(CloneFailure::SubfolderNotFound));
    assert_eq!(project_folder_in(copy.path(), Some("docs/readme.md")), Err(CloneFailure::SubfolderNotFound));
}

#[test]
fn a_copy_without_graphrt_yaml_or_workflow_is_no_project() {
    let copy = tempfile::tempdir().unwrap();
    write(&copy.path().join("README.md"), "# not a project");
    write(&copy.path().join("config.yaml"), "name: just settings\n");
    assert_eq!(project_folder_in(copy.path(), None), Err(CloneFailure::NoProject));
}

#[test]
fn outcomes_serialize_for_the_page() {
    let cloned = CloneOutcome::Cloned { folder: "/data/x".into(), repository: "acme/shop".into(), branch: None };
    assert_eq!(
        serde_json::to_value(cloned).unwrap(),
        serde_json::json!({"status": "cloned", "folder": "/data/x", "repository": "acme/shop", "branch": null})
    );
    let failed = CloneOutcome::Failed { reason: CloneFailure::SignInNeeded, detail: None };
    assert_eq!(
        serde_json::to_value(failed).unwrap(),
        serde_json::json!({"status": "failed", "reason": "sign_in_needed", "detail": null})
    );
}

#[tokio::test]
async fn without_git_the_page_says_so() {
    let parent = tempfile::tempdir().unwrap();
    let outcome = clone_project(&source("acme", "shop", None, None), parent.path(), None).await;
    assert_eq!(outcome, CloneOutcome::Failed { reason: CloneFailure::GitMissing, detail: None });
}

/// A real shallow clone of a public repository (needs the network): `cargo test real_github_clone -- --ignored`.
#[tokio::test]
#[ignore = "needs the network and GitHub"]
async fn real_github_clone() {
    let parent = tempfile::tempdir().unwrap();
    let missing = clone_project(
        &source("Graphrt", "this-repository-does-not-exist-42", None, None),
        parent.path(),
        GitTools::find(),
    )
    .await;
    assert!(
        matches!(missing, CloneOutcome::Failed { reason: CloneFailure::NotFound | CloneFailure::SignInNeeded, .. }),
        "{missing:?}"
    );
    // A public repository without a Graphrt project: cloned, then refused and removed.
    let not_project =
        clone_project(&source("octocat", "Hello-World", None, None), parent.path(), GitTools::find()).await;
    assert_eq!(not_project, CloneOutcome::Failed { reason: CloneFailure::NoProject, detail: None });
    let branch = clone_project(
        &source("octocat", "Hello-World", Some("no-such-branch-42"), None),
        parent.path(),
        GitTools::find(),
    )
    .await;
    assert!(matches!(branch, CloneOutcome::Failed { reason: CloneFailure::BranchNotFound, .. }), "{branch:?}");
    let left: Vec<_> = std::fs::read_dir(parent.path()).unwrap().flatten().collect();
    assert!(left.is_empty(), "partial copies left: {left:?}");
}
