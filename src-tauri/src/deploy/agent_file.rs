//! What an agent file carries beyond the agent's own workflow, so its online copy (or "My own
//! server") runs as it does here (graphrt#188):
//! - the workflows of the helper agents it may ask (`subagents`), and theirs, each at
//!   `workflows/<agent id>.yaml`: graphrt names a bundle's subagent after its file, and the
//!   app lists helpers by agent id;
//! - the agent's spending limit as the manifest's `limits` (a bundle with limits is format 2,
//!   so a runtime that cannot enforce them refuses it instead of ignoring them);
//! - with a money limit, the list prices of the models the workflows use, as a providers file
//!   with prices only (`{"providers": [], "prices": {provider: {model: price}}}`). graphrt
//!   layers a bundle's providers over the server's own and a provider entry of the same name
//!   replaces the server's (its `base_url` included), so the app never sends provider entries:
//!   only tools that take prices alone (`agent_file.prices.prices_only`) get a money limit,
//!   older ones the token limit only.
//!
//! Memory needs nothing here: `long_term_memory` in a workflow makes the deploy keep it.

use graphrt_bundle::BundleLimits;
use serde_json::{json, Value as Json};

use crate::agent_graph::abilities::listed_helpers;
use crate::engine::helpers::MAX_LINKED_AGENTS;
use crate::engine::spending::SpendingLimit;
use crate::error::{AppError, AppResult};
use crate::storage::models::{Agent, AgentStatus};
use crate::storage::Database;

/// Where a helper's workflow goes in the bundle.
pub fn helper_path(agent_id: &str) -> String {
    format!("workflows/{agent_id}.yaml")
}

/// The helper agents `lead` may ask, and the ones those may ask, each once (the lead itself
/// is never one of them: it is the entry). `online` turns an agent into what runs online.
///
/// # Errors
/// `NotFound` naming a helper that was deleted; `InvalidInput` for more helpers than a run
/// links, a paused helper (as here), or a helper that asks the lead back (a bundle's entry is
/// no subagent).
pub fn bundled_helpers(
    db: &Database,
    lead: &Agent,
    online: &dyn Fn(&Agent) -> AppResult<Agent>,
) -> AppResult<Vec<Agent>> {
    let mut queue = listed_helpers(&lead.flow_yaml)?;
    let mut helpers: Vec<Agent> = Vec::new();
    while !queue.is_empty() {
        let helper_id = queue.remove(0);
        if helpers.iter().any(|helper| helper.id == helper_id) {
            continue;
        }
        if helper_id == lead.id {
            return Err(AppError::InvalidInput(format!(
                "{} is asked for help by one of its own helpers, which an online copy cannot do: take it off that \
                 helper's \"Ask other agents for help\"",
                lead.name
            )));
        }
        if helpers.len() >= MAX_LINKED_AGENTS {
            return Err(AppError::InvalidInput(format!(
                "this agent's helpers ask too many other agents (more than {MAX_LINKED_AGENTS})"
            )));
        }
        let helper = helper_in_use(db, &helper_id)?;
        if helper.status == AgentStatus::Paused {
            return Err(AppError::InvalidInput(format!(
                "{} is paused, so it cannot help other agents: resume it, or take it off the helpers",
                helper.name
            )));
        }
        // A helper whose workflow (or chatbot setup) cannot be read is named, so the check
        // lists it instead of failing as a whole.
        let unreadable = |error: AppError| match error {
            AppError::Workflow(why) => {
                log::warn!("the workflow of helper agent {} can't be read: {why}", helper.id);
                AppError::InvalidInput(format!(
                    "The helper agent {} can't be read: open it and save it again",
                    helper.name
                ))
            }
            other => other,
        };
        let helper = online(&helper).map_err(unreadable)?;
        queue.extend(listed_helpers(&helper.flow_yaml).map_err(unreadable)?);
        helpers.push(helper);
    }
    Ok(helpers)
}

