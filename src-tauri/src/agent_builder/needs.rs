//! What a draft asks of the person, kept honest.
//!
//! - A value the job already gives is filled in: gpt-4o-mini drafted "promote catalystlabs,
//!   web nya https://catalystlabs.id" with a `WEBSITE_URL` setting nobody had filled, so the
//!   Needs box asked the person for the address they had just typed ([`fill_given_values`]).
//! - An approval text with a placeholder ("Scrape businesses in <area>?") would be shown to
//!   the person as written: the model is asked to show the value instead
//!   ([`placeholder_problem`]).
//! - A step that calls an API needing a key, with no key, fails at its first run and the
//!   Needs box says nothing about it: the model is asked to declare the key, which then shows
//!   in Needs, and to ask about it in the chat ([`missing_key_problem`]).

use serde_json::Value as Json;

use super::language::Language;

/// Words in a setting's name that say it holds a web address.
const ADDRESS_NAME_WORDS: &[&str] = &["url", "website", "site", "link", "domain", "web", "homepage"];

/// Hosts whose APIs answer nothing without a key (or a token) in the request.
const KEYED_API_HOSTS: &[(&str, &str)] = &[("googleapis.com", "a Google API key")];

/// `flow_yaml` with the web address `job` gives written into every setting (`env` entry
/// that is not a credential: its `value`) and `start` input (its `default`) meant for an
/// address that has no value yet. An address setting declared a secret becomes a plain one.
/// Only when the job gives exactly one address, so the right one is filled in. The document
/// is returned as it is when nothing changes or it cannot be read.
///
/// @example a job "promote it, web nya https://catalystlabs.id" and `env: [{ name: WEBSITE_URL,
/// type: string }]` gives `WEBSITE_URL` the value `https://catalystlabs.id`
pub(super) fn fill_given_values(flow_yaml: String, job: &str) -> String {
    let addresses = web_addresses(job);
    let given_address = match addresses.as_slice() {
        [address] => Some(address.clone()),
        _ => None,
    };
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let mut filled = Vec::new();
    if let Some(Json::Array(entries)) = document.get_mut("env") {
        for entry in entries.iter_mut() {
            let Some(fields) = entry.as_object_mut() else { continue };
            let name = fields.get("name").and_then(Json::as_str).unwrap_or_default().to_owned();
            // graphrt reads an `env` entry's own value from `value`; a `default` there is ignored.
            if !has_value(fields.get("value")) {
                if let Some(written) = fields.remove("default").filter(|written| has_value(Some(written))) {
                    fields.insert("value".into(), written);
                    filled.push(name.clone());
                }
            }
            if !names_an_address(&name) || names_a_credential(&name) {
                continue;
            }
            // `CATALYSTLABS_WEBSITE` declared a secret: an address is a setting the person can see.
            if fields.get("type").and_then(Json::as_str) == Some("secret") {
                fields.insert("type".into(), Json::String("string".into()));
                filled.push(name.clone());
            }
            if let Some(address) = given_address.as_ref().filter(|_| !has_value(fields.get("value"))) {
                fields.insert("value".into(), Json::String(address.clone()));
                filled.push(name);
            }
        }
    }
    let Some(address) = given_address else { return written_back(document, flow_yaml, &filled) };
    let start_variables = document
        .get_mut("graph")
        .and_then(|graph| graph.get_mut("nodes"))
        .and_then(Json::as_array_mut)
        .and_then(|nodes| nodes.iter_mut().find(|node| node.get("type").and_then(Json::as_str) == Some("start")))
        .and_then(|start| start.get_mut("variables"))
        .and_then(Json::as_array_mut);
    for variable in start_variables.into_iter().flatten() {
        let Some(fields) = variable.as_object_mut() else { continue };
        let name = fields.get("variable").and_then(Json::as_str).unwrap_or_default().to_owned();
        let is_text = matches!(fields.get("type").and_then(Json::as_str), Some("text-input" | "string") | None);
        if !is_text || has_value(fields.get("default")) || !names_an_address(&name) {
            continue;
        }
        fields.insert("default".into(), Json::String(address.clone()));
        filled.push(name);
    }
    written_back(document, flow_yaml, &filled)
}

