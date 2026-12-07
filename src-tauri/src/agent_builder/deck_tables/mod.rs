//! The tables of a deck that repeats a slide per country, filled from the blocks of the template workbook.
//!
//! The narrative map ([`super::deck_narrative_map`]) fills the overall paragraph of each country and
//! left every table of the deck as last month's: in four retests 0 of 625 table cells changed and the
//! builder asked "Which number goes in which table?" in every reply. The deck says what each table is
//! (its header and its row names), and the template workbook the person attached holds the same
//! tables as blocks (`excel-csv.extract_blocks` gives a block per country with its columns and rows)
//! under the same column names. So the app writes the rest of the map itself:
//!
//! - an `extract_blocks` step for each block sheet of the workbook no step reads yet;
//! - a `duckdb.query` step that finds, for each country of the deck, the block of the right name
//!   (the deck says it in a cell such as `AuroraRun.id`) among those that have the table's first
//!   data column, and gives each row of the deck table as a list of cells in the deck's column order;
//! - a map rule for the slides that have tables, one table rule per table of the deck.
//!
//! Nothing here knows a sheet, a brand or a column by name: the deck and the blocks name them.

use std::collections::BTreeSet;

use regex::Regex;
use serde_json::{json, Value as Json};

use super::deck_narrative_map::{family_of, map_of, narrative_items, Family};
use super::deck_places::deck_of;
use super::file_structure::{DeckFacts, ExampleFileInfo, TableFacts};

const FILL: &str = "pptx-template.fill";
const BLOCKS: &str = "excel-csv.extract_blocks";
const STEP_ID: &str = "deck_tables";

/// One table of a country's slide: where its row names and values are, and what they are called.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TableSpec {
    /// 1-based column of the row names and of the first value.
    label_column: usize,
    first_column: usize,
    /// The header of each value column, from `first_column` on.
    headers: Vec<String>,
    /// The row names in the deck, in order.
    rows: Vec<String>,
}

fn spec_of(table: &TableFacts) -> Option<TableSpec> {
    let label = table.label_column()?;
    let header = table.cells.first()?;
    let headers: Vec<String> =
        header.iter().skip(label + 1).map(|cell| cell.trim().to_owned()).take_while(|cell| !cell.is_empty()).collect();
    let rows: Vec<String> = table.row_labels().iter().map(|row| (*row).to_owned()).collect();
    (!headers.is_empty() && !rows.is_empty()).then_some(TableSpec {
        label_column: label + 1,
        first_column: label + 2,
        headers,
        rows,
    })
}

/// What the deck says of its country slides: the tables of the first one, and for each code the name of
/// its block (a cell of its tables such as `AuroraRun.id`).
struct Plan {
    tables: Vec<TableSpec>,
    countries: Vec<(String, String)>,
}

