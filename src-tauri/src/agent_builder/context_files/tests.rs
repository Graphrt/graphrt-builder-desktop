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

/// Item 378: item 375's uc05, uc06 and uc07 could not attach a JSON sample, a web page and a SQL schema as background.
#[tokio::test]
async fn a_sql_schema_a_json_sample_and_a_web_page_are_read_as_background() {
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, body: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, body).unwrap();
        path.display().to_string()
    };
    let paths = [
        write("schema.sql", "CREATE TABLE orders (id INT, total NUMERIC);"),
        write("sample.json", "[{\"number\": 42, \"state\": \"open\"}]"),
        write("page.html", "<html><body><p>Harga Rp 100.000</p></body></html>"),
    ];
    let note = background_note(&paths).await.unwrap().unwrap();
    assert!(note.contains("CREATE TABLE orders"), "{note}");
    assert!(note.contains("\"state\"") || note.contains("open"), "{note}");
    assert!(note.contains("Harga Rp 100.000"), "{note}");
}
