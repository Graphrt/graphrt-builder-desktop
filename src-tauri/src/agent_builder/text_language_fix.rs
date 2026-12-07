//! A model step's prompt names the language the person asked the text in.
//!
//! The person writes to the builder in one language and may ask the report in another ("Narasinya
//! Bahasa Inggris"). The request line tells the builder so, and a model still wrote "Write the run
//! report in Indonesian" in the prompt of the narrative of an Indonesian job that asked for English:
//! the report was then written in the wrong language. The language the person asked the text in is
//! known from their words ([`super::language::text_language`]), so the app puts it in the sentence
//! "in <other language>" of the prompts of the model steps, and leaves the rest of the prompt alone.

use regex::Regex;
use serde_json::Value as Json;

use super::language::Language;

/// The sentences of the prompts of model steps that say "in <the other language>", now saying
/// `wanted`. The document is returned as it is when nothing changes or it cannot be read.
pub(super) fn name_the_text_language(flow_yaml: String, wanted: Language) -> String {
    let (own, other) = match wanted {
        Language::English => ("English", r"Indonesian|Bahasa Indonesia"),
        Language::Indonesian => ("Indonesian", r"English"),
        Language::Unknown => return flow_yaml,
    };
    let Ok(wrong) = Regex::new(&format!(r"\b(in|into)\s+({other})\b")) else { return flow_yaml };
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut mended = 0;
    for node in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")) {
        let Some(messages) = node.get_mut("prompt_template").and_then(Json::as_array_mut) else { continue };
        let all = messages
            .iter()
            .filter_map(|message| message.get("text").and_then(Json::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        // A prompt that already names the language wanted is the person's or the model's own choice.
        if all.contains(own) || !wrong.is_match(&all) {
            continue;
        }
        for message in messages.iter_mut() {
            let Some(text) = message.get("text").and_then(Json::as_str) else { continue };
            let replaced = wrong.replace_all(text, format!("$1 {own}").as_str()).into_owned();
            if replaced != text {
                message["text"] = Json::String(replaced);
                mended += 1;
            }
        }
    }
    if mended == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{mended} prompt(s) now name {own}, the language the person asked the text in");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after naming the text language: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(system: &str, user: &str) -> String {
        format!(
            "graph:\n  nodes:\n    - id: write\n      type: llm\n      prompt_template:\n        - role: system\n          text: \"{system}\"\n        - role: user\n          text: \"{user}\"\n"
        )
    }

    fn texts(flow_yaml: &str) -> String {
        let document: Json = serde_saphyr::from_str(flow_yaml).unwrap();
        document["graph"]["nodes"][0]["prompt_template"].to_string()
    }

    #[test]
    fn a_prompt_that_names_the_other_language_names_the_wanted_one() {
        let draft =
            flow("Write the run report in Indonesian for the automation result.", "Facts: {{#numbers.data.value#}}");
        let mended = name_the_text_language(draft.clone(), Language::English);
        assert!(texts(&mended).contains("report in English for the automation result"), "{}", texts(&mended));
        assert_eq!(name_the_text_language(mended.clone(), Language::English), mended);

        let in_english = flow("Write in English.", "Facts");
        assert!(texts(&name_the_text_language(in_english, Language::Indonesian)).contains("in Indonesian"));
    }

    #[test]
    fn a_prompt_that_already_names_the_wanted_language_or_only_names_a_country_is_left_alone() {
        let both = flow("Write in English. The brand is sold in Indonesia, not in Indonesian shops.", "Facts");
        assert_eq!(name_the_text_language(both.clone(), Language::English), both);
        let country = flow("Name the countries in Indonesia and the Philippines.", "Facts");
        assert_eq!(name_the_text_language(country.clone(), Language::English), country);
        assert_eq!(name_the_text_language(country.clone(), Language::Unknown), country);
        assert_eq!(name_the_text_language("not: [yaml".to_owned(), Language::English), "not: [yaml");
    }
}
