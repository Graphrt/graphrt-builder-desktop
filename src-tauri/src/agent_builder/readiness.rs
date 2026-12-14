//! Whether a build is ready to run.
//!
//! Item 378's rerun 8 saved agents whose check against the request ended "0 of 13 items met" because the agent did not
//! run (a plugin refused a step, a file was missing), and said so in the chat only: the agent looked finished. After the
//! repair rounds of the check, a build whose agent still does not run because of a run error (not because an item of the
//! request is not met) is marked not ready. The mark is kept with the agent for the version that was checked; the
//! Problems list and the Home "Needs you" list show it (`problems`), with the step and what it said, and it ends with the
//! next change of the agent or the next check that runs the agent to the end.

use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::storage::Database;

/// The key of the mark in the agent's settings.
const KEY: &str = "build_not_ready";

/// What the check found when the agent did not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotReady {
    /// The version of the agent that was checked.
    pub version: i64,
    /// What the run ended with, masked and short: the step and its error.
    pub reason: String,
    /// The agent was not tried: a row of its settings table that a step cannot do without is empty (not stored: found
    /// again from the table each time, so it ends when the person fills the row).
    #[serde(default)]
    pub empty_settings: bool,
    /// The agent was not tried: an approve button promises a send ("Kirim Email") and no step after it sends (found again
    /// from the document each time, so it ends when the document has the step or the button stops promising).
    #[serde(default)]
    pub send_nowhere: bool,
}

/// Marks `agent_id` not ready for `version`.
///
/// # Errors
/// Storage errors.
pub(crate) fn mark(db: &Database, agent_id: &str, version: i64, reason: &str) -> AppResult<()> {
    let value = serde_json::to_value(NotReady {
        version,
        reason: reason.to_owned(),
        empty_settings: false,
        send_nowhere: false,
    })?;
    db.set_agent_setting(agent_id, KEY, &value)
}

/// Takes the mark off `agent_id`.
///
/// # Errors
/// Storage errors.
pub(crate) fn clear(db: &Database, agent_id: &str) -> AppResult<()> {
    db.delete_agent_setting(agent_id, KEY)
}

/// The mark of `agent_id` when it holds for the agent as it is now: a change after the check ends it. An agent whose
/// settings table has an empty row that a step cannot do without (the recipient of an email step the request gave no
/// address for) is not ready either, for as long as the row is empty ([`empty_settings`]).
pub fn current(db: &Database, agent_id: &str) -> Option<NotReady> {
    let stored = db
        .get_agent_setting(agent_id, KEY)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_value::<NotReady>(value).ok());
    let agent = db.get_agent(agent_id).ok()?;
    match stored {
        Some(mark) if mark.version == agent.current_version => Some(mark),
        _ => unfinished(db, &agent),
    }
}

/// What keeps an agent from being used although it was never tried: an empty row it cannot do without, or an approval
/// whose button promises a send no step makes.
pub(crate) fn unfinished(db: &Database, agent: &crate::storage::models::Agent) -> Option<NotReady> {
    empty_settings(db, agent).or_else(|| send_nowhere(agent))
}

/// An approve button of `agent` that promises a send ("Kirim Email ke Peserta") with no step after it that sends
/// ([`super::approval_send`]), as a not-ready mark.
pub(crate) fn send_nowhere(agent: &crate::storage::models::Agent) -> Option<NotReady> {
    let buttons =
        super::approval_send::buttons_that_send_nothing(&agent.flow_yaml, &super::channels::available_channels());
    if buttons.is_empty() {
        return None;
    }
    let language = super::language::detect(&agent.description);
    Some(NotReady {
        version: agent.current_version,
        reason: super::approval_send::words(&buttons, language),
        empty_settings: false,
        send_nowhere: true,
    })
}

