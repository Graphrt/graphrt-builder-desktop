//! A report built with a scripted model (no real model is called): the narrative step with no
//! `attribution` goes back, a part the request names and no query reads goes back, the parts the data
//! could give are offered in one question, and the questions a default answers are not asked.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::project_tests::PublishedCatalog;
use super::*;

const CSV: &str = "order_id,Country,created_at,GMV,promo_code,sku,campaign_name\n\
1,ID,2026-10-01,1000.5,PROMO1,A1,welcome\n2,PH,2026-10-03,70,,B2,winback\n";

fn flow(sql: &str, attribution: &str) -> String {
    format!(
        "version: \"1\"\nname: country-report\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        \
- {{ variable: month, type: text-input, required: true, label: \"Month (YYYY-MM)\" }}\n        \
- {{ variable: transactions, type: file, required: true, label: Transactions (CSV) }}\n    \
- id: numbers\n      type: duckdb.query\n      title: Count per country\n      params: {{ month: \"{{{{#start.month#}}}}\" }}\n      \
tables:\n        sales: {{ path: \"uploads/{{{{#start.transactions#}}}}\", hash_columns: [order_id] }}\n      queries:\n        \
- {{ name: per_country, sql: \"{sql}\" }}\n      sql: \"SELECT {{'countries': (SELECT list({{'country': country, 'orders': orders}}) FROM per_country)}} AS facts\"\n    \
- id: write\n      type: llm\n      title: Write the report\n      model: {{ provider: anthropic, name: claude-haiku-4-5 }}\n      \
prompt_template:\n        - {{ role: system, text: \"Write one sentence per country from the facts.\" }}\n        \
- {{ role: user, text: \"{{{{#numbers.data.value#}}}}\" }}\n      structured_output_enabled: true\n      structured_output:\n        schema:\n          \
type: object\n          properties:\n            summary: {{ type: string }}\n          required: [summary]\n      grounding:\n        \
facts: [[numbers, data, value]]\n        check: numbers\n        {attribution}\n        on_fail: output\n    \
- id: qc\n      type: rule-check\n      title: Check the numbers\n      values: {{ facts: [numbers, data, value] }}\n      rules:\n        - {{ id: no_countries, when: \"facts.countries | length == 0\", severity: error, message: \"No country found.\" }}\n        - {{ id: no_orders, for_each: facts.countries, when: \"item.orders == 0\", severity: warning, section: \"{{{{ item.country }}}}\", message: \"No orders for {{{{ item.country }}}}: export the transactions again.\" }}\n      on_fail: error\n    \
- id: end\n      type: end\n      outputs:\n        - {{ variable: summary, value_selector: [write, structured_output, summary] }}\n  edges:\n    \
- {{ source: start, target: numbers }}\n    - {{ source: numbers, target: write }}\n    - {{ source: write, target: qc }}\n    - {{ source: qc, target: end }}\n"
    )
}

fn reply(sql: &str, attribution: &str, questions: &[&str]) -> String {
    let asked = if questions.is_empty() {
        String::new()
    } else {
        format!("Questions:\n{}\n", questions.iter().map(|q| format!("- {q}")).collect::<Vec<_>>().join("\n"))
    };
    format!(
        "This writes one sentence per country.\n{asked}Agent name: Country Report\n```yaml\n{}```\n",
        flow(sql, attribution)
    )
}

const MONTH: &str = "WHERE strftime(CAST(created_at AS DATE), '%Y-%m') = $month";
const COUNTRIES: &str = "attribution: { entities: [{ from: [numbers, data, value, countries], label: country }] }";

fn orders() -> String {
    format!("SELECT Country AS country, count(DISTINCT order_id) AS orders FROM sales {MONTH} GROUP BY Country")
}

fn with_promo() -> String {
    format!(
        "SELECT Country AS country, count(DISTINCT order_id) AS orders, count(promo_code) AS promo_orders FROM sales {MONTH} GROUP BY Country"
    )
}

