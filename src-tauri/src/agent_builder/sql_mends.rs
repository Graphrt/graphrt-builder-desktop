//! Three spellings in the SQL of a draft that DuckDB refuses when the step runs, mended without a round.
//!
//! Both were written by the model in the real-model retests and stopped the first run of the agent:
//!
//! - `CAST($month AS DATE)` with a month given as `2026-10`: "invalid date field format: 2026-10,
//!   expected format is (YYYY-MM-DD)". A month is written with its first day before the cast.
//! - `list(p.*)`: "No function matches the given name and argument types 'list()'". The row of
//!   a table is the table's name alone (`list(p)`).
//! - `'countries': list(p)` in the facts object: over no rows `list` is NULL, not an empty list, and a rule that
//!   asks for the length of it (`facts.countries | length == 0`, the guard the report guide recommends) stops the run
//!   with an expression error instead of raising its flag (round 19). The list is written `coalesce(list(p), [])`.

use regex::Regex;
use serde_json::Value as Json;

/// `sql` with the two spellings mended; `None` when it has neither.
fn mended(sql: &str) -> Option<String> {
    let month = Regex::new(r"(?i)\bCAST\(\s*(\$\w*month\w*)\s+AS\s+DATE\s*\)").ok()?;
    let month_colons = Regex::new(r"(?i)(\$\w*month\w*)\s*::\s*DATE\b").ok()?;
    let star = Regex::new(r"(?i)\b(list|array_agg)\(\s*(\w+)\.\*\s*\)").ok()?;
    let first_day = |found: &regex::Captures<'_>| {
        let name = &found[1];
        format!("CAST(CASE WHEN length({name}) = 7 THEN {name} || '-01' ELSE {name} END AS DATE)")
    };
    let step1 = month.replace_all(sql, first_day).into_owned();
    let step2 = month_colons.replace_all(&step1, first_day).into_owned();
    let step3 = star.replace_all(&step2, "$1($2)").into_owned();
    let step4 = coalesce_fact_lists(&step3);
    (step4 != sql).then_some(step4)
}

/// `sql` with each list of the facts object (`SELECT { 'key': list(...), ... }`) written `coalesce(list(...), [])`.
fn coalesce_fact_lists(sql: &str) -> String {
    let Some(open) =
        Regex::new(r"(?i)\bselect\s*\{").ok().and_then(|pattern| pattern.find(sql)).map(|found| found.end() - 1)
    else {
        return sql.to_owned();
    };
    let bytes = sql.as_bytes();
    // The matching `}` and the top-level commas between, outside quotes.
    let (mut depth, mut quote, mut close) = (0_i32, None::<u8>, None);
    let mut starts = vec![open + 1];
    let mut at = open;
    while at < bytes.len() {
        let byte = bytes[at];
        match quote {
            Some(mark) => {
                if byte == mark {
                    quote = None;
                }
            }
            None => match byte {
                b'\'' | b'"' => quote = Some(byte),
                b'{' | b'(' | b'[' => depth += 1,
                b'}' | b')' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(at);
                        break;
                    }
                }
                b',' if depth == 1 => starts.push(at + 1),
                _ => {}
            },
        }
        at += 1;
    }
    let Some(close) = close else { return sql.to_owned() };
    let mut out = String::with_capacity(sql.len() + 32);
    out.push_str(&sql[..=open]);
    for (index, start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).map_or(close, |next| next - 1);
        let entry = &sql[*start..end];
        out.push_str(&coalesced_entry(entry));
        if index + 1 < starts.len() {
            out.push(',');
        }
    }
    out.push_str(&sql[close..]);
    out
}

