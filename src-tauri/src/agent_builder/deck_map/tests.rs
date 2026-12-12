use serde_json::json;

use super::*;

fn aurora() -> DeckFacts {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/example-files/aurora-mbr-2026-09.pptx");
    super::super::file_structure::deck_facts_of(&path).unwrap()
}

/// What a model writes from the structure line of the aurora deck.
fn good_map() -> Json {
    json!({
        "version": 1,
        "slides": [
            {
                "name": "crm tables",
                "for_each": "countries",
                "label": "{{name}}",
                "match": { "title": "Concept Level - Aurora Run {{code}}: CRM Contributions", "has_table": true },
                "tables": [{
                    "find": { "contains": "Total Campaign" },
                    "label_column": 2,
                    "first_column": 3,
                    "rows": { "Total": "{{crm.total}}", "Email": "{{crm.email}}", "WA": "{{crm.wa}}" }
                }],
                "shapes": [{ "find": { "starts_with": "CRM converted" }, "text": "{{headline}}" }]
            },
            {
                "name": "narrative",
                "for_each": "countries",
                "match": { "title": "Concept Level - Aurora Run {{code}}: CRM Contributions", "has_table": false },
                "shapes": [{
                    "find": { "contains": "Overall performance:" },
                    "paragraphs": [{ "section": "Overall performance:", "text": "{{narrative.overall}}" }]
                }]
            }
        ]
    })
}

#[test]
fn a_map_written_from_the_decks_labels_reaches_its_tables_and_boxes() {
    let reading = read_map(&good_map(), &aurora());

    assert_eq!(reading.unmatched, Vec::<String>::new());
    assert_eq!(reading.unknown_keys, Vec::<String>::new());
    // Three rows, the headline box, the narrative box and its labelled paragraph.
    assert_eq!(reading.touched, 6);
    assert!(reading.references.contains(&(Some("countries".into()), "crm".into())));
    assert!(reading.references.contains(&(None, "countries".into())));
}

#[test]
fn a_label_the_deck_does_not_have_is_named_with_what_the_deck_has() {
    let mut map = good_map();
    map["slides"][0]["tables"][0]["rows"] = json!({ "Total": "{{crm.total}}", "SMS": "{{crm.sms}}" });
    map["slides"][1]["shapes"][0]["paragraphs"][0]["section"] = json!("Overall results:");

    let reading = read_map(&map, &aurora());

    assert_eq!(reading.unmatched.len(), 2, "{:?}", reading.unmatched);
    assert!(reading.unmatched[0].contains("no row named \"SMS\" in column 2"), "{:?}", reading.unmatched);
    assert!(reading.unmatched[1].contains("no paragraph starts with \"Overall results:\""), "{:?}", reading.unmatched);
    let places = places_of(&aurora());
    assert!(places.contains("the rows Total, Email, WA"), "{places}");
    assert!(places.contains("\"Overall performance:\""), "{places}");
}

#[test]
fn a_slide_title_no_slide_has_and_a_key_the_plugin_does_not_know_are_found() {
    let map = json!({
        "slides": [
            { "match": { "title": "Quarterly review" }, "shapes": [{ "find": { "text": "x" }, "text": "y" }] },
            { "match": { "index": 1 }, "shape": [], "shapes": [{ "find": { "contains": "September" }, "replacement": "z" }] }
        ],
        "colour": "red"
    });

    let reading = read_map(&map, &aurora());

    assert!(reading.unmatched[0].contains("no slide has title \"Quarterly review\""), "{:?}", reading.unmatched);
    assert!(reading.unknown_keys.iter().any(|key| key.contains("`colour`")), "{:?}", reading.unknown_keys);
    assert!(reading.unknown_keys.iter().any(|key| key.contains("`shape`")), "{:?}", reading.unknown_keys);
    assert!(reading.unknown_keys.iter().any(|key| key.contains("`replacement`")), "{:?}", reading.unknown_keys);
}

#[test]
fn an_optional_place_the_deck_lacks_is_not_a_problem() {
    let map = json!({ "slides": [
        { "match": { "title": "Quarterly review" }, "required": false },
        { "match": { "index": 1 }, "shapes": [
            { "find": { "contains": "September" }, "replace": { "pattern": "September", "with": "{{month_name}}" } },
            { "find": { "contains": "Nowhere" }, "text": "{{x}}", "optional": true }
        ] }
    ] });

    let reading = read_map(&map, &aurora());

    assert_eq!(reading.unmatched, Vec::<String>::new());
    assert_eq!(reading.touched, 1);
}

