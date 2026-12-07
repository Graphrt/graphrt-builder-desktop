use super::*;

const NUMBERS_SQL: &str = "SELECT {\n  'crm_per_country': (SELECT list({'country': country, 'crm_gmv': crm_gmv} ORDER BY crm_gmv DESC) FROM crm_per_country),\n  'customers_per_segment': (SELECT list({'segment': segment, 'unique_customers': unique_customers}) FROM customers_per_segment),\n  'customers_by_country': (SELECT list({'country': country, 'segment': segment, 'unique_customers': n}) FROM by_country_segment),\n  'month': $month\n} AS value";

fn draft(prompt: &str) -> String {
    let sql: String = NUMBERS_SQL.lines().map(|line| format!("        {line}\n")).collect();
    let prompt: String = prompt.lines().map(|line| format!("            {line}\n")).collect();
    format!(
        "graph:\n  nodes:\n    - id: start\n      type: start\n    - id: numbers\n      type: duckdb.query\n      sql: |\n{sql}    - id: write\n      type: llm\n      prompt_template:\n        - role: user\n          text: |\n{prompt}      grounding:\n        facts: [[numbers, data, value]]\n        attribution:\n          entities:\n            - from: [numbers, data, value, crm_per_country]\n              label: country\n"
    )
}

#[test]
fn a_fact_with_no_country_key_told_next_to_an_entry_per_country_goes_back() {
    let flow = draft("Write one entry per country. For segments use customers_per_segment to say how many customers each segment has.");

    let problem = fact_without_the_entry_key(&flow).unwrap();

    assert!(problem.contains("`customers_per_segment` has no `country` key"), "{problem}");
    assert!(problem.contains("`segment`, `unique_customers`"), "{problem}");
    assert!(!problem.contains("`crm_per_country` has no"), "the entity fact itself is the grain: {problem}");
}

#[test]
fn a_fact_split_by_country_or_meant_for_the_summary_passes() {
    let split = draft("Write one entry per country. For segments use customers_by_country in each country's entry.");
    let summary = draft("Write one entry per country. Use customers_per_segment in the overall summary only.");
    let untold = draft("Write one entry per country.");

    assert_eq!(fact_without_the_entry_key(&split), None);
    assert_eq!(fact_without_the_entry_key(&summary), None);
    assert_eq!(fact_without_the_entry_key(&untold), None);
    assert_eq!(fact_without_the_entry_key("not: [yaml"), None);
}

#[test]
fn a_longer_name_is_not_the_fact() {
    let flow = draft("Write one entry per country. Use customers_per_segment_total for the whole report.");
    assert_eq!(fact_without_the_entry_key(&flow), None);
}

fn untied(prompt: &str) -> String {
    let sql: String = NUMBERS_SQL.lines().map(|line| format!("        {line}\n")).collect();
    let prompt: String = prompt.lines().map(|line| format!("            {line}\n")).collect();
    format!(
        "graph:\n  nodes:\n    - id: start\n      type: start\n    - id: numbers\n      type: duckdb.query\n      sql: |\n{sql}    - id: write\n      type: llm\n      prompt_template:\n        - role: user\n          text: |\n{prompt}"
    )
}

#[test]
fn with_no_attribution_an_entry_for_each_country_still_needs_the_key_on_the_facts_it_is_told() {
    let flow = untied(
        "Countries: {{#numbers.data.value.crm_per_country#}}\nSegments: {{#numbers.data.value.customers_per_segment#}}\nWrite one entry for each country, and under it one for each segment.",
    );
    let problem = fact_without_the_entry_key(&flow).unwrap();
    assert!(problem.contains("`customers_per_segment` has no `country` key"), "{problem}");

    let split = untied(
        "Countries: {{#numbers.data.value.crm_per_country#}}\nSegments: {{#numbers.data.value.customers_by_country#}}\nWrite one entry for each country, and under it one for each segment.",
    );
    assert_eq!(fact_without_the_entry_key(&split), None);
    let whole = untied(
        "Countries: {{#numbers.data.value.crm_per_country#}}\nSegments: {{#numbers.data.value.customers_per_segment#}} for the overall summary only.\nWrite one entry for each country.",
    );
    assert_eq!(fact_without_the_entry_key(&whole), None);
    let no_entries = untied(
        "Countries: {{#numbers.data.value.crm_per_country#}}\nSegments: {{#numbers.data.value.customers_per_segment#}}",
    );
    assert_eq!(fact_without_the_entry_key(&no_entries), None);
}
