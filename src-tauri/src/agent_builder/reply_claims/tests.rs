use super::*;
use crate::agent_builder::language::Language::{English, Indonesian};
use crate::flow::summarize_flow;

const WITH_APPROVAL: &str = include_str!("../../../fixtures/flows/approval_loop.yaml");
const WITHOUT_APPROVAL: &str = include_str!("../../../fixtures/flows/simple_answer.yaml");

fn facts(before: &str, after: &str, instruction: &str) -> ChangeFacts {
    ChangeFacts::of_change(
        &summarize_flow(before).unwrap(),
        &summarize_flow(after).unwrap(),
        before,
        after,
        instruction,
    )
}

#[test]
fn a_build_that_says_to_approve_first_but_has_no_approval_step_says_so() {
    let facts = ChangeFacts::of_build(&summarize_flow(WITHOUT_APPROVAL).unwrap());
    let said = "Agent ini membuat ringkasan. Hasilnya untuk Anda lihat dan setujui dulu sebelum apa pun dikirim.\nQuestions:\n- Kirim lewat apa?";
    let reply = explanation_matching(said, &facts, Indonesian);
    assert!(!reply.contains("setujui dulu"), "{reply}");
    assert!(reply.contains("Agent ini belum punya langkah persetujuan."), "{reply}");
    assert!(reply.contains("Agent ini membuat ringkasan."), "{reply}");
    assert!(reply.ends_with("Questions:\n- Kirim lewat apa?"), "the questions stay last: {reply}");
}

#[test]
fn a_reply_that_matches_the_document_is_left_alone() {
    let build = ChangeFacts::of_build(&summarize_flow(WITH_APPROVAL).unwrap());
    let said = "It asks for your approval before each message.";
    assert_eq!(explanation_matching(said, &build, English), said);
    let none = ChangeFacts::of_build(&summarize_flow(WITHOUT_APPROVAL).unwrap());
    let no_approval = "This agent has no approval step. It answers once.";
    assert_eq!(explanation_matching(no_approval, &none, English), no_approval);
}

#[test]
fn removing_an_approval_that_is_still_there_is_not_claimed() {
    let facts = facts(WITH_APPROVAL, WITH_APPROVAL, "write the texts in English");
    let said = "I removed the approval step. The texts are in English.";
    let reply = explanation_matching(said, &facts, English);
    assert!(!reply.contains("removed the approval"), "{reply}");
    assert!(reply.contains("The approval step was not removed; it is still there."), "{reply}");
    assert!(reply.contains("The texts are in English."), "{reply}");
}

#[test]
fn a_removed_approval_may_be_said_and_an_added_one_too() {
    let removed = facts(WITH_APPROVAL, WITHOUT_APPROVAL, "no need to ask me");
    let said = "I removed the approval step.";
    assert_eq!(explanation_matching(said, &removed, English), said);
    let added = facts(WITHOUT_APPROVAL, WITH_APPROVAL, "ask me before sending");
    let said = "I added an approval step.";
    assert_eq!(explanation_matching(said, &added, English), said);
}

#[test]
fn an_approval_added_twice_over_is_not_claimed_when_it_was_already_there() {
    let facts = facts(WITH_APPROVAL, WITH_APPROVAL, "make the offer shorter");
    let reply = explanation_matching("I added an approval step.", &facts, English);
    assert_eq!(reply, "The approval step was already there; none was added.");
}

#[test]
fn a_name_asked_to_add_that_is_not_in_the_document_is_said_plainly() {
    let doc = WITH_APPROVAL;
    let facts = facts(doc, doc, "Add Vietnam to the countries and move the schedule to 9 in the morning.");
    assert_eq!(facts.missing_names, vec!["Vietnam".to_owned()]);
    let said = "I also kept the existing source files as requested. Vietnam is added to the countries.";
    let reply = explanation_matching(said, &facts, English);
    assert!(!reply.contains("Vietnam is added"), "{reply}");
    assert!(reply.contains("I also kept the existing source files as requested."), "{reply}");
    assert!(reply.contains("I could not add Vietnam"), "{reply}");
}

#[test]
fn a_name_that_reached_the_document_is_not_missing() {
    let after = WITH_APPROVAL.replace("Find cafes on Google Maps", "Find cafes in Vietnam");
    assert!(facts(WITH_APPROVAL, &after, "Add Vietnam to the countries").missing_names.is_empty());
    // Already there before the change: nothing to add.
    assert!(facts(&after, &after, "Add Vietnam").missing_names.is_empty());
}

