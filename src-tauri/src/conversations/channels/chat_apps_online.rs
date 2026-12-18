//! Telegram and Slack for a chatbot that runs online (Graphrt Studio's "Always on" place,
//! Fly.io from the desktop, and Telegram on AWS Lambda).
//!
//! On a copy that stays running, Telegram is asked for new messages all the time (long polling)
//! and Slack keeps a socket open (Socket Mode). AWS Lambda wakes only for a request and stops
//! after 15 minutes, so there Telegram works by webhook: Telegram posts to the function, with a
//! secret ([`telegram_webhook_secret`], made here and kept like the token) that graphrt checks
//! on every delivery, and the deploy tells Telegram the address (`setWebhook`). The online copy
//! (`graphrt serve --channel telegram|slack`) reads the tokens from its environment, so the
//! app's part is small, as for WhatsApp Business ([`super::whatsapp_online`]):
//! - the wizard sends the tokens once ([`save`]); they go to the credential store under the
//!   same names the local connectors use (`telegram:<agent id>`, `slack:<agent id>:bot|app`)
//!   and never come back to the webview;
//! - "Put it online" copies them as secrets of the online copy ([`deploy_secrets`]).
//!
//! A chatbot must not answer on the same bot from two places: a Telegram bot has one reader
//! at a time. The web host never starts the local connectors, and the desktop does not offer
//! these two features for its own computer, so the online copy is the only reader.

use serde::{Deserialize, Serialize};

use crate::credentials::CredentialStore;
use crate::error::{AppError, AppResult};

/// The variable `graphrt serve --channel telegram` reads the bot token from.
pub const TELEGRAM_ENV: &str = "TELEGRAM_BOT_TOKEN";
/// The variable that makes `graphrt serve --channel telegram` take a webhook instead of polling, and that every
/// delivery is checked with.
pub const TELEGRAM_WEBHOOK_ENV: &str = "TELEGRAM_WEBHOOK_SECRET";
/// The variables of `--channel slack` (Socket Mode): the bot token, then the app level token.
pub const SLACK_ENV_NAMES: [&str; 2] = ["SLACK_BOT_TOKEN", "SLACK_APP_TOKEN"];

const TELEGRAM_SHAPE: &str =
    "this is not a Telegram bot token. Copy the whole token @BotFather gave you, it looks like 123456:ABC-DEF…";
const SLACK_BOT_SHAPE: &str =
    "this is not a Slack bot token. Copy the Bot User OAuth Token from OAuth & Permissions, it starts with xoxb-";
const SLACK_APP_SHAPE: &str =
    "this is not a Slack app token. Make one under Basic Information, App-Level Tokens, with connections:write, it \
     starts with xapp-";

fn telegram_name(agent_id: &str) -> String {
    format!("telegram:{agent_id}")
}

fn telegram_webhook_name(agent_id: &str) -> String {
    format!("telegram:{agent_id}:webhook")
}

fn slack_name(agent_id: &str, part: &str) -> String {
    format!("slack:{agent_id}:{part}")
}

/// What the wizard sends: any of the three tokens. Keep `src/api/studioPublish.ts` in sync.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChatAppsInput {
    pub telegram_token: Option<String>,
    pub slack_bot_token: Option<String>,
    pub slack_app_token: Option<String>,
}

impl std::fmt::Debug for ChatAppsInput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ChatAppsInput(<redacted>)")
    }
}

/// Which apps have their tokens saved for a chatbot (never the tokens).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatAppsStatus {
    pub telegram: bool,
    pub slack: bool,
}

fn present(value: Option<&String>) -> Option<&str> {
    value.map(|value| value.trim()).filter(|value| !value.is_empty())
}

/// A Telegram bot token: `<bot id>:<secret>` on one line.
fn check_telegram(token: &str) -> AppResult<()> {
    let valid = token.split_once(':').is_some_and(|(id, secret)| {
        !id.is_empty()
            && id.bytes().all(|byte| byte.is_ascii_digit())
            && secret.len() >= 20
            && secret.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    });
    if valid {
        Ok(())
    } else {
        Err(AppError::InvalidInput(TELEGRAM_SHAPE.into()))
    }
}

