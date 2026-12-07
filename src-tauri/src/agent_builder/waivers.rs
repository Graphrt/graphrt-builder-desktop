//! A check of the app that the model cannot satisfy is given up, and the person is told.
//!
//! The ninth retest sent one problem back six times and the model wrote the same document each time,
//! and the request grew with each round. A check that is new, narrow and sometimes wrong (the SQL
//! reads that DuckDB would accept, a join the model meant) must not be able to end a build. When the
//! model has returned the same problem twice, or the repair rounds run out, the checks that fired are
//! waived: the draft is validated again without them, and what was not checked goes in the opening
//! sentences of the reply, in the language of the job, so the person knows where to look first when
//! the agent runs. The checks that keep the agent from sending, leaking or breaking (approvals,
//! personal data, a reference to a step that does not exist) are not here and are never waived.

use super::language::Language;

/// A table or query read as a column without a `FROM` ([`super::sql_checks`]).
pub(super) const TABLE_AS_COLUMN: &str = "table_as_column";
/// A result named like a column its own expression reads, with no such column ([`super::sql_bind`]).
pub(super) const OWN_NAME: &str = "own_name";
/// Two grouped results put side by side with a cross join ([`super::sql_cross_join`]).
pub(super) const CROSS_JOIN: &str = "cross_join";
/// A column in its own `IN` list ([`super::sql_always_true`]).
pub(super) const ALWAYS_TRUE: &str = "always_true";
/// One entry per order for a report that says customers ([`super::customer_count`]).
pub(super) const CUSTOMER_COUNT: &str = "customer_count";
/// A fact with no key of its entries ([`super::entity_grain`]).
pub(super) const ENTITY_GRAIN: &str = "entity_grain";
/// A rule that compares a part, not the sum of the parts ([`super::cross_source`]).
pub(super) const PARTS_SUM: &str = "parts_sum";

/// Each waivable check, the words its message always has, and what the person is told.
const WAIVERS: &[(&str, &str)] = &[
    (TABLE_AS_COLUMN, "is read as a column, but"),
    (OWN_NAME, "is computed from a column"),
    (CROSS_JOIN, "are put side by side with a CROSS JOIN"),
    (ALWAYS_TRUE, "inside its own IN list"),
    (CUSTOMER_COUNT, "a customer who ordered twice is counted twice"),
    (ENTITY_GRAIN, "its numbers are the same under every"),
    (PARTS_SUM, "not the sum of the two parts"),
];

/// The checks whose message is in `problem` and that are not waived yet.
pub(super) fn waivable_in(problem: &str, waived: &[&'static str]) -> Vec<&'static str> {
    WAIVERS.iter().filter(|(key, mark)| problem.contains(mark) && !waived.contains(key)).map(|(key, _)| *key).collect()
}

/// The first step the problem names (`step `facts``), for the sentence to the person.
fn step_in(problem: &str) -> Option<&str> {
    let after = problem.split("step `").nth(1)?;
    after.split('`').next().filter(|id| !id.is_empty())
}

/// What the person is told about a check that was given up.
pub(super) fn note(key: &str, problem: &str, language: Language) -> String {
    let at = step_in(problem).map(|id| format!(" `{id}`")).unwrap_or_default();
    let (what_id, what_en) = match key {
        TABLE_AS_COLUMN => ("nama tabel dipakai seperti kolom", "a table name is used like a column"),
        OWN_NAME => ("hasil dinamai seperti kolom yang dibacanya", "a result is named like a column it reads"),
        CROSS_JOIN => (
            "dua hasil yang banyak barisnya digabung silang, sehingga barisnya bisa berlipat",
            "two results with many rows are crossed, so rows can repeat",
        ),
        ALWAYS_TRUE => ("sebuah kolom ada di daftar IN-nya sendiri", "a column is in its own IN list"),
        CUSTOMER_COUNT => ("pelanggan dihitung dari nomor pesanan", "customers are counted from the order number"),
        ENTITY_GRAIN => (
            "satu angka dipakai untuk setiap entri tanpa kuncinya",
            "one number is used for every entry without its key",
        ),
        _ => (
            "sebuah aturan membandingkan satu bagian, bukan jumlah bagian",
            "a rule compares one part, not the sum of the parts",
        ),
    };
    match language {
        Language::Indonesian => format!(
            "Satu pemeriksaan tidak bisa saya lolosi di langkah{at}: {what_id}. Agen tetap saya buat. Lihat angka \
             dari bagian itu lebih dulu saat dijalankan pertama kali."
        ),
        _ => format!(
            "One check did not pass in step{at}: {what_en}. I built the agent anyway. Look at the numbers from that \
             part first when it runs for the first time."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_is_found_by_its_words_and_only_once() {
        let problem = "step `facts`, query `t`: `a` and `b` are put side by side with a CROSS JOIN, and each";
        assert_eq!(waivable_in(problem, &[]), vec![CROSS_JOIN]);
        assert!(waivable_in(problem, &[CROSS_JOIN]).is_empty());
        assert!(waivable_in("column `x` is not in the tables", &[]).is_empty());
    }

    #[test]
    fn the_note_names_the_step_in_the_language_of_the_job() {
        let problem = "step `facts`, query `t`: `transactions` is read as a column, but `transactions` is a table";
        let id = note(TABLE_AS_COLUMN, problem, Language::Indonesian);
        assert!(id.starts_with("Satu pemeriksaan tidak bisa saya lolosi di langkah `facts`:"), "{id}");
        let en = note(TABLE_AS_COLUMN, problem, Language::English);
        assert!(en.starts_with("One check did not pass in step `facts`:"), "{en}");
        assert!(!id.contains('→') && !en.contains('→'));
    }
}
