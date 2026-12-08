use super::*;
use serde_json::json;

const SUMMARY_CSV: &str =
    "Region,Orders,\"Revenue (IDR)\",Growth\nNorth,1520,\"1,234,567\",13.19%\nSouth,980,845000,-2.5%\n";

#[test]
fn a_csv_gives_its_columns_and_its_cells_as_text() {
    let facts = Facts::from_text("summary.csv", SUMMARY_CSV);
    assert_eq!(facts.tables.len(), 1);
    assert_eq!(facts.tables[0].columns, ["Region", "Orders", "Revenue (IDR)", "Growth"]);
    // A quoted cell with a comma stays one cell.
    assert!(facts.text.contains("North\t1520\t1,234,567\t13.19%"));
}

#[test]
fn a_tsv_is_split_on_tabs_and_an_empty_file_has_no_table() {
    let facts = Facts::from_text("a.tsv", "Name\tAmount\nA\t5\n");
    assert_eq!(facts.tables[0].columns, ["Name", "Amount"]);
    assert!(Facts::from_text("empty.csv", "").tables.is_empty());
}

#[test]
fn json_gives_the_paths_of_its_keys_and_its_values_as_lines() {
    let value =
        json!({"totals": {"revenue": 2079567, "orders": 2500}, "regions": [{"name": "North"}, {"name": "South"}]});
    let facts = Facts::from_text("report.json", &value.to_string());
    assert!(facts.keys.contains(&"totals.revenue".to_owned()));
    assert!(facts.keys.contains(&"regions[].name".to_owned()));
    assert_eq!(facts.keys.iter().filter(|key| *key == "regions[].name").count(), 1, "an array's items are one key");
    assert!(facts.text.contains("2079567") && facts.text.contains("South"));
}

#[test]
fn json_that_is_not_valid_is_compared_as_text() {
    let facts = Facts::from_text("broken.json", "{\"a\": ");
    assert!(facts.keys.is_empty());
    assert!(facts.text.contains("\"a\""));
}

#[test]
fn markdown_headings_and_shouting_titles_are_sections_and_sentences_are_not() {
    let text = "# Monthly report\n\nRevenue grew.\n\n## Regions\nNORTH SUMMARY\nThis is a normal sentence about the numbers.\nTOTALS:\n";
    let facts = Facts::from_text("report.md", text);
    assert_eq!(facts.sections, ["Monthly report", "Regions", "NORTH SUMMARY", "TOTALS"]);
}

#[test]
fn a_value_of_a_run_is_text_or_json() {
    assert_eq!(Facts::from_value("summary", &json!("# Title\nbody 5")).sections, ["Title"]);
    assert!(Facts::from_value("data", &json!({"a": {"b": 1}})).keys.contains(&"a.b".to_owned()));
}

#[test]
fn the_kind_comes_from_the_extension_in_any_case() {
    assert_eq!(kind_of("A.CSV"), Kind::Delimited(','));
    assert_eq!(kind_of("a.xlsx"), Kind::Workbook);
    assert_eq!(kind_of("a.docx"), Kind::Document);
}

#[tokio::test]
async fn a_file_that_is_not_text_is_refused_with_its_name() {
    let error = Facts::from_bytes("bad.csv", vec![0xff, 0xfe, 0x00]).await.unwrap_err().to_string();
    assert!(error.contains("bad.csv"), "{error}");
    let empty = Facts::from_bytes("empty.md", b"  \n".to_vec()).await.unwrap_err().to_string();
    assert!(empty.contains("no text"), "{empty}");
}

#[tokio::test]
async fn a_workbook_gives_a_table_per_sheet() {
    // A minimal .xlsx made by hand: calamine reads the sheet's header row and cells.
    let bytes = tiny_workbook();
    let facts = Facts::from_bytes("sales.xlsx", bytes).await.unwrap();
    assert_eq!(facts.sections, ["Summary"]);
    assert_eq!(facts.tables[0].columns, ["Region", "Revenue"]);
    assert!(facts.text.contains("North\t1234567"), "{}", facts.text);
}

/// A one-sheet workbook: `Region | Revenue` and `North | 1234567`, as inline strings.
fn tiny_workbook() -> Vec<u8> {
    use std::io::Write as _;
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default();
        let parts: [(&str, &str); 4] = [
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Summary" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
            ),
        ];
        for (name, body) in parts {
            zip.start_file(name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.start_file("xl/worksheets/sheet1.xml", options).unwrap();
        zip.write_all(
            br#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Region</t></is></c><c r="B1" t="inlineStr"><is><t>Revenue</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>North</t></is></c><c r="B2"><v>1234567</v></c></row></sheetData></worksheet>"#,
        )
        .unwrap();
        zip.finish().unwrap();
    }
    buffer.into_inner()
}
