//! The numbers, addresses and rules a person may want to change live in a table of the project folder, not in a step.
//!
//! Item 375's round found them written into the steps (a recipient in the body of an email step, a Slack channel in a
//! post, a threshold in an input the person did not ask for): to change one the person had to ask in the chat. Item 378
//! (owner decision) puts them in `config/settings.csv` (`setting,value,note`), next to the workflow, where they are
//! edited like a spreadsheet. The app does it itself on the draft the model wrote, the same way for every agent:
//!
//! - an input that holds a setting (not a file, and not something the request says the person gives at each run: a
//!   threshold, a recipient, a channel) leaves the run's inputs, and what read it reads the table;
//! - an address or a channel written in a step of a plugin (`to`, `cc`, `channel`...) becomes a row, and the step reads it.
//!
//! One step added after `start` (`settings`, a `duckdb.query` over the file) hands the values on as
//! `{{#settings.data.value.<setting>#}}`. A document that already reads the file is left as it is.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Map, Value as Json};

use super::language::Language;

/// Where the file is in the project folder.
pub const PATH: &str = "config/settings.csv";
/// The first line of the file.
pub const HEADER: &str = "setting,value,note";
/// The id of the step that reads the file.
const STEP_ID: &str = "settings";
/// The id of the step the app adds to read the rows it made when the document has a step of its own that reads the file
/// (the model's rows are its own: the app never edits its query).
const APP_STEP_ID: &str = "app_settings";

/// Whether the document reads the file, so the project folder must have it.
pub(crate) fn reads_file(flow_yaml: &str) -> bool {
    flow_yaml.contains(PATH)
}

/// Words of an input name that say it holds a setting.
const SETTING_WORDS: &[&str] = &[
    "threshold",
    "ambang",
    "batas",
    "recipient",
    "recipients",
    "penerima",
    "channel",
    "tarif",
    "pengaturan",
    "setting",
    "settings",
    "config",
    "konfigurasi",
    "multiplier",
    "faktor",
];
/// Whether `text` (the name or the label of an input) has a word that says it holds a setting.
pub(super) fn names_a_setting(text: &str) -> bool {
    words_of(text).iter().any(|word| SETTING_WORDS.contains(&word.as_str()))
}

/// Input types that hold a value a setting can hold.
const VALUE_TYPES: &[&str] = &["number", "text-input", "short-text", "paragraph"];
/// Words that say the person gives a value at each run.
const RUN_CUES: &[&str] = &[
    "each run",
    "every run",
    "per run",
    "tiap run",
    "setiap run",
    "saat run",
    "when i run",
    "when it runs",
    "i choose",
    "i pick",
    "i select",
    "yang saya pilih",
    "saya pilih",
    "pilih sendiri",
    "i enter",
    "saya isi",
];
/// Fields of a plugin step that hold a recipient or a channel. A field the plugin's schema describes as one is too
/// ([`field_holds_address`]).
const ADDRESS_FIELDS: &[&str] = &[
    "to",
    "cc",
    "bcc",
    "recipient",
    "recipients",
    "email",
    "channel",
    "channel_id",
    "chat_id",
    "phone",
    "phone_number",
    "whatsapp",
];
/// Words of the description of a plugin's field that say it holds a recipient or a channel.
const ADDRESS_DESCRIPTION_WORDS: &[&str] =
    &["recipient", "recipients", "e-mail address", "email address", "channel", "chat id"];

/// What [`move_to_table`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Moved {
    pub flow_yaml: String,
    /// The file: the header and a row for each setting.
    pub csv: String,
    /// The settings moved, for the sentence to the person.
    pub settings: Vec<String>,
}

fn email_pattern() -> Option<&'static Regex> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"^[^\s@{}]+@[^\s@{}]+\.[A-Za-z]{2,}$").ok()).as_ref()
}

fn channel_pattern() -> Option<&'static Regex> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"^#[\w-]{2,}$").ok()).as_ref()
}

fn phone_pattern() -> Option<&'static Regex> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"^\+[0-9]{8,15}$").ok()).as_ref()
}

fn is_address(text: &str) -> bool {
    let text = text.trim();
    email_pattern().is_some_and(|pattern| pattern.is_match(text))
        || channel_pattern().is_some_and(|pattern| pattern.is_match(text))
        || phone_pattern().is_some_and(|pattern| pattern.is_match(text))
}