/// The version of a helper that goes online: its release in use, as for the lead, or, for a
/// helper never released, the version it runs as here (an agent asks its helpers' current
/// version on this computer).
fn helper_in_use(db: &Database, helper_id: &str) -> AppResult<Agent> {
    let helper = db.get_agent(helper_id).map_err(|error| match error {
        AppError::NotFound(_) => {
            log::warn!("helper agent {helper_id} was deleted");
            AppError::NotFound("One of its helper agents was deleted: choose its helpers again".to_owned())
        }
        other => other,
    })?;
    match db.released_agent(helper_id) {
        Ok(released) => Ok(released),
        Err(AppError::NeedsRelease) => Ok(helper),
        // The helper exists, its release does not read: say whose.
        Err(AppError::NotFound(_)) => {
            Err(AppError::InvalidInput(format!("{}'s released version can't be read: release it again", helper.name)))
        }
        Err(other) => Err(other),
    }
}

/// The manifest's `limits` for the agent's spending limit.
pub fn bundle_limits(limit: SpendingLimit) -> BundleLimits {
    BundleLimits { max_total_tokens: limit.max_total_tokens, max_cost_micros: limit.max_cost_micros }
}

/// Whether the agent file at `path` (a `.grt` bundle or one workflow file) remembers people:
/// one of its workflows has `long_term_memory`. Read from the file that went online, so a new
/// key keeps its store whatever its helpers do today.
///
/// # Errors
/// `Internal` when the file cannot be read or opened.
pub fn file_remembers(path: &std::path::Path) -> AppResult<bool> {
    let bytes = std::fs::read(path)
        .map_err(|error| AppError::Internal(format!("could not read the agent file that went online: {error}")))?;
    if path.extension().and_then(|extension| extension.to_str()) != Some("grt") {
        return Ok(crate::agent_graph::abilities::flow_remembers(&String::from_utf8_lossy(&bytes)));
    }
    let bundle = graphrt_bundle::Bundle::open(&bytes, &graphrt_bundle::OpenOptions::default())
        .map_err(|error| AppError::Internal(format!("could not open the agent file that went online: {error}")))?;
    // A workflow that cannot be read counts as remembering: the store (and its notes) stays.
    Ok(bundle.manifest().workflows.iter().any(|workflow| {
        bundle
            .file(workflow)
            .and_then(|text| std::str::from_utf8(text).ok())
            .is_none_or(crate::agent_graph::abilities::flow_remembers)
    }))
}

/// The workflow documents of an agent file that went online: the document itself for a
/// workflow file, every workflow of a bundle (the agent's and its helpers').
///
/// # Errors
/// `Internal` when the file cannot be read or opened.
pub fn workflows_of(path: &std::path::Path) -> AppResult<Vec<String>> {
    let bytes = std::fs::read(path)
        .map_err(|error| AppError::Internal(format!("could not read the agent file that went online: {error}")))?;
    if path.extension().and_then(|extension| extension.to_str()) != Some("grt") {
        return Ok(vec![String::from_utf8_lossy(&bytes).into_owned()]);
    }
    let bundle = graphrt_bundle::Bundle::open(&bytes, &graphrt_bundle::OpenOptions::default())
        .map_err(|error| AppError::Internal(format!("could not open the agent file that went online: {error}")))?;
    Ok(bundle
        .manifest()
        .workflows
        .iter()
        .filter_map(|workflow| bundle.file(workflow).map(|text| String::from_utf8_lossy(text).into_owned()))
        .collect())
}

/// The spending limit an agent file carries, from the `stored` one: its money part only when
/// prices go with it (`money_goes`) and every paid model of the agent and its helpers has a
/// price (`unpriced` empty): graphrt refuses a model without a price under a money limit, so
/// one unpriced model would stop every run. `None` when nothing is left.
pub fn limit_for_agent_file(stored: SpendingLimit, money_goes: bool, unpriced: &[String]) -> Option<SpendingLimit> {
    let mut limit = stored;
    if !money_goes || !unpriced.is_empty() {
        limit.max_cost_micros = None;
    }
    (limit != SpendingLimit::default()).then_some(limit)
}