/// One `'key': value` entry of the facts object, its value wrapped when it is a list aggregate.
fn coalesced_entry(entry: &str) -> String {
    // The first `:` outside quotes ends the key.
    let mut quote = None::<char>;
    let mut colon = None;
    for (at, character) in entry.char_indices() {
        match quote {
            Some(mark) if character == mark => quote = None,
            Some(_) => {}
            None if character == '\'' || character == '"' => quote = Some(character),
            None if character == ':' => {
                colon = Some(at);
                break;
            }
            None => {}
        }
    }
    let Some(colon) = colon else { return entry.to_owned() };
    let value = &entry[colon + 1..];
    let trimmed = value.trim();
    let lowered = trimmed.to_lowercase();
    let squeezed: String = lowered.split_whitespace().collect::<Vec<_>>().join(" ");
    let is_list =
        ["list(", "array_agg(", "(select list(", "(select array_agg("].iter().any(|head| squeezed.starts_with(head));
    if !is_list {
        return entry.to_owned();
    }
    let lead = &value[..value.len() - value.trim_start().len()];
    let tail = &value[value.trim_end().len()..];
    format!("{}:{lead}coalesce({trimmed}, []){tail}", &entry[..colon])
}

/// `flow_yaml` with the spellings mended in the SQL of every `duckdb.query` step; returned as it is when
/// nothing changes or it cannot be read.
pub(super) fn mend_sql(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut count = 0;
    for node in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        if let Some(sql) = node.get("sql").and_then(Json::as_str).and_then(mended) {
            node["sql"] = Json::String(sql);
            count += 1;
        }
        for query in node.get_mut("queries").and_then(Json::as_array_mut).into_iter().flatten() {
            if let Some(sql) = query.get("sql").and_then(Json::as_str).and_then(mended) {
                query["sql"] = Json::String(sql);
                count += 1;
            }
        }
    }
    if count == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{count} query(ies) had a spelling DuckDB refuses mended");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after mending the SQL: {error}");
            flow_yaml
        }
    }
}

/// A table of a `duckdb.query` step written with `facts:` or `data:` where the step wants `rows:` (a list of
/// objects): the plugin refuses it with "needs exactly one of `path` and `rows`".
pub(super) fn mend_table_sources(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut count = 0;
    for node in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        for table in node.get_mut("tables").and_then(Json::as_object_mut).into_iter().flat_map(|t| t.values_mut()) {
            let Some(spec) = table.as_object_mut() else { continue };
            if spec.contains_key("path") || spec.contains_key("rows") {
                continue;
            }
            for key in ["facts", "data", "records", "items"] {
                if let Some(value) = spec.remove(key) {
                    spec.insert("rows".to_owned(), value);
                    count += 1;
                    break;
                }
            }
        }
    }
    if count == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{count} table(s) of a query now read `rows`");
            yaml
        }
        Err(_) => flow_yaml,
    }
}

