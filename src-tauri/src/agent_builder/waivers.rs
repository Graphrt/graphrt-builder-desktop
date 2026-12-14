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

/// A query that reads a file with a month and no filter on the month of the report ([`super::period_scope`]).
pub(super) const PERIOD: &str = "period";
/// A query that reads a file of several brands or stores and leaves them all in ([`super::period_scope`]).
pub(super) const BRANDS: &str = "brands";
/// Money of several markets added up as it is ([`super::currency`]).
pub(super) const MONEY_SUM: &str = "money_sum";
/// Money named with no currency ([`super::currency`]).
pub(super) const MONEY_NAME: &str = "money_name";

/// Texts of a deck the map leaves as the template has them, with last month's period or figures ([`super::deck_stale`]).
pub(super) const DECK_STALE: &str = "deck_stale";

/// A `file` input read by a step that takes another kind of file ([`super::input_kinds`]).
pub(super) const INPUT_KIND: &str = "input_kind";

/// A `file` input no example file stands for ([`super::file_input_without_example`]).
pub(super) const FILE_INPUT: &str = "file_input";

/// A count named for everything a code step looked at that counts only the list it filtered ([`super::counted_after_filter`]).
pub(super) const COUNTED_AFTER_FILTER: &str = "counted_after_filter";

/// A brand filter with a text the column never holds ([`super::period_scope`]).
pub(super) const BRAND_VALUES: &str = "brand_values";

/// A grounded model step over lists of entities with no `attribution` ([`super::narrative_rules`]).
pub(super) const ATTRIBUTION: &str = "attribution";

/// A part of the report the request names, whose column is in the file and no query reads ([`super::report_parts`]).
pub(super) const PARTS: &str = "parts";

/// A step a deck fill reads writes its numbers as text ([`super::cell_format`]).
pub(super) const TEXT_CELLS: &str = "text_cells";

/// A report with a list of entities and no rule of its checks that runs for each of them ([`super::qc_pack`]).
pub(super) const ENTITY_QC: &str = "entity_qc";

/// A request for approval before saving and a step that saves with none before it ([`super::approval_order`]).
pub(super) const APPROVAL: &str = "approval";

/// A plugin's number field filled from a model's text ([`super::exact_work`]).
pub(super) const NUMBER_FIELD: &str = "number_field";
/// A run input that no step uses ([`super::exact_work`]).
pub(super) const UNUSED_INPUT: &str = "unused_input";

/// A picked file handed to a plugin the app cannot give files to ([`super::exact_work`]).
pub(super) const PICKED_FILE: &str = "picked_file";

/// A second approval of what the person already approved for the same item ([`super::repeated_approval`]).
pub(super) const REPEATED_APPROVAL: &str = "repeated_approval";

/// Ids of earlier runs that are read and never written ([`super::run_memory`]).
pub(super) const NEVER_MARKED: &str = "never_marked";
/// Ids read from a field of a list ([`super::run_memory`]).
pub(super) const LIST_FIELD_IDS: &str = "list_field_ids";

/// An `http-request` written by hand for what a listed plugin does ([`super::handmade_steps`]).
pub(super) const HANDMADE: &str = "handmade";
/// Checks of data the job asks for that are not made with `duckdb.query` and `rule-check` ([`super::data_qc`]).
pub(super) const DATA_QC: &str = "data_qc";

/// A channel the job sends to and no step sends through ([`super::delivery`]).
pub(super) const DELIVERY: &str = "delivery";

/// An email sent with an `http-request` and a mail API's address and key ([`super::delivery`]).
pub(super) const HTTP_EMAIL: &str = "http_email";

/// An approval whose button promises a send ("Kirim Email", "Approve and Send"), or whose text names a channel, with no step after it that sends (through that channel) ([`super::approval_send`]).
pub(super) const APPROVAL_SEND: &str = "approval_send";

