//! The use-case set of item 375 (`fixtures/use-cases`): nine jobs besides the monthly CRM deck, each with a prompt in turns,
//! example files, the answers the round gives to the app's questions, and a rubric of the same shape as p1 and p2 (nine
//! criteria of three points). No model is called here: these tests only keep the set whole, so that a round started from
//! `use-cases.json` (`GRAPHRT_ADV_PROMPTS`) does not stop on a file that is not made or a rubric that is missing a criterion.
//!
//! The files are made by `fixtures/use-cases/make_use_cases.py` (`--check` makes them and checks them).

use std::collections::BTreeSet;

use regex::Regex;
use serde_json::Value as Json;

const CASES: &str = include_str!("../../../fixtures/use-cases/use-cases.json");
const RUBRICS: &str = include_str!("../../../fixtures/use-cases/rubrics.json");
const MAKER: &str = include_str!("../../../fixtures/use-cases/make_use_cases.py");
const README: &str = include_str!("../../../fixtures/use-cases/README.md");

const IDS: [&str; 9] = ["uc02", "uc03", "uc04", "uc05", "uc06", "uc07", "uc08", "uc09", "uc10"];
const CRITERIA: [&str; 9] = ["a", "b", "c", "d", "e", "f", "g", "h", "i"];

fn parse(text: &str) -> Json {
    serde_json::from_str(text).expect("the fixture is valid JSON")
}

fn cases() -> Vec<Json> {
    parse(CASES).as_array().expect("use-cases.json is a list").clone()
}

fn text_of<'a>(case: &'a Json, key: &str) -> &'a str {
    case[key].as_str().unwrap_or_else(|| panic!("{} has no text `{key}`", case["id"]))
}

