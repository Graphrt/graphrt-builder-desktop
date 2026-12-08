use super::*;

const WITHOUT: &str = r"
graph:
  nodes:
    - { id: start, type: start }
    - { id: write, type: llm }
    - { id: fill, type: pptx-template.fill }
    - { id: end, type: end }
  edges:
    - { source: start, target: write }
    - { source: write, target: fill }
    - { source: fill, target: end }
";

const WITH: &str = r"
graph:
  nodes:
    - { id: start, type: start }
    - { id: write, type: llm }
    - { id: approve, type: human-input }
    - { id: fill, type: pptx-template.fill }
    - { id: end, type: end }
  edges:
    - { source: start, target: write }
    - { source: write, target: approve }
    - { source: approve, target: fill }
    - { source: fill, target: end }
";

#[test]
fn a_request_for_approval_and_a_deck_saved_without_one_goes_back() {
    let problem = approval_problem(WITHOUT, "Make the monthly deck, I approve it before it is saved").unwrap();
    assert!(problem.contains("step `fill` (pptx-template.fill) has no `human-input` before it"), "{problem}");
    assert!(approval_problem(WITHOUT, "buat deck bulanan, setujui dulu sebelum disimpan").is_some());
}

#[test]
fn an_approval_anywhere_before_the_step_passes() {
    assert_eq!(approval_problem(WITH, "approve it before it is saved"), None);
}

#[test]
fn a_request_that_never_asks_for_approval_is_not_judged() {
    assert_eq!(approval_problem(WITHOUT, "Make the monthly deck from the CSV"), None);
    assert_eq!(approval_problem(WITHOUT, "the budget file the board signed off"), None);
}

#[test]
fn a_check_of_the_data_is_no_request_for_approval() {
    let request = "angka dari tiga sumber itu harus dicek dulu, lalu isi deck";
    assert_eq!(approval_problem(WITHOUT, request), None);
    assert_eq!(approval_problem(WITHOUT, "check the numbers first, then fill the deck"), None);
}
