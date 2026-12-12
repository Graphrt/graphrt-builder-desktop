//! The checklist made from the person's request: a few items a result has or lacks, each checked by the app
//! ([`Check`]) or by the cheap judge model.

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::config::{AppItem, AppWhen, BriefCheckConfig};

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
    /// The result names each of these terms (`a|b`: one of several spellings), outside leaked text.
    Mentions { terms: Vec<String> },
    /// No slide with figures still holds the template's figures (last period's).
    DeckRefreshed,
    /// No paragraph the template does not have is repeated on two slides (each entry has its own text).
    DistinctEntries,
    /// The items the result names (campaigns, from the column `items` of the example files) all belong to one value
    /// of the column `scope` (one brand).
    OneScope {
        #[serde(default)]
        items: Vec<String>,
        #[serde(default)]
        scope: Vec<String>,
    },
    /// Every money amount is written as a report shows it: thousand separators, no stray single decimal.
    MoneyFormat,
    /// No money amount is far above what the example files hold in its currency (rupiah written as dollars).
    MoneyScale,
    /// Every rate a person reads is written as a percentage, not as a raw ratio (`bad_rate_patterns`).
    RateFormat,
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
            .filter(|id| !id.is_empty() && !is_app_id(id))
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

/// `checklist` without the items whose text matches one of `patterns` (`checklist_drop_patterns`); `None` when none is
/// left. Item 374's economy build: the item "The figures come from the Excel data, the transaction CSV and the SKU
/// Parquet files" failed because the report does not name its sources, and two rounds of fixes (about Rp 10,700) made
/// the agent write "figures are drawn from the Excel data" into the report. A result shows figures, not where they come
/// from; the steps that read the files are checked by the build.
pub(crate) fn without_dropped(checklist: Checklist, patterns: &[String]) -> Option<Checklist> {
    let patterns: Vec<regex::Regex> = patterns.iter().filter_map(|pattern| regex::Regex::new(pattern).ok()).collect();
    let items: Vec<Item> = checklist
        .items
        .into_iter()
        .filter(|item| {
            let dropped = item.check == Check::Judge && patterns.iter().any(|pattern| pattern.is_match(&item.text));
            if dropped {
                log::info!("the checklist item `{}` is left out: {}", item.id, item.text);
            }
            !dropped
        })
        .collect();
    (!items.is_empty()).then_some(Checklist { items })
}

fn is_complete(check: &Check) -> bool {
    match check {
        Check::EachValue { column } => !column.trim().is_empty(),
        Check::SlidesChanged { slides } => slides.iter().any(|slide| !slide.trim().is_empty()),
        Check::OutputFile { extension } => !extension.trim().trim_start_matches('.').is_empty(),
        Check::Mentions { terms } => terms.iter().any(|term| !term.trim().is_empty()),
        _ => true,
    }
}

/// Whether `id` is the id of an item of the app (the run, or one of `app_items`): a model's item never takes one.
pub(crate) fn is_app_id(id: &str) -> bool {
    id == RUN_ITEM_ID || id.starts_with("app_")
}

impl Checklist {
    /// The checklist with `extra` items after its own (an item whose id the list has is left out).
    pub(crate) fn with_items(mut self, extra: Vec<Item>) -> Self {
        for item in extra {
            if !self.items.iter().any(|own| own.id == item.id) {
                self.items.push(item);
            }
        }
        self
    }

    /// The checklist with the app's own items first (`app_items` of `brief_check.yaml`), those whose `when` fits.
    pub(crate) fn with_app_items(
        mut self,
        app_items: &[AppItem],
        fits: impl Fn(AppWhen) -> bool,
        indonesian: bool,
    ) -> Self {
        let mine: Vec<Item> = app_items
            .iter()
            .filter(|item| fits(item.when) && !self.items.iter().any(|known| known.id == item.id))
            .map(|item| Item {
                id: item.id.clone(),
                text: if indonesian { item.text.id.clone() } else { item.text.en.clone() },
                required: item.required,
                check: item.check.clone(),
            })
            .collect();
        self.items.splice(0..0, mine);
        self
    }

    /// Without a run the app has no result to check: every item but the app's own is read from the agent's steps by
    /// the judge, and the app's are left out.
    pub(crate) fn for_document_only(&self) -> Self {
        Self {
            items: self
                .items
                .iter()
                .filter(|item| !is_app_id(&item.id))
                .map(|item| Item { check: Check::Judge, ..item.clone() })
                .collect(),
        }
    }
}
