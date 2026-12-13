//! The values the harness of the rounds gives to what a run asks for: the start inputs of an agent, and the fields of an
//! approval form. Item 378's rerun 8: the harness answered every approval form with no values, so a form whose recipient is
//! required stopped at "field `penerima` is required" (uc08, three rounds); and a date of the case was dropped for the
//! default of the document because the input is called `tanggal_laporan` and the case key `report_date` (uc03).
//!
//! A value of the case is matched by what it looks like first (a date goes to an input that has a date, an address to an
//! address), then by a word that the names share, in any language; the order of the case is kept for the ones left. What
//! the case has no value for is the field's own default, then a word list of `case_values.yaml`, then a plain text.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{json, Map, Value as Json};

const WORDS: &str = include_str!("case_values.yaml");

#[derive(Debug, Deserialize)]
struct Words {
    email_words: Vec<String>,
    channel_words: Vec<String>,
    date_words: Vec<String>,
    email_value: String,
    channel_value: String,
    text_value: String,
}

fn words() -> &'static Words {
    static PARSED: OnceLock<Words> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Words>(WORDS).unwrap_or_else(|error| {
            log::error!("case_values.yaml is not valid: {error}");
            Words {
                email_words: Vec::new(),
                channel_words: Vec::new(),
                date_words: Vec::new(),
                email_value: "owner@example.test".into(),
                channel_value: "#test".into(),
                text_value: "test".into(),
            }
        })
    })
}

/// What a value looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    Date,
    Number,
    Email,
    Text,
}

/// The shape of `value`: `2026-12-10` and `2026-12` are dates, `a@b.test` an address, `12.5` a number.
pub(super) fn shape_of(value: &Json) -> Shape {
    match value {
        Json::Number(_) => Shape::Number,
        Json::String(text) => {
            let text = text.trim();
            let digits_and_dashes = |part: &str| part.chars().all(|c| c.is_ascii_digit() || c == '-');
            if text.contains('@') && !text.contains(' ') && text.contains('.') {
                Shape::Email
            } else if text.len() >= 7
                && digits_and_dashes(text)
                && text.matches('-').count() >= 1
                && text.starts_with(|c: char| c.is_ascii_digit())
            {
                Shape::Date
            } else if !text.is_empty() && text.parse::<f64>().is_ok() {
                Shape::Number
            } else {
                Shape::Text
            }
        }
        _ => Shape::Text,
    }
}

/// The words of a name or a label (letters and digits, at least three).
fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 2).map(str::to_lowercase).collect()
}

fn shares_a_word(asked: &[String], key: &str) -> bool {
    let key = key.to_lowercase();
    asked.iter().any(|word| key.contains(word.as_str()) || word.contains(&key))
}

/// The value of `values` for something called `name` / `label`, with the default it has: by a shared word, else the first
/// unused value that has the shape of the default (or of the type), in the order of the case. Marks it used.
pub(super) fn from_case(
    name: &str,
    label: &str,
    input_type: &str,
    default: Option<&Json>,
    values: &Map<String, Json>,
    used: &mut BTreeSet<String>,
) -> Option<Json> {
    let asked = tokens(&format!("{name} {label}"));
    let by_word = values.iter().find(|(key, _)| !used.contains(key.as_str()) && shares_a_word(&asked, key));
    if let Some((key, value)) = by_word {
        used.insert(key.clone());
        return Some(value.clone());
    }
    let wanted = match (default.map(shape_of), input_type) {
        (Some(shape), _) if shape != Shape::Text => Some(shape),
        (_, "number") => Some(Shape::Number),
        (_, "date") | (_, "datetime") => Some(Shape::Date),
        _ => None,
    }?;
    let by_shape = values.iter().find(|(key, value)| !used.contains(key.as_str()) && shape_of(value) == wanted);
    by_shape.map(|(key, value)| {
        used.insert(key.clone());
        value.clone()
    })
}

/// A value for a field nobody gave one: an address where the words say one, a channel, a date from the case, a number, text.
pub(super) fn made_up(name: &str, label: &str, field_type: &str, values: &Map<String, Json>) -> Json {
    let asked = tokens(&format!("{name} {label}"));
    let words = words();
    let has = |list: &[String]| asked.iter().any(|word| list.iter().any(|listed| word == listed));
    if field_type == "email" || has(&words.email_words) {
        values
            .values()
            .find(|value| shape_of(value) == Shape::Email)
            .cloned()
            .unwrap_or_else(|| json!(words.email_value))
    } else if has(&words.channel_words) {
        json!(words.channel_value)
    } else if field_type == "number" {
        json!(1)
    } else if has(&words.date_words) && !values.is_empty() {
        values.values().find(|value| shape_of(value) == Shape::Date).cloned().unwrap_or_else(|| json!(words.text_value))
    } else if field_type == "checkbox" {
        json!(true)
    } else {
        json!(words.text_value)
    }
}