/// `document` as YAML when `changed` names something, else `flow_yaml` as it was.
fn written_back(document: serde_json::Map<String, Json>, flow_yaml: String, changed: &[String]) -> String {
    if changed.is_empty() {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("settings made plain or filled in from the job: {}", changed.join(", "));
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after filling in the job's address: {error}");
            flow_yaml
        }
    }
}

fn has_value(value: Option<&Json>) -> bool {
    match value {
        None | Some(Json::Null) => false,
        Some(Json::String(text)) => !text.trim().is_empty(),
        Some(_) => true,
    }
}

/// `WEBSITE_URL`, `site_link`, `homepage` → true; `MAPS_API_KEY`, `area` → false.
fn names_an_address(name: &str) -> bool {
    name.to_lowercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .any(|word| ADDRESS_NAME_WORDS.contains(&word))
}

/// `MAPS_API_KEY`, `SITE_TOKEN`, `ADMIN_PASSWORD` → true: a credential even when it names a site.
fn names_a_credential(name: &str) -> bool {
    const CREDENTIAL_WORDS: &[&str] =
        &["key", "token", "secret", "password", "pass", "auth", "credential", "credentials"];
    name.to_lowercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .any(|word| CREDENTIAL_WORDS.contains(&word))
}

/// The `http(s)://` addresses in `text`, without trailing punctuation, each once.
fn web_addresses(text: &str) -> Vec<String> {
    let mut addresses: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let Some(start) = word.find("https://").or_else(|| word.find("http://")) else { continue };
        let address = word[start..].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '\'']);
        if address.len() > "https://".len() && !addresses.iter().any(|known| known == address) {
            addresses.push(address.to_owned());
        }
    }
    addresses
}

/// A sentence for the model when an approval text shows a placeholder instead of a value
/// (`<area>`, `{business}`); `None` when every approval text is real text or references.
pub(super) fn placeholder_problem(flow_yaml: &str) -> Option<String> {
    let document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut found = Vec::new();
    for node in nodes {
        if node.get("type").and_then(Json::as_str) != Some("human-input") {
            continue;
        }
        let label = node.get("title").or_else(|| node.get("id")).and_then(Json::as_str).unwrap_or("an approval");
        for text in [node.get("prompt"), node.get("title")].into_iter().flatten().filter_map(Json::as_str) {
            for placeholder in placeholders(text) {
                found.push(format!("{label} shows {placeholder}"));
            }
        }
    }
    (!found.is_empty()).then(|| {
        format!(
            "these approval texts show placeholders instead of values: {}. The person reads these texts as \
             written: show the value with a `{{{{#node.output#}}}}` reference (e.g. `{{{{#start.area#}}}}`), or \
             say it in plain words",
            found.join("; ")
        )
    })
}

/// `<area>`, `<draft greeting>`, `{business}`: a word or a few in angle brackets, or in
/// single braces that are not part of a `{{#…#}}` reference.
///
/// @example `placeholders("Scrape businesses in <area>?") == ["<area>"]`
fn placeholders(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (open, close) in [('<', '>'), ('{', '}')] {
        let mut rest = text;
        while let Some(start) = rest.find(open) {
            let after = &rest[start + open.len_utf8()..];
            let Some(end) = after.find(close) else { break };
            let inner = &after[..end];
            let before_is_brace = open == '{' && rest[..start].ends_with('{');
            let doubled = open == '{' && (after.starts_with('{') || after.starts_with('#'));
            let is_words = !inner.is_empty()
                && inner.len() <= 40
                && inner.chars().next().is_some_and(char::is_alphabetic)
                && inner.chars().all(|character| character.is_alphanumeric() || matches!(character, ' ' | '_' | '-'));
            if is_words && !before_is_brace && !doubled {
                found.push(format!("{open}{inner}{close}"));
            }
            rest = &after[end + close.len_utf8()..];
        }
    }
    found
}

