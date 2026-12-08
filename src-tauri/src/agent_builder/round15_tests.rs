//! The faults of the fifteenth round (claude-haiku-4-5, `/tmp/builder-adv-eval-loop/round-15`) replayed from what the
//! round left. No model is called.

use super::*;
use crate::storage::models::AgentKind;

/// p2 after its third turn (approval added, schedule refused): the document turn 4 was asked to change.
const P2_T3: &str = include_str!("round15_fixtures/p2-t3.yaml");
const TURN4: &str =
    "Write it in English, no semicolons, and every number has to come from the data. Show me which checks you do before the text is written.";
const TURN5: &str = "Add Vietnam to the countries and move the schedule to 9 in the morning.";

#[test]
fn a_message_the_model_found_nothing_to_change_still_gets_its_writing_rule_as_a_check() {
    let changed =
        app_side_change(P2_T3, TURN4, language::Language::English).expect("`no semicolons` is a rule of the app");
    let document: serde_json::Value = serde_saphyr::from_str(&changed).unwrap();
    let forbids = changed.matches("text: ;").count()
        + changed.matches("text: ';'").count()
        + changed.matches("text: \";\"").count();
    assert!(forbids >= 1, "a `forbid` of `;` on the report steps: {document:?}");
}

#[test]
fn a_message_that_names_a_schedule_is_not_left_to_the_models_answer() {
    assert!(app_side_change(P2_T3, TURN5, language::Language::English).is_some());
    assert!(app_side_change(P2_T3, "Add Vietnam to the countries", language::Language::English).is_none());
}

fn agent_with_schedule(db: &Database) -> Agent {
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "CRM report".into(),
            kind: AgentKind::Task,
            description: "I want a monthly report on how our CRM channels performed.".into(),
            flow_yaml: P2_T3.into(),
        })
        .unwrap();
    let trigger = db
        .create_trigger(
            crate::storage::models::NewTrigger {
                agent_id: agent.id.clone(),
                cron_expression: "0 0 8 1 * *".into(),
                timezone: "Asia/Jakarta".into(),
                missed_run_policy: crate::storage::models::MissedRunPolicy::Skip,
                inputs: serde_json::json!({}),
            },
            None,
        )
        .unwrap();
    db.set_trigger_enabled(&trigger.id, false, None).unwrap();
    agent
}

fn model_saying_no_change() -> (std::sync::Arc<graphrt_llm::mock::MockModel>, BuilderModel) {
    let reply = "No change: the workflow includes Vietnam when the files hold it.";
    let mock =
        std::sync::Arc::new(graphrt_llm::mock::MockModel::new(vec![graphrt_llm::mock::MockModel::text(reply); 4]));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["anthropic".into()],
    };
    (mock, builder)
}

#[tokio::test(flavor = "multi_thread")]
async fn turn_5_of_p2_saves_the_hour_even_when_the_model_finds_nothing_to_change() {
    let _catalog = project_tests::PublishedCatalog::publish().await;
    let db = Database::open_in_memory().unwrap();
    let agent = agent_with_schedule(&db);
    let (_mock, builder) = model_saying_no_change();

    let result = revise_agent_with_model(&db, &builder, &agent.id, TURN5, &|_| {}).await.unwrap();

    let saved = db.list_triggers(Some(&agent.id)).unwrap().remove(0);
    assert_eq!(saved.cron_expression, "0 0 9 1 * *", "the hour of the saved schedule moved");
    assert!(result.explanation.contains("09:00") || result.explanation.contains("9"), "{}", result.explanation);
    assert!(!result.explanation.to_lowercase().contains("no schedule"), "{}", result.explanation);
}

#[tokio::test(flavor = "multi_thread")]
async fn turn_4_of_p2_gets_its_no_semicolon_rule_as_a_check_when_the_model_answers() {
    let _catalog = project_tests::PublishedCatalog::publish().await;
    let db = Database::open_in_memory().unwrap();
    let agent = agent_with_schedule(&db);
    let (_mock, builder) = model_saying_no_change();

    let result = revise_agent_with_model(&db, &builder, &agent.id, TURN4, &|_| {}).await.unwrap();

    let saved = db.get_agent(&agent.id).unwrap();
    assert!(saved.flow_yaml.contains("semicolon"), "the report steps check it now: {}", result.explanation);
}

const P1: &str = include_str!("round15_fixtures/p1-final.yaml");

#[test]
fn an_attribution_list_that_came_out_null_on_the_example_files_goes_back_before_the_run_fails() {
    let mut outputs = std::collections::HashMap::new();
    outputs.insert(
        "compute_metrics".to_owned(),
        serde_json::json!({ "data": { "value": { "month": "2026-10", "email_wa_summary": null } } }),
    );
    let problem = step_outputs::attribution_entities_empty(P1, &outputs).expect("the run of p1 failed on this null");
    assert!(
        problem.contains("`compute_metrics.data.value.email_wa_summary`") && problem.contains("coalesce(list("),
        "{problem}"
    );

    outputs.insert(
        "compute_metrics".to_owned(),
        serde_json::json!({ "data": { "value": { "email_wa_summary": [{ "Country": "ID" }] } } }),
    );
    assert_eq!(step_outputs::attribution_entities_empty(P1, &outputs), None);
    assert_eq!(
        step_outputs::attribution_entities_empty(P1, &std::collections::HashMap::new()),
        None,
        "nothing known, nothing said"
    );
}

#[test]
fn two_columns_that_name_brands_make_one_question() {
    use crate::agent_builder::file_structure::{ExampleFileInfo, ValueColumn, ValueColumnKind};
    let scope = |column: &str, values: &[&str]| ValueColumn {
        column: column.into(),
        kind: ValueColumnKind::Scope,
        values: values.iter().map(|value| (*value).to_owned()).collect(),
    };
    let file = ExampleFileInfo {
        name: "raw-transactions.csv".into(),
        value_columns: vec![
            scope("DF", &["AuroraRun.id", "Pinewood.id"]),
            scope("brand", &["Aurora Run", "Pinewood", "Tidewater"]),
        ],
        ..ExampleFileInfo::default()
    };
    let asked = period_scope::questions(
        "graph:\n  nodes: []\n",
        &[file],
        "I want a monthly report",
        language::Language::English,
    );
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(
        asked[0].contains(
            "`DF` (2 values: AuroraRun.id, Pinewood.id) and `brand` (3 values: Aurora Run, Pinewood, Tidewater)"
        ),
        "{asked:?}"
    );
}
