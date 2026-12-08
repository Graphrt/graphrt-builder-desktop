//! The drafts of earlier repair rounds are not sent again.
//!
//! A repair round sends the whole conversation: the request, each earlier reply with its full document (about
//! 4,500 tokens) and each problem. In the fourteenth round p1 needed 8 calls and p2 17: the request grew from 25,000 to
//! 63,000 tokens in one build, and 1,030,000 tokens went in over 25 calls, most of them the same documents again.
//! Only the last document is the one to fix, and the model reads it as its own last reply. The earlier ones are
//! replaced by a one-line note; the sentences before them and every problem message stay, so the model still sees
//! what it was told and what it fixed.

use graphrt_llm::Message;

/// Stands where an earlier document was.
const DROPPED: &str = "```yaml\n# an earlier draft, left out: the last document below is the one to fix\n```";

/// `text` with its first ```yaml fence replaced by [`DROPPED`]; unchanged when it has no document.
fn without_document(text: &str) -> String {
    let Some(start) = text.find("```") else { return text.to_owned() };
    let after = &text[start + 3..];
    let Some(length) = after.find("```") else { return text.to_owned() };
    format!("{}{DROPPED}{}", &text[..start], &after[length + 3..])
}

/// Replaces the document of each reply the loop wrote since `from` (the replies sit at `from`, `from + 2`, ...: each
/// is followed by the app's message about it). Call before the newest reply is added.
pub(super) fn drop_earlier_drafts(messages: &mut [Message], from: usize) {
    let mut at = from;
    while at < messages.len() {
        let text = messages[at].text();
        let shortened = without_document(&text);
        if shortened != text {
            messages[at] = Message::assistant(shortened);
        }
        at += 2;
    }
}

#[cfg(test)]
mod tests;
