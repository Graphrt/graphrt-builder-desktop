//! Shapes small models get wrong in a draft, mended without a repair round.
//!
//! Measured with gpt-4o-mini on the owner's job (scrape businesses, greet each one) and its
//! follow-up change, most failed builds ran out of repair rounds on one of these, the
//! model repeating the same shape after every repair request:
//!
//! - a `template-transform` written with graph references (`{{#each.item.name#}}`), which
//!   its Jinja template cannot parse ("unexpected character");
//! - a selector with a dotted name (`[find.json.results, phone]`) or a number in it
//!   (`[find, json, results, 0, phone]`);
//! - an iteration body wired from the container (`each -> each_start`) instead of from its
//!   `iteration-start`, a body step left without `parent`, or a body step leading out of
//!   the body ("edge crosses scopes");
//! - an iteration's `output_selector` copied from the guide (`[send, status_code]`) naming a
//!   step the draft does not have.
//!
//! Each fix only applies when the meaning is plain; anything else is left for graphrt's
//! check and the repair round.

use std::collections::{BTreeSet, HashMap};

use regex::Regex;
use serde_json::{json, Value as Json};

/// Keys whose value is one selector (a list of names).
const SELECTOR_KEYS: &[&str] =
    &["value_selector", "iterator_selector", "output_selector", "variable_selector", "query_variable_selector"];

/// Container node types and the type of their body entry.
const CONTAINERS: &[(&str, &str)] = &[("iteration", "iteration-start"), ("loop", "loop-start")];

/// `flow_yaml` with the shapes above mended; returned as it is when nothing applies or it
/// does not parse.
pub(super) fn tidy(flow_yaml: String) -> String {
    let Ok(mut document) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let mut changed = fix_selectors(&mut document);
    if let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(Json::as_array_mut) {
        for node in nodes.iter_mut() {
            changed |= template_references(node);
            changed |= template_step_roots(node);
        }
    }
    changed |= body_scopes(&mut document);
    changed |= question_handles(&mut document);
    if !changed {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&document) {
        Ok(yaml) => yaml,
        Err(error) => {
            log::warn!("could not write the document back after mending its shape: {error}");
            flow_yaml
        }
    }
}

/// Text keys whose plain (unquoted) value a model writes with `: ` inside.
const TEXT_KEYS: &str =
    "text|prompt|template|answer|value|query|description|title|label|instruction|system_prompt|placeholder";

/// `written` with each plain text value that breaks the YAML (`text: Ringkas ini: {{#a.b#}}`,
/// "mapping values are not allowed") written in double quotes; returned as it is when it
/// already parses, or when quoting does not make it parse.
/// `fields: [items[*].status]` written in a flow list: `*` starts an alias and `[` a nested list in YAML, so the whole
/// document (or a patch, round 32's p2) does not read. Each item of such a list is quoted: `["items[*].status"]`.
pub(super) fn quote_selector_lists(written: String) -> String {
    // A document that reads is left as it is: `facts: [[numbers, data, value]]` is a right nested list.
    if serde_saphyr::from_str::<Json>(&written).is_ok() {
        return written;
    }
    let mut changed = false;
    let lines: Vec<String> = written
        .lines()
        .map(|line| {
            let Some((head, rest)) = line.split_once(": [") else { return line.to_owned() };
            let Some(inner) = rest.trim_end().strip_suffix(']') else { return line.to_owned() };
            if !(inner.contains('*') || inner.contains('[')) || inner.contains('"') || inner.contains('\'') {
                return line.to_owned();
            }
            // Items split at the commas outside brackets.
            let mut items = Vec::new();
            let (mut depth, mut current) = (0_i32, String::new());
            for character in inner.chars() {
                match character {
                    '[' => depth += 1,
                    ']' => depth -= 1,
                    ',' if depth == 0 => {
                        items.push(current.trim().to_owned());
                        current.clear();
                        continue;
                    }
                    _ => {}
                }
                current.push(character);
            }
            items.push(current.trim().to_owned());
            // Only an item that is a selector with `*` or a bracket inside is quoted; a nested list stays a list.
            let needs_quotes = |item: &String| {
                item.contains('*') || (item.contains('[') && !(item.starts_with('[') && item.ends_with(']')))
            };
            if depth != 0 || items.iter().any(String::is_empty) || !items.iter().any(needs_quotes) {
                return line.to_owned();
            }
            changed = true;
            let quoted: Vec<String> = items
                .iter()
                .map(|item| if needs_quotes(item) { format!("\"{item}\"") } else { item.clone() })
                .collect();
            format!("{head}: [{}]", quoted.join(", "))
        })
        .collect();
    if !changed {
        return written;
    }
    let mut mended = lines.join("\n");
    if written.ends_with('\n') {
        mended.push('\n');
    }
    mended
}

