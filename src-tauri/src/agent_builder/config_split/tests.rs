#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value as Json};

use super::folder::{self, FolderError};
use super::*;

/// The drafts the builder wrote in its evaluations (synthetic data, no customer information):
/// the 28 different ones of the 54 saved drafts, the others are copies.
fn fixtures() -> Vec<(String, Json)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent_builder/config_split/fixtures");
    let mut found: Vec<(String, Json)> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "yaml"))
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, serde_saphyr::from_str::<Json>(&text).unwrap())
        })
        .collect();
    found.sort_by(|left, right| left.0.cmp(&right.0));
    found
}

fn sql_of(lines: usize) -> String {
    (0..lines).map(|line| format!("SELECT {line} AS c{line}")).collect::<Vec<_>>().join("\n")
}

fn long_rule() -> String {
    "Write short, confident sentences. Every claim carries its number. No semicolons. ".repeat(6)
}

fn workflow(nodes: Json) -> Json {
    json!({"name": "w", "graph": {"nodes": nodes, "edges": []}})
}

fn report_document() -> Json {
    workflow(json!([
        {"id": "start", "type": "start"},
        {"id": "numbers", "type": "duckdb.query", "tables": {"raw": "data/raw.csv"},
         "queries": [{"name": "by_country", "sql": sql_of(9)}, {"name": "tiny", "sql": "SELECT 1"}],
         "sql": sql_of(7)},
        {"id": "write", "type": "llm", "prompt_template": [
            {"role": "system", "text": long_rule()},
            {"role": "user", "text": "Month: {{#start.month#}}"}],
         "revise": {"max_rounds": 2, "message": {"text": long_rule()}}}
    ]))
}

// ---- the fixtures: 28 drafts ----

#[test]
fn every_saved_draft_joins_back_to_itself() {
    let drafts = fixtures();
    assert_eq!(drafts.len(), 28, "the fixtures are the 28 different drafts of the 54 saved ones");
    for (name, document) in &drafts {
        let split = split(document, &PathMap::default()).unwrap();
        let joined = join(&split.document, &split.files).unwrap();
        assert_eq!(&joined, document, "{name}: join(split(d)) differs from d");
    }
}

#[test]
fn a_draft_survives_the_yaml_the_folder_holds() {
    // What reaches the disk is YAML text: split, write as YAML, read back, join.
    for (name, document) in &fixtures() {
        let split = split(document, &PathMap::default()).unwrap();
        let text = serde_saphyr::to_string(&split.document).unwrap();
        let reread: Json = serde_saphyr::from_str(&text).unwrap();
        assert_eq!(join(&reread, &split.files).unwrap(), *document, "{name}");
    }
}

#[test]
fn splitting_again_with_its_own_map_changes_nothing() {
    for (name, document) in &fixtures() {
        let first = split(document, &PathMap::default()).unwrap();
        let again = split(document, &first.path_map).unwrap();
        assert_eq!(again, first, "{name}");
        // The joined document splits to the same files too (a revision starts from the join).
        let joined = join(&first.document, &first.files).unwrap();
        assert_eq!(split(&joined, &first.path_map).unwrap(), first, "{name}");
    }
}

#[test]
fn most_saved_drafts_become_a_project_and_every_file_is_safe() {
    let mut projects = 0;
    for (name, document) in &fixtures() {
        let split = split(document, &PathMap::default()).unwrap();
        if split.layout == Layout::Single {
            assert!(split.files.is_empty() && &split.document == document, "{name}");
            continue;
        }
        projects += 1;
        assert!(!split.files.is_empty(), "{name}");
        for (path, text) in &split.files {
            assert!(paths::check(path).is_ok(), "{name}: {path}");
            assert!(
                path.starts_with("metrics/") && path.ends_with(".sql")
                    || path.starts_with("rules/") && path.ends_with(".md")
            );
            assert!(!text.trim().is_empty());
        }
        // The files the document names are exactly the files made.
        let named: Vec<String> = referenced_files(&split.document).unwrap();
        assert_eq!(named, split.files.keys().cloned().collect::<Vec<_>>(), "{name}");
        // The document keeps no long query or long instruction.
        for slot in slots(&split.document).unwrap() {
            assert!(!slot.over_threshold(), "{name}: {} stayed inline", slot.key);
        }
    }
    assert!(projects >= 20, "only {projects} of 28 drafts became a project");
}

#[test]
fn a_joined_draft_is_the_workflow_graphrt_reads() {
    // The same checks the app runs on a draft see the joined document as the original.
    for (name, document) in fixtures().iter().take(8) {
        let split = split(document, &PathMap::default()).unwrap();
        let joined = join(&split.document, &split.files).unwrap();
        let original = crate::flow::summarize_flow(&serde_saphyr::to_string(document).unwrap());
        let rejoined = crate::flow::summarize_flow(&serde_saphyr::to_string(&joined).unwrap());
        assert_eq!(format!("{original:?}"), format!("{rejoined:?}"), "{name}");
    }
}

// ---- when something is split ----

