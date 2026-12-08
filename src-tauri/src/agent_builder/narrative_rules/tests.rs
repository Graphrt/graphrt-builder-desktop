use super::*;

fn flow(grounding: &str, closing: &str) -> String {
    format!(
        r"graph:
  nodes:
    - id: numbers
      type: duckdb.query
      sql: >-
        {closing}
    - id: write
      type: llm
      grounding:
        facts: [[numbers, data, value]]
        check: numbers
        {grounding}
"
    )
}

const STORES: &str = "SELECT {'month': $month, 'stores': list(v ORDER BY v.revenue DESC)} AS facts FROM vs_target v";

#[test]
fn a_grounding_over_a_list_of_entities_without_attribution_goes_back() {
    let problem = attribution_problem(&flow("on_fail: output", STORES)).unwrap();

    assert!(
        problem.contains("step `write` is grounded on the facts of `numbers`, whose `stores` is a list of entities"),
        "{problem}"
    );
    assert!(problem.contains("no `attribution`"), "{problem}");
}

#[test]
fn a_struct_list_in_a_subquery_counts_and_a_table_of_cells_does_not() {
    let subquery =
        "SELECT {'countries': (SELECT list({'country': country, 'orders': orders} ORDER BY orders DESC) FROM per_country)} AS facts";
    assert!(attribution_problem(&flow("on_fail: output", subquery)).unwrap().contains("`countries`"));
    let table = "SELECT {'store_table': list(json_array(v.store, v.revenue) ORDER BY v.revenue DESC)} AS facts FROM vs_target v";
    assert_eq!(attribution_problem(&flow("on_fail: output", table)), None);
}

#[test]
fn a_grounding_with_attribution_or_over_plain_facts_passes() {
    let with = "attribution: { entities: [{ from: [numbers, data, value, stores], label: store }] }";
    assert_eq!(attribution_problem(&flow(with, STORES)), None);
    let plain = "SELECT {'month': $month, 'total': sum(revenue)} AS facts FROM per_store";
    assert_eq!(attribution_problem(&flow("on_fail: output", plain)), None);
}
