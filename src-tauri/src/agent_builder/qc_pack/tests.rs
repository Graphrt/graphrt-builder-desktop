use super::*;

fn flow(rules: &str) -> String {
    format!(
        r"graph:
  nodes:
    - id: numbers
      type: duckdb.query
      sql: >-
        SELECT {{'countries': (SELECT list({{'country': country, 'orders': orders}}) FROM per_country)}} AS facts
    - id: write
      type: llm
      grounding: {{ facts: [[numbers, data, value]], check: numbers }}
    - id: qc
      type: rule-check
      values: {{ facts: [numbers, data, value] }}
      rules:
{rules}
"
    )
}

const ONLY_EMPTY: &str = "        - { id: no_countries, when: 'facts.countries | length == 0', severity: error, message: none }\n        - { id: wrong_month, when: 'facts.month is none', severity: error, message: none }";
const PER_ENTITY: &str = "        - { id: no_countries, when: 'facts.countries | length == 0', severity: error, message: none }\n        - { id: no_orders, for_each: facts.countries, when: 'item.orders == 0', severity: warning, section: '{{ item.country }}', message: none }";

#[test]
fn rules_that_only_look_at_empty_lists_go_back() {
    let problem = entity_qc_problem(&flow(ONLY_EMPTY)).unwrap();

    assert!(problem.contains("`countries` of step `numbers`"), "{problem}");
    assert!(problem.contains("for_each: facts.<list>"), "{problem}");
}

#[test]
fn a_rule_for_each_entity_or_no_entities_or_no_rule_check_passes() {
    assert_eq!(entity_qc_problem(&flow(PER_ENTITY)), None);
    let totals = "graph:\n  nodes:\n    - id: n\n      type: duckdb.query\n      sql: SELECT {'total': 1} AS facts\n    - id: qc\n      type: rule-check\n      rules:\n        - { id: a, when: 'x', severity: error, message: m }\n";
    assert_eq!(entity_qc_problem(totals), None);
    let no_check = "graph:\n  nodes:\n    - id: n\n      type: duckdb.query\n      sql: \"SELECT {'countries': (SELECT list({'c': c}) FROM t)} AS facts\"\n";
    assert_eq!(entity_qc_problem(no_check), None);
}

#[test]
fn the_reply_names_the_checks_in_the_language_of_the_job() {
    let en = checks_line(&flow(PER_ENTITY), Language::English).unwrap();
    assert_eq!(en, "Checks it runs before the report is made: no countries, no orders.");
    let id = checks_line(&flow(ONLY_EMPTY), Language::Indonesian).unwrap();
    assert!(id.starts_with("Cek yang dijalankan sebelum laporan jadi: no countries, wrong month"), "{id}");
}

#[test]
fn one_rule_is_no_list_and_a_long_list_is_cut() {
    let one = "        - { id: only, when: 'x', severity: error, message: m }";
    assert_eq!(checks_line(&flow(one), Language::English), None);
    let many: String =
        (0..9).map(|n| format!("        - {{ id: rule_{n}, when: 'x', severity: error, message: m }}\n")).collect();
    let line = checks_line(&flow(&many), Language::English).unwrap();
    assert!(line.ends_with("rule 5, and 3 more."), "{line}");
}

#[test]
fn a_list_of_a_step_no_model_is_grounded_on_is_not_the_reports_entities() {
    let app_made = "graph:\n  nodes:\n    - id: deck_tables\n      type: duckdb.query\n      sql: \"SELECT {'deck_tables': (SELECT list({'code': code}) FROM cc)} AS value\"\n    - id: qc\n      type: rule-check\n      rules:\n        - { id: a, when: 'x', severity: error, message: m }\n";
    assert_eq!(entity_qc_problem(app_made), None);
}