#[test]
fn a_greeting_agent_stays_one_document() {
    let greeting = workflow(json!([
        {"id": "start", "type": "start"},
        {"id": "hi", "type": "llm", "prompt_template": [
            {"role": "system", "text": "Greet the customer warmly in their language and ask how you can help."}]}
    ]));
    let split = split(&greeting, &PathMap::default()).unwrap();
    assert_eq!(split.layout, Layout::Single);
    assert!(split.files.is_empty());
    assert_eq!(split.document, greeting);
    assert!(split.path_map.is_empty());
}

#[test]
fn one_long_persona_alone_does_not_make_a_folder() {
    let persona =
        workflow(json!([{"id": "chat", "type": "llm", "prompt_template": [{"role": "system", "text": long_rule()}]}]));
    assert_eq!(split(&persona, &PathMap::default()).unwrap().layout, Layout::Single);
}

#[test]
fn one_long_instruction_makes_a_folder_when_the_agent_has_a_sql_step() {
    let report = workflow(json!([
        {"id": "numbers", "type": "duckdb.query", "sql": "SELECT 1"},
        {"id": "write", "type": "llm", "prompt_template": [{"role": "user", "text": long_rule()}]}
    ]));
    let split = split(&report, &PathMap::default()).unwrap();
    assert_eq!(split.layout, Layout::Project);
    assert_eq!(split.files.keys().collect::<Vec<_>>(), ["rules/write-user.md"]);
    assert_eq!(join(&split.document, &split.files).unwrap(), report);
    // No SQL step and a short instruction: still one document.
    let short = workflow(json!([
        {"id": "numbers", "type": "duckdb.query", "sql": "SELECT 1"},
        {"id": "write", "type": "llm", "prompt_template": [{"role": "user", "text": "Write it."}]}
    ]));
    assert_eq!(super::split(&short, &PathMap::default()).unwrap().layout, Layout::Single);
}

#[test]
fn one_long_query_makes_a_folder_and_then_long_instructions_follow() {
    let split = split(&report_document(), &PathMap::default()).unwrap();
    assert_eq!(split.layout, Layout::Project);
    assert_eq!(
        split.files.keys().map(String::as_str).collect::<Vec<_>>(),
        ["metrics/by_country.sql", "metrics/numbers.sql", "rules/write-revise.md", "rules/write-system.md"]
    );
    let write = &split.document["graph"]["nodes"][2];
    assert_eq!(write["prompt_template"][0], json!({"role": "system", "file": "../rules/write-system.md"}));
    assert_eq!(write["prompt_template"][1]["text"], "Month: {{#start.month#}}");
    assert_eq!(write["revise"]["message"], json!({"file": "../rules/write-revise.md"}));
    let numbers = &split.document["graph"]["nodes"][1];
    assert_eq!(numbers["queries"][0], json!({"name": "by_country", "file": "metrics/by_country.sql"}));
    assert_eq!(numbers["queries"][1], json!({"name": "tiny", "sql": "SELECT 1"}));
    assert_eq!(numbers["file"], "metrics/numbers.sql");
    assert!(numbers.get("sql").is_none());
}

#[test]
fn two_long_instructions_make_a_folder_without_any_sql() {
    let rules = workflow(json!([
        {"id": "a", "type": "llm", "prompt_template": [{"role": "system", "text": long_rule()}]},
        {"id": "b", "type": "llm", "prompt_template": [{"role": "system", "text": long_rule()}]}
    ]));
    let split = split(&rules, &PathMap::default()).unwrap();
    assert_eq!(split.layout, Layout::Project);
    assert_eq!(split.files.len(), 2);
}

#[test]
fn the_thresholds_are_lines_for_sql_and_characters_or_lines_for_instructions() {
    let at = |sql: usize| {
        split(&workflow(json!([{"id": "n", "type": "duckdb.query", "sql": sql_of(sql)}])), &PathMap::default()).unwrap()
    };
    assert_eq!(at(SQL_MIN_LINES).layout, Layout::Single);
    assert_eq!(at(SQL_MIN_LINES + 1).layout, Layout::Project);
    // Blank lines do not count.
    let padded = format!("{}\n\n\n", sql_of(SQL_MIN_LINES));
    assert_eq!(
        split(&workflow(json!([{"id": "n", "type": "duckdb.query", "sql": padded}])), &PathMap::default())
            .unwrap()
            .layout,
        Layout::Single
    );
    let rule = |text: String| Slot {
        owner: String::new(),
        key: String::new(),
        kind: FileKind::Rule,
        stem: String::new(),
        fallback_stem: String::new(),
        text,
    };
    assert!(!rule("x".repeat(PROMPT_MIN_CHARS)).over_threshold());
    assert!(rule("x".repeat(PROMPT_MIN_CHARS + 1)).over_threshold());
    assert!(!rule("a\n".repeat(PROMPT_MIN_LINES)).over_threshold());
    assert!(rule("a\n".repeat(PROMPT_MIN_LINES + 1)).over_threshold());
}