/// A request to write into a sheet and no step that writes to one ([`super::sheet_write`]).
pub(super) const SHEET_WRITE: &str = "sheet_write";

/// A sentence of the reply that says what the agent does, and no step of the document does it ([`super::claims`]).
pub(super) const CLAIM: &str = "claim";

/// Each waivable check, the words its message always has, and what the person is told.
const WAIVERS: &[(&str, &str)] = &[
    (TABLE_AS_COLUMN, "is read as a column, but"),
    (OWN_NAME, "is computed from a column"),
    (CROSS_JOIN, "are put side by side with a CROSS JOIN"),
    (ALWAYS_TRUE, "inside its own IN list"),
    (CUSTOMER_COUNT, "a customer who ordered twice is counted twice"),
    (ENTITY_GRAIN, "its numbers are the same under every"),
    (PARTS_SUM, "not the sum of the two parts"),
    (PERIOD, "no month filter, so every query adds up every month"),
    (BRANDS, "the file holds the numbers of several brands or stores"),
    (MONEY_SUM, "the markets of the file use different currencies"),
    (MONEY_NAME, "do not share a currency"),
    (DECK_STALE, "keep last month's text or figures"),
    (BRAND_VALUES, "which is not a value of that column in the attached file"),
    (INPUT_KIND, "A step reads a file of another kind than the input is"),
    (FILE_INPUT, "is a file no example file stands for"),
    (COUNTED_AFTER_FILTER, "counts the list left by `.filter(`"),
    (ATTRIBUTION, "and its grounding has no `attribution`"),
    (PARTS, "The request asks for"),
    (TEXT_CELLS, "write numbers as text for a deck table"),
    (ENTITY_QC, "no rule of the report's `rule-check` runs for each of them"),
    (APPROVAL, "The request asks for approval before the result is saved"),
    (NUMBER_FIELD, "takes a number and reads the text of step"),
    (UNUSED_INPUT, "An input the run asks for must be used by a step that acts on it"),
    (PICKED_FILE, "is given the picked file"),
    (REPEATED_APPROVAL, "the person already approved this item there"),
    (NEVER_MARKED, "so nothing is ever remembered"),
    (LIST_FIELD_IDS, "A list has no such field"),
    (HANDMADE, "that is written by hand, and the listed plugin"),
    (DATA_QC, "does not make them with the built-in steps"),
    (DELIVERY, "and no step of the document sends through"),
    (HTTP_EMAIL, "sends an email with an `http-request`"),
    (APPROVAL_SEND, "tells the person something goes out, and no step after that button sends it"),
    (SHEET_WRITE, "and no step of the document writes to one"),
    (CLAIM, "and no step of the document does it"),
];

/// Whether a check is about what the numbers cover and not about a draft that breaks: it is sent back
/// once and then given up, whatever else the next problem says.
pub(super) fn is_soft(key: &str) -> bool {
    matches!(
        key,
        PERIOD
            | BRANDS
            | MONEY_SUM
            | MONEY_NAME
            | DECK_STALE
            | INPUT_KIND
            | FILE_INPUT
            | COUNTED_AFTER_FILTER
            | BRAND_VALUES
            | ATTRIBUTION
            | PARTS
            | REPEATED_APPROVAL
            | HANDMADE
            | DELIVERY
            | HTTP_EMAIL
            | APPROVAL_SEND
            | SHEET_WRITE
            | CLAIM
    )
}

/// The checks whose message is in `problem` and that are not waived yet.
pub(super) fn waivable_in(problem: &str, waived: &[&'static str]) -> Vec<&'static str> {
    WAIVERS.iter().filter(|(key, mark)| problem.contains(mark) && !waived.contains(key)).map(|(key, _)| *key).collect()
}

/// The step the problem names last before the words of the check `key` (`step `facts``), for the
/// sentence to the person: a message of several problems names a step in each of them.
fn step_in<'a>(problem: &'a str, key: &str) -> Option<&'a str> {
    let at = WAIVERS.iter().find(|(name, _)| *name == key).and_then(|(_, mark)| problem.find(mark));
    let before = at.map_or(problem, |at| &problem[..at]);
    let named = match before.rfind("step `") {
        Some(found) => &before[found + "step `".len()..],
        None => problem.split("step `").nth(1)?,
    };
    named.split('`').next().filter(|id| !id.is_empty())
}

