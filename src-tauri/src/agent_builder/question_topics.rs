//! A question the app asks and the builder asks too is asked once.
//!
//! Round 20's first reply asked about the currency twice: the app's question (from the file's money columns and
//! markets) and the builder's own. The app knows the subject of each question it asks. The builder marks the subject
//! of its own with a word in brackets (`[currency] Which ...`, the words are in `question_topics.yaml`, the format
//! in its reply instructions), the mark is taken off before the person reads the question, and a builder question
//! about a subject the app asked about is left out. A question with no mark, or with a subject the app did not ask
//! about, stays as it was.

use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Topics {
    topics: Vec<String>,
}

fn known() -> &'static Topics {
    static PARSED: OnceLock<Topics> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Topics>(include_str!("question_topics.yaml")).expect("question_topics.yaml is valid")
    })
}

/// The subject a question starts with (`[currency] Which ...`), and the question without the mark.
pub(super) fn split(question: &str) -> (Option<String>, String) {
    let trimmed = question.trim_start();
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some((word, after)) = rest.split_once(']') {
            let word = word.trim().to_lowercase();
            if known().topics.contains(&word) {
                return (Some(word), after.trim_start().to_owned());
            }
        }
    }
    (None, question.to_owned())
}

/// `questions` with the marks taken off, and the subject each had.
pub(super) fn unmarked(questions: Vec<String>) -> (Vec<String>, Vec<(String, String)>) {
    let mut subjects = Vec::new();
    let clean = questions
        .into_iter()
        .map(|question| {
            let (topic, text) = split(&question);
            if let Some(topic) = topic {
                subjects.push((text.clone(), topic));
            }
            text
        })
        .collect();
    (clean, subjects)
}

/// `questions` without those whose subject (from [`unmarked`]) is one the app asked about (`asked_by_the_app`).
pub(super) fn without_asked(
    questions: Vec<String>,
    subjects: &[(String, String)],
    asked_by_the_app: &[&str],
) -> Vec<String> {
    questions
        .into_iter()
        .filter(|question| {
            let repeated =
                subjects.iter().any(|(text, topic)| text == question && asked_by_the_app.contains(&topic.as_str()));
            if repeated {
                log::info!("a question of the builder about a subject the app asked about is left out: {question}");
            }
            !repeated
        })
        .collect()
}

#[cfg(test)]
mod tests;
