use super::*;

const REPORT: &str = r#"
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: month, type: text-input, label: Month }
    - id: numbers
      type: duckdb.query
      sql: SELECT 1 AS facts
    - id: write
      type: llm
      structured_output_enabled: true
      structured_output:
        schema:
          type: object
          properties:
            summary: { type: string }
            items:
              type: array
              items:
                type: object
                properties: { title: { type: string }, status: { type: string } }
      revise:
        checks:
          forbid: [{ text: ";", message: x }]
    - id: qc
      type: rule-check
      rules:
        - { id: no_countries, when: 'x', severity: error, message: m }
        - { id: no_orders, for_each: facts.countries, when: 'y', severity: warning, message: m }
    - id: end
      type: end
      outputs:
        - { variable: summary, value_selector: [write, structured_output, summary] }
  edges:
    - { source: start, target: numbers }
    - { source: numbers, target: write }
    - { source: write, target: qc }
    - { source: qc, target: end }
"#;

const QC: ExtraFiles = ExtraFiles { qc_report: true, evaluation: false };
const EVAL: ExtraFiles = ExtraFiles { qc_report: false, evaluation: true };
const BOTH: ExtraFiles = ExtraFiles { qc_report: true, evaluation: true };

async fn with_catalog<T>(work: impl std::future::Future<Output = T>) -> T {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
    let result = work.await;
    crate::plugins::active::publish_catalog(None);
    result
}

fn step_of(flow: &str, id: &str) -> Json {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).cloned().unwrap_or(Json::Null)
}

fn edges_of(flow: &str) -> Vec<(String, String)> {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    document["graph"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| (edge["source"].as_str().unwrap().to_owned(), edge["target"].as_str().unwrap().to_owned()))
        .collect()
}

#[tokio::test]
async fn a_request_for_a_qc_report_adds_the_report_and_its_file_before_the_end() {
    let made = with_catalog(async { add_evaluation_steps(REPORT.to_owned(), QC) }).await;

    let report = step_of(&made, QC_STEP);
    assert_eq!(report["type"], RENDER);
    assert_eq!(report["sections"][0]["items"], json!(["no countries (error)", "no orders (warning, for each entry)"]));
    assert_eq!(report["sections"][1]["items"], "{{#qc.flags#}}");
    assert_eq!(report["sections"][2]["items"], "{{#write.unsupported#}}");
    let save = step_of(&made, SAVE_QC_STEP);
    assert_eq!(save["path"], "reports/qc-{{#start.month#}}.md");
    assert_eq!(save["content"], "{{#qc_report.data.markdown#}}");
    let edges = edges_of(&made);
    assert!(
        edges.contains(&("qc".into(), "qc_report".into())) && edges.contains(&("save_qc_report".into(), "end".into())),
        "{edges:?}"
    );
    assert!(!edges.contains(&("qc".into(), "end".into())), "{edges:?}");
    assert!(step_of(&made, "end")["outputs"].to_string().contains("qc_report_file"));
    assert!(step_of(&made, EVALUATE_STEP).is_null(), "no reference narrative was asked for");
}

#[tokio::test]
async fn a_reference_narrative_adds_an_input_a_contact_check_and_the_comparison() {
    let made = with_catalog(async { add_evaluation_steps(REPORT.to_owned(), EVAL) }).await;

    let compare = step_of(&made, EVALUATE_STEP);
    assert_eq!(compare["actual"], "{{#write.structured_output.items#}}");
    assert_eq!(compare["reference"], "{{#read_reference.data.content#}}");
    assert_eq!(compare["rubric"], json!({ "forbid": [";"] }));
    assert_eq!(step_of(&made, "read_reference")["path"], "uploads/{{#start.reference_narrative#}}");
    assert_eq!(step_of(&made, "reference_check")["forbid"][0]["detect"], "email");
    assert_eq!(step_of(&made, SAVE_EVALUATION_STEP)["path"], "reports/evaluation-{{#start.month#}}.md");
    let start = step_of(&made, "start");
    assert!(start["variables"].to_string().contains("reference_narrative"), "{start}");
    assert!(step_of(&made, QC_STEP).is_null());
    let order: Vec<(String, String)> = edges_of(&made);
    assert!(order.contains(&("qc".into(), "read_reference".into())), "{order:?}");
}

#[tokio::test]
async fn a_request_for_neither_a_missing_catalog_and_a_second_pass_change_nothing() {
    let asked = ExtraFiles { qc_report: true, evaluation: true };
    assert_eq!(with_catalog(async { add_evaluation_steps(REPORT.to_owned(), ExtraFiles::default()) }).await, REPORT);
    assert_eq!(add_evaluation_steps(REPORT.to_owned(), asked), REPORT, "no catalog, no plugin to run");
    let once = with_catalog(async { add_evaluation_steps(REPORT.to_owned(), asked) }).await;
    let twice = with_catalog({
        let once = once.clone();
        async move { add_evaluation_steps(once, asked) }
    })
    .await;
    assert_eq!(once, twice);
    assert!(once.contains(SAVE_QC_STEP) && once.contains(SAVE_EVALUATION_STEP));
}

