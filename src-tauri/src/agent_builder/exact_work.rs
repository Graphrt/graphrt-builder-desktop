//! Checks of drafts that hand exact work to the wrong step, or ask for what they never use.
//!
//! Seen in an outreach agent the builder made (Google Maps to WhatsApp, 2026-12-09):
//! - "never more than 20" became an `if-else`, a template that says "20", a `variable-aggregator`
//!   and a model step that "rounds the number"; the model's `text` then fed the plugin's
//!   `max_results`, an integer field, and the step failed ([`number_fields_fed_text`]);
//! - the run asked for a promo file, a promo picture, a "send the picture" switch and a channel,
//!   and no step used any of them: the file and the picture were only shown in the approval
//!   ([`unused_inputs`]).
//!
//! - asked to send the file, a later draft handed the picked file to `whatsapp-web.send_file`,
//!   which cannot open it ([`picked_files_for_other_plugins`]); and a list was read from an
//!   output the search step does not have ([`reads_of_missing_plugin_outputs`]).
//!
//! All go back to the model with what to build instead. The first three are waivable
//! (`waivers`): they are new and narrow, and must not be able to end a build.

use serde_json::Value as Json;

/// Step kinds whose named output is text, whatever it looks like.
const TEXT_OUTPUTS: &[(&str, &str)] =
    &[("llm", "text"), ("agent", "text"), ("template-transform", "output"), ("answer", "answer")];

fn nodes_of(flow_yaml: &str) -> Option<Vec<Json>> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    Some(document.pointer("/graph/nodes")?.as_array()?.clone())
}

fn kind_of(node: &Json) -> &str {
    node.get("type").and_then(Json::as_str).unwrap_or_default()
}

fn id_of(node: &Json) -> &str {
    node.get("id").and_then(Json::as_str).unwrap_or("?")
}

/// The text step a value reads as a whole or in part: `{{#round.text#}}` names `round` when it is
/// a model or template step. `None` for a value that reads none.
fn text_step_read<'a>(value: &Json, nodes: &'a [Json]) -> Option<&'a Json> {
    let text = value.as_str()?;
    nodes.iter().find(|node| {
        TEXT_OUTPUTS.iter().any(|(kind, output)| {
            kind_of(node) == *kind && text.contains(&format!("{{{{#{}.{output}#}}}}", id_of(node)))
        })
    })
}

/// The problem to send back when a plugin step's number field is filled from a model's text or a
/// template's output; `None` otherwise. The field's type is the catalog's (`integer`, `number`).
///
/// @example `max_results: "{{#limit_number.text#}}"` on `google-maps-scraper.search`, where
/// `limit_number` is an `llm` step, is a problem; `"{{#start.max_results#}}"` is not.
pub(super) fn number_fields_fed_text(flow_yaml: &str) -> Option<String> {
    let nodes = nodes_of(flow_yaml)?;
    let mut problems = Vec::new();
    for node in nodes.iter().filter(|node| kind_of(node).contains('.')) {
        let Some(schema) = crate::plugins::catalog_config_schema(kind_of(node)) else { continue };
        let Some(properties) = schema.get("properties").and_then(Json::as_object) else { continue };
        for (field, property) in properties {
            let is_number = matches!(property.get("type").and_then(Json::as_str), Some("integer" | "number"));
            let Some(source) = node.get(field).filter(|_| is_number).and_then(|value| text_step_read(value, &nodes))
            else {
                continue;
            };
            problems.push(format!(
                "step `{}` (`{}`): `{field}` takes a number and reads the text of step `{}` (`{}`)",
                id_of(node),
                kind_of(node),
                id_of(source),
                kind_of(source)
            ));
        }
    }
    if problems.is_empty() {
        return None;
    }
    Some(format!(
        "{}. A model or a template gives text, so the step fails, and bounding or rounding a number is not a \
         model's work. Give the field a number as its whole value: the `start` input of `type: number`, or the \
         output of one small `code` step that bounds it (`return {{ count: Math.min(20, Math.max(1, \
         Math.round(Number(asked) || 10))) }}` with `outputs: {{ count: {{ type: number }} }}`), and remove the \
         model step, the fixed-text template and the branch that stood in for it",
        problems.join("; ")
    ))
}

