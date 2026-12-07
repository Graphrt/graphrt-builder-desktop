//! A check "across sources" must compare two different sources.
//!
//! A retest asked for "the total Email + WA must equal the total CRM" over three files (a CRM
//! summary, a segment workbook, the raw transactions). The draft computed both totals from the
//! transactions table and compared the table with itself: the rule could never fail, and the CRM
//! summary file the person meant was not in the comparison.
//!
//! The facts of a `duckdb.query` step are the keys of the object its closing `SELECT { ... }`
//! builds. For a rule of a `rule-check` that compares two of them (`facts.a != facts.b`), this
//! module follows each key back through the named queries to the tables (`tables:` of the step)
//! its columns come from. When both come from the same one table, the rule is sent back. Where a
//! column could come from several tables the answer is "several", never "one": the check only
//! speaks when it is sure.

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde_json::Value as Json;

/// SQL words that are not column names.
const SQL_WORDS: &[&str] = &[
    "select",
    "from",
    "where",
    "group",
    "by",
    "having",
    "order",
    "limit",
    "join",
    "left",
    "right",
    "full",
    "outer",
    "inner",
    "cross",
    "on",
    "using",
    "as",
    "and",
    "or",
    "not",
    "is",
    "null",
    "in",
    "case",
    "when",
    "then",
    "else",
    "end",
    "distinct",
    "over",
    "partition",
    "true",
    "false",
    "between",
    "like",
    "asc",
    "desc",
    "cast",
    "filter",
    "union",
    "all",
    "with",
    "interval",
    "if",
];

/// Words that end a table's name in `FROM name alias`.
const AFTER_TABLE: &[&str] = &[
    "on", "using", "where", "group", "order", "limit", "having", "left", "right", "full", "inner", "cross", "join",
    "union", "window", "natural", "outer", "qualify",
];

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Punct(char),
}

fn tokenize(sql: &str) -> Vec<Tok> {
    let chars: Vec<char> = sql.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        if c == '\'' {
            at += 1;
            while at < chars.len() && !(chars[at] == '\'' && chars.get(at + 1) != Some(&'\'')) {
                at += if chars[at] == '\'' { 2 } else { 1 };
            }
            tokens.push(Tok::Punct('\''));
        } else if c == '"' {
            let start = at + 1;
            at += 1;
            while at < chars.len() && chars[at] != '"' {
                at += 1;
            }
            tokens.push(Tok::Word(chars[start..at.min(chars.len())].iter().collect::<String>().to_lowercase()));
        } else if c == '-' && chars.get(at + 1) == Some(&'-') {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
        } else if c.is_alphabetic() || c == '_' {
            let start = at;
            while at < chars.len() && (chars[at].is_alphanumeric() || chars[at] == '_') {
                at += 1;
            }
            tokens.push(Tok::Word(chars[start..at].iter().collect::<String>().to_lowercase()));
            continue;
        } else if !c.is_whitespace() {
            tokens.push(Tok::Punct(c));
        }
        at += 1;
    }
    tokens
}

/// A column an expression reads, with the table or alias in front of it if it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reference {
    qualifier: Option<String>,
    column: String,
}

fn references(tokens: &[Tok]) -> Vec<Reference> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        let Tok::Word(word) = &tokens[at] else {
            at += 1;
            continue;
        };
        let is_function = tokens.get(at + 1) == Some(&Tok::Punct('('));
        if tokens.get(at + 1) == Some(&Tok::Punct('.')) {
            if let Some(Tok::Word(column)) = tokens.get(at + 2) {
                found.push(Reference { qualifier: Some(word.clone()), column: column.clone() });
                at += 3;
                continue;
            }
        }
        if !is_function
            && !SQL_WORDS.contains(&word.as_str())
            && tokens.get(at.wrapping_sub(1)) != Some(&Tok::Punct('.'))
        {
            found.push(Reference { qualifier: None, column: word.clone() });
        }
        at += 1;
    }
    found
}

/// What one named query (or the closing SQL) offers: the sources it reads under their aliases,
/// and the expressions behind each name it gives a column.
#[derive(Debug, Default)]
struct Query {
    /// Alias or name (lowercase) to the table or query it stands for.
    aliases: BTreeMap<String, String>,
    /// Every source the SQL reads, by name.
    sources: BTreeSet<String>,
    /// The sources of the query itself: not the ones a subquery or an object of facts reads.
    top: BTreeSet<String>,
    /// Column name to the expressions that give it (`expr AS name`).
    items: BTreeMap<String, Vec<Vec<Tok>>>,
}