#[tokio::test]
async fn without_a_narrative_of_entries_only_the_qc_report_is_added() {
    let no_items = REPORT.replace("title: { type: string }, status: { type: string }", "text: { type: string }");
    let made = with_catalog(async { add_evaluation_steps(no_items, BOTH) }).await;
    assert!(step_of(&made, EVALUATE_STEP).is_null() && !step_of(&made, QC_STEP).is_null());
}

#[tokio::test]
async fn the_reply_names_the_files_in_the_language_of_the_job() {
    let made = with_catalog(async { add_evaluation_steps(REPORT.to_owned(), BOTH) }).await;
    let en = files_line(&made, Language::English).unwrap();
    assert!(
        en.contains("`reports/qc-{{#start.month#}}.md`")
            && en.contains("reference narrative file you give at each run"),
        "{en}"
    );
    assert!(files_line(&made, Language::Indonesian).unwrap().contains("Run ini juga menyimpan laporan QC"));
    assert_eq!(files_line(REPORT, Language::English), None);
}

#[test]
fn the_line_of_the_reply_says_which_files_in_any_wording_of_the_brief() {
    let reply = "I build it.\nAgent name: X\n**Extra files:** qc_report, evaluation\n```yaml\nversion: \"1\"\n```";
    assert_eq!(crate::agent_builder::extract::extra_files(reply), BOTH);
    assert_eq!(crate::agent_builder::extract::extra_files("Extra files: evaluation"), EVAL);
    assert_eq!(crate::agent_builder::extract::extra_files("Extra files: none\nAgent name: X"), ExtraFiles::default());
    assert_eq!(
        crate::agent_builder::extract::extra_files("No such line, only qc_report in the text"),
        ExtraFiles::default()
    );
    assert_eq!(crate::agent_builder::live::opening_text(reply), "I build it.");
}

/// Round 18's p1: the model wrote a summary of the checks and saved it to the file the app saves its report to.
const WITH_MODEL_QC: &str = r#"
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: month, type: text-input, label: Month } ] }
    - { id: qc, type: rule-check, rules: [ { id: a, when: 'x', severity: error, message: m } ] }
    - { id: write_qc_report, type: llm, prompt_template: [ { role: user, text: "Summarize: {{#qc.flags#}}" } ] }
    - { id: save_qc_file, type: local-files.write_file, path: "reports/qc-{{#start.month#}}.md", content: "{{#write_qc_report.text#}}" }
    - { id: narrative, type: llm }
    - { id: save_other, type: local-files.write_file, path: "reports/other.md", content: "{{#narrative.text#}}" }
    - { id: save_qc_report, type: local-files.write_file, path: "reports/qc-{{#start.month#}}.md", content: "{{#qc_report.data.markdown#}}" }
    - { id: qc_report, type: text-compare.render_report }
    - { id: end, type: end }
  edges:
    - { source: start, target: qc }
    - { source: qc, target: write_qc_report }
    - { source: write_qc_report, target: save_qc_file }
    - { source: save_qc_file, target: narrative }
    - { source: narrative, target: save_other }
    - { source: save_other, target: qc_report }
    - { source: qc_report, target: save_qc_report }
    - { source: save_qc_report, target: end }
"#;

#[test]
fn the_models_own_copy_of_the_qc_report_is_left_out_and_the_rest_stays_joined() {
    let mended = drop_model_copy_of_qc_report(WITH_MODEL_QC.to_owned());

    let document: Json = serde_saphyr::from_str(&mended).unwrap();
    let ids: Vec<&str> =
        document["graph"]["nodes"].as_array().unwrap().iter().filter_map(|node| node["id"].as_str()).collect();
    assert_eq!(ids, ["start", "qc", "narrative", "save_other", "save_qc_report", "qc_report", "end"]);
    let edges: Vec<(&str, &str)> = document["graph"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| (edge["source"].as_str().unwrap(), edge["target"].as_str().unwrap()))
        .collect();
    assert!(edges.contains(&("qc", "narrative")), "{edges:?}");
    assert!(edges.iter().all(|(source, target)| !source.contains("qc_file") && !target.contains("qc_file")));
    assert_eq!(drop_model_copy_of_qc_report(mended.clone()), mended, "the second time there is nothing to drop");
}

#[test]
fn a_model_step_that_something_else_reads_stays_when_its_file_copy_goes() {
    let read_elsewhere = WITH_MODEL_QC
        .replace("content: \"{{#narrative.text#}}\"", "content: \"{{#narrative.text#}} {{#write_qc_report.text#}}\"");
    let mended = drop_model_copy_of_qc_report(read_elsewhere);
    assert!(mended.contains("write_qc_report") && !mended.contains("save_qc_file"), "{mended}");
}

#[test]
fn without_the_apps_report_nothing_is_dropped() {
    let none = WITH_MODEL_QC.replace("id: save_qc_report,", "id: other_save,");
    assert_eq!(drop_model_copy_of_qc_report(none.clone()), none);
}
