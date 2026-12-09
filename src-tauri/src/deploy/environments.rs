//! Dev and prod of a published agent.
//!
//! - An agent has at most one deployment in each environment ([`DeployEnvironment`]): two
//!   functions on the provider, `<name>` for prod and `<name>-dev` for dev, each with its own
//!   versions, access key and address.
//! - Publishing goes to dev. [`DeployService::promote`] puts the agent file that is in dev
//!   into prod as it is (the file that was tried, not one made again) under prod's next version
//!   label. Going back in prod is the version rollback that exists already
//!   ([`DeployService::manage_in`] with `Rollback`).
//! - A key or secret the agent needs has the team's saved value, and an environment may have a
//!   value of its own that wins there ([`DeployService::set_environment_secret`]). Values are
//!   kept in the credential store, never in the database, and never leave the backend.

use serde::{Deserialize, Serialize};

use super::{DeployEnvironment, DeployOptions, DeployOutcome, DeployService, ServerArea};
use crate::error::{AppError, AppResult};
use crate::plugins::requirements::PluginRequirement;
use crate::storage::deployments::DeploymentStatus;
use crate::storage::models::Agent;

/// One key the agent needs, and where each environment gets it from (no values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentKey {
    /// The variable the online agent reads, e.g. `OPENAI_API_KEY`.
    pub env_name: String,
    pub friendly_name: String,
    pub purpose: String,
    /// The team saved a value that both environments use unless they have their own.
    pub shared_saved: bool,
    /// Dev has a value of its own.
    pub dev_own: bool,
    /// Prod has a value of its own.
    pub prod_own: bool,
}

impl DeployService {
    /// The agent at the version that is in dev (its plugins and keys are those of that version).
    ///
    /// # Errors
    /// `NotFound` when nothing is in dev.
    pub fn dev_agent(&self, agent_id: &str) -> AppResult<Agent> {
        let record = self.require_deployment_in(agent_id, DeployEnvironment::Dev)?;
        let mut agent = self.db.get_agent(agent_id)?;
        if let Some(version) = record.deployed_agent_version {
            agent.flow_yaml = self.db.get_agent_version(agent_id, version)?.flow_yaml;
            agent.current_version = version;
        }
        Ok(agent)
    }

    /// "Promote to prod": the agent file that is in dev goes into prod, a first time or as the
    /// next version of prod. `requirements` are those of [`Self::dev_agent`].
    ///
    /// # Errors
    /// `InvalidInput` when nothing worked in dev yet; `Conflict` while a deploy runs; the
    /// provider's plain message when it refused (prod then keeps serving what it served).
    pub async fn promote(&self, agent_id: &str, requirements: &[PluginRequirement]) -> AppResult<DeployOutcome> {
        let dev = self.require_deployment_in(agent_id, DeployEnvironment::Dev)?;
        let Some(label) = dev.deployed_version_label.clone().filter(|_| dev.status != DeploymentStatus::Failed) else {
            return Err(AppError::InvalidInput("Publish the agent to dev first".into()));
        };
        if dev.status == DeploymentStatus::Paused {
            return Err(AppError::InvalidInput("Resume the dev copy first, then promote it".into()));
        }
        let work_dir = crate::scratch::work_folder("graphrt-deploy-")?;
        let file = self.online_file(&dev, &label, work_dir.path())?;
        let options = DeployOptions {
            provider: dev.provider,
            mode: dev.mode,
            area: dev.region.as_deref().and_then(ServerArea::from_fly_region).unwrap_or(ServerArea::Us),
            image: self.deploy_image(agent_id)?,
            features: self.online_features(agent_id)?,
            cloud_place: self.cloud_place(&dev),
            region: dev.region.clone(),
            environment: DeployEnvironment::Prod,
        };
        log::info!("promoting agent {agent_id} {label} from dev to prod");
        self.deploy_from(agent_id, options, requirements, None, Some(file)).await
    }

    /// The keys the agent needs, with where dev and prod each get them from.
    pub fn environment_keys(
        &self,
        agent: &Agent,
        requirements: &[PluginRequirement],
    ) -> AppResult<Vec<EnvironmentKey>> {
        Ok(self
            .keys_for(agent, requirements)?
            .into_iter()
            .map(|key| EnvironmentKey {
                dev_own: self.environment_secret(&agent.id, DeployEnvironment::Dev, &key.env_name).is_some(),
                prod_own: self.environment_secret(&agent.id, DeployEnvironment::Prod, &key.env_name).is_some(),
                env_name: key.env_name,
                friendly_name: key.friendly_name,
                purpose: key.purpose,
                shared_saved: key.is_saved,
            })
            .collect())
    }

    /// Gives `env_name` a value of its own in `environment`. It goes online with the next
    /// deploy or promotion into that environment.
    ///
    /// # Errors
    /// `InvalidInput` for an empty value or a name the agent does not need.
    pub fn set_environment_secret(
        &self,
        agent: &Agent,
        requirements: &[PluginRequirement],
        environment: DeployEnvironment,
        env_name: &str,
        value: &str,
    ) -> AppResult<()> {
        self.require_needed_key(agent, requirements, env_name)?;
        if value.trim().is_empty() {
            return Err(AppError::InvalidInput("Type the key first".into()));
        }
        self.credentials
            .set_deploy_secret(&Self::environment_secret_name(&agent.id, environment, env_name), value.trim())
    }

    /// Takes the own value of `env_name` in `environment` away: it uses the team's saved value again.
    ///
    /// # Errors
    /// `InvalidInput` for a name the agent does not need.
    pub fn clear_environment_secret(
        &self,
        agent: &Agent,
        requirements: &[PluginRequirement],
        environment: DeployEnvironment,
        env_name: &str,
    ) -> AppResult<()> {
        self.require_needed_key(agent, requirements, env_name)?;
        self.credentials.delete_deploy_secret(&Self::environment_secret_name(&agent.id, environment, env_name))
    }

    fn require_needed_key(&self, agent: &Agent, requirements: &[PluginRequirement], env_name: &str) -> AppResult<()> {
        if self.keys_for(agent, requirements)?.iter().any(|key| key.env_name == env_name) {
            Ok(())
        } else {
            Err(AppError::InvalidInput(format!("This agent does not use {env_name}")))
        }
    }
}
