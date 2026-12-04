use super::*;

fn candidate(name: &str, display: &str, description: &str, steps: &[(&str, &str)], _installed: bool) -> Candidate {
    Candidate {
        name: name.into(),
        display_name: (!display.is_empty()).then(|| display.into()),
        description: description.into(),
        steps: steps.iter().map(|(kind, title)| ((*kind).into(), (*title).into())).collect(),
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
