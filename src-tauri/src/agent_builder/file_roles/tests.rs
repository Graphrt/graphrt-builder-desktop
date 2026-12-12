use super::*;

fn one(description: &str, path: &str) -> FileRoleSuggestion {
    suggest(description, &[path.to_owned()]).remove(0)
}

#[test]
fn a_spreadsheet_with_a_report_job_is_an_example() {
    let result = one("Summarize last month's transactions into a monthly report", "/home/a/transactions.csv");
    assert_eq!(result.role, Some(FileRole::Example));
    assert_eq!(result.reason, RoleReason::JobSaysExample);
}

#[test]
fn a_spreadsheet_with_no_cue_is_the_usual_example() {
    let result = one("Make something from this", "/home/a/data.xlsx");
    assert_eq!((result.role, result.reason), (Some(FileRole::Example), RoleReason::UsualExample));
}

#[test]
fn a_price_list_for_a_customer_chatbot_is_knowledge() {
    let result = one("Balas pertanyaan pelanggan di WhatsApp tentang harga", "/home/a/Daftar Harga.xlsx");
    assert_eq!((result.role, result.reason), (Some(FileRole::Knowledge), RoleReason::JobSaysKnowledge));
    assert_eq!(result.allowed, vec![FileRole::Knowledge, FileRole::Example, FileRole::Expected]);
}

#[test]
fn a_price_list_with_a_job_that_says_nothing_is_asked_about() {
    let result = one("Do something with my files", "/home/a/pricelist.xlsx");
    assert_eq!((result.role, result.reason), (None, RoleReason::NameSaysKnowledge));
}

#[test]
fn a_spreadsheet_for_a_job_that_both_reports_and_answers_is_asked_about() {
    let result = one("Make a monthly report and answer customer questions", "/home/a/sales.xlsx");
    assert_eq!((result.role, result.reason), (None, RoleReason::Conflicting));
}

#[test]
fn a_cv_for_a_job_that_writes_in_its_style_is_background() {
    let result = one("Write cover letters like my CV", "/home/a/my-cv.pdf");
    assert_eq!((result.role, result.reason), (Some(FileRole::Context), RoleReason::JobSaysContext));
}

#[test]
fn a_cv_is_background_by_its_name_alone() {
    let result = one("Write a short bio for the event page", "/home/a/Bima_CV.docx");
    assert_eq!((result.role, result.reason), (Some(FileRole::Context), RoleReason::NameSaysContext));
}

#[test]
fn csv_in_a_name_is_not_a_cv() {
    assert!(!name_says("/home/a/csv-export.pdf", CONTEXT_NAMES));
    assert!(name_says("/home/a/cv.pdf", CONTEXT_NAMES));
}

#[test]
fn a_policy_pdf_for_a_support_job_is_knowledge() {
    let result = one("Answer customer questions about our refund policy", "/home/a/refunds.pdf");
    assert_eq!(result.role, Some(FileRole::Knowledge));
}

#[test]
fn a_document_the_job_does_not_explain_is_asked_about() {
    let result = one("Help me with my work", "/home/a/notes.txt");
    assert_eq!((result.role, result.reason), (None, RoleReason::Unclear));
    assert_eq!(result.allowed, vec![FileRole::Context, FileRole::Knowledge, FileRole::Expected]);
}

#[test]
fn a_proposal_template_for_a_job_that_also_answers_questions_is_asked_about() {
    let result = one("Answer client questions and draft a proposal", "/home/a/proposal-template.docx");
    assert_eq!((result.role, result.reason), (None, RoleReason::Conflicting));
}

#[test]
fn a_parquet_file_can_only_be_an_example() {
    let result = one("Answer questions about it", "/home/a/events.parquet");
    assert_eq!((result.role, result.reason), (Some(FileRole::Example), RoleReason::OnlyRole));
}

#[test]
fn the_old_spreadsheet_types_are_never_knowledge_the_index_cannot_read() {
    assert_eq!(allowed_roles("/a/b.xls"), vec![FileRole::Example]);
    assert_eq!(allowed_roles("/a/b.xlsm"), vec![FileRole::Example]);
}

#[test]
fn an_unknown_type_has_no_role() {
    assert!(allowed_roles("/a/b.exe").is_empty());
    assert_eq!(one("anything", "/a/b.exe").role, None);
}

#[test]
fn the_chosen_roles_must_fit_the_types() {
    let pdf = vec!["/a/policy.pdf".to_owned()];
    let sheet = vec!["/a/sales.xlsx".to_owned()];
    assert!(check_chosen(&ChosenFiles { example: &sheet, context: &[], knowledge: &pdf, expected: &[] }).is_ok());
    let error = check_chosen(&ChosenFiles { example: &pdf, context: &[], knowledge: &[], expected: &[] }).unwrap_err();
    assert!(error.to_string().contains("policy.pdf"), "{error}");
    let error =
        check_chosen(&ChosenFiles { example: &[], context: &sheet, knowledge: &[], expected: &[] }).unwrap_err();
    assert!(error.to_string().contains("sales.xlsx"), "{error}");
}

#[test]
fn a_file_with_two_roles_and_too_many_background_files_are_refused() {
    let pdf = vec!["/a/policy.pdf".to_owned()];
    let twice = check_chosen(&ChosenFiles { example: &[], context: &pdf, knowledge: &pdf, expected: &[] }).unwrap_err();
    assert!(twice.to_string().contains("two uses"), "{twice}");
    let many: Vec<String> = (0..7).map(|index| format!("/a/note{index}.txt")).collect();
    assert!(check_chosen(&ChosenFiles { example: &[], context: &many, knowledge: &[], expected: &[] }).is_err());
}

#[test]
fn a_file_named_like_a_result_is_the_result_the_person_wants() {
    for path in ["/a/expected.csv", "/a/hasil-oktober.xlsx", "/a/report-final.docx"] {
        let result = suggest_one("monthly report from the sales", path);
        assert_eq!((result.role, result.reason), (Some(FileRole::Expected), RoleReason::NameSaysExpected), "{path}");
    }
}

#[test]
fn a_result_is_never_the_usual_role_and_json_has_no_other() {
    let sheet = suggest_one("monthly report", "/a/sales.xlsx");
    assert_eq!(sheet.role, Some(FileRole::Example));
    assert!(sheet.allowed.contains(&FileRole::Expected));
    // Item 378: a JSON, a web page or a SQL schema is background too (the round could not attach them).
    assert_eq!(allowed_roles("/a/report.json"), vec![FileRole::Context, FileRole::Knowledge, FileRole::Expected]);
    assert_eq!(allowed_roles("/a/page.html"), vec![FileRole::Context, FileRole::Knowledge]);
    assert_eq!(allowed_roles("/a/schema.sql"), vec![FileRole::Context]);
    assert_eq!(suggest_one("write from this schema", "/a/schema.sql").role, Some(FileRole::Context));
    assert!(!allowed_roles("/a/old.xls").contains(&FileRole::Expected));
    let chosen = ["/a/sales.xlsx".to_owned()];
    assert!(check_chosen(&ChosenFiles { expected: &chosen, ..ChosenFiles::default() }).is_ok());
    let twice = check_chosen(&ChosenFiles { example: &chosen, expected: &chosen, ..ChosenFiles::default() });
    assert!(twice.is_err(), "one file, one use");
}
