//! Money from several markets has a currency, and a number says which.
//!
//! The twelfth retest of the report builder summed `GMV` and `sale_price` of five countries in the
//! money of each country and wrote them as "GMV 11,670,168,187.5" next to a "CRM sales" figure of
//! the workbook that was in dollars, under the word USD. A reader cannot tell rupiah from dollars,
//! and a total over markets is a number of nothing. Two checks send such a draft back:
//!
//! - **Sum across markets**: a query adds up a money column of a file that has a market column with
//!   two or more values, and neither groups or filters by the market nor reads a rate or a
//!   conversion (a word `rate`, `kurs`, `fx`).
//! - **Unlabelled money**: a step that does so names a result for money (`gmv`, `sales`, `revenue`)
//!   with no currency in the name (`gmv_usd`, `sales_idr`, `gmv_local`).
//!
//! Both are waivable ([`super::waivers`]). The app also asks which currency each market uses and
//! whether the report should be in one ([`question`]), when the flow reads or names no rate.

use std::collections::BTreeSet;

use regex::Regex;
use serde_json::Value as Json;

use super::file_reads::{self, FileRead};
use super::file_structure::{name_words, ExampleFileInfo, ValueColumn, ValueColumnKind};
use super::language::Language;

/// Words of a column or a result that hold an amount of money.
const MONEY_WORDS: &[&str] = &[
    "gmv",
    "sales",
    "sale",
    "revenue",
    "amount",
    "price",
    "omzet",
    "harga",
    "spend",
    "cost",
    "biaya",
    "aov",
    "nilai",
    "penjualan",
    "pendapatan",
    "income",
];
/// Words that make a name something else than an amount: a ratio, a count, a share.
const NOT_AMOUNT_WORDS: &[&str] = &[
    "rate",
    "pct",
    "percent",
    "ratio",
    "share",
    "growth",
    "roas",
    "qty",
    "quantity",
    "count",
    "orders",
    "order",
    "number",
    "num",
    "total_orders",
    "mom",
    "yoy",
    "diff",
    "change",
    "index",
    "flag",
    "per",
];
/// Words that say which money a name is in.
const CURRENCY_WORDS: &[&str] = &[
    "usd",
    "idr",
    "php",
    "myr",
    "sgd",
    "vnd",
    "thb",
    "eur",
    "gbp",
    "jpy",
    "aud",
    "inr",
    "krw",
    "cny",
    "twd",
    "hkd",
    "cad",
    "nzd",
    "local",
    "lcy",
    "currency",
    "dollar",
    "rupiah",
    "peso",
    "ringgit",
    "base",
    "converted",
];
/// Words that say the SQL reads a rate or converts. ("rate" alone is "open rate", "conversion" is a CRM word.)
const CONVERSION_WORDS: &[&str] = &["rates", "kurs", "fx", "forex", "exchange"];

/// Whether the words name a conversion of money: a word of [`CONVERSION_WORDS`], or a `rate` next to a
/// currency (`usd_rate`).
fn says_conversion(words: &[String]) -> bool {
    words.iter().any(|word| CONVERSION_WORDS.contains(&word.as_str()))
        || (words.iter().any(|word| word == "rate")
            && words.iter().any(|word| CURRENCY_WORDS.contains(&word.as_str()) && word != "base" && word != "local"))
}

fn words_of(name: &str) -> Vec<String> {
    name_words(name)
}

/// Whether a name (of a column or a result) is an amount of money.
fn is_amount(name: &str) -> bool {
    let words = words_of(name);
    words.iter().any(|word| MONEY_WORDS.contains(&word.as_str()))
        && !words.iter().any(|word| NOT_AMOUNT_WORDS.contains(&word.as_str()))
}

/// Whether a name says which currency it is in.
fn names_currency(name: &str) -> bool {
    words_of(name).iter().any(|word| CURRENCY_WORDS.contains(&word.as_str()))
}

/// The money columns of a file.
fn money_columns(file: &ExampleFileInfo) -> Vec<&String> {
    file.columns.iter().filter(|column| is_amount(column)).collect()
}

/// The market column of a file with two or more values.
fn market_column(file: &ExampleFileInfo) -> Option<&ValueColumn> {
    file.value_columns.iter().find(|column| column.kind == ValueColumnKind::Market)
}

/// The values of the market column of the first file that has one with money beside it: the rows of the rates file.
pub(super) fn market_values(files: &[ExampleFileInfo]) -> Vec<String> {
    files
        .iter()
        .find(|file| market_column(file).is_some() && !money_columns(file).is_empty())
        .and_then(market_column)
        .map(|market| market.values.clone())
        .unwrap_or_default()
}

/// Whether the SQL reads a rate or converts.
fn converts(plain: &str) -> bool {
    says_conversion(&words_of(plain))
}

/// `sum(...)` or `avg(...)` over a money column of `file` in `plain`, the column named.
fn summed_money<'a>(plain: &str, file: &'a ExampleFileInfo) -> Option<&'a String> {
    let sums = Regex::new(r"\b(?:sum|avg)\s*\(([^)]*)\)").ok()?;
    let found = sums
        .captures_iter(plain)
        .find_map(|caught| money_columns(file).into_iter().find(|column| file_reads::mentions(&caught[1], column)));
    found
}

