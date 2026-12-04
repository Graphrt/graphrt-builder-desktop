//! Tests of unpacking a project zip (Graphrt Studio's Import): good archives, and the bad ones
//! a person or a stranger's repository could send: names that leave the folder, links, bombs.

use std::io::{Cursor, Write};
use std::path::Path;

use futures::future::BoxFuture;
use zip::write::SimpleFileOptions;

use super::*;
use crate::credentials::CredentialStore;
use crate::error::{AppError, AppResult};
use crate::plugins::download::{Downloader, ProgressCallback};
use crate::plugins::tests::Fixture;
use crate::projects::github::{self, CloneOutcome, GithubSource};
use crate::projects::inspect_for_host;
use crate::storage::Database;

/// A zip with `(name, contents)` files; a name ending in `/` is a folder.
fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, contents) in files {
        if name.ends_with('/') {
            writer.add_directory(*name, SimpleFileOptions::default()).unwrap();
        } else {
            writer.start_file(*name, SimpleFileOptions::default()).unwrap();
            writer.write_all(contents).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

fn unpack_into(bytes: Vec<u8>) -> (tempfile::TempDir, Result<(), CloneFailure>) {
    let parent = tempfile::tempdir().unwrap();
    let result = unpack(Cursor::new(bytes), &parent.path().join("out"));
    (parent, result)
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for entry in walk(folder) {
        names.push(entry.strip_prefix(folder).unwrap().to_string_lossy().replace('\\', "/"));
    }
    names.sort();
    names
}

fn walk(folder: &Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(walk(&path));
        } else {
            found.push(path);
        }
    }
    found
}

#[test]
fn unpacks_files_and_folders_without_permissions_from_the_archive() {
    let bytes = zip_of(&[
        ("graphrt.yaml", b"name: x\n"),
        ("workflows/", b""),
        ("workflows/a.yaml", b"a"),
        ("deep/er/b.txt", b"b"),
    ]);
    let (parent, result) = unpack_into(bytes);
    assert_eq!(result, Ok(()));
    let out = parent.path().join("out");
    assert_eq!(names_in(&out), ["deep/er/b.txt", "graphrt.yaml", "workflows/a.yaml"]);
    assert_eq!(std::fs::read_to_string(out.join("graphrt.yaml")).unwrap(), "name: x\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(out.join("graphrt.yaml")).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0, "nothing in an archive becomes executable");
    }
}

#[test]
fn names_that_leave_the_folder_are_refused_and_nothing_is_written() {
    for name in [
        "../escape.txt",
        "a/../../escape.txt",
        "/etc/escape.txt",
        "..\\escape.txt",
        "a\\..\\..\\escape.txt",
        "C:\\Windows\\escape.txt",
        "C:/escape.txt",
        "a/b:stream",
    ] {
        let (parent, result) = unpack_into(zip_of(&[("ok.txt", b"fine"), (name, b"bad")]));
        assert_eq!(result, Err(CloneFailure::ArchiveUnsafe), "{name}");
        assert!(!parent.path().join("out").exists(), "{name}: the folder is only made after every name passed");
        assert!(!parent.path().join("escape.txt").exists(), "{name}");
    }
}

#[test]
fn links_are_left_out_never_made_and_never_followed() {
    for (name, points_to) in [("link", "/etc/passwd"), ("dir/link", "../../outside"), ("workflows", "..")] {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file("graphrt.yaml", SimpleFileOptions::default()).unwrap();
        writer.write_all(b"workflows: workflows\n").unwrap();
        writer.add_symlink(name, points_to, SimpleFileOptions::default()).unwrap();
        let (parent, result) = unpack_into(writer.finish().unwrap().into_inner());
        assert_eq!(result, Ok(()), "{name} -> {points_to}");
        let out = parent.path().join("out");
        assert_eq!(names_in(&out), ["graphrt.yaml"], "the link is not there, not even as a file");
        assert!(std::fs::symlink_metadata(out.join(name)).is_err(), "{name}");
    }
}