#[test]
fn text_that_graphrt_would_change_stays_inline() {
    let with_comment = format!("<!-- keep -->{}", long_rule());
    let document = workflow(json!([
        {"id": "n", "type": "duckdb.query", "sql": sql_of(9)},
        {"id": "a", "type": "llm", "prompt_template": [{"role": "system", "text": with_comment}]},
        {"id": "b", "type": "llm", "prompt_template": [{"role": "system", "text": "  \n "}]}
    ]));
    let split = split(&document, &PathMap::default()).unwrap();
    assert_eq!(split.files.keys().collect::<Vec<_>>(), ["metrics/n.sql"]);
    assert_eq!(split.document["graph"]["nodes"][1]["prompt_template"][0]["text"], with_comment);
}

#[test]
fn guards_and_data_contracts_never_leave_the_workflow() {
    let document = workflow(json!([{
        "id": "numbers", "type": "duckdb.query",
        "tables": {"raw": {"path": "{{#start.dir#}}/raw.csv", "hash_columns": ["customer_email", "phone"],
                           "columns": ["month", "df", "gmv"], "optional": true}},
        "sql": sql_of(9)
    }, {
        "id": "write", "type": "llm",
        "revise": {"checks": {"forbid": [{"name": "semicolon", "text": ";"}], "require": [["a", "b"]]}}
    }]));
    let split = split(&document, &PathMap::default()).unwrap();
    assert_eq!(split.document["graph"]["nodes"][0]["tables"], document["graph"]["nodes"][0]["tables"]);
    assert_eq!(split.document["graph"]["nodes"][1], document["graph"]["nodes"][1]);
}

#[test]
fn config_under_data_is_read_like_config_on_the_node() {
    let document = workflow(json!([{"id": "n", "data": {"type": "duckdb.query", "sql": sql_of(9)}}]));
    let split = split(&document, &PathMap::default()).unwrap();
    assert_eq!(split.document["graph"]["nodes"][0]["data"]["file"], "metrics/n.sql");
    assert_eq!(join(&split.document, &split.files).unwrap(), document);
}

#[test]
fn a_file_the_model_wrote_itself_is_joined_and_left_alone_by_split() {
    let own = workflow(json!([
        {"id": "n", "type": "duckdb.query", "file": "metrics/mine.sql", "sql_note": 1},
        {"id": "w", "type": "llm", "prompt_template": [{"role": "system", "file": "../rules/mine.md"}]}
    ]));
    let split = split(&own, &PathMap::default()).unwrap();
    assert_eq!(split.layout, Layout::Single);
    let files = BTreeMap::from([
        ("metrics/mine.sql".to_owned(), "SELECT 1".to_owned()),
        ("rules/mine.md".to_owned(), "Be brief.".to_owned()),
    ]);
    let joined = join(&own, &files).unwrap();
    assert_eq!(joined["graph"]["nodes"][0]["sql"], "SELECT 1");
    assert!(joined["graph"]["nodes"][0].get("file").is_none());
    assert_eq!(joined["graph"]["nodes"][1]["prompt_template"][0]["text"], "Be brief.");
    assert_eq!(referenced_files(&own).unwrap(), ["metrics/mine.sql", "rules/mine.md"]);
}

// ---- stable names ----

#[test]
fn the_same_text_keeps_its_file_when_the_document_changes_around_it() {
    let first = split(&report_document(), &PathMap::default()).unwrap();
    let mut revised = report_document();
    revised["graph"]["nodes"][1]["queries"][0]["sql"] = json!(format!("{}\nORDER BY 1", sql_of(9)));
    revised["graph"]["nodes"]
        .as_array_mut()
        .unwrap()
        .insert(1, json!({"id": "extra", "type": "duckdb.query", "sql": sql_of(8)}));
    let second = split(&revised, &first.path_map).unwrap();
    for (key, path) in &first.path_map.0 {
        assert_eq!(second.path_map.0.get(key), Some(path), "{key} moved");
    }
    assert_eq!(second.files["metrics/by_country.sql"], format!("{}\nORDER BY 1", sql_of(9)));
    assert_eq!(second.files["metrics/extra.sql"], sql_of(8));
}

#[test]
fn a_text_that_became_a_file_stays_one_when_it_gets_short() {
    let first = split(&report_document(), &PathMap::default()).unwrap();
    let mut shorter = report_document();
    shorter["graph"]["nodes"][1]["queries"][0]["sql"] = json!("SELECT 1");
    shorter["graph"]["nodes"][2]["prompt_template"][0]["text"] = json!("Be brief.");
    let second = split(&shorter, &first.path_map).unwrap();
    assert_eq!(second.files["metrics/by_country.sql"], "SELECT 1");
    assert_eq!(second.files["rules/write-system.md"], "Be brief.");
    assert_eq!(join(&second.document, &second.files).unwrap(), shorter);
    // Without the map the same document would put them back inline.
    assert!(!split_files(&shorter).contains(&"metrics/by_country.sql".to_owned()));
}

fn split_files(document: &Json) -> Vec<String> {
    split(document, &PathMap::default()).unwrap().files.into_keys().collect()
}

