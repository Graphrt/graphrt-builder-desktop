//! Publishing from a server (Graphrt Studio): agents go to AWS Lambda with the server's own
//! AWS role, never a key someone pasted.
//!
//! - **Credentials**: the graphrt CLI finds the role of the container (ECS task role) through
//!   the standard variables passed on here ([`CONTAINER_CREDENTIAL_ENV`]); no access key is
//!   read or stored.
//! - **Names**: every deployment is `<prefix>-<agent>` (the team), so the team's IAM policy
//!   can allow `graphrt-<prefix>-*` only.
//! - **Role of the functions**: `--set role_arn=<team role>`, so deploying never creates IAM
//!   roles.
//! - **Runs**: the monitoring store is always on (`--monitor`), so runs made through the API
//!   show in Runs next to the editor's test runs.
//! - **Region**: Singapore (`ap-southeast-1`) only, where the rest of Studio runs.

use std::path::PathBuf;

use crate::error::{AppError, AppResult};

/// The regions a server may publish to.
pub const ALLOWED_REGIONS: [&str; 1] = ["ap-southeast-1"];
/// The region when the server names none.
pub const DEFAULT_SERVER_REGION: &str = "ap-southeast-1";
/// The variables the CLI reads the container's role and the region from.
pub const CONTAINER_CREDENTIAL_ENV: &[&str] = &[
    "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI",
    "AWS_CONTAINER_CREDENTIALS_FULL_URI",
    "AWS_CONTAINER_AUTHORIZATION_TOKEN",
    "AWS_CONTAINER_AUTHORIZATION_TOKEN_FILE",
    "AWS_WEB_IDENTITY_TOKEN_FILE",
    "AWS_ROLE_ARN",
    "AWS_ROLE_SESSION_NAME",
    "AWS_STS_REGIONAL_ENDPOINTS",
    "ECS_CONTAINER_METADATA_URI_V4",
    "AWS_EC2_METADATA_DISABLED",
];
/// The longest deployment name graphrt takes.
const MAX_DEPLOYMENT_NAME: usize = 48;

/// How a server publishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerDeploy {
    /// The team id every deployment name starts with.
    pub name_prefix: String,
    pub region: String,
    /// The execution role of the team's functions (`--set role_arn=`).
    pub lambda_role_arn: Option<String>,
    /// The role Amazon EventBridge Scheduler uses to call the team's functions
    /// (`--set scheduler_role_arn=`); without it an agent cannot be published with a schedule.
    pub scheduler_role_arn: Option<String>,
    /// The graphrt CLI shipped with the server.
    pub cli: PathBuf,
}

impl ServerDeploy {
    /// @throws AppError::InvalidInput - when the region is not an allowed one
    pub fn new(
        name_prefix: &str,
        region: Option<&str>,
        lambda_role_arn: Option<String>,
        cli: PathBuf,
    ) -> AppResult<Self> {
        let region = region.map(str::trim).filter(|region| !region.is_empty()).unwrap_or(DEFAULT_SERVER_REGION);
        if !ALLOWED_REGIONS.contains(&region) {
            return Err(AppError::InvalidInput(format!(
                "publishing is only allowed in {} (AWS_REGION is {region})",
                ALLOWED_REGIONS.join(" or ")
            )));
        }
        Ok(Self {
            name_prefix: name_prefix.to_owned(),
            region: region.to_owned(),
            lambda_role_arn,
            scheduler_role_arn: None,
            cli,
        })
    }

    /// `<prefix>-<name>`, at most [`MAX_DEPLOYMENT_NAME`] characters.
    pub fn deployment_name(&self, base: &str) -> String {
        self.deployment_name_ending(base, "")
    }

    /// [`Self::deployment_name`] ending in `ending` (`-dev`), the whole at most
    /// [`MAX_DEPLOYMENT_NAME`] characters: the ending is never cut off, so dev and prod of an
    /// agent never share a name.
    pub fn deployment_name_ending(&self, base: &str, ending: &str) -> String {
        let limit = MAX_DEPLOYMENT_NAME.saturating_sub(ending.len());
        let prefix = format!("{}-", self.name_prefix);
        if base.starts_with(&prefix) {
            let kept: String = base.chars().take(limit).collect();
            return format!("{kept}{ending}");
        }
        let room = limit.saturating_sub(prefix.len());
        // Keep the end of the name: its last part tells agents of the same name apart.
        let skip = base.chars().count().saturating_sub(room);
        let tail: String = base.chars().skip(skip).collect();
        format!("{prefix}{}{ending}", tail.trim_start_matches('-'))
    }

    /// The environment of a CLI call: the region and the container's role variables.
    pub fn environment(&self, inherited: impl Fn(&str) -> Option<String>) -> Vec<(String, String)> {
        let mut environment = vec![
            ("AWS_REGION".to_owned(), self.region.clone()),
            ("AWS_DEFAULT_REGION".to_owned(), self.region.clone()),
        ];
        environment.extend(
            CONTAINER_CREDENTIAL_ENV.iter().filter_map(|name| inherited(name).map(|value| ((*name).to_owned(), value))),
        );
        environment
    }