#[test]
fn only_capitalised_names_after_add_are_expected_in_the_document() {
    let names = |text: &str| requested_names(text);
    assert_eq!(names("Add Vietnam to the countries"), ["Vietnam"]);
    assert_eq!(names("tolong tambahkan Thailand dan Vietnam ke daftar negara"), ["Thailand", "Vietnam"]);
    assert_eq!(names("add the phone number to the result"), Vec::<String>::new());
    assert_eq!(names("Add a column, Region, to the table"), ["Region"]);
    assert_eq!(names("write it in English"), Vec::<String>::new());
}

#[test]
fn removed_or_added_steps_are_claimed_only_when_there_were_some() {
    let same = facts(WITH_APPROVAL, WITH_APPROVAL, "make it shorter");
    let reply = explanation_matching("I removed a step. I made the offer shorter.", &same, English);
    assert!(reply.contains("No step was removed.") && reply.contains("I made the offer shorter."), "{reply}");
    assert!(!reply.contains("I removed a step"), "{reply}");
    let trimmed = facts(WITH_APPROVAL, WITHOUT_APPROVAL, "drop the cafes");
    let said = "I removed a step.";
    assert_eq!(explanation_matching(said, &trimmed, English), said);
}

fn file(path: &str, change: crate::projects::built::FileChange) -> crate::projects::built::ChangedFile {
    crate::projects::built::ChangedFile { path: path.to_owned(), change }
}

fn with_files(files: Option<Vec<crate::projects::built::ChangedFile>>) -> ChangeFacts {
    let base = facts(WITHOUT_APPROVAL, WITHOUT_APPROVAL, "x");
    base.with_files(files.as_deref())
}

#[test]
fn a_sentence_that_names_a_file_the_change_did_not_touch_is_replaced_by_the_files_that_changed() {
    use crate::projects::built::FileChange::Changed;
    let facts = with_files(Some(vec![file("rules/write-system.md", Changed)]));
    let reply = "I rewrote the query in metrics/by_country.sql. The tone is shorter now.";
    let out = explanation_matching(reply, &facts, Language::English);
    assert!(!out.contains("metrics/by_country.sql"), "{out}");
    assert!(out.contains("The tone is shorter now."));
    assert!(out.contains("Files changed: rules/write-system.md (changed)."), "{out}");
    // A sentence that names the file that did change is kept.
    let kept = explanation_matching("I updated rules/write-system.md.", &facts, Language::English);
    assert_eq!(kept, "I updated rules/write-system.md.");
}

#[test]
fn a_sentence_that_says_a_file_changed_when_no_file_did_is_replaced() {
    let facts = with_files(Some(Vec::new()));
    let out = explanation_matching("I updated the file with the rules. Anything else?", &facts, Language::English);
    assert!(!out.contains("updated the file"), "{out}");
    assert!(out.contains("No file was changed."), "{out}");
    let id = explanation_matching("Saya mengubah berkas aturan.", &facts, Language::Indonesian);
    assert_eq!(id, "Tidak ada berkas yang diubah.");
    // A vague sentence is kept when some file did change.
    let some = with_files(Some(vec![file("metrics/a.sql", crate::projects::built::FileChange::Changed)]));
    assert_eq!(explanation_matching("I updated the files.", &some, Language::English), "I updated the files.");
}

#[test]
fn an_agent_that_is_one_document_has_no_file_claims_to_check() {
    let facts = with_files(None);
    let reply = "I updated metrics/a.sql and the file with the rules.";
    assert_eq!(explanation_matching(reply, &facts, Language::English), reply);
}

/// Facts of a change between two report documents (their summaries are of a plain fixture: the
/// summary only counts steps and approvals).
fn sql_facts(before: &str, after: &str, instruction: &str) -> ChangeFacts {
    let summary = summarize_flow(WITHOUT_APPROVAL).unwrap();
    ChangeFacts::of_change(&summary, &summary, before, after, instruction)
}

const REPORT_SQL: &str = "graph:\n  nodes:\n    - id: n\n      type: duckdb.query\n      sql: SELECT Country, sum(GMV) AS gmv FROM raw GROUP BY Country\n    - id: w\n      type: llm\n      prompt_template:\n        - { role: system, text: Write the report. }\n";

