//! The deck step of the sixth retest through the whole build with a scripted model: a deck with no
//! marks gets a template map written from its own labels, and a map that names what the deck lacks
//! goes back to the model. No real model is called.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;

const JOB: &str = "Every month fill last month's deck with the CRM numbers per country. The result is the deck.";

fn flow(map_rows: &str) -> String {
    format!(
        "version: \"1\"\nname: deck report\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - {{ variable: deck, type: file, required: true, label: \"Last month's deck (aurora-mbr-2026-09.pptx)\" }}\n    - id: numbers\n      type: duckdb.query\n      sql: \"SELECT {{ 'countries': [{{'code': 'ID', 'crm': [1, 2], 'headline': 'x'}}] }} AS value\"\n    - id: fill_deck\n      type: pptx-template.fill\n      template: \"uploads/{{{{#start.deck#}}}}\"\n      output_name: report.pptx\n      values:\n        countries: \"{{{{#numbers.data.value.countries#}}}}\"\n      map:\n        version: 1\n        slides:\n          - for_each: countries\n            match: {{ title: \"Concept Level - Aurora Run {{{{code}}}}: CRM Contributions\", has_table: true }}\n            tables:\n              - find: {{ contains: Total Campaign }}\n                label_column: 2\n                first_column: 3\n                rows: {map_rows}\n            shapes:\n              - {{ find: {{ starts_with: CRM converted }}, text: \"{{{{headline}}}}\" }}\n          - match: {{ index: 1 }}\n            shapes:\n              - {{ find: {{ text: September 2026 }}, text: October 2026 }}\n          - for_each: countries\n            match: {{ title: \"Concept Level - Aurora Run {{{{code}}}}: CRM Contributions\", has_table: false }}\n            shapes:\n              - find: {{ contains: \"Overall performance:\" }}\n                paragraphs:\n                  - {{ section: \"Overall performance:\", text: \"{{{{headline}}}}\" }}\n                  - {{ section: \"Campaign performance:\", text: \"{{{{headline}}}}\" }}\n                  - {{ section: \"Segment performance:\", text: \"{{{{headline}}}}\" }}\n                  - {{ section: \"SKU performance:\", text: \"{{{{headline}}}}\" }}\n    - id: end\n      type: end\n      outputs:\n        - {{ variable: deck, value_selector: [fill_deck, data, deck] }}\n  edges:\n    - {{ source: start, target: numbers }}\n    - {{ source: numbers, target: fill_deck }}\n    - {{ source: fill_deck, target: end }}\n"
    )
}

fn reply(flow: &str) -> String {
    format!("I fill the deck from its own labels.\nAgent name: Deck report\n```yaml\n{flow}```\n")
}

#[tokio::test]
async fn a_map_naming_a_row_the_deck_lacks_goes_back_and_the_fixed_map_is_kept_in_the_document() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
    let db = Database::open_in_memory().unwrap();
    let wrong = flow("{ Total: \"{{crm}}\", SMS: \"{{crm}}\" }");
    let right = flow("{ Total: \"{{crm}}\", Email: \"{{crm}}\" }");
    let mock = Arc::new(MockModel::new(vec![MockModel::text(&reply(&wrong)), MockModel::text(&reply(&right))]));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    let deck = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/example-files/aurora-mbr-2026-09.pptx");
    let request = BuildRequest {
        description: JOB.into(),
        kind: Some(AgentKind::Task),
        example_files: vec![deck.to_string_lossy().into_owned()],
        ..Default::default()
    };

    let built = build_agent_with_model(&db, &builder, request, &|_| {}).await;
    crate::plugins::active::publish_catalog(None);

    let agent = built.unwrap();
    let requests = mock.requests();
    assert_eq!(requests.len(), 2, "one repair round");
    let first = requests[0].messages.iter().map(|message| message.text()).collect::<Vec<_>>().join("\n");
    assert!(first.contains("row names: Total | Email | WA"), "the model is shown the deck's labels: {first}");
    let repair = requests[1].messages.last().unwrap().text();
    assert!(repair.contains("no row named \"SMS\" in column 2"), "{repair}");
    assert!(repair.contains("the rows Total, Email, WA"), "{repair}");
    assert!(agent.flow_yaml.contains("Email:") && !agent.flow_yaml.contains("SMS"), "{}", agent.flow_yaml);
    // For a run the map is a file in the agent's folder.
    let folder = tempfile::tempdir().unwrap();
    let to_run = crate::deck_map::materialize(&agent.flow_yaml, folder.path()).unwrap();
    assert!(to_run.contains("map: deck-maps/fill_deck.yaml"), "{to_run}");
    assert!(folder.path().join("deck-maps/fill_deck.yaml").is_file());
}
