//! The example files' structure, kept per agent so chat revisions see it too.
//!
//! A build with example files ([`super::file_structure`]) saves their structure note, column
//! names and file names in the agent's settings (removed with the agent). Revisions, typed in
//! the chat or sent by "Ask the builder to fix this step", put the note in their prompt and
//! check the columns a SQL step hashes or drops against these, like the build. No cell value and
//! no copy of a file is kept: the note holds names and type guesses only. The files' paths are
//! kept as references, so a revision can try the steps that need no model on them like the build
//! does (`dry_run`, 25 MB and 60 seconds, nothing sent to a model). They stay in the agent's own
//! settings and go with the agent when it is deleted; a file that moved is skipped with a sentence.

use serde::{Deserialize, Serialize};

use super::file_structure::{AttachedFiles, ExampleFileInfo};
use crate::error::AppResult;
use crate::storage::Database;

/// Agent setting key of the saved structure.
pub(super) const SETTING_KEY: &str = "example_files_structure";

/// What a revision learns about the files the agent was built from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SavedFiles {
    /// The structure note the build prompt carried.
    pub note: String,
    /// The column names of the files' tables.
    #[serde(default)]
    pub columns: Vec<String>,
    /// The files' own names (no folder): job words that pick the report guide.
    #[serde(default)]
    pub file_names: Vec<String>,
    /// The files' names with their sheets, for the draft checks of a revision. Records saved
    /// before this existed have none and are read as their file names without sheets.
    #[serde(default)]
    pub files: Vec<ExampleFileInfo>,
    /// Where the files were when the agent was built (references, never copies), for the trial
    /// run of a revision. Records saved before this existed have none: the trial is then skipped.
    #[serde(default)]
    pub paths: Vec<String>,
}

/// Saves the structure of the example files `agent_id` was built from.
///
/// # Errors
/// Storage errors.
pub(super) fn save(
    db: &Database,
    agent_id: &str,
    attached: &AttachedFiles,
    file_names: Vec<String>,
    paths: &[String],
) -> AppResult<()> {
    let saved = SavedFiles {
        note: attached.note.clone(),
        columns: attached.columns.clone(),
        file_names,
        files: attached.files.clone(),
        paths: paths.iter().map(|path| path.trim().to_owned()).filter(|path| !path.is_empty()).collect(),
    };
    db.set_agent_setting(agent_id, SETTING_KEY, &serde_json::to_value(&saved)?)
}

