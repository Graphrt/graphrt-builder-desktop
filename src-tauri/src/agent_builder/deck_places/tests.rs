use super::*;

/// The final draft of the fifth retest (p2): a fill step with no map over a deck with no marks.
const P2: &str = include_str!("../eval5_fixtures/p2-eval5.yaml");

fn deck(name: &str, marks: &[&str]) -> ExampleFileInfo {
    ExampleFileInfo {
        name: name.into(),
        deck_marks: Some(marks.iter().map(|mark| (*mark).to_owned()).collect()),
        ..ExampleFileInfo::default()
    }
}

#[test]
fn a_deck_without_marks_and_a_step_without_a_map_is_a_gap() {
    let files = [deck("aurora-mbr-2026-09.pptx", &[])];
    assert_eq!(gaps(P2, &files), [Gap::NoMarks { step: "fill_deck".into(), deck: "aurora-mbr-2026-09.pptx".into() }]);
    // Not the model's to repair: it cannot write marks into the person's deck.
    assert_eq!(mismatch_problem(P2, &files), None);
    let asked = questions(P2, &files, Language::English);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("aurora-mbr-2026-09.pptx") && asked[0].contains("template map"), "{asked:?}");
}

#[test]
fn the_question_is_in_the_language_of_the_person() {
    let files = [deck("aurora-mbr-2026-09.pptx", &[])];
    let asked = questions(P2, &files, Language::Indonesian);
    assert!(asked[0].contains("belum punya template map"), "{asked:?}");
}

#[test]
fn marks_that_no_value_names_are_sent_back_with_both_lists() {
    let files = [deck("aurora-mbr-2026-09.pptx", &["{{headline}}", "{{list:wins}}"])];
    let problem = mismatch_problem(P2, &files).unwrap();
    assert!(problem.contains("{{headline}} {{list:wins}}") && problem.contains("`countries`"), "{problem}");
}

#[test]
fn a_deck_with_one_matching_mark_is_not_a_gap() {
    let files = [deck("aurora-mbr-2026-09.pptx", &["{{month}}", "{{list:wins}}"])];
    assert!(gaps(P2, &files).is_empty());
}

#[test]
fn a_map_or_an_unknown_deck_is_not_judged() {
    let with_map = P2.replace(
        "      template: \"uploads/{{#start.deck_file#}}\"",
        "      map: \"uploads/map.yaml\"\n      template: \"uploads/{{#start.deck_file#}}\"",
    );
    assert!(with_map.contains("map: \"uploads/map.yaml\""));
    assert!(gaps(&with_map, &[deck("aurora-mbr-2026-09.pptx", &[])]).is_empty());
    assert!(gaps(P2, &[]).is_empty());
    // A deck kept before its marks were read.
    let old = ExampleFileInfo { name: "aurora-mbr-2026-09.pptx".into(), ..ExampleFileInfo::default() };
    assert!(gaps(P2, &[old]).is_empty());
}

#[test]
fn the_deck_is_found_by_the_label_of_the_input_among_several() {
    let files = [deck("other.pptx", &["{{month}}"]), deck("aurora-mbr-2026-09.pptx", &[])];
    assert_eq!(gaps(P2, &files).len(), 1);
}

#[test]
fn a_guard_follows_the_fill_step_and_reaches_the_result() {
    if !crate::flow::has_rule_check_node() {
        return;
    }
    let files = [deck("aurora-mbr-2026-09.pptx", &[])];
    let guarded = add_deck_guard(P2.to_owned(), &files, Language::English);
    let document: Json = serde_saphyr::from_str(&guarded).unwrap();
    let nodes = document.pointer("/graph/nodes").unwrap().as_array().unwrap();
    let guard = nodes.iter().find(|node| node["id"] == "fill_deck_deck_check").expect("a guard step");
    assert_eq!(guard["values"]["deck"], json!(["fill_deck", "data"]));
    assert_eq!(guard["rules"][0]["severity"], "error");
    assert_eq!(guard["on_fail"], "error", "a deck that came out as the template stops the run");
    assert!(guard["rules"][0]["message"].as_str().unwrap().starts_with("The deck was not filled"));
    let edges = document.pointer("/graph/edges").unwrap().as_array().unwrap();
    let has =
        |source: &str, target: &str| edges.iter().any(|edge| edge["source"] == source && edge["target"] == target);
    assert!(has("fill_deck", "fill_deck_deck_check") && has("fill_deck_deck_check", "end"));
    assert!(!has("fill_deck", "end"));
    let end = nodes.iter().find(|node| node["id"] == "end").unwrap();
    assert!(end["outputs"].to_string().contains("fill_deck_deck_check_flags"));
    // The document with the guard compiles, and its rule reads facts that exist.
    // (The plugin steps of the draft are known only where the catalog is installed: judge the guard by what it adds.)
    if let Err(error) = crate::flow::compile_draft(&guarded) {
        let before = crate::flow::compile_draft(P2).err().map(|error| error.to_string());
        assert_eq!(before, Some(error.to_string()), "the guard added a problem: {error}");
    }
    // Once: a second round does not add another.
    assert_eq!(add_deck_guard(guarded.clone(), &files, Language::English), guarded);
}

#[test]
fn a_deck_with_marks_or_a_map_gets_no_guard() {
    let marked = [deck("aurora-mbr-2026-09.pptx", &["{{month}}"])];
    assert_eq!(add_deck_guard(P2.to_owned(), &marked, Language::English), P2);
    // A deck that is not attached is not judged either.
    assert_eq!(add_deck_guard(P2.to_owned(), &[], Language::English), P2);
}

#[test]
fn the_question_lists_what_the_deck_has_and_the_numbers_there_are() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/example-files/aurora-mbr-2026-09.pptx");
    let mut aurora = deck("aurora-mbr-2026-09.pptx", &[]);
    aurora.deck_facts = crate::agent_builder::file_structure::deck_facts_of(&path);
    let flow = "graph:\n  nodes:\n    - id: start\n      type: start\n    - id: numbers\n      type: duckdb.query\n      sql: \"SELECT { 'countries': (SELECT list({'code': code, 'crm': crm}) FROM t) } AS value\"\n    - id: fill_deck\n      type: pptx-template.fill\n      template: \"uploads/{{#start.deck#}}\"\n";
    let asked = questions(flow, &[aurora], Language::English);

    assert!(asked[0].contains("In the deck I found: slide titles"), "{asked:?}");
    assert!(asked[0].contains("the rows Total, Email, WA"), "{asked:?}");
    assert!(asked[0].contains("countries (code, crm)"), "{asked:?}");
    assert!(asked[0].ends_with("Which number goes in which part of the deck?"), "{asked:?}");
}