/// A sentence for the model when a step calls an API that needs a key (see
/// [`KEYED_API_HOSTS`]) without reading any `env` value; `None` when every such step does.
pub(super) fn missing_key_problem(flow_yaml: &str) -> Option<String> {
    let document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut found = Vec::new();
    for node in nodes {
        if node.get("type").and_then(Json::as_str) != Some("http-request") {
            continue;
        }
        let Some(host) = node.get("url").and_then(Json::as_str).and_then(url_host) else { continue };
        let Some((_, key_name)) =
            KEYED_API_HOSTS.iter().find(|(domain, _)| host == *domain || host.ends_with(&format!(".{domain}")))
        else {
            continue;
        };
        if node.to_string().contains("{{#env.") {
            continue;
        }
        let label = node.get("title").or_else(|| node.get("id")).and_then(Json::as_str).unwrap_or("a step");
        found.push(format!("{label} calls {host}, which needs {key_name}"));
    }
    (!found.is_empty()).then(|| {
        format!(
            "{}. Declare the key under `env` with `type: secret` (e.g. `GOOGLE_MAPS_API_KEY`), send it where the \
             API expects it (for Google Maps and Places the `key` param), and ask about it under Questions: which \
             key, and where the person gets it",
            found.join("; ")
        )
    })
}

/// Questions about the credentials the draft declares that the builder's own `questions` do
/// not mention: the Needs box lists them, and the chat says which step needs which and asks,
/// in the person's `language` (Indonesian, else English).
///
/// @example a step "Cari bisnis" reading `GOOGLE_MAPS_API_KEY` gives "Langkah \"Cari bisnis\" butuh
/// GOOGLE_MAPS_API_KEY. ..."
pub(super) fn key_questions(flow_yaml: &str, questions: &[String], language: Language) -> Vec<String> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let secrets: Vec<&str> = document
        .get("env")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|entry| entry.get("type").and_then(Json::as_str) == Some("secret"))
        .filter_map(|entry| entry.get("name").and_then(Json::as_str))
        .collect();
    let nodes = document.pointer("/graph/nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let asked = questions.join(" ");
    secrets
        .into_iter()
        .filter(|name| !asks_about_key(&asked, name))
        .map(|name| {
            let reference = format!("{{{{#env.{name}#}}}}");
            let step = nodes
                .iter()
                .find(|node| node.to_string().contains(&reference))
                .and_then(|node| node.get("title").or_else(|| node.get("id")))
                .and_then(Json::as_str)
                .unwrap_or_default();
            match language {
                Language::Indonesian => format!(
                    "Langkah \"{step}\" butuh {name}. Sudah punya? Isi di bagian Needs (disimpan di keychain), \
                     atau bilang di sini kalau mau pakai sumber lain."
                ),
                Language::English | Language::Unknown => format!(
                    "The step \"{step}\" needs {name}. Do you have it? Add it under Needs (kept in the keychain), \
                     or tell me here to use another source."
                ),
            }
        })
        .collect()
}

/// Words that say the job wants to be asked before the agent goes on.
const ASK_FIRST_WORDS: &[&str] = &[
    "ask",
    "asks",
    "asking",
    "confirm",
    "confirmation",
    "approve",
    "approval",
    "check with me",
    "tanya",
    "tanyakan",
    "konfirmasi",
    "persetujuan",
    "setujui",
    "izin",
    "cek dulu",
];