fn parse_query(sql: &str) -> Query {
    let tokens = tokenize(sql);
    let mut query = Query::default();
    let mut depth = 0_i32;
    for (at, token) in tokens.iter().enumerate() {
        match token {
            Tok::Punct('(' | '{' | '[') => depth += 1,
            Tok::Punct(')' | '}' | ']') => depth -= 1,
            Tok::Word(word) if word == "from" || word == "join" => {
                let Some(Tok::Word(name)) = tokens.get(at + 1) else { continue };
                if SQL_WORDS.contains(&name.as_str()) {
                    continue;
                }
                query.sources.insert(name.clone());
                if depth == 0 {
                    query.top.insert(name.clone());
                }
                query.aliases.insert(name.clone(), name.clone());
                let alias_at = if matches!(tokens.get(at + 2), Some(Tok::Word(as_word)) if as_word == "as") {
                    at + 3
                } else {
                    at + 2
                };
                if let Some(Tok::Word(alias)) = tokens.get(alias_at) {
                    if !AFTER_TABLE.contains(&alias.as_str()) && !SQL_WORDS.contains(&alias.as_str()) {
                        query.aliases.insert(alias.clone(), name.clone());
                    }
                }
            }
            Tok::Word(word) if word == "as" => {
                let Some(Tok::Word(alias)) = tokens.get(at + 1) else { continue };
                // The expression: back to the last comma or SELECT at the same depth.
                let mut depth = 0_i32;
                let mut start = at;
                while start > 0 {
                    match &tokens[start - 1] {
                        Tok::Punct(')' | '}' | ']') => depth += 1,
                        Tok::Punct('(' | '{' | '[') => {
                            if depth == 0 {
                                break;
                            }
                            depth -= 1;
                        }
                        Tok::Punct(',') if depth == 0 => break,
                        Tok::Word(word) if depth == 0 && word == "select" => break,
                        _ => {}
                    }
                    start -= 1;
                }
                query.items.entry(alias.clone()).or_default().push(tokens[start..at].to_vec());
            }
            _ => {}
        }
    }
    query
}

/// The tables the facts of a SQL step come from.
struct Lineage {
    tables: BTreeSet<String>,
    queries: BTreeMap<String, Query>,
    closing: Query,
}

impl Lineage {
    fn of(step: &Json, closing_sql: &str) -> Option<Self> {
        let tables: BTreeSet<String> =
            step.get("tables")?.as_object()?.keys().map(|name| name.to_lowercase()).collect();
        let mut queries = BTreeMap::new();
        for query in step.get("queries").and_then(Json::as_array).into_iter().flatten() {
            let (Some(name), Some(sql)) =
                (query.get("name").and_then(Json::as_str), query.get("sql").and_then(Json::as_str))
            else {
                continue;
            };
            queries.insert(name.to_lowercase(), parse_query(sql));
        }
        if closing_sql.is_empty() {
            return None;
        }
        let closing = parse_query(closing_sql);
        Some(Lineage { tables, queries, closing })
    }

    /// Tables a column of `query` comes from; `None` for `query` is the closing SQL.
    fn column(&self, query: Option<&str>, reference: &Reference, depth: usize) -> BTreeSet<String> {
        if depth > 8 {
            return BTreeSet::new();
        }
        let Some(info) = query.map_or(Some(&self.closing), |name| self.queries.get(name)) else {
            return BTreeSet::new();
        };
        if let Some(qualifier) = &reference.qualifier {
            return info
                .aliases
                .get(qualifier)
                .map(|source| self.in_source(source, &reference.column, depth))
                .unwrap_or_default();
        }
        if let Some(expressions) = info.items.get(&reference.column) {
            let mut sources = BTreeSet::new();
            for expression in expressions {
                for inner in references(expression) {
                    // `coalesce(x, 0) AS x` reads the column x of the sources.
                    if inner.qualifier.is_none() && inner.column == reference.column {
                        sources.extend(self.plain(info, &inner.column, depth));
                    } else {
                        sources.extend(self.column(query, &inner, depth + 1));
                    }
                }
            }
            return sources;
        }
        self.plain(info, &reference.column, depth)
    }