/// The outputs of step `id` that `node` reads: `{{#id.results.0.name#}}` and `[id, results]` both
/// read `results`.
fn outputs_read(node: &Json, id: &str) -> Vec<String> {
    let text = node.to_string();
    let mut names = Vec::new();
    for (opening, closers) in [(format!("{{{{#{id}."), &['#', '.'][..]), (format!("[\"{id}\",\""), &['"'][..])] {
        for part in text.split(opening.as_str()).skip(1) {
            let name: String = part.chars().take_while(|character| !closers.contains(character)).collect();
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

/// The problem to send back when a step reads an output a plugin step does not have, by the
/// catalog's list of that step's outputs; `None` otherwise (also for a step the catalog says
/// nothing about). The value would be empty at run time and everything after it would work on
/// nothing.
///
/// @example `[find_places, data]` where `google-maps-scraper.search` outputs `results`, `phones`
/// and `count` is a problem.
pub(super) fn reads_of_missing_plugin_outputs(flow_yaml: &str) -> Option<String> {
    let nodes = nodes_of(flow_yaml)?;
    let mut problems = Vec::new();
    for plugin_step in nodes.iter().filter(|node| kind_of(node).contains('.')) {
        let Some(declared) = crate::plugins::catalog_output_names(kind_of(plugin_step)) else { continue };
        let id = id_of(plugin_step);
        for reader in nodes.iter().filter(|node| id_of(node) != id) {
            for name in outputs_read(reader, id).into_iter().filter(|name| !declared.contains(name)) {
                problems.push(format!(
                    "step `{}` reads `{id}.{name}`, but `{}` has no output `{name}` (its outputs: {})",
                    id_of(reader),
                    kind_of(plugin_step),
                    declared.join(", ")
                ));
            }
        }
    }
    if problems.is_empty() {
        return None;
    }
    Some(format!(
        "{}. Read the outputs the step's line lists, by those names: the value would be empty when the agent runs",
        problems.join("; ")
    ))
}

/// Whether `node` reads start input `input` (`{{#start.input#}}`, a path into it, or a selector).
fn reads_input(node: &Json, input: &str) -> bool {
    if kind_of(node) == "start" {
        return false;
    }
    let text = node.to_string();
    text.contains(&format!("{{{{#start.{input}#}}}}"))
        || text.contains(&format!("{{{{#start.{input}."))
        || text.contains(&format!("[\"start\",\"{input}\""))
}

/// How a step of a plugin that sends or reads files from its own folders is given a picked file:
/// the absolute path of its copy in the agent's folder.
fn picked_file_path(input: &str) -> String {
    format!("{{{{#sys.run_dir#}}}}/uploads/{{{{#start.{input}#}}}}")
}

/// Whether every read of the picked file `input` in `node` is [`picked_file_path`].
fn reads_the_copy(node: &Json, input: &str) -> bool {
    let text = node.to_string();
    let reads =
        text.matches(&format!("{{{{#start.{input}")).count() + text.matches(&format!("[\"start\",\"{input}\"")).count();
    reads > 0 && reads == text.matches(&picked_file_path(input)).count()
}

/// The problem to send back when a file the person picks on the run form is handed to a plugin
/// step in a way that cannot work; `None` otherwise.
///
/// A picked file is copied into the agent's own folder (`uploads/<name>`). The file tools and the
/// data plugins (`agent_files::abilities::LOCAL_FILE_PLUGINS`) read it there as `uploads/<name>`.
/// A plugin that reads files only from folders its own setting lists (`whatsapp-web.send_file`
/// and `WHATSAPP_WEB_ALLOWED_FILE_DIRS`) gets the agent's folder as that setting for the run and
/// wants the absolute path, [`picked_file_path`]: the bare input is only a file name. Any other
/// plugin cannot open a picked file at all, and the draft must not look as if it does.
///
/// @example `file: "{{#start.promo_image#}}"` on `whatsapp-web.send_file` is a problem;
/// `file: "{{#sys.run_dir#}}/uploads/{{#start.promo_image#}}"` is not.
pub(super) fn picked_files_for_other_plugins(flow_yaml: &str) -> Option<String> {
    let nodes = nodes_of(flow_yaml)?;
    let file_variables: Vec<&Json> = nodes
        .iter()
        .filter(|node| kind_of(node) == "start")
        .filter_map(|node| node.get("variables").and_then(Json::as_array))
        .flatten()
        .filter(|variable| matches!(variable.get("type").and_then(Json::as_str), Some("file" | "file-list")))
        .collect();
    let file_inputs: Vec<&str> =
        file_variables.iter().filter_map(|variable| variable.get("variable").and_then(Json::as_str)).collect();
    // A file the person may leave out is sent only when it was picked: a branch reads the input.
    let is_optional = |input: &str| {
        file_variables.iter().any(|variable| {
            variable.get("variable").and_then(Json::as_str) == Some(input)
                && variable.get("required").and_then(Json::as_bool) != Some(true)
        })
    };
    let has_a_branch = |input: &str| nodes.iter().any(|node| kind_of(node) == "if-else" && reads_input(node, input));
    let mut by_path = Vec::new();
    let mut cannot = Vec::new();
    for node in &nodes {
        let Some((plugin, _)) = kind_of(node).split_once('.') else { continue };
        if crate::agent_files::abilities::LOCAL_FILE_PLUGINS.contains(&plugin) {
            continue;
        }
        for input in file_inputs.iter().filter(|input| reads_input(node, input)) {
            let step = format!("step `{}` (`{}`) is given the picked file `{input}`", id_of(node), kind_of(node));
            if !crate::plugins::run_env::reads_from_listed_folders(plugin) {
                cannot.push(step);
            } else if !reads_the_copy(node, input) {
                by_path.push(format!("{step}; write it as `{}`", picked_file_path(input)));
            } else if is_optional(input) && !has_a_branch(input) {
                by_path.push(format!(
                    "{step}, which the person may leave out; put an `if-else` on `[start, {input}]` (`not empty`) \
                     before the step so it runs only when a file was picked, or make the input `required: true`"
                ));
            }
        }
    }
    let mut problems = Vec::new();
    if !by_path.is_empty() {
        problems.push(format!(
            "{}. A picked file in a template is only its name. The app copies it into the agent's own folder and \
             lets this plugin read that folder for the run, and the plugin takes the absolute path of the copy: \
             `{{{{#sys.run_dir#}}}}/uploads/` and then the input",
            by_path.join("; ")
        ));
    }
    if !cannot.is_empty() {
        problems.push(format!(
            "{}, but the app cannot hand a file picked on the run form to that plugin: it has no setting for the \
             folders it may read. Give the step what its field says it takes instead (when it takes an https link, \
             make the input a `text-input` for the link), or leave the step and the input out, and say plainly in \
             your opening sentences what the agent cannot send; never say a picked file will be sent",
            cannot.join("; ")
        ));
    }
    (!problems.is_empty()).then(|| problems.join(". Also: "))
}

/// The problem to send back when the run asks for an input that no step uses: a choice (`select`),
/// a switch (`checkbox`) or a file no step reads at all, or a file or picture that is only shown in
/// a question (`human-input`) or a message. `None` when every such input is used.
///
/// @example a `promo_image` file input read only by the approval's prompt is a problem;
/// an `area` input read by the search step is not.
pub(super) fn unused_inputs(flow_yaml: &str) -> Option<String> {
    let nodes = nodes_of(flow_yaml)?;
    let variables: Vec<&Json> = nodes
        .iter()
        .filter(|node| kind_of(node) == "start")
        .filter_map(|node| node.get("variables").and_then(Json::as_array))
        .flatten()
        .collect();
    let mut unread = Vec::new();
    let mut only_shown = Vec::new();
    for variable in variables {
        let Some(name) = variable.get("variable").and_then(Json::as_str) else { continue };
        let readers: Vec<&Json> = nodes.iter().filter(|node| reads_input(node, name)).collect();
        let kind = variable.get("type").and_then(Json::as_str).unwrap_or_default();
        let is_file = matches!(kind, "file" | "file-list");
        // A choice or a switch that no step reads changes nothing, whatever the person picks. A text
        // or a number nobody reads is left alone: a report keeps a month it only shows.
        let is_choice = matches!(kind, "select" | "checkbox");
        if readers.is_empty() && (is_choice || is_file) {
            unread.push(format!("`{name}`"));
        } else if is_file && readers.iter().all(|node| matches!(kind_of(node), "human-input" | "answer")) {
            only_shown.push(format!("`{name}`"));
        }
    }
    if unread.is_empty() && only_shown.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    if !unread.is_empty() {
        parts.push(format!("the run asks for {} and no step reads it", unread.join(", ")));
    }
    if !only_shown.is_empty() {
        parts.push(format!(
            "the file input {} is only shown in a question, and no step sends or reads the file",
            only_shown.join(", ")
        ));
    }
    Some(format!(
        "{}. An input the run asks for must be used by a step that acts on it: add that step (a file is read \
         by the file tools or a data plugin; a switch decides a branch with `if-else`), or remove the input and say in your opening sentences what the \
         agent cannot do yet. Do not ask at every run for what the job already settled (the channel or plugin it \
         named): write that into the step and remove the input",
        parts.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The document the builder made for the owner's outreach job, as pasted in the report.
    const OWNER_DRAFT: &str = include_str!("exact_work/fixtures/maps_whatsapp_before.yaml");

    #[tokio::test]
    async fn a_number_field_read_from_a_models_text_is_sent_back() {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(
            crate::plugins::tests::maps_whatsapp_catalog(),
        )));
        let problem = number_fields_fed_text(OWNER_DRAFT);
        let fixed =
            number_fields_fed_text(&OWNER_DRAFT.replace("{{#limit_number.text#}}", "{{#start.max_businesses#}}"));
        crate::plugins::active::publish_catalog(None);

        let problem = problem.expect("the model's text feeds max_results");
        assert!(
            problem.starts_with(
                "step `search_places` (`google-maps-scraper.search`): `max_results` takes a number and reads the \
                 text of step `limit_number` (`llm`)"
            ),
            "{problem}"
        );
        assert!(problem.contains("one small `code` step"), "{problem}");
        assert_eq!(fixed, None, "a number input as the whole value is fine");
    }

    #[tokio::test]
    async fn a_read_of_an_output_the_plugin_step_does_not_have_is_sent_back() {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(
            crate::plugins::tests::maps_whatsapp_catalog(),
        )));
        // The first draft of the retest: the search's list read as `data`, the name most plugin steps use.
        let wrong = OWNER_DRAFT
            .replace("iterator_selector: [search_places, results]", "iterator_selector: [search_places, data]");
        let problem = reads_of_missing_plugin_outputs(&wrong);
        let fine = reads_of_missing_plugin_outputs(OWNER_DRAFT);
        crate::plugins::active::publish_catalog(None);

        let problem = problem.expect("`data` is not an output of the search");
        assert!(
            problem.starts_with(
                "step `each_place` reads `search_places.data`, but `google-maps-scraper.search` has no output `data` \
                 (its outputs: results, phones, count"
            ),
            "{problem}"
        );
        assert_eq!(fine, None, "`results`, `count` and the send step's `data` are all listed");
    }

    #[test]
    fn inputs_no_step_uses_and_files_that_are_only_shown_are_sent_back() {
        let problem = unused_inputs(OWNER_DRAFT).expect("four inputs are not used");
        assert!(problem.contains("the run asks for `channel` and no step reads it"), "{problem}");
        assert!(
            problem.contains("the file input `promo_file`, `promo_image` is only shown in a question"),
            "{problem}"
        );
        // A checkbox that is only shown is read by a step: it is the files that must be acted on.
        assert!(!problem.contains("`send_image`"), "{problem}");
        assert!(!problem.contains("`area`") && !problem.contains("`offer`"), "{problem}");
    }

    fn sending_the_picture(file: &str) -> String {
        let sends = OWNER_DRAFT.replace(
            "    text: \"{{#draft_message.text#}}\"\n    phone: \"{{#each_place.item.phone#}}\"\n",
            &format!(
                "    text: \"{{{{#draft_message.text#}}}}\"\n    phone: \"{{{{#each_place.item.phone#}}}}\"\n  - id: send_image\n    \
                 type: whatsapp-web.send_file\n    parent: each_place\n    file: \"{file}\"\n"
            ),
        );
        assert_ne!(sends, OWNER_DRAFT);
        sends
    }

    /// `whatsapp-web` sends files from the folders `WHATSAPP_WEB_ALLOWED_FILE_DIRS` lists: a picked
    /// file reaches it as the absolute path of its copy in the agent's folder, not as a bare name.
    #[tokio::test]
    #[cfg_attr(
        not(feature = "desktop"),
        ignore = "Graphrt Studio leaves whatsapp-web out: it only runs in the desktop app"
    )]
    async fn a_picked_file_goes_to_a_plugin_with_a_folder_setting_by_its_path_in_the_agent_folder() {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(
            crate::plugins::tests::maps_whatsapp_catalog(),
        )));
        let bare = picked_files_for_other_plugins(&sending_the_picture("{{#start.promo_image#}}"));
        let by_path =
            picked_files_for_other_plugins(&sending_the_picture("{{#sys.run_dir#}}/uploads/{{#start.promo_image#}}"));
        let only_shown = picked_files_for_other_plugins(OWNER_DRAFT);
        let required = sending_the_picture("{{#sys.run_dir#}}/uploads/{{#start.promo_image#}}").replace(
            "{variable: promo_image, type: file, required: false",
            "{variable: promo_image, type: file, required: true",
        );
        let required = picked_files_for_other_plugins(&required);
        crate::plugins::active::publish_catalog(None);
        assert_eq!(required, None, "a required file by its path in the agent's folder is fine");

        let problem = bare.expect("a bare file name cannot be opened");
        assert!(
            problem.starts_with(
                "step `send_image` (`whatsapp-web.send_file`) is given the picked file `promo_image`; write it as \
                 `{{#sys.run_dir#}}/uploads/{{#start.promo_image#}}`"
            ),
            "{problem}"
        );
        // `promo_image` is optional in that document: sending it needs a branch on the input.
        let by_path = by_path.expect("an optional file is sent without a branch");
        assert!(by_path.contains("put an `if-else` on `[start, promo_image]`"), "{by_path}");
        assert_eq!(only_shown, None, "only shown in the approval: another check");
    }

    /// A plugin with no setting for folders cannot open a picked file at all.
    #[tokio::test]
    async fn a_picked_file_handed_to_a_plugin_without_a_folder_setting_is_sent_back() {
        // No catalog: nothing says `whatsapp-web` reads from listed folders.
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(None);
        let problem = picked_files_for_other_plugins(&sending_the_picture("{{#start.promo_image#}}"))
            .expect("a picked file goes to a plugin that cannot open it");
        assert!(problem.contains("the app cannot hand a file picked on the run form to that plugin"), "{problem}");
        assert!(
            problem.contains("an https link") && problem.contains("never say a picked file will be sent"),
            "{problem}"
        );
        let report = include_str!("../../fixtures/flows/report_from_data.yaml");
        assert_eq!(picked_files_for_other_plugins(report), None, "the data plugins read picked files");
    }

    #[test]
    fn a_document_whose_inputs_are_all_used_has_no_problem() {
        let example = include_str!("../../fixtures/flows/outreach_loop.yaml");
        assert_eq!(unused_inputs(example), None);
        assert_eq!(number_fields_fed_text(example), None);
        assert_eq!(unused_inputs("graph:\n  nodes:\n    - { id: start, type: start }\n"), None);
    }
}