#[test]
fn a_new_text_never_takes_the_file_of_a_text_that_stays() {
    // `a` is gone from the map's first position; a new query called `a` must not take `b`'s file.
    let first = split(
        &workflow(json!([{"id": "n", "type": "duckdb.query", "queries": [
        {"name": "a", "sql": sql_of(8)}, {"name": "b", "sql": sql_of(9)}]}])),
        &PathMap::default(),
    )
    .unwrap();
    let second = split(
        &workflow(json!([{"id": "n", "type": "duckdb.query", "queries": [
        {"name": "c", "sql": sql_of(8)}, {"name": "b", "sql": sql_of(9)}]}])),
        &first.path_map,
    )
    .unwrap();
    assert_eq!(second.path_map.0["n/query/b"], first.path_map.0["n/query/b"]);
    assert_eq!(second.path_map.0["n/query/c"], "metrics/c.sql");
    assert!(!second.files.contains_key("metrics/a.sql"));
}

#[test]
fn names_that_collide_get_distinct_files() {
    let document = workflow(json!([
        {"id": "numbers", "type": "duckdb.query", "sql": sql_of(8), "queries": [{"name": "numbers", "sql": sql_of(9)}, {"name": "numbers", "sql": sql_of(10)}]},
        {"id": "numbers", "type": "duckdb.query", "sql": sql_of(11)}
    ]));
    let split = split(&document, &PathMap::default()).unwrap();
    assert_eq!(split.files.len(), 4);
    assert_eq!(join(&split.document, &split.files).unwrap(), document);
}

#[test]
fn a_path_map_read_from_storage_is_not_trusted() {
    let hostile = PathMap(BTreeMap::from([
        ("n/sql".to_owned(), "../../etc/passwd".to_owned()),
        ("n/query/q".to_owned(), "rules/wrong-folder.md".to_owned()),
    ]));
    let document = workflow(
        json!([{"id": "n", "type": "duckdb.query", "sql": sql_of(9), "queries": [{"name": "q", "sql": "SELECT 1"}]}]),
    );
    let split = split(&document, &hostile).unwrap();
    assert_eq!(split.files.keys().collect::<Vec<_>>(), ["metrics/n.sql", "metrics/q.sql"]);
}

#[test]
fn names_are_plain_ascii_whatever_the_step_is_called() {
    assert_eq!(paths::slug("Per Country / 2026"), "per_country_2026");
    assert_eq!(paths::slug("../../etc/passwd"), "etc_passwd");
    assert_eq!(paths::slug(""), "step");
    assert_eq!(paths::slug("日本語"), "step");
    assert_eq!(paths::slug("con"), "con_");
    assert_eq!(paths::slug("report-system"), "report-system");
    assert_eq!(paths::slug(&"a".repeat(200)).len(), 48);
    let document = workflow(json!([{"id": "../../Évil step", "type": "duckdb.query", "sql": sql_of(9)}]));
    let split = split(&document, &PathMap::default()).unwrap();
    assert_eq!(split.files.keys().collect::<Vec<_>>(), ["metrics/vil_step.sql"]);
}

// ---- limits ----

#[test]
fn files_over_the_limits_are_refused() {
    let tiny = Limits { sql_bytes: 100, rule_bytes: 100, total_bytes: 150, files: 2 };
    let big_sql = workflow(json!([{"id": "n", "type": "duckdb.query", "sql": sql_of(30)}]));
    assert!(matches!(split_with_limits(&big_sql, &PathMap::default(), &tiny), Err(SplitError::FileTooLarge { .. })));
    let many = workflow(json!([
        {"id": "a", "type": "duckdb.query", "sql": sql_of(7)},
        {"id": "b", "type": "duckdb.query", "sql": sql_of(7)},
        {"id": "c", "type": "duckdb.query", "sql": sql_of(7)}
    ]));
    let roomy = Limits { sql_bytes: 1000, rule_bytes: 1000, total_bytes: 10_000, files: 2 };
    assert_eq!(
        split_with_limits(&many, &PathMap::default(), &roomy),
        Err(SplitError::TooManyFiles { count: 3, max: 2 })
    );
    let heavy = Limits { sql_bytes: 1000, rule_bytes: 1000, total_bytes: 100, files: 10 };
    assert!(matches!(split_with_limits(&many, &PathMap::default(), &heavy), Err(SplitError::TooBig { .. })));
    assert_eq!(split(&json!({"graph": {}}), &PathMap::default()), Err(SplitError::NotAWorkflow));
}

#[test]
fn a_file_over_the_limit_is_refused_when_joining_too() {
    let split = split(&report_document(), &PathMap::default()).unwrap();
    let tiny = Limits { sql_bytes: 10, ..LIMITS };
    assert!(matches!(join_with_limits(&split.document, &split.files, &tiny), Err(JoinError::FileTooLarge { .. })));
}

// ---- paths ----

