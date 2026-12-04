use super::*;

fn candidate(name: &str, display: &str, description: &str, steps: &[(&str, &str)], installed: bool) -> Candidate {
    Candidate {
        name: name.into(),
        display_name: (!display.is_empty()).then(|| display.into()),
        description: description.into(),
        steps: steps.iter().map(|(kind, title)| ((*kind).into(), (*title).into())).collect(),
        installed,
    }
}

fn plugins() -> Vec<Candidate> {
    vec![
        candidate(
            "google-maps-scraper",
            "Google Maps Scraper",
            "Find businesses on Google Maps and read their name, address, phone number and rating.",
            &[
                ("google-maps-scraper.search_places", "Search places"),
                ("google-maps-scraper.place_details", "Place details"),
            ],
            true,
        ),
        candidate(
            "whatsapp-browser",
            "WhatsApp in the browser",
            "Send WhatsApp messages from WhatsApp Web.",
            &[("whatsapp-browser.send_message", "Send message")],
            false,
        ),
        candidate(
            "wikipedia",
            "Wikipedia",
            "Read Wikipedia articles.",
            &[("wikipedia.search", "Search articles")],
            false,
        ),
        candidate(
            "google-sheets",
            "Google Sheets",
            "Read and write spreadsheet rows.",
            &[("google-sheets.read", "Read rows")],
            false,
        ),
    ]
}

#[test]
fn a_maps_job_picks_the_installed_plugin_on_the_first_try() {
    let note = note_for("Find businesses on Google Maps in Bandar Lampung", &plugins()).expect("a note");

    assert!(note.contains("`google-maps-scraper` (Google Maps Scraper), installed"), "{note}");
    assert!(note.contains("`google-maps-scraper.search_places`"), "{note}");
    assert!(!note.contains("wikipedia") && !note.contains("google-sheets"), "{note}");
}

#[test]
fn the_owners_indonesian_request_that_never_says_maps_still_finds_the_scraper() {
    let job =
        "tiap jam 10 pagi scrape 10 bisnis di Bandar Lampung, bikin sapaan soft dan warm, kirim lewat WhatsApp browser";

    let note = note_for(job, &plugins()).expect("a note");

    let scraper = note.find("google-maps-scraper").expect("the scraper is named");
    let whatsapp = note.find("whatsapp-browser").expect("the WhatsApp plugin is named");
    assert!(scraper < whatsapp, "the installed plugin comes first: {note}");
    assert!(
        note.contains("whatsapp-browser, not installed yet") || note.contains("not installed yet: steps"),
        "{note}"
    );
}

#[test]
fn the_note_forbids_invented_addresses_and_asks_about_the_source() {
    let note = note_for("Find businesses on Google Maps", &plugins()).expect("a note");

    assert!(note.contains("Never write a host, IP number or URL the person did not give you"), "{note}");
    assert!(note.contains("ask which under Questions"), "{note}");
    assert!(note.contains("in place of an `http-request`"), "{note}");
}

#[test]
fn a_job_no_plugin_fits_gets_no_note() {
    assert_eq!(note_for("Write a polite reply to a customer complaint", &plugins()), None);
    assert_eq!(note_for("", &plugins()), None);
}

#[test]
fn word_forms_and_indonesian_words_match() {
    assert!(same_word("scrape", "scraper") && same_word("scraping", "scrape") && same_word("maps", "map"));
    assert!(!same_word("plan", "planet") && !same_word("mail", "mailchimp"));
    assert_eq!(meaningful_words("Cari bisnis, cari usaha"), vec!["search", "business"]);
}

#[test]
fn the_ranked_names_are_the_matches_best_first_and_at_most_the_limit() {
    let job = "Find businesses on Google Maps and send WhatsApp messages";
    assert_eq!(ranked_candidates(job, &plugins(), 8), ["google-maps-scraper", "whatsapp-browser"]);
    assert_eq!(ranked_candidates(job, &plugins(), 1), ["google-maps-scraper"]);
    assert!(ranked_candidates("tell me a joke", &plugins(), 8).is_empty());
}
