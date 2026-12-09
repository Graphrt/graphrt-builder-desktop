use super::*;

const REPLY: &str = "I added the conversion.\n\n```csv\ncountry, currency, rate_to_usd\nIndonesia, IDR, 0.000061\nPhilippines,PHP,0.017\nVietnam,VND,\n```\nDone.";

#[test]
fn the_file_is_read_from_a_fenced_block_with_its_header() {
    let file = from_reply(REPLY).expect("a file");
    assert_eq!(file, "country,currency,rate_to_usd\nIndonesia,IDR,0.000061\nPhilippines,PHP,0.017\nVietnam,VND,\n");
}

#[test]
fn a_block_with_a_bad_row_or_no_header_gives_no_file() {
    let rate = "```csv\ncountry,currency,rate\nIndonesia,IDR,abc\n```";
    let negative = "```csv\ncountry,currency,rate\nIndonesia,IDR,-1\n```";
    let currency = "```csv\ncountry,currency,rate\nIndonesia,rupiah,0.1\n```";
    let wide = "```csv\ncountry,currency,rate\nIndonesia,IDR,0.1,x\n```";
    let other = "```csv\nname,age\nBudi,30\n```";
    let yaml = "```yaml\ncountry,currency,rate\nIndonesia,IDR,0.1\n```";
    for bad in [rate, negative, currency, wide, other, yaml, "no block here", "```csv\ncountry,currency,rate\n```"] {
        assert_eq!(from_reply(bad), None, "{bad}");
    }
}

#[test]
fn a_skeleton_has_a_row_for_each_market_and_no_rate() {
    let file = skeleton(&["Indonesia".to_owned(), " Vietnam ".to_owned(), String::new(), "Korea, South".to_owned()]);
    assert_eq!(file, "country,currency,rate_to_usd\nIndonesia,,\nVietnam,,\n\"Korea, South\",,\n");
}

#[test]
fn a_document_that_names_the_file_reads_it() {
    assert!(reads_file("sql: SELECT * FROM read_csv('config/markets.csv', header = true)"));
    assert!(!reads_file("sql: SELECT 1"));
}