/// Whether `field` of the plugin step `kind` holds a recipient or a channel: by its name, or by what the catalog's schema
/// says of it (a field the plugin calls `target` and describes as "the channel to post in").
fn field_holds_address(kind: &str, field: &str) -> bool {
    if ADDRESS_FIELDS.contains(&field) {
        return true;
    }
    let Some(schema) = crate::plugins::catalog_config_schema(kind) else { return false };
    schema
        .pointer(&format!("/properties/{field}/description"))
        .and_then(Json::as_str)
        .map(str::to_lowercase)
        .is_some_and(|description| ADDRESS_DESCRIPTION_WORDS.iter().any(|word| description.contains(word)))
}

/// The only email address of `request`, when it holds exactly one.
fn only_address(request: &str) -> Option<String> {
    static FOUND: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = FOUND
        .get_or_init(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}").ok())
        .as_ref()?;
    let mut found: Vec<&str> = pattern.find_iter(request).map(|found| found.as_str()).collect();
    found.dedup();
    (found.len() == 1).then(|| found[0].to_owned())
}

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A setting name from `text`: lower case, letters and digits, `_` between.
fn key_of(text: &str) -> String {
    let words = words_of(text);
    words.join("_")
}

/// Whether the request says the person gives this input at each run: a sentence with a word of its name and a cue.
fn asked_at_each_run(request: &str, name: &str, label: &str) -> bool {
    let wanted: Vec<String> = words_of(&format!("{name} {label}")).into_iter().filter(|word| word.len() >= 4).collect();
    request.split(['.', '!', '?', '\n']).any(|sentence| {
        let lowered = sentence.to_lowercase();
        let words = words_of(sentence);
        RUN_CUES.iter().any(|cue| lowered.contains(cue)) && wanted.iter().any(|word| words.contains(word))
    })
}

fn reads_input(nodes: &[Json], name: &str) -> bool {
    let template = format!("{{{{#start.{name}#}}}}");
    nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) != Some("start")).any(|node| {
        let text = node.to_string();
        text.contains(&template) || text.contains(&format!("[\"start\",\"{name}\"]"))
    })
}

/// `{{#start.<name>#}}` and the selector `[start, <name>]` become what reads the setting.
fn read_setting(value: &mut Json, name: &str, key: &str) {
    match value {
        Json::String(text) => {
            let from = format!("{{{{#start.{name}#}}}}");
            if text.contains(&from) {
                *text = text.replace(&from, &format!("{{{{#{STEP_ID}.data.value.{key}#}}}}"));
            }
        }
        Json::Array(items) => {
            let selector = matches!(items.as_slice(), [Json::String(first), Json::String(second)] if first == "start" && second == name);
            if selector {
                *items = vec![json!(STEP_ID), json!("data"), json!("value"), json!(key)];
            } else {
                items.iter_mut().for_each(|item| read_setting(item, name, key));
            }
        }
        Json::Object(fields) => fields.values_mut().for_each(|item| read_setting(item, name, key)),
        _ => {}
    }
}

/// One row of the file; the cells that hold a comma, a quote or a line break are quoted.
fn row(setting: &str, value: &str, note: &str) -> String {
    let cell = |text: &str| {
        if text.contains([',', '"', '\n']) {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text.to_owned()
        }
    };
    format!("{},{},{}", cell(setting), cell(value), cell(note))
}

/// A setting found in the document.
struct Setting {
    key: String,
    value: String,
    note: String,
    numeric: bool,
}

/// Finds the literal addresses in the plugin steps of `nodes`, replaces each with what reads its row, and lists them.
fn lift_addresses(nodes: &mut [Json], taken: &mut Vec<String>, step_id: &str) -> Vec<Setting> {
    let mut found = Vec::new();
    for node in nodes.iter_mut() {
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default().to_owned();
        if !kind.contains('.') || kind.starts_with("excel-csv.") || kind.starts_with("duckdb.") {
            continue;
        }
        let id = node.get("id").and_then(Json::as_str).unwrap_or_default().to_owned();
        let title = node.get("title").and_then(Json::as_str).unwrap_or(&id).to_owned();
        lift_in(node, &Lifting { kind: &kind, id: &id, title: &title, step_id }, None, &mut found, taken);
    }
    found
}

