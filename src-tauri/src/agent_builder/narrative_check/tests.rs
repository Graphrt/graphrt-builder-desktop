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