    /// Tables a column a fact reads comes from: through the subquery the fact is, when it has one.
    fn fact_column(&self, own: &Query, reference: &Reference) -> BTreeSet<String> {
        if reference.qualifier.is_some() || own.sources.is_empty() {
            return self.column(None, reference, 0);
        }
        own.sources.iter().flat_map(|source| self.in_source(source, &reference.column, 0)).collect()
    }

    /// A column no expression of the query gives: it comes from the sources the query reads.
    fn plain(&self, info: &Query, column: &str, depth: usize) -> BTreeSet<String> {
        let sources = if info.top.is_empty() { &info.sources } else { &info.top };
        sources.iter().flat_map(|source| self.in_source(source, column, depth)).collect()
    }

    fn in_source(&self, source: &str, column: &str, depth: usize) -> BTreeSet<String> {
        if self.tables.contains(source) {
            return BTreeSet::from([source.to_owned()]);
        }
        if self.queries.contains_key(source) {
            return self.column(Some(source), &Reference { qualifier: None, column: column.to_owned() }, depth + 1);
        }
        BTreeSet::new()
    }
}

/// The `'key': expression` entries of the first object literal of `sql`, at its top level.
pub(super) fn entries(sql: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = sql.chars().collect();
    let mut found = Vec::new();
    let (mut depth, mut at, mut seen) = (0_usize, 0, false);
    let mut entry_start: Option<usize> = None;
    let push = |from: usize, to: usize, found: &mut Vec<(String, String)>| {
        let text: String = chars[from..to].iter().collect();
        if let Some((key, expression)) = text.split_once(':') {
            found.push((key.trim().trim_matches('\'').replace("''", "'"), expression.trim().to_owned()));
        }
    };
    while at < chars.len() {
        match chars[at] {
            '\'' => {
                at += 1;
                while at < chars.len() && !(chars[at] == '\'' && chars.get(at + 1) != Some(&'\'')) {
                    at += if chars[at] == '\'' { 2 } else { 1 };
                }
            }
            '{' | '(' | '[' => {
                depth += 1;
                if chars[at] == '{' && !seen {
                    seen = true;
                    entry_start = Some(at + 1);
                }
            }
            '}' | ')' | ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 && seen {
                    if let Some(from) = entry_start.take() {
                        push(from, at, &mut found);
                    }
                    break;
                }
            }
            ',' if depth == 1 && seen => {
                if let Some(from) = entry_start {
                    push(from, at, &mut found);
                    entry_start = Some(at + 1);
                }
            }
            _ => {}
        }
        at += 1;
    }
    found
}

/// A fact a rule reads: `facts.total_wa` (key `total_wa`) or `facts.raw_totals.total_wa` (key
/// `raw_totals`, field `total_wa` of the object that fact is).
#[derive(Debug, Clone, PartialEq, Eq)]
struct FactPath {
    alias: String,
    key: String,
    field: Option<String>,
}

impl FactPath {
    fn parse(path: &str) -> Option<Self> {
        let mut parts = path.split('.');
        let alias = parts.next()?.to_owned();
        let key = parts.next()?.to_owned();
        Some(FactPath { alias, key, field: parts.next().map(str::to_owned) })
    }

    /// The name that tells what the number is: the field when the fact is an object.
    fn name(&self) -> &str {
        self.field.as_deref().unwrap_or(&self.key)
    }

    fn written(&self) -> String {
        match &self.field {
            Some(field) => format!("{}.{}.{field}", self.alias, self.key),
            None => format!("{}.{}", self.alias, self.key),
        }
    }
}

/// The comparisons `a.b(.c) != a.b(.c)` of a rule's `when`, in order.
fn comparisons(when: &str) -> Vec<(FactPath, FactPath)> {
    let Ok(comparison) = Regex::new(r"\b(\w+(?:\.\w+)+)\s*(?:!=|==|<>|=)\s*(\w+(?:\.\w+)+)") else {
        return Vec::new();
    };
    comparison
        .captures_iter(when)
        .filter_map(|capture| Some((FactPath::parse(&capture[1])?, FactPath::parse(&capture[2])?)))
        .collect()
}

