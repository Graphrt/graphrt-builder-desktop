use super::*;

fn parse(yaml: &str) -> Json {
    serde_saphyr::from_str(yaml).unwrap()
}

fn nodes_of(document: &Json) -> Vec<Json> {
    document["graph"]["nodes"].as_array().cloned().unwrap_or_default()
}

fn edges_of(document: &Json) -> Vec<Json> {
    document["graph"]["edges"].as_array().cloned().unwrap_or_default()
}

fn has_edge(document: &Json, source: &str, target: &str) -> bool {
    edges_of(document).iter().any(|edge| edge["source"] == source && edge["target"] == target)
}

/// A chatbot as the builder writes it: the question is masked, the FAQ is looked up, one model step answers.
const CHATBOT: &str = r#"version: "1"
name: shop
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: message, type: paragraph, required: true }] }
    - { id: look_up, type: knowledge-retrieval, query_variable_selector: [start, message], dataset_ids: [kb_1] }
    - { id: mask_answer, type: pii-mask.mask, text: "{{#start.message#}}", vault: "{{#sys.run_id#}}" }
    - id: answer
      type: llm
      context: { enabled: true, variable_selector: [look_up, result] }
      prompt_template:
        - { role: system, text: "Use only this: {{#context#}}. Notes: {{#conversation.notes#}}" }
        - { role: user, text: "{{#mask_answer.data#}}" }
    - { id: say, type: answer, answer: "{{#answer.text#}}" }
  edges:
    - { source: start, target: mask_answer }
    - { source: start, target: look_up }
    - { source: look_up, target: answer }
    - { source: mask_answer, target: answer }
    - { source: answer, target: say }
"#;

#[test]
fn the_files_the_app_made_for_the_owner_are_the_owners_not_the_users() {
    let settings =
        parse("{ id: s, type: duckdb.query, tables: { settings: { path: config/settings.csv } }, sql: SELECT 1 }");
    let rates = parse("{ id: s, type: duckdb.query, tables: { r: { path: config/markets.csv } }, sql: SELECT 1 }");
    let mixed = parse(
        "{ id: s, type: duckdb.query, tables: { settings: { path: config/settings.csv }, stock: { rows: \"{{#read.data.rows#}}\" } }, sql: SELECT 1 }",
    );
    let users_file =
        parse("{ id: s, type: duckdb.query, tables: { t: { path: \"uploads/{{#start.file#}}\" } }, sql: SELECT 1 }");
    let read = parse("{ id: s, type: excel-csv.read, input: config/settings.csv }");
    assert!(is_owner_source(&settings));
    assert!(is_owner_source(&rates));
    // What the users hand in, alone or next to the owner's table, is still the users'.
    assert!(!is_owner_source(&mixed));
    assert!(!is_owner_source(&users_file));
    assert!(!is_owner_source(&read));
}

#[test]
fn a_model_that_reads_the_faq_and_the_masked_message_reads_the_owners_data_and_one_text_of_the_user() {
    let document = parse(CHATBOT);
    let nodes = nodes_of(&document);
    let answer = nodes.iter().find(|node| node["id"] == "answer").unwrap();
    let reads = reads_of(answer, &nodes);
    assert_eq!(reads, Reads { owner: true, masks: vec!["mask_answer".into()], unchecked_user_data: false });
    assert!(guard_can_move_to_the_user_text(answer, &nodes));
}

#[test]
fn anything_of_the_user_the_app_cannot_check_one_by_one_keeps_the_engine_guard() {
    let cases = [
        // The raw message next to the masked one.
        ("mask_answer.data#}}\" }", "mask_answer.data#}} {{#start.message#}}\" }"),
        // `sys.query` and the history of the conversation.
        ("mask_answer.data#}}\" }", "mask_answer.data#}} {{#sys.query#}}\" }"),
        // The output of a step the app does not know the owner of.
        ("mask_answer.data#}}\" }", "mask_answer.data#}} {{#say.text#}}\" }"),
    ];
    for (from, to) in cases {
        let document = parse(&CHATBOT.replace(from, to));
        let nodes = nodes_of(&document);
        let answer = nodes.iter().find(|node| node["id"] == "answer").unwrap();
        assert!(!guard_can_move_to_the_user_text(answer, &nodes), "{to}");
    }
    // A step with memory is sent the history of the conversation: raw messages of the user.
    let remembering =
        CHATBOT.replace("      context:", "      memory: { window: { enabled: true, size: 5 } }\n      context:");
    let document = parse(&remembering);
    let nodes = nodes_of(&document);
    let answer = nodes.iter().find(|node| node["id"] == "answer").unwrap();
    assert!(!guard_can_move_to_the_user_text(answer, &nodes));
    // A conversation variable something writes holds what the user said.
    let writing = CHATBOT.replace(
        "    - { id: say,",
        "    - { id: remember, type: assigner, items: [{ variable_selector: [conversation, notes], value: x }] }\n    - { id: say,",
    );
    let document = parse(&writing);
    let nodes = nodes_of(&document);
    let answer = nodes.iter().find(|node| node["id"] == "answer").unwrap();
    assert!(!guard_can_move_to_the_user_text(answer, &nodes));
}