/// The slide numbers a problem lists as `(slides: 1, 3)`.
fn slides_in(problem: &str) -> Option<&str> {
    let after = problem.split("(slides: ").nth(1)?;
    Some(after.split(')').next()?).filter(|slides| !slides.is_empty())
}

/// What the person is told about a check that was given up.
pub(super) fn note(key: &str, problem: &str, language: Language) -> String {
    let at = step_in(problem, key).map(|id| format!(" `{id}`")).unwrap_or_default();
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
        PERIOD => (
            "ada query yang membaca file tanpa menyaring bulan laporan, jadi angkanya bisa memuat bulan lain",
            "a query reads a file without filtering the month of the report, so its numbers can hold other months",
        ),
        BRANDS => (
            "ada query yang membaca file tanpa menyaring brand atau toko, jadi angkanya memuat semuanya",
            "a query reads a file without filtering its brands or stores, so its numbers hold all of them",
        ),
        MONEY_SUM => (
            "uang dari beberapa pasar dijumlahkan tanpa konversi mata uang",
            "money of several markets is added up without a conversion",
        ),
        MONEY_NAME => {
            ("angka uang diberi nama tanpa mata uangnya", "amounts of money are named without their currency")
        }
        ATTRIBUTION => (
            "angka di narasi tidak dicek terhadap pemiliknya (negara, toko, atau segmen), jadi angka yang tertukar bisa lolos",
            "the numbers of the text are not checked against the entity that owns them, so a swapped number can pass",
        ),
        PARTS => (
            "ada bagian laporan yang Anda minta, kolomnya ada di data, tetapi belum dihitung oleh query mana pun",
            "a part of the report you asked for has its column in the data, but no query computes it",
        ),
        TEXT_CELLS => (
            "angka untuk tabel deck ditulis sebagai teks, jadi format sel template (mis. $1,844 atau 14,20%) tidak dipakai",
            "numbers for a deck table are written as text, so the format of the template cell (for example $1,844 or 14.20%) is not used",
        ),
        ENTITY_QC => (
            "cek kualitas tidak berjalan per negara, toko, atau segmen, jadi satu yang datanya kosong atau ekstrem bisa lolos",
            "the quality checks do not run for each country, store or segment, so one with empty or extreme data can pass",
        ),
        APPROVAL => (
            "Anda minta persetujuan sebelum hasil disimpan, tetapi belum ada langkah persetujuan sebelum langkah yang menyimpan",
            "you asked for your approval before the result is saved, but no approval step comes before the step that saves",
        ),
        NUMBER_FIELD => (
            "sebuah isian angka dibaca dari teks model, jadi langkah itu bisa gagal saat dijalankan",
            "a number field reads a model's text, so that step can fail when it runs",
        ),
        UNUSED_INPUT => (
            "ada input yang diminta saat run tetapi belum dipakai langkah mana pun",
            "the run asks for an input that no step uses yet",
        ),
        NEVER_MARKED => (
            "agen membaca daftar yang sudah pernah diproses tetapi tidak pernah mencatat yang baru, jadi run berikutnya mengulang semuanya",
            "the agent reads the list of what was handled before and never adds to it, so the next run does everything again",
        ),
        LIST_FIELD_IDS => (
            "daftar id untuk mengingat antar-run dibaca dari tempat yang kosong, jadi tidak ada yang dilewati",
            "the ids used to remember between runs are read from an empty place, so nothing is left out",
        ),
        HANDMADE => (
            "ada langkah yang memanggil alamat web langsung padahal katalog punya plugin untuk itu (minta saya menggantinya dengan plugin kalau mau)",
            "a step calls a web address by hand although the catalog has a plugin for it (ask me to use the plugin instead if you want)",
        ),
        DELIVERY => (
            "ada saluran pengiriman yang Anda sebut (mis. Slack atau email) tetapi belum ada langkah yang mengirim ke sana, jadi hasilnya tidak sampai ke sana",
            "a channel you named (for example Slack or email) has no step that sends to it yet, so the result does not reach it",
        ),
        HTTP_EMAIL => (
            "email dikirim lewat permintaan web dengan alamat dan kunci layanan email yang harus Anda cari sendiri, bukan lewat plugin email (minta saya memakai Gmail, Outlook atau SMTP kalau mau)",
            "an email is sent with a web request and the address and key of a mail service you would have to find, not with an email plugin (ask me to use Gmail, Outlook or SMTP instead if you want)",
        ),
        APPROVAL_SEND => (
            "persetujuan menjanjikan pengiriman (mis. tombol \"Kirim Email\", atau teks \"dikirim ke Slack dan email\"), tetapi belum ada langkah yang mengirim sesudahnya lewat saluran itu, jadi tidak ada yang terkirim",
            "an approval promises a send (for example the button \"Send Email\", or a text that says it goes to Slack and email), but no step after it sends through that channel, so nothing goes out",
        ),
        SHEET_WRITE => (
            "Anda minta hasil ditulis ke sheet atau Excel, tetapi belum ada langkah yang menulis ke sana, jadi sheet itu tidak terisi",
            "you asked for the result to be written into a sheet or Excel file, but no step writes to one yet, so it stays empty",
        ),
        CLAIM => {
            return match language {
                Language::Indonesian => "Kalimat pembuka saya menyebut sesuatu yang dilakukan agen (misalnya mengambil halaman web), \
                    tetapi belum ada langkah yang melakukannya. Agen tetap saya buat tanpa bagian itu: minta saya menambahkannya, \
                    atau periksa dulu apakah agen ini memang melakukan yang Anda perlukan."
                    .to_owned(),
                _ => "My opening sentences say the agent does something (for example fetches web pages), but no step does it \
                    yet. I built the agent without that part: ask me to add it, or check first that the agent does what you \
                    need."
                    .to_owned(),
            };
        }
        DATA_QC => (
            "cek kualitas data belum memakai langkah bawaan (duckdb dan rule-check), jadi hasilnya bisa berbeda tiap run",
            "the checks of the data do not use the built-in steps (duckdb and rule-check), so their result can differ from run to run",
        ),
        PICKED_FILE => (
            "file yang dipilih saat run diberikan ke plugin yang belum bisa membukanya, jadi langkah itu akan gagal",
            "a file picked for the run is handed to a plugin that cannot open it yet, so that step will fail",
        ),
        BRAND_VALUES => (
            "filter brand atau toko memakai teks yang tidak ada di kolomnya, jadi angkanya bisa kosong",
            "a brand or store filter uses a text its column never holds, so its numbers can be empty",
        ),
        FILE_INPUT => (
            "sebuah input file tidak punya file contoh, jadi langkah yang membacanya tidak bisa saya coba dan Anda harus memilih file yang belum pernah saya lihat di setiap run",
            "a file input has no example file, so I could not try the steps that read it and you would pick a file I have never seen at every run",
        ),
        COUNTED_AFTER_FILTER => (
            "sebuah angka bernama \"yang diperiksa\" hanya menghitung daftar yang sudah disaring, jadi terbaca seolah sisanya tidak diperiksa",
            "a count named for what was looked at counts only the list a filter kept, so it reads as if the others were not looked at",
        ),
        INPUT_KIND => (
            "sebuah input file dibaca langkah yang mengambil jenis file lain, jadi run bisa berhenti di awal",
            "a file input is read by a step that takes another kind of file, so the run can stop at its start",
        ),
        REPEATED_APPROVAL => {
            return match language {
                Language::Indonesian => format!(
                    "Agen menanyakan persetujuan lagi di langkah{at} untuk hal yang sudah Anda setujui di pertanyaan \
                     sebelumnya. Agen tetap jalan, hanya ada satu pertanyaan tambahan per item. Minta saya \
                     menggabungkan kedua pertanyaan itu kalau Anda tidak menginginkannya."
                ),
                _ => format!(
                    "The agent asks for your approval again in step{at} about something you already approved in the \
                     question before it. It works, with one more question per item. Ask me to merge the two questions \
                     if you do not want it."
                ),
            };
        }
        DECK_STALE => {
            let slides = slides_in(problem);
            return match language {
                Language::Indonesian => format!(
                    "Satu pemeriksaan tidak bisa saya lolosi di langkah{at}: ada teks di deck yang tidak diisi peta{}. \
                     Agen tetap saya buat, tetapi teks itu masih berisi bulan atau angka bulan lalu. Cek deck hasilnya \
                     sebelum dikirim.",
                    slides.map(|slides| format!(" (slide {slides})")).unwrap_or_default()
                ),
                _ => format!(
                    "One check did not pass in step{at}: the deck has texts the map does not fill{}. I built the agent \
                     anyway, but those texts still hold last month's period or figures. Look at the deck before it is sent.",
                    slides.map(|slides| format!(" (slides {slides})")).unwrap_or_default()
                ),
            };
        }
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

/// One short phrase for each check, for the reminder of what is still open.
fn label(key: &str, language: Language) -> &'static str {
    let indonesian = language == Language::Indonesian;
    match (key, indonesian) {
        (PERIOD, false) => "the month filter",
        (PERIOD, true) => "filter bulan",
        (BRANDS | BRAND_VALUES, false) => "the brand or store filter",
        (BRANDS | BRAND_VALUES, true) => "filter brand atau toko",
        (MONEY_SUM | MONEY_NAME, false) => "the currency of the amounts",
        (MONEY_SUM | MONEY_NAME, true) => "mata uang angka",
        (DECK_STALE, false) => "the texts of the deck the map does not fill",
        (DECK_STALE, true) => "teks deck yang tidak diisi peta",
        (ATTRIBUTION, false) => "the owner of each number in the text",
        (ATTRIBUTION, true) => "pemilik tiap angka di teks",
        (REPEATED_APPROVAL, false) => "the second approval of the same item",
        (REPEATED_APPROVAL, true) => "persetujuan kedua untuk item yang sama",
        (_, false) => "another check",
        (_, true) => "pemeriksaan lain",
    }
}