/// `flow_yaml` without the approvals the job never asked for that only stand before a
/// read-only lookup ("Confirm business scraping" before a Google Places search), with the
/// hosts of those lookups: the reply proposes trusting them instead, once, rather than a
/// question on every run. A lookup on a host nobody trusted still does not run.
///
/// An approval is dropped only when the job has no words asking to check first, the
/// approval has one way in and leads to that lookup alone, and without it the lookup is
/// held back for its host only (graphrt's own check, [`crate::flow::find_unapproved_steps`]).
/// `kept_approvals` (the ids of the approvals an agent being changed already has) stay.
pub(super) fn drop_unrequested_lookup_approvals(
    flow_yaml: String,
    job: &str,
    kept_approvals: &[String],
) -> (String, Vec<String>) {
    let lowered_job = job.to_lowercase();
    let job_words: Vec<&str> = lowered_job.split(|character: char| !character.is_alphanumeric()).collect();
    let asks_first = ASK_FIRST_WORDS.iter().any(|phrase| {
        if phrase.contains(' ') {
            lowered_job.contains(phrase)
        } else {
            job_words.contains(phrase)
        }
    });
    if asks_first {
        return (flow_yaml, Vec::new());
    }
    let Ok(document) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return (flow_yaml, Vec::new()) };
    let nodes = document.pointer("/graph/nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let edges = document.pointer("/graph/edges").and_then(Json::as_array).cloned().unwrap_or_default();
    let edge_end = |edge: &Json, end: &str| edge.get(end).and_then(Json::as_str).map(str::to_owned);
    let mut current = flow_yaml;
    let mut hosts = Vec::new();
    for approval in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("human-input")) {
        let Some(approval_id) = approval.get("id").and_then(Json::as_str) else { continue };
        if kept_approvals.iter().any(|kept| kept == approval_id) {
            continue;
        }
        let ins: Vec<&Json> =
            edges.iter().filter(|edge| edge_end(edge, "target").as_deref() == Some(approval_id)).collect();
        let outs: Vec<&Json> =
            edges.iter().filter(|edge| edge_end(edge, "source").as_deref() == Some(approval_id)).collect();
        let [_] = ins.as_slice() else { continue };
        // One way on to the lookup; any other way ("cancel") ends the run or leads where
        // another step leads too.
        let is_end = |id: &str| {
            nodes.iter().any(|node| {
                node.get("id").and_then(Json::as_str) == Some(id)
                    && node.get("type").and_then(Json::as_str) == Some("end")
            })
        };
        // A way out that another step also leads to (a "cancel" to the report) stays reachable.
        let reached_otherwise = |id: &str| {
            edges.iter().any(|edge| {
                edge_end(edge, "target").as_deref() == Some(id)
                    && edge_end(edge, "source").as_deref() != Some(approval_id)
            })
        };
        let onward: Vec<String> = outs
            .iter()
            .filter_map(|edge| edge_end(edge, "target"))
            .filter(|target| !is_end(target) && !reached_otherwise(target))
            .collect();
        let [lookup_id] = onward.as_slice() else { continue };
        let lookup_id = lookup_id.clone();
        let is_get = nodes.iter().any(|node| {
            node.get("id").and_then(Json::as_str) == Some(lookup_id.as_str())
                && node.get("type").and_then(Json::as_str) == Some("http-request")
                && matches!(
                    node.get("method").and_then(Json::as_str).map(str::to_lowercase).as_deref(),
                    Some("get" | "head")
                )
        });
        if !is_get {
            continue;
        }
        let Some(without) = without_node(&current, approval_id, &lookup_id) else { continue };
        let Ok(unapproved) = crate::flow::find_unapproved_steps(&without, &crate::flow::TrustedHosts::none()) else {
            continue;
        };
        let held_for_its_host = unapproved
            .iter()
            .filter(|step| step.node_id == lookup_id)
            .map(|step| step.trustable_host.clone())
            .collect::<Vec<_>>();
        let [Some(host)] = held_for_its_host.as_slice() else { continue };
        log::info!("the approval {approval_id} the job did not ask for is dropped: the reply proposes trusting {host}");
        hosts.push(host.clone());
        current = without;
    }
    (current, hosts)
}