pub(super) fn quote_plain_text_values(written: String) -> String {
    if serde_saphyr::from_str::<Json>(&written).is_ok() {
        return written;
    }
    let line = Regex::new(&format!(r"^(\s*(?:-\s+)?(?:{TEXT_KEYS}):\s+)(.+?)\s*$")).expect("valid");
    let mut changed = false;
    let quoted: Vec<String> = written
        .lines()
        .map(|text| {
            let Some(found) = line.captures(text) else { return text.to_owned() };
            let value = &found[2];
            let structured = value.starts_with(['"', '\'', '[', '|', '>', '&', '*', '!', '#'])
                || (value.starts_with('{') && !value.starts_with("{{"));
            let breaks = value.contains(": ") || value.ends_with(':') || value.starts_with("{{");
            if structured || !breaks {
                return text.to_owned();
            }
            changed = true;
            format!("{}{}", &found[1], Json::String(value.to_owned()))
        })
        .collect();
    if !changed {
        return written;
    }
    let mut quoted = quoted.join("\n");
    if written.ends_with('\n') {
        quoted.push('\n');
    }
    if serde_saphyr::from_str::<Json>(&quoted).is_ok() {
        quoted
    } else {
        written
    }
}

/// Splits dotted names and writes numbers as names in every selector of `value`.
fn fix_selectors(value: &mut Json) -> bool {
    let mut changed = false;
    match value {
        Json::Object(fields) => {
            for (key, field) in fields.iter_mut() {
                if SELECTOR_KEYS.contains(&key.as_str()) {
                    if let Some(fixed) = fixed_selector(field) {
                        *field = fixed;
                        changed = true;
                        continue;
                    }
                }
                changed |= fix_selectors(field);
            }
        }
        Json::Array(items) => {
            for item in items {
                changed |= fix_selectors(item);
            }
        }
        _ => {}
    }
    changed
}

/// `selector` with dotted names split and numbers as names, or `None` when it needs neither
/// (or is not a list of plain names).
///
/// @example `[find.json.results, phone]` -> `[find, json, results, phone]`; `[find, json, 0]` -> `[find, json, "0"]`
fn fixed_selector(selector: &Json) -> Option<Json> {
    let parts = selector.as_array()?;
    let mut names = Vec::new();
    let mut changed = false;
    for part in parts {
        match part {
            Json::String(name) if name.contains('.') && !name.contains(char::is_whitespace) => {
                let split: Vec<&str> = name.split('.').collect();
                if split.iter().any(|piece| piece.is_empty()) {
                    return None;
                }
                names.extend(split.into_iter().map(|piece| Json::String(piece.to_owned())));
                changed = true;
            }
            Json::String(_) => names.push(part.clone()),
            Json::Number(number) => {
                names.push(Json::String(number.to_string()));
                changed = true;
            }
            _ => return None,
        }
    }
    changed.then_some(Json::Array(names))
}

