//! Two ways a built agent fails on its first run that the document shows beforehand.
//!
//! Item 375's saved runs failed twice this way: uc06's code step read `r.Jatuh Tempo` (a column named with a space written
//! as a property: `SyntaxError: Unexpected identifier 'Tempo'`), and uc04's `pii-mask.mask` got the rows of a CSV where it
//! takes a text (`text must be of type string`). Both are sent back to the builder before the agent exists.

use serde_json::Value as Json;

/// Words that may follow a property on the same line in valid JavaScript.
const AFTER_PROPERTY: &[&str] = &["in", "instanceof", "of", "as", "satisfies"];

/// `code` with its comments and the insides of its strings blanked, so a word of a text is not read as code.
pub(super) fn without_text(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    let mut out = String::with_capacity(code.len());
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        let next = chars.get(index + 1).copied();
        if c == '/' && next == Some('/') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
        } else if c == '/' && next == Some('*') {
            index += 2;
            while index + 1 < chars.len() && !(chars[index] == '*' && chars[index + 1] == '/') {
                index += 1;
            }
            index += 2;
        } else if c == '"' || c == '\'' || c == '`' {
            out.push(c);
            index += 1;
            while index < chars.len() && chars[index] != c {
                if chars[index] == '\\' {
                    index += 1;
                }
                index += 1;
            }
            out.push(c);
            index += 1;
        } else {
            out.push(c);
            index += 1;
        }
    }
    out
}

/// The property written with a space in it in `code` (`r.Jatuh Tempo`), `None` for code that has none.
fn spaced_property(code: &str) -> Option<String> {
    let clean = without_text(code);
    for line in clean.lines() {
        let chars: Vec<char> = line.chars().collect();
        let mut index = 0;
        while index < chars.len() {
            if chars[index] == '.' && chars.get(index + 1).is_some_and(|c| c.is_alphabetic() || *c == '_') {
                let before = index.checked_sub(1).and_then(|at| chars.get(at)).copied();
                if before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | ')' | ']')) {
                    let mut end = index + 1;
                    while chars.get(end).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                        end += 1;
                    }
                    let property: String = chars[index + 1..end].iter().collect();
                    let mut after = end;
                    while chars.get(after).is_some_and(|c| *c == ' ' || *c == '\t') {
                        after += 1;
                    }
                    let mut word_end = after;
                    while chars.get(word_end).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                        word_end += 1;
                    }
                    let word: String = chars[after..word_end].iter().collect();
                    if after > end && !word.is_empty() && !AFTER_PROPERTY.contains(&word.as_str()) {
                        return Some(format!("{property} {word}"));
                    }
                    index = end;
                    continue;
                }
            }
            index += 1;
        }
    }
    None
}

/// The problem to send back when a JavaScript `code` step reads a property written with a space, or `pii-mask.mask` is
/// given the rows of a read (an object) as its text.
pub(super) fn first_run_problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for node in nodes {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default();
        if kind == "code" && node.get("code_language").and_then(Json::as_str) == Some("javascript") {
            if let Some(property) = node.get("code").and_then(Json::as_str).and_then(spaced_property) {
                problems.push(format!(
                    "the code step `{id}` reads `.{property}`: a name with a space is not a property in JavaScript \
                     (SyntaxError at the first run). Write it `row[\"{property}\"]`"
                ));
            }
        }
        if kind == "pii-mask.mask" {
            let text = node.get("text").and_then(Json::as_str).unwrap_or_default().trim();
            let reference = text.strip_prefix("{{#").and_then(|rest| rest.strip_suffix("#}}"));
            let source = reference.and_then(|reference| reference.split('.').next()).and_then(|source| {
                nodes.iter().find(|candidate| candidate.get("id").and_then(Json::as_str) == Some(source))
            });
            let reads_rows = source
                .and_then(|source| source.get("type").and_then(Json::as_str))
                .is_some_and(|kind| matches!(kind, "excel-csv.read" | "excel-csv.extract_blocks" | "duckdb.query"));
            let whole_object = reference.is_some_and(|reference| {
                reference.ends_with(".data") || reference.ends_with(".data.value") || reference.ends_with(".data.rows")
            });
            if reads_rows && whole_object {
                problems.push(format!(
                    "the step `{id}` (pii-mask.mask) is given `{text}`, the rows of a read, but its `text` must be a text: \
                     mask each cell's text before it is read, or give it a text a step wrote from the rows"
                ));
            }
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_property_with_a_space_is_found_and_text_and_valid_code_are_not() {
        assert_eq!(spaced_property("if (r.Jatuh Tempo) {}").as_deref(), Some("Jatuh Tempo"));
        assert_eq!(spaced_property("const d = new Date(r.Jatuh Tempo);").as_deref(), Some("Jatuh Tempo"));
        for fine in [
            "const a = r[\"Jatuh Tempo\"]; // r.Jatuh Tempo",
            "const s = 'r.Jatuh Tempo'; /* a.b c */",
            "for (const k of obj.items) { x.y = 1 }",
            "if ('a' in o.list) {} return r.total\n  + 1",
            "const n = 1.5 + r.count instanceof Object",
        ] {
            assert_eq!(spaced_property(fine), None, "{fine}");
        }
    }

    /// The recordings: uc06's code step has the fault, no other recorded flow does.
    #[test]
    fn the_recorded_flows_of_uc04_and_uc06_are_sent_back_and_the_others_are_not() {
        let uc06 = include_str!("brief_check/fixtures/item375-uc06-flow.yaml");
        let problem = first_run_problem(uc06).expect("uc06's code step");
        assert!(problem.contains("`parse_json`") && problem.contains("Jatuh Tempo"), "{problem}");
        let uc04 = include_str!("brief_check/fixtures/item375-uc04-flow.yaml");
        let problem = first_run_problem(uc04).expect("uc04's pii-mask");
        assert!(problem.contains("`mask_email_body`") && problem.contains("must be a text"), "{problem}");
        for flow in [
            include_str!("brief_check/fixtures/item375-uc03-flow.yaml"),
            include_str!("brief_check/fixtures/item375-uc05-flow.yaml"),
            include_str!("brief_check/fixtures/item375-uc07-flow.yaml"),
            include_str!("brief_check/fixtures/item375-uc08-flow.yaml"),
            include_str!("brief_check/fixtures/item375-uc09-flow.yaml"),
            include_str!("brief_check/fixtures/item375-uc10-flow.yaml"),
        ] {
            assert_eq!(first_run_problem(flow), None);
        }
    }
}
