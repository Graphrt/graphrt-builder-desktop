use super::*;

fn base() -> KnowledgeBaseRef {
    KnowledgeBaseRef { id: "kb_abc".into(), file_names: vec!["Price list.xlsx".into(), "Policy.pdf".into()] }
}

const WIRED: &str = "
graph:
  nodes:
    - { id: start, type: start }
    - { id: look_up, type: knowledge-retrieval, query_variable_selector: [start, question], dataset_ids: [\"kb_abc\"] }
    - { id: answer, type: llm }
";

const OTHER_BASE: &str = "
graph:
  nodes:
    - { id: look_up, type: knowledge-retrieval, dataset_ids: [\"kb_other\"] }
";

#[test]
fn a_draft_that_reads_the_base_has_no_problem() {
    assert_eq!(problem(WIRED, &base()), None);
}

#[test]
fn a_draft_without_the_step_or_with_another_base_is_sent_back_with_the_id() {
    for flow in [OTHER_BASE, "graph:\n  nodes:\n    - { id: start, type: start }\n"] {
        let problem = problem(flow, &base()).expect("a problem");
        assert!(problem.contains("kb_abc") && problem.contains("knowledge-retrieval"), "{problem}");
    }
}

#[test]
fn a_document_that_is_not_yaml_is_left_to_the_other_checks() {
    assert_eq!(problem("not: [valid", &base()), None);
}

#[test]
fn the_note_names_the_base_and_the_files_but_holds_no_text() {
    let note = request_note(&base());
    assert!(note.contains("kb_abc") && note.contains("Price list.xlsx") && note.contains("Policy.pdf"), "{note}");
    assert!(note.contains("not shown to you"), "{note}");
}
