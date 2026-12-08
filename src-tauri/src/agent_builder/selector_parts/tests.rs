use super::*;

/// The `validate_numbers` step of round 18's p2 (call 4): the failing selector is the `0`.
const DRAFT: &str = r"graph:
  nodes:
    - { id: start, type: start }
    - { id: compute_numbers, type: duckdb.query }
    - id: validate_numbers
      type: rule-check
      values: { facts: [compute_numbers, data, results, summary_facts, rows, 0, facts] }
      rules:
        - { id: has_data, when: 'facts.total is number', severity: error, message: 'No data' }
";

#[test]
fn an_index_in_a_selector_is_written_as_a_text() {
    let mended = quote_indexes(DRAFT.to_owned());

    let document: Json = serde_saphyr::from_str(&mended).unwrap();
    let selector = &document["graph"]["nodes"][2]["values"]["facts"];
    assert_eq!(selector[5], Json::String("0".into()), "{mended}");
    assert_eq!(selector[6], Json::String("facts".into()));
}

#[test]
fn a_list_of_numbers_that_is_no_selector_is_left_alone() {
    let draft = "graph:\n  nodes:\n    - { id: start, type: start }\n    - { id: a, type: code, sizes: [10, 20, 30], names: [start, x, 5] }\n";
    let mended = quote_indexes(draft.to_owned());
    let document: Json = serde_saphyr::from_str(&mended).unwrap();
    assert_eq!(document["graph"]["nodes"][1]["sizes"], serde_json::json!([10, 20, 30]));
    // [start, x, 5] is a selector for the step `start`: its 5 is the index
    assert_eq!(document["graph"]["nodes"][1]["names"], serde_json::json!(["start", "x", "5"]));
}

#[test]
fn a_document_with_no_such_index_comes_back_as_written() {
    let draft = "graph:\n  nodes:\n    - { id: start, type: start }\n";
    assert_eq!(quote_indexes(draft.to_owned()), draft);
}

/// graphrt itself: the document with the number does not compile, with the text it does.
#[test]
fn graphrt_refuses_the_number_and_takes_the_text() {
    let draft = r"version: '1'
name: t
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: rows, type: 'array[object]', required: true }
    - id: check
      type: rule-check
      values: { first: [start, rows, 0, total] }
      rules:
        - { id: has_data, when: 'first is number', severity: error, message: 'No data' }
      on_fail: error
    - { id: end, type: end, outputs: [ { variable: ok, value_selector: [check, passed] } ] }
  edges:
    - { source: start, target: check }
    - { source: check, target: end }
";
    let before = crate::flow::compile_draft(draft).unwrap_err().to_string();
    assert!(before.contains("untagged enum"), "{before}");
    let mended = quote_indexes(draft.to_owned());
    crate::flow::compile_draft(&mended).unwrap_or_else(|error| panic!("{error}\n{mended}"));
}
