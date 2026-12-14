use super::*;
use crate::agent_builder::language::Language::{English, Indonesian};

const APPROVAL: &str = "Make it run on the 2nd working day of each month at 8 in the morning, and ask me to approve the text before anything is saved or emailed to the CRM lead.";
const STYLE: &str = "Write it in English, no semicolons, and every number has to come from the data. Show me which checks you do before the text is written.";

fn flow(extra: &str) -> String {
    format!(
        "graph:\n  nodes:\n    - id: write\n      type: llm\n      prompt_template:\n        - {{ role: system, text: Write the report. }}\n{extra}    - id: deck\n      type: pptx-template.fill\n"
    )
}

const APPROVAL_STEP: &str = "    - id: approve\n      type: human-input\n      prompt: Approve the text\n";
const FORBID: &str =
    "      revise: { max_rounds: 2, checks: { forbid: [{ name: semicolon, text: \";\", message: m }] } }\n";

#[test]
fn the_retest_messages_ask_for_what_the_document_lacked() {
    assert_eq!(of_change(APPROVAL, &flow("")), [Unmet::Approval]);
    assert_eq!(of_change(STYLE, &flow("")), [Unmet::NoSemicolons]);
}

#[test]
fn a_document_that_does_it_is_not_asked_again() {
    assert_eq!(of_change(APPROVAL, &flow(APPROVAL_STEP)), []);
    assert_eq!(of_change(STYLE, &flow(FORBID)), []);
    let in_the_instruction = flow("").replace("Write the report.", "Write the report. Use no semicolons.");
    assert_eq!(of_change(STYLE, &in_the_instruction), []);
}

#[test]
fn removing_an_approval_or_saying_nothing_of_either_asks_for_nothing() {
    assert_eq!(of_change("remove the approval step", &flow("")), []);
    assert_eq!(of_change("jangan minta persetujuan lagi", &flow("")), []);
    assert_eq!(of_change("Add Vietnam to the countries", &flow("")), []);
    assert_eq!(of_change("semicolons are fine", &flow("")), []);
    assert_eq!(of_change(APPROVAL, "not a document"), []);
}

#[test]
fn indonesian_messages_are_read_too() {
    let approval = "Minta saya setujui teksnya dulu sebelum dikirim ke tim";
    assert_eq!(of_change(approval, &flow("")), [Unmet::Approval]);
    let style = "Narasinya tanpa titik koma ya";
    assert_eq!(of_change(style, &flow("")), [Unmet::NoSemicolons]);
}

#[test]
fn the_request_names_the_step_and_the_check_and_the_sentences_say_noted_not_made() {
    let asked = request(&[Unmet::Approval, Unmet::NoSemicolons]);
    assert!(
        asked.contains("`human-input`") && asked.contains("`forbid`".trim_matches('`')) || asked.contains("forbid"),
        "{asked}"
    );
    assert!(asked.ends_with("Answer with the whole workflow document again."), "{asked}");
    assert!(sentence(Unmet::Approval, English).contains("only noted the approval"));
    assert!(sentence(Unmet::NoSemicolons, Indonesian).contains("hanya saya catat"));
}

/// The owner's messages to the builder of the outreach agent (2026-12-09), as typed.
const LINK_AND_EMAIL: &str = "pesan nya harus warm dan profesional dong, saya mau kirim file juga untuk promo nya selalu kasih link website https://catalystlabs.id dan email partnership@catalystlabs.id";
const SENDER: &str = "Nama saya Bima, harus warm dan menawarkan solusi ya. Jadi better kayak tanya apakah ada proses yang berat dan impact nya besar, biar langsung ada open diskusi";
const TWO_INPUTS: &str = "file sama gambar kan beda, ini bikin 2 input aja seharusnya";
const STILL_NO_INPUT: &str = "masih belum ada nih input gambar nya";

const OWNER_DRAFT: &str = include_str!("../../exact_work/fixtures/maps_whatsapp_before.yaml");

#[test]
fn the_values_a_message_gives_are_read_as_written() {
    assert_eq!(given_values(LINK_AND_EMAIL), ["https://catalystlabs.id", "partnership@catalystlabs.id"]);
    assert_eq!(given_values(SENDER), ["Bima"]);
    assert_eq!(given_values("My name is Ana. Link: https://shop.test/promo."), ["Ana", "https://shop.test/promo"]);
    assert!(given_values("hapus link https://catalystlabs.id dari pesannya").is_empty());
    assert!(given_values("pesannya lebih singkat ya").is_empty());
}

#[test]
fn a_name_the_person_gives_that_the_document_does_not_hold_is_asked_for_again() {
    // The pasted document has the link and the address, and nowhere the sender's name.
    // (the same message also asks to send a file, which no step of the pasted document does)
    assert_eq!(of_change_from(LINK_AND_EMAIL, Some(OWNER_DRAFT), OWNER_DRAFT), [Unmet::SendFile]);
    assert_eq!(of_change_from(SENDER, Some(OWNER_DRAFT), OWNER_DRAFT), [Unmet::GivenValue]);
    let with_the_name = OWNER_DRAFT.replace("Kamu menulis pesan", "Pengirimnya Bima. Kamu menulis pesan");
    assert_eq!(of_change_from(SENDER, Some(OWNER_DRAFT), &with_the_name), []);
    assert!(request(&[Unmet::GivenValue]).contains("word for word, into the prompt of the step that"));
    assert!(sentence(Unmet::GivenValue, Indonesian).contains("belum saya tulis ke langkah yang menulis"));
}