const FLOW_HEAD: &str = "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - { variable: deck, type: file, label: \"Last month's deck\" }\n    - id: numbers\n      type: duckdb.query\n      sql: \"SELECT { 'countries': (SELECT list({'code': code, 'name': name, 'crm': crm, 'headline': headline}) FROM t) } AS value\"\n";

fn flow_with(map: &Json, values: &str) -> String {
    let map = serde_json::to_string(map).unwrap();
    format!(
        "{FLOW_HEAD}    - id: fill\n      type: pptx-template.fill\n      template: \"uploads/{{{{#start.deck#}}}}\"\n      map: {map}\n      values: {values}\n"
    )
}

fn attached() -> Vec<ExampleFileInfo> {
    vec![ExampleFileInfo {
        name: "aurora-mbr-2026-09.pptx".into(),
        deck_facts: Some(aurora()),
        deck_marks: Some(Vec::new()),
        ..ExampleFileInfo::default()
    }]
}

const VALUES: &str = "{ countries: \"{{#numbers.data.value.countries#}}\" }";

fn simple_map() -> Json {
    json!({ "slides": [{
        "for_each": "countries",
        "match": { "title": "Concept Level - Aurora Run {{code}}: CRM Contributions", "has_table": true },
        "tables": [{ "find": { "contains": "Total Campaign" }, "label_column": 2, "rows": { "Total": "{{crm}}" } }],
        "shapes": [{ "find": { "starts_with": "CRM converted" }, "text": "{{headline}}" }]
    }] })
}

#[test]
fn a_map_that_matches_the_deck_and_reads_the_columns_of_its_list_passes() {
    assert_eq!(map_problem(&flow_with(&simple_map(), VALUES), &attached()), None);
    // A map that is a file the person made is theirs.
    let by_path = FLOW_HEAD.to_owned() + "    - id: fill\n      type: pptx-template.fill\n      template: \"uploads/{{#start.deck#}}\"\n      map: templates/mine.yaml\n";
    assert_eq!(map_problem(&by_path, &attached()), None);
}

#[test]
fn a_map_with_a_place_the_deck_lacks_is_sent_back_with_what_the_deck_has() {
    let mut map = simple_map();
    map["slides"][0]["tables"][0]["rows"] = json!({ "Total": "{{crm}}", "SMS": "{{crm}}" });

    let problem = map_problem(&flow_with(&map, VALUES), &attached()).unwrap();

    assert!(
        problem.starts_with("the map of step `fill`: the deck `aurora-mbr-2026-09.pptx` has no place for"),
        "{problem}"
    );
    assert!(
        problem.contains("no row named \"SMS\" in column 2") && problem.contains("the rows Total, Email, WA"),
        "{problem}"
    );
}

#[test]
fn a_value_the_step_does_not_give_and_a_column_the_query_does_not_have_are_sent_back() {
    let unknown_list = flow_with(&simple_map(), "{ month: \"{{#start.deck#}}\" }");
    let mut map = simple_map();
    map["slides"][0]["shapes"][0]["text"] = json!("{{summary}}");

    let missing_key = map_problem(&unknown_list, &attached()).unwrap();
    let missing_column = map_problem(&flow_with(&map, VALUES), &attached()).unwrap();

    assert!(
        missing_key.contains("it reads `countries`, which is not a key of the step's `values` (`month`)"),
        "{missing_key}"
    );
    assert!(
        missing_column.contains("it reads `summary` for each item of `countries`, but the rows of `countries` have only `code`, `name`, `crm`, `headline`"),
        "{missing_column}"
    );
}

#[test]
fn a_map_that_reaches_nothing_is_sent_back() {
    let map = json!({ "slides": [{ "match": { "index": 1 } }] });

    let problem = map_problem(&flow_with(&map, VALUES), &attached()).unwrap();

    assert!(problem.contains("reaches no table row, box or paragraph"), "{problem}");
}