fn check_slack(bot: &str, app: &str) -> AppResult<()> {
    let one_line = |token: &str| token.len() >= 20 && !token.contains(char::is_whitespace);
    if !(bot.starts_with("xoxb-") && one_line(bot)) {
        return Err(AppError::InvalidInput(SLACK_BOT_SHAPE.into()));
    }
    if !(app.starts_with("xapp-") && one_line(app)) {
        return Err(AppError::InvalidInput(SLACK_APP_SHAPE.into()));
    }
    Ok(())
}

/// Which apps of the chatbot have their tokens saved.
///
/// # Errors
/// Credential store errors.
pub fn status(credentials: &CredentialStore, agent_id: &str) -> AppResult<ChatAppsStatus> {
    let telegram = credentials.read_channel_secret(&telegram_name(agent_id))?.is_some();
    let slack = credentials.read_channel_secret(&slack_name(agent_id, "bot"))?.is_some()
        && credentials.read_channel_secret(&slack_name(agent_id, "app"))?.is_some();
    Ok(ChatAppsStatus { telegram, slack })
}

/// Checks the shape of what was sent and saves it. A token left out keeps what was saved; Slack
/// takes both of its tokens together.
///
/// # Errors
/// `InvalidInput` with a plain sentence for a token that cannot be one, or for one Slack token
/// without the other; credential store errors.
pub fn save(credentials: &CredentialStore, agent_id: &str, input: &ChatAppsInput) -> AppResult<ChatAppsStatus> {
    let telegram = present(input.telegram_token.as_ref());
    let bot = present(input.slack_bot_token.as_ref());
    let app = present(input.slack_app_token.as_ref());
    if let Some(token) = telegram {
        check_telegram(token)?;
    }
    let slack = match (bot, app) {
        (Some(bot), Some(app)) => {
            check_slack(bot, app)?;
            Some((bot, app))
        }
        (None, None) => None,
        (Some(_), None) => return Err(AppError::InvalidInput(SLACK_APP_SHAPE.into())),
        (None, Some(_)) => return Err(AppError::InvalidInput(SLACK_BOT_SHAPE.into())),
    };
    if let Some(token) = telegram {
        credentials.set_channel_secret(&telegram_name(agent_id), token)?;
    }
    if let Some((bot, app)) = slack {
        credentials.set_channel_secret(&slack_name(agent_id, "bot"), bot)?;
        credentials.set_channel_secret(&slack_name(agent_id, "app"), app)?;
    }
    status(credentials, agent_id)
}

/// Forgets the saved tokens of one app (`"telegram"` or `"slack"`).
///
/// # Errors
/// `InvalidInput` for another name; credential store errors.
pub fn forget(credentials: &CredentialStore, agent_id: &str, app: &str) -> AppResult<ChatAppsStatus> {
    match app {
        "telegram" => {
            credentials.delete_channel_secret(&telegram_name(agent_id))?;
            // A new bot (or the same one again) gets a new webhook secret.
            credentials.delete_channel_secret(&telegram_webhook_name(agent_id))?;
        }
        "slack" => {
            credentials.delete_channel_secret(&slack_name(agent_id, "bot"))?;
            credentials.delete_channel_secret(&slack_name(agent_id, "app"))?;
        }
        other => return Err(AppError::InvalidInput(format!("`{other}` is not a chat app"))),
    }
    status(credentials, agent_id)
}

/// One secret of the online copy: the variable, the credential it comes from and what to call it.
pub struct ChatAppSecret {
    pub env_name: &'static str,
    pub credential_name: String,
    pub friendly_name: &'static str,
    pub purpose: &'static str,
    pub value: String,
}