/// Every text of `value` that says `literal` (an address, a channel) says `reference` instead. A channel is only a whole
/// name (`#gudang` is not in `#gudang-lama`).
fn mention_as_reference(value: &mut Json, literal: &str, reference: &str) {
    match value {
        Json::String(text) => {
            if !text.contains(literal) {
                return;
            }
            let mut rebuilt = String::new();
            let mut rest = text.as_str();
            while let Some(at) = rest.find(literal) {
                let after = &rest[at + literal.len()..];
                let continues = literal.starts_with('#')
                    && after.chars().next().is_some_and(|next| next.is_alphanumeric() || next == '-' || next == '_');
                rebuilt.push_str(&rest[..at]);
                rebuilt.push_str(if continues { literal } else { reference });
                rest = after;
            }
            rebuilt.push_str(rest);
            *text = rebuilt;
        }
        Json::Array(items) => items.iter_mut().for_each(|item| mention_as_reference(item, literal, reference)),
        Json::Object(fields) => fields.values_mut().for_each(|item| mention_as_reference(item, literal, reference)),
        _ => {}
    }
}

/// The step whose fields are looked at, and the step that will read the rows.
struct Lifting<'a> {
    kind: &'a str,
    id: &'a str,
    title: &'a str,
    step_id: &'a str,
}

fn lift_in(
    value: &mut Json,
    step: &Lifting<'_>,
    field: Option<&str>,
    found: &mut Vec<Setting>,
    taken: &mut Vec<String>,
) {
    let Lifting { kind, id, title, step_id } = *step;
    match value {
        Json::String(text) => {
            let Some(field) = field.filter(|field| field_holds_address(kind, field)) else { return };
            if !is_address(text) {
                return;
            }
            let mut key = key_of(&format!("{id} {field}"));
            let mut number = 2;
            while taken.contains(&key) {
                key = format!("{}_{number}", key_of(&format!("{id} {field}")));
                number += 1;
            }
            taken.push(key.clone());
            found.push(Setting {
                key: key.clone(),
                value: text.trim().to_owned(),
                note: format!("{field} of the step \"{title}\""),
                numeric: false,
            });
            *text = format!("{{{{#{step_id}.data.value.{key}#}}}}");
        }
        Json::Array(items) => items.iter_mut().for_each(|item| lift_in(item, step, field, found, taken)),
        Json::Object(fields) => {
            for (name, item) in fields.iter_mut() {
                lift_in(item, step, Some(name.as_str()), found, taken);
            }
        }
        _ => {}
    }
}

/// The keys the document's own queries read from the file (`setting = 'key'`).
fn keys_read(flow_yaml: &str) -> Vec<String> {
    static KEY: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(pattern) = KEY.get_or_init(|| Regex::new(r"setting\s*=\s*'([A-Za-z0-9_]+)'").ok()).as_ref() else {
        return Vec::new();
    };
    pattern.captures_iter(flow_yaml).filter_map(|found| found.get(1)).map(|key| key.as_str().to_owned()).collect()
}

