use super::*;

const CV: &str = "Bima Pangestu\nSenior engineer. Email: bima.p@example.org, phone +62 812-3456-7890.\n\
NIK 3174091234567890. Built payment systems in Rust for 8 years (2016-2024).";

#[test]
fn emails_phone_numbers_and_long_ids_are_hidden() {
    let masked = mask_personal_data(CV);
    assert!(!masked.contains("bima.p@example.org"), "{masked}");
    assert!(!masked.contains("812-3456"), "{masked}");
    assert!(!masked.contains("3174091234567890"), "{masked}");
}

#[test]
fn years_and_small_numbers_stay() {
    let masked = mask_personal_data(CV);
    assert!(masked.contains("8 years (2016-2024)"), "{masked}");
}

#[test]
fn a_long_text_is_cut_on_a_word() {
    let text = "word ".repeat(2_000);
    let cut = shortened(&text, MAX_CHARS_PER_FILE);
    assert!(cut.chars().count() <= MAX_CHARS_PER_FILE + 6, "{}", cut.len());
    assert!(cut.ends_with("word [...]"), "{cut}");
}

#[tokio::test]
async fn a_text_file_becomes_a_masked_note_and_no_files_no_note() {
    assert_eq!(background_note(&[]).await.unwrap(), None);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("cv.txt");
    std::fs::write(&path, CV).unwrap();
    let note = background_note(&[path.to_string_lossy().into_owned()]).await.unwrap().unwrap();
    assert!(note.contains("File cv.txt"), "{note}");
    assert!(note.contains("Senior engineer"), "{note}");
    assert!(!note.contains("bima.p@example.org") && !note.contains("3174091234567890"), "{note}");
}

#[tokio::test]
async fn a_missing_or_empty_file_is_refused_by_name() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("gone.txt").to_string_lossy().into_owned();
    assert!(background_note(&[missing]).await.is_err());
    let empty = directory.path().join("empty.txt");
    std::fs::write(&empty, "   \n").unwrap();
    let error = background_note(&[empty.to_string_lossy().into_owned()]).await.unwrap_err();
    assert!(error.to_string().contains("empty.txt"), "{error}");
}
