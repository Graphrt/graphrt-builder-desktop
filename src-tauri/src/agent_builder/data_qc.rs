//! Checks of data the job asks for are made with the built-in steps: counted in SQL, decided by rules.
//!
//! "Run a quality check (duplicates, empty values, totals that do not match), stop and tell me when it fails":
//! the builder handed the rows to a model step and let it count the duplicates and decide whether the totals
//! matched. A model counts differently each run and cannot be read by the person who owns the check. The app has
//! steps for exactly this, and used them when the job came with files: `duckdb.query` counts (its tables are
//! files, or the rows an earlier step returned) and `rule-check` decides from the counts, one rule per check,
//! with a message the person can read and change.
//!
//! - the guide says so (`guides/data_checks.md`), and the `duckdb` plugin is listed for such a job whatever the
//!   search ranks ([`crate::plugins::asks_for_data_checks`]);
//! - [`problem`]: a draft for such a job without a `rule-check`, or without a `duckdb.query` to count for it, is
//!   sent back (waivable, [`super::waivers::DATA_QC`]).

use serde_json::Value as Json;

use crate::plugins::asks_for_data_checks;

const COUNTING_STEP: &str = "duckdb.query";
const DECIDING_STEP: &str = "rule-check";

fn has_step(nodes: &[Json], kind: &str) -> bool {
    nodes.iter().any(|node| node.get("type").and_then(Json::as_str) == Some(kind))
}

/// The problem to send back when `job` asks for checks of its data and `flow_yaml` does not make them with
/// `duckdb.query` and `rule-check`; `None` otherwise, and when the catalog has no `duckdb` to count with and the
/// draft has its `rule-check`.
pub(super) fn problem(flow_yaml: &str, job: &str) -> Option<String> {
    if !asks_for_data_checks(job) {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let can_count = crate::plugins::catalog_config_schema(COUNTING_STEP).is_some();
    let counts = has_step(nodes, COUNTING_STEP) || !can_count;
    let decides = has_step(nodes, DECIDING_STEP);
    if counts && decides {
        return None;
    }
    let missing = match (counts, decides) {
        (false, false) => "it has no `duckdb.query` step that counts and no `rule-check` step that decides",
        (false, true) => "its `rule-check` has no `duckdb.query` step that counts for it",
        _ => "it has no `rule-check` step that decides",
    };
    let counting = if can_count {
        "Count what each check needs in SQL in a `duckdb.query` step (a table is a file, or `{ rows: \
         \"{{#<step that fetched>.data.rows#}}\" }`), whose last `sql` returns one row with one value: `SELECT \
         {'duplicates': count(*) - count(DISTINCT <key>), 'empty_<column>': count(*) FILTER (WHERE <column> IS \
         NULL), 'total_gap': <total> - <other total>} AS checks FROM <table>`. Then"
    } else {
        "Then"
    };
    Some(format!(
        "The job asks for checks of its data, and the draft does not make them with the built-in steps: \
         {missing}. {counting} decide in a `rule-check` step whose `values` read those counts (`checks: [<counting \
         step>, data, value]`, a `duckdb.query` has no output `rows`): one rule per check, \
         `severity: error` for what must stop, a `message` that names the count, `on_fail: output`, and an `if-else` \
         on its `passed` output so the steps after it run only when the checks pass and the other branch ends with \
         its `notes` for the person. A model step or a `code` step never counts or decides them: a model only \
         words what the rules found"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const QC_JOB: &str = "Pipeline laporan bulanan bergaya MAP dengan QC: ambil data dari CRM dan data warehouse, \
                          bersihkan dan gabungkan, lakukan quality check (duplikat, nilai kosong, total tidak cocok), \
                          kalau QC gagal berhenti dan beri tahu saya, kalau lolos buat laporan PDF dan minta approval \
                          manager sebelum dikirim ke klien.";

    fn flow(steps: &[(&str, &str)]) -> String {
        let nodes: String =
            steps.iter().map(|(id, kind)| format!("    - id: {id}\n      type: {kind}\n      title: {id}\n")).collect();
        format!(
            "version: \"1\"\nname: qc\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables: []\n\
             {nodes}    - id: end\n      type: end\n      outputs: []\n  edges: []\n"
        )
    }

    async fn checked(steps: &[(&str, &str)], job: &str, with_duckdb: bool) -> Option<String> {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        let catalog = with_duckdb.then(|| std::sync::Arc::new(crate::plugins::tests::report_catalog()));
        crate::plugins::active::publish_catalog(catalog);
        let found = problem(&flow(steps), job);
        crate::plugins::active::publish_catalog(None);
        found
    }

    #[tokio::test]
    async fn checks_a_model_makes_are_sent_back_for_duckdb_and_rule_check() {
        let found = checked(&[("qc", "llm")], QC_JOB, true).await.expect("a problem");
        assert!(found.contains("no `duckdb.query` step that counts and no `rule-check` step that decides"), "{found}");
        assert!(found.contains("count(*) - count(DISTINCT <key>)"), "{found}");
        assert_eq!(super::super::waivers::waivable_in(&found, &[]), [super::super::waivers::DATA_QC]);
        let rules_only = checked(&[("qc", "rule-check"), ("count", "code")], QC_JOB, true).await.expect("a problem");
        assert!(rules_only.contains("its `rule-check` has no `duckdb.query` step that counts for it"), "{rules_only}");
    }

    #[tokio::test]
    async fn checks_made_with_the_built_in_steps_pass() {
        assert_eq!(checked(&[("count", "duckdb.query"), ("qc", "rule-check")], QC_JOB, true).await, None);
        // No duckdb in the catalog: the rules are all that can be asked for.
        assert_eq!(checked(&[("qc", "rule-check")], QC_JOB, false).await, None);
        let no_rules = checked(&[("qc", "llm")], QC_JOB, false).await.expect("a problem");
        assert!(no_rules.contains("it has no `rule-check` step that decides. Then decide"), "{no_rules}");
    }

    #[tokio::test]
    async fn a_job_that_asks_for_no_check_is_left_alone() {
        assert_eq!(checked(&[("write", "llm")], "Tulis balasan sopan untuk keluhan pelanggan", true).await, None);
        assert_eq!(checked(&[("write", "llm")], "Summarize my inbox every morning", true).await, None);
    }
}
