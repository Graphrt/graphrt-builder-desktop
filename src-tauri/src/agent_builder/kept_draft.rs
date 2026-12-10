//! A build that ends because the person did not confirm a Graphrt Credit step keeps its last draft, and so does one
//! that ends because another repair round would pass the build's cost limit (`build_spend`, item 370).
//!
//! The sixteenth round's build was lost at its sixth call: the five calls before it had written a document, and the
//! refusal threw it away. Now the document the model wrote last is saved as an agent (the words of the chat are in
//! `kept_draft.yaml`) and the chat says that it is not finished; "continue" is an ordinary chat change, which asks the
//! model for the rest and checks it. Nothing is kept when the model had written no document yet, or one that does
//! not read as a workflow (the store refuses it). The agent is a draft, as every new agent is.

use std::sync::OnceLock;

use serde::Deserialize;

use super::language::Language;
use super::{brief, extract, history, AgentKind, ValidDraft};
use crate::error::{AppError, AppResult};
use crate::storage::models::{Agent, NewAgent};
use crate::storage::Database;

#[derive(Debug, Deserialize)]
struct Words {
    done: String,
    chat: String,
    budget_done: String,
    budget_chat: String,
}

#[derive(Debug, Deserialize)]
struct Texts {
    en: Words,
    id: Words,
}

/// Whether the build running now stopped its repair rounds at its cost limit.
fn stopped_at_the_limit() -> bool {
    super::build_spend::current().is_some_and(|meter| meter.limit_reached())
}

fn words(language: Language) -> &'static Words {
    static PARSED: OnceLock<Texts> = OnceLock::new();
    let texts = PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Texts>(include_str!("kept_draft.yaml")).expect("kept_draft.yaml is valid")
    });
    if language == Language::Indonesian {
        &texts.id
    } else {
        &texts.en
    }
}

/// The progress message of a build that stopped with its draft kept.
pub(super) fn done_message(language: Language) -> &'static str {
    if stopped_at_the_limit() {
        &words(language).budget_done
    } else {
        &words(language).done
    }
}

/// Saves `last_document` as the agent of a build that `drafted` says was refused by Graphrt Credit; `None` (and
/// nothing saved) for any other end, or when there is no usable document.
pub(super) fn keep_after_refusal(
    db: &Database,
    drafted: &AppResult<ValidDraft>,
    last_document: Option<&str>,
    description: &str,
    language: Language,
    kind: AgentKind,
) -> Option<Agent> {
    let at_the_limit = matches!(drafted, Err(AppError::DraftNotValid { .. })) && stopped_at_the_limit();
    if !matches!(drafted, Err(AppError::CreditRefused(_))) && !at_the_limit {
        return None;
    }
    let document = last_document?;
    let name = extract::humanize_name(
        &extract::document_name(document).unwrap_or_else(|| extract::name_from_description(description)),
    );
    let agent = match db.create_agent(NewAgent {
        name,
        kind,
        description: description.to_owned(),
        flow_yaml: document.to_owned(),
    }) {
        Ok(agent) => agent,
        Err(error) => {
            log::warn!("could not keep the last draft of a stopped build: {error}");
            return None;
        }
    };
    if let Err(error) = brief::save(db, &agent.id, &brief::Brief::for_new_agent(description, language, None, &[])) {
        log::warn!("could not keep the brief of agent {}: {error}", agent.id);
    }
    let chat = if at_the_limit { &words(language).budget_chat } else { &words(language).chat };
    history::record_note(db, &agent, chat);
    Some(agent)
}

#[cfg(test)]
mod tests;
