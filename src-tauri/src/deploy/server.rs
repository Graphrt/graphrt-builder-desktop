//! Publishing from a server (Graphrt Studio): agents go to AWS Lambda with the server's own
//! AWS role, never a key someone pasted.
//!
//! - **Credentials**: the graphrt CLI finds the role of the container (ECS task role) through
//!   the standard variables passed on here ([`CONTAINER_CREDENTIAL_ENV`]); no access key is
//!   read or stored. A supervisor that runs several teams in one task (a Studio cell) gives
//!   each team's process the temporary credentials of that team's own role instead
//!   ([`TEMPORARY_CREDENTIAL_ENV`]): only the ones STS issued (access key id `ASIA...` with a
//!   session token) are passed on, never a long-lived key.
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
/// The variables of temporary credentials (STS), set by a supervisor for one team's process.
pub const TEMPORARY_CREDENTIAL_ENV: [&str; 3] = ["AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN"];
/// What the access key id of temporary credentials starts with (a long-lived key starts with `AKIA`).
const TEMPORARY_KEY_PREFIX: &str = "ASIA";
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
        Ok(Self { name_prefix: name_prefix.to_owned(), region: region.to_owned(), lambda_role_arn, cli })
    }

    /// `<prefix>-<name>`, at most [`MAX_DEPLOYMENT_NAME`] characters.
    pub fn deployment_name(&self, base: &str) -> String {
        let prefix = format!("{}-", self.name_prefix);
        if base.starts_with(&prefix) {
            return base.chars().take(MAX_DEPLOYMENT_NAME).collect();
        }
        let room = MAX_DEPLOYMENT_NAME.saturating_sub(prefix.len());
        // Keep the end of the name: its last part tells agents of the same name apart.
        let skip = base.chars().count().saturating_sub(room);
        let tail: String = base.chars().skip(skip).collect();
        format!("{prefix}{}", tail.trim_start_matches('-'))
    }

    /// The environment of a CLI call: the region, the container's role variables, and
    /// temporary credentials when the whole set of [`TEMPORARY_CREDENTIAL_ENV`] is there.
    pub fn environment(&self, inherited: impl Fn(&str) -> Option<String>) -> Vec<(String, String)> {
        let mut environment = vec![
            ("AWS_REGION".to_owned(), self.region.clone()),
            ("AWS_DEFAULT_REGION".to_owned(), self.region.clone()),
        ];
        environment.extend(
            CONTAINER_CREDENTIAL_ENV.iter().filter_map(|name| inherited(name).map(|value| ((*name).to_owned(), value))),
        );
        environment.extend(temporary_credentials(&inherited));
        environment
    }

    /// What every publish adds: the functions' role.
    pub fn extra_arguments(&self) -> Vec<String> {
        match &self.lambda_role_arn {
            Some(arn) => vec!["--set".to_owned(), format!("role_arn={arn}")],
            None => Vec::new(),
        }
    }
}

/// The three variables of temporary credentials, or nothing: a partial set, an empty value or a
/// long-lived access key (no session token, key id not `ASIA...`) is never passed on.
fn temporary_credentials(inherited: &impl Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let values: Vec<Option<String>> = TEMPORARY_CREDENTIAL_ENV
        .iter()
        .map(|name| inherited(name).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()))
        .collect();
    let [Some(key_id), Some(secret), Some(token)] = values.as_slice() else { return Vec::new() };
    if !key_id.starts_with(TEMPORARY_KEY_PREFIX) {
        return Vec::new();
    }
    TEMPORARY_CREDENTIAL_ENV
        .iter()
        .map(|name| (*name).to_owned())
        .zip([key_id, secret, token].map(Clone::clone))
        .collect()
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
    fn environment_and_arguments() {
        let environment =
            server().environment(|name| (name == "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI").then(|| "/v2/x".into()));
        assert!(environment.contains(&("AWS_REGION".into(), "ap-southeast-1".into())));
        assert!(environment.contains(&("AWS_CONTAINER_CREDENTIALS_RELATIVE_URI".into(), "/v2/x".into())));
        assert!(!environment.iter().any(|(name, _)| name == "AWS_ACCESS_KEY_ID"));
        assert_eq!(server().extra_arguments(), vec!["--set", "role_arn=arn:aws:iam::1:role/graphrt-insignia-lambda"]);
    }

    fn with<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned())
    }

    #[test]
    fn temporary_credentials_are_passed_on_as_a_set() {
        let inherited = with(&[
            ("AWS_ACCESS_KEY_ID", "ASIAEXAMPLE"),
            ("AWS_SECRET_ACCESS_KEY", "secret"),
            ("AWS_SESSION_TOKEN", "token"),
        ]);
        let environment = server().environment(inherited);
        for (name, value) in
            [("AWS_ACCESS_KEY_ID", "ASIAEXAMPLE"), ("AWS_SECRET_ACCESS_KEY", "secret"), ("AWS_SESSION_TOKEN", "token")]
        {
            assert!(environment.contains(&(name.to_owned(), value.to_owned())), "{name}");
        }
        assert!(environment.contains(&("AWS_REGION".into(), "ap-southeast-1".into())));
    }

    #[test]
    fn a_long_lived_or_partial_key_is_never_passed_on() {
        let names = ["AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN"];
        let has_key =
            |environment: &[(String, String)]| environment.iter().any(|(name, _)| names.contains(&name.as_str()));
        // A long-lived key, even with a session token.
        let long_lived = with(&[
            ("AWS_ACCESS_KEY_ID", "AKIAEXAMPLE"),
            ("AWS_SECRET_ACCESS_KEY", "secret"),
            ("AWS_SESSION_TOKEN", "token"),
        ]);
        assert!(!has_key(&server().environment(long_lived)));
        // No session token, an empty one, or a missing secret.
        let no_token = with(&[("AWS_ACCESS_KEY_ID", "ASIAEXAMPLE"), ("AWS_SECRET_ACCESS_KEY", "secret")]);
        assert!(!has_key(&server().environment(no_token)));
        let empty_token = with(&[
            ("AWS_ACCESS_KEY_ID", "ASIAEXAMPLE"),
            ("AWS_SECRET_ACCESS_KEY", "secret"),
            ("AWS_SESSION_TOKEN", "  "),
        ]);
        assert!(!has_key(&server().environment(empty_token)));
        let no_secret = with(&[("AWS_ACCESS_KEY_ID", "ASIAEXAMPLE"), ("AWS_SESSION_TOKEN", "token")]);
        assert!(!has_key(&server().environment(no_secret)));
    }

    #[test]
    fn a_profile_or_another_region_is_never_passed_on() {
        let inherited = with(&[
            ("AWS_PROFILE", "admin"),
            ("AWS_REGION", "us-east-1"),
            ("AWS_ACCESS_KEY_ID", "ASIAEXAMPLE"),
            ("AWS_SECRET_ACCESS_KEY", "secret"),
            ("AWS_SESSION_TOKEN", "token"),
        ]);
        let environment = server().environment(inherited);
        assert!(!environment.iter().any(|(name, _)| name == "AWS_PROFILE"));
        let regions: Vec<_> = environment.iter().filter(|(name, _)| name == "AWS_REGION").collect();
        assert_eq!(regions, [&("AWS_REGION".to_owned(), "ap-southeast-1".to_owned())]);
    }
}