/// A `template-transform` node's graph references (`{{#a.b#}}`) as Jinja: a reference into
/// one of its variables becomes that variable's path, any other one a new variable.
fn template_references(node: &mut Json) -> bool {
    if node.get("type").and_then(Json::as_str) != Some("template-transform") {
        return false;
    }
    let Some(template) = node.get("template").and_then(Json::as_str).map(str::to_owned) else { return false };
    let reference = Regex::new(r"\{\{#\s*([A-Za-z_][A-Za-z0-9_\-]*(?:\.[A-Za-z0-9_\-]+)*)\s*#\}\}").expect("valid");
    if !reference.is_match(&template) {
        return false;
    }
    let Some(fields) = node.as_object_mut() else { return false };
    let mut variables: Vec<Json> = fields.get("variables").and_then(Json::as_array).cloned().unwrap_or_default();
    let declared: HashMap<String, Json> = variables
        .iter()
        .filter_map(|variable| {
            Some((variable.get("variable")?.as_str()?.to_owned(), variable.get("value_selector")?.clone()))
        })
        .collect();
    let mut taken: BTreeSet<String> = declared.keys().cloned().collect();
    let mut unplaceable = false;
    let rewritten = reference.replace_all(&template, |found: &regex::Captures<'_>| {
        let path: Vec<&str> = found[1].split('.').collect();
        if declared.contains_key(path[0]) {
            return format!("{{{{ {} }}}}", jinja_path(path[0], &path[1..]));
        }
        if path.len() < 2 {
            unplaceable = true;
            return found[0].to_owned();
        }
        let selector = Json::Array(path.iter().map(|name| Json::String((*name).to_owned())).collect());
        let existing = variables.iter().find(|variable| variable.get("value_selector") == Some(&selector));
        let name = match existing.and_then(|variable| variable.get("variable")).and_then(Json::as_str) {
            Some(name) => name.to_owned(),
            None => {
                let name = unique_name(&path, &taken);
                taken.insert(name.clone());
                variables.push(json!({ "variable": name, "value_selector": selector }));
                name
            }
        };
        format!("{{{{ {name} }}}}")
    });
    if unplaceable {
        return false;
    }
    let rewritten = rewritten.into_owned();
    fields.insert("template".into(), Json::String(rewritten));
    fields.insert("variables".into(), Json::Array(variables));
    true
}

/// A `template-transform` whose Jinja reads a variable as the output of the step it is named after:
/// `write_report.structured_output.items` with `write_report` bound to `[write_report, structured_output,
/// summary]` (a retest run stopped with "undefined value" at the approval text). Each such path
/// becomes a variable of its own bound to that path.
fn template_step_roots(node: &mut Json) -> bool {
    if node.get("type").and_then(Json::as_str) != Some("template-transform") {
        return false;
    }
    let Some(template) = node.get("template").and_then(Json::as_str).map(str::to_owned) else { return false };
    let Some(fields) = node.as_object_mut() else { return false };
    let mut variables: Vec<Json> = fields.get("variables").and_then(Json::as_array).cloned().unwrap_or_default();
    // (name, selector) of the variables bound to a path inside a step: [step, field, ...].
    let roots: Vec<(String, Vec<String>)> = variables
        .iter()
        .filter_map(|variable| {
            let name = variable.get("variable")?.as_str()?.to_owned();
            let selector: Vec<String> = variable
                .get("value_selector")?
                .as_array()?
                .iter()
                .filter_map(|part| part.as_str().map(str::to_owned))
                .collect();
            (selector.len() >= 2 && selector[0] == name).then_some((name, selector))
        })
        .collect();
    let mut taken: BTreeSet<String> =
        variables.iter().filter_map(|variable| variable.get("variable")?.as_str().map(str::to_owned)).collect();
    let mut rewritten = template.clone();
    let mut added: Vec<Json> = Vec::new();
    for (name, selector) in &roots {
        let Ok(use_of) = Regex::new(&format!(r"\b{}((?:\.[A-Za-z0-9_]+)+)", regex::escape(name))) else { continue };
        let current = rewritten.clone();
        let own = use_of.replace_all(&current, |found: &regex::Captures<'_>| {
            let rest: Vec<&str> = found[1].trim_start_matches('.').split('.').collect();
            if rest.first() != Some(&selector[1].as_str()) {
                return found[0].to_owned();
            }
            let mut path = vec![name.as_str()];
            path.extend(rest);
            let wanted = Json::Array(path.iter().map(|part| Json::String((*part).to_owned())).collect());
            let existing =
                variables.iter().chain(added.iter()).find(|variable| variable.get("value_selector") == Some(&wanted));
            match existing.and_then(|variable| variable.get("variable")).and_then(Json::as_str) {
                Some(existing) if existing != name => existing.to_owned(),
                _ => {
                    let fresh = unique_name(&path, &taken);
                    taken.insert(fresh.clone());
                    added.push(json!({ "variable": fresh, "value_selector": wanted }));
                    fresh
                }
            }
        });
        let next = own.into_owned();
        rewritten = next;
    }
    if rewritten == template {
        return false;
    }
    variables.extend(added);
    // A root variable nothing reads any more goes.
    variables.retain(|variable| {
        let Some(name) = variable.get("variable").and_then(Json::as_str) else { return true };
        !roots.iter().any(|(root, _)| root == name)
            || Regex::new(&format!(r"\b{}\b", regex::escape(name))).is_ok_and(|read| read.is_match(&rewritten))
    });
    fields.insert("template".into(), Json::String(rewritten));
    fields.insert("variables".into(), Json::Array(variables));
    true
}