#[test]
fn a_name_asked_for_when_nothing_limits_the_list_is_said_to_be_counted_already() {
    let facts = sql_facts(REPORT_SQL, REPORT_SQL, "Add Vietnam to the countries");
    assert_eq!(facts.missing_names, ["Vietnam"]);
    let reply = explanation_matching("I could not add Vietnam. Done.", &facts, English);
    assert!(reply.contains("I changed nothing for Vietnam: no filter limits the list"), "{reply}");
    assert!(!reply.contains("the steps do not mention it"), "{reply}");
    let id = explanation_matching("Selesai.", &facts, Indonesian);
    assert!(id.contains("tidak ada filter yang membatasi daftarnya"), "{id}");
}

#[test]
fn a_name_asked_for_when_the_sql_lists_countries_still_asks_the_steps() {
    let listed = REPORT_SQL.replace("GROUP BY Country", "WHERE Country IN ('ID', 'PH') GROUP BY Country");
    let facts = sql_facts(&listed, &listed, "Add Vietnam to the countries");
    let reply = explanation_matching("Done.", &facts, English);
    assert!(reply.contains("the steps do not mention it"), "{reply}");
    assert!(!super::super::filter_change::limits_nothing(&listed));
    let mapped = REPORT_SQL.replace("sum(GMV)", "CASE WHEN Country = 'ID' THEN 1 END");
    assert!(!super::super::filter_change::limits_nothing(&mapped));
}

#[test]
fn something_asked_and_not_made_is_told_apart_from_what_was_done() {
    let unchanged = sql_facts(
        REPORT_SQL,
        REPORT_SQL,
        "Ask me to approve the text before anything is saved, and write it with no semicolons",
    );
    let said = "Agent requirements updated: other = ask for approval before anything is saved.";
    let reply = explanation_matching(said, &unchanged, English);
    assert!(reply.contains("I only noted the approval as a requirement and made no approval step"), "{reply}");
    assert!(reply.contains("I only noted the rule against semicolons"), "{reply}");
    // A reply about a change that really was made says nothing more.
    let made = facts(WITHOUT_APPROVAL, WITH_APPROVAL, "ask me to approve the text first");
    assert!(made.unmet.is_empty());
    assert_eq!(explanation_matching("I added an approval step.", &made, English), "I added an approval step.");
}

const READS_WHOLE: &str = "graph:\n  nodes:\n    - id: write\n      type: llm\n      prompt_template:\n        - { role: user, text: \"Digest: {{#read_summary.data#}} Names: {{#read_summary.data#}}\" }\n";
const READS_DIGEST: &str = "graph:\n  nodes:\n    - id: write\n      type: llm\n      prompt_template:\n        - { role: user, text: \"Digest: {{#read_summary.data.digest#}} Names: {{#read_summary.data.names#}}\" }\n";

fn build_facts(document: &str) -> ChangeFacts {
    ChangeFacts::of_build(&summarize_flow(WITHOUT_APPROVAL).unwrap()).with_document(document)
}

#[test]
fn a_reply_that_says_the_prompt_reads_a_field_the_document_does_not_read_says_so() {
    let said = "I fixed the prompt so the user message now reads `read_summary.data.digest` and `.names`. The report keeps its steps.";

    let wrong = explanation_matching(said, &build_facts(READS_WHOLE), English);
    let right = explanation_matching(said, &build_facts(READS_DIGEST), English);

    assert!(!wrong.contains("now reads"), "{wrong}");
    assert!(wrong.contains("`read_summary.data.digest`") && wrong.contains("were not changed"), "{wrong}");
    assert!(wrong.contains("The report keeps its steps."), "{wrong}");
    assert_eq!(right, said);
}

#[test]
fn a_reference_in_a_selector_list_or_a_file_name_is_not_a_missing_reference() {
    let selector = "graph:\n  nodes:\n    - id: write\n      type: llm\n      grounding:\n        facts:\n          - - read_summary\n            - data\n            - facts\n";
    let said = "The check reads `read_summary.data.facts`. I wrote `metrics/numbers.sql` and `numbers.sql`.";
    assert_eq!(explanation_matching(said, &build_facts(selector), English), said);
    // Without the document nothing is judged.
    let without = ChangeFacts::of_build(&summarize_flow(WITHOUT_APPROVAL).unwrap());
    assert_eq!(explanation_matching(said, &without, English), said);
}

#[test]
fn the_note_is_in_the_language_of_the_job() {
    let said = "Pesan pengguna sekarang membaca `read_summary.data.digest`.";
    let reply = explanation_matching(said, &build_facts(READS_WHOLE), Indonesian);
    assert!(reply.contains("belum diubah"), "{reply}");
    assert!(!reply.contains("sekarang membaca"), "{reply}");
}