#[test]
fn the_checks_of_text_are_in_the_list_by_their_titles() {
    // Round 18's p2, turn 4: "show me which checks you do before the text is written", an agent whose checks are
    // three personal data checks and no rule: the list is the steps of the document.
    let document = r"graph:
  nodes:
    - { id: check_no_pii_blocks, type: text-check, title: Check template blocks for personal data }
    - { id: check_no_pii_segment_customers, type: text-check, title: Check segment customer counts for personal data }
    - { id: check_no_pii_numbers, type: text-check, title: Check transaction metrics for personal data }
  edges: []
";
    let line = checks_line(document, Language::English).unwrap();
    assert!(
        line.contains("Check template blocks for personal data")
            && line.contains("Check transaction metrics for personal data"),
        "{line}"
    );
    let one = "graph:\n  nodes:\n    - { id: c, type: text-check, title: Only one }\n  edges: []\n";
    assert_eq!(checks_line(one, Language::English), None, "one check is no list");
}

mod revision {
    use std::sync::Arc;

    use graphrt_llm::mock::MockModel;

    use crate::agent_builder::{
        build_agent_with_model, revise_agent_with_model, BuildRequest, BuilderModel, ModelChoice, ModelProvider,
    };
    use crate::storage::Database;

    const SIMPLE: &str = include_str!("../../../fixtures/flows/simple_answer.yaml");

    /// The simple answer with two checks of text after the model step.
    fn with_checks(second_title: &str) -> String {
        let checks = format!(
            "    - {{ id: check_email, type: text-check, title: Check the answer for emails, text: [answer_question, text], forbid: [{{ detect: email }}], on_fail: error }}\n    - {{ id: check_phone, type: text-check, title: {second_title}, text: [answer_question, text], forbid: [{{ detect: phone }}], on_fail: error }}\n\n"
        );
        SIMPLE
            .replace("    - id: reply\n", &format!("{checks}    - id: reply\n"))
            .replace(
                "    - { source: answer_question, target: reply }",
                "    - { source: answer_question, target: check_email }\n    - { source: check_email, target: check_phone }\n    - { source: check_phone, target: reply }",
            )
    }

    fn reply(document: &str) -> String {
        format!("Agent name: Answers\n```yaml\n{document}```\n")
    }

    #[tokio::test]
    async fn a_change_to_a_check_lists_the_checks_of_the_document() {
        let db = Database::open_in_memory().unwrap();
        let replies = vec![
            MockModel::text(&reply(&with_checks("Check the answer for phone numbers"))),
            MockModel::text(&reply(&with_checks("Check the answer for phone numbers and cards"))),
        ];
        let builder = BuilderModel {
            model: Arc::new(MockModel::new(replies)),
            choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
            available_providers: vec!["openai".into(), "anthropic".into()],
        };
        let request =
            BuildRequest { description: "Answer my questions about the weather".into(), ..Default::default() };
        let agent = build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap();

        let revision =
            revise_agent_with_model(&db, &builder, &agent.id, "Show me which checks you do", &|_| {}).await.unwrap();

        assert!(revision.changed_step_ids.contains(&"check_phone".to_owned()), "{:?}", revision.changed_step_ids);
        assert!(
            revision.explanation.contains("Checks it runs before the report is made: Check the answer for emails, Check the answer for phone numbers and cards"),
            "{}",
            revision.explanation
        );
    }

    /// Round 19's p1: an Indonesian job that asks for an English text got "Checks it runs before the report is made".
    #[tokio::test]
    async fn the_line_of_the_checks_follows_the_language_of_the_person_not_of_the_text() {
        let db = Database::open_in_memory().unwrap();
        let builder = BuilderModel {
            model: Arc::new(MockModel::new(vec![MockModel::text(&reply(&with_checks(
                "Check the answer for phone numbers",
            )))])),
            choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
            available_providers: vec!["openai".into(), "anthropic".into()],
        };
        let job = "Tiap pagi tolong jawab pertanyaan saya tentang cuaca, narasinya Bahasa Inggris dan singkat";
        let request = BuildRequest { description: job.into(), ..Default::default() };

        let agent = build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap();

        let said: String = db
            .list_builder_messages(&agent.id)
            .unwrap()
            .iter()
            .filter_map(|message| message.explanation.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(said.contains("Cek yang dijalankan sebelum laporan jadi: Check the answer for emails"), "{said}");
        assert!(!said.contains("Checks it runs"), "{said}");
    }
}
