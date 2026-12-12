//! Revisions of an agent built from example files: the trial run of the steps that need no
//! model, and the checks on what a filter compares a column with. A scripted model replays the
//! replies; no real model is called. The trial needs the duckdb plugin installed on this
//! computer (as the app has it) and node, and is skipped elsewhere.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;
use crate::storage::models::AgentKind;

fn builder_replaying(replies: Vec<String>) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["anthropic".into()],
    };
    (mock, builder)
}

/// A reply with the country report: `per_country` is the query the tests change, `closing` the
/// SQL that reads it.
fn reply(per_country: &str, closing: &str) -> String {
    format!(
        "This counts sales per country.\nAgent name: Country Sales\n```yaml\n\
version: \"1\"\nname: country-sales\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        \
- {{ variable: sales_by_country, type: file, required: true, label: Sales by country CSV }}\n    - id: numbers\n      \
type: duckdb.query\n      title: Count sales\n      tables:\n        sales: {{ path: \"uploads/{{{{#start.sales_by_country#}}}}\" }}\n      \
queries:\n        - {{ name: per_country, sql: \"{per_country}\" }}\n        \
- {{ name: per_df, sql: \"SELECT DF, count(*) AS n FROM sales GROUP BY DF\" }}\n      sql: \"{closing}\"\n    - id: end\n      \
type: end\n      outputs:\n        - {{ variable: rows, value_selector: [numbers, data] }}\n  edges:\n    - {{ source: start, target: numbers }}\n    \
- {{ source: numbers, target: end }}\n```\n"
    )
}

const ALL_COUNTRIES: &str = "SELECT Country, DF, sum(GMV) AS gmv_local FROM sales GROUP BY Country, DF";
const CLOSING: &str =
    "SELECT per_country.Country, per_country.DF, gmv_local, n FROM per_country JOIN per_df ON per_country.DF = per_df.DF";

/// Builds the agent from a CSV of `Country,DF,GMV` rows with country codes, returns it with the
/// folder of the file (kept alive) and the path of the file.
async fn built_from_csv(
    db: &Database,
    first_reply: Option<String>,
) -> Option<(Agent, tempfile::TempDir, std::path::PathBuf, crate::plugins::tests::Fixture)> {
    built_from_csv_for(db, first_reply, "Count sales per country from my CSV").await
}