// ---------------------------------------------------------------------------------------
// Sentences that say the agent sends through a channel (item 378, reruns 9 and 10)
// ---------------------------------------------------------------------------------------

fn channels() -> Vec<crate::agent_builder::channels::Channel> {
    let catalog = crate::plugins::tests::mail_and_chat_catalog();
    let operations = crate::plugins::operations::operations_of(&[], Some(&catalog));
    crate::agent_builder::channels::channels_of(&operations, Some(&catalog))
}

const UC08_R10_TURN3: &str = include_str!("../brief_check/fixtures/item378-rerun10-uc08-flow.yaml");
const UC03_R10: &str = include_str!("../brief_check/fixtures/item378-rerun10-uc03-flow.yaml");

/// The facts of a change whose new document is `after`.
fn channel_facts(after: &str) -> ChangeFacts {
    // The approvals are the document's own (the documents of the rounds hold steps the test catalog does not know).
    let approvals: BTreeSet<String> = ["review_output".to_owned()].into();
    ChangeFacts { approvals_after: approvals, steps_added: 1, is_change: true, ..ChangeFacts::default() }
        .with_document(after)
        .with_channels(channels())
}

#[test]
fn uc08_says_it_emails_the_participants_and_the_document_has_no_email_step() {
    // The reply of uc08 rerun 10, turn 4, word for word.
    let said = "Saya telah memperbarui agent agar menghasilkan dua file dan menambahkan langkah peninjauan serta persetujuan (`human-input`) sebelum dikirimkan ke peserta melalui email. Syarat agent diperbarui: Menambahkan pembuatan tabel tugas dalam format Excel (`excel-csv`), serta langkah tinjauan dan persetujuan (`human-input`) sebelum dikirim ke peserta via email (`email`)..";
    let reply = explanation_matching(said, &channel_facts(UC08_R10_TURN3), Indonesian);
    assert!(!reply.to_lowercase().contains("via email"), "{reply}");
    assert!(reply.contains("Belum ada langkah di agent ini yang mengirim lewat Email."), "{reply}");
    assert!(!reply.contains("melalui email"), "both sentences say it: {reply}");
    assert_eq!(reply.matches("Belum ada langkah").count(), 1, "said once: {reply}");
}

#[test]
fn a_document_that_sends_through_the_channel_backs_the_sentence() {
    let said = "Setelah disetujui, laporan dikirim ke Slack lewat langkah kirim_slack dan dikirim ke email Anda.";
    assert_eq!(explanation_matching(said, &channel_facts(UC03_R10), Indonesian), said);
    // Gmail is a channel of "email": a step of its plugin backs a sentence that says email.
    let gmail = "graph:\n  nodes:\n    - { id: start, type: start }\n    - { id: mail, type: gmail-api.send_message }\n  edges: []\n";
    let said = "The report is sent to your email after you approve it.";
    assert_eq!(explanation_matching(said, &channel_facts(gmail), English), said);
}

#[test]
fn sentences_that_are_not_a_claim_to_send_pass() {
    let facts = channel_facts(UC08_R10_TURN3);
    for said in [
        "Data pribadi tidak dikirim ke AI.",
        "Agent membaca email masuk dari kotak surat Anda.",
        "Saya menyiapkan draf email ke pemasok untuk Anda lihat dulu.",
        "Jam kirim ada di file pengaturan.",
        "Agent belum mengirim apa pun ke email.",
        "Saya akan mengirim ke Slack setelah Anda memilih akunnya.",
        "Apakah laporan dikirim ke email Anda?",
        "The agent does not send anything to Slack.",
        "Once you pick an account, it sends to email.",
    ] {
        assert_eq!(explanation_matching(said, &facts, Indonesian), said, "{said}");
    }
}

#[test]
fn the_questions_of_the_reply_and_a_build_are_left_alone() {
    let said = "Saya menambahkan langkah.\nQuestions:\n- Dikirim ke email dari akun mana, Gmail atau SMTP?";
    assert_eq!(explanation_matching(said, &channel_facts(UC08_R10_TURN3), Indonesian), said);
    // A build's reply tells what the agent will do once the person has chosen: not checked.
    let build = ChangeFacts::default().with_document(UC08_R10_TURN3).with_channels(channels());
    let said = "Hasilnya dikirim ke peserta melalui email.";
    assert_eq!(explanation_matching(said, &build, Indonesian), said);
}