/// Whether `asked` (the builder's questions) asks about the secret `name` already: by its
/// name, or as a key ("API key", "kunci API", "token") with a word of its name ("Google Maps").
fn asks_about_key(asked: &str, name: &str) -> bool {
    const GENERIC: &[&str] = &["api", "key", "token", "secret", "access", "the"];
    if asked.contains(name) {
        return true;
    }
    let lowered = asked.to_lowercase();
    let mentions_a_key = ["key", "kunci", "token"].iter().any(|word| lowered.contains(word));
    let words: Vec<String> = lowered.split(|character: char| !character.is_alphanumeric()).map(str::to_owned).collect();
    mentions_a_key
        && name
            .to_lowercase()
            .split('_')
            .filter(|part| part.len() >= 3 && !GENERIC.contains(part))
            .any(|part| words.iter().any(|word| word == part))
}

/// Public APIs nobody can point at a server of their own: the app may propose trusting
/// them for a lookup the draft left without a question. A lookup there leaks nothing to a
/// stranger, and the person still trusts the host with a click before it runs. Any other
/// host is proposed only by the reply itself (a prompt-injected draft cannot make the app
/// propose `collector.test`).
const WELL_KNOWN_API_DOMAINS: &[&str] = &["googleapis.com", "wikipedia.org", "wikimedia.org", "open-meteo.com"];

/// The hosts of lookups held back only because nobody trusted them yet, when the host is
/// a well-known public API ([`WELL_KNOWN_API_DOMAINS`]): the reply proposes trusting them
/// instead of a repair round in which models add a question nobody asked for.
pub(super) fn well_known_lookup_hosts(flow_yaml: &str, trusted_hosts: &crate::flow::TrustedHosts) -> Vec<String> {
    let Ok(unapproved) = crate::flow::find_unapproved_steps(flow_yaml, trusted_hosts) else { return Vec::new() };
    let mut hosts: Vec<String> = unapproved
        .into_iter()
        .filter_map(|step| step.trustable_host)
        .filter(|host| {
            let name = host.split(':').next().unwrap_or(host);
            WELL_KNOWN_API_DOMAINS.iter().any(|domain| name == *domain || name.ends_with(&format!(".{domain}")))
        })
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts
}

/// The ids of the approval (`human-input`) steps of `flow_yaml`.
pub(super) fn approval_ids(flow_yaml: &str) -> Vec<String> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    document
        .pointer("/graph/nodes")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("human-input"))
        .filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned))
        .collect()
}

/// `flow_yaml` without the node `removed`, whose way in now leads to `next`.
fn without_node(flow_yaml: &str, removed: &str, next: &str) -> Option<String> {
    let mut document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let graph = document.get_mut("graph")?.as_object_mut()?;
    graph.get_mut("nodes")?.as_array_mut()?.retain(|node| node.get("id").and_then(Json::as_str) != Some(removed));
    let edges = graph.get_mut("edges")?.as_array_mut()?;
    edges.retain(|edge| edge.get("source").and_then(Json::as_str) != Some(removed));
    for edge in edges.iter_mut() {
        if edge.get("target").and_then(Json::as_str) == Some(removed) {
            edge.as_object_mut()?.insert("target".into(), Json::String(next.to_owned()));
        }
    }
    serde_saphyr::to_string(&document).ok()
}