fn names_of(case: &Json, key: &str) -> Vec<String> {
    case[key]
        .as_array()
        .map(|list| list.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

#[test]
fn the_set_has_the_nine_use_cases_in_order() {
    let ids: Vec<String> = cases().iter().map(|case| text_of(case, "id").to_owned()).collect();
    assert_eq!(ids, IDS);
}

#[test]
fn every_case_is_a_prompt_the_round_harness_reads() {
    for case in cases() {
        let id = text_of(&case, "id");
        assert!(!text_of(&case, "title").trim().is_empty(), "{id}: no title");
        let turns = case["turns"].as_array().unwrap_or_else(|| panic!("{id}: no turns"));
        assert!((3..=6).contains(&turns.len()), "{id}: {} turns", turns.len());
        for turn in turns {
            assert!(turn.as_str().is_some_and(|text| text.len() > 40), "{id}: a turn is not a sentence");
        }
        assert!(
            turns[0].as_str().unwrap_or_default().len() > 200,
            "{id}: the first turn is too short to be a real brief"
        );
    }
}

#[test]
fn the_set_mixes_languages_and_kinds_of_business() {
    let all = cases();
    let count = |key: &str, value: &str| all.iter().filter(|case| case[key] == value).count();
    assert!(count("language", "id") >= 4 && count("language", "en") >= 3, "languages are not mixed");
    assert!(count("segment", "umkm") >= 4 && count("segment", "enterprise") >= 3, "segments are not mixed");
    for case in &all {
        assert!(["id", "en"].contains(&text_of(case, "language")), "{}: language", case["id"]);
        assert!(["umkm", "enterprise"].contains(&text_of(case, "segment")), "{}: segment", case["id"]);
    }
}

#[test]
fn every_file_a_case_names_is_made_by_the_script() {
    for case in cases() {
        let id = text_of(&case, "id");
        let mut named = Vec::new();
        for key in ["example_files", "knowledge_files", "context_files", "expected_files"] {
            named.extend(names_of(&case, key));
        }
        named.extend(names_of(&case["run"], "files"));
        assert!(!named.is_empty(), "{id}: no file at all");
        for name in named {
            assert!(name.starts_with(&format!("{id}/")), "{id}: {name} is outside the case's folder");
            let file = name.rsplit('/').next().unwrap_or(&name);
            // (a `.txt` copy of a file the app takes in no role, `kompetitor-x.html.txt`, is made from the file it copies)
            let made =
                MAKER.contains(file) || file.strip_suffix(".txt").is_some_and(|original| MAKER.contains(original));
            assert!(made, "{id}: make_use_cases.py does not make {file}");
        }
        let facts = text_of(&case, "facts");
        assert_eq!(facts, format!("expected/{id}-facts.json"));
        assert!(MAKER.contains(&format!("{id}-facts.json")), "{id}: the script does not write {facts}");
    }
}

/// The roles the app gives a file by its type (`file_roles.rs`): a table or deck is an example, a document is background or
/// knowledge (the set keeps `.txt` copies of what was once refused: since item 378 a `.json`, `.html` or `.sql` is
/// background too, and up to six files are).
#[test]
fn every_file_has_a_role_the_app_gives_its_type() {
    let extension = |name: &str| name.rsplit('.').next().unwrap_or_default().to_lowercase();
    for case in cases() {
        let id = text_of(&case, "id");
        for name in names_of(&case, "example_files") {
            assert!(
                ["xlsx", "xlsm", "xls", "csv", "tsv", "pptx"].contains(&extension(&name).as_str()),
                "{id}: {name} cannot be an example"
            );
        }
        for key in ["context_files", "knowledge_files"] {
            for name in names_of(&case, key) {
                assert!(
                    ["pdf", "docx", "md", "markdown", "txt", "text"].contains(&extension(&name).as_str()),
                    "{id}: {name} cannot be {key}"
                );
            }
        }
        assert!(names_of(&case, "context_files").len() <= 3, "{id}: more than three background files");
        assert!(names_of(&case, "example_files").len() <= 6, "{id}: more than six example files");
    }
}

#[test]
fn a_prompt_that_has_files_says_so() {
    let says = Regex::new(r"(?i)attached|terlampir|lampir").expect("a valid pattern");
    for case in cases() {
        if ["example_files", "knowledge_files", "context_files"].iter().any(|key| case.get(*key).is_some()) {
            let turn = case["turns"][0].as_str().unwrap_or_default();
            assert!(says.is_match(turn), "{}: the first turn does not mention the files", case["id"]);
        }
    }
}

#[test]
fn the_answers_are_patterns_with_a_reply() {
    for case in cases() {
        let id = text_of(&case, "id");
        let answers = case["answers"].as_array().unwrap_or_else(|| panic!("{id}: no answers for the app's questions"));
        assert!(answers.len() >= 3, "{id}: too few answers");
        for answer in answers {
            let pattern = text_of(answer, "when");
            Regex::new(&format!("(?i){pattern}"))
                .unwrap_or_else(|error| panic!("{id}: `{pattern}` is not a pattern: {error}"));
            assert!(!text_of(answer, "say").trim().is_empty(), "{id}: an empty answer");
        }
    }
}

#[test]
fn every_case_has_a_full_rubric_of_27_points() {
    let rubrics = parse(RUBRICS);
    assert_eq!(rubrics["max_points"], 27);
    let criteria: BTreeSet<&str> =
        rubrics["criteria"].as_object().expect("criteria").keys().map(String::as_str).collect();
    assert_eq!(criteria, CRITERIA.iter().copied().collect::<BTreeSet<_>>());
    assert_eq!(CRITERIA.len() * 3, 27);
    for key in ["3", "2", "1", "0"] {
        assert!(rubrics["scale"][key].as_str().is_some_and(|text| !text.is_empty()), "scale {key}");
    }
    for key in CRITERIA {
        assert!(rubrics["criteria_meaning"][key].as_str().is_some_and(|text| text.len() > 30), "meaning of {key}");
    }
    let by_case = rubrics["cases"].as_object().expect("cases");
    assert_eq!(by_case.keys().map(String::as_str).collect::<Vec<_>>(), IDS);
    for (id, rubric) in by_case {
        let keys: BTreeSet<&str> = rubric.as_object().expect("a rubric").keys().map(String::as_str).collect();
        assert_eq!(keys, CRITERIA.iter().copied().collect::<BTreeSet<_>>(), "{id}: criteria");
        for key in CRITERIA {
            assert!(rubric[key].as_str().is_some_and(|text| text.len() > 25), "{id}: criterion {key} is empty");
        }
    }
}

#[test]
fn nothing_in_the_set_holds_a_real_address_or_number() {
    let email = Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}").expect("a valid pattern");
    let phone = Regex::new(r"(?:\+?62|0)8\d{1,2}[ -]?\d{3,4}[ -]?\d{3,4}").expect("a valid pattern");
    for (name, text) in
        [("use-cases.json", CASES), ("rubrics.json", RUBRICS), ("make_use_cases.py", MAKER), ("README.md", README)]
    {
        for found in email.find_iter(text) {
            assert!(
                found.as_str().ends_with("example.test"),
                "{name}: an email outside example.test: {}",
                found.as_str()
            );
        }
        for found in phone.find_iter(text) {
            assert!(found.as_str().contains("555"), "{name}: a phone number outside the 555 range: {}", found.as_str());
        }
    }
}