/// The fields of an approval form as a person who agrees fills them: the value of the case, else the field's default, and
/// for a required field with neither, a made-up value; an optional empty field is left out.
pub(super) fn approval_values(
    fields: &[(String, String, String, bool, Json)],
    values: &Map<String, Json>,
) -> Map<String, Json> {
    let mut used = BTreeSet::new();
    let mut filled = Map::new();
    for (name, label, field_type, required, default) in fields {
        // An empty default is no default: a form that shows a blank field asks the person to type.
        let default = (!default.is_null() && default != &json!("")).then_some(default);
        let value = from_case(name, label, field_type, default, values, &mut used)
            .or_else(|| default.cloned())
            .or_else(|| required.then(|| made_up(name, label, field_type, values)));
        if let Some(value) = value {
            filled.insert(name.clone(), value);
        }
    }
    filled
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(pairs: &[(&str, &str)]) -> Map<String, Json> {
        pairs.iter().map(|(key, value)| ((*key).to_owned(), json!(value))).collect()
    }

    #[test]
    fn a_date_of_the_case_goes_to_an_input_with_a_date_in_any_language() {
        let values = case(&[("report_date", "2026-12-10")]);
        let mut used = BTreeSet::new();
        // uc03: `tanggal_laporan` shares no word with `report_date`; the document's default is a date too.
        let got =
            from_case("tanggal_laporan", "Tanggal laporan", "text", Some(&json!("2026-12-14")), &values, &mut used);
        assert_eq!(got, Some(json!("2026-12-10")));
        // Used once: a second input with a date does not get it again.
        assert_eq!(from_case("tanggal_lain", "", "text", Some(&json!("2026-01-01")), &values, &mut used), None);
    }

    #[test]
    fn a_shared_word_still_matches_and_an_input_that_looks_unlike_the_value_is_left_to_its_default() {
        let values = case(&[("month", "2026-11")]);
        let mut used = BTreeSet::new();
        assert_eq!(from_case("month", "Month", "text", None, &values, &mut used), Some(json!("2026-11")));
        let mut used = BTreeSet::new();
        assert_eq!(from_case("owner_name", "Owner", "text", Some(&json!("Budi")), &values, &mut used), None);
    }

    #[test]
    fn the_shapes_are_told_apart() {
        assert_eq!(shape_of(&json!("2026-12-10")), Shape::Date);
        assert_eq!(shape_of(&json!("2026-11")), Shape::Date);
        assert_eq!(shape_of(&json!("a@b.example.test")), Shape::Email);
        assert_eq!(shape_of(&json!("12.5")), Shape::Number);
        assert_eq!(shape_of(&json!(3)), Shape::Number);
        assert_eq!(shape_of(&json!("hello")), Shape::Text);
    }

    /// Item 378's rerun 8, uc08: the form had a required `penerima` with no default and the harness sent no values.
    #[test]
    fn a_required_field_of_an_approval_form_is_filled_from_its_default_the_case_or_a_made_up_value() {
        let fields = vec![
            ("penerima".to_owned(), "Penerima".to_owned(), "text".to_owned(), true, json!("")),
            ("subjek".to_owned(), "Subjek".to_owned(), "text".to_owned(), true, json!("Notulen rapat")),
            ("catatan".to_owned(), "Catatan".to_owned(), "paragraph".to_owned(), false, Json::Null),
            ("tanggal".to_owned(), "Tanggal".to_owned(), "text".to_owned(), true, Json::Null),
        ];
        let filled = approval_values(&fields, &case(&[("report_date", "2026-12-10")]));
        assert_eq!(filled["penerima"], json!("owner@example.test"));
        assert_eq!(filled["subjek"], json!("Notulen rapat"), "the default is what a person leaves");
        assert!(!filled.contains_key("catatan"), "an optional empty field stays empty");
        assert_eq!(filled["tanggal"], json!("2026-12-10"), "the date of the case, not a made-up text");
        // The case's own value for the recipient wins over a made-up one.
        let from_case = approval_values(&fields, &case(&[("recipient", "ketua@example.test")]));
        assert_eq!(from_case["penerima"], json!("ketua@example.test"));
    }

    /// Item 378's rerun 8, uc03: the case gives `report_date: 2026-12-10`, the agent asks for `tanggal_laporan` whose default
    /// (2026-12-14) is a day the example data does not have; the harness used the default.
    #[test]
    fn the_inputs_of_a_case_take_its_values_by_shape_before_the_default_of_the_document() {
        let flow = r#"version: "1"
name: rekap
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: file_penjualan, type: file, required: true, label: Berkas penjualan }
        - { variable: tanggal_laporan, type: text-input, required: true, label: Tanggal laporan, default: "2026-12-14" }
        - { variable: ambang, type: number, required: false, label: Ambang, default: 5 }
    - { id: end, type: end, outputs: [] }
  edges:
    - { source: start, target: end }
"#;
        let prompt = json!({ "run": { "files": [], "values": { "report_date": "2026-12-10" } } });
        let inputs = super::super::advanced::case_inputs(flow, &prompt);
        assert_eq!(inputs["tanggal_laporan"], json!("2026-12-10"), "{inputs}");
        assert_eq!(inputs["ambang"], json!(5), "a number with a default is left alone: {inputs}");
    }
}
