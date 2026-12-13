use super::*;

fn files_with(personal: &[&str]) -> Vec<ExampleFileInfo> {
    vec![ExampleFileInfo {
        name: "customers.csv".into(),
        personal_columns: personal.iter().map(|name| (*name).to_owned()).collect(),
        ..ExampleFileInfo::default()
    }]
}

/// An agent that answers a customer's message with a model, then ends with the answer.
const REPLY: &str = r#"version: "1"
name: reply
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: message, type: paragraph, required: true }
        - { variable: tone, type: select, options: [warm, short] }
    - id: draft
      type: llm
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template:
        - { role: user, text: "Reply to: {{#start.message#}}" }
    - { id: say, type: answer, answer: "{{#draft.text#}}" }
    - id: end
      type: end
      outputs:
        - { variable: reply, value_selector: [draft, text] }
  edges:
    - { source: start, target: draft }
    - { source: draft, target: say }
    - { source: say, target: end }
"#;

fn parse(yaml: &str) -> Json {
    serde_saphyr::from_str(yaml).unwrap()
}

fn node<'a>(document: &'a Json, id: &str) -> &'a Json {
    document["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("no node {id}"))
}

fn has_edge(document: &Json, source: &str, target: &str) -> bool {
    document["graph"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .any(|edge| edge["source"] == source && edge["target"] == target)
}

#[test]
fn files_without_personal_columns_change_nothing() {
    assert_eq!(add_pii_protection(REPLY.to_owned(), &files_with(&[]), true, ""), REPLY);
    assert_eq!(add_pii_protection(REPLY.to_owned(), &[], true, ""), REPLY);
}

#[test]
fn a_model_step_gets_the_guard_when_the_files_hold_personal_data() {
    let changed = add_pii_protection(REPLY.to_owned(), &files_with(&["email"]), false, "");
    let document = parse(&changed);
    assert_eq!(node(&document, "draft")["pii_guard"], "block");
    // Without the plugin nothing else changes: same steps, same edges.
    assert_eq!(document["graph"]["nodes"].as_array().unwrap().len(), 4);
    assert!(has_edge(&document, "start", "draft") && has_edge(&document, "draft", "say"));
}

#[test]
fn a_step_that_sets_its_own_guard_keeps_it() {
    let own = REPLY.replace(
        "      model: { provider: openai, name: gpt-4o-mini }\n",
        "      model: { provider: openai, name: gpt-4o-mini }\n      pii_guard: warn\n",
    );
    let document = parse(&add_pii_protection(own, &files_with(&["phone"]), false, ""));
    assert_eq!(node(&document, "draft")["pii_guard"], "warn");
}

#[test]
fn only_llm_steps_are_guarded() {
    let flow = REPLY.replace("type: llm", "type: agent");
    assert_eq!(add_pii_protection(flow.clone(), &files_with(&["email"]), false, ""), flow);
}

#[test]
fn a_text_input_to_the_model_is_masked_and_the_answer_restored() {
    let changed = add_pii_protection(REPLY.to_owned(), &files_with(&["email"]), true, "");
    let document = parse(&changed);

    let mask = node(&document, "mask_draft_message");
    assert_eq!(mask["type"], "pii-mask.mask");
    assert_eq!(mask["text"], "{{#start.message#}}");
    let unmask = node(&document, "unmask_draft");
    assert_eq!(unmask["type"], "pii-mask.unmask");
    assert_eq!(unmask["text"], "{{#draft.text#}}");
    assert_eq!(unmask["vault"], mask["vault"]);

    // The model reads the masked text, and keeps the guard as the safety net.
    let draft = node(&document, "draft");
    assert_eq!(draft["prompt_template"][0]["text"], "Reply to: {{#mask_draft_message.data.masked#}}");
    assert_eq!(draft["pii_guard"], "block");

    // What read the model's answer now reads the restored one, in a template and as a selector.
    let end = node(&document, "end");
    assert_eq!(end["outputs"][0]["value_selector"], json!(["unmask_draft", "data", "restored"]));
    assert_eq!(node(&document, "say")["answer"], "{{#unmask_draft.data.restored#}}");

    // The order of the steps: start, mask, model, unmask, end.
    assert!(has_edge(&document, "start", "mask_draft_message"));
    assert!(has_edge(&document, "mask_draft_message", "draft"));
    assert!(has_edge(&document, "draft", "unmask_draft"));
    assert!(has_edge(&document, "unmask_draft", "say"));
    assert!(!has_edge(&document, "draft", "say"), "the answer reaches what follows only through unmask");
}

#[test]
fn a_model_whose_other_outputs_are_read_is_only_guarded() {
    let reads_usage = REPLY.replace("answer: \"{{#draft.text#}}\"", "answer: \"{{#draft.usage#}}\"");
    let document = parse(&add_pii_protection(reads_usage, &files_with(&["email"]), true, ""));
    assert_eq!(node(&document, "draft")["pii_guard"], "block");
    assert!(document["graph"]["nodes"].as_array().unwrap().iter().all(|node| node["type"] != "pii-mask.mask"));
}

#[test]
fn a_model_that_reads_no_text_input_is_only_guarded() {
    let flow = REPLY.replace("Reply to: {{#start.message#}}", "Reply to: {{#env.NOTE#}}");
    let document = parse(&add_pii_protection(flow, &files_with(&["email"]), true, ""));
    assert_eq!(node(&document, "draft")["pii_guard"], "block");
    assert_eq!(document["graph"]["nodes"].as_array().unwrap().len(), 4);
}

#[test]
fn the_draft_without_a_readable_document_is_returned_as_it_is() {
    assert_eq!(add_pii_protection("not: [valid".to_owned(), &files_with(&["email"]), true, ""), "not: [valid");
}

#[test]
fn running_it_twice_changes_nothing_more() {
    let once = add_pii_protection(REPLY.to_owned(), &files_with(&["email"]), true, "");
    let twice = add_pii_protection(once.clone(), &files_with(&["email"]), true, "");
    assert_eq!(parse(&once), parse(&twice));
}

#[test]
fn the_guarded_draft_still_compiles() {
    let changed = add_pii_protection(REPLY.to_owned(), &files_with(&["email"]), false, "");
    crate::flow::compile_flow(&changed).expect("the draft with pii_guard compiles");
}

#[test]
fn a_request_that_keeps_personal_data_from_the_model_guards_the_model_steps_without_a_personal_column() {
    for request in [
        "Nomor telepon atau email pribadi yang disebut di rapat jangan masuk ke notulen dan jangan dikirim ke AI.",
        "Phone numbers must not go to the AI.",
        "Never send customer phone numbers to the model",
    ] {
        assert!(request_keeps_personal_data_from_model(request), "{request}");
        let changed = add_pii_protection(REPLY.to_owned(), &files_with(&[]), false, request);
        assert!(changed.contains("pii_guard"), "{request}: {changed}");
    }
    for request in [
        "Summarize the AI news every morning",
        "Jangan kirim email ke pelanggan",
        "Use the model gpt-4o for the phone book",
    ] {
        assert!(!request_keeps_personal_data_from_model(request), "{request}");
    }
    assert_eq!(add_pii_protection(REPLY.to_owned(), &files_with(&[]), true, "Summarize the AI news"), REPLY);
}

/// The chatbot of rerun 8's uc02: a shop that gives its own phone number and email from its FAQ.
const SHOP_BOT: &str = r#"version: "1"
name: shop
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: message, type: paragraph, required: true }] }
    - { id: look_up, type: knowledge-retrieval, query_variable_selector: [start, message], dataset_ids: [kb_1] }
    - id: answer
      type: llm
      context: { enabled: true, variable_selector: [look_up, result] }
      prompt_template:
        - { role: system, text: "Answer from {{#context#}}" }
        - { role: user, text: "{{#start.message#}}" }
    - id: handoff
      type: llm
      prompt_template:
        - { role: user, text: "{{#start.message#}}" }
    - { id: say, type: answer, answer: "{{#answer.text#}}" }
  edges:
    - { source: start, target: look_up }
    - { source: look_up, target: answer }
    - { source: start, target: handoff }
    - { source: answer, target: say }