/// The secrets of the apps that are on, for "Put it online".
///
/// # Errors
/// `MissingCredentials` naming the app whose tokens were not saved; credential store errors.
pub fn deploy_secrets(
    credentials: &CredentialStore,
    agent_id: &str,
    telegram: bool,
    slack: bool,
) -> AppResult<Vec<ChatAppSecret>> {
    let mut secrets = Vec::new();
    let mut read = |env_name, credential_name: String, friendly_name, purpose, missing: &str| -> AppResult<()> {
        let value = credentials
            .read_channel_secret(&credential_name)?
            .ok_or_else(|| AppError::MissingCredentials(missing.to_owned()))?;
        secrets.push(ChatAppSecret { env_name, credential_name, friendly_name, purpose, value });
        Ok(())
    };
    if telegram {
        read(
            TELEGRAM_ENV,
            telegram_name(agent_id),
            "Telegram",
            "So it can answer people on Telegram",
            "Telegram (add the bot token of this chatbot)",
        )?;
    }
    if slack {
        let missing = "Slack (add the bot and app tokens of this chatbot)";
        read(SLACK_ENV_NAMES[0], slack_name(agent_id, "bot"), "Slack", "So it can answer people in Slack", missing)?;
        read(SLACK_ENV_NAMES[1], slack_name(agent_id, "app"), "Slack", "So it can answer people in Slack", missing)?;
    }
    Ok(secrets)
}

/// The webhook secret of a chatbot's Telegram bot on Lambda: made once (48 random letters and digits, which
/// Telegram accepts as a secret token) and kept in the credential store like the token, so a new version of
/// the agent keeps the secret its webhook was set with.
///
/// # Errors
/// Credential store errors, or no system randomness.
pub fn telegram_webhook_secret(credentials: &CredentialStore, agent_id: &str) -> AppResult<ChatAppSecret> {
    let credential_name = telegram_webhook_name(agent_id);
    let value = match credentials.read_channel_secret(&credential_name)? {
        Some(value) => value,
        None => {
            let value = random_secret()?;
            credentials.set_channel_secret(&credential_name, &value)?;
            value
        }
    };
    Ok(ChatAppSecret {
        env_name: TELEGRAM_WEBHOOK_ENV,
        credential_name,
        friendly_name: "Telegram",
        purpose: "So Telegram can reach it, and only Telegram",
        value,
    })
}