/// The models of `flows` an agent file has no price for (`provider/model`, each once), see
/// [`crate::agent_graph::abilities::models_without_price_in`].
///
/// # Errors
/// `Workflow` when a flow cannot be read.
pub fn unpriced_models(flows: &[&str]) -> AppResult<Vec<String>> {
    let mut unpriced: Vec<String> = Vec::new();
    for flow in flows {
        for model in crate::agent_graph::abilities::models_without_price_in(flow)? {
            if !unpriced.contains(&model) {
                unpriced.push(model);
            }
        }
    }
    Ok(unpriced)
}

/// A providers file with only the list prices of the paid models' providers `flows` use, for
/// a money limit online: `{"providers": [], "prices": {"openai": {"gpt-4o-mini": {..}}}}`. It
/// names no provider, so the server keeps its own (endpoints and keys). `None` when no flow
/// uses a provider the app has prices for.
///
/// # Errors
/// `Workflow` when a flow cannot be read.
pub fn prices_file(flows: &[&str]) -> AppResult<Option<String>> {
    let mut providers: Vec<String> = Vec::new();
    for flow_yaml in flows {
        let backups = crate::model_fallbacks::fallback_providers(flow_yaml)?;
        for provider in crate::flow::summarize_flow(flow_yaml)?.model_providers.into_iter().chain(backups) {
            if !providers.contains(&provider) {
                providers.push(provider);
            }
        }
    }
    let mut prices = serde_json::Map::new();
    for provider in &providers {
        let models: serde_json::Map<String, Json> = crate::engine::prices::list_prices_of(provider)
            .into_iter()
            .map(|(model, input, output)| (model, json!({"input_per_million": input, "output_per_million": output})))
            .collect();
        if !models.is_empty() {
            prices.insert(provider.clone(), Json::Object(models));
        }
    }
    if prices.is_empty() {
        return Ok(None);
    }
    Ok(Some(serde_json::to_string_pretty(&json!({ "providers": [], "prices": prices }))?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::models::{AgentKind, NewAgent};

    const LEAD: &str = r#"
version: "1"
name: lead
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: question, type: paragraph, required: true }] }
    - { id: assistant, type: agent, model: { provider: openai, name: gpt-4o-mini }, query: "{{#start.question#}}" }
    - { id: end, type: end, outputs: [{ variable: result, value_selector: [assistant, text], value_type: string }] }
  edges:
    - { source: start, target: assistant }
    - { source: assistant, target: end }