#[test]
fn a_link_followed_by_a_file_through_it_writes_inside_the_folder_only() {
    // The classic way out: a link `cfg -> <outside>`, then the file `cfg/evil`.
    let work = tempfile::tempdir().unwrap();
    let outside = work.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer.add_symlink("cfg", outside.to_string_lossy(), SimpleFileOptions::default()).unwrap();
    writer.start_file("cfg/evil", SimpleFileOptions::default()).unwrap();
    writer.write_all(b"x").unwrap();
    let out = work.path().join("out");
    assert_eq!(unpack(Cursor::new(writer.finish().unwrap().into_inner()), &out), Ok(()));
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0, "nothing reached the folder the link named");
    assert!(out.join("cfg/evil").is_file() && !out.join("cfg").is_symlink());
}

#[test]
fn something_that_is_not_a_zip_is_refused() {
    for bytes in [b"not a zip at all".to_vec(), Vec::new(), b"PK\x03\x04truncated".to_vec()] {
        let (_parent, result) = unpack_into(bytes);
        assert_eq!(result, Err(CloneFailure::ArchiveInvalid));
    }
}

#[test]
fn a_file_where_a_folder_is_needed_is_refused_instead_of_written_over() {
    let (_parent, result) = unpack_into(zip_of(&[("a", b"a file"), ("a/b.yaml", b"under it")]));
    assert_eq!(result, Err(CloneFailure::ArchiveInvalid));
}

#[test]
fn too_many_files_and_a_file_too_large_are_refused() {
    let many: Vec<(String, Vec<u8>)> = (0..=MAX_ENTRIES).map(|index| (format!("f{index}.txt"), Vec::new())).collect();
    let refs: Vec<(&str, &[u8])> = many.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    let (_parent, result) = unpack_into(zip_of(&refs));
    assert_eq!(result, Err(CloneFailure::ArchiveTooLarge));

    let (_parent, result) = unpack_into(zip_of(&[
        ("a/".repeat(MAX_DEPTH + 1).as_str(), b""),
        (&format!("{}f.txt", "a/".repeat(MAX_DEPTH + 1)), b"x"),
    ]));
    assert_eq!(result, Err(CloneFailure::ArchiveTooLarge), "too deep");
}

