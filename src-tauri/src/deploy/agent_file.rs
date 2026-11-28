//! What an agent file carries beyond the agent's own workflow, so its online copy (or "My own
//! server") runs as it does here (graphrt#188):
//! - the workflows of the helper agents it may ask (`subagents`), and theirs, each at
//!   `workflows/<agent id>.yaml`: graphrt names a bundle's subagent after its file, and the
//!   app lists helpers by agent id;
//! - the agent's spending limit as the manifest's `limits` (a bundle with limits is format 2,
//!   so a runtime that cannot enforce them refuses it instead of ignoring them);
//! - with a money limit, a providers file with the list prices of the models the workflows
//!   use (`prices`, keys never: only the names of the variables that hold them).
//!
//!   graphrt layers this file over the providers the server builds from its environment and a
//!   provider of the same name replaces that one (its `base_url` included): an own server that
//!   reaches OpenAI through another address passes its own `--providers`, which wins.
//!
//! Memory needs nothing here: `long_term_memory` in a workflow makes the deploy keep it.

use graphrt_bundle::BundleLimits;
use serde_json::{json, Value as Json};

use crate::agent_graph::abilities::listed_helpers;
use crate::credentials::ModelProvider;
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
            AppError::Workflow(why) => AppError::InvalidInput(format!(
                "{}'s workflow can't be read ({why}): open it and save it again",
                helper.name
            )),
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
            AppError::NotFound(format!("a helper agent ({helper_id}): it was deleted, choose its helpers again"))
        }
        other => other,
    })?;
    match db.released_agent(helper_id) {
        Ok(released) => Ok(released),
        Err(AppError::NeedsRelease) => Ok(helper),
        // The helper exists, its release does not read: say whose.
        Err(AppError::NotFound(_)) => {
            Err(AppError::InvalidInput(format!("the release {} uses can't be read: release it again", helper.name)))
        }
        Err(other) => Err(other),
    }
}

/// The manifest's `limits` for the agent's spending limit.
pub fn bundle_limits(limit: SpendingLimit) -> BundleLimits {
    BundleLimits { max_total_tokens: limit.max_total_tokens, max_cost_micros: limit.max_cost_micros }
}

/// A providers file with the list prices of the paid providers `flows` use, for a money limit
/// online. `None` when no flow uses a provider the app has prices for.
///
/// # Errors
/// `Workflow` when a flow cannot be read.
pub fn providers_with_prices(flows: &[&str]) -> AppResult<Option<String>> {
    let mut providers: Vec<String> = Vec::new();
    for flow_yaml in flows {
        for provider in crate::flow::summarize_flow(flow_yaml)?.model_providers {
            if !providers.contains(&provider) {
                providers.push(provider);
            }
        }
    }
    let entries: Vec<Json> = providers
        .iter()
        .filter_map(|name| {
            let provider = serde_json::from_value::<ModelProvider>(json!(name)).ok()?;
            let key_env = super::plan::provider_key_env_name(provider)?;
            let prices: serde_json::Map<String, Json> = crate::engine::prices::list_prices_of(name)
                .into_iter()
                .map(|(model, input, output)| {
                    (model.to_owned(), json!({"input_per_million": input, "output_per_million": output}))
                })
                .collect();
            (!prices.is_empty()).then(|| json!({"name": name, "kind": name, "api_key_env": key_env, "prices": prices}))
        })
        .collect();
    if entries.is_empty() {
        return Ok(None);
    }
    Ok(Some(serde_json::to_string_pretty(&json!({ "providers": entries }))?))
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
    fn prices_go_with_the_providers_the_flows_use_and_never_a_key() {
        let local = LEAD.replace("provider: openai, name: gpt-4o-mini", "provider: ollama, name: llama3.2");
        let text = providers_with_prices(&[LEAD, &local]).unwrap().unwrap();
        let file: Json = serde_json::from_str(&text).unwrap();
        assert_eq!(file["providers"].as_array().unwrap().len(), 1, "a model on this computer has no price");
        let openai = &file["providers"][0];
        assert_eq!(
            (openai["name"].as_str(), openai["kind"].as_str(), openai["api_key_env"].as_str()),
            (Some("openai"), Some("openai"), Some("OPENAI_API_KEY"))
        );
        assert_eq!(openai["prices"]["gpt-4o-mini"], json!({"input_per_million": 0.15, "output_per_million": 0.6}));
        assert_eq!(providers_with_prices(&[&local]).unwrap(), None);
        // graphrt's bundle builder takes it (it refuses inline keys and unknown fields).
        graphrt_bundle::BundleBuilder::new("lead", "1.0.0")
            .workflow("workflow.yaml", LEAD)
            .unwrap()
            .providers(&text)
            .unwrap();
    }

    #[test]
    fn the_spending_limit_becomes_the_manifest_limits() {
        let limits = bundle_limits(SpendingLimit { max_total_tokens: Some(20_000), max_cost_micros: Some(50_000) });
        assert_eq!((limits.max_total_tokens, limits.max_cost_micros), (Some(20_000), Some(50_000)));
        assert!(bundle_limits(SpendingLimit::default()).is_empty());
    }
}