fn document_naming(sql_file: &str, rule_file: &str) -> Json {
    workflow(json!([
        {"id": "n", "type": "duckdb.query", "file": sql_file},
        {"id": "w", "type": "llm", "prompt_template": [{"role": "system", "file": rule_file}]}
    ]))
}

#[test]
fn a_file_named_outside_the_project_is_refused_when_joining() {
    let files = BTreeMap::from([
        ("metrics/a.sql".to_owned(), "SELECT 1".to_owned()),
        ("rules/a.md".to_owned(), "x".to_owned()),
    ]);
    let attacks_sql = [
        "../metrics/a.sql",
        "../../etc/passwd",
        "/etc/passwd",
        "C:/windows/system.sql",
        "c:\\a.sql",
        "metrics\\a.sql",
        "metrics/../../a.sql",
        "~/a.sql",
        ".hidden/a.sql",
        "metrics/.a.sql",
        "metrics//a.sql",
        "",
        "metrics/\0.sql",
        "metrics/a\n.sql",
        "metrics/",
        "..",
    ];
    for attack in attacks_sql {
        let result = join(&document_naming(attack, "../rules/a.md"), &files);
        assert!(matches!(result, Err(JoinError::Unsafe { .. })), "{attack:?} gave {result:?}");
        assert!(
            matches!(referenced_files(&document_naming(attack, "../rules/a.md")), Err(JoinError::Unsafe { .. })),
            "{attack:?}"
        );
    }
    let attacks_rule = [
        "../../rules/a.md",
        "../../../etc/passwd",
        "/rules/a.md",
        "rules/a.md",
        "../rules/../../a.md",
        "../.git/config",
    ];
    for attack in attacks_rule {
        let result = join(&document_naming("metrics/a.sql", attack), &files);
        assert!(result.is_err(), "{attack:?} gave {result:?}");
    }
    assert!(join(&document_naming("metrics/a.sql", "../rules/a.md"), &files).is_ok());
}

#[test]
fn a_prompt_file_is_read_from_the_workflow_folder() {
    // `rules/a.md` named from `workflows/` needs the `../`; `rules/a.md` alone is `workflows/rules/a.md`.
    let files = BTreeMap::from([("rules/a.md".to_owned(), "x".to_owned())]);
    assert!(matches!(
        join(&document_naming("metrics/a.sql", "rules/a.md"), &files),
        Err(JoinError::PromptFile(_)) | Err(JoinError::Missing { .. })
    ));
}

#[test]
fn the_wrong_kind_and_a_missing_file_are_said() {
    let files = BTreeMap::from([
        ("metrics/a.sql".to_owned(), "SELECT 1".to_owned()),
        ("rules/a.md".to_owned(), "x".to_owned()),
    ]);
    assert!(matches!(join(&document_naming("rules/a.md", "../rules/a.md"), &files), Err(JoinError::WrongKind { .. })));
    assert!(matches!(
        join(&document_naming("metrics/nope.sql", "../rules/a.md"), &files),
        Err(JoinError::Missing { .. })
    ));
    assert!(matches!(
        join(&document_naming("metrics/a.sql", "../rules/nope.md"), &files),
        Err(JoinError::Missing { .. })
    ));
    assert!(matches!(
        join(&document_naming("metrics/a.sql", "../metrics/a.sql"), &files),
        Err(JoinError::WrongKind { .. })
    ));
    assert!(matches!(join(&json!({"x": 1}), &files), Err(JoinError::NotAWorkflow)));
}

#[test]
fn resolve_climbs_only_inside_the_project() {
    assert_eq!(paths::resolve("workflows", "../rules/a.md").unwrap(), "rules/a.md");
    assert_eq!(paths::resolve("", "metrics/./a.sql").unwrap(), "metrics/a.sql");
    assert_eq!(paths::resolve("workflows", "../../a.md"), Err(PathProblem::Escapes));
    assert_eq!(paths::resolve("", "/a.md"), Err(PathProblem::Absolute));
    assert_eq!(paths::resolve("", "a/.b"), Err(PathProblem::Hidden));
    assert_eq!(paths::resolve("", &format!("{}.sql", "a".repeat(70))), Err(PathProblem::BadCharacter));
}

// ---- the folder ----

fn project_files() -> BTreeMap<String, String> {
    split(&report_document(), &PathMap::default()).unwrap().files
}

#[test]
fn files_are_written_and_read_back_exactly() {
    let root = tempfile::tempdir().unwrap();
    let files = project_files();
    folder::write_files(root.path(), &files, &[]).unwrap();
    let names: Vec<String> = files.keys().cloned().collect();
    assert_eq!(folder::read_files(root.path(), &names).unwrap(), files);
    // No staging file is left behind.
    for entry in walk(root.path()) {
        assert!(!entry.to_string_lossy().contains(".tmp-"), "{entry:?}");
    }
    // A file that is not there is left out, and the join then says which one.
    let more = [names.clone(), vec!["metrics/missing.sql".to_owned()]].concat();
    assert_eq!(folder::read_files(root.path(), &more).unwrap().len(), names.len());
}

