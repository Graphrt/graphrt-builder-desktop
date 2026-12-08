//! A report over a file of two months, two brands and two markets, built with a scripted model:
//! the draft that counts every month and every brand goes back, a draft that the model keeps is
//! built and the person told, and the questions list the values of the person's own file.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::project_tests::PublishedCatalog;
use super::*;

const CSV: &str =
    "Country,DF,created_at,GMV,QTY\nID,AuroraRun.id,2026-10-01,1000.5,2\nID,Pinewood.id,2026-09-02,300,1\n\
                   PH,AuroraRun.ph,2026-10-03,70,1\nPH,Tidewater.ph,2026-09-04,90,3\n";

fn draft(sql: &str) -> String {
    let flow = format!(
        "version: \"1\"\nname: country-report\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        \
- {{ variable: month, type: text-input, required: true, label: \"Month (YYYY-MM)\" }}\n        \
- {{ variable: transactions, type: file, required: true, label: Transactions (CSV) }}\n    \
- id: numbers\n      type: duckdb.query\n      title: Count per country\n      params: {{ month: \"{{{{#start.month#}}}}\" }}\n      \
tables:\n        sales: {{ path: \"uploads/{{{{#start.transactions#}}}}\" }}\n      queries:\n        \
- {{ name: per_country, sql: \"{sql}\" }}\n      sql: \"SELECT {{'countries': (SELECT list({{'country': country, 'orders': orders}}) FROM per_country)}} AS facts\"\n    \
- id: end\n      type: end\n      outputs:\n        - {{ variable: facts, value_selector: [numbers, data, value] }}\n  edges:\n    \
- {{ source: start, target: numbers }}\n    - {{ source: numbers, target: end }}\n"
    );
    format!("This counts orders per country.\nAgent name: Country Report\n```yaml\n{flow}```\n")
}

const UNFILTERED: &str = "SELECT Country AS country, count(*) AS orders FROM sales GROUP BY Country";
const FILTERED: &str = "SELECT Country AS country, count(DISTINCT created_at) AS orders FROM sales \
WHERE strftime(CAST(created_at AS DATE), '%Y-%m') = $month AND DF IN ('AuroraRun.id', 'AuroraRun.ph') GROUP BY Country";

fn builder_replaying(replies: Vec<String>) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    (mock, builder)
}

async fn build(replies: Vec<String>, job: &str) -> (Arc<MockModel>, Agent, String, Database) {
    let _catalog = PublishedCatalog::publish().await;
    let data = tempfile::tempdir().unwrap();
    let csv = data.path().join("transactions.csv");
    std::fs::write(&csv, CSV).unwrap();
    let db = Database::open_in_memory().unwrap();
    let (mock, builder) = builder_replaying(replies);
    let request = BuildRequest {
        description: job.into(),
        kind: Some(AgentKind::Task),
        example_files: vec![csv.display().to_string()],
        ..Default::default()
    };
    let agent = build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap();
    let reply = db.list_builder_messages(&agent.id).unwrap()[0].explanation.clone().unwrap_or_default();
    (mock, agent, reply, db)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_query_over_every_month_and_brand_goes_back_and_the_person_picks_the_brands() {
    let (mock, agent, reply, _db) =
        build(vec![draft(UNFILTERED), draft(FILTERED)], "Monthly orders per country from my CSV").await;

    let requests = mock.requests();
    assert_eq!(requests.len(), 2, "the first draft was sent back once");
    let repair = requests[1].messages.last().unwrap().text();
    assert!(repair.contains("no month filter, so every query adds up every month"), "{repair}");
    assert!(repair.contains("`DF` has 4 values"), "{repair}");
    assert!(!repair.contains("Pinewood"), "the model never reads the values: {repair}");
    assert!(agent.flow_yaml.contains("DF IN"), "{}", agent.flow_yaml);
    // The draft filters by brand with values the person never named: the app does not know they are right,
    // but a filter in the SQL is the model's call and the question is only for an unfiltered column.
    assert!(!reply.contains("has 4 values (AuroraRun.id"), "{reply}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_the_model_keeps_is_built_and_the_person_is_told_and_asked_which_brands() {
    let (mock, agent, reply, _db) = build(vec![draft(UNFILTERED); 5], "Monthly orders per country from my CSV").await;

    assert_eq!(mock.requests().len(), 2, "one repair round, then the checks are given up");
    assert!(agent.flow_yaml.contains("per_country"), "{}", agent.flow_yaml);
    assert!(reply.contains("Some checks did not pass (step `numbers`"), "{reply}");
    assert_eq!(reply.matches("I built the agent anyway").count(), 1, "one sentence for every check given up: {reply}");
    assert!(
        reply.contains(
            "`DF` in `transactions.csv` has 4 values (AuroraRun.id, Pinewood.id, AuroraRun.ph, Tidewater.ph)"
        ),
        "{reply}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_names_a_brand_is_not_asked_which_brands() {
    let (_mock, _agent, reply, _db) =
        build(vec![draft(UNFILTERED); 5], "Monthly orders per country for Pinewood.id").await;

    assert!(!reply.contains("has 4 values"), "{reply}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_to_an_agent_that_already_had_the_problem_is_not_sent_back_and_does_not_tell_it_again() {
    let (_mock, agent, first_reply, db) =
        build(vec![draft(UNFILTERED); 5], "Monthly orders per country from my CSV").await;
    assert!(first_reply.contains("Some checks did not pass (step `numbers`"), "{first_reply}");
    let _catalog = PublishedCatalog::publish().await;
    let changed = draft(&UNFILTERED.replace("count(*) AS orders", "count(*) AS orders, sum(QTY) AS units"));
    let (mock, builder) = builder_replaying(vec![changed]);

    let result = revise_agent_with_model(&db, &builder, &agent.id, "Also count the units", &|_| {}).await.unwrap();

    assert_eq!(mock.requests().len(), 1, "the old problem is not sent back again");
    assert!(result.agent.flow_yaml.contains("units"), "{}", result.agent.flow_yaml);
    let replies: Vec<String> =
        db.list_builder_messages(&agent.id).unwrap().into_iter().filter_map(|message| message.explanation).collect();
    let told = replies.iter().filter(|reply| reply.contains("did not pass (step")).count();
    assert_eq!(told, 1, "only the build says it in full: {replies:?}");
    assert!(
        result.explanation.contains("Still open from before: the month filter"),
        "the change reminds in one short line: {}",
        result.explanation
    );
}