/// The saved structure of `agent_id`, `None` for an agent built without example files.
/// A damaged record is logged and counts as none, so it never blocks a revision.
///
/// # Errors
/// Storage errors.
pub(super) fn load(db: &Database, agent_id: &str) -> AppResult<Option<SavedFiles>> {
    let Some(value) = db.get_agent_setting(agent_id, SETTING_KEY)? else { return Ok(None) };
    match serde_json::from_value::<SavedFiles>(value) {
        Ok(saved) if saved.note.trim().is_empty() => Ok(None),
        Ok(mut saved) => {
            if saved.files.is_empty() {
                saved.files = saved
                    .file_names
                    .iter()
                    .map(|name| ExampleFileInfo { name: name.clone(), ..ExampleFileInfo::default() })
                    .collect();
            }
            Ok(Some(saved))
        }
        Err(error) => {
            log::warn!("the saved example file structure of agent {agent_id} is damaged: {error}");
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use graphrt_llm::mock::MockModel;
    use serde_json::json;

    use super::*;
    use crate::agent_builder::file_structure::NOTE_HEADING;
    use crate::agent_builder::{build_agent_with_model, revise_agent_with_model, BuildRequest, BuilderModel};
    use crate::credentials::{ModelChoice, ModelProvider};
    use crate::error::AppError;
    use crate::storage::models::{AgentKind, NewAgent};
    use crate::storage::test_support::{create_test_agent, test_database};

    /// The worked report example: hashes `order_id`, drops `customer_email` and `customer_phone`.
    /// The report example as written in the prompt.
    const EXAMPLE: &str = include_str!("../../fixtures/flows/report_from_data.yaml");
    /// The report example as this app's graphrt runs it (see `report_example_for_this_runtime`).
    static REPORT_FROM_DATA: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(crate::agent_builder::report_job::report_example_for_this_runtime);
    /// Header of the fictional sales file the agent is built from.
    const SALES_HEADER: &str = "order_id,order_date,store,amount,customer_email,customer_phone";
    /// Cell values of that file: none of them may be kept.
    const SALES_ROW: &str = "ORD-5512,2026-10-03,Kopi Senja Lampung,1520.75,ana@example.test,+62 811 000 111";

    /// A builder that drafts in full, replaying `replies`.
    fn mock_builder(replies: &[String]) -> (Arc<MockModel>, BuilderModel) {
        let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
        let builder = BuilderModel {
            model: mock.clone(),
            choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
            available_providers: vec!["anthropic".into()],
        };
        (mock, builder)
    }

    fn reply(flow_yaml: &str) -> String {
        // With an opening sentence: a reply with no words is asked for them (`empty_reply`), one more call.
        format!("The report is made per store.\nAgent name: Monthly Store Report\n```yaml\n{flow_yaml}```\n")
    }

    /// The report example retitled, so a revision changes something.
    fn retitled_report() -> String {
        crate::agent_builder::report_job::for_this_runtime(
            &EXAMPLE.replace("title: Compute the numbers per store", "title: Compute the store numbers"),
        )
    }

    /// The report example hashing `phone`, a column the sales file does not have.
    fn report_hashing_phone() -> String {
        crate::agent_builder::report_job::for_this_runtime(
            &EXAMPLE.replace("hash_columns: [order_id]", "hash_columns: [order_id, phone]"),
        )
    }

    /// Builds the report agent from a fictional `sales.csv`, then revises it; returns the
    /// mock (to read its requests), the database, the agent id, the folder (kept alive)
    /// and the revision's result.
    async fn build_then_revise(
        revision_replies: &[String],
        instruction: &str,
    ) -> (Arc<MockModel>, Database, String, tempfile::TempDir, AppResult<super::super::RevisionResult>) {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("sales.csv");
        std::fs::write(&csv, format!("{SALES_HEADER}\n{SALES_ROW}\n")).unwrap();
        let mut replies = vec![reply(&REPORT_FROM_DATA)];
        replies.extend_from_slice(revision_replies);
        let (mock, builder) = mock_builder(&replies);
        let db = test_database();
        let request = BuildRequest {
            description: "Each month a short note per store".into(),
            kind: Some(AgentKind::Task),
            example_files: vec![csv.to_string_lossy().into_owned()],
            ..Default::default()
        };

        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
        let built = build_agent_with_model(&db, &builder, request, &|_| {}).await;
        let revised = match &built {
            Ok(agent) => revise_agent_with_model(&db, &builder, &agent.id, instruction, &|_| {}).await,
            Err(error) => Err(AppError::Internal(format!("the build failed: {error}"))),
        };
        crate::plugins::active::publish_catalog(None);

        let agent_id = built.unwrap().id;
        (mock, db, agent_id, dir, revised)
    }

    #[tokio::test]
    async fn a_build_with_example_files_keeps_their_structure_and_paths_but_no_values_or_copies() {
        let (_mock, db, agent_id, dir, revised) =
            build_then_revise(&[reply(&retitled_report())], "Rename the numbers step").await;
        revised.unwrap();

        let stored = db.get_agent_setting(&agent_id, SETTING_KEY).unwrap().unwrap().to_string();
        // The path of the file is kept as a reference for the trial run of a revision, and nothing
        // else of its folder: no copy of the file, no other file.
        let csv_path = dir.path().join("sales.csv").to_string_lossy().into_owned();
        assert_eq!(load(&db, &agent_id).unwrap().unwrap().paths, [csv_path]);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no copy of the file was made");
        for value in SALES_ROW.split(',') {
            assert!(!stored.contains(value), "value {value} was kept: {stored}");
        }
        let saved = load(&db, &agent_id).unwrap().unwrap();
        assert!(saved.note.starts_with("File 1: sales.csv\n"), "{}", saved.note);
        assert_eq!(saved.columns, SALES_HEADER.split(',').collect::<Vec<_>>());
        assert_eq!(saved.file_names, ["sales.csv"]);
    }

    #[tokio::test]
    async fn a_revision_sends_the_saved_note_and_gets_the_report_guide() {
        let (mock, db, agent_id, _dir, revised) = build_then_revise(
            &[reply(&retitled_report())],
            "The step \"Compute the numbers per store\" (numbers) failed with: Binder Error: Referenced column \
             \"DF\" not found in FROM clause. Please fix this step.",
        )
        .await;
        revised.unwrap();

        let requests = mock.requests();
        assert_eq!(requests.len(), 2, "one build call, one revision call");
        let note = load(&db, &agent_id).unwrap().unwrap().note;
        let user_prompt = requests[1].messages[1].text();
        assert!(user_prompt.contains("Binder Error: Referenced column \"DF\""), "{user_prompt}");
        assert!(
            user_prompt.contains(&format!("{NOTE_HEADING}. Use exactly these sheet, column and mark names")),
            "{user_prompt}"
        );
        assert!(user_prompt.contains(&format!("```text\n{note}\n```")), "{user_prompt}");
        let system_prompt = requests[1].messages[0].text();
        // The report guide applies where this app's graphrt runs the report pattern. The
        // revision saw the report catalog, whose duckdb loads anywhere: `rule-check` decides.
        assert_eq!(
            system_prompt.contains("# Example: a monthly report from data files"),
            crate::flow::has_rule_check_node(),
            "the report guide follows the runtime"
        );
    }

    /// Item 374: a change that names columns of a sheet the cut note leaves out gets that sheet's columns.
    #[tokio::test]
    async fn a_revision_naming_columns_of_a_sheet_the_note_left_out_gets_them() {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("sales.csv");
        std::fs::write(&csv, format!("{SALES_HEADER}\n{SALES_ROW}\n")).unwrap();
        let (mock, builder) = mock_builder(&[reply(&REPORT_FROM_DATA), reply(&retitled_report())]);
        let db = test_database();
        let request = BuildRequest {
            description: "Each month a short note per store".into(),
            kind: Some(AgentKind::Task),
            example_files: vec![csv.to_string_lossy().into_owned()],
            ..Default::default()
        };
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
        let agent = build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap();
        // A workbook whose sheet line the cut note left out.
        let mut saved = load(&db, &agent.id).unwrap().unwrap();
        saved.files.push(ExampleFileInfo {
            name: "template-detail-report.xlsx".into(),
            sheet_columns: vec![crate::agent_builder::file_structure::SheetColumns {
                sheet: "campaign_detail".into(),
                columns: vec!["Name".into(), "CTR".into(), "Subject".into()],
            }],
            ..ExampleFileInfo::default()
        });
        db.set_agent_setting(&agent.id, SETTING_KEY, &serde_json::to_value(&saved).unwrap()).unwrap();
        let revised = revise_agent_with_model(
            &db,
            &builder,
            &agent.id,
            "Order the campaigns by `CTR` and use the column `Subject` as the topic.",
            &|_| {},
        )
        .await;
        crate::plugins::active::publish_catalog(None);
        revised.unwrap();
        let user_prompt = mock.requests()[1].messages[1].text();
        assert!(
            user_prompt
                .contains("- Sheet \"campaign_detail\" of template-detail-report.xlsx: \"Name\", \"CTR\", \"Subject\""),
            "{user_prompt}"
        );
    }

    #[tokio::test]
    async fn a_revision_hashing_a_column_no_file_has_is_sent_back() {
        let (mock, _db, _agent_id, _dir, revised) =
            build_then_revise(&[reply(&report_hashing_phone()), reply(&retitled_report())], "Hash the phone too").await;
        let revised = revised.unwrap();

        assert!(revised.agent.flow_yaml.contains("title: Compute the store numbers"));
        let requests = mock.requests();
        assert_eq!(requests.len(), 3, "build, revision, one repair");
        let repair = requests[2].messages.last().map(|message| message.text()).unwrap_or_default();
        assert!(repair.contains("hashes or drops `phone`, which no attached file has"), "{repair}");
        assert!(repair.contains("`order_id`, `customer_email`, `customer_phone`"), "{repair}");
    }

    #[tokio::test]
    async fn an_agent_built_without_files_is_revised_as_before() {
        let db = test_database();
        let agent = db
            .create_agent(NewAgent {
                name: "Monthly store report".into(),
                kind: AgentKind::Task,
                description: "Each month a short note per store".into(),
                flow_yaml: REPORT_FROM_DATA.clone(),
            })
            .unwrap();
        let (mock, builder) = mock_builder(&[reply(&report_hashing_phone())]);

        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
        let revised = revise_agent_with_model(&db, &builder, &agent.id, "Hash the phone too", &|_| {}).await;
        crate::plugins::active::publish_catalog(None);

        let flow_yaml = revised.unwrap().agent.flow_yaml;
        assert!(flow_yaml.contains("- phone"), "columns are unknown: {flow_yaml}");
        assert_eq!(db.get_agent_setting(&agent.id, SETTING_KEY).unwrap(), None);
        let requests = mock.requests();
        assert_eq!(requests.len(), 1, "no repair round");
        assert!(!requests[0].messages[1].text().contains(NOTE_HEADING));
    }

    #[test]
    fn saves_and_loads_the_note_columns_and_file_names() {
        let db = test_database();
        let agent = create_test_agent(&db, "Sales report");
        let attached = AttachedFiles {
            note: "File 1: sales.csv\n- columns: Brand (text)".into(),
            columns: vec!["Brand".into()],
            files: Vec::new(),
        };

        save(&db, &agent.id, &attached, vec!["sales.csv".into()], &["/data/sales.csv".to_owned()]).unwrap();

        let saved = load(&db, &agent.id).unwrap().unwrap();
        assert_eq!(saved.note, attached.note);
        assert_eq!(saved.columns, ["Brand"]);
        assert_eq!(saved.file_names, ["sales.csv"]);
    }

    #[test]
    fn an_agent_without_files_or_with_a_damaged_record_has_none() {
        let db = test_database();
        let agent = create_test_agent(&db, "Sales report");
        assert_eq!(load(&db, &agent.id).unwrap(), None);

        db.set_agent_setting(&agent.id, SETTING_KEY, &json!({"columns": 3})).unwrap();
        assert_eq!(load(&db, &agent.id).unwrap(), None);
        db.set_agent_setting(&agent.id, SETTING_KEY, &json!({"note": " "})).unwrap();
        assert_eq!(load(&db, &agent.id).unwrap(), None);
    }
}
