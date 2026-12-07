use super::*;

fn file(name: &str) -> ExampleFileInfo {
    ExampleFileInfo { name: name.into(), ..ExampleFileInfo::default() }
}

fn flow(template_label: &str) -> String {
    format!(
        r#"graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: template_report, type: file, label: "{template_label}" }}
        - {{ variable: last_deck, type: file, label: "Last month's deck (PowerPoint)" }}
    - id: read_uplift
      type: excel-csv.read
      input: "uploads/{{{{#start.template_report#}}}}"
      sheet: Uplift
    - id: fill_deck
      type: pptx-template.fill
      template: "uploads/{{{{#start.last_deck#}}}}"
"#
    )
}

fn attached() -> Vec<ExampleFileInfo> {
    vec![file("template-detail-report.xlsx"), file("aurora-mbr-2026-09.pptx"), file("raw-transactions.csv")]
}

#[test]
fn a_workbook_input_labelled_as_a_deck_goes_back_with_the_files_of_the_right_kind() {
    let problem = input_kind_problem(&flow("Template report deck (PowerPoint)"), &[]).unwrap();

    assert!(
        problem.contains("step `read_uplift` (`excel-csv.read`) reads the input `template_report` labelled \"Template report deck (PowerPoint)\", which is a PowerPoint deck, but it takes a Excel workbook or CSV file"),
        "{problem}"
    );
    assert!(!problem.contains("fill_deck"), "the deck input is read as a deck: {problem}");
}

#[test]
fn the_attached_files_are_listed_and_decide_when_the_input_is_matched_to_one() {
    let files = vec![file("template-report-deck.pptx"), file("monthly.xlsx"), file("tx.csv")];
    let problem = input_kind_problem(&flow("Template report deck"), &files).unwrap();

    assert!(problem.contains("The attached files of that kind are `monthly.xlsx`, `tx.csv`."), "{problem}");
}

#[test]
fn labels_that_fit_the_step_or_say_nothing_sure_pass() {
    for label in
        ["Detail report workbook (Excel)", "Transactions (CSV)", "Template report", "Excel summary exported as CSV"]
    {
        assert_eq!(input_kind_problem(&flow(label), &attached()[..1]), None, "{label}");
        assert_eq!(input_kind_problem(&flow(label), &[]), None, "{label}");
    }
    assert_eq!(input_kind_problem("not: [yaml", &attached()), None);
}

#[test]
fn a_deck_step_reading_a_workbook_input_goes_back_too() {
    let flow = flow("Detail report workbook (Excel)").replace("{{#start.last_deck#}}", "{{#start.template_report#}}");
    let problem = input_kind_problem(&flow, &[]).unwrap();

    assert!(problem.contains("step `fill_deck` (`pptx-template.fill`) reads the input `template_report`"), "{problem}");
    assert!(problem.contains("which is a Excel workbook, but it takes a PowerPoint deck"), "{problem}");
}