/// `base` followed by `rest` as a Jinja expression: `item.name`, `rows[0]`.
fn jinja_path(base: &str, rest: &[&str]) -> String {
    let mut expression = base.to_owned();
    for name in rest {
        if name.chars().all(|character| character.is_ascii_digit()) {
            expression.push_str(&format!("[{name}]"));
        } else if name.chars().all(|character| character.is_ascii_alphanumeric() || character == '_') {
            expression.push_str(&format!(".{name}"));
        } else {
            expression.push_str(&format!("[\"{name}\"]"));
        }
    }
    expression
}

/// A Jinja name for the reference `path` that no other variable of the step has.
fn unique_name(path: &[&str], taken: &BTreeSet<String>) -> String {
    let joined: String = path
        .join("_")
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() { character } else { '_' })
        .collect();
    let base =
        if joined.starts_with(|character: char| character.is_ascii_digit()) { format!("v_{joined}") } else { joined };
    let mut name = base.clone();
    let mut number = 2;
    while taken.contains(&name) {
        name = format!("{base}_{number}");
        number += 1;
    }
    name
}

/// An edge out of a question (`human-input`) without a handle leaves through its first
/// action no other edge uses: graphrt has no default way out of a question ("has no handle
/// `source`"), and the first action is the one that goes on.
fn question_handles(document: &mut Json) -> bool {
    let actions_of: HashMap<String, Vec<String>> = document
        .pointer("/graph/nodes")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("human-input"))
        .filter_map(|node| {
            let id = node.get("id")?.as_str()?.to_owned();
            let actions = node
                .get("actions")?
                .as_array()?
                .iter()
                .filter_map(|action| action.get("id").and_then(Json::as_str).map(str::to_owned))
                .collect();
            Some((id, actions))
        })
        .collect();
    let Some(edges) = document.pointer_mut("/graph/edges").and_then(Json::as_array_mut) else { return false };
    let mut changed = false;
    for (question, actions) in &actions_of {
        let from_here = |edge: &Json| edge.get("source").and_then(Json::as_str) == Some(question.as_str());
        let used: Vec<String> = edges
            .iter()
            .filter(|edge| from_here(edge))
            .filter_map(|edge| edge.get("handle").and_then(Json::as_str).map(str::to_owned))
            .filter(|handle| handle != "source")
            .collect();
        let unhandled: Vec<usize> = edges
            .iter()
            .enumerate()
            .filter(|(_, edge)| {
                from_here(edge) && edge.get("handle").and_then(Json::as_str).is_none_or(|handle| handle == "source")
            })
            .map(|(index, _)| index)
            .collect();
        let [index] = unhandled.as_slice() else { continue };
        let Some(action) = actions.iter().find(|action| !used.contains(action)) else { continue };
        if let Some(fields) = edges[*index].as_object_mut() {
            fields.insert("handle".into(), Json::String(action.clone()));
            changed = true;
        }
    }
    changed
}

/// One edge of the graph.
#[derive(Debug, Clone, PartialEq)]
struct Edge {
    source: String,
    target: String,
}