/// `flow_yaml` with its settings moved to the table, the file, and what moved; `None` when nothing moves or the document
/// cannot be read.
///
/// A document that reads the file with a step of its own keeps that step and its rows (it is the model's query, and the
/// person's edits): only the addresses and channels still written into its plugin steps (item 378's rerun 6: four of
/// the seven documents with a file of their own still sent to a literal address) move, to rows read by a step of the app's
/// (`app_settings`).
pub(super) fn move_to_table(flow_yaml: &str, request: &str) -> Option<Moved> {
    let has_own_file = reads_file(flow_yaml);
    let step_id = if has_own_file { APP_STEP_ID } else { STEP_ID };
    let mut document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let graph = document.get_mut("graph")?.as_object_mut()?;
    let mut nodes: Vec<Json> = graph.get("nodes")?.as_array()?.clone();
    let mut edges: Vec<Json> = graph.get("edges")?.as_array()?.clone();
    if nodes.iter().any(|node| node.get("id").and_then(Json::as_str) == Some(step_id)) {
        return None;
    }
    let mut settings: Vec<Setting> = Vec::new();
    let mut taken: Vec<String> = if has_own_file { keys_read(flow_yaml) } else { Vec::new() };

    // Inputs that are settings.
    let start_at = nodes.iter().position(|node| node.get("type").and_then(Json::as_str) == Some("start"))?;
    let variables: Vec<Json> = if has_own_file {
        Vec::new()
    } else {
        nodes[start_at].get("variables").and_then(Json::as_array).cloned().unwrap_or_default()
    };
    let mut kept: Vec<Json> = Vec::new();
    for variable in variables {
        let name = variable.get("variable").and_then(Json::as_str).unwrap_or_default().to_owned();
        let kind = variable.get("type").and_then(Json::as_str).unwrap_or_default();
        let label = variable.get("label").and_then(Json::as_str).unwrap_or_default();
        let names_setting = words_of(&name).iter().any(|word| SETTING_WORDS.contains(&word.as_str()));
        let moves = VALUE_TYPES.contains(&kind)
            && !name.is_empty()
            && names_setting
            && reads_input(&nodes, &name)
            && !asked_at_each_run(request, &name, label);
        if !moves {
            kept.push(variable);
            continue;
        }
        let key = key_of(&name);
        let given = match variable.get("default") {
            Some(Json::String(text)) => text.clone(),
            Some(other) if !other.is_null() => other.to_string(),
            _ => String::new(),
        };
        let value = if given.is_empty()
            && words_of(&name)
                .iter()
                .any(|word| ["email", "recipient", "penerima", "alamat", "address"].contains(&word.as_str()))
        {
            only_address(request).unwrap_or_default()
        } else {
            given
        };
        for node in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) != Some("start")) {
            read_setting(node, &name, &key);
        }
        taken.push(key.clone());
        settings.push(Setting {
            key,
            value,
            note: if label.is_empty() { name.clone() } else { label.to_owned() },
            numeric: kind == "number",
        });
    }
    if let Some(start) = nodes[start_at].as_object_mut().filter(|_| !has_own_file) {
        start.insert("variables".into(), Json::Array(kept));
    }

    // Addresses written into the steps of plugins, and where the text of a step says them (an approval that tells the
    // person "this goes to #gudang and gudang@..." reads the row, so it is not stale when the row changes).
    let lifted = lift_addresses(&mut nodes, &mut taken, step_id);
    for setting in &lifted {
        let reference = format!("{{{{#{step_id}.data.value.{}#}}}}", setting.key);
        // A step that sends what it reads to a model is not given the address: a guarded one stops on it, and it never
        // needs it (the sending steps read the row). Item 378's rerun 8, uc10.
        for node in nodes.iter_mut().filter(|node| !super::owner_data::is_model_step(node)) {
            mention_as_reference(node, &setting.value, &reference);
        }
    }
    settings.extend(lifted);
    if settings.is_empty() {
        return None;
    }

    // The step that reads the file, after `start`: what followed `start` follows it.
    let selects: Vec<String> = settings
        .iter()
        .map(|setting| {
            let read = format!("(SELECT value FROM settings WHERE setting = '{}')", setting.key);
            if setting.numeric {
                format!("'{}': TRY_CAST({read} AS DOUBLE)", setting.key)
            } else {
                format!("'{}': {read}", setting.key)
            }
        })
        .collect();
    let mut table = Map::new();
    table.insert("settings".into(), json!({ "path": PATH }));
    let step = json!({
        "id": step_id,
        "type": "duckdb.query",
        "title": "Read the settings",
        "tables": Json::Object(table),
        "sql": format!("SELECT {{{}}} AS facts", selects.join(", ")),
    });
    nodes.insert(start_at + 1, step);
    for edge in edges.iter_mut() {
        if edge.get("source").and_then(Json::as_str) == Some("start") {
            if let Some(fields) = edge.as_object_mut() {
                fields.insert("source".into(), json!(step_id));
            }
        }
    }
    edges.push(json!({ "source": "start", "target": step_id }));
    graph.insert("nodes".into(), Json::Array(nodes));
    graph.insert("edges".into(), Json::Array(edges));

    let mut csv = vec![HEADER.to_owned()];
    csv.extend(settings.iter().map(|setting| row(&setting.key, &setting.value, &setting.note)));
    Some(Moved {
        flow_yaml: serde_saphyr::to_string(&document).ok()?,
        csv: csv.join("\n") + "\n",
        settings: settings.into_iter().map(|setting| setting.key).collect(),
    })
}