"#;

    fn create(db: &Database, name: &str, flow_yaml: &str) -> Agent {
        db.create_agent(NewAgent {
            name: name.into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: flow_yaml.into(),
        })
        .unwrap()
    }

    fn asking(helpers: &[&str]) -> String {
        let entries: Vec<String> =
            helpers.iter().map(|id| format!("{{ workflow: {id}, description: Helper }}")).collect();
        LEAD.replace(
            "query: \"{{#start.question#}}\" }",
            &format!("query: \"{{{{#start.question#}}}}\", subagents: [{}] }}", entries.join(", ")),
        )
    }

    fn as_is(agent: &Agent) -> AppResult<Agent> {
        Ok(agent.clone())
    }

    #[test]
    fn helpers_of_helpers_are_carried_once_and_a_way_back_to_the_lead_is_refused() {
        let db = Database::open_in_memory().unwrap();
        let leaf = create(&db, "Leaf", LEAD);
        let middle = create(&db, "Middle", &asking(&[&leaf.id]));
        let other = create(&db, "Other", &asking(&[&leaf.id]));
        let lead = create(&db, "Lead", &asking(&[&middle.id, &other.id]));

        let helpers = bundled_helpers(&db, &lead, &as_is).unwrap();

        let ids: Vec<&str> = helpers.iter().map(|helper| helper.id.as_str()).collect();
        assert_eq!(ids, [middle.id.as_str(), other.id.as_str(), leaf.id.as_str()]);
        assert!(bundled_helpers(&db, &leaf, &as_is).unwrap().is_empty());

        let loops = create(&db, "Loops", LEAD);
        let back = create(&db, "Back", &asking(&[&loops.id]));
        db.update_agent_flow_from_version(&loops.id, 1, &asking(&[&back.id]), "asks back").unwrap();
        let refused = bundled_helpers(&db, &db.get_agent(&loops.id).unwrap(), &as_is);
        assert!(matches!(refused, Err(AppError::InvalidInput(message)) if message.contains("own helpers")));
    }

    #[test]
    fn two_helpers_that_ask_each_other_are_carried_once_each() {
        let db = Database::open_in_memory().unwrap();
        let first = create(&db, "First", LEAD);
        let second = create(&db, "Second", &asking(&[&first.id]));
        db.update_agent_flow_from_version(&first.id, 1, &asking(&[&second.id]), "asks second").unwrap();
        let lead = create(&db, "Lead", &asking(&[&first.id]));

        let helpers = bundled_helpers(&db, &lead, &as_is).unwrap();

        let ids: Vec<&str> = helpers.iter().map(|helper| helper.id.as_str()).collect();
        assert_eq!(ids, [first.id.as_str(), second.id.as_str()]);
    }

    #[test]
    fn more_helpers_than_a_run_links_are_refused() {
        let db = Database::open_in_memory().unwrap();
        let ids: Vec<String> = (0..=MAX_LINKED_AGENTS).map(|n| create(&db, &format!("Helper {n}"), LEAD).id).collect();
        let names: Vec<&str> = ids.iter().map(String::as_str).collect();
        let fits = create(&db, "Fits", &asking(&names[..MAX_LINKED_AGENTS]));
        assert_eq!(bundled_helpers(&db, &fits, &as_is).unwrap().len(), MAX_LINKED_AGENTS);
        let lead = create(&db, "Lead", &asking(&names));
        let refused = bundled_helpers(&db, &lead, &as_is);
        assert!(matches!(refused, Err(AppError::InvalidInput(message)) if message.contains("too many")));
    }

    #[test]
    fn a_deleted_helper_is_named() {
        let db = Database::open_in_memory().unwrap();
        let lead = create(&db, "Lead", &asking(&["gone-agent"]));
        assert!(
            matches!(bundled_helpers(&db, &lead, &as_is), Err(AppError::NotFound(message)) if message.contains("helper agent"))
        );
    }

    #[test]
    fn a_bundle_remembers_when_only_a_helper_does() {
        let remembering = LEAD
            .replace("query: \"{{#start.question#}}\" }", "query: \"{{#start.question#}}\", long_term_memory: auto }");
        assert!(crate::agent_graph::abilities::flow_remembers(&remembering), "the fixture remembers");
        let bytes = graphrt_bundle::BundleBuilder::new("lead", "1.0.0")
            .workflow("workflow.yaml", LEAD)
            .unwrap()
            .workflow(&helper_path("helper-1"), remembering)
            .unwrap()
            .build()
            .unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("agent.grt");
        std::fs::write(&path, bytes).unwrap();
        assert!(file_remembers(&path).unwrap());
    }

    #[test]
    fn the_money_part_goes_only_with_prices_for_every_model() {
        let both = SpendingLimit { max_total_tokens: Some(20_000), max_cost_micros: Some(50_000) };
        let money = SpendingLimit { max_total_tokens: None, max_cost_micros: Some(50_000) };
        let tokens = SpendingLimit { max_cost_micros: None, ..both };
        assert_eq!(limit_for_agent_file(both, true, &[]), Some(both));
        assert_eq!(limit_for_agent_file(both, false, &[]), Some(tokens));
        assert_eq!(limit_for_agent_file(both, true, &["openai/gpt-9".into()]), Some(tokens));
        assert_eq!(limit_for_agent_file(money, false, &[]), None);
        assert_eq!(limit_for_agent_file(money, true, &["openai/gpt-9".into()]), None);
        assert_eq!(limit_for_agent_file(SpendingLimit::default(), true, &[]), None);
        let unpriced = LEAD.replace("gpt-4o-mini", "gpt-9");
        assert_eq!(unpriced_models(&[LEAD, &unpriced, &unpriced]).unwrap(), ["openai/gpt-9"]);
    }

    #[test]
    fn only_prices_go_never_a_provider_or_a_key() {
        let local = LEAD.replace("provider: openai, name: gpt-4o-mini", "provider: ollama, name: llama3.2");
        let text = prices_file(&[LEAD, &local]).unwrap().unwrap();
        let file: Json = serde_json::from_str(&text).unwrap();
        // No provider entry: it would replace the server's own (its address and key).
        assert_eq!(file["providers"], json!([]));
        let prices = file["prices"].as_object().unwrap();
        assert_eq!(prices.keys().collect::<Vec<_>>(), ["openai"], "a model on this computer has no price");
        assert_eq!(prices["openai"]["gpt-4o-mini"], json!({"input_per_million": 0.15, "output_per_million": 0.6}));
        assert!(!text.contains("api_key") && !text.contains("base_url"), "{text}");
        assert_eq!(prices_file(&[&local]).unwrap(), None);

        // graphrt reads it as prices only: the server's own OpenAI (its address) stays, priced.
        graphrt_llm::providers::ProvidersConfig::from_json(&text).unwrap();
        let vars = [
            ("OPENAI_API_KEY".to_owned(), "sk-test".to_owned()),
            ("OPENAI_BASE_URL".to_owned(), "http://host.test/v1".to_owned()),
        ];
        let mut models = graphrt_llm::ModelRegistry::from_vars(&vars).unwrap();
        let names: Vec<String> = models.names().map(str::to_owned).collect();
        let report = models.place_guest_prices(&file).unwrap();
        assert!(report.ignored.is_empty(), "nothing to ignore: {:?}", report.ignored);
        assert_eq!(models.names().map(str::to_owned).collect::<Vec<_>>(), names, "no provider added or replaced");
        assert!(models.price("openai", "gpt-4o-mini").is_some());
        let endpoint = format!("{:?}", models.get("openai").unwrap());
        assert!(endpoint.contains("http://host.test/v1"), "{endpoint}");
        graphrt_bundle::BundleBuilder::new("lead", "1.0.0")
            .workflow("workflow.yaml", LEAD)
            .unwrap()
            .providers(&text)
            .unwrap();
    }

    #[test]
    fn graphrt_credit_models_go_with_the_routers_prices_once_they_are_known() {
        const CREDIT: &str = "version: \"1\"\nname: credit\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - id: write\n      type: llm\n      model: { provider: graphrt, name: test-only-router-model }\n      prompt_template: [{ role: user, text: hi }]\n    - { id: end, type: end }\n  edges:\n    - { source: start, target: write }\n    - { source: write, target: end }\n";
        assert_eq!(unpriced_models(&[CREDIT]).unwrap(), ["graphrt/test-only-router-model"]);
        crate::engine::prices::remember_router_prices(&[("test-only-router-model".to_owned(), 0.30, 2.50)]);
        assert!(unpriced_models(&[CREDIT]).unwrap().is_empty());
        let file: Json = serde_json::from_str(&prices_file(&[CREDIT]).unwrap().unwrap()).unwrap();
        assert_eq!(file["providers"], json!([]), "prices only: the server keeps its own graphrt provider");
        assert_eq!(file["prices"]["graphrt"]["test-only-router-model"]["output_per_million"], json!(2.5));
    }

    #[test]
    fn the_spending_limit_becomes_the_manifest_limits() {
        let limits = bundle_limits(SpendingLimit { max_total_tokens: Some(20_000), max_cost_micros: Some(50_000) });
        assert_eq!((limits.max_total_tokens, limits.max_cost_micros), (Some(20_000), Some(50_000)));
        assert!(bundle_limits(SpendingLimit::default()).is_empty());
    }
}