/// Mends the body of each iteration or loop; see the module docs.
fn body_scopes(document: &mut Json) -> bool {
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else { return false };
    let Some(nodes) = graph.get("nodes").and_then(Json::as_array).cloned() else { return false };
    let Some(mut edges) = graph.get("edges").and_then(Json::as_array).cloned() else { return false };
    let text = |node: &Json, key: &str| node.get(key).and_then(Json::as_str).map(str::to_owned);
    let kind_of: HashMap<String, String> =
        nodes.iter().filter_map(|node| Some((text(node, "id")?, text(node, "type")?))).collect();
    let mut parent_of: HashMap<String, Option<String>> =
        nodes.iter().filter_map(|node| Some((text(node, "id")?, text(node, "parent")))).collect();
    let containers: Vec<(String, String)> = nodes
        .iter()
        .filter_map(|node| {
            let id = text(node, "id")?;
            let kind = text(node, "type")?;
            let (_, entry_kind) = CONTAINERS.iter().find(|(container, _)| *container == kind)?;
            let entry = nodes.iter().find(|candidate| {
                text(candidate, "type").as_deref() == Some(entry_kind)
                    && text(candidate, "parent").as_deref() == Some(id.as_str())
            })?;
            Some((id, text(entry, "id")?))
        })
        .collect();
    if containers.is_empty() {
        return false;
    }
    let edge_of = |edge: &Json| Some(Edge { source: text(edge, "source")?, target: text(edge, "target")? });
    let mut changed = false;
    let mut added: Vec<Edge> = Vec::new();
    for (container, entry) in &containers {
        let inside = |parent_of: &HashMap<String, Option<String>>, id: &str| {
            parent_of.get(id).and_then(Option::as_deref) == Some(container.as_str())
        };
        // The container wired to its own body: the body starts at its entry instead.
        let before = edges.len();
        let mut into_body = Vec::new();
        edges.retain(|edge| match edge_of(edge) {
            Some(Edge { source, target }) if &source == container && inside(&parent_of, &target) => {
                if &target != entry {
                    into_body.push(target);
                }
                false
            }
            _ => true,
        });
        changed |= edges.len() != before;
        let entry_leads = |edges: &[Json], added: &[Edge]| {
            edges.iter().filter_map(edge_of).chain(added.iter().cloned()).any(|edge| &edge.source == entry)
        };
        for target in into_body {
            if !entry_leads(&edges, &added) {
                added.push(Edge { source: entry.clone(), target });
            }
        }
        // Steps the entry leads to, or that read the current item, belong to the body.
        let reads_item = |id: &str| {
            nodes.iter().find(|node| text(node, "id").as_deref() == Some(id)).is_some_and(|node| {
                let written = node.to_string();
                ["item", "index"].iter().any(|name| {
                    written.contains(&format!("{{{{#{container}.{name}"))
                        || written.contains(&format!("[\"{container}\",\"{name}\""))
                })
            })
        };
        loop {
            let all: Vec<Edge> = edges.iter().filter_map(edge_of).chain(added.iter().cloned()).collect();
            let adopt: Vec<String> = all
                .iter()
                .filter(|edge| {
                    let target_kind = kind_of.get(&edge.target).map(String::as_str).unwrap_or_default();
                    let unplaced = parent_of.get(&edge.target).is_some_and(Option::is_none);
                    unplaced
                        && !["start", "end"].contains(&target_kind)
                        && !CONTAINERS.iter().any(|(kind, _)| *kind == target_kind)
                        && (&edge.source == entry || (inside(&parent_of, &edge.source) && reads_item(&edge.target)))
                })
                .map(|edge| edge.target.clone())
                .collect();
            if adopt.is_empty() {
                break;
            }
            for id in adopt {
                parent_of.insert(id, Some(container.clone()));
                changed = true;
            }
        }
        // A body step leading out of the body: the container leads there once the body is done.
        let mut leaving = Vec::new();
        edges.retain(|edge| match edge_of(edge) {
            Some(Edge { source, target })
                if inside(&parent_of, &source) && !inside(&parent_of, &target) && &target != container =>
            {
                leaving.push(target);
                false
            }
            _ => true,
        });
        added.retain(|edge| !(inside(&parent_of, &edge.source) && !inside(&parent_of, &edge.target)));
        if !leaving.is_empty() {
            changed = true;
            let all: Vec<Edge> = edges.iter().filter_map(edge_of).chain(added.iter().cloned()).collect();
            let container_leads_out =
                all.iter().any(|edge| &edge.source == container && !inside(&parent_of, &edge.target));
            if !container_leads_out {
                for target in leaving.into_iter().collect::<BTreeSet<_>>() {
                    added.push(Edge { source: container.clone(), target });
                }
            }
        }
    }
    edges.extend(added.into_iter().map(|edge| json!({ "source": edge.source, "target": edge.target })));
    let mut nodes = nodes;
    for node in nodes.iter_mut() {
        let Some(id) = text(node, "id") else { continue };
        let Some(fields) = node.as_object_mut() else { continue };
        if let Some(Some(parent)) = parent_of.get(&id) {
            if fields.get("parent").and_then(Json::as_str) != Some(parent.as_str()) {
                fields.insert("parent".into(), Json::String(parent.clone()));
            }
        }
    }
    changed |= mend_output_selectors(&mut nodes, &edges, &parent_of, &kind_of);
    if changed {
        graph.insert("nodes".into(), Json::Array(nodes));
        graph.insert("edges".into(), Json::Array(edges));
    }
    changed
}