/// `step `x`: what`: the part of [`note`] that says where and what, for a sentence that lists several.
fn fragment(key: &str, problem: &str, language: Language) -> String {
    let text = note(key, problem, language);
    let (start, end) = match language {
        Language::Indonesian => ("Satu pemeriksaan tidak bisa saya lolosi di ", ". Agen tetap saya buat"),
        _ => ("One check did not pass in ", ". I built the agent anyway"),
    };
    let body = text.strip_prefix(start).unwrap_or(&text);
    body.split(end).next().unwrap_or(body).to_owned()
}

/// One sentence for every check given up in this build, and one short reminder for those that were given up
/// in an earlier turn and still fire: nothing about what the numbers cover is dropped without a word, and a
/// reply that gave up three checks has one sentence about them, not three.
pub(super) fn combined_note(
    given_up: &[(&'static str, String)],
    still_open: &[&'static str],
    language: Language,
) -> Option<String> {
    let indonesian = language == Language::Indonesian;
    let mut parts: Vec<String> = Vec::new();
    if !given_up.is_empty() {
        let fragments: Vec<String> = given_up.iter().map(|(key, problem)| fragment(key, problem, language)).collect();
        let listed = fragments.join("; ");
        let one = given_up.len() == 1;
        parts.push(if indonesian {
            let (head, there) =
                if one { ("Satu pemeriksaan", "bagian itu") } else { ("Beberapa pemeriksaan", "bagian-bagian itu") };
            format!(
                "{head} tidak bisa saya lolosi ({listed}). Agen tetap saya buat. Lihat angka dari {there} lebih dulu \
                 saat dijalankan pertama kali."
            )
        } else {
            let (head, there) = if one { ("One check", "that part") } else { ("Some checks", "those parts") };
            format!(
                "{head} did not pass ({listed}). I built the agent anyway. Look at the numbers from {there} first \
                 when it runs for the first time."
            )
        });
    }
    let mut open: Vec<&str> = still_open
        .iter()
        .filter(|key| !given_up.iter().any(|(given, _)| given == *key))
        .map(|key| label(key, language))
        .collect();
    open.dedup();
    if !open.is_empty() {
        let listed = open.join(", ");
        parts.push(if indonesian {
            format!("Masih terbuka dari sebelumnya: {listed}.")
        } else {
            format!("Still open from before: {listed}.")
        });
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_checks_are_found_by_their_words_and_told_in_both_languages() {
        let cases = [
            (PERIOD, "step `n`: query `q` reads `t`: no month filter, so every query adds up every month"),
            (BRANDS, "In the attached file `DF` has 4 values: the file holds the numbers of several brands or stores"),
            (MONEY_SUM, "adds up `GMV`: the markets of the file use different currencies"),
            (MONEY_NAME, "step `n` has `gmv`: money from markets that do not share a currency"),
            (
                DECK_STALE,
                "the map of step `fill` leaves texts that keep last month's text or figures: x (slides: 1, 3)",
            ),
        ];
        for (key, problem) in cases {
            assert_eq!(waivable_in(problem, &[]), vec![key], "{problem}");
            let id = note(key, problem, Language::Indonesian);
            let en = note(key, problem, Language::English);
            assert!(id.starts_with("Satu pemeriksaan tidak bisa saya lolosi"), "{id}");
            assert!(en.starts_with("One check did not pass"), "{en}");
        }
        let two = "step `a`: query `q` reads `t`: no month filter, so every query adds up every month. Also: the map of step `fill_deck` leaves texts that keep last month's text or figures: x (slides: 1)";
        assert!(note(DECK_STALE, two, Language::English).contains("step `fill_deck`"));
        assert!(note(PERIOD, two, Language::English).contains("step `a`"));
        let stale = note(DECK_STALE, cases[4].1, Language::English);
        assert!(stale.contains("(slides 1, 3)") && stale.contains("step `fill`"), "{stale}");
    }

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

    #[test]
    fn several_checks_given_up_make_one_sentence_and_the_open_ones_one_reminder() {
        let brands = "step `numbers`: a query ...: the file holds the numbers of several brands or stores";
        let deck = "the map of step `fill` leaves texts that keep last month's text or figures: x (slides: 1, 3)";
        let given = [(BRANDS, brands.to_owned()), (DECK_STALE, deck.to_owned())];
        let en = combined_note(&given, &[PERIOD, BRANDS], Language::English).unwrap();
        assert!(
            en.starts_with(
                "Some checks did not pass (step `numbers`: a query reads a file without filtering its brands"
            ),
            "{en}"
        );
        assert!(en.contains("step `fill`: the deck has texts the map does not fill (slides 1, 3)"), "{en}");
        assert_eq!(en.matches("I built the agent anyway").count(), 1, "{en}");
        assert!(en.ends_with("Still open from before: the month filter."), "{en}");
        let id = combined_note(&[], &[DECK_STALE, MONEY_NAME], Language::Indonesian).unwrap();
        assert_eq!(id, "Masih terbuka dari sebelumnya: teks deck yang tidak diisi peta, mata uang angka.");
        assert_eq!(combined_note(&[], &[], Language::English), None);
    }
}
