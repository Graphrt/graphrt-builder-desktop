use super::*;

#[test]
fn the_suite_asks_for_the_figures_and_the_structure_of_the_example() {
    let expected = Facts::from_text("summary.csv", "Region,Revenue\nNorth,\"1,234,567\"\nSouth,845000\n");
    let vars = [("sales".to_owned(), "inputs/sales.csv".to_owned())];
    let suite = eval_suite("Monthly report", "example-1", "workflow.yaml", &vars, &[expected]);
    assert_eq!(suite["workflow"], "workflow.yaml");
    let test = &suite["tests"][0];
    assert_eq!(test["vars"]["sales"], "inputs/sales.csv");
    let asserts = test["assert"].as_array().unwrap();
    assert_eq!(asserts[0]["type"], "numbers");
    assert!(asserts[0]["value"].as_str().unwrap().contains("1,234,567"));
    assert_eq!(asserts[1]["type"], "icontains-all");
    assert_eq!(asserts[1]["value"], serde_json::json!(["Region", "Revenue"]));
}

#[test]
fn an_example_without_figures_or_names_gives_no_assertion() {
    let suite = eval_suite("A", "c", "w.yaml", &[], &[Facts::from_text("a.txt", "just words here")]);
    assert!(suite["tests"][0]["assert"].as_array().unwrap().is_empty());
}

#[test]
fn a_very_large_table_is_capped() {
    let rows: String = (0..5000).map(|n| format!("r,{}\n", 1000 + n)).collect();
    assert_eq!(figures_of(&Facts::from_text("big.csv", &format!("a,b\n{rows}"))).len(), MAX_FIGURES);
}