/// The empty rows of the settings table of `agent` that a required field of a step reads, as a not-ready mark; the table is
/// the agent's own (the person's edits included).
pub(crate) fn empty_settings(db: &Database, agent: &crate::storage::models::Agent) -> Option<NotReady> {
    use super::settings_table;
    if !settings_table::reads_file(&agent.flow_yaml) {
        return None;
    }
    let table = crate::projects::built::config_files_of(db, &agent.id, &agent.flow_yaml)
        .into_iter()
        .find_map(|(path, text)| (path == settings_table::PATH).then_some(text))?;
    let found = settings_table::empty_required(&agent.flow_yaml, &table);
    if found.is_empty() {
        return None;
    }
    let language = super::language::detect(&agent.description);
    Some(NotReady {
        version: agent.current_version,
        reason: settings_table::empty_required_words(&found, language),
        empty_settings: true,
        send_nowhere: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::models::{AgentKind, NewAgent};

    fn agent(db: &Database) -> crate::storage::models::Agent {
        db.create_agent(NewAgent {
            name: "A".into(),
            kind: AgentKind::Task,
            description: "d".into(),
            flow_yaml: "version: \"1\"\nname: a\ngraph:\n  nodes: []\n  edges: []\n".into(),
        })
        .unwrap()
    }

    #[test]
    fn the_mark_holds_for_the_checked_version_and_ends_with_a_change() {
        let db = Database::open_in_memory().unwrap();
        let agent = agent(&db);
        assert_eq!(current(&db, &agent.id), None);
        mark(&db, &agent.id, agent.current_version, "step `a` failed: boom").unwrap();
        let found = current(&db, &agent.id).unwrap();
        assert_eq!(found.reason, "step `a` failed: boom");
        // A new version: the mark is about the old one.
        db.update_agent_flow(&agent.id, "version: \"1\"\nname: b\ngraph:\n  nodes: []\n  edges: []\n", "changed")
            .unwrap();
        assert_eq!(current(&db, &agent.id), None);
    }

    const UC08: &str = include_str!("brief_check/fixtures/item378-rerun9-uc08-flow.yaml");

    #[test]
    fn an_empty_recipient_row_makes_the_agent_not_ready_until_the_person_fills_it() {
        let db = Database::open_in_memory().unwrap();
        let agent = db
            .create_agent(NewAgent {
                name: "Notulen".into(),
                kind: AgentKind::Task,
                description: "Kirim notulen rapat ke peserta setelah rapat selesai".into(),
                flow_yaml: UC08.into(),
            })
            .unwrap();
        crate::projects::built::save_settings(&db, &agent.id, "setting,value,note\nrecipient_emails,,Email peserta\n")
            .unwrap();
        let mark = current(&db, &agent.id).expect("the row is empty and the send step needs it");
        assert!(mark.empty_settings);
        assert!(mark.reason.contains("recipient_emails") && mark.reason.starts_with("Belum siap"), "{}", mark.reason);
        // The person fills the row (the table is a file they edit): the mark is gone with no new check.
        crate::projects::built::save_settings(
            &db,
            &agent.id,
            "setting,value,note\nrecipient_emails,tim@example.test,Email peserta\n",
        )
        .unwrap();
        assert_eq!(current(&db, &agent.id), None);
        // An agent that reads no table has nothing to be found.
        let plain = agent_without_table(&db);
        assert_eq!(current(&db, &plain.id), None);
    }

    #[tokio::test]
    async fn a_send_button_with_nothing_after_it_makes_the_agent_not_ready_until_the_document_sends() {
        // The catalog is shared by the tests that publish one: this test is the only one that has it while it runs.
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        // The catalog the app has for this test: the mail and chat plugins.
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(
            crate::plugins::tests::mail_and_chat_catalog(),
        )));
        let db = Database::open_in_memory().unwrap();
        let agent = db
            .create_agent(NewAgent {
                name: "Notulen".into(),
                kind: AgentKind::Task,
                description: "Kirim notulen rapat ke peserta lewat email".into(),
                flow_yaml: include_str!("brief_check/fixtures/item378-rerun10-uc08-flow.yaml").into(),
            })
            .unwrap();
        let mark = current(&db, &agent.id).expect("the button says it sends and nothing does");
        assert!(mark.send_nowhere && !mark.empty_settings);
        assert!(
            mark.reason.starts_with("Belum siap") && mark.reason.contains("Kirim Email ke Peserta"),
            "{}",
            mark.reason
        );
        crate::plugins::active::publish_catalog(None);
    }

    fn agent_without_table(db: &Database) -> crate::storage::models::Agent {
        agent(db)
    }

    #[test]
    fn a_check_that_runs_the_agent_to_the_end_takes_the_mark_off() {
        let db = Database::open_in_memory().unwrap();
        let agent = agent(&db);
        mark(&db, &agent.id, agent.current_version, "x").unwrap();
        clear(&db, &agent.id).unwrap();
        assert_eq!(current(&db, &agent.id), None);
        clear(&db, &agent.id).unwrap();
    }
}