/// Round 23: the model wrote the rules as a list and the document keeps the map as text: `map: '[{"find": ...}]'`.
#[test]
fn a_list_written_as_text_is_no_map_either() {
    let text = serde_json::json!(r#"[{"find":{"starts_with":"Month"},"text":"{{month}}"}]"#);
    let problem = map_problem(&flow_with(&text, VALUES), &attached()).unwrap();
    assert!(problem.contains("is a list") && problem.contains("`version: 1` and `slides:`"), "{problem}");
    // A map that is a file path is not judged.
    assert_eq!(map_problem(&flow_with(&serde_json::json!("deck-maps/fill.yaml"), VALUES), &attached()), None);
}

/// Round 27's p1: the build ended with `map: '{"version":1,"slides":[...]}'`, a map on one line of JSON. Nothing took it
/// for a map: it was not checked against the deck and the run stopped with "No file at".
#[test]
fn a_map_written_as_one_line_of_json_is_judged_like_an_object() {
    let reaches_nothing = serde_json::json!(r#"{"version":1,"slides":[{"match":{"index":1}}]}"#);
    let problem = map_problem(&flow_with(&reaches_nothing, VALUES), &attached()).unwrap();
    assert!(problem.contains("reaches no table row, box or paragraph"), "{problem}");
    // The same map as an object and as a text of JSON is judged the same.
    let wrong = r#"{"version":1,"slides":[{"match":{"index":1},"shapes":[{"find":{"starts_with":"Month"},"text":"{{month}}"}]}]}"#;
    let as_object: serde_json::Value = serde_json::from_str(wrong).unwrap();
    let from_object = map_problem(&flow_with(&as_object, VALUES), &attached());
    assert!(from_object.as_ref().is_some_and(|text| text.contains("has no place for")), "{from_object:?}");
    assert_eq!(map_problem(&flow_with(&serde_json::json!(wrong), VALUES), &attached()), from_object);
}

#[test]
fn a_text_that_is_neither_a_path_nor_a_map_is_sent_back() {
    let problem = map_problem(&flow_with(&serde_json::json!("[not json"), VALUES), &attached()).unwrap();
    assert!(problem.contains("neither the path of a file nor a map"), "{problem}");
    let lines = serde_json::json!("just words\nover two lines");
    assert!(map_problem(&flow_with(&lines, VALUES), &attached()).is_some());
}

/// The maps of the fill steps of a document (objects or text).
fn maps_of(flow_yaml: &str) -> Vec<Json> {
    let document: Json = serde_saphyr::from_str(flow_yaml).unwrap();
    document["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| is_fill(node))
        .filter_map(|node| node.get("map").and_then(crate::deck_map::inline_map))
        .collect()
}

/// Item 374's round 2: the good build's repair wrote a rule for each country that matched every "CRM Contributions"
/// slide, and Vietnam's paragraph was on the slides of all five markets until the check after the build sent it back.
/// The rounds' other agents match each entry's slide by its code: no false problem.
#[test]
fn a_rule_for_each_entry_that_matches_the_same_slides_for_all_is_found() {
    // Round 31's p1 had the same rule: one country's paragraph on the slides of all five (its deck's "same paragraph
    // on slides 3, 6, 9, 12, 15").
    for faulty in [
        include_str!("../brief_check/fixtures/item374-r2-good-flow-before-check.yaml"),
        include_str!("../brief_check/fixtures/round31-p1-flow-t1.yaml"),
    ] {
        let found: Vec<String> = maps_of(faulty).iter().flat_map(same_slides_for_each_entry).collect();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].contains("repeats for each entry of `countries`") && found[0].contains("`{{code}}`"),
            "{found:?}"
        );
    }
    for (name, flow) in [
        ("round 2 good after the fix", include_str!("../brief_check/fixtures/item374-r2-good-flow-t1.yaml")),
        ("round 2 good turn 2", include_str!("../brief_check/fixtures/item374-r2-good-flow-t2.yaml")),
        ("round 2 economy", include_str!("../brief_check/fixtures/item374-r2-economy-flow-before-check.yaml")),
        ("round 1 economy", include_str!("../brief_check/fixtures/item374-economy-flow-before-check.yaml")),
        ("round 33 p2", include_str!("../brief_check/fixtures/round33-p2-flow-t1.yaml")),
        ("round 32 p2", include_str!("../brief_check/fixtures/round32-p2-flow-before-fix.yaml")),
        ("round 32 p2b", include_str!("../brief_check/fixtures/round32-p2b-flow-before-fix.yaml")),
        ("round 32 p1", include_str!("../brief_check/fixtures/round32-p1-flow-t1.yaml")),
        ("round 31 p2", include_str!("../brief_check/fixtures/round31-p2-flow-t1.yaml")),
    ] {
        let found: Vec<String> = maps_of(flow).iter().flat_map(same_slides_for_each_entry).collect();
        assert!(found.is_empty(), "{name}: {found:?}");
    }
}