#[test]
fn stale_files_go_and_empty_folders_with_them() {
    let root = tempfile::tempdir().unwrap();
    folder::write_files(root.path(), &project_files(), &[]).unwrap();
    std::fs::write(root.path().join("notes.txt"), "mine").unwrap();
    let only_rules: BTreeMap<String, String> =
        project_files().into_iter().filter(|(path, _)| path.starts_with("rules/")).collect();
    let stale: Vec<String> = project_files().into_keys().collect();
    folder::write_files(root.path(), &only_rules, &stale).unwrap();
    assert!(!root.path().join("metrics").exists());
    assert!(root.path().join("rules/write-system.md").is_file());
    assert_eq!(
        std::fs::read_to_string(root.path().join("notes.txt")).unwrap(),
        "mine",
        "files the project does not own are left"
    );
}

#[test]
fn a_failed_write_leaves_the_folder_as_it_was() {
    let root = tempfile::tempdir().unwrap();
    let first = BTreeMap::from([("metrics/a.sql".to_owned(), "SELECT 1".to_owned())]);
    folder::write_files(root.path(), &first, &[]).unwrap();
    // `rules` is a file, so `rules/b.md` cannot be made: nothing of the new set may land.
    std::fs::write(root.path().join("rules"), "i am a file").unwrap();
    let second = BTreeMap::from([
        ("metrics/a.sql".to_owned(), "SELECT 2".to_owned()),
        ("rules/b.md".to_owned(), "x".to_owned()),
    ]);
    assert!(folder::write_files(root.path(), &second, &[]).is_err());
    assert_eq!(std::fs::read_to_string(root.path().join("metrics/a.sql")).unwrap(), "SELECT 1");
    assert!(!walk(root.path()).iter().any(|path| path.to_string_lossy().contains(".tmp-")));
}

#[test]
fn a_path_that_is_not_safe_stops_everything_before_a_byte_is_written() {
    let root = tempfile::tempdir().unwrap();
    for bad in ["../escape.sql", "/tmp/escape.sql", "metrics/../../escape.sql", ".git/config", "a\\b.sql", ""] {
        let files =
            BTreeMap::from([("metrics/ok.sql".to_owned(), "SELECT 1".to_owned()), (bad.to_owned(), "x".to_owned())]);
        assert!(matches!(folder::write_files(root.path(), &files, &[]), Err(FolderError::Unsafe { .. })), "{bad:?}");
        assert!(
            matches!(folder::read_files(root.path(), &[bad.to_owned()]), Err(FolderError::Unsafe { .. })),
            "{bad:?}"
        );
    }
    assert!(walk(root.path()).is_empty(), "something was written: {:?}", walk(root.path()));
    assert!(!root.path().parent().unwrap().join("escape.sql").exists());
    let hostile_stale = vec!["../outside.sql".to_owned()];
    assert!(matches!(
        folder::write_files(root.path(), &BTreeMap::new(), &hostile_stale),
        Err(FolderError::Unsafe { .. })
    ));
}

#[test]
fn a_missing_project_folder_is_an_error() {
    let root = tempfile::tempdir().unwrap();
    let gone = root.path().join("gone");
    assert!(matches!(folder::write_files(&gone, &BTreeMap::new(), &[]), Err(FolderError::NoFolder(_))));
    assert!(matches!(folder::read_files(&gone, &[]), Err(FolderError::NoFolder(_))));
}

