//! Sample data for the test run: what a source gives when nothing real is read, and the model
//! that answers when no real model is called.
//!
//! Nothing here costs money or reaches the network. The sample of a source is built from what
//! the steps after it read (`{{#fetch.json.items.0.name#}}` gives `{"items": [{"name": ...}]}`),
//! so the steps run on data of the shape they expect; when they read it whole, a short list of
//! records typical of the source the person named (email, WhatsApp, API...) stands in.

use futures::future::BoxFuture;
use graphrt_core::event::Usage;
use graphrt_llm::{
    ChatDelta, ChatModel, ChatRequest, ChatStream, ContentPart, FinishReason, LlmError, ResponseFormat, ToolChoice,
};
use serde_json::{json, Map, Value as Json};

use super::super::data_source::Kind;
use super::super::language::Language;

/// Longest list a sample schema or path gives.
const MAX_SAMPLE_ITEMS: usize = 2;
/// How deep a sample of a schema goes.
const MAX_SCHEMA_DEPTH: usize = 4;

/// The sample a source gives for the steps that read `reads` (each a path under the source's
/// output: `["items", "0", "name"]`); `kind` is the source the person named, if any.
pub(super) fn source_sample(reads: &[Vec<String>], kind: Option<Kind>) -> Json {
    let mut sample = Json::Null;
    for path in reads.iter().filter(|path| !path.is_empty()) {
        insert_path(&mut sample, path);
    }
    if sample.is_null() {
        return records_of(kind);
    }
    sample
}

/// Two records typical of `kind`, under `items`.
fn records_of(kind: Option<Kind>) -> Json {
    let records = match kind {
        Some(Kind::Email) => vec![
            json!({"from": "pelanggan@contoh.id", "subject": "Pertanyaan pesanan #1001", "body": "Halo, kapan pesanan saya dikirim?", "date": "2026-10-01"}),
            json!({"from": "toko@contoh.id", "subject": "Tagihan bulan ini", "body": "Terlampir tagihan Oktober.", "date": "2026-10-02"}),
        ],
        Some(Kind::Whatsapp) => vec![
            json!({"from": "+6281234567890", "name": "Contoh Pelanggan", "text": "Halo, saya mau tanya harga paket.", "date": "2026-10-01"}),
            json!({"from": "+6281298765432", "name": "Contoh Pembeli", "text": "Pesanan saya sudah sampai, terima kasih.", "date": "2026-10-02"}),
        ],
        Some(Kind::Spreadsheet | Kind::File) => vec![
            json!({"name": "Contoh Satu", "amount": 100, "status": "open", "date": "2026-10-01"}),
            json!({"name": "Contoh Dua", "amount": 250, "status": "paid", "date": "2026-10-02"}),
        ],
        Some(Kind::Api) | None => vec![
            json!({"id": "contoh-1", "name": "Contoh Satu", "status": "open", "amount": 100}),
            json!({"id": "contoh-2", "name": "Contoh Dua", "status": "closed", "amount": 250}),
        ],
    };
    json!({ "items": records })
}

/// Adds `path` to `tree`: a number makes a list (one item per index up to it), a word a field.
fn insert_path(tree: &mut Json, path: &[String]) {
    let Some((first, rest)) = path.split_first() else { return };
    if let Ok(index) = first.parse::<usize>() {
        if !tree.is_array() {
            *tree = Json::Array(Vec::new());
        }
        if let Json::Array(items) = tree {
            while items.len() <= index.min(MAX_SAMPLE_ITEMS - 1) {
                items.push(Json::Null);
            }
            let slot = index.min(MAX_SAMPLE_ITEMS - 1);
            fill_leaf(&mut items[slot], rest, "item");
        }
        return;
    }
    if !tree.is_object() {
        *tree = Json::Object(Map::new());
    }
    if let Json::Object(fields) = tree {
        let slot = fields.entry(first.clone()).or_insert(Json::Null);
        fill_leaf(slot, rest, first);
    }
}

/// Fills `slot` for what is read below it: more path, or a value that looks like `key`.
fn fill_leaf(slot: &mut Json, rest: &[String], key: &str) {
    if rest.is_empty() {
        if slot.is_null() {
            *slot = leaf_value(key);
        }
        return;
    }
    if !slot.is_array() && !slot.is_object() {
        *slot = Json::Null;
    }
    insert_path(slot, rest);
}

/// A value that looks like what a field called `key` holds.
pub(super) fn leaf_value(key: &str) -> Json {
    let key = key.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| key.contains(word));
    if has(&["email", "mail"]) {
        json!("pelanggan@contoh.id")
    } else if has(&["phone", "telp", "wa", "hp", "nomor"]) {
        json!("+6281234567890")
    } else if has(&["url", "link"]) {
        json!("https://contoh.id")
    } else if has(&["date", "tanggal", "time", "waktu", "created", "_at"]) {
        json!("2026-10-01")
    } else if has(&["amount", "total", "price", "harga", "qty", "jumlah", "count", "score", "value", "nilai"]) {
        json!(100)
    } else if has(&["is_", "has_", "active", "paid", "ok"]) {
        json!(true)
    } else if has(&["status"]) {
        json!("open")
    } else if has(&["name", "nama", "title", "judul", "subject"]) {
        json!("Contoh Nama")
    } else if key == "id" || key.ends_with("_id") {
        json!("contoh-1")
    } else if has(&["items", "list", "results", "data", "rows"]) {
        json!([])
    } else {
        json!(format!("Contoh {key}"))
    }
}

