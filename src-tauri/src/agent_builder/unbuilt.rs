//! A chat request the app could not build is kept as an item of the check against the request.
//!
//! Item 378's rerun 4: uc08's turn 4 (an Excel table of the tasks, an email to the people at the meeting, the person's
//! approval before it) and uc02's turn 3 (a mask for personal data, a rule for medical questions) ended with "the agent
//! cannot be built" and nothing else. The brief and the description grow only with a change that is made, so the check
//! against the request never heard of them: it said "8 of 8" while the agent lacked the whole turn.
//!
//! The text of such a request is kept with the agent (agent setting [`SETTING_KEY`]). Each check adds an item for it, judged
//! as the other items are: it passes when what the agent has now does what was asked, and then the request is no longer
//! kept; until then the check says, in its own list, that the request is not built.

use serde_json::Value as Json;

use super::brief_check::checklist::{Check, Item};
use crate::error::AppError;
use crate::storage::Database;

/// Agent setting key of the requests that could not be built.
pub(crate) const SETTING_KEY: &str = "unbuilt_requests";
/// The most requests kept: the oldest go first.
const MAX_KEPT: usize = 4;
/// The most characters of one request kept.
const MAX_CHARS: usize = 600;
/// Id prefix of the items made from these requests (a model's item never takes it: it ends in a number).
const ID_PREFIX: &str = "unbuilt_";

fn cut(text: &str) -> String {
    text.trim().chars().take(MAX_CHARS).collect()
}

/// The requests kept for agent `agent_id`, oldest first.
pub(crate) fn kept(db: &Database, agent_id: &str) -> Vec<String> {
    db.get_agent_setting(agent_id, SETTING_KEY)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_value::<Vec<String>>(value).ok())
        .unwrap_or_default()
}

fn save(db: &Database, agent_id: &str, requests: &[String]) {
    if let Err(error) = db.set_agent_setting(agent_id, SETTING_KEY, &Json::from(requests.to_vec())) {
        log::warn!("could not keep the requests of agent {agent_id} that were not built: {error}");
    }
}

/// Keeps `instruction` as a request that could not be built (the same text is kept once).
pub(crate) fn record(db: &Database, agent_id: &str, instruction: &str) {
    let text = cut(instruction);
    if text.is_empty() {
        return;
    }
    let mut requests = kept(db, agent_id);
    requests.retain(|request| *request != text);
    requests.push(text);
    let surplus = requests.len().saturating_sub(MAX_KEPT);
    requests.drain(..surplus);
    save(db, agent_id, &requests);
}

/// Stops keeping `instruction` (it was built, or the check found the agent does it).
pub(crate) fn forget(db: &Database, agent_id: &str, instruction: &str) {
    let text = cut(instruction);
    let mut requests = kept(db, agent_id);
    let before = requests.len();
    requests.retain(|request| *request != text);
    if requests.len() != before {
        save(db, agent_id, &requests);
    }
}

/// What a change that ended with `outcome` means for the requests kept: a build that failed because the draft was not
/// valid keeps the request; the same request built later stops being kept. A change the person stopped, a model that did
/// not answer or a database that failed says nothing about the request.
pub(crate) fn note_outcome<T>(db: &Database, agent_id: &str, instruction: &str, outcome: &Result<T, AppError>) {
    match outcome {
        Ok(_) => forget(db, agent_id, instruction),
        Err(AppError::DraftNotValid { .. }) => record(db, agent_id, instruction),
        Err(_) => {}
    }
}

/// The items of the check for `requests`: required, judged.
pub(crate) fn items(requests: &[String]) -> Vec<Item> {
    requests
        .iter()
        .enumerate()
        .map(|(index, request)| Item {
            id: format!("{ID_PREFIX}{}", index + 1),
            text: format!("The agent does what you asked in the chat, which could not be built before: {request}"),
            required: true,
            check: Check::Judge,
        })
        .collect()
}

/// The request an item made by [`items`] stands for, among `requests` (`None` for any other item).
pub(crate) fn request_of<'a>(item_id: &str, requests: &'a [String]) -> Option<&'a String> {
    let number: usize = item_id.strip_prefix(ID_PREFIX)?.parse().ok()?;
    requests.get(number.checked_sub(1)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::models::{AgentKind, NewAgent};

    fn agent(db: &Database) -> String {
        db.create_agent(NewAgent {
            name: "Notulen".into(),
            kind: AgentKind::Task,
            description: "Minutes".into(),
            flow_yaml: include_str!("../../fixtures/flows/simple_answer.yaml").into(),
        })
        .unwrap()
        .id
    }

    #[test]
    fn a_request_that_was_not_built_is_kept_once_and_forgotten_when_it_is_built() {
        let db = Database::open_in_memory().unwrap();
        let id = agent(&db);
        let invalid: Result<(), AppError> = Err(AppError::DraftNotValid { problem: "x".into(), explanation: None });
        note_outcome(&db, &id, "  Send the minutes by email after I approve  ", &invalid);
        note_outcome(&db, &id, "Send the minutes by email after I approve", &invalid);
        assert_eq!(kept(&db, &id), vec!["Send the minutes by email after I approve".to_owned()]);
        // A request the person stopped, or that failed for another reason, is not kept.
        note_outcome(&db, &id, "Another", &Err::<(), _>(AppError::Stopped));
        note_outcome(&db, &id, "Another", &Err::<(), _>(AppError::Model("down".into())));
        assert_eq!(kept(&db, &id).len(), 1);
        let items = items(&kept(&db, &id));
        assert_eq!(items.len(), 1);
        assert!(items[0].required && items[0].check == Check::Judge, "{items:?}");
        assert!(items[0].text.contains("Send the minutes by email"), "{}", items[0].text);
        assert_eq!(
            request_of(&items[0].id, &kept(&db, &id)).map(String::as_str),
            Some("Send the minutes by email after I approve")
        );
        assert_eq!(request_of("c1", &kept(&db, &id)), None);
        note_outcome(&db, &id, "Send the minutes by email after I approve", &Ok::<(), AppError>(()));
        assert!(kept(&db, &id).is_empty());
    }

    #[test]
    fn only_the_latest_requests_are_kept() {
        let db = Database::open_in_memory().unwrap();
        let id = agent(&db);
        for number in 1..=6 {
            record(&db, &id, &format!("request {number}"));
        }
        assert_eq!(kept(&db, &id), ["request 3", "request 4", "request 5", "request 6"]);
    }
}
