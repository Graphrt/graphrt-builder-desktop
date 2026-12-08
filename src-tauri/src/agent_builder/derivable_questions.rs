//! Questions the builder asks that its default or the person's own words already answer.
//!
//! The twelfth retest of the report builder asked four questions in the first reply, and two of them
//! changed nothing: through which channel the result is sent (the job sends nothing) and in what file
//! the findings are written (a Markdown file in the project folder is the default). A person who
//! writes a short brief has to read and answer questions like these before they see anything, so the
//! app drops them. What is derivable is a list in `derivable_questions.yaml`, not code: a topic, and
//! the words of a request that bring the topic up. The question of a person who did bring it up stays.
//!
//! Each question is also kept short ([`condense`]): the first sentences up to a length, because a
//! reply that opens with a paragraph about deck tables is a reply nobody reads to the end.

use std::sync::OnceLock;

use serde::Deserialize;

const RULES: &str = include_str!("derivable_questions.yaml");

/// Most characters a question keeps; a longer one is cut at the end of a sentence.
const MAX_QUESTION_CHARS: usize = 360;

#[derive(Debug, Deserialize)]
struct Rules {
    rules: Vec<Rule>,
}

#[derive(Debug, Deserialize)]
struct Rule {
    name: String,
    /// What the builder does when the question is not asked (documentation of the file, and the log).
    #[serde(default)]
    #[allow(dead_code)]
    default: String,
    topic: Vec<String>,
    unless_request_has: Vec<String>,
}

fn rules() -> &'static [Rule] {
    static PARSED: OnceLock<Vec<Rule>> = OnceLock::new();
    PARSED
        .get_or_init(|| match serde_saphyr::from_str::<Rules>(RULES) {
            Ok(parsed) => parsed.rules,
            Err(error) => {
                log::error!("derivable_questions.yaml is not valid: {error}");
                Vec::new()
            }
        })
        .as_slice()
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether `text` (lowercase) says `term`: a phrase as it is, a single word as a whole word.
fn says(text: &str, spoken: &[String], term: &str) -> bool {
    if term.contains(' ') {
        text.contains(term)
    } else {
        spoken.iter().any(|word| word == term)
    }
}

/// The name of the rule that makes `question` derivable from a request with these `request` words.
fn derivable_by(question: &str, request: &str) -> Option<&'static str> {
    let question = question.to_lowercase();
    let asked = words(&question);
    let request = request.to_lowercase();
    let requested = words(&request);
    rules()
        .iter()
        .find(|rule| {
            rule.topic.iter().any(|term| says(&question, &asked, term))
                && !rule.unless_request_has.iter().any(|term| says(&request, &requested, term))
        })
        .map(|rule| rule.name.as_str())
}

/// `questions` without those a default answers, given what the person wrote.
pub(super) fn without_derivable(questions: Vec<String>, request: &str) -> Vec<String> {
    questions
        .into_iter()
        .filter(|question| match derivable_by(question, request) {
            Some(rule) => {
                log::info!("a question a default answers was left out ({rule}): {question}");
                false
            }
            None => true,
        })
        .collect()
}

/// `question` cut to whole sentences within [`MAX_QUESTION_CHARS`]; the first sentence is always kept.
pub(super) fn condense(question: &str) -> String {
    let question = question.trim();
    if question.chars().count() <= MAX_QUESTION_CHARS {
        return question.to_owned();
    }
    let mut kept = String::new();
    for sentence in sentences(question) {
        if !kept.is_empty() && kept.chars().count() + sentence.chars().count() + 1 > MAX_QUESTION_CHARS {
            break;
        }
        if !kept.is_empty() {
            kept.push(' ');
        }
        kept.push_str(sentence);
    }
    kept
}

/// The sentences of `text`: cut after `.`, `?` or `!` followed by a space.
fn sentences(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut start = 0;
    let characters: Vec<(usize, char)> = text.char_indices().collect();
    for (index, (at, character)) in characters.iter().enumerate() {
        let ends = matches!(character, '.' | '?' | '!');
        let space_after = characters.get(index + 1).is_some_and(|(_, next)| next.is_whitespace());
        if ends && space_after {
            let end = at + character.len_utf8();
            found.push(text[start..end].trim());
            start = end;
        }
    }
    if start < text.len() {
        found.push(text[start..].trim());
    }
    found.retain(|sentence| !sentence.is_empty());
    found
}

#[cfg(test)]
mod tests;