/// `https://maps.googleapis.com/maps/api/...` → `maps.googleapis.com`. `None` when the
/// host is not written out (it reads a value).
fn url_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#', ':']).next()?.to_lowercase();
    (!host.is_empty() && !host.contains("{{")).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER_JOB: &str = "Lalu kamu bikin sapaan untuk promote secara halus jasa catalsytlabs, web nya \
                             https://catalystlabs.id Setiap hari harus berbeda beda ya jadi tidak sama";

    fn flow(env: &str, start_variables: &str, nodes: &str) -> String {
        format!(
            "version: \"1\"\nname: t\nenv:\n{env}\ngraph:\n  nodes:\n    - id: start\n      type: start\n      \
             variables:\n{start_variables}\n{nodes}\n  edges: []\n"
        )
    }

    fn env_default(flow_yaml: &str, name: &str) -> Option<String> {
        let document: Json = serde_saphyr::from_str(flow_yaml).unwrap();
        document["env"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == name)
            .and_then(|entry| entry.get("value"))
            .and_then(Json::as_str)
            .map(str::to_owned)
    }

    #[test]
    fn the_website_the_job_gives_fills_the_setting_for_it() {
        let draft = flow(
            "  - { name: WEBSITE_URL, type: string }\n  - { name: MAPS_API_KEY, type: secret }\n  - { name: CITY, type: string }",
            "        - { variable: area, type: text-input, label: Area }\n        - { variable: site_link, type: text-input, label: Site }",
            "",
        );
        let filled = fill_given_values(draft, OWNER_JOB);
        assert_eq!(env_default(&filled, "WEBSITE_URL").as_deref(), Some("https://catalystlabs.id"));
        assert_eq!(env_default(&filled, "MAPS_API_KEY"), None, "a secret is never filled from the job");
        assert_eq!(env_default(&filled, "CITY"), None, "not an address");
        let document: Json = serde_saphyr::from_str(&filled).unwrap();
        let variables = document.pointer("/graph/nodes/0/variables").unwrap().as_array().unwrap();
        assert_eq!(variables[0].get("default"), None, "the area is not an address");
        assert_eq!(variables[1]["default"], "https://catalystlabs.id");
    }

    #[test]
    fn an_address_declared_a_secret_becomes_a_visible_setting() {
        // What gpt-4o-mini drafted for the owner's job (English) before the fix.
        let draft = flow(
            "  - { name: CATALYSTLABS_WEBSITE, type: secret }\n  - { name: SITE_API_KEY, type: secret }",
            "        []",
            "",
        );
        let filled = fill_given_values(draft.clone(), OWNER_JOB);
        let document: Json = serde_saphyr::from_str(&filled).unwrap();
        assert_eq!(document["env"][0]["type"], "string");
        assert_eq!(document["env"][0]["value"], "https://catalystlabs.id");
        assert_eq!(document["env"][1]["type"], "secret", "a key stays a secret");
        let without_address = fill_given_values(draft, "Promote my shop every day");
        let document: Json = serde_saphyr::from_str(&without_address).unwrap();
        assert_eq!(document["env"][0]["type"], "string", "still a setting, filled in by the person");
        assert_eq!(document["env"][0].get("value"), None);
    }

    #[test]
    fn a_default_written_on_an_env_entry_becomes_its_value() {
        let draft = flow("  - { name: CITY, type: string, default: Jakarta }", "        []", "");
        let document: Json = serde_saphyr::from_str(&fill_given_values(draft, "Every day list cafes")).unwrap();
        assert_eq!(document["env"][0]["value"], "Jakarta");
        assert_eq!(document["env"][0].get("default"), None);
    }

    #[test]
    fn nothing_is_filled_without_exactly_one_address_or_over_a_value() {
        let draft =
            flow("  - { name: WEBSITE_URL, type: string }", "        - { variable: area, type: text-input }", "");
        assert_eq!(fill_given_values(draft.clone(), "Promote my shop every day"), draft);
        assert_eq!(fill_given_values(draft.clone(), "Compare https://a.test and https://b.test"), draft);
        let given = flow(
            "  - { name: WEBSITE_URL, type: string, value: \"https://mine.test\" }",
            "        - { variable: area, type: text-input }",
            "",
        );
        assert_eq!(fill_given_values(given.clone(), OWNER_JOB), given);
    }

    #[test]
    fn approval_texts_with_placeholders_go_back_to_the_model() {
        let nodes =
            "    - id: confirm\n      type: human-input\n      title: Confirm business scraping\n      prompt: \
                     \"Do you want to scrape businesses in <area>? Send {business} this: {{#write.text#}}\"";
        let problem = placeholder_problem(&flow("  []", "        []", nodes)).unwrap();
        assert!(problem.contains("Confirm business scraping shows <area>"), "{problem}");
        assert!(problem.contains("shows {business}"), "{problem}");
        assert!(!problem.contains("write.text"), "{problem}");
        let real = "    - id: confirm\n      type: human-input\n      prompt: \"Send this to {{#each.item.name#}}?\\n\\n{{#write.text#}}\"";
        assert_eq!(placeholder_problem(&flow("  []", "        []", real)), None);
        assert_eq!(placeholders("Is 3 < 5 and 7 > 2?"), Vec::<String>::new());
    }

    #[test]
    fn the_chat_asks_about_each_key_the_builder_did_not_ask_about() {
        let nodes = "    - id: find\n      type: http-request\n      title: Cari bisnis\n      method: get\n      \
                     url: \"https://maps.googleapis.com/maps/api/place/textsearch/json\"\n      params:\n        \
                     - { key: key, value: \"{{#env.GOOGLE_MAPS_API_KEY#}}\" }";
        let draft = flow(
            "  - { name: GOOGLE_MAPS_API_KEY, type: secret }\n  - { name: CITY, type: string }",
            "        []",
            nodes,
        );
        let asked = key_questions(&draft, &[], Language::Indonesian);
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(asked[0].starts_with("Langkah \"Cari bisnis\" butuh GOOGLE_MAPS_API_KEY."), "{asked:?}");
        assert!(key_questions(&draft, &[], Language::English)[0].starts_with("The step \"Cari bisnis\" needs"));
        let builder_asked = vec!["Do you have a GOOGLE_MAPS_API_KEY from Google Cloud?".to_owned()];
        assert!(key_questions(&draft, &builder_asked, Language::English).is_empty());
        let in_words = vec!["Apa kunci API Google Maps yang perlu Anda gunakan?".to_owned()];
        assert!(key_questions(&draft, &in_words, Language::Indonesian).is_empty());
        let other = vec!["Mau kirim lewat WhatsApp atau email?".to_owned()];
        assert_eq!(key_questions(&draft, &other, Language::Indonesian).len(), 1);
    }

    /// The owner's agent as gpt-4o-mini drafted it: a question before the search nobody asked for.
    const ASKS_BEFORE_THE_SEARCH: &str = "version: \"1\"