    /// Names the role schedules are called with.
    pub fn with_scheduler_role(mut self, arn: Option<String>) -> Self {
        self.scheduler_role_arn = arn.filter(|arn| !arn.trim().is_empty());
        self
    }

    /// What every publish adds: the functions' role, and the role of their schedules.
    pub fn extra_arguments(&self) -> Vec<String> {
        let mut arguments = Vec::new();
        if let Some(arn) = &self.lambda_role_arn {
            arguments.extend(["--set".to_owned(), format!("role_arn={arn}")]);
        }
        if let Some(arn) = &self.scheduler_role_arn {
            arguments.extend(["--set".to_owned(), format!("scheduler_role_arn={arn}")]);
        }
        arguments
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> ServerDeploy {
        ServerDeploy::new(
            "insignia",
            None,
            Some("arn:aws:iam::1:role/graphrt-insignia-lambda".into()),
            PathBuf::from("/usr/local/bin/graphrt"),
        )
        .unwrap()
    }

    #[test]
    fn only_singapore() {
        assert_eq!(server().region, "ap-southeast-1");
        assert!(ServerDeploy::new("t", Some("ap-southeast-1"), None, PathBuf::new()).is_ok());
        assert!(ServerDeploy::new("t", Some("ap-southeast-3"), None, PathBuf::new()).is_err());
        assert!(ServerDeploy::new("t", Some("us-east-1"), None, PathBuf::new()).is_err());
    }

    #[test]
    fn names_start_with_the_team() {
        let server = server();
        assert_eq!(server.deployment_name("menu-bot-1a2b3c"), "insignia-menu-bot-1a2b3c");
        assert_eq!(server.deployment_name("insignia-menu-bot-1a2b3c"), "insignia-menu-bot-1a2b3c");
        let long = format!("{}-1a2b3c", "a".repeat(45));
        let name = server.deployment_name(&long);
        assert!(name.len() <= MAX_DEPLOYMENT_NAME && name.starts_with("insignia-") && name.ends_with("-1a2b3c"));
    }

    #[test]
    fn a_cell_tenant_prefix_with_a_dash_gives_double_dash_names() {
        // The cell sets STUDIO_DEPLOY_PREFIX=<slug>-: names are `<slug>--<agent>`, so `acme` + `foo-bar` and `acme-foo` + `bar` differ.
        let acme = ServerDeploy::new("acme-", None, None, PathBuf::new()).unwrap();
        let foo = ServerDeploy::new("acme-foo-", None, None, PathBuf::new()).unwrap();
        assert_eq!(acme.deployment_name("foo-bar"), "acme--foo-bar");
        assert_eq!(foo.deployment_name("bar"), "acme-foo--bar");
        assert_eq!(acme.deployment_name("acme--foo-bar"), "acme--foo-bar", "already named: kept");
    }

    #[test]
    fn dev_names_end_in_dev_and_keep_the_ending_when_cut() {
        let server = server();
        assert_eq!(server.deployment_name_ending("menu-bot-1a2b3c", "-dev"), "insignia-menu-bot-1a2b3c-dev");
        assert_eq!(server.deployment_name_ending("insignia-menu-bot-1a2b3c", "-dev"), "insignia-menu-bot-1a2b3c-dev");
        let long = format!("{}-1a2b3c", "a".repeat(45));
        let dev = server.deployment_name_ending(&long, "-dev");
        assert!(dev.len() <= MAX_DEPLOYMENT_NAME && dev.ends_with("-1a2b3c-dev"));
        assert_ne!(dev, server.deployment_name(&long));
    }

    #[test]
    fn environment_and_arguments() {
        let environment =
            server().environment(|name| (name == "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI").then(|| "/v2/x".into()));
        assert!(environment.contains(&("AWS_REGION".into(), "ap-southeast-1".into())));
        assert!(environment.contains(&("AWS_CONTAINER_CREDENTIALS_RELATIVE_URI".into(), "/v2/x".into())));
        assert!(!environment.iter().any(|(name, _)| name == "AWS_ACCESS_KEY_ID"));
        assert_eq!(server().extra_arguments(), vec!["--set", "role_arn=arn:aws:iam::1:role/graphrt-insignia-lambda"]);
        let with_schedules =
            server().with_scheduler_role(Some("arn:aws:iam::1:role/graphrt-insignia-scheduler".into()));
        assert_eq!(
            with_schedules.extra_arguments(),
            vec![
                "--set",
                "role_arn=arn:aws:iam::1:role/graphrt-insignia-lambda",
                "--set",
                "scheduler_role_arn=arn:aws:iam::1:role/graphrt-insignia-scheduler"
            ]
        );
        assert_eq!(server().with_scheduler_role(Some("  ".into())).scheduler_role_arn, None);
    }
}