/// The queries of `flow` that add up money of a file with several markets without a market or a rate.
fn summed_across_markets<'a>(nodes: &'a [Json], files: &'a [ExampleFileInfo]) -> Vec<(FileRead<'a>, String, String)> {
    let mut found = Vec::new();
    for read in file_reads::file_reads(nodes, files) {
        let Some(market) = market_column(read.file) else { continue };
        let plain = file_reads::plain_sql(read.sql);
        let Some(money) = summed_money(&plain, read.file) else { continue };
        let by_market = file_reads::groups_by(&plain, &market.column) || file_reads::filters(&plain, &market.column);
        if by_market || converts(&plain) {
            continue;
        }
        let (money, market) = (money.clone(), market.column.clone());
        found.push((read, money, market));
    }
    found
}

/// Names a step gives its results (`AS name`, `'name': value`) that are money with no currency.
fn unlabelled_names(node: &Json) -> Vec<String> {
    let aliases = Regex::new(r#"(?i)\bas\s+"?(\w+)"?"#).ok();
    let keys = Regex::new(r"'(\w+)'\s*:").ok();
    let mut names: Vec<String> = Vec::new();
    for sql in super::sql_checks::sql_texts(node) {
        let plain = file_reads::plain_sql(sql);
        // The text of struct keys is a literal: read it from the SQL as written.
        let found = aliases
            .iter()
            .flat_map(|pattern| pattern.captures_iter(&plain).map(|caught| caught[1].to_owned()).collect::<Vec<_>>())
            .chain(keys.iter().flat_map(|pattern| {
                pattern.captures_iter(sql).map(|caught| caught[1].to_lowercase()).collect::<Vec<_>>()
            }));
        for name in found {
            if is_amount(&name) && !names_currency(&name) && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

/// The problem to send back when a query adds up money of a file with several markets in one number.
pub(super) fn summed_across_markets_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems: Vec<String> = Vec::new();
    for (read, money, market) in summed_across_markets(nodes, files) {
        let entry = format!(
            "{} of step `{}` adds up `{money}` of `{}` over every `{market}` in one number",
            read.place, read.step, read.table
        );
        if !problems.contains(&entry) {
            problems.push(entry);
        }
    }
    (!problems.is_empty()).then(|| {
        format!(
            "{}: the markets of the file use different currencies, so the total is not an amount of any money (the \
             markets add up rupiah, pesos and dollars). Group by the market, or convert each market with a rate from \
             the config (a `rate` per market in an `env` value or a small table of rates, never a number typed into \
             the SQL) before adding",
            problems.join("; ")
        )
    })
}

/// The problem to send back when a step names an amount of money of several markets with no currency.
pub(super) fn unlabelled_money_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let steps_with_markets: BTreeSet<&str> = file_reads::file_reads(nodes, files)
        .iter()
        .filter(|read| market_column(read.file).is_some())
        .map(|read| read.step)
        .collect();
    let mut unlabelled: Vec<String> = Vec::new();
    for node in nodes {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        if node.get("type").and_then(Json::as_str) != Some("duckdb.query") || !steps_with_markets.contains(id) {
            continue;
        }
        let names = unlabelled_names(node);
        if !names.is_empty() {
            unlabelled.push(format!(
                "step `{id}` has {} with no currency in the name",
                names.iter().take(6).map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
            ));
        }
    }
    (!unlabelled.is_empty()).then(|| {
        format!(
            "{}: these are amounts of money from markets that do not share a currency, and a reader cannot tell which \
             money a bare `gmv` is in. Put the currency in the name (`gmv_local` for the money of the market, `gmv_usd` \
             after converting, `gmv_idr` for one market) and use that name in the narrative and the deck. The money the \
             person's workbook already holds (a sheet in USD) stays in its own name",
            unlabelled.join("; ")
        )
    })
}

/// Whether the flow reads or names a rate or a conversion anywhere (a step, a name, a prompt).
fn flow_converts(flow_yaml: &str) -> bool {
    // A rate is named in the document: the person's answer (or the builder's own question) is in it.
    says_conversion(&words_of(flow_yaml))
}

/// The question about the money of an attached file whose markets may not share one: which currency
/// each market uses, and whether the report should have one. Asked when the file has a market column
/// with several values and a money column, and the flow names no currency or rate. The markets are
/// listed from the file, here.
pub(super) fn question(flow_yaml: &str, files: &[ExampleFileInfo], language: Language) -> Option<String> {
    if flow_converts(flow_yaml) {
        return None;
    }
    let file = files.iter().find(|file| market_column(file).is_some() && !money_columns(file).is_empty())?;
    let market = market_column(file)?;
    let money: Vec<String> = money_columns(file).into_iter().take(3).map(|column| format!("`{column}`")).collect();
    let markets: Vec<&str> = market.values.iter().take(8).map(String::as_str).collect();
    Some(match language {
        Language::Indonesian => format!(
            "Uang di `{}` ({}) ada di beberapa {} ({}). Mata uang tiap {} apa, dan apakah laporan perlu satu mata uang, \
             misalnya USD? Kalau ya, berapa kurs tiap {}? Jawabannya saya simpan di berkas `config/markets.csv` di folder proyek (negara, mata uang, kurs), \
             yang bisa Anda ubah di sana. Angkanya saya beri nama dengan mata uangnya sampai Anda menjawab.",
            file.name,
            money.join(", "),
            market.column,
            markets.join(", "),
            market.column,
            market.column
        ),
        _ => format!(
            "The money in `{}` ({}) is in several `{}` values ({}). Which currency does each use, and should the report \
             be in one currency, for example USD? If so, what is the rate for each? I keep the answer in the file \
             `config/markets.csv` of the project folder (country, currency, rate), where you can edit it. Until you answer, its \
             amounts are named with their currency.",
            file.name,
            money.join(", "),
            market.column,
            markets.join(", ")
        ),
    })
}

#[cfg(test)]
mod tests;
