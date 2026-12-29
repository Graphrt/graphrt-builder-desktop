//! The sentence that leaves the computer: what the person asked for, made short and stripped of
//! anything that identifies a person, a place on their disk or a service address.
//!
//! This is the privacy line of the plugin search (docs/plans/marketplace-plugin-search.md,
//! appendix F). Only [`condense`]'s output is ever sent; the text it came from never is.

use std::sync::LazyLock;

use regex::{Captures, Regex};

/// Most characters sent.
pub(super) const MAX_QUERY_CHARS: usize = 300;
/// A quoted passage longer than this is pasted material, not a request.
const MAX_QUOTED_CHARS: usize = 40;
/// A run of this many digits is a number that may identify someone (phone, account, ID).
const MIN_NUMBER_DIGITS: usize = 6;

fn pattern(source: &str) -> Regex {
    // The sources are fixed in this file and covered by tests.
    #[allow(clippy::expect_used)]
    Regex::new(source).expect("a fixed pattern")
}

static LONG_QUOTE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(r#""[^"]{{{min},}}"|“[^”]{{{min},}}”|`[^`]{{{min},}}`"#, min = MAX_QUOTED_CHARS + 1))
});
static URL: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\b(?:[a-z][a-z0-9+.\-]*://|www\.)\S+"));
static EMAIL: LazyLock<Regex> = LazyLock::new(|| pattern(r"[^\s@<>()]+@[^\s@<>()]+\.[^\s@<>()]+"));
static PATH: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?:^|\s)(?:~/|\.{1,2}/|/)[^\s]+|[A-Za-z]:[\\/][^\s]*|\\\\[^\s]+|(?:^|\s)~[A-Za-z0-9_.\-]*/[^\s]+")
});
static NUMBER: LazyLock<Regex> = LazyLock::new(|| pattern(r"\+?\d[\d ().\-]{4,}\d"));

/// The request as it is sent: keys and passwords it recognizes, URLs, email addresses, file paths,
/// long quoted passages and numbers of six digits or more removed, spaces collapsed, at most [`MAX_QUERY_CHARS`]
/// characters (cut at a word when it can be). Empty when nothing is left.
///
/// @example `kirim ke budi@mail.com isi /home/budi/data.csv` becomes `kirim ke isi`
pub(crate) fn condense(text: &str) -> String {
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let text = LONG_QUOTE.replace_all(&text, " ");
    let text = URL.replace_all(&text, " ");
    let text = EMAIL.replace_all(&text, " ");
    let text = PATH.replace_all(&text, " ");
    // A key, token or password someone typed: the patterns of the crash reports. After the addresses, so a key
    // inside an address does not split it and leave its rest behind.
    let text = crate::crash_reports::scrub::without_credentials(&text)
        .replace(crate::crash_reports::scrub::CREDENTIAL_MASK, " ");
    let text = NUMBER.replace_all(&text, |found: &Captures<'_>| {
        let digits = found[0].chars().filter(char::is_ascii_digit).count();
        if digits >= MIN_NUMBER_DIGITS {
            " ".to_owned()
        } else {
            found[0].to_owned()
        }
    });
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_at_word(&collapsed, MAX_QUERY_CHARS)
}

fn truncate_at_word(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let cut: String = text.chars().take(max_chars).collect();
    let ended_on_word = text.chars().nth(max_chars).is_some_and(char::is_whitespace);
    if ended_on_word {
        return cut.trim_end().to_owned();
    }
    match cut.rfind(char::is_whitespace) {
        // Keep the cut inside a long word rather than throw away most of the sentence.
        Some(position) if position >= max_chars / 2 => cut[..position].trim_end().to_owned(),
        _ => cut,
    }
}

