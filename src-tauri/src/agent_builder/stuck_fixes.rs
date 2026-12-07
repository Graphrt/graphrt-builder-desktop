//! What the app does itself when the model was told a problem and wrote the same document again.
//!
//! The eighth retest sent one problem back seven times and the model returned the same document each
//! time (a rule that compares a table with itself). A model that cannot make the change does not
//! get a better chance from the eighth message. The app makes the change it can, and tells the
//! person what it did and what is left for them, in the opening sentences of the reply.

use super::cross_source::{self, OneSourceRule, ONE_SOURCE_MARK};
use super::language::Language;

fn one_source_note(rule: &OneSourceRule, language: Language) -> String {
    // The rule's first sentence says what it checks; the rest is what to do about it.
    let first = rule.message.split(". ").next().unwrap_or_default().trim().trim_end_matches('.');
    let said = if first.is_empty() { rule.rule_id.as_str() } else { first };
    match language {
        Language::Indonesian => format!(
            "Cek \"{said}\" tidak saya pasang: kedua angkanya dihitung dari satu tabel ({}), jadi cek itu tidak \
             pernah bisa gagal. Sumber kedua belum dibandingkan. Sebut sheet atau kolom di file yang sudah Anda \
             lampirkan yang memuat angka pembandingnya, lalu saya tambahkan cek itu.",
            rule.table
        ),
        _ => format!(
            "I left out the check \"{said}\": both numbers were computed from one table ({}), so it could never \
             fail. The second source is not compared yet. Tell me which sheet or column of the files you attached \
             holds the number to compare with, and I will add the check.",
            rule.table
        ),
    }
}

/// `flow_yaml` after the fixes for the problem the last round sent back (`last_problem`), and a
/// sentence for the person about each. The document is returned as it is when the problem is not one
/// the app can mend, or when the document no longer has it.
pub(super) fn mend_stuck(flow_yaml: String, last_problem: Option<&str>, language: Language) -> (String, Vec<String>) {
    let Some(problem) = last_problem else { return (flow_yaml, Vec::new()) };
    if problem.contains(ONE_SOURCE_MARK) {
        if let Some((mended, dropped)) = cross_source::drop_one_source_rules(&flow_yaml) {
            log::info!("the model kept {} rule(s) that compare a table with itself: left out", dropped.len());
            let notes = dropped.iter().map(|rule| one_source_note(rule, language)).collect();
            return (mended, notes);
        }
    }
    (flow_yaml, Vec::new())
}