#[test]
fn files_over_the_limits_or_not_text_are_refused_when_read() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("metrics")).unwrap();
    std::fs::write(root.path().join("metrics/big.sql"), "x".repeat(2000)).unwrap();
    std::fs::write(root.path().join("metrics/bin.sql"), [0xff_u8, 0xfe, 0x00]).unwrap();
    std::fs::create_dir(root.path().join("metrics/dir.sql")).unwrap();
    let tiny = Limits { sql_bytes: 1000, ..LIMITS };
    let read = |name: &str| folder::read_files_with_limits(root.path(), &[name.to_owned()], &tiny);
    assert!(matches!(read("metrics/big.sql"), Err(FolderError::TooLarge { .. })));
    assert!(matches!(read("metrics/bin.sql"), Err(FolderError::NotText(_))));
    assert!(matches!(read("metrics/dir.sql"), Err(FolderError::NotAFile(_))));
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::symlink;

    use super::*;

    fn outside() -> (tempfile::TempDir, PathBuf) {
        let elsewhere = tempfile::tempdir().unwrap();
        let secret = elsewhere.path().join("secret.sql");
        std::fs::write(&secret, "SELECT 'secret'").unwrap();
        (elsewhere, secret)
    }

    #[test]
    fn a_link_to_a_file_outside_is_not_read() {
        let root = tempfile::tempdir().unwrap();
        let (_keep, secret) = outside();
        std::fs::create_dir(root.path().join("metrics")).unwrap();
        symlink(&secret, root.path().join("metrics/a.sql")).unwrap();
        assert!(matches!(folder::read_files(root.path(), &["metrics/a.sql".to_owned()]), Err(FolderError::Link(_))));
    }

    #[test]
    fn a_link_to_a_folder_outside_is_not_followed_to_read_or_write() {
        let root = tempfile::tempdir().unwrap();
        let (keep, _secret) = outside();
        symlink(keep.path(), root.path().join("metrics")).unwrap();
        assert!(matches!(
            folder::read_files(root.path(), &["metrics/secret.sql".to_owned()]),
            Err(FolderError::Link(_))
        ));
        let files = BTreeMap::from([("metrics/new.sql".to_owned(), "SELECT 1".to_owned())]);
        assert!(matches!(folder::write_files(root.path(), &files, &[]), Err(FolderError::Link(_))));
        assert!(!keep.path().join("new.sql").exists());
    }

    #[test]
    fn writing_over_a_link_does_not_write_through_it() {
        let root = tempfile::tempdir().unwrap();
        let (_keep, secret) = outside();
        std::fs::create_dir(root.path().join("metrics")).unwrap();
        symlink(&secret, root.path().join("metrics/a.sql")).unwrap();
        let files = BTreeMap::from([("metrics/a.sql".to_owned(), "SELECT 'changed'".to_owned())]);
        assert!(matches!(folder::write_files(root.path(), &files, &[]), Err(FolderError::Link(_))));
        assert_eq!(std::fs::read_to_string(&secret).unwrap(), "SELECT 'secret'");
    }

    #[test]
    fn a_stale_link_is_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let (_keep, secret) = outside();
        std::fs::create_dir(root.path().join("metrics")).unwrap();
        symlink(&secret, root.path().join("metrics/a.sql")).unwrap();
        let result = folder::write_files(root.path(), &BTreeMap::new(), &["metrics/a.sql".to_owned()]);
        assert!(matches!(result, Err(FolderError::Link(_))));
        assert!(secret.exists());
    }

    #[test]
    fn the_project_folder_itself_may_be_reached_through_a_link() {
        // The folder is the person's choice; only what is below it is refused.
        let real = tempfile::tempdir().unwrap();
        let holder = tempfile::tempdir().unwrap();
        let through = holder.path().join("project");
        symlink(real.path(), &through).unwrap();
        let files = BTreeMap::from([("metrics/a.sql".to_owned(), "SELECT 1".to_owned())]);
        folder::write_files(&through, &files, &[]).unwrap();
        assert!(real.path().join("metrics/a.sql").is_file());
    }
}

fn walk(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(current) = pending.pop() {
        for entry in std::fs::read_dir(&current).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path.clone());
            }
            found.push(path);
        }
    }
    found.sort();
    found
}

// ---- generated documents ----

/// A small deterministic generator (xorshift): the same documents on every run, no dependency.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const WORDS: &[&str] = &[
    "SELECT",
    "a",
    "b.c",
    "'x'",
    "\"Q\"",
    "{{#start.month#}}",
    "$month",
    "é",
    "日本",
    "😀",
    "\t",
    "--",
    "/*",
    ";",
    "\\",
    "{",
    "}",
    ":",
    "'",
    "<",
    "-->",
];
const IDS: &[&str] =
    &["numbers", "n", "../x", "con", "", "Évil", "a/b", "a b", "write", "..", ".hidden", "日本", "nul", "A_B-c"];
const ROLES: &[&str] = &["system", "user", "assistant"];

fn random_text(random: &mut Random, lines: usize) -> String {
    let mut text = String::new();
    for line in 0..lines {
        let words = 1 + random.below(6);
        let row: Vec<&str> = (0..words).map(|_| random.pick(WORDS)).collect();
        text.push_str(&row.join(" "));
        if line + 1 < lines || random.below(2) == 0 {
            text.push_str(if random.below(5) == 0 { "\r\n" } else { "\n" });
        }
    }
    text
}

fn random_text_up_to(random: &mut Random, lines: usize) -> String {
    let lines = random.below(lines);
    random_text(random, lines)
}

fn random_document(random: &mut Random) -> Json {
    let mut nodes = Vec::new();
    for position in 0..1 + random.below(6) {
        let id = random.pick(IDS).to_owned();
        let id = if random.below(3) == 0 { format!("{id}{position}") } else { id };
        let mut config = json!({"type": if random.below(2) == 0 { "duckdb.query" } else { "llm" }});
        if config["type"] == "duckdb.query" {
            if random.below(2) == 0 {
                config["sql"] = json!(random_text_up_to(random, 14));
            }
            let queries: Vec<Json> = (0..random.below(4))
                .map(|_| {
                    let mut query = json!({"sql": random_text_up_to(random, 14)});
                    if random.below(4) != 0 {
                        query["name"] = json!(random.pick(IDS));
                    }
                    query
                })
                .collect();
            if !queries.is_empty() {
                config["queries"] = json!(queries);
            }
        }
        if random.below(2) == 0 {
            let messages: Vec<Json> = (0..1 + random.below(3))
                .map(|_| json!({"role": random.pick(ROLES), "text": random_text_up_to(random, 14)}))
                .collect();
            config["prompt_template"] = json!(messages);
            if random.below(3) == 0 {
                config["revise"] = json!({"message": {"text": random_text_up_to(random, 12)}});
            }
        }
        nodes.push(match random.below(3) {
            0 => json!({"id": id, "data": config}),
            _ => {
                let mut node = config;
                node["id"] = json!(id);
                node
            }
        });
    }
    workflow(json!(nodes))
}