fn random_secret() -> AppResult<String> {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    // 62 does not divide 256: bytes above the largest multiple of 62 are skipped, so no letter is likelier.
    const LIMIT: u8 = 248;
    let mut secret = String::with_capacity(48);
    while secret.len() < 48 {
        let mut bytes = [0u8; 64];
        getrandom::fill(&mut bytes).map_err(|error| AppError::Internal(format!("no system randomness: {error}")))?;
        for byte in bytes.into_iter().filter(|byte| *byte < LIMIT) {
            if secret.len() < 48 {
                secret.push(char::from(ALPHABET[usize::from(byte) % ALPHABET.len()]));
            }
        }
    }
    Ok(secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TELEGRAM_TOKEN: &str = "123456:fakebottokenfakebottoken_1";
    const SLACK_BOT: &str = "xoxb-1111-2222-fakebottoken";
    const SLACK_APP: &str = "xapp-1-A111-2222-fakeapptoken";

    fn input(telegram: Option<&str>, bot: Option<&str>, app: Option<&str>) -> ChatAppsInput {
        ChatAppsInput {
            telegram_token: telegram.map(str::to_owned),
            slack_bot_token: bot.map(str::to_owned),
            slack_app_token: app.map(str::to_owned),
        }
    }

    #[test]
    fn saved_tokens_show_as_saved_and_never_come_back() {
        let store = CredentialStore::in_memory();
        assert_eq!(status(&store, "bot-1").unwrap(), ChatAppsStatus::default());
        let saved = save(&store, "bot-1", &input(Some(TELEGRAM_TOKEN), Some(SLACK_BOT), Some(SLACK_APP))).unwrap();
        assert_eq!(saved, ChatAppsStatus { telegram: true, slack: true });
        assert_eq!(status(&store, "bot-2").unwrap(), ChatAppsStatus::default());
        assert!(!format!("{:?}", input(Some(TELEGRAM_TOKEN), None, None)).contains("fakebottoken"));
    }

    #[test]
    fn a_token_left_out_keeps_what_was_saved() {
        let store = CredentialStore::in_memory();
        save(&store, "bot-1", &input(Some(TELEGRAM_TOKEN), None, None)).unwrap();
        let both = save(&store, "bot-1", &input(None, Some(SLACK_BOT), Some(SLACK_APP))).unwrap();
        assert_eq!(both, ChatAppsStatus { telegram: true, slack: true });
        let secrets = deploy_secrets(&store, "bot-1", true, false).unwrap();
        assert_eq!(secrets.len(), 1);
        assert_eq!((secrets[0].env_name, secrets[0].value.as_str()), (TELEGRAM_ENV, TELEGRAM_TOKEN));
    }

    #[test]
    fn tokens_that_cannot_be_tokens_are_refused_in_plain_words() {
        let store = CredentialStore::in_memory();
        for bad in ["hello", "123:short", "abc:fakebottokenfakebottoken_1", "1:a b"] {
            let error = save(&store, "bot-1", &input(Some(bad), None, None)).unwrap_err().to_string();
            assert!(error.contains("Telegram bot token"), "{bad}: {error}");
        }
        let swapped = save(&store, "bot-1", &input(None, Some(SLACK_APP), Some(SLACK_BOT))).unwrap_err().to_string();
        assert!(swapped.contains("xoxb-"), "{swapped}");
        let half = save(&store, "bot-1", &input(None, Some(SLACK_BOT), None)).unwrap_err().to_string();
        assert!(half.contains("xapp-"), "{half}");
        assert_eq!(status(&store, "bot-1").unwrap(), ChatAppsStatus::default());
    }

    #[test]
    fn nothing_is_saved_when_one_part_is_wrong() {
        let store = CredentialStore::in_memory();
        assert!(save(&store, "bot-1", &input(Some(TELEGRAM_TOKEN), Some("nope"), Some(SLACK_APP))).is_err());
        assert_eq!(status(&store, "bot-1").unwrap(), ChatAppsStatus::default());
    }

    #[test]
    fn deploy_secrets_name_the_app_whose_tokens_are_missing() {
        let store = CredentialStore::in_memory();
        let error = deploy_secrets(&store, "bot-1", true, false).map(|_| ()).unwrap_err().to_string();
        assert!(error.contains("Telegram"), "{error}");
        save(&store, "bot-1", &input(None, Some(SLACK_BOT), Some(SLACK_APP))).unwrap();
        let secrets = deploy_secrets(&store, "bot-1", false, true).unwrap();
        let names: Vec<_> = secrets.iter().map(|secret| secret.env_name).collect();
        assert_eq!(names, SLACK_ENV_NAMES);
        assert!(deploy_secrets(&store, "bot-1", false, false).unwrap().is_empty());
    }

    #[test]
    fn forgetting_one_app_keeps_the_other() {
        let store = CredentialStore::in_memory();
        save(&store, "bot-1", &input(Some(TELEGRAM_TOKEN), Some(SLACK_BOT), Some(SLACK_APP))).unwrap();
        assert_eq!(forget(&store, "bot-1", "telegram").unwrap(), ChatAppsStatus { telegram: false, slack: true });
        assert_eq!(forget(&store, "bot-1", "slack").unwrap(), ChatAppsStatus::default());
        assert!(forget(&store, "bot-1", "sms").is_err());
    }

    #[test]
    fn the_webhook_secret_is_made_once_and_forgotten_with_the_token() {
        let store = CredentialStore::in_memory();
        save(&store, "bot-1", &input(Some(TELEGRAM_TOKEN), None, None)).unwrap();
        let first = telegram_webhook_secret(&store, "bot-1").unwrap();
        assert_eq!(first.env_name, TELEGRAM_WEBHOOK_ENV);
        assert_eq!(first.value.len(), 48);
        assert!(first.value.bytes().all(|byte| byte.is_ascii_alphanumeric()), "{}", first.value);
        // The same secret on the next deploy: the webhook was set with it.
        assert_eq!(telegram_webhook_secret(&store, "bot-1").unwrap().value, first.value);
        assert_ne!(telegram_webhook_secret(&store, "bot-2").unwrap().value, first.value);
        forget(&store, "bot-1", "telegram").unwrap();
        assert_ne!(telegram_webhook_secret(&store, "bot-1").unwrap().value, first.value);
        // The token alone is what the wizard shows as saved.
        assert_eq!(status(&store, "bot-1").unwrap(), ChatAppsStatus::default());
    }
}