/// How many addresses, channels and phone numbers are written into the plugin steps of the document (what
/// [`move_to_table`] would move): the measure of the replay of recorded rounds (`live_eval::rca_replay`).
#[cfg(test)]
pub(super) fn literal_addresses(flow_yaml: &str) -> usize {
    let Ok(mut document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return 0 };
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(Json::as_array_mut) else { return 0 };
    lift_addresses(nodes, &mut Vec::new(), STEP_ID).len()
}

/// `existing` (the table the agent has, with the person's edits) with the rows of `added` it lacks: a setting the
/// person already has keeps its value.
pub(super) fn merged(existing: Option<&str>, added: &str) -> String {
    let Some(existing) = existing.filter(|text| !text.trim().is_empty()) else { return added.to_owned() };
    let known: Vec<&str> = existing.lines().skip(1).filter_map(|line| line.split(',').next()).collect();
    let mut text = existing.trim_end().to_owned();
    for line in added.lines().skip(1) {
        let key = line.split(',').next().unwrap_or_default();
        if !known.contains(&key) {
            text.push('\n');
            text.push_str(line);
        }
    }
    text + "\n"
}

/// The file with a row for each setting the document's `settings` step reads and no value: for a trial or a replay of
/// a document whose own file is not at hand. `None` when the document reads no setting.
pub(crate) fn skeleton(flow_yaml: &str) -> Option<String> {
    static KEY: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = KEY.get_or_init(|| Regex::new(r"setting = '([A-Za-z0-9_]+)'").ok()).as_ref()?;
    let mut keys: Vec<&str> =
        pattern.captures_iter(flow_yaml).filter_map(|found| found.get(1)).map(|key| key.as_str()).collect();
    keys.dedup();
    if keys.is_empty() || !reads_file(flow_yaml) {
        return None;
    }
    let mut lines = vec![HEADER.to_owned()];
    lines.extend(keys.into_iter().map(|key| row(key, "", "")));
    Some(lines.join("\n") + "\n")
}

/// Every string of `value`, to find the SQL a document's steps hold.
fn strings_of<'a>(value: &'a Json, found: &mut Vec<&'a str>) {
    match value {
        Json::String(text) => found.push(text),
        Json::Array(items) => items.iter().for_each(|item| strings_of(item, found)),
        Json::Object(fields) => fields.values().for_each(|item| strings_of(item, found)),
        _ => {}
    }
}

/// The default a query gives a setting when its row is empty: the last argument of the `coalesce(` that holds the read
/// of the row at `at` in `sql`, when it is a quoted text or a number.
fn default_of(sql: &str, at: usize) -> Option<String> {
    let head = sql.get(..at)?;
    let open = head.to_lowercase().rfind("coalesce(")? + "coalesce(".len();
    // The read must be inside that `coalesce(`: its parentheses are still open at `at`.
    let mut depth = 1_i32;
    let mut quoted = false;
    for character in sql.get(open..at)?.chars() {
        match character {
            '\'' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            _ => {}
        }
        if depth <= 0 {
            return None;
        }
    }
    // The arguments of the `coalesce(`, split where the commas are at its own level.
    let mut level = 0_i32;
    let mut quoted = false;
    let mut start = open;
    let mut last: Option<&str> = None;
    for (index, character) in sql.get(open..)?.char_indices() {
        let index = open + index;
        match character {
            '\'' => quoted = !quoted,
            '(' if !quoted => level += 1,
            ')' if !quoted => {
                if level == 0 {
                    last = sql.get(start..index);
                    break;
                }
                level -= 1;
            }
            ',' if !quoted && level == 0 => start = index + 1,
            _ => {}
        }
    }
    let argument = last?.trim();
    if let Some(text) = argument.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\'')) {
        return Some(text.replace("''", "'"));
    }
    argument.parse::<f64>().is_ok().then(|| argument.to_owned())
}