#[test]
fn a_bomb_is_refused_before_anything_is_written() {
    // 101 MiB of zeros compresses to ~100 KiB: a limit on the archive's size alone lets it in.
    let big = vec![0_u8; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    let (parent, result) = unpack_into(zip_of(&[("big.bin", &big)]));
    assert_eq!(result, Err(CloneFailure::ArchiveTooLarge));
    assert!(!parent.path().join("out").exists());

    // Many files under the limit each, over it together.
    let part = vec![0_u8; usize::try_from(MAX_FILE_BYTES).unwrap()];
    let names = ["a.bin", "b.bin", "c.bin", "d.bin"];
    let files: Vec<(&str, &[u8])> = names.iter().map(|name| (*name, part.as_slice())).collect();
    let (parent, result) = unpack_into(zip_of(&files));
    assert_eq!(result, Err(CloneFailure::ArchiveTooLarge));
    assert!(!parent.path().join("out").exists());
}

#[test]
fn macos_leftovers_and_git_folders_are_left_out() {
    let bytes = zip_of(&[
        ("proj/graphrt.yaml", b"name: x\n"),
        ("__MACOSX/proj/._graphrt.yaml", b"x"),
        ("proj/.DS_Store", b"x"),
        ("proj/.git/config", b"[core]"),
        ("proj/.git/hooks/pre-commit", b"#!/bin/sh"),
    ]);
    let (parent, result) = unpack_into(bytes);
    assert_eq!(result, Ok(()));
    assert_eq!(names_in(&parent.path().join("out")), ["proj/graphrt.yaml"]);
}

#[test]
fn the_folder_everything_was_zipped_in_is_the_project() {
    let (parent, _) =
        unpack_into(zip_of(&[("shop-main/graphrt.yaml", b"name: x\n"), ("shop-main/workflows/a.yaml", b"a")]));
    let out = parent.path().join("out");
    assert_eq!(content_root(&out), out.join("shop-main"));
    let (parent, _) = unpack_into(zip_of(&[("graphrt.yaml", b"name: x\n"), ("workflows/a.yaml", b"a")]));
    let out = parent.path().join("out");
    assert_eq!(content_root(&out), out);
}

fn corner_shop_zip(wrapper: &str) -> Vec<u8> {
    let (_parent, root) = super::super::tests::corner_shop();
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for file in walk(&root) {
        let relative = file.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        writer.start_file(format!("{wrapper}{relative}"), SimpleFileOptions::default()).unwrap();
        writer.write_all(&std::fs::read(&file).unwrap()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[tokio::test]
async fn an_uploaded_zip_becomes_a_project_folder_that_checks_like_a_chosen_one() {
    let work = tempfile::tempdir().unwrap();
    let upload = work.path().join("upload.zip");
    std::fs::write(&upload, corner_shop_zip("corner-shop/")).unwrap();
    let projects = work.path().join("projects/uploaded");

    let outcome = github::unpack_project_zip(&upload, "Corner Shop (1).zip", &projects).await;

    let CloneOutcome::Cloned { folder, repository, branch } = outcome else { panic!("{outcome:?}") };
    assert_eq!((repository.as_str(), branch), ("Corner Shop (1).zip", None));
    assert!(Path::new(&folder).join("graphrt.yaml").is_file());
    assert!(Path::new(&folder).starts_with(std::fs::canonicalize(&projects).unwrap()));

    let plugins = Fixture::new();
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());
    // As the desktop app would: the project brings its own plugin and may run it.
    let summary = inspect_for_host(&folder, None, &plugins.service, &credentials, &db, true).unwrap();
    assert_eq!(summary.main.map(|main| main.file), Some("workflows/monthly.yaml".to_owned()));
    assert_eq!(summary.problems, Vec::<String>::new());
    // As Studio: the same project is refused for its plugin, in plain words, and nothing is linked.
    let summary = inspect_for_host(&folder, None, &plugins.service, &credentials, &db, false).unwrap();
    // (The steps of that plugin cannot be checked either: nothing of the project is registered.)
    assert!(summary.problems[0].contains("only in the Graphrt Desktop app"), "{:?}", summary.problems);
    assert!(summary.plugins.iter().all(|plugin| plugin.problem.is_some()));
}

#[tokio::test]
async fn a_zip_without_a_project_or_a_bad_zip_leaves_no_folder() {
    let work = tempfile::tempdir().unwrap();
    let projects = work.path().join("projects/uploaded");
    for (bytes, reason) in [
        (zip_of(&[("notes/readme.txt", b"hello")]), CloneFailure::NoProject),
        (b"not a zip".to_vec(), CloneFailure::ArchiveInvalid),
        (zip_of(&[("../evil.txt", b"x")]), CloneFailure::ArchiveUnsafe),
    ] {
        let upload = work.path().join("upload.zip");
        std::fs::write(&upload, bytes).unwrap();
        let outcome = github::unpack_project_zip(&upload, "x.zip", &projects).await;
        assert_eq!(outcome, CloneOutcome::Failed { reason, detail: None });
        assert_eq!(std::fs::read_dir(&projects).unwrap().count(), 0, "{reason:?}: nothing left behind");
    }
    // A zip that is not there.
    let outcome = github::unpack_project_zip(&work.path().join("missing.zip"), "missing.zip", &projects).await;
    assert_eq!(outcome, CloneOutcome::Failed { reason: CloneFailure::ArchiveInvalid, detail: None });
}

#[tokio::test]
async fn an_archive_over_the_size_limit_is_refused_before_it_is_read() {
    let work = tempfile::tempdir().unwrap();
    let upload = work.path().join("huge.zip");
    let file = std::fs::File::create(&upload).unwrap();
    file.set_len(MAX_ARCHIVE_BYTES + 1).unwrap();
    let outcome = github::unpack_project_zip(&upload, "huge.zip", &work.path().join("p")).await;
    assert_eq!(outcome, CloneOutcome::Failed { reason: CloneFailure::ArchiveTooLarge, detail: None });
}

// ── GitHub without git ──

/// Serves one answer and remembers the address it was asked for.
#[derive(Debug)]
struct OneAnswer {
    answer: std::sync::Mutex<Option<AppResult<Vec<u8>>>>,
    asked: std::sync::Mutex<Vec<String>>,
}

impl OneAnswer {
    fn new(answer: AppResult<Vec<u8>>) -> Self {
        Self { answer: std::sync::Mutex::new(Some(answer)), asked: std::sync::Mutex::new(Vec::new()) }
    }
}

impl Downloader for OneAnswer {
    fn fetch(
        &self,
        url: &str,
        max_bytes: u64,
        _timeout: std::time::Duration,
        _progress: Option<ProgressCallback>,
    ) -> BoxFuture<'_, AppResult<Vec<u8>>> {
        assert_eq!(max_bytes, MAX_ARCHIVE_BYTES);
        self.asked.lock().unwrap().push(url.to_owned());
        let answer = self.answer.lock().unwrap().take().expect("asked once");
        Box::pin(async move { answer })
    }
}

fn source(branch: Option<&str>, subfolder: Option<&str>) -> GithubSource {
    github::read_source("https://github.com/Graphrt/corner-shop", branch, subfolder).unwrap()
}

#[test]
fn the_archive_address_is_always_github_com() {
    assert_eq!(source(None, None).archive_url(), "https://github.com/Graphrt/corner-shop/archive/HEAD.zip");
    assert_eq!(
        source(Some("release/1.x"), None).archive_url(),
        "https://github.com/Graphrt/corner-shop/archive/refs/heads/release/1.x.zip"
    );
    // Addresses that name another site never become a source, so never an address.
    for address in [
        "https://evil.example/Graphrt/corner-shop",
        "https://github.com.evil.example/Graphrt/corner-shop",
        "https://gitlab.com/Graphrt/corner-shop",
        "https://user@github.com/Graphrt/corner-shop",
        "http://169.254.169.254/latest/meta-data",
        "file:///etc/passwd",
        "ssh://git@github.com/Graphrt/corner-shop",
        "git@gitlab.com:Graphrt/corner-shop.git",
        "gitlab.com/Graphrt/corner-shop",
        "https://raw.githubusercontent.com/Graphrt/corner-shop/main/x.zip",
    ] {
        assert_eq!(github::read_source(address, None, None), Err(CloneFailure::InvalidUrl), "{address}");
    }
}

#[tokio::test]
async fn a_github_zip_is_unpacked_and_its_folder_and_subfolder_found() {
    let work = tempfile::tempdir().unwrap();
    let projects = work.path().join("projects/github");
    let zip = corner_shop_zip("corner-shop-main/");

    let downloader = OneAnswer::new(Ok(zip.clone()));
    let outcome = github::download_project(&source(None, None), &projects, &downloader).await;
    let CloneOutcome::Cloned { folder, repository, .. } = outcome else { panic!("{outcome:?}") };
    assert_eq!(repository, "Graphrt/corner-shop");
    assert!(Path::new(&folder).join("graphrt.yaml").is_file());
    assert_eq!(*downloader.asked.lock().unwrap(), ["https://github.com/Graphrt/corner-shop/archive/HEAD.zip"]);

    // A folder inside the repository.
    let nested = zip_of(&[("repo-main/agents/shop/graphrt.yaml", b"name: x\n"), ("repo-main/README.md", b"hi")]);
    let outcome = github::download_project(
        &source(Some("main"), Some("agents/shop")),
        &projects,
        &OneAnswer::new(Ok(nested.clone())),
    )
    .await;
    let CloneOutcome::Cloned { folder, branch, .. } = outcome else { panic!("{outcome:?}") };
    assert!(Path::new(&folder).ends_with("agents/shop"), "{folder}");
    assert_eq!(branch.as_deref(), Some("main"));
    // A folder that leaves the repository never reaches here (read_source), one that is not there:
    let outcome = github::download_project(&source(None, Some("nope")), &projects, &OneAnswer::new(Ok(nested))).await;
    assert_eq!(outcome, CloneOutcome::Failed { reason: CloneFailure::SubfolderNotFound, detail: None });
}

#[tokio::test]
async fn the_zip_of_a_private_repository_is_unpacked_like_a_public_one() {
    let work = tempfile::tempdir().unwrap();
    let projects = work.path().join("projects/github");
    let zip =
        zip_of(&[("acme-shop-1a2b3c/agents/shop/graphrt.yaml", b"name: x\n"), ("acme-shop-1a2b3c/README.md", b"hi")]);
    let source = github::read_source("acme/shop", Some("main"), Some("agents/shop")).unwrap();
    let outcome = github::unpack_repository_archive(&source, zip.clone(), &projects).await;
    let CloneOutcome::Cloned { folder, repository, branch } = outcome else { panic!("{outcome:?}") };
    assert_eq!(repository, "acme/shop");
    assert_eq!(branch.as_deref(), Some("main"));
    assert!(Path::new(&folder).ends_with("agents/shop"), "{folder}");

    // Not a zip, and a folder that is not in the repository, leave nothing behind.
    let broken = github::unpack_repository_archive(&source, b"<html>no</html>".to_vec(), &projects).await;
    assert_eq!(broken, CloneOutcome::Failed { reason: CloneFailure::ArchiveInvalid, detail: None });
    let missing = github::read_source("acme/shop", None, Some("nope")).unwrap();
    let outcome = github::unpack_repository_archive(&missing, zip, &projects).await;
    assert_eq!(outcome, CloneOutcome::Failed { reason: CloneFailure::SubfolderNotFound, detail: None });
    assert_eq!(std::fs::read_dir(&projects).unwrap().count(), 1);
}

#[tokio::test]
async fn a_malicious_github_zip_is_refused_like_an_uploaded_one() {
    let work = tempfile::tempdir().unwrap();
    let projects = work.path().join("projects/github");
    for (bytes, reason) in [
        (zip_of(&[("repo-main/../../escape", b"x")]), CloneFailure::ArchiveUnsafe),
        (b"<html>rate limited</html>".to_vec(), CloneFailure::ArchiveInvalid),
    ] {
        let outcome = github::download_project(&source(None, None), &projects, &OneAnswer::new(Ok(bytes))).await;
        assert!(matches!(outcome, CloneOutcome::Failed { reason: found, .. } if found == reason), "{outcome:?}");
        assert_eq!(std::fs::read_dir(&projects).unwrap().count(), 0);
    }
}

#[tokio::test]
async fn download_failures_are_sorted_into_what_the_page_words() {
    let work = tempfile::tempdir().unwrap();
    let projects = work.path().join("projects/github");
    let cases = [
        (AppError::NotFound("https://github.com/x".into()), None, CloneFailure::NotFound),
        (AppError::NotFound("https://github.com/x".into()), Some("dev"), CloneFailure::BranchNotFound),
        (crate::plugins::download::too_large(MAX_ARCHIVE_BYTES), None, CloneFailure::ArchiveTooLarge),
        (AppError::Internal("download of https://github.com/x timed out".into()), None, CloneFailure::TimedOut),
        (AppError::Internal("download failed: dns error".into()), None, CloneFailure::Network),
        (AppError::InvalidInput("plugin downloads only go to public addresses".into()), None, CloneFailure::Network),
    ];
    for (error, branch, reason) in cases {
        let outcome = github::download_project(&source(branch, None), &projects, &OneAnswer::new(Err(error))).await;
        assert!(
            matches!(outcome, CloneOutcome::Failed { reason: found, .. } if found == reason),
            "{reason:?}: {outcome:?}"
        );
    }
}

#[test]
fn the_github_downloader_refuses_what_is_not_public_https() {
    let downloader = crate::plugins::download::HttpsDownloader::for_github_archives().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for url in [
        "http://github.com/a/b/archive/HEAD.zip",
        "https://127.0.0.1/a.zip",
        "https://169.254.169.254/latest",
        "https://localhost/a.zip",
    ] {
        let result = runtime.block_on(downloader.fetch(url, 1024, std::time::Duration::from_secs(5), None));
        assert!(result.is_err(), "{url}");
    }
}

#[test]
fn copies_of_both_sources_are_discarded_and_swept() {
    use crate::projects::github_cleanup::{discard_any_copy, DiscardOutcome};
    let data = tempfile::tempdir().unwrap();
    for dir in github::PROJECT_COPY_DIRS {
        let copy = data.path().join(dir).join("shop-1/shop");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(copy.join("graphrt.yaml"), "name: x\n").unwrap();
        let copy = std::fs::canonicalize(copy).unwrap();
        assert_eq!(discard_any_copy(data.path(), &copy, &[]), DiscardOutcome::Removed, "{dir}");
        assert!(!data.path().join(dir).join("shop-1").exists());
    }
    let elsewhere = data.path().join("projects/mine");
    std::fs::create_dir_all(&elsewhere).unwrap();
    assert_eq!(discard_any_copy(data.path(), &elsewhere, &[]), DiscardOutcome::NotACopy);
    assert!(elsewhere.exists());
}

#[tokio::test]
async fn a_project_with_links_in_it_is_still_read_from_an_upload_and_from_github() {
    // A repository with a few links beside its project (like Graphrt's own sdk folders).
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file("repo-main/examples/graphrt.yaml", SimpleFileOptions::default()).unwrap();
    writer.write_all(b"workflows: workflows\n").unwrap();
    writer.start_file("repo-main/examples/workflows/hello.yaml", SimpleFileOptions::default()).unwrap();
    writer.write_all(b"version: '1'\nname: hello\ngraph:\n  nodes: []\n").unwrap();
    writer
        .add_symlink("repo-main/sdk/swift/ffi.swift", "../../../target/ffi.swift", SimpleFileOptions::default())
        .unwrap();
    writer.add_symlink("repo-main/latest", "/", SimpleFileOptions::default()).unwrap();
    let bytes = writer.finish().unwrap().into_inner();
    let work = tempfile::tempdir().unwrap();

    let outcome = github::download_project(
        &source(None, Some("examples")),
        &work.path().join("github"),
        &OneAnswer::new(Ok(bytes.clone())),
    )
    .await;
    let CloneOutcome::Cloned { folder, .. } = outcome else { panic!("{outcome:?}") };
    assert!(Path::new(&folder).join("workflows/hello.yaml").is_file());
    assert!(!Path::new(&folder).ancestors().any(|dir| dir.join("latest").exists()));

    let upload = work.path().join("repo.zip");
    std::fs::write(&upload, bytes).unwrap();
    let outcome = github::unpack_project_zip(&upload, "repo.zip", &work.path().join("uploaded")).await;
    // The project is in a folder of the zip, so an upload (no folder to name) finds none at its top.
    assert_eq!(outcome, CloneOutcome::Failed { reason: CloneFailure::NoProject, detail: None });
    assert_eq!(std::fs::read_dir(work.path().join("uploaded")).unwrap().count(), 0);
}