"#;

const SAYS_KEEP_FROM_AI: &str = "Customers write their phone number in the chat, it must never reach the AI";

#[test]
fn the_faq_of_the_shop_does_not_stop_the_answer_but_the_message_of_the_customer_is_still_checked() {
    let built = add_pii_protection(SHOP_BOT.to_owned(), &[], true, SAYS_KEEP_FROM_AI);
    let document = parse(&built);
    // The step that reads the FAQ has no engine guard (it would stop on the shop's own number), and the customer's
    // message goes through the mask and a check that stops the run on what the mask missed.
    let answer = node(&document, "answer");
    assert!(answer.get("pii_guard").is_none(), "{built}");
    let check = node(&document, "mask_answer_message_check");
    assert_eq!(check["on_fail"], "error");
    assert!(has_edge(&document, "mask_answer_message", "mask_answer_message_check"));
    assert!(has_edge(&document, "mask_answer_message_check", "answer"));
    // The step that reads only the customer's message keeps the guard, whatever the mask does.
    assert_eq!(node(&document, "handoff")["pii_guard"], "block", "{built}");
    // A second pass (a revision) changes nothing.
    assert_eq!(add_pii_protection(built.clone(), &[], true, SAYS_KEEP_FROM_AI), built);
}

#[test]
fn without_the_mask_a_step_that_reads_the_faq_and_the_raw_message_keeps_the_engine_guard() {
    let built = add_pii_protection(SHOP_BOT.to_owned(), &[], false, SAYS_KEEP_FROM_AI);
    let document = parse(&built);
    assert_eq!(node(&document, "answer")["pii_guard"], "block", "{built}");
    assert_eq!(node(&document, "handoff")["pii_guard"], "block", "{built}");
    assert!(document["graph"]["nodes"].as_array().unwrap().iter().all(|node| node["type"] != "text-check"));
}

#[test]
fn a_step_with_the_history_of_the_conversation_keeps_the_engine_guard_even_with_the_mask() {
    let remembering =
        SHOP_BOT.replace("      context:", "      memory: { window: { enabled: true, size: 5 } }\n      context:");
    let built = add_pii_protection(remembering, &[], true, SAYS_KEEP_FROM_AI);
    assert_eq!(node(&parse(&built), "answer")["pii_guard"], "block", "{built}");
}