/// `condensed` as the cache sees it: lowercase words only, so the same request typed with other
/// capitals or punctuation is the same key. The service normalizes on its own side; this is
/// only for the key.
pub(super) fn normalize(condensed: &str) -> String {
    condensed
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_or_password_someone_types_is_left_out_of_what_is_sent() {
        let sent = condense(
            "Ambil data order tiap pagi pakai api key sk-ant-api03-AbCdEfGhIjKl, password=Rahasia2026 dan Bearer abc123def456",
        );
        assert!(sent.starts_with("Ambil data order tiap pagi pakai api key"), "{sent}");
        for key in ["sk-ant", "AbCdEfGh", "Rahasia2026", "abc123def456"] {
            assert!(!sent.contains(key), "{key} must not be sent: {sent}");
        }
        assert_eq!(condense("Kirim ringkasan penjualan lewat Slack"), "Kirim ringkasan penjualan lewat Slack");
    }

    #[test]
    fn a_key_inside_an_address_or_a_long_quote_takes_the_whole_address_or_quote_out() {
        let sent = condense("Ambil order dari https://api.tokoku.id/orders?api_key=abc123&pelanggan=Budi tiap pagi");
        assert_eq!(sent, "Ambil order dari tiap pagi");
        let quoted = condense("Pakai ini \"Authorization header is Bearer sk-live-0123456789abcdef please\" untuk API");
        assert!(!quoted.contains("sk-live") && !quoted.contains("0123456789abcdef"), "{quoted}");
    }

    #[test]
    fn a_service_named_after_token_stays_and_a_typed_password_goes() {
        assert_eq!(
            condense("Isi pulsa pakai token GitHub dan token listrik"),
            "Isi pulsa pakai token GitHub dan token listrik"
        );
        let sent = condense("Masuk dengan kata sandi: Rahasia2026 lalu ambil laporan");
        assert!(!sent.contains("Rahasia2026"), "{sent}");
        assert!(sent.contains("ambil laporan"), "{sent}");
    }

    #[test]
    fn email_url_path_and_number_are_left_out_of_what_is_sent() {
        let sent = condense(
            "Kirim laporan ke budi.santoso@example.com dari https://example.com/data?x=1 dan www.contoh.id/a \
             lewat /home/budi/laporan.csv atau C:\\Users\\Budi\\file.xlsx, telepon +62 812-3456-7890 dan rekening 1234567890",
        );
        assert_eq!(sent, "Kirim laporan ke dari dan lewat atau telepon dan rekening");
    }

    #[test]
    fn short_numbers_and_slash_words_are_kept() {
        let sent = condense("cari 10 bisnis di Lampung, kirim dan/atau simpan jam 08:00 tiap hari");
        assert_eq!(sent, "cari 10 bisnis di Lampung, kirim dan/atau simpan jam 08:00 tiap hari");
    }

    #[test]
    fn a_long_quoted_passage_is_pasted_material_and_a_short_one_stays() {
        let long = "\"Dear customer, your invoice number is overdue and must be paid before the end of the month\"";
        assert_eq!(condense(&format!("balas email {long} dengan sopan")), "balas email dengan sopan");
        assert_eq!(condense("balas \"terima kasih\" ke pelanggan"), "balas \"terima kasih\" ke pelanggan");
    }

    #[test]
    fn the_sentence_is_cut_at_300_characters_at_a_word() {
        let sentence = "kirim pesan ".repeat(60);
        let sent = condense(&sentence);
        assert!(sent.chars().count() <= MAX_QUERY_CHARS);
        assert!(sent.chars().count() > 280, "{}", sent.chars().count());
        assert!(sent.ends_with("pesan"), "cut at a word: {sent}");
        let unbroken = "a".repeat(500);
        assert_eq!(condense(&unbroken).chars().count(), MAX_QUERY_CHARS, "a single long word is cut inside");
        let accented = "é".repeat(400);
        assert_eq!(condense(&accented).chars().count(), MAX_QUERY_CHARS, "never cut inside a character");
    }

    #[test]
    fn nothing_left_means_nothing_to_send() {
        assert_eq!(condense("   \n\t "), "");
        assert_eq!(condense("https://example.com/x 1234567890 a@b.co"), "");
    }

    #[test]
    fn control_characters_do_not_reach_the_service() {
        assert_eq!(condense("cari\u{0}bisnis\u{7}di\nLampung"), "cari bisnis di Lampung");
    }

    #[test]
    fn the_same_sentence_in_other_capitals_and_punctuation_is_one_key() {
        assert_eq!(normalize("Kabari saya, kalau ada GEMPA!"), normalize("kabari saya kalau ada gempa"));
        assert_ne!(normalize("kabari saya"), normalize("kabari kamu"));
    }
}