/// The output a step's result is read from, for an iteration's `output_selector`.
fn main_output(kind: &str) -> Option<&'static str> {
    match kind {
        "llm" | "agent" | "tool" => Some("text"),
        "template-transform" => Some("output"),
        "http-request" => Some("status_code"),
        _ => None,
    }
}

/// An iteration whose `output_selector` names no step of its body, or is not a selector,
/// reads the last step of its body instead (when the body has one last step with an output).
fn mend_output_selectors(
    nodes: &mut [Json],
    edges: &[Json],
    parent_of: &HashMap<String, Option<String>>,
    kind_of: &HashMap<String, String>,
) -> bool {
    let mut changed = false;
    for node in nodes.iter_mut() {
        if node.get("type").and_then(Json::as_str) != Some("iteration") {
            continue;
        }
        let Some(id) = node.get("id").and_then(Json::as_str).map(str::to_owned) else { continue };
        let body: Vec<&String> = parent_of
            .iter()
            .filter(|(step, parent)| {
                parent.as_deref() == Some(id.as_str())
                    && kind_of.get(*step).is_some_and(|kind| !kind.ends_with("-start"))
            })
            .map(|(step, _)| step)
            .collect();
        let selector = node.get("output_selector").and_then(Json::as_array);
        let names_body_step = selector.is_some_and(|parts| {
            parts.len() >= 2 && parts[0].as_str().is_some_and(|first| body.iter().any(|step| step.as_str() == first))
        });
        if selector.is_none() || names_body_step {
            continue;
        }
        let leads_on = |step: &str| {
            edges.iter().any(|edge| {
                edge.get("source").and_then(Json::as_str) == Some(step)
                    && edge
                        .get("target")
                        .and_then(Json::as_str)
                        .is_some_and(|target| body.iter().any(|b| b.as_str() == target))
            })
        };
        let last: Vec<&&String> = body.iter().filter(|step| !leads_on(step)).collect();
        let [last] = last.as_slice() else { continue };
        let Some(output) = kind_of.get(last.as_str()).and_then(|kind| main_output(kind)) else { continue };
        if let Some(fields) = node.as_object_mut() {
            fields.insert("output_selector".into(), json!([last.as_str(), output]));
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The parts of a gpt-4o-mini draft every case shares: start, the search, the report.
    fn draft(body: &str, edges: &str) -> String {
        format!(
            "version: \"1\"
name: greet
env:
  - {{ name: GOOGLE_MAPS_API_KEY, type: secret }}
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: area, type: text-input, required: true }}
    - id: find
      type: http-request
      title: Cari bisnis
      method: get
      url: https://maps.googleapis.com/maps/api/place/textsearch/json
      params:
        - {{ key: query, value: \"bisnis di {{{{#start.area#}}}}\" }}
        - {{ key: key, value: \"{{{{#env.GOOGLE_MAPS_API_KEY#}}}}\" }}
{body}
    - id: report
      type: llm
      title: Tulis laporan
      model: {{ provider: openai, name: gpt-4o-mini }}
      prompt_template:
        - {{ role: user, text: \"Laporan: {{{{#find.json.results#}}}}\" }}
    - id: end
      type: end
      outputs:
        - {{ variable: summary, value_selector: [report, text] }}
  edges:
    - {{ source: start, target: find }}
{edges}
    - {{ source: report, target: end }}
"
        )
    }

    fn compiles(flow_yaml: &str) -> Result<(), String> {
        crate::flow::summarize_flow(flow_yaml).map(|_| ()).map_err(|error| format!("{error}\n{flow_yaml}"))
    }

    const LOOP_HEAD: &str = "    - id: each
      type: iteration
      title: Untuk setiap bisnis
      iterator_selector: [find, json, results]
      output_selector: [greet, text]
      is_parallel: false
    - id: each_start
      type: iteration-start
      parent: each";

    #[test]
    fn graph_references_in_a_template_become_its_variables() {
        let body = format!(
            "{LOOP_HEAD}
    - id: greet
      type: llm
      parent: each
      title: Tulis sapaan
      model: {{ provider: openai, name: gpt-4o-mini }}
      prompt_template:
        - {{ role: user, text: \"Sapa {{{{#each.item.name#}}}}\" }}
    - id: message
      type: template-transform
      parent: each
      template: \"Pesan untuk {{{{#each.item.name#}}}}: {{{{#greet.text#}}}} {{{{#biz.0.phone#}}}}\"
      variables:
        - {{ variable: biz, value_selector: [find, json, results] }}"
        );
        let edges = "    - { source: find, target: each }
    - { source: each_start, target: greet }
    - { source: greet, target: message }
    - { source: each, target: report }";
        let written = draft(&body, edges);
        assert!(compiles(&written).unwrap_err().contains("template"), "the draft as written fails");
        let mended = tidy(written);
        compiles(&mended).unwrap();
        assert!(mended.contains("Pesan untuk {{ each_item_name }}: {{ greet_text }} {{ biz[0].phone }}"), "{mended}");
    }

    #[test]
    fn a_body_wired_from_the_container_and_steps_without_a_parent_are_placed() {
        // gpt-4o-mini's follow-up: `each -> each_start`, the lookup per item without `parent`,
        // and the last body step leading on to the report.
        let body = format!(
            "{LOOP_HEAD}
    - id: greet
      type: http-request
      title: Ambil nomor telepon
      method: get
      url: https://maps.googleapis.com/maps/api/place/details/json
      params:
        - {{ key: place_id, value: \"{{{{#each.item.place_id#}}}}\" }}
        - {{ key: key, value: \"{{{{#env.GOOGLE_MAPS_API_KEY#}}}}\" }}"
        );
        let edges = "    - { source: find, target: each }
    - { source: each, target: each_start }
    - { source: each_start, target: greet }
    - { source: greet, target: report }";
        // The output selector copied from the guide names a step the draft does not have.
        let written =
            draft(&body, edges).replace("output_selector: [greet, text]", "output_selector: [send, status_code]");
        assert!(compiles(&written).is_err(), "the draft as written fails");
        let mended = tidy(written);
        compiles(&mended).unwrap();
        let document: Json = serde_saphyr::from_str(&mended).unwrap();
        let edges = document.pointer("/graph/edges").and_then(Json::as_array).unwrap();
        assert!(edges.contains(&json!({ "source": "each", "target": "report" })), "{mended}");
        assert!(!edges.contains(&json!({ "source": "each", "target": "each_start" })), "{mended}");
        let each = &document.pointer("/graph/nodes").and_then(Json::as_array).unwrap()[2];
        assert_eq!(each["output_selector"], json!(["greet", "status_code"]), "{mended}");
    }

    #[test]
    fn a_body_step_leading_out_of_the_body_is_dropped_when_the_container_already_leads_there() {
        let body = format!(
            "{LOOP_HEAD}
    - id: greet
      type: llm
      parent: each
      title: Tulis sapaan
      model: {{ provider: openai, name: gpt-4o-mini }}
      prompt_template:
        - {{ role: user, text: \"Sapa {{{{#each.item.name#}}}}\" }}
    - id: approve
      type: human-input
      parent: each
      prompt: \"Kirim? {{{{#greet.text#}}}}\"
      actions:
        - {{ id: send, title: Kirim }}
        - {{ id: skip, title: Lewati }}"
        );
        let edges = "    - { source: find, target: each }
    - { source: each_start, target: greet }
    - { source: greet, target: approve }
    - { source: approve, target: report, handle: send }
    - { source: each, target: report }";
        let written = draft(&body, edges);
        assert!(compiles(&written).unwrap_err().contains("crosses scopes"));
        let mended = tidy(written);
        compiles(&mended).unwrap();
        assert!(!mended.contains("source: approve"), "{mended}");
    }

    #[test]
    fn dotted_names_and_numbers_in_selectors_are_split_and_written_as_names() {
        let written = draft(
            "",
            "    - { source: find, target: report }",
        )
        .replace(
            "value_selector: [report, text] }",
            "value_selector: [report, text] }\n        - { variable: phones, value_selector: [find.json.results, 0, phone] }",
        );
        assert!(compiles(&written).is_err(), "the draft as written fails");
        let mended = tidy(written);
        compiles(&mended).unwrap();
        let document: Json = serde_saphyr::from_str(&mended).unwrap();
        let outputs =
            document.pointer("/graph/nodes").and_then(Json::as_array).unwrap().last().unwrap()["outputs"].clone();
        assert_eq!(outputs[1]["value_selector"], json!(["find", "json", "results", "0", "phone"]), "{mended}");
    }

    #[test]
    fn a_plain_text_value_with_a_colon_is_quoted() {
        let written = draft("", "    - { source: find, target: report }")
            .replace("\"Laporan: {{#find.json.results#}}\" }", "PLACEHOLDER }")
            .replace(
                "        - { role: user, text: PLACEHOLDER }",
                "        - role: user\n          text: Buat ringkasan dari hasil: {{#find.json.results#}}",
            );
        assert!(serde_saphyr::from_str::<Json>(&written).is_err(), "{written}");
        let quoted = quote_plain_text_values(written);
        compiles(&quoted).unwrap();
        assert!(quoted.contains(r#"text: "Buat ringkasan dari hasil: {{#find.json.results#}}""#), "{quoted}");
        let fine = draft("", "    - { source: find, target: report }");
        assert_eq!(quote_plain_text_values(fine.clone()), fine);
    }

    #[test]
    fn an_edge_out_of_a_question_without_a_handle_leaves_through_its_first_action() {
        let body = "    - id: choose
      type: human-input
      prompt: \"Lanjut?\"
      actions:
        - { id: proceed, title: Lanjut }
        - { id: stop, title: Berhenti }";
        let edges = "    - { source: find, target: choose }
    - { source: choose, target: report }";
        let written = draft(body, edges);
        assert!(compiles(&written).unwrap_err().contains("handle"), "the draft as written fails");
        let mended = tidy(written);
        compiles(&mended).unwrap();
        let document: Json = serde_saphyr::from_str(&mended).unwrap();
        let edges = document.pointer("/graph/edges").and_then(Json::as_array).unwrap();
        assert!(edges.contains(&json!({ "source": "choose", "target": "report", "handle": "proceed" })), "{mended}");
    }

    #[test]
    fn a_document_without_these_shapes_is_returned_unchanged() {
        let body = format!(
            "{LOOP_HEAD}
    - id: greet
      type: llm
      parent: each
      title: Tulis sapaan
      model: {{ provider: openai, name: gpt-4o-mini }}
      prompt_template:
        - {{ role: user, text: \"Sapa {{{{#each.item.name#}}}}\" }}"
        );
        let edges = "    - { source: find, target: each }
    - { source: each_start, target: greet }
    - { source: each, target: report }";
        let written = draft(&body, edges);
        compiles(&written).unwrap();
        assert_eq!(tidy(written.clone()), written);
    }

    #[test]
    fn a_template_that_reads_a_variable_as_the_step_it_is_named_after_gets_a_variable_for_each_path() {
        let node = json!({
            "id": "review", "type": "template-transform",
            "template": "Summary: {{ write_report.structured_output.summary }}\n{% for item in write_report.structured_output.items %} - {{ item.title }}{% endfor %}",
            "variables": [{ "variable": "write_report", "value_selector": ["write_report", "structured_output", "summary"] }]
        });
        let mut document = json!({ "graph": { "nodes": [node] } });
        let changed = template_step_roots(&mut document["graph"]["nodes"][0]);

        assert!(changed);
        let mended = &document["graph"]["nodes"][0];
        let template = mended["template"].as_str().unwrap();
        assert!(template.contains("{{ write_report_structured_output_summary }}"), "{template}");
        assert!(template.contains("for item in write_report_structured_output_items"), "{template}");
        let variables = mended["variables"].as_array().unwrap();
        assert_eq!(variables.len(), 2, "the old root variable nothing reads goes: {variables:?}");
        assert!(variables.iter().any(|v| v["value_selector"] == json!(["write_report", "structured_output", "items"])));
        // Told once: a second pass changes nothing, and a template that reads its variables as bound is left alone.
        assert!(!template_step_roots(&mut document["graph"]["nodes"][0]));
        let mut plain = json!({ "type": "template-transform", "template": "{{ a }}", "variables": [{ "variable": "a", "value_selector": ["x", "text"] }] });
        assert!(!template_step_roots(&mut plain));
    }
}