/// The sides of a comparison of sums over the entries of a list fact:
/// `facts.rows | map(attribute='email') | sum + facts.rows | map(attribute='wa') | sum != facts.rows |
/// map(attribute='crm') | sum` (the ninth retest's "Email + WA equals CRM"). Each term is the fact
/// (`rows`) with the attribute as its field; `None` unless both sides have a term.
fn attribute_sums(when: &str) -> Option<(Vec<FactPath>, Vec<FactPath>)> {
    let (left, right) = when.split_once("!=").or_else(|| when.split_once("=="))?;
    let term = Regex::new(r#"\b(\w+)\.(\w+)\s*\|\s*map\(\s*attribute\s*=\s*['"](\w+)['"]\s*\)"#).ok()?;
    let terms = |side: &str| -> Vec<FactPath> {
        term.captures_iter(side)
            .map(|capture| FactPath {
                alias: capture[1].to_owned(),
                key: capture[2].to_owned(),
                field: Some(capture[3].to_owned()),
            })
            .collect()
    };
    let (left, right) = (terms(left), terms(right));
    (!left.is_empty() && !right.is_empty()).then_some((left, right))
}

/// The words by which the problem of [`rule_compares_one_source`] is recognised in a repair round.
pub(super) const ONE_SOURCE_MARK: &str = "a check between sources that compares a table with itself";

/// A rule that compares two facts computed from one table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OneSourceRule {
    pub rule_check: String,
    pub rule_id: String,
    pub message: String,
    pub left: String,
    pub right: String,
    pub table: String,
    /// The other tables of the step: where the second number may be.
    pub other_tables: Vec<String>,
}

/// The SQL that closes the facts of a step: its `sql`, or for a step of named `queries` the one the
/// selector names (`[step, data, results, facts, value]`) and else the last.
fn facts_sql(step: &Json, selector: &[Json]) -> String {
    if let Some(sql) = step.get("sql").and_then(Json::as_str) {
        return sql.to_owned();
    }
    let queries = step.get("queries").and_then(Json::as_array).map(Vec::as_slice).unwrap_or_default();
    let named = selector.iter().filter_map(Json::as_str).skip_while(|part| *part != "results").nth(1);
    let query = queries
        .iter()
        .find(|query| named.is_some() && query.get("name").and_then(Json::as_str) == named)
        .or_else(|| queries.last());
    query.and_then(|query| query.get("sql")).and_then(Json::as_str).unwrap_or_default().to_owned()
}

/// The rules of `flow_yaml` that compare two facts that come from one table; empty when the sources
/// cannot be told.
pub(super) fn one_source_rules(flow_yaml: &str) -> Vec<OneSourceRule> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    let mut found = Vec::new();
    for rule_check in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check")) {
        let Some(values) = rule_check.get("values").and_then(Json::as_object) else { continue };
        for rule in rule_check.get("rules").and_then(Json::as_array).into_iter().flatten() {
            let Some(when) = rule.get("when").and_then(Json::as_str) else { continue };
            let mut sides: Vec<(Vec<FactPath>, Vec<FactPath>)> =
                comparisons(when).into_iter().map(|(left, right)| (vec![left], vec![right])).collect();
            sides.extend(attribute_sums(when));
            for (lefts, rights) in sides {
                let alias = &lefts[0].alias;
                if !values.contains_key(alias) || lefts.iter().chain(&rights).any(|fact| fact.alias != *alias) {
                    continue;
                }
                let Some(step_id) = values[alias].as_array().and_then(|path| path.first()).and_then(Json::as_str)
                else {
                    continue;
                };
                let Some(step) = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(step_id))
                else {
                    continue;
                };
                if step.get("type").and_then(Json::as_str) != Some("duckdb.query") {
                    continue;
                }
                let closing_sql = facts_sql(step, values[alias].as_array().map_or(&[][..], Vec::as_slice));
                let Some(lineage) = Lineage::of(step, &closing_sql) else { continue };
                let facts = entries(&closing_sql);
                let sources_of = |fact: &FactPath| -> BTreeSet<String> {
                    let Some((_, expression)) = facts.iter().find(|(name, _)| *name == fact.key) else {
                        return BTreeSet::new();
                    };
                    // A fact built from its own subquery (`(SELECT sum(x) FROM country_check)`) reads the
                    // sources of that subquery, not every source of the closing SQL.
                    let own = parse_query(expression);
                    // A field of an object fact: the expression the field is given by, in that subquery.
                    let wanted = match &fact.field {
                        Some(field) => entries(expression)
                            .into_iter()
                            .find(|(name, _)| name == field)
                            .map_or_else(|| expression.clone(), |(_, field_expression)| field_expression),
                        None => expression.clone(),
                    };
                    references(&tokenize(&wanted))
                        .iter()
                        .flat_map(|reference| lineage.fact_column(&own, reference))
                        .collect()
                };
                let (a, b): (BTreeSet<String>, BTreeSet<String>) =
                    (lefts.iter().flat_map(&sources_of).collect(), rights.iter().flat_map(&sources_of).collect());
                if a.len() == 1 && a == b {
                    let table = a.iter().next().cloned().unwrap_or_default();
                    let other_tables = lineage.tables.iter().filter(|name| **name != table).cloned().collect();
                    let written =
                        |facts: &[FactPath]| facts.iter().map(FactPath::written).collect::<Vec<_>>().join(" + ");
                    found.push(OneSourceRule {
                        rule_check: rule_check.get("id").and_then(Json::as_str).unwrap_or("?").to_owned(),
                        rule_id: rule.get("id").and_then(Json::as_str).unwrap_or("?").to_owned(),
                        message: rule.get("message").and_then(Json::as_str).unwrap_or_default().to_owned(),
                        left: written(&lefts),
                        right: written(&rights),
                        table,
                        other_tables,
                    });
                }
            }
        }
    }
    found.dedup();
    found
}