/// [`built_from_csv`] for the job `description`.
async fn built_from_csv_for(
    db: &Database,
    first_reply: Option<String>,
    description: &str,
) -> Option<(Agent, tempfile::TempDir, std::path::PathBuf, crate::plugins::tests::Fixture)> {
    let plugin = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default())
        .join(".local/share/com.graphrt.desktop/plugins/duckdb");
    if !plugin.join("graphrt-plugin.json").is_file()
        || std::process::Command::new("node").arg("--version").output().is_err()
    {
        eprintln!("the duckdb plugin or node is not installed here: skipped");
        return None;
    }
    let rig = crate::plugins::tests::Fixture::new();
    rig.service.link_project_plugin(&plugin).await.unwrap();
    rig.service.activate();
    let data = tempfile::tempdir().unwrap();
    let csv = data.path().join("sales-by-country.csv");
    std::fs::write(&csv, "Country,DF,GMV\nID,a,10.5\nPH,a,3\nVN,b,20\n").unwrap();
    let (_mock, builder) = builder_replaying(vec![first_reply.unwrap_or_else(|| reply(ALL_COUNTRIES, CLOSING))]);
    let request = BuildRequest {
        description: description.into(),
        kind: Some(AgentKind::Task),
        example_files: vec![csv.display().to_string()],
        ..Default::default()
    };
    let agent = build_agent_with_model(db, &builder, request, &|_| {}).await.unwrap();
    Some((agent, data, csv, rig))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revision_is_tried_on_the_example_file_the_agent_kept_and_a_sql_error_is_repaired() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let db = Database::open_in_memory().unwrap();
    let Some((agent, _data, _csv, _rig)) = built_from_csv(&db, None).await else { return };
    let ambiguous = reply(ALL_COUNTRIES, "SELECT DF, gmv_local, n, list_transform([1], x -> x) AS one FROM per_country JOIN per_df ON per_country.DF = per_df.DF");
    let fixed = reply(ALL_COUNTRIES, &CLOSING.replace("gmv_local, n", "gmv_local, n, n AS again"));
    let (mock, builder) = builder_replaying(vec![ambiguous, fixed]);

    let result = revise_agent_with_model(&db, &builder, &agent.id, "Also show n twice", &|_| {}).await.unwrap();
    crate::plugins::active::publish(None);

    let requests = mock.requests();
    assert_eq!(requests.len(), 2, "the first draft of the revision was sent back once");
    let repair = requests[1].messages.last().unwrap().text();
    assert!(repair.contains("Ambiguous reference to column name") && repair.contains("`numbers`"), "{repair}");
    assert!(result.agent.flow_yaml.contains("n AS again"), "{}", result.agent.flow_yaml);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revision_whose_example_file_moved_says_it_did_not_try_the_steps() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let db = Database::open_in_memory().unwrap();
    let Some((agent, _data, csv, _rig)) = built_from_csv(&db, None).await else { return };
    std::fs::remove_file(&csv).unwrap();
    let fixed = reply(ALL_COUNTRIES, &CLOSING.replace("gmv_local, n", "gmv_local, n, n AS again"));
    let (_mock, builder) = builder_replaying(vec![fixed]);

    let result = revise_agent_with_model(&db, &builder, &agent.id, "Also show n twice", &|_| {}).await.unwrap();
    crate::plugins::active::publish(None);

    assert!(result.explanation.contains("I did not try the SQL steps on your example files"), "{}", result.explanation);
    assert!(result.explanation.contains("is not on this computer"), "{}", result.explanation);
}

#[tokio::test(flavor = "multi_thread")]
async fn adding_a_country_where_nothing_was_filtered_does_not_narrow_the_report() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let db = Database::open_in_memory().unwrap();
    let Some((agent, _data, _csv, _rig)) = built_from_csv(&db, None).await else { return };
    let narrowed = reply(
        "SELECT Country, DF, sum(GMV) AS gmv_local FROM sales WHERE Country IN ('Vietnam') GROUP BY Country, DF",
        CLOSING,
    );
    let asks = "No change: Vietnam is already in the numbers, because the report counts every country in the file. Do you want it limited to some countries?".to_owned();
    let (mock, builder) = builder_replaying(vec![narrowed, asks]);

    let result =
        revise_agent_with_model(&db, &builder, &agent.id, "Add Vietnam to the countries", &|_| {}).await.unwrap();
    crate::plugins::active::publish(None);

    let repair = mock.requests()[1].messages.last().unwrap().text();
    assert!(repair.contains("did not filter `Country` before"), "{repair}");
    assert_eq!(result.agent.flow_yaml, agent.flow_yaml, "nothing was narrowed");
    assert!(result.explanation.contains("already in the numbers"), "{}", result.explanation);
}

