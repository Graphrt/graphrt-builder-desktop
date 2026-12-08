use super::*;

fn csv(name: &str, text: &str) -> Facts {
    Facts::from_text(name, text)
}

const EXPECTED: &str = "Region,Orders,Revenue,Growth\nNorth,1520,\"1,234,567\",13.19%\nSouth,980,845000,-2.5%\nTotal,2500,\"2,079,567\",7.1%\n";

#[test]
fn the_same_result_matches_fully() {
    let report = compare(&[csv("summary.csv", EXPECTED)], &[csv("summary.csv", EXPECTED)]);
    assert!(report.passed(), "{report:?}");
    assert_eq!(report.percent(), 100);
    assert_eq!(report.summary(Language::English), "The result matches the example.");
}

#[test]
fn rows_in_another_order_extra_columns_and_extra_figures_do_not_matter() {
    let made = "Region,Revenue,Orders,Growth,Note\nTotal,\"2,079,567\",2500,7.1%,sum of regions 42\nSouth,845000,980,-2.5%,x\nNorth,\"1,234,567\",1520,13.19%,y\n";
    let report = compare(&[csv("summary.csv", EXPECTED)], &[csv("summary.csv", made)]);
    assert!(report.passed(), "{report:?}");
}

#[test]
fn figures_match_with_rounding_both_ways() {
    let made = "The north earned 1.2 million from 1520 orders, up 13.2%. South: 845k, 980 orders, -2.5%. Total 2500 orders, 2.08 million, 7.1%.";
    let report = compare(&[csv("summary.csv", EXPECTED)], &[Facts::from_text("report.md", made)]);
    // The columns are not in a text, the figures are.
    assert!(report.gaps.iter().all(|gap| matches!(gap, Gap::Columns { .. })), "{report:?}");
}

#[test]
fn a_wrong_total_and_a_missing_column_are_named_in_plain_words() {
    let made = "Region,Orders,Revenue\nNorth,1520,\"1,234,567\"\nSouth,980,845000\nTotal,2500,\"2,000,000\"\n";
    let report = compare(&[csv("summary.csv", EXPECTED)], &[csv("summary.csv", made)]);
    assert!(!report.passed());
    let lines = report.lines(Language::English);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("figures of the example are not in the result") && line.contains("2,079,567")),
        "{lines:?}"
    );
    assert!(lines.iter().any(|line| line.contains("columns missing") && line.contains("\"Growth\"")), "{lines:?}");
    assert!(report.percent() < 100 && report.percent() > 50);
    let indonesian = report.lines(Language::Indonesian).join(" ");
    assert!(
        indonesian.contains("angka contoh belum ada di hasil") && indonesian.contains("kolom yang belum ada"),
        "{indonesian}"
    );
}

#[test]
fn the_counterpart_is_the_file_of_the_same_kind_with_most_of_the_figures() {
    let wrong = csv("other.csv", "A,B\n1,2\n");
    let right = csv("made.csv", EXPECTED);
    let report = compare(&[csv("summary.csv", EXPECTED)], &[wrong, right]);
    assert!(report.passed(), "{report:?}");
}

#[test]
fn nothing_made_is_one_gap() {
    let report = compare(&[csv("summary.csv", EXPECTED)], &[Facts::from_text("out.md", "  ")]);
    assert_eq!(report.gaps, [Gap::NothingMade]);
    assert_eq!(report.percent(), 0);
}

#[test]
fn sections_of_a_document_are_found_in_the_result() {
    let expected = Facts::from_text("report.md", "# Summary\nRevenue 5000\n## Risks\nNone 12\n");
    let made = Facts::from_text("r.md", "## summary\nRevenue 5000\nrisks\nNone 12\n");
    assert!(compare(std::slice::from_ref(&expected), &[made]).passed());
    let missing = Facts::from_text("r.md", "## Summary\nRevenue 5000\nNone 12\n");
    let report = compare(&[expected], &[missing]);
    assert!(
        matches!(&report.gaps[..], [Gap::Sections { missing, .. }] if missing == &["Risks".to_owned()]),
        "{report:?}"
    );
}

#[test]
fn json_keys_are_checked() {
    let expected = Facts::from_text("e.json", r#"{"totals":{"revenue":2079567},"regions":[{"name":"North"}]}"#);
    let made = Facts::from_text("m.json", r#"{"totals":{"revenue":2079567},"regions":[{"title":"North"}]}"#);
    let report = compare(&[expected], &[made]);
    assert!(
        matches!(&report.gaps[..], [Gap::Keys { missing, .. }] if missing == &["regions[].name".to_owned()]),
        "{report:?}"
    );
}

#[test]
fn many_missing_items_are_counted_not_listed() {
    let columns: Vec<String> = "abcdefghijkl".chars().map(|c| format!("Col{c}x")).collect();
    let expected = csv("e.csv", &format!("{}\n", columns.join(",")));
    let report = compare(&[expected], &[csv("m.csv", "Other\nx\n")]);
    let line = &report.lines(Language::English)[0];
    assert!(line.contains("(+4)"), "{line}");
}

#[test]
fn figures_copied_into_the_workflow_are_found_but_a_year_and_small_numbers_are_not() {
    let expected = [csv("summary.csv", EXPECTED)];
    let copied =
        "steps:\n  - prompt: 'Write: total revenue is 2,079,567 and North 1,234,567 in 2026, top 3 regions, 7.1%'";
    let found = copied_figures(copied, &expected);
    assert_eq!(found, ["2,079,567", "1,234,567"]);
    assert!(copied_figures(
        "prompt: sum the Revenue column of the file, 2500 rows max",
        &[csv("s.csv", "A\n2026\n3\n")]
    )
    .is_empty());
}

#[test]
fn a_copied_figure_is_a_gap_and_the_fix_request_forbids_copying() {
    let mut report = compare(&[csv("summary.csv", EXPECTED)], &[csv("summary.csv", EXPECTED)]);
    report.add_copied(vec!["2,079,567".to_owned()]);
    assert!(!report.passed());
    assert!(report.lines(Language::English)[0].contains("written into the agent's steps"));
    assert!(report.fix_request(Language::English).contains("never write a figure of the example result into a step"));
    assert!(report.fix_request(Language::Indonesian).contains("jangan menulis angka dari contoh hasil"));
}