/// `x is null` in the rules of a `rule-check` is Jinja without that test: it is `x is none`.
pub(super) fn mend_null_tests(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let Ok(null_test) = Regex::new(r"(?i)\bis\s+(not\s+)?null\b") else { return flow_yaml };
    let mut count = 0;
    for node in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check")) {
        for rule in node.get_mut("rules").and_then(Json::as_array_mut).into_iter().flatten() {
            for field in ["when", "for_each"] {
                let Some(text) = rule.get(field).and_then(Json::as_str) else { continue };
                let fixed = null_test.replace_all(text, "is ${1}none").into_owned();
                if fixed != text {
                    rule[field] = Json::String(fixed);
                    count += 1;
                }
            }
        }
    }
    if count == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{count} rule condition(s) said `is null`, which is `is none`");
            yaml
        }
        Err(_) => flow_yaml,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_given_as_facts_reads_rows() {
        let flow = "graph:\n  nodes:\n    - id: q\n      type: duckdb.query\n      tables:\n        crm:\n          facts: \"{{#read.data.facts#}}\"\n        raw:\n          path: uploads/x.csv\n";
        let out = mend_table_sources(flow.to_owned());
        assert!(out.contains("rows:") && !out.contains("facts: "), "{out}");
        assert!(out.contains("path: uploads/x.csv"));
        assert_eq!(mend_table_sources(out.clone()), out);
    }

    #[test]
    fn is_null_in_a_rule_is_is_none() {
        let flow = "graph:\n  nodes:\n    - id: qc\n      type: rule-check\n      rules:\n        - id: a\n          when: item.orders is null or item.gmv is not null\n";
        let out = mend_null_tests(flow.to_owned());
        assert!(out.contains("item.orders is none or item.gmv is not none"), "{out}");
        assert_eq!(mend_null_tests(out.clone()), out);
    }

    #[test]
    fn a_month_cast_to_a_date_gets_its_first_day() {
        let sql = "SELECT * FROM raw WHERE date_trunc('month', CAST(ordertime AS DATE)) = date_trunc('month', CAST($month AS DATE)) AND $report_month::DATE > d";
        let fixed = mended(sql).unwrap();
        assert!(
            fixed.contains("CAST(CASE WHEN length($month) = 7 THEN $month || '-01' ELSE $month END AS DATE)"),
            "{fixed}"
        );
        assert!(fixed.contains("length($report_month) = 7"), "{fixed}");
        assert!(fixed.contains("CAST(ordertime AS DATE)"), "a column keeps its cast: {fixed}");
        assert_eq!(mended(&fixed), None);
    }

    #[test]
    fn the_row_of_a_table_is_its_name_not_a_star() {
        assert_eq!(
            mended("SELECT {'rows': list(p.*)} AS value FROM passthrough p").unwrap(),
            "SELECT {'rows': coalesce(list(p), [])} AS value FROM passthrough p"
        );
        assert_eq!(mended("SELECT list(p) FROM t p"), None);
        assert_eq!(mended("SELECT count(*) FROM t"), None);
    }

    #[test]
    fn the_flow_is_mended_in_its_sql_and_its_queries() {
        let flow = "graph:\n  nodes:\n    - id: q\n      type: duckdb.query\n      queries:\n        - name: a\n          sql: SELECT CAST($month AS DATE) AS d\n      sql: SELECT list(a.*) AS v FROM a\n";
        let out = mend_sql(flow.to_owned());
        assert!(out.contains("list(a)") && out.contains("|| '-01'"), "{out}");
        assert_eq!(mend_sql(out.clone()), out);
        assert_eq!(mend_sql("not: [yaml".to_owned()), "not: [yaml");
    }

    #[test]
    fn a_list_of_the_facts_object_is_an_empty_list_over_no_rows() {
        // Round 19's p1: `list(p ORDER BY ...)` is NULL over no rows, and `facts.countries | length == 0` raised an error.
        let sql = "SELECT {\n  'month': $month,\n  'countries': list(p ORDER BY p.gmv_local DESC),\n  'skus': (SELECT list(k) FROM skus k),\n  'note': 'a, list(x)',\n  'n': count(*)\n} AS facts FROM per_country p";
        let mended = mended(sql).expect("mended");

        assert!(mended.contains("'countries': coalesce(list(p ORDER BY p.gmv_local DESC), [])"), "{mended}");
        assert!(mended.contains("'skus': coalesce((SELECT list(k) FROM skus k), [])"), "{mended}");
        assert!(mended.contains("'month': $month,") && mended.contains("'n': count(*)\n}"), "{mended}");
        assert!(mended.contains("'note': 'a, list(x)'"), "a text is no list: {mended}");
        assert!(mended.ends_with("AS facts FROM per_country p"));
        assert_eq!(mended_again(&mended), None, "a mended list is not wrapped twice");
    }

    fn mended_again(sql: &str) -> Option<String> {
        mended(sql)
    }

    #[test]
    fn sql_without_a_facts_object_is_left_alone() {
        assert_eq!(mended("SELECT list(a) AS names FROM t"), None);
        assert_eq!(mended("SELECT {'a': list(b)"), None, "an object that never closes is not touched");
    }
}