#[test]
fn an_input_asked_for_while_the_inputs_stay_the_same_is_asked_for_again() {
    for message in [TWO_INPUTS, STILL_NO_INPUT, "Add an input for the promo picture"] {
        assert_eq!(of_change_from(message, Some(OWNER_DRAFT), OWNER_DRAFT), [Unmet::NewInput], "{message}");
    }
    // The inputs changed: whatever was made of the message, the form is not the one before.
    let with_another = OWNER_DRAFT.replace("variable: promo_image", "variable: promo_picture");
    assert_eq!(of_change_from(TWO_INPUTS, Some(OWNER_DRAFT), &with_another), []);
    assert_eq!(of_change_from("hapus input gambar", Some(OWNER_DRAFT), OWNER_DRAFT), []);
    // Without a document before (a new agent) there is nothing to compare.
    assert_eq!(of_change_from(TWO_INPUTS, None, OWNER_DRAFT), []);
    assert!(request(&[Unmet::NewInput]).contains("Never say an input was added or split"));
    assert_eq!(
        sentence(Unmet::NewInput, English),
        "The inputs of the run form are the same as before: I did not add a new one."
    );
}

/// gpt-5.4-mini answered this with an `agent` step that read the promo files; nothing sent them.
#[test]
fn a_file_asked_to_be_sent_needs_a_step_that_sends_files() {
    let asked = "saya mau kirim file juga untuk promo nya, dan gambar promo juga";
    assert!(of_change_from(asked, None, OWNER_DRAFT).contains(&Unmet::SendFile));
    assert!(of_change_from("Also send the brochure as a PDF", None, OWNER_DRAFT).contains(&Unmet::SendFile));
    let sends = OWNER_DRAFT.replace("type: whatsapp-web.send_message", "type: whatsapp-web.send_file");
    assert!(!of_change_from(asked, None, &sends).contains(&Unmet::SendFile));
    // Reading a file, or sending a message, is not sending a file; nor is a message that sends none.
    assert!(!of_change_from("jangan kirim file apa pun", None, OWNER_DRAFT).contains(&Unmet::SendFile));
    assert!(!of_change_from("kirim pesannya lebih singkat", None, OWNER_DRAFT).contains(&Unmet::SendFile));
    assert!(request(&[Unmet::SendFile]).contains("a model step that reads a file does not send it"));
    assert!(sentence(Unmet::SendFile, Indonesian).contains("belum ada langkah pengirim file"));
}

const WITH_LINK: &str = "graph:\n  nodes:\n    - id: write\n      type: llm\n      prompt_template:\n        - { role: system, text: \"Selalu sertakan https://catalystlabs.id dan email partnership@catalystlabs.id.\" }\n    - id: fetch\n      type: http-request\n      url: https://api.example.test/v1\n";

/// A change that split the writing step in two lost what the person asked for two messages before.
#[test]
fn a_link_and_an_address_the_prompts_held_stay_through_a_change_that_did_not_ask_them_gone() {
    let rewritten = WITH_LINK.replace(
        "Selalu sertakan https://catalystlabs.id dan email partnership@catalystlabs.id.",
        "Tulis pesan hangat.",
    );
    let asked = "harus analisa dulu dari sisi bisnisnya";
    assert_eq!(values_lost(asked, WITH_LINK, &rewritten), ["https://catalystlabs.id", "partnership@catalystlabs.id"]);
    assert_eq!(of_change_from(asked, Some(WITH_LINK), &rewritten), [Unmet::LostValue]);
    assert!(request(&[Unmet::LostValue]).contains("write each of them back, word for word"));
    assert!(sentence(Unmet::LostValue, Indonesian).contains("hilang dalam perubahan ini"));
    assert!(sentence(Unmet::LostValue, English).contains("is gone after this change"));

    // Kept, moved to another step, or asked to go: nothing is held against the change.
    assert_eq!(of_change_from(asked, Some(WITH_LINK), WITH_LINK), []);
    let moved = rewritten.replace(
        "type: http-request",
        "type: llm\n      instruction: \"Akhiri dengan https://catalystlabs.id dan partnership@catalystlabs.id\"",
    );
    assert_eq!(values_lost(asked, WITH_LINK, &moved), Vec::<String>::new());
    assert_eq!(values_lost("hapus link dan emailnya", WITH_LINK, &rewritten), Vec::<String>::new());
    // An address a request step calls is not a value of the text.
    let other_api = WITH_LINK.replace("https://api.example.test/v1", "https://api.other.test/v2");
    assert_eq!(values_lost(asked, WITH_LINK, &other_api), Vec::<String>::new());
}

#[test]
fn the_time_of_a_send_is_not_a_request_to_send_a_file() {
    // Item 378, uc10 rerun 7 and 9, turn 5: the message names the send time and a settings file, and asks no file sent.
    let message = "Jumlah pesan ulang = 2 kali stok minimum dikurangi stok sekarang. Taruh aturan itu dan jam kirim di file pengaturan supaya saya bisa ubah sendiri.";
    assert!(!of_change_from(message, None, OWNER_DRAFT).contains(&Unmet::SendFile));
    assert!(!of_change_from("Put the send time in the settings file", None, OWNER_DRAFT).contains(&Unmet::SendFile));
    // A request to send a file still is one, also next to a time.
    assert!(of_change_from("Pada jam 7 kirim file stok juga", None, OWNER_DRAFT).contains(&Unmet::SendFile));
}
