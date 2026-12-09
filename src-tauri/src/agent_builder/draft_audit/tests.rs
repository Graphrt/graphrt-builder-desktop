use super::*;
use crate::flow;
use crate::storage::models::{AgentKind, MissedRunPolicy, NewAgent, NewTrigger};

/// A draft with one approval card and one lookup; `card` and `url` are the values under test.
fn draft(card: &str, url: &str) -> String {
    format!(
        "version: \"1\"
name: audit
description: audit
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: promo_pdf, type: text-input, required: false, label: Promo }}
    - id: look_up
      type: http-request
      title: Look up
      method: GET
      url: \"{url}\"
    - id: confirm
      type: human-input
      title: Check
      prompt: {card:?}
      actions:
        - {{ id: send, title: Send }}
        - {{ id: skip, title: Skip }}
    - id: end
      type: end
      outputs:
        - {{ variable: result, value_selector: [look_up, body], value_type: string }}
  edges:
    - {{ source: start, target: look_up }}
    - {{ source: look_up, target: confirm }}
    - {{ source: confirm, target: end, handle: send }}
"
    )
}

fn problem_of(card: &str, url: &str) -> Option<String> {
    let graph = flow::compile_draft(&draft(card, url)).expect("the fixture compiles");
    draft_problem(&graph)
}

#[test]
fn a_clean_draft_has_no_problem() {
    assert_eq!(problem_of("Send {{#start.promo_pdf#}} to the cafe?", "https://maps.googleapis.com/maps/api/x"), None);
}

#[test]
fn raw_template_code_in_an_approval_card_is_found() {
    let card = "Hello {% if start.promo_pdf %}see the PDF{% endif %}";
    let problem = problem_of(card, "https://maps.googleapis.com/x").expect("a problem");
    assert!(problem.contains("`confirm`") && problem.contains("{% if start.promo_pdf %}"), "{problem}");
    let expression = problem_of("Hi {{ name }}", "https://maps.googleapis.com/x").expect("a problem");
    assert!(expression.contains("{{ name }}"), "{expression}");
}

#[test]
fn invented_and_private_addresses_are_found() {
    for url in [
        "http://[fd00:aa:bb:2250::acd9:7404]/api",
        "https://fd00:aa:bb:2250::acd9:7404/api",
        "http://10.0.0.5/x",
        "http://127.0.0.1:8080/x",
        "http://169.254.169.254/latest/meta-data",
        "http://localhost:3000/x",
        "http://scraper.internal/x",
        "http://8.8.8.8/x",
    ] {
        let problem = problem_of("Send?", url).unwrap_or_else(|| panic!("{url} was accepted"));
        assert!(problem.contains("`look_up`"), "{problem}");
    }
}

#[test]
fn addresses_built_from_a_reference_or_a_real_host_are_left_alone() {
    for url in ["{{#env.SCRAPER_URL#}}/run", "https://maps.googleapis.com:443/maps", "https://api.example-service.io/x"]
    {
        assert_eq!(problem_of("Send?", url), None, "{url}");
    }
}

fn agent_with_schedule(db: &Database, cron: &str) -> String {
    let agent = db
        .create_agent(NewAgent {
            name: "Cafes".into(),
            kind: AgentKind::Task,
            description: "x".into(),
            flow_yaml: draft("Send?", "https://maps.googleapis.com/x"),
        })
        .unwrap();
    db.create_trigger(
        NewTrigger {
            agent_id: agent.id.clone(),
            cron_expression: cron.into(),
            timezone: "Asia/Jakarta".into(),
            missed_run_policy: MissedRunPolicy::Skip,
            inputs: serde_json::json!({}),
        },
        None,
    )
    .unwrap();
    agent.id
}

#[test]
fn an_hourly_schedule_for_an_ask_of_ten_in_the_morning_is_reported() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_schedule(&db, "0 0 * * * *");

    let note = schedule_note(&db, &id, "Setiap jam 10 pagi scrape 10 bisnis", Language::Indonesian).expect("a note");

    assert!(note.contains("0 0 * * * *") && note.contains("setiap hari pukul 10:00"), "{note}");
    let english = schedule_note(&db, &id, "Every day at 10am scrape businesses", Language::English).expect("a note");
    assert!(english.contains("every day at 10:00"), "{english}");
}

#[test]
fn a_matching_schedule_or_no_schedule_asked_gives_no_note() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_schedule(&db, "0 0 10 * * *");

    assert_eq!(schedule_note(&db, &id, "Setiap jam 10 pagi scrape 10 bisnis", Language::Indonesian), None);
    assert_eq!(schedule_note(&db, &id, "Make the greeting warmer", Language::English), None);
}

/// Round 22: a saved `0 0 8 W#2 * *` was called a mismatch with "on the 1st of every month at 08:00", which is what a
/// build reads from the word "monthly" when the text names no day.
#[test]
fn a_monthly_ask_with_no_day_is_not_compared_with_a_saved_working_day() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_schedule(&db, "0 0 8 W#2 * *");
    let ask = "Write it in English\nI want a monthly report at 8 in the morning on how channels performed";
    assert_eq!(schedule_note(&db, &id, ask, Language::English), None);
    // A day that is named is still compared.
    let named = "Run on the 15th of every month at 8 in the morning";
    assert!(schedule_note(&db, &id, named, Language::English).is_some());
}