/// The table `existing` (the one the draft's own moves made, when it made one) with a row for each setting the
/// document's `settings` query reads and the table lacks, each with the default the query gives it. A model that wrote
/// the step itself (it read `config/settings.csv` and no file was ever made: item 378's uc07 stopped at its first run on
/// "not found") or wrote more settings than the app moved (uc10 read `jam_kirim` and `pengali_stok`, the file held one
/// row) leaves the person with a file that has what the agent reads. `None` when the document does not read the file or
/// the table is whole already.
pub(super) fn completed(flow_yaml: &str, existing: Option<&str>) -> Option<String> {
    static KEY: OnceLock<Option<Regex>> = OnceLock::new();
    if !reads_file(flow_yaml) {
        return None;
    }
    let pattern = KEY.get_or_init(|| Regex::new(r"setting\s*=\s*'([A-Za-z0-9_]+)'").ok()).as_ref()?;
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let mut texts = Vec::new();
    strings_of(&document, &mut texts);
    let mut wanted: Vec<(String, String)> = Vec::new();
    for sql in texts {
        for found in pattern.captures_iter(sql) {
            let (Some(whole), Some(key)) = (found.get(0), found.get(1)) else { continue };
            if wanted.iter().all(|(name, _)| name != key.as_str()) {
                wanted.push((key.as_str().to_owned(), default_of(sql, whole.start()).unwrap_or_default()));
            }
        }
    }
    if wanted.is_empty() {
        return None;
    }
    let mut csv = vec![HEADER.to_owned()];
    csv.extend(wanted.iter().map(|(key, default)| row(key, default, "")));
    let whole = merged(existing, &(csv.join("\n") + "\n"));
    (Some(whole.as_str()) != existing).then_some(whole)
}

/// A row of the table with no value that a step cannot do without: the field `field` of step `step_id` reads only that
/// row (the recipient of a send step), so the step stops on the first run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EmptyRequired {
    pub setting: String,
    pub step_id: String,
    pub step_title: String,
    pub field: String,
}

/// The fields of the step `kind` that must have a value, by the catalog's schema. When the catalog does not list the
/// step, only the fields that name where a step sends to (`to`, `channel`).
fn required_fields_of(kind: &str) -> Vec<String> {
    match crate::plugins::catalog_config_schema(kind) {
        Some(schema) => schema
            .get("required")
            .and_then(Json::as_array)
            .map(|names| names.iter().filter_map(Json::as_str).map(str::to_owned).collect())
            .unwrap_or_default(),
        None => vec!["to".to_owned(), "channel".to_owned()],
    }
}

/// The text of a field: a string, or the strings of a list joined.
fn field_text(value: &Json) -> Option<String> {
    match value {
        Json::String(text) => Some(text.clone()),
        Json::Array(items) => {
            let parts: Vec<&str> = items.iter().filter_map(Json::as_str).collect();
            (!parts.is_empty() && parts.len() == items.len()).then(|| parts.join(","))
        }
        _ => None,
    }
}

/// The rows of `csv` (`setting,value,note`) by name, with whether each has a value.
fn rows_of(csv: &str) -> Vec<(String, bool)> {
    crate::projects::sample_check::parse_csv(csv, ',')
        .into_iter()
        .skip(1)
        .filter_map(|row| {
            let key = row.first()?.trim().to_owned();
            (!key.is_empty()).then(|| (key, row.get(1).is_some_and(|value| !value.trim().is_empty())))
        })
        .collect()
}

