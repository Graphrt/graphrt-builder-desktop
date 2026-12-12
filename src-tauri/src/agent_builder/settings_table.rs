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
/// Fields of a plugin step that hold a recipient or a channel.
const ADDRESS_FIELDS: &[&str] = &["to", "cc", "bcc", "recipient", "recipients", "email", "channel", "chat_id"];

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

fn is_address(text: &str) -> bool {
    let text = text.trim();
    email_pattern().is_some_and(|pattern| pattern.is_match(text))
        || channel_pattern().is_some_and(|pattern| pattern.is_match(text))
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
fn lift_addresses(nodes: &mut [Json], taken: &mut Vec<String>) -> Vec<Setting> {
    let mut found = Vec::new();
    for node in nodes.iter_mut() {
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default().to_owned();
        if !kind.contains('.') || kind.starts_with("excel-csv.") || kind.starts_with("duckdb.") {
            continue;
        }
        let id = node.get("id").and_then(Json::as_str).unwrap_or_default().to_owned();
        let title = node.get("title").and_then(Json::as_str).unwrap_or(&id).to_owned();
        lift_in(node, &id, &title, None, &mut found, taken);
    }
    found
}

fn lift_in(
    value: &mut Json,
    id: &str,
    title: &str,
    field: Option<&str>,
    found: &mut Vec<Setting>,
    taken: &mut Vec<String>,
) {
    match value {
        Json::String(text) => {
            let Some(field) = field.filter(|field| ADDRESS_FIELDS.contains(field)) else { return };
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
            *text = format!("{{{{#{STEP_ID}.data.value.{key}#}}}}");
        }
        Json::Array(items) => items.iter_mut().for_each(|item| lift_in(item, id, title, field, found, taken)),
        Json::Object(fields) => {
            for (name, item) in fields.iter_mut() {
                lift_in(item, id, title, Some(name.as_str()), found, taken);
            }
        }
        _ => {}
    }
}

/// `flow_yaml` with its settings moved to the table, the file, and what moved; `None` when nothing moves, the document
/// reads the file already or cannot be read.
pub(super) fn move_to_table(flow_yaml: &str, request: &str) -> Option<Moved> {
    if reads_file(flow_yaml) {
        return None;
    }
    let mut document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let graph = document.get_mut("graph")?.as_object_mut()?;
    let mut nodes: Vec<Json> = graph.get("nodes")?.as_array()?.clone();
    let mut edges: Vec<Json> = graph.get("edges")?.as_array()?.clone();
    if nodes.iter().any(|node| node.get("id").and_then(Json::as_str) == Some(STEP_ID)) {
        return None;
    }
    let mut settings: Vec<Setting> = Vec::new();
    let mut taken: Vec<String> = Vec::new();

    // Inputs that are settings.
    let start_at = nodes.iter().position(|node| node.get("type").and_then(Json::as_str) == Some("start"))?;
    let variables: Vec<Json> = nodes[start_at].get("variables").and_then(Json::as_array).cloned().unwrap_or_default();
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
    if let Some(start) = nodes[start_at].as_object_mut() {
        start.insert("variables".into(), Json::Array(kept));
    }

    // Addresses written into the steps of plugins.
    settings.extend(lift_addresses(&mut nodes, &mut taken));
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
        "id": STEP_ID,
        "type": "duckdb.query",
        "title": "Read the settings",
        "tables": Json::Object(table),
        "sql": format!("SELECT {{{}}} AS facts", selects.join(", ")),
    });
    nodes.insert(start_at + 1, step);
    for edge in edges.iter_mut() {
        if edge.get("source").and_then(Json::as_str) == Some("start") {
            if let Some(fields) = edge.as_object_mut() {
                fields.insert("source".into(), json!(STEP_ID));
            }
        }
    }
    edges.push(json!({ "source": "start", "target": STEP_ID }));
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