async fn build(replies: Vec<String>, job: &str) -> (Arc<MockModel>, Agent, String) {
    let _catalog = PublishedCatalog::publish().await;
    let data = tempfile::tempdir().unwrap();
    let csv = data.path().join("transactions.csv");
    std::fs::write(&csv, CSV).unwrap();
    let db = Database::open_in_memory().unwrap();
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    let request = BuildRequest {
        description: job.into(),
        kind: Some(AgentKind::Task),
        example_files: vec![csv.display().to_string()],
        ..Default::default()
    };
    let built = build_agent_with_model(&db, &builder, request, &|_| {}).await;
    let agent = built.unwrap_or_else(|error| {
        panic!("{error}; the model was told: {:?}", mock.requests().last().map(|r| r.messages.last().unwrap().text()))
    });
    let explanation = db.list_builder_messages(&agent.id).unwrap()[0].explanation.clone().unwrap_or_default();
    (mock, agent, explanation)
}

const JOB: &str = "Monthly report per country from my transactions CSV";

#[tokio::test(flavor = "multi_thread")]
async fn a_narrative_over_entities_with_no_attribution_goes_back_once() {
    let (mock, agent, _) = build(vec![reply(&orders(), "", &[]), reply(&orders(), COUNTRIES, &[])], JOB).await;

    let requests = mock.requests();
    assert_eq!(requests.len(), 2, "the first draft was sent back once");
    let repair = requests[1].messages.last().unwrap().text();
    assert!(repair.contains("no `attribution`") && repair.contains("`countries`"), "{repair}");
    assert!(agent.flow_yaml.contains("attribution"), "{}", agent.flow_yaml);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kept_draft_is_built_and_the_person_is_told_the_numbers_are_not_checked_per_entity() {
    let (mock, _, explanation) = build(vec![reply(&orders(), "", &[]); 5], JOB).await;

    assert_eq!(mock.requests().len(), 2, "one repair round, then the check is given up");
    assert!(explanation.contains("not checked against the entity that owns them"), "{explanation}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_the_request_names_and_no_query_reads_goes_back() {
    let job = format!("{JOB}, with a promo section");
    let (mock, agent, _) =
        build(vec![reply(&orders(), COUNTRIES, &[]), reply(&with_promo(), COUNTRIES, &[])], &job).await;

    let repair = mock.requests()[1].messages.last().unwrap().text();
    assert!(repair.contains("The request asks for promotions and discounts"), "{repair}");
    assert!(agent.flow_yaml.contains("promo_orders"), "{}", agent.flow_yaml);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_parts_the_data_could_give_are_offered_in_one_question() {
    let (_, _, explanation) = build(vec![reply(&orders(), COUNTRIES, &[])], JOB).await;

    let offered: Vec<&str> =
        explanation.lines().filter(|line| line.contains("Your data also has columns for")).collect();
    assert_eq!(offered.len(), 1, "{explanation}");
    assert!(offered[0].contains("promotions and discounts") && offered[0].contains("top products"), "{explanation}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_about_a_channel_nobody_sends_through_is_not_asked() {
    let asked =
        ["Through which channel should the report be sent, email or WhatsApp?", "Should the report show costs too?"];
    let (_, _, explanation) = build(vec![reply(&orders(), COUNTRIES, &asked)], JOB).await;

    assert!(!explanation.contains("Through which channel"), "{explanation}");
    assert!(explanation.contains("Should the report show costs too?"), "{explanation}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_channel_question_stays_when_the_report_is_to_be_sent() {
    let asked = ["Through which channel should the report be sent, email or WhatsApp?"];
    let job = format!("{JOB} and send it to my team");
    let (_, _, explanation) = build(vec![reply(&orders(), COUNTRIES, &asked)], &job).await;

    assert!(explanation.contains("Through which channel"), "{explanation}");
}

fn without_entity_rule(draft: String) -> String {
    let start = draft.find("- { id: no_orders").unwrap();
    let end = draft[start..].find('\n').unwrap() + start;
    format!("{}{}", draft[..start].trim_end_matches(' ').trim_end_matches('\n'), &draft[end..])
}

#[tokio::test(flavor = "multi_thread")]
async fn checks_that_only_look_at_empty_lists_go_back_and_the_reply_names_the_checks() {
    let first = without_entity_rule(reply(&orders(), COUNTRIES, &[]));
    let (mock, agent, explanation) = build(vec![first, reply(&orders(), COUNTRIES, &[])], JOB).await;

    assert_eq!(mock.requests().len(), 2, "the checks of the first draft went back once");
    let repair = mock.requests()[1].messages.last().unwrap().text();
    assert!(repair.contains("runs for each of them") && repair.contains("`countries` of step `numbers`"), "{repair}");
    assert!(agent.flow_yaml.contains("for_each: facts.countries"), "{}", agent.flow_yaml);
    assert!(explanation.contains("Checks it runs before the report is made: no countries, no orders"), "{explanation}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_for_approval_before_saving_gets_a_human_input_step() {
    // The model's first draft saves a deck with no approval before it; the second has one.
    let deck_step = "    - id: fill\n      type: pptx-template.fill\n      title: Fill the deck\n      template: \"uploads/{{#start.transactions#}}\"\n      values: { summary: \"{{#write.structured_output.summary#}}\" }\n";
    let approval = "    - id: approve\n      type: human-input\n      title: Approve the text\n      prompt: \"Save this text?\\n\\n{{#write.structured_output.summary#}}\"\n      actions: [{ id: approve, title: Approve }, { id: skip, title: Skip }]\n";
    let without =
        reply(&orders(), COUNTRIES, &[]).replace("    - id: end\n", &format!("{deck_step}    - id: end\n")).replace(
            "    - { source: qc, target: end }\n",
            "    - { source: qc, target: fill }\n    - { source: fill, target: end }\n",
        );
    let with = reply(&orders(), COUNTRIES, &[])
        .replace("    - id: end\n", &format!("{approval}{deck_step}    - id: end\n"))
        .replace(
            "    - { source: qc, target: end }\n",
            "    - { source: qc, target: approve }\n    - { source: approve, target: fill, handle: approve }\n    - { source: fill, target: end }\n",
        );
    let job = format!("{JOB}, fill my deck, and I approve it before it is saved");
    let (mock, agent, _) = build(vec![without, with], &job).await;

    let repair = mock.requests().get(1).map(|request| request.messages.last().unwrap().text());
    assert!(
        repair.as_deref().is_some_and(|text| text.contains("asks for approval") && text.contains("step `fill`")),
        "{repair:?}"
    );
    assert!(agent.flow_yaml.contains("human-input"), "{}", agent.flow_yaml);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_for_a_qc_report_and_a_reference_narrative_gets_both_files_without_a_question() {
    let draft = reply(&orders(), COUNTRIES, &[]).replace(
        "summary: { type: string }",
        "summary: { type: string }\n            items: { type: array, items: { type: object, properties: { title: { type: string }, status: { type: string } } } }",
    );
    assert_ne!(draft, reply(&orders(), COUNTRIES, &[]));
    let job =
        format!("{JOB}. Plus file ringkasan temuan pengecekan angka, dan cocokkan dengan tulisan lead CRM bulan ini");
    // The builder read the brief (in Indonesian, with none of the old cue words) and says which files were asked for.
    let draft = draft
        .replace("Agent name: Country Report\n", "Agent name: Country Report\nExtra files: qc_report, evaluation\n");
    let (mock, agent, explanation) = build(vec![draft], &job).await;

    assert_eq!(mock.requests().len(), 1, "the steps the app added pass the checks: no repair round");
    for id in
        ["qc_report", "save_qc_report", "read_reference", "reference_check", "evaluate_narrative", "save_evaluation"]
    {
        assert!(agent.flow_yaml.contains(&format!("id: {id}")), "{id} in {}", agent.flow_yaml);
    }
    assert!(agent.flow_yaml.contains("reference_narrative"), "{}", agent.flow_yaml);
    assert!(explanation.contains("reports/qc-") && explanation.contains("reports/evaluation-"), "{explanation}");
    assert!(
        !explanation.contains("which file") && !explanation.to_lowercase().contains("what format"),
        "{explanation}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_the_app_asks_from_the_file_is_not_asked_a_second_time_by_the_builder() {
    // Round 20, first reply: the app asked which currency each market's money is in, and the builder did too.
    let money = format!(
        "SELECT Country AS country, count(DISTINCT order_id) AS orders, round(sum(GMV), 2) AS gmv_local FROM sales {MONTH} GROUP BY Country"
    );
    let asked = ["[currency] Which currency do the sales in the transactions file use?", "[source] Which account?"];
    let (_, _, explanation) = build(vec![reply(&money, COUNTRIES, &asked)], JOB).await;

    let about_currency = explanation.lines().filter(|line| line.to_lowercase().contains("currenc")).count();
    assert_eq!(about_currency, 1, "one question about the money, the app's: {explanation}");
    assert!(
        !explanation.contains("[currency]") && !explanation.contains("[source]"),
        "the marks are not shown: {explanation}"
    );
    assert!(explanation.contains("Which account?"), "a subject the app did not ask about stays: {explanation}");
}