/// [`empty_required`] with the fields each step needs given by `required`.
fn empty_required_with(flow_yaml: &str, csv: &str, required: &dyn Fn(&str) -> Vec<String>) -> Vec<EmptyRequired> {
    // `{{#settings.data.value.<row>#}}` (the step the app adds) and `{{#read.data.rows.0.<row>#}}` (a step of the model's
    // own that reads the table as a sheet, where a row it does not find is empty too).
    static READ: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = r"\{\{#([A-Za-z0-9_]+)\.data\.(?:value|rows\.\d+)\.([A-Za-z0-9_]+)#\}\}";
    let Some(read) = READ.get_or_init(|| Regex::new(pattern).ok()).as_ref() else { return Vec::new() };
    let rows = rows_of(csv);
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let nodes = document.pointer("/graph/nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    // Only what is read from a step that reads the table counts: another sheet's `rows.0.email` is not a setting.
    let readers: Vec<&str> = nodes
        .iter()
        .filter(|node| node.to_string().contains(PATH))
        .filter_map(|node| node.get("id").and_then(Json::as_str))
        .collect();
    let is_empty = |step: &str, key: &str, sheet: bool| {
        readers.contains(&step)
            && match rows.iter().find(|(row, _)| row == key) {
                Some((_, filled)) => !filled,
                None => sheet,
            }
    };
    let mut found = Vec::new();
    for node in &nodes {
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default();
        if kind.is_empty() || matches!(kind, "start" | "end") {
            continue;
        }
        let Some(fields) = node.as_object() else { continue };
        for field in required(kind) {
            let Some(text) = fields.get(&field).and_then(field_text) else { continue };
            let mut first_empty: Option<String> = None;
            let left = read.replace_all(&text, |captures: &regex::Captures<'_>| {
                let whole = captures.get(0).map_or("", |whole| whole.as_str());
                let (step, key) =
                    (captures.get(1).map_or("", |m| m.as_str()), captures.get(2).map_or("", |m| m.as_str()));
                if is_empty(step, key, whole.contains(".rows.")) {
                    first_empty.get_or_insert_with(|| key.to_owned());
                    String::new()
                } else {
                    whole.to_owned()
                }
            });
            // Nothing is left of the field but separators: the empty row was all it had.
            let nothing_left = left.trim_matches(|c: char| c.is_whitespace() || c == ',' || c == ';').is_empty();
            if let (true, Some(setting)) = (nothing_left, first_empty) {
                found.push(EmptyRequired {
                    setting,
                    step_id: node.get("id").and_then(Json::as_str).unwrap_or_default().to_owned(),
                    step_title: node.get("title").and_then(Json::as_str).unwrap_or_default().to_owned(),
                    field: field.clone(),
                });
            }
        }
    }
    found
}

/// The rows of the settings table `csv` that have no value and are all a required field of a step reads: a send step whose
/// recipient row is empty stops every run on "`to` is required" (item 378's rerun 9, uc08) when the request gave no
/// address. Generic: any required field of any step (the catalog's schema says which), read from any row.
pub(crate) fn empty_required(flow_yaml: &str, csv: &str) -> Vec<EmptyRequired> {
    empty_required_with(flow_yaml, csv, &required_fields_of)
}

/// What the person is told about the rows [`empty_required`] found: which row, which step, where to fill it.
pub(crate) fn empty_required_words(found: &[EmptyRequired], language: Language) -> String {
    let rows = found
        .iter()
        .map(|gap| {
            let step = if gap.step_title.is_empty() { gap.step_id.as_str() } else { gap.step_title.as_str() };
            match language {
                Language::Indonesian => {
                    format!("`{}` (dibutuhkan langkah \"{step}\", isian `{}`)", gap.setting, gap.field)
                }
                _ => format!("`{}` (needed by step \"{step}\", field `{}`)", gap.setting, gap.field),
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    match language {
        Language::Indonesian => format!(
            "Belum siap dijalankan: baris di tabel `{PATH}` masih kosong padahal wajib: {rows}. Permintaan Anda tidak \
             menyebut nilainya, jadi isi di tabel itu (atau sebutkan di chat) sebelum agent dijalankan."
        ),
        _ => format!(
            "Not ready to run: these rows of the table `{PATH}` are empty and a step cannot do without them: {rows}. \
             Your request did not give the value, so fill it in the table (or say it in the chat) before the agent runs."
        ),
    }
}

/// What the person is told when settings moved to the table.
pub(super) fn note(settings: &[String], language: Language) -> String {
    let names = settings.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ");
    match language {
        Language::Indonesian => format!(
            "Angka dan alamat yang bisa Anda ubah ada di tabel `{PATH}` di folder proyek, bukan di dalam langkah: {names}. \
             Ubah nilainya di file itu; isi yang masih kosong sebelum agen dijalankan."
        ),
        _ => format!(
            "The numbers and addresses you may change are in the table `{PATH}` of the project folder, not in a step: \
             {names}. Edit the values in that file; fill in the empty ones before the agent runs."
        ),
    }
}

#[cfg(test)]
mod tests;