#[tokio::test(flavor = "multi_thread")]
async fn adding_a_country_keeps_the_ones_it_had_and_uses_the_codes_the_file_holds() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let db = Database::open_in_memory().unwrap();
    let Some((agent, _data, _csv, _rig)) = built_from_csv(&db, None).await else { return };
    // The agent already limits the countries (set up by an earlier message).
    let filtered = |values: &str| {
        reply(
            &format!(
                "SELECT Country, DF, sum(GMV) AS gmv_local FROM sales WHERE Country IN ({values}) GROUP BY Country, DF"
            ),
            CLOSING,
        )
    };
    let (_mock, builder) = builder_replaying(vec![filtered("'ID', 'PH'")]);
    let limited =
        revise_agent_with_model(&db, &builder, &agent.id, "Only Indonesia and the Philippines", &|_| {}).await.unwrap();
    let (mock, builder) =
        builder_replaying(vec![filtered("'Vietnam'"), filtered("'ID', 'PH', 'Vietnam'"), filtered("'ID', 'PH', 'VN'")]);

    let result = revise_agent_with_model(&db, &builder, &limited.agent.id, "Add Vietnam to the countries", &|_| {})
        .await
        .unwrap();
    crate::plugins::active::publish(None);

    let requests = mock.requests();
    assert_eq!(requests.len(), 3);
    assert!(requests[1].messages.last().unwrap().text().contains("IN ('ID', 'PH', 'Vietnam')"));
    let third = requests[2].messages.last().unwrap().text();
    assert!(third.contains("`Vietnam` is not a value of the column `Country`") && third.contains("`'VN'`"), "{third}");
    assert!(result.agent.flow_yaml.contains("IN ('ID', 'PH', 'VN')"), "{}", result.agent.flow_yaml);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_build_does_not_ask_what_the_files_and_the_inputs_answer_but_still_asks_the_channel() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let db = Database::open_in_memory().unwrap();
    let asked = "Questions:\n\
        - File mana yang jadi ringkasan: sales-by-country.csv atau file lain?\n\
        - What month should the report cover?\n\
        - Mau dikirim lewat WhatsApp atau Email?\n\
        - Which file should be the main data source?\n";
    let with_month = reply(ALL_COUNTRIES, CLOSING).replacen("Agent name:", &format!("{asked}Agent name:"), 1).replacen(
        "variables:\n",
        "variables:\n        - { variable: month, type: text-input, required: true, label: Month }\n",
        1,
    );
    // The job sends the result, so the channel is the person's to choose (a job that sends nothing is not asked, see
    // `derivable_questions.yaml`: this test used to name no sending and was left behind when that rule came in).
    let job = "Count sales per country from my CSV and send me the result";
    let Some((agent, _data, _csv, _rig)) = built_from_csv_for(&db, Some(with_month), job).await else { return };
    crate::plugins::active::publish(None);

    let messages = db.list_builder_messages(&agent.id).unwrap();
    let said = messages.iter().filter_map(|message| message.explanation.clone()).collect::<Vec<_>>().join("\n");
    assert!(said.contains("Mau dikirim lewat WhatsApp atau Email?"), "{said}");
    assert!(
        !said.contains("What month") && !said.contains("File mana") && !said.contains("main data source"),
        "{said}"
    );
}

/// A report draft with a model step, a rule on its facts and an approval; `when` is the rule's expression.
fn report_with_rule(when: &str) -> String {
    format!(
        "This counts sales per country and writes a note.\nAgent name: Country Sales\n```yaml\n\
version: \"1\"\nname: country-sales\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        \
- {{ variable: sales_by_country, type: file, required: true, label: Sales by country CSV }}\n        \
- {{ variable: countries, type: text-input, required: true, default: \"ID,PH,VN\", label: Countries }}\n    - id: numbers\n      \
type: duckdb.query\n      title: Count sales\n      tables:\n        sales: {{ path: \"uploads/{{{{#start.sales_by_country#}}}}\" }}\n      \
sql: \"SELECT {{'countries': (SELECT list(DISTINCT Country) FROM sales WHERE DF IN ('a', 'b'))}} AS value\"\n    - id: write\n      type: llm\n      \
title: Write the note\n      model: {{ provider: openai, name: gpt-4o-mini }}\n      prompt_template:\n        \
- {{ role: user, text: \"Write one sentence about {{{{#numbers.data.value#}}}}\" }}\n    - id: check\n      type: rule-check\n      \
title: Check the countries\n      values:\n        facts: [numbers, data, value]\n        countries: [start, countries]\n      \
rules:\n        - {{ id: missing_countries, when: \"{when}\", severity: error, message: \"Some countries have no sales\" }}\n      \
on_fail: error\n    - id: end\n      type: end\n      outputs:\n        - {{ variable: note, value_selector: [write, text] }}\n  \
edges:\n    - {{ source: start, target: numbers }}\n    - {{ source: numbers, target: write }}\n    \
- {{ source: write, target: check }}\n    - {{ source: check, target: end }}\n```\n"
    )
}