/// A value of the shape a JSON Schema asks for.
pub(super) fn sample_of_schema(schema: &Json) -> Json {
    sample_at(schema, 0, "value")
}

fn sample_at(schema: &Json, depth: usize, key: &str) -> Json {
    if let Some(first) = schema.get("enum").and_then(Json::as_array).and_then(|values| values.first()) {
        return first.clone();
    }
    if let Some(value) = schema.get("const") {
        return value.clone();
    }
    let kind = match schema.get("type") {
        Some(Json::String(kind)) => kind.as_str(),
        Some(Json::Array(kinds)) => {
            kinds.iter().filter_map(Json::as_str).find(|kind| *kind != "null").unwrap_or("string")
        }
        _ if schema.get("properties").is_some() => "object",
        _ => "string",
    };
    match kind {
        "object" => {
            let mut fields = Map::new();
            if depth < MAX_SCHEMA_DEPTH {
                for (name, property) in schema.get("properties").and_then(Json::as_object).into_iter().flatten() {
                    fields.insert(name.clone(), sample_at(property, depth + 1, name));
                }
            }
            Json::Object(fields)
        }
        "array" if depth < MAX_SCHEMA_DEPTH => {
            let item = schema.get("items").map_or(json!("Contoh"), |items| sample_at(items, depth + 1, key));
            Json::Array(vec![item])
        }
        "array" => Json::Array(Vec::new()),
        "integer" | "number" => json!(1),
        "boolean" => json!(true),
        "null" => Json::Null,
        // A field the schema types as text is text, whatever its name looks like (`country` has `count` in it).
        "string" if schema.get("type").is_some() => match leaf_value(key) {
            Json::String(text) => Json::String(text),
            _ => json!(format!("Contoh {key}")),
        },
        _ => leaf_value(key),
    }
}

/// The model of a test run on fixtures: it answers without a provider, a key or a cost.
#[derive(Debug)]
pub(in crate::agent_builder) struct FixtureModel {
    text: String,
}

impl FixtureModel {
    pub(in crate::agent_builder) fn new(language: Language) -> Self {
        let text = match language {
            Language::Indonesian => "Contoh jawaban dari data uji (bukan dari model sungguhan).",
            _ => "Sample answer from test data (not from a real model).",
        };
        Self { text: text.to_owned() }
    }

    /// What the model says to `request`.
    fn answer(&self, request: &ChatRequest) -> Vec<ChatDelta> {
        let usage = ChatDelta::Usage(Usage {
            prompt_tokens: 0,
            completion_tokens: 0,
            total_tokens: 0,
            cost_micros: 0,
            ..Usage::default()
        });
        let calls_tool = matches!(request.tool_choice, Some(ToolChoice::Required | ToolChoice::Tool(_)));
        if calls_tool {
            let wanted = match &request.tool_choice {
                Some(ToolChoice::Tool(name)) => request.tools.iter().find(|tool| &tool.name == name),
                _ => request.tools.first(),
            };
            if let Some(tool) = wanted {
                let arguments = sample_of_schema(&tool.parameters).to_string();
                return vec![
                    ChatDelta::ToolCall {
                        index: 0,
                        id: Some("fixture-call".to_owned()),
                        name: Some(tool.name.clone()),
                        arguments,
                    },
                    usage,
                    ChatDelta::Finish(FinishReason::ToolCalls),
                ];
            }
        }
        let text = match &request.response_format {
            Some(ResponseFormat::JsonSchema { schema, .. }) => sample_of_schema(schema).to_string(),
            Some(ResponseFormat::JsonObject) => "{}".to_owned(),
            _ => classifier_answer(request).unwrap_or_else(|| self.text.clone()),
        };
        vec![ChatDelta::Text(text), usage, ChatDelta::Finish(FinishReason::Stop)]
    }
}

/// The first category of a classification prompt (`[{"category_id": ..., "category_name": ...}]`),
/// answered in the form the classifier asks for.
fn classifier_answer(request: &ChatRequest) -> Option<String> {
    let system = request.messages.iter().find_map(|message| {
        let text: String = message
            .content
            .iter()
            .filter_map(|part| match part {
                ContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        text.contains("category_id").then_some(text)
    })?;
    let start = system.find("[{\"category_id\"")?;
    let end = start + system[start..].find("}]")? + 2;
    let categories: Json = serde_json::from_str(&system[start..end]).ok()?;
    let first = categories.as_array()?.first()?.clone();
    Some(first.to_string())
}

impl ChatModel for FixtureModel {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<ChatStream, LlmError>> {
        let deltas = self.answer(&request);
        Box::pin(async move {
            let stream: ChatStream = Box::pin(futures::stream::iter(deltas.into_iter().map(Ok)));
            Ok(stream)
        })
    }
}