#[test]
fn generated_documents_join_back_and_every_path_is_safe() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut projects = 0;
    for round in 0..3000 {
        let document = random_document(&mut random);
        let split = match split(&document, &PathMap::default()) {
            Ok(split) => split,
            Err(error) => panic!("round {round}: {error}\n{document:#}"),
        };
        let joined = join(&split.document, &split.files);
        assert_eq!(joined.as_ref().ok(), Some(&document), "round {round}: {joined:?}\n{document:#}");
        for path in split.files.keys() {
            assert!(paths::check(path).is_ok(), "round {round}: {path}");
            assert!(
                paths::is_name_for(FileKind::Sql, path) || paths::is_name_for(FileKind::Rule, path),
                "round {round}: {path}"
            );
        }
        assert_eq!(split.layout == Layout::Project, !split.files.is_empty(), "round {round}");
        if split.layout == Layout::Project {
            projects += 1;
            assert_eq!(
                referenced_files(&split.document).unwrap(),
                split.files.keys().cloned().collect::<Vec<_>>(),
                "round {round}"
            );
        }
        // The same document, split again with the map, gives the same files under the same names.
        let again = super::split(&document, &split.path_map).unwrap();
        assert_eq!(again, split, "round {round}");
    }
    assert!(projects > 300, "the generator made only {projects} projects");
}

#[test]
fn generated_revisions_keep_the_file_of_every_text_that_stays() {
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    for round in 0..1000 {
        let document = random_document(&mut random);
        let first = split(&document, &PathMap::default()).unwrap();
        // Revision: every long text gets one more line.
        let mut revised = document.clone();
        let pointers: Vec<String> =
            slots(&revised).unwrap().into_iter().map(|slot| format!("{}/{}", slot.owner, slot.field())).collect();
        for pointer in pointers {
            if let Some(Json::String(text)) = revised.pointer_mut(&pointer) {
                text.push_str("\nSELECT 'more'");
            }
        }
        let second = split(&revised, &first.path_map).unwrap();
        for (key, path) in &first.path_map.0 {
            assert_eq!(second.path_map.0.get(key), Some(path), "round {round}: {key} moved");
        }
        assert_eq!(join(&second.document, &second.files).unwrap(), revised, "round {round}");
    }
}

#[test]
fn a_shorter_query_follows_the_long_ones_of_its_step_into_a_file() {
    // The retest's revision: five queries are files, and the new one has five lines.
    let step = |extra: Json| {
        let mut queries = vec![
            json!({"name": "long", "sql": sql_of(SQL_MIN_LINES + 3)}),
            json!({"name": "added", "sql": sql_of(SIBLING_SQL_MIN_LINES + 1)}),
            json!({"name": "tiny", "sql": sql_of(SIBLING_SQL_MIN_LINES - 1)}),
        ];
        queries.push(extra);
        workflow(json!([{"id": "facts", "type": "duckdb.query", "queries": queries}]))
    };
    let split = split(&step(json!({"name": "blank", "sql": "SELECT 1"})), &PathMap::default()).unwrap();
    assert_eq!(split.layout, Layout::Project);
    let paths: Vec<&String> = split.files.keys().collect();
    assert_eq!(paths.len(), 2, "the long query and the one beside it: {paths:?}");
    assert!(split.files.values().any(|text| text.lines().count() == SIBLING_SQL_MIN_LINES + 1));
    // The query under the sibling threshold stays in the workflow.
    let inline = split.document.pointer("/graph/nodes/0/queries/2/sql").and_then(Json::as_str);
    assert_eq!(inline, Some(sql_of(SIBLING_SQL_MIN_LINES - 1).as_str()));
}

#[test]
fn a_step_with_no_file_query_keeps_its_short_queries_inline() {
    let document = workflow(json!([{"id": "facts", "type": "duckdb.query", "queries": [
        {"name": "a", "sql": sql_of(SIBLING_SQL_MIN_LINES + 1)},
        {"name": "b", "sql": sql_of(SIBLING_SQL_MIN_LINES)}
    ]}]));
    assert_eq!(split(&document, &PathMap::default()).unwrap().layout, Layout::Single);
    // Another step's long query does not pull this one's.
    let two_steps = workflow(json!([
        {"id": "one", "type": "duckdb.query", "queries": [{"name": "a", "sql": sql_of(SIBLING_SQL_MIN_LINES + 1)}]},
        {"id": "two", "type": "duckdb.query", "queries": [{"name": "b", "sql": sql_of(SQL_MIN_LINES + 1)}]}
    ]));
    let split = split(&two_steps, &PathMap::default()).unwrap();
    assert_eq!(split.files.len(), 1);
}