/// Round 24: a rule that calls `.split` (the engine has no such method) built fine and failed at the first run. The
/// trial now runs the draft with a made-up model on the example file, the failure goes back as a repair round, and
/// the second reply is the one kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_rule_that_fails_when_it_runs_is_sent_back_by_the_trial_run_and_repaired() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let plugin = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default())
        .join(".local/share/com.graphrt.desktop/plugins/duckdb");
    if !plugin.join("graphrt-plugin.json").is_file()
        || std::process::Command::new("node").arg("--version").output().is_err()
    {
        eprintln!("the duckdb plugin or node is not installed here: skipped");
        return;
    }
    let rig = crate::plugins::tests::Fixture::new();
    rig.service.link_project_plugin(&plugin).await.unwrap();
    rig.service.activate();
    let data = tempfile::tempdir().unwrap();
    let csv = data.path().join("sales-by-country.csv");
    std::fs::write(&csv, "Country,DF,GMV\nID,a,10.5\nPH,a,3\nVN,b,20\n").unwrap();
    let bad = report_with_rule("facts.countries is none or facts.countries | length < (countries.split(',') | length)");
    let good = report_with_rule("facts.countries is none or facts.countries | length < 3");
    let (mock, builder) = builder_replaying(vec![bad, good.clone(), good.clone(), good.clone(), good]);
    let db = Database::open_in_memory().unwrap();
    let request = BuildRequest {
        description: "Count sales per country from my CSV and write a note".into(),
        kind: Some(AgentKind::Task),
        example_files: vec![csv.display().to_string()],
        ..Default::default()
    };
    let started = std::time::Instant::now();
    let result = build_agent_with_model(&db, &builder, request, &|_| {}).await;
    for (n, request) in mock.requests().iter().enumerate() {
        eprintln!("TRIAL-REQ {n}: {}", request.messages.last().unwrap().text().chars().take(900).collect::<String>());
    }
    eprintln!("TRIAL-BUILD seconds {:.1}", started.elapsed().as_secs_f64());
    let agent = result.unwrap();
    crate::plugins::active::publish(None);

    let requests = mock.requests();
    assert_eq!(requests.len(), 2, "one repair round for the rule");
    let second = requests[1].messages.last().unwrap().text();
    assert!(second.contains("step `check`") && second.contains("split"), "{second}");
    assert!(!agent.flow_yaml.contains("split"), "{}", agent.flow_yaml);
}

/// Item 374's round 3 (R6): the check's fix came back with a step that fails on the example files every time, the
/// repairs ran out, and the change was saved with a note as a person's change is: the agent no longer ran. A change the
/// app asked for is not saved then; the agent stays as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_fix_of_the_check_whose_trial_still_fails_is_not_saved() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let db = Database::open_in_memory().unwrap();
    let Some((agent, _data, _csv, _rig)) = built_from_csv(&db, None).await else { return };
    let broken = reply(ALL_COUNTRIES, "SELECT DF, gmv_local, n, list_transform([1], x -> x) AS one FROM per_country JOIN per_df ON per_country.DF = per_df.DF");
    let mut replies: Vec<String> = (0..12).map(|_| broken.clone()).collect();
    replies.push("The step still fails on the example file.".to_owned());
    let (_mock, builder) = builder_replaying(replies);

    let result = revise_from_the_app(&db, &builder, &agent.id, "Also show n twice", &|_| {}).await;
    crate::plugins::active::publish(None);

    assert!(result.is_err(), "the fix is not saved: {:?}", result.map(|revision| revision.summary));
    assert_eq!(db.get_agent(&agent.id).unwrap().flow_yaml, agent.flow_yaml, "the agent stays as it was");
}
