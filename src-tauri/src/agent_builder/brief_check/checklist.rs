//! The checklist made from the person's request: a few items a result has or lacks, each checked by the app
//! ([`Check`]) or by the cheap judge model.

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::config::BriefCheckConfig;

/// Id of the item the app adds to a check with example files: the agent runs on them without an error.
pub(crate) const RUN_ITEM_ID: &str = "run";

/// How an item is checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Check {
    /// The trial run ends without an error (the app's own item).
    RunOk,
    /// Every value of `column` in the example files is named in the result.
    EachValue { column: String },
    /// These slides of the template deck (titles or numbers) hold new text in the result.
    SlidesChanged {
        #[serde(default)]
        slides: Vec<String>,
    },
    /// No money amount in the result is zero.
    NoZeroMoney,
    /// No instruction words or placeholders are in the result.
    NoMetaText,
    /// The agent writes a file with this extension.
    OutputFile { extension: String },
    /// Read by the judge model.
    Judge,
}

/// One thing the result must have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Item {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub required: bool,
    pub check: Check,
}

/// The checklist of one agent, kept with it (agent setting [`SETTING_KEY`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Checklist {
    pub items: Vec<Item>,
}

/// Agent setting key of the kept checklist.
pub(crate) const SETTING_KEY: &str = "brief_checklist";

/// The system prompt that asks for a checklist.
pub(crate) fn system_prompt(config: &BriefCheckConfig) -> String {
    let kinds: Vec<String> = config.check_kinds.iter().map(|(kind, what)| format!("  - `{kind}`: {what}")).collect();
    config
        .checklist_prompt
        .replace("{max_items}", &config.max_items.to_string())
        .replace("{check_kinds}", &kinds.join("\n"))
}

/// The user message: the request, the standing requirements of its brief, and the structure of the example files
/// (names of sheets, columns and slides; never a cell).
pub(crate) fn user_message(request: &str, brief_lines: &[String], structure: Option<&str>) -> String {
    let mut message = format!("The request:\n{}", request.trim());
    if !brief_lines.is_empty() {
        message.push_str("\n\nWhat must stay true (the brief):\n");
        message.push_str(&brief_lines.iter().map(|line| format!("- {line}")).collect::<Vec<_>>().join("\n"));
    }
    if let Some(structure) = structure.map(str::trim).filter(|structure| !structure.is_empty()) {
        message.push_str("\n\nThe example files (structure only):\n");
        message.push_str(structure);
    }
    message
}

/// The JSON object in a reply: the reply itself, or the text between its first `{` and its last `}` (a model may wrap
/// it in a fence or a sentence).
pub(crate) fn json_in(reply: &str) -> Option<Json> {
    let trimmed = reply.trim();
    if let Ok(value) = serde_json::from_str::<Json>(trimmed) {
        return Some(value);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    serde_json::from_str(trimmed.get(start..=end)?).ok()
}

/// The items a reply cut at the output limit wrote in full: the text up to the end of its last whole item, closed.
fn complete_items_of(reply: &str) -> Option<Json> {
    let start = reply.find('{')?;
    let body = reply.get(start..)?;
    body.match_indices('}')
        .rev()
        .take(MAX_SALVAGE_TRIES)
        .find_map(|(at, _)| serde_json::from_str::<Json>(&format!("{}]}}", body.get(..=at)?)).ok())
        .filter(|value| value.get("items").and_then(Json::as_array).is_some_and(|items| !items.is_empty()))
}

/// Most cut points tried when a reply was cut at the output limit.
const MAX_SALVAGE_TRIES: usize = 60;

/// The checklist in the model's reply, cut to `max_items`; an item with a check the app does not know, or one that
/// lacks what its check needs, is judged instead. `None` when the reply holds no item.
pub(crate) fn parse(reply: &str, max_items: usize) -> Option<Checklist> {
    let value = json_in(reply).or_else(|| complete_items_of(reply))?;
    let raw = value.get("items").and_then(Json::as_array)?;
    let mut items = Vec::new();
    for (index, raw_item) in raw.iter().enumerate() {
        let text = raw_item.get("text").and_then(Json::as_str).map(str::trim).unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        let check = raw_item
            .get("check")
            .cloned()
            .and_then(|check| serde_json::from_value::<Check>(check).ok())
            .filter(is_complete)
            .unwrap_or(Check::Judge);
        // The app's own item is the app's: a model that names it gets a judged item.
        let check = if check == Check::RunOk { Check::Judge } else { check };
        let id = raw_item
            .get("id")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty() && *id != RUN_ITEM_ID)
            .map_or_else(|| format!("c{}", index + 1), str::to_owned);
        if items.iter().any(|item: &Item| item.id == id) {
            continue;
        }
        let required = raw_item.get("required").and_then(Json::as_bool).unwrap_or(false);
        items.push(Item { id, text: text.to_owned(), required, check });
        if items.len() >= max_items {
            break;
        }
    }
    (!items.is_empty()).then_some(Checklist { items })
}

fn is_complete(check: &Check) -> bool {
    match check {
        Check::EachValue { column } => !column.trim().is_empty(),
        Check::SlidesChanged { slides } => slides.iter().any(|slide| !slide.trim().is_empty()),
        Check::OutputFile { extension } => !extension.trim().trim_start_matches('.').is_empty(),
        _ => true,
    }
}

impl Checklist {
    /// The checklist with the app's own item first: with example files, the agent must run on them.
    pub(crate) fn with_app_items(mut self, with_example_files: bool, indonesian: bool) -> Self {
        if with_example_files && !self.items.iter().any(|item| item.check == Check::RunOk) {
            let text = if indonesian {
                "Agent berjalan dengan file contoh tanpa error"
            } else {
                "The agent runs on the example files without an error"
            };
            self.items.insert(
                0,
                Item { id: RUN_ITEM_ID.to_owned(), text: text.to_owned(), required: true, check: Check::RunOk },
            );
        }
        self
    }

    /// Without a run the app has no result to check: every item but the run is read from the agent's steps by the
    /// judge, and the run item is left out.
    pub(crate) fn for_document_only(&self) -> Self {
        Self {
            items: self
                .items
                .iter()
                .filter(|item| item.check != Check::RunOk)
                .map(|item| Item { check: Check::Judge, ..item.clone() })
                .collect(),
        }
    }
}
