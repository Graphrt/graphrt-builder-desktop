use super::*;

fn kept(questions: &[&str], request: &str) -> Vec<String> {
    without_derivable(questions.iter().map(|question| (*question).to_owned()).collect(), request)
}

#[test]
fn the_rules_file_parses_and_every_rule_has_words() {
    assert!(rules().len() >= 4);
    for rule in rules() {
        assert!(!rule.topic.is_empty() && !rule.unless_request_has.is_empty(), "{}", rule.name);
    }
}

#[test]
fn a_channel_question_goes_when_the_job_sends_nothing() {
    let asked = ["Untuk pengiriman akhir, pakai WhatsApp atau Email? Saya sarankan Email."];
    assert!(kept(&asked, "saya mau report bulanan CRM dari file Excel dan CSV, isi deck bulan lalu").is_empty());
}

#[test]
fn a_channel_question_stays_when_the_job_brings_up_sending() {
    let asked = ["Which channel should the report be sent through?"];
    assert_eq!(kept(&asked, "make the monthly report and send it to the team").len(), 1);
    assert_eq!(kept(&asked, "kirim laporan ke tim tiap bulan").len(), 1);
}

#[test]
fn a_findings_file_question_goes_unless_the_person_names_a_format() {
    let asked = ["Format file temuan QC yang diinginkan: CSV atau Markdown?"];
    assert!(kept(&asked, "tampilkan cek apa yang dilakukan sebelum teks ditulis").is_empty());
    assert_eq!(kept(&asked, "tulis temuan QC ke file CSV").len(), 1);
}

#[test]
fn a_question_about_the_data_is_never_dropped() {
    let asked = ["Which brands does the report cover?", "Uang di CSV dalam mata uang apa per negara?"];
    assert_eq!(kept(&asked, "monthly report").len(), 2);
}

#[test]
fn a_long_question_is_cut_at_a_sentence_and_the_first_sentence_stays() {
    let long = format!(
        "Kolom DF berisi 7 nilai. {} Mana yang masuk ke laporan?",
        "Penjelasan panjang tentang tabel deck yang tidak perlu dibaca. ".repeat(10)
    );
    let short = condense(&long);
    assert!(short.starts_with("Kolom DF berisi 7 nilai."), "{short}");
    assert!(short.chars().count() <= MAX_QUESTION_CHARS, "{short}");
    assert_eq!(condense("Mana yang masuk?"), "Mana yang masuk?");
    let one_long = "x".repeat(500);
    assert_eq!(condense(&one_long).chars().count(), 500);
}

#[test]
fn a_question_that_carries_its_own_answer_goes() {
    let asked = [
        "Untuk cek total CRM vs Email + WA, boleh saya ambil dari dua file Excel dan CSV yang sudah dilampirkan, ya? Saya asumsikan ya karena nama sheet dan kolomnya sudah cukup jelas.",
        "Should the report be in USD? I assume yes because the sheet is in USD.",
        "Which brands does the report cover?",
    ];
    assert_eq!(kept(&asked, "monthly CRM report"), vec![asked[2].to_owned()]);
}