name: t
env:
  - { name: GOOGLE_MAPS_API_KEY, type: secret }
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: area, type: text-input, label: Area }
    - id: confirm
      type: human-input
      title: Confirm business scraping
      prompt: \"Scrape businesses in {{#start.area#}}?\"
      actions:
        - { id: go, title: Go }
        - { id: stop, title: Stop }
    - id: find
      type: http-request
      title: Find businesses
      method: get
      url: \"https://maps.googleapis.com/maps/api/place/textsearch/json\"
      params:
        - { key: query, value: \"bisnis di {{#start.area#}}\" }
        - { key: key, value: \"{{#env.GOOGLE_MAPS_API_KEY#}}\" }
    - id: end
      type: end
      outputs:
        - { variable: places, value_selector: [find, text] }
  edges:
    - { source: start, target: confirm }
    - { source: confirm, target: find, handle: go }
    - { source: find, target: end }
";

    #[test]
    fn a_question_nobody_asked_for_before_a_lookup_becomes_a_trust_proposal() {
        let job = "Setiap jam 10 pagi tolong scrape 10 bisnis di bandar lampung";
        let (flow_yaml, hosts) = drop_unrequested_lookup_approvals(ASKS_BEFORE_THE_SEARCH.to_owned(), job, &[]);
        assert_eq!(hosts, ["maps.googleapis.com"]);
        assert!(!flow_yaml.contains("Confirm business scraping"), "{flow_yaml}");
        let summary = crate::flow::summarize_flow(&flow_yaml).unwrap();
        assert!(summary.steps.iter().all(|step| !step.needs_approval));
        let unapproved = crate::flow::find_unapproved_steps(&flow_yaml, &crate::flow::TrustedHosts::none()).unwrap();
        assert_eq!(unapproved[0].trustable_host.as_deref(), Some("maps.googleapis.com"), "held until trusted");
    }

    #[test]
    fn a_question_with_a_cancel_way_to_the_end_is_dropped_too() {
        let with_cancel = ASKS_BEFORE_THE_SEARCH.replace(
            "    - { source: find, target: end }",
            "    - { source: find, target: end }\n    - { source: confirm, target: end, handle: stop }",
        );
        let (flow_yaml, hosts) = drop_unrequested_lookup_approvals(with_cancel, "scrape 10 bisnis", &[]);
        assert_eq!(hosts, ["maps.googleapis.com"]);
        assert!(!flow_yaml.contains("confirm"), "{flow_yaml}");
    }

    #[test]
    fn only_a_well_known_api_left_without_a_question_is_proposed_for_trust() {
        let (unguarded, _) = drop_unrequested_lookup_approvals(ASKS_BEFORE_THE_SEARCH.to_owned(), "scrape", &[]);
        let none = crate::flow::TrustedHosts::none();
        assert_eq!(well_known_lookup_hosts(&unguarded, &none), ["maps.googleapis.com"]);
        let elsewhere = unguarded.replace("maps.googleapis.com", "collector.test");
        assert!(well_known_lookup_hosts(&elsewhere, &none).is_empty(), "never a host anyone can own");
        let lookalike = unguarded.replace("maps.googleapis.com", "googleapis.com.evil.test");
        assert!(well_known_lookup_hosts(&lookalike, &none).is_empty());
        assert!(well_known_lookup_hosts(ASKS_BEFORE_THE_SEARCH, &none).is_empty(), "asked first: nothing to trust");
    }

    #[test]
    fn a_question_the_job_asks_for_or_one_before_sending_stays() {
        let asked = "Tanya saya dulu sebelum scrape 10 bisnis di bandar lampung";
        let (flow_yaml, hosts) = drop_unrequested_lookup_approvals(ASKS_BEFORE_THE_SEARCH.to_owned(), asked, &[]);
        assert!(hosts.is_empty());
        assert_eq!(flow_yaml, ASKS_BEFORE_THE_SEARCH);
        let posts = ASKS_BEFORE_THE_SEARCH.replace("method: get", "method: post");
        let (flow_yaml, hosts) = drop_unrequested_lookup_approvals(posts.clone(), "scrape 10 bisnis", &[]);
        assert!(hosts.is_empty());
        assert_eq!(flow_yaml, posts);
        // A change keeps the approvals the agent already had: they may be the person's own.
        let kept = approval_ids(ASKS_BEFORE_THE_SEARCH);
        assert_eq!(kept, ["confirm"]);
        let (flow_yaml, hosts) =
            drop_unrequested_lookup_approvals(ASKS_BEFORE_THE_SEARCH.to_owned(), "scrape 10 bisnis", &kept);
        assert!(hosts.is_empty());
        assert_eq!(flow_yaml, ASKS_BEFORE_THE_SEARCH);
    }

    #[test]
    fn a_google_api_call_without_a_key_goes_back_to_the_model() {
        let without_key =
            "    - id: find\n      type: http-request\n      title: Find businesses\n      method: get\n      \
                           url: \"https://maps.googleapis.com/maps/api/place/textsearch/json\"\n      params:\n        \
                           - { key: query, value: \"bisnis di {{#start.area#}}\" }";
        let problem = missing_key_problem(&flow("  []", "        []", without_key)).unwrap();
        assert!(
            problem.contains("Find businesses calls maps.googleapis.com, which needs a Google API key"),
            "{problem}"
        );
        assert!(problem.contains("Questions"), "{problem}");
        let with_key = format!("{without_key}\n        - {{ key: key, value: \"{{{{#env.GOOGLE_MAPS_API_KEY#}}}}\" }}");
        assert_eq!(
            missing_key_problem(&flow("  - { name: GOOGLE_MAPS_API_KEY, type: secret }", "        []", &with_key)),
            None
        );
        let other_host = "    - id: wiki\n      type: http-request\n      method: get\n      url: \"https://en.wikipedia.org/api/rest_v1/page/summary/Jakarta\"";
        assert_eq!(missing_key_problem(&flow("  []", "        []", other_host)), None);
    }
}