#[test]
fn a_model_that_reads_no_data_of_the_owner_is_not_touched() {
    let document = parse(&CHATBOT.replace("    - { id: look_up, type: knowledge-retrieval, query_variable_selector: [start, message], dataset_ids: [kb_1] }\n", "").replace(
        "      context: { enabled: true, variable_selector: [look_up, result] }\n",
        "",
    ).replace("Use only this: {{#context#}}. ", "").replace("    - { source: start, target: look_up }\n    - { source: look_up, target: answer }\n", ""));
    let nodes = nodes_of(&document);
    let answer = nodes.iter().find(|node| node["id"] == "answer").unwrap();
    assert!(!guard_can_move_to_the_user_text(answer, &nodes));
}

#[test]
fn the_check_of_the_masked_text_sits_between_the_mask_and_the_model_and_is_written_once() {
    let document = parse(CHATBOT);
    let mut nodes = nodes_of(&document);
    let mut edges = edges_of(&document);
    assert!(check_masked_text(&mut nodes, &mut edges, "mask_answer", "answer"));
    let after = parse(&format!(
        "graph: {{ nodes: {}, edges: {} }}",
        serde_json::to_string(&nodes).unwrap(),
        serde_json::to_string(&edges).unwrap()
    ));
    let check = nodes.iter().find(|node| node["id"] == "mask_answer_check").unwrap();
    assert_eq!(check["type"], "text-check");
    assert_eq!(check["on_fail"], "error");
    assert_eq!(check["text"], json!(["mask_answer", "data"]));
    assert!(check["forbid"].as_array().unwrap().iter().any(|rule| rule["detect"] == "email"));
    assert!(check["forbid"].as_array().unwrap().iter().any(|rule| rule["detect"] == "phone"));
    assert!(has_edge(&after, "mask_answer", "mask_answer_check") && has_edge(&after, "mask_answer_check", "answer"));
    assert!(!has_edge(&after, "mask_answer", "answer"));
    // A second pass (a revision) changes nothing.
    let count = nodes.len();
    assert!(check_masked_text(&mut nodes, &mut edges, "mask_answer", "answer"));
    assert_eq!(nodes.len(), count);
    // No edge to put it on.
    let mut lone = nodes_of(&document);
    assert!(!check_masked_text(&mut lone, &mut Vec::new(), "mask_answer", "answer"));
}

const SETTINGS_CHECKED: &str = r#"version: "1"
name: stock
graph:
  nodes:
    - { id: start, type: start, variables: [] }
    - { id: app_settings, type: duckdb.query, tables: { settings: { path: config/settings.csv } }, sql: "SELECT 1 AS facts" }
    - { id: app_settings_personal_data_check, type: text-check, text: [app_settings, data], forbid: [{ detect: email }, { detect: phone }], on_fail: error }
    - { id: write, type: llm, prompt_template: [{ role: user, text: "{{#app_settings.data.value.limit#}}" }] }
  edges:
    - { source: start, target: app_settings }
    - { source: app_settings, target: app_settings_personal_data_check }
    - { source: app_settings_personal_data_check, target: write }
"#;

#[test]
fn a_check_over_the_owners_settings_of_an_agent_saved_before_is_taken_out_and_the_ways_in_are_joined() {
    let after = drop_owner_checks(SETTINGS_CHECKED.to_owned());
    let document = parse(&after);
    assert!(!nodes_of(&document).iter().any(|node| node["type"] == "text-check"), "{after}");
    assert!(has_edge(&document, "app_settings", "write"), "{after}");
    assert!(!has_edge(&document, "app_settings", "app_settings_personal_data_check"));
    assert_eq!(drop_owner_checks(after.clone()), after);
}

#[test]
fn a_check_over_the_data_of_the_users_is_never_taken_out() {
    let users = SETTINGS_CHECKED.replace("path: config/settings.csv", "path: \"uploads/{{#start.file#}}\"");
    assert_eq!(drop_owner_checks(users.clone()), users);
    // Not when a step reads what the check hands on.
    let read =
        SETTINGS_CHECKED.replace("{{#app_settings.data.value.limit#}}", "{{#app_settings_personal_data_check.fixed#}}");
    assert_eq!(drop_owner_checks(read.clone()), read);
}