/// The problem to send back when a rule compares two facts that come from one table; `None`
/// otherwise, also when the sources cannot be told.
pub(super) fn rule_compares_one_source(flow_yaml: &str) -> Option<String> {
    let problems: Vec<String> = one_source_rules(flow_yaml)
        .into_iter()
        .map(|found| {
            let others = if found.other_tables.is_empty() {
                String::new()
            } else {
                format!(
                    " The other tables of this step are {}: if one of them holds the second number, compute it from there.",
                    found.other_tables.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
                )
            };
            format!(
                "rule `{}` compares `{}` with `{}`, and both are computed from the table `{}` alone: {ONE_SOURCE_MARK} \
                 can never fail. Compute the second number from the other source the person named (its own table, \
                 with its own query: a summary sheet a step reads is a table of this step too, `rows: \"{{{{#<read \
                 step>.data.rows#}}}}\"`, `.data.facts` for a blocks step) and compare the two.{others} A file the \
                 person attached counts as named: look for the number in its sheets first. If none of them holds \
                 that number, do not invent one: leave the rule out, say in your opening sentence that the check \
                 could not be made, and ask under Questions which sheet or column holds the second number",
                found.rule_id, found.left, found.right, found.table
            )
        })
        .collect();
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// `flow_yaml` without the rules that compare a table with itself, and what was left out. A rule
/// check left with no rule keeps its rules (nothing is dropped from it), and `None` when nothing
/// could be dropped. The draft cannot fail such a rule, so leaving it out loses no check; the
/// person is told what was not compared.
pub(super) fn drop_one_source_rules(flow_yaml: &str) -> Option<(String, Vec<OneSourceRule>)> {
    let offending = one_source_rules(flow_yaml);
    if offending.is_empty() {
        return None;
    }
    let mut document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let nodes = document.pointer_mut("/graph/nodes")?.as_array_mut()?;
    let mut dropped = Vec::new();
    for found in offending {
        let Some(rules) = nodes
            .iter_mut()
            .find(|node| node.get("id").and_then(Json::as_str) == Some(found.rule_check.as_str()))
            .and_then(|node| node.get_mut("rules"))
            .and_then(Json::as_array_mut)
        else {
            continue;
        };
        let wanted = |rule: &Json| rule.get("id").and_then(Json::as_str) == Some(found.rule_id.as_str());
        if rules.len() < 2 || !rules.iter().any(wanted) {
            continue;
        }
        rules.retain(|rule| !wanted(rule));
        dropped.push(found);
    }
    if dropped.is_empty() {
        return None;
    }
    let yaml = serde_saphyr::to_string(&document).ok()?;
    Some((yaml, dropped))
}

/// The parts of a sum a rule's message states: "Total Email + WA does not equal the CRM total" gives
/// `email` and `wa`.
fn stated_parts(text: &str) -> Option<(String, String)> {
    let sum = Regex::new(r"(?i)\b([a-z][a-z0-9_]+)\s*(?:\+|\bplus\b)\s*([a-z][a-z0-9_]+)\b").ok()?;
    let found = sum.captures(text)?;
    Some((found[1].to_lowercase(), found[2].to_lowercase()))
}

/// The problem to send back when a rule says it checks a sum ("Email + WA equals the CRM total")
/// but its condition compares one part with another part or with the total: the shape of the
/// check is wrong whatever the sources are. `None` when the condition adds the parts itself, or the
/// facts it compares name neither part alone.
pub(super) fn rule_compares_parts_not_their_sum(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for rule_check in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check")) {
        for rule in rule_check.get("rules").and_then(Json::as_array).into_iter().flatten() {
            let Some(when) = rule.get("when").and_then(Json::as_str) else { continue };
            let message = rule.get("message").and_then(Json::as_str).unwrap_or_default();
            let Some((first, second)) = stated_parts(message) else { continue };
            // The condition adds the parts itself.
            if when.contains('+') {
                continue;
            }
            let pairs = comparisons(when);
            if pairs.is_empty() && attribute_sums(when).is_none() {
                // A condition on one number (`item.email_wa_total < 0`) checks no sum against anything.
                let rule_id = rule.get("id").and_then(Json::as_str).unwrap_or("?");
                problems.push(format!(
                    "rule `{rule_id}` says it checks the sum \"{message}\" but its condition `{when}` compares no \
                     two numbers, so it can never tell whether the sum matches. Compute the sum of `{first}` and \
                     `{second}` as one fact and compare it with the total of the other source the person named \
                     (`facts.a != facts.b`). If none of the files the person attached holds that total, do not \
                     invent one: leave the rule out, say in your opening sentence that the check could not be \
                     made, and ask under Questions which sheet or column holds the total"
                ));
                continue;
            }
            let names_one_part = |fact: &FactPath| {
                let name = fact.name().to_lowercase();
                name.contains(&first) != name.contains(&second)
            };
            let Some((left, right)) = pairs.iter().find(|(left, right)| names_one_part(left) || names_one_part(right))
            else {
                continue;
            };
            let rule_id = rule.get("id").and_then(Json::as_str).unwrap_or("?");
            problems.push(format!(
                "rule `{rule_id}` says it checks the sum \"{message}\" but compares `{}` with `{}`: a part \
                 against a part or against the total, not the sum of the two parts against the total of the \
                 other source. Compute the sum of `{first}` and `{second}` (in the SQL as one fact, or `a + b` \
                 in the condition) and compare it with the total of the other source the person named. If \
                 none of the files the person attached holds that total, do not invent one: \
                 leave the rule out, say in your opening sentence that the check could not be made, and ask \
                 under Questions which sheet or column holds the total",
                left.written(),
                right.written()
            ));
        }
    }
    problems.dedup();
    (!problems.is_empty()).then(|| problems.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The draft of the retest: Email + WA and CRM both from the transactions (`raw`).
    const ONE_TABLE: &str = r#"
graph:
  nodes:
    - id: compute_checks
      type: duckdb.query
      tables:
        raw: { path: "uploads/{{#start.raw#}}" }
        crm: { rows: "{{#read_crm.data.rows#}}" }
      queries:
        - name: raw_country
          sql: |-
            SELECT LOWER(Country) AS country,
                   SUM(CASE WHEN Email_delivered THEN 1 ELSE 0 END) AS email_delivered,
                   SUM(CASE WHEN Automation_wa THEN 1 ELSE 0 END) AS wa_delivered,
                   SUM(CASE WHEN CRM THEN 1 ELSE 0 END) AS crm_rows
            FROM raw GROUP BY LOWER(Country)
        - name: crm_country
          sql: |-
            SELECT LOWER(Country) AS country, SUM("Total CRM") AS crm_total FROM crm GROUP BY LOWER(Country)
        - name: country_check
          sql: |-
            SELECT COALESCE(r.country, c.country) AS country,
                   COALESCE(r.crm_rows, 0) AS raw_crm_rows,
                   COALESCE(r.email_delivered, 0) + COALESCE(r.wa_delivered, 0) AS raw_email_wa_total,
                   COALESCE(c.crm_total, 0) AS crm_total
            FROM raw_country r FULL OUTER JOIN crm_country c ON r.country = c.country
      sql: |-
        SELECT {
          'raw_total_email_wa': COALESCE(SUM(raw_email_wa_total), 0),
          'raw_total_crm': COALESCE(SUM(raw_crm_rows), 0),
          'summary_total_crm': COALESCE(SUM(crm_total), 0)
        } AS value FROM country_check
    - id: qc
      type: rule-check
      values: { facts: [compute_checks, data, value] }
      rules:
        - { id: same_source, when: "facts.raw_total_email_wa != facts.raw_total_crm", severity: error, message: m }
        - { id: two_sources, when: "facts.raw_total_email_wa != facts.summary_total_crm", severity: error, message: m }
"#;

    #[test]
    fn a_rule_that_names_a_sum_but_compares_no_two_numbers_is_sent_back() {
        let flow = ONE_TABLE.replace(
            "when: \"facts.raw_total_email_wa != facts.raw_total_crm\", severity: error, message: m",
            "for_each: facts.countries, when: \"item.email_wa_total < 0\", severity: error, message: \"Email + WA looks odd\"",
        );
        let problem = rule_compares_parts_not_their_sum(&flow).unwrap();
        assert!(problem.contains("rule `same_source`") && problem.contains("compares no two numbers"), "{problem}");
        // A rule that compares the sum with a total is left alone.
        assert_eq!(rule_compares_parts_not_their_sum(ONE_TABLE), None);
    }

    #[test]
    fn a_rule_comparing_a_table_with_itself_is_sent_back() {
        let problem = rule_compares_one_source(ONE_TABLE).unwrap();
        assert!(problem.contains("rule `same_source`") && problem.contains("table `raw` alone"), "{problem}");
        assert!(problem.contains("ask under Questions"), "{problem}");
    }

    #[test]
    fn a_rule_between_two_tables_passes() {
        assert!(!rule_compares_one_source(ONE_TABLE).unwrap().contains("two_sources"));
        let only_two = ONE_TABLE.replace(
            "        - { id: same_source, when: \"facts.raw_total_email_wa != facts.raw_total_crm\", severity: error, message: m }\n",
            "",
        );
        assert_eq!(rule_compares_one_source(&only_two), None);
    }

    #[test]
    fn a_rule_that_is_not_a_comparison_of_two_facts_is_not_judged() {
        let other = ONE_TABLE.replace("facts.raw_total_email_wa != facts.raw_total_crm", "facts.raw_total_crm == 0");
        assert_eq!(rule_compares_one_source(&other), None);
    }

    #[test]
    fn facts_that_cannot_be_traced_are_not_judged() {
        let untraceable = ONE_TABLE.replace("tables:\n        raw:", "tables:\n        other:");
        // `raw` is no table any more: the sources of both keys are unknown.
        assert_eq!(rule_compares_one_source(&untraceable), None);
    }

    #[test]
    fn the_entries_of_the_object_are_read_at_the_top_level() {
        let found = entries("SELECT {'a': SUM(x), 'b': list({'c': 1, 'd': 2}), 'it''s': 3} AS v FROM t");
        let keys: Vec<&str> = found.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["a", "b", "it's"]);
        assert_eq!(found[1].1, "list({'c': 1, 'd': 2})");
    }

    /// The draft of the fourth retest (p1): the totals are subqueries of one closing SELECT, and the
    /// CRM summary the person meant is read by a step but is not a table of the SQL.
    #[test]
    fn totals_built_as_subqueries_of_one_table_are_found_out() {
        let problem = rule_compares_one_source(include_str!("eval4_fixtures/p1-eval4.yaml")).unwrap();
        assert!(
            problem.contains("rule `mismatch_total` compares `facts.total_wa` with `facts.total_crm`"),
            "{problem}"
        );
        assert!(
            problem.contains("the table `raw` alone") && problem.contains("a summary sheet a step reads"),
            "{problem}"
        );
    }

    /// The draft of the fifth retest (p1): the totals are the fields of one object fact, and the
    /// rule compares email with WA, then email with the CRM column of the same transactions.
    const P1_EVAL5: &str = include_str!("eval5_fixtures/p1-eval5.yaml");

    #[test]
    fn the_fields_of_an_object_fact_are_traced_to_their_table() {
        let problem = rule_compares_one_source(P1_EVAL5).unwrap();
        assert!(
            problem.contains(
                "rule `mismatch_email_wa` compares `facts.raw_totals.total_email` with `facts.raw_totals.total_wa`"
            ),
            "{problem}"
        );
        assert!(problem.contains("the table `raw` alone"), "{problem}");
    }

    /// The p1 draft of the eighth retest: `source_mismatch` compares two totals of the transactions,
    /// and the model sent it back unchanged seven times.
    const P1_EVAL8: &str = include_str!("eval8_fixtures/p1-eval8.yaml");

    #[test]
    fn the_rule_of_the_eighth_retest_is_found_with_the_other_tables_of_the_step() {
        let found = one_source_rules(P1_EVAL8);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].rule_check.as_str(), found[0].rule_id.as_str()), ("rules", "source_mismatch"));
        assert_eq!(found[0].table, "raw");
        assert_eq!(found[0].other_tables, ["crm_blocks", "seg", "sku", "uplift"]);
        let problem = rule_compares_one_source(P1_EVAL8).unwrap();
        assert!(problem.contains(ONE_SOURCE_MARK), "{problem}");
        assert!(problem.contains("`crm_blocks`, `seg`, `sku`, `uplift`"), "{problem}");
        // The attached files are not asked for again: the sheet or column is.
        assert!(problem.contains("which sheet or column holds the second number"), "{problem}");
        assert!(!problem.contains("which file"), "{problem}");
    }

    #[test]
    fn the_rule_that_compares_a_table_with_itself_is_dropped_and_the_others_stay() {
        let (mended, dropped) = drop_one_source_rules(P1_EVAL8).unwrap();
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].message, "Total Email + WA tidak sama dengan total CRM. Angka sumber perlu diperiksa.");
        assert!(!mended.contains("source_mismatch"), "{mended}");
        assert!(mended.contains("no_countries") && mended.contains("missing_country"), "{mended}");
        assert_eq!(rule_compares_one_source(&mended), None);
        // The rest of the document is as it was.
        let before: Json = serde_saphyr::from_str(P1_EVAL8).unwrap();
        let after: Json = serde_saphyr::from_str(&mended).unwrap();
        assert_eq!(before["graph"]["edges"], after["graph"]["edges"]);
        assert_eq!(
            before["graph"]["nodes"].as_array().unwrap().len(),
            after["graph"]["nodes"].as_array().unwrap().len()
        );
        // Nothing to drop in what is already right.
        assert_eq!(drop_one_source_rules(&mended), None);
    }

    #[test]
    fn a_rule_check_that_would_be_left_with_no_rule_keeps_its_rule() {
        let only = ONE_TABLE.replace(
            "        - { id: two_sources, when: \"facts.raw_total_email_wa != facts.summary_total_crm\", severity: error, message: m }\n",
            "",
        );
        assert_ne!(only, ONE_TABLE);
        assert!(rule_compares_one_source(&only).is_some());
        assert_eq!(drop_one_source_rules(&only), None);
    }

    #[test]
    fn a_rule_that_compares_a_part_with_a_part_is_sent_back_for_its_shape() {
        let problem = rule_compares_parts_not_their_sum(P1_EVAL5).unwrap();
        assert!(problem.contains("rule `mismatch_email_wa` says it checks the sum"), "{problem}");
        assert!(problem.contains("Total Email + WA tidak sama dengan total CRM"), "{problem}");
        assert!(
            problem.contains("ask") && problem.contains("under Questions which sheet or column holds the total"),
            "{problem}"
        );
    }

    #[test]
    fn a_sum_compared_with_a_total_has_the_right_shape() {
        let adds = P1_EVAL5.replace(
            "facts.raw_totals.total_email != facts.raw_totals.total_wa or\n        facts.raw_totals.total_email != facts.raw_totals.total_crm",
            "facts.raw_totals.total_email + facts.raw_totals.total_wa != facts.crm_totals.total_crm",
        );
        assert_ne!(adds, P1_EVAL5, "the fixture's condition changed");
        assert_eq!(rule_compares_parts_not_their_sum(&adds), None);
        // The sum as one fact, named after both parts, against a total.
        let one_fact = adds.replace(
            "facts.raw_totals.total_email + facts.raw_totals.total_wa != facts.crm_totals.total_crm",
            "facts.raw_totals.email_wa_total != facts.crm_totals.total_crm",
        );
        assert_eq!(rule_compares_parts_not_their_sum(&one_fact), None);
        // A message that states no sum is not judged.
        let plain = P1_EVAL5.replace("Total Email + WA tidak sama dengan total CRM.", "Totals differ.");
        assert_eq!(rule_compares_parts_not_their_sum(&plain), None);
    }
}