fn plan_of(deck: &DeckFacts, family: &Family) -> Option<Plan> {
    let mut tables: Vec<TableSpec> = Vec::new();
    let mut countries = Vec::new();
    for code in &family.codes {
        let title = family.title.replace("{{code}}", code);
        let Some(slide) =
            deck.slides.iter().find(|slide| slide.title.as_deref() == Some(title.as_str()) && !slide.tables.is_empty())
        else {
            continue;
        };
        let specs: Vec<TableSpec> = slide.tables.iter().filter_map(spec_of).collect();
        if tables.is_empty() {
            tables = specs;
        } else if specs.len() != tables.len() || specs.iter().zip(&tables).any(|(a, b)| a.headers != b.headers) {
            continue;
        }
        // The block's name: a cell of the slide's tables that is a name with the code after a dot.
        let ending = format!(".{}", code.to_lowercase());
        let name = slide
            .tables
            .iter()
            .flat_map(|table| table.cells.iter().skip(1).flat_map(|row| row.iter().take(2)))
            .find(|cell| cell.trim().to_lowercase().ends_with(&ending) && !cell.contains(' '))
            .map(|cell| cell.trim().to_owned());
        if let Some(name) = name {
            countries.push((code.clone(), name));
        }
    }
    (!tables.is_empty() && !countries.is_empty()).then_some(Plan { tables, countries })
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The SQL that gives, for each country, each row of each deck table as a list of cells.
fn sql_of(plan: &Plan, blocks: &[String]) -> String {
    let union: Vec<String> = blocks
        .iter()
        .map(|table| {
            format!(
                "SELECT name, from_json(columns, '[\"VARCHAR\"]') AS columns, i, \
                 json_extract(rows, '$[' || (i - 1) || ']') AS j FROM (SELECT name, columns, rows FROM {table}) AS b, \
                 unnest(range(1, CAST(json_array_length(rows) AS BIGINT) + 1)) AS u(i)"
            )
        })
        .collect();
    let mut ctes = vec![format!("blk AS (\n    {}\n  )", union.join("\n    UNION ALL\n    "))];
    for (index, table) in plan.tables.iter().enumerate() {
        let first = &table.headers[0];
        let cells: Vec<String> = table.headers.iter().map(|header| quote(header)).collect();
        ctes.push(format!(
            "t{n} AS (\n    SELECT name, i,\n      lower(trim(coalesce(list_filter(list_reverse(list_transform(columns[1:list_position(columns, {first}) - 1], c -> json_extract_string(j, '$.\"' || c || '\"'))), v -> v IS NOT NULL AND try_cast(v AS DOUBLE) IS NULL)[1], ''))) AS label,\n      list_transform([{cells}], c -> try_cast(json_extract_string(j, '$.\"' || c || '\"') AS DOUBLE)) AS cells\n    FROM blk WHERE list_contains(columns, {first})\n  )",
            n = index + 1,
            first = quote(first),
            cells = cells.join(", ")
        ));
    }
    let mut columns = Vec::new();
    let mut fields = Vec::new();
    for (index, table) in plan.tables.iter().enumerate() {
        let n = index + 1;
        let mut rows = Vec::new();
        for (row, label) in table.rows.iter().enumerate() {
            let wanted = label.trim().to_lowercase().replace('\'', "''");
            let mut pick = format!(
                "(SELECT cells FROM t{n} WHERE t{n}.name = c.df AND (label = '{wanted}' OR label LIKE '{wanted} %') ORDER BY i LIMIT 1)"
            );
            if row == 0 {
                pick = format!("coalesce({pick}, (SELECT cells FROM t{n} WHERE t{n}.name = c.df AND i = 1))");
            }
            columns.push(format!("{pick} AS t{n}_r{row}"));
            rows.push(format!("'r{row}': t{n}_r{row}"));
        }
        fields.push(format!("'t{n}': {{{}}}", rows.join(", ")));
    }
    let values: Vec<String> =
        plan.countries.iter().map(|(code, name)| format!("({}, {})", quote(code), quote(name))).collect();
    format!(
        "WITH {ctes},\ncc AS (\n    SELECT c.code, c.df,\n      {columns}\n    FROM (VALUES {values}) AS c(code, df)\n  )\nSELECT {{\n  'deck_tables': (SELECT list({{'code': code, {fields}}}) FROM cc)\n}} AS value",
        ctes = ctes.join(",\n  "),
        columns = columns.join(",\n      "),
        values = values.join(", "),
        fields = fields.join(", ")
    )
}

/// The table rules of the map: one rule over the countries for the slides that hold tables.
fn rule_of(plan: &Plan, family: &Family) -> Json {
    let tables: Vec<Json> = plan
        .tables
        .iter()
        .enumerate()
        .map(|(index, table)| {
            let rows: serde_json::Map<String, Json> = table
                .rows
                .iter()
                .enumerate()
                .map(|(row, label)| {
                    (label.clone(), json!({ "values": format!("{{{{t{}.r{row}}}}}", index + 1), "required": false }))
                })
                .collect();
            json!({
                "find": { "contains": table.headers[0] },
                "label_column": table.label_column,
                "first_column": table.first_column,
                "rows": rows,
                "required": false
            })
        })
        .collect();
    json!({
        "name": "tables of each country",
        "for_each": "deck_tables",
        "label": "{{code}}",
        "match": { "title": family.title, "has_table": true },
        "required": false,
        "tables": tables
    })
}

fn input_of_workbook(nodes: &[Json], workbook: &ExampleFileInfo) -> Option<String> {
    let name = workbook.name.to_lowercase();
    let from_label = nodes
        .iter()
        .find(|node| node.get("type").and_then(Json::as_str) == Some("start"))
        .and_then(|start| start.get("variables")?.as_array())
        .and_then(|variables| {
            variables.iter().find(|entry| {
                entry.get("label").and_then(Json::as_str).is_some_and(|label| label.to_lowercase().contains(&name))
            })
        })
        .and_then(|entry| entry.get("variable")?.as_str().map(str::to_owned));
    from_label.or_else(|| {
        // A step that reads a sheet of this workbook names the input too.
        let reads = Regex::new(r"\{\{#start\.(\w+)#\}\}").ok()?;
        nodes
            .iter()
            .filter(|node| node.get("type").and_then(Json::as_str).is_some_and(|kind| kind.starts_with("excel-csv.")))
            .filter(|node| {
                node.get("sheet").and_then(Json::as_str).is_some_and(|sheet| workbook.sheets.iter().any(|s| s == sheet))
            })
            .find_map(|node| reads.captures(node.get("input")?.as_str()?).map(|found| found[1].to_owned()))
    })
}

/// `flow_yaml` with the tables of the deck filled from the template workbook, for each fill step whose
/// map is the app's narrative map over a deck that repeats a slide per country and has tables. Returned
/// as it is when nothing applies, and when it was done already.
pub(super) fn add_table_fill(flow_yaml: String, files: &[ExampleFileInfo]) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    if nodes.iter().any(|node| node.get("id").and_then(Json::as_str) == Some(STEP_ID)) {
        return flow_yaml;
    }
    let mut narrative: Option<(String, String)> = None;
    let Some(fill_id) =
        nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)).find_map(|step| {
            let deck = deck_of(step, nodes, files)?;
            let family = family_of(deck.deck_facts.as_ref()?)?;
            let found = narrative_items(step)?;
            (step.pointer("/map/slides/0") == map_of(&family, &found.1).pointer("/slides/0")
                || super::deck_narrative_map::rule_is_the_narrative_rule(
                    step.pointer("/map/slides/0"),
                    &family,
                    &found.1,
                ))
            .then(|| {
                narrative = Some(found);
                step.get("id")?.as_str().map(str::to_owned)
            })?
        })
    else {
        return flow_yaml;
    };
    let Some(step) = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(fill_id.as_str())) else {
        return flow_yaml;
    };
    let Some(deck) = deck_of(step, nodes, files) else { return flow_yaml };
    let Some(facts) = deck.deck_facts.as_ref() else { return flow_yaml };
    let Some(family) = family_of(facts) else { return flow_yaml };
    let Some(plan) = plan_of(facts, &family) else { return flow_yaml };

    // The blocks the workbooks have: a step that reads each block sheet.
    let mut block_ids: Vec<String> = Vec::new();
    let mut new_steps: Vec<Json> = Vec::new();
    let mut taken: BTreeSet<String> =
        nodes.iter().filter_map(|node| node.get("id")?.as_str().map(str::to_owned)).collect();
    for workbook in files.iter().filter(|file| !file.extract_sheets.is_empty()) {
        let Some(input) = input_of_workbook(nodes, workbook) else { continue };
        let reference = format!("uploads/{{{{#start.{input}#}}}}");
        for sheet in &workbook.extract_sheets {
            let existing = nodes.iter().find(|node| {
                node.get("type").and_then(Json::as_str) == Some(BLOCKS)
                    && node.get("sheet").and_then(Json::as_str) == Some(sheet.sheet.as_str())
                    && node
                        .get("input")
                        .and_then(Json::as_str)
                        .is_some_and(|text| text.contains(&format!("start.{input}#")))
            });
            if let Some(id) = existing.and_then(|node| node.get("id")?.as_str()) {
                block_ids.push(id.to_owned());
                continue;
            }
            let mut id = format!("deck_blocks_{}", new_steps.len() + 1);
            while taken.contains(&id) {
                id.push('_');
            }
            taken.insert(id.clone());
            new_steps.push(json!({
                "id": id,
                "type": BLOCKS,
                "title": format!("Read the blocks of {}", sheet.sheet),
                "input": reference,
                "sheet": sheet.sheet,
                "name_from": sheet.name_from,
            }));
            block_ids.push(id);
        }
    }
    if block_ids.is_empty() {
        return flow_yaml;
    }
    let tables: serde_json::Map<String, Json> = block_ids
        .iter()
        .enumerate()
        .map(|(index, id)| (format!("blocks_{}", index + 1), json!({ "rows": format!("{{{{#{id}.data.facts#}}}}") })))
        .collect();
    let names: Vec<String> = (1..=block_ids.len()).map(|index| format!("blocks_{index}")).collect();
    let query = json!({
        "id": STEP_ID,
        "type": "duckdb.query",
        "title": "Find the numbers of the deck tables",
        "tables": tables,
        "sql": sql_of(&plan, &names),
    });

    let Some(fill) = nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(fill_id.as_str()))
    else {
        return flow_yaml;
    };
    if let Some(values) = fill.get_mut("values").and_then(Json::as_object_mut) {
        values.insert("deck_tables".to_owned(), json!(format!("{{{{#{STEP_ID}.data.value.deck_tables#}}}}")));
    } else {
        fill["values"] = json!({ "deck_tables": format!("{{{{#{STEP_ID}.data.value.deck_tables#}}}}") });
    }
    if let Some(slides) = fill.pointer_mut("/map/slides").and_then(Json::as_array_mut) {
        slides.push(rule_of(&plan, &family));
    }
    // The names the narrative writes an entry for are the deck's own, not every block of the sheet (which
    // holds the blocks of other brands the deck has no slide for).
    let names = plan.countries.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(", ");
    let names = format!("{names} {}", super::block_checks::DECK_NAMES_MARK);
    if let Some((narrative, _)) = narrative {
        if let (Some(step), Ok(reference)) = (
            nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(narrative.as_str())),
            Regex::new(r"\{\{#\w+\.data\.names#\}\}"),
        ) {
            for message in step.get_mut("prompt_template").and_then(Json::as_array_mut).into_iter().flatten() {
                let Some(text) = message.get("text").and_then(Json::as_str) else { continue };
                let replaced = reference.replace_all(text, names.as_str()).into_owned();
                if replaced != text {
                    message["text"] = json!(replaced);
                }
            }
        }
    }
    let chain: Vec<String> = new_steps.iter().filter_map(|step| step["id"].as_str().map(str::to_owned)).collect();
    nodes.extend(new_steps);
    nodes.push(query);

    // The chain sits in front of the fill step: every edge into it goes to the first step of the chain.
    let first = chain.first().cloned().unwrap_or_else(|| STEP_ID.to_owned());
    let Some(edges) = document.get_mut("graph").and_then(|graph| graph.get_mut("edges")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    for edge in edges.iter_mut() {
        if edge.get("target").and_then(Json::as_str) == Some(fill_id.as_str()) {
            edge["target"] = json!(first);
        }
    }
    let mut path = chain;
    path.push(STEP_ID.to_owned());
    path.push(fill_id);
    for pair in path.windows(2) {
        edges.push(json!({ "source": pair[0], "target": pair[1] }));
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("the tables of the deck are now filled from the blocks of the template workbook");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding the table fill: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests;
