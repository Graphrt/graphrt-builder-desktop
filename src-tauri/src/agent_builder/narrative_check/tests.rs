use super::*;

const REPORT: &str = r"
graph:
  nodes:
    - { id: start, type: start }
    - id: write
      type: llm
      grounding: { facts: [[numbers, data, row]], check: numbers }
      structured_output_enabled: true
      structured_output:
        schema:
          type: object
          properties:
            summary: { type: string }
            items: { type: array, items: { type: object, properties: { title: { type: string }, status: { type: string } } } }
    - { id: fill, type: pptx-template.fill }
    - { id: end, type: end }
  edges:
    - { source: start, target: write }
    - { source: write, target: fill }
    - { source: fill, target: end }
";

fn edges(flow: &str) -> Vec<(String, String)> {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    document["graph"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| (edge["source"].as_str().unwrap().to_owned(), edge["target"].as_str().unwrap().to_owned()))
        .collect()
}

#[test]
fn a_check_for_an_empty_text_sits_between_the_model_step_and_what_is_made_from_it() {
    let made = add_not_empty_checks(REPORT.to_owned());

    let document: Json = serde_saphyr::from_str(&made).unwrap();
    let check =
        document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == "write_not_empty").unwrap();
    assert_eq!(check["type"], "rule-check");
    assert_eq!(check["values"]["narrative"], json!(["write", "structured_output"]));
    assert_eq!(check["rules"][0]["when"], "narrative.items | length == 0");
    assert_eq!(check["on_fail"], "error");
    let edges = edges(&made);
    assert!(edges.contains(&("write".into(), "write_not_empty".into())), "{edges:?}");
    assert!(edges.contains(&("write_not_empty".into(), "fill".into())), "{edges:?}");
    assert!(!edges.contains(&("write".into(), "fill".into())), "{edges:?}");
    assert_eq!(add_not_empty_checks(made.clone()), made, "once");
}

#[test]
fn a_model_step_without_grounding_or_without_entries_is_left_alone() {
    let plain = REPORT.replace("grounding: { facts: [[numbers, data, row]], check: numbers }", "title: x");
    assert_eq!(add_not_empty_checks(plain.clone()), plain);
    let no_list = REPORT.replace("items: { type: array, items: { type: object, properties: { title: { type: string }, status: { type: string } } } }", "note: { type: string }");
    assert_eq!(add_not_empty_checks(no_list.clone()), no_list);
}

#[test]
fn a_structured_step_without_revise_gets_one_round_for_a_wrong_answer() {
    // p2 of the fifteenth measure: five report steps, none with `revise`; the run died on a missing `summary`.
    let p2 = include_str!("../round15_fixtures/p2-t3.yaml");
    assert!(!p2.contains("max_rounds"), "the fixture has no revise on its model steps");

    let made = add_schema_retry(p2.to_owned());

    let document: Json = serde_saphyr::from_str(&made).unwrap();
    let steps: Vec<&Json> =
        document["graph"]["nodes"].as_array().unwrap().iter().filter(|node| node["type"] == "llm").collect();
    assert_eq!(steps.len(), 5);
    assert!(steps.iter().all(|step| step["revise"]["max_rounds"] == 1), "{made}");
    assert_eq!(add_schema_retry(made.clone()), made, "once");
}

#[test]
fn a_step_that_has_a_revise_or_no_structured_output_is_left_alone() {
    let own = REPORT.replace(
        "      structured_output_enabled: true",
        "      revise: { max_rounds: 2 }\n      structured_output_enabled: true",
    );
    assert_eq!(add_schema_retry(own.clone()), own);
    let text = "graph:\n  nodes:\n    - { id: write, type: llm }\n";
    assert_eq!(add_schema_retry(text.to_owned()), text);
}

const DECK_REPORT: &str = r"
graph:
  nodes:
    - { id: start, type: start }
    - id: write
      type: llm
      grounding:
        facts: [[numbers, data, value]]
        check: numbers
        attribution: { entities: [{ from: [numbers, data, value, countries], label: country }] }
      structured_output_enabled: true
      structured_output:
        schema:
          type: object
          properties:
            summary: { type: string }
            items: { type: array, items: { type: object, properties: { title: { type: string }, status: { type: string }, code: { type: string } } } }
    - { id: fill, type: pptx-template.fill }
    - { id: end, type: end }
  edges:
    - { source: start, target: write }
    - { source: write, target: fill }
    - { source: fill, target: end }
";

/// Round 29's p2: entries for SG, PH and ID and none for MY and VN.
#[test]
fn a_market_of_the_data_with_no_entry_in_the_text_is_named() {
    let made = add_not_empty_checks(DECK_REPORT.to_owned());
    let document: Json = serde_saphyr::from_str(&made).unwrap();
    let check =
        document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == "write_not_empty").unwrap();
    assert_eq!(check["values"]["entities"], serde_json::json!(["numbers", "data", "value", "countries"]));
    let rule = check["rules"].as_array().unwrap().iter().find(|rule| rule["id"] == "entity_without_entry").unwrap();
    assert_eq!(rule["severity"], "warning", "a missing market is said, the run goes on");
    // The engine reads the expression (it has `selectattr`, `map` and `upper`).
    assert_eq!(super::super::rule_expressions::unknown_call_problem(&made), None);
    // A narrative without the deck's code, or without entities, gets only the rules it had.
    for plain in [
        REPORT.to_owned(),
        DECK_REPORT
            .replace("attribution: { entities: [{ from: [numbers, data, value, countries], label: country }] }", "{}"),
    ] {
        let made = add_not_empty_checks(plain);
        assert!(!made.contains("entity_without_entry"), "{made}");
    }
}
