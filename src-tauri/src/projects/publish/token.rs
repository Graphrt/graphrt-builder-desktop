//! The GitHub sign-in this computer already has, for Push to GitHub on the desktop: the GitHub
//! CLI's (`gh auth token`) or, without it, what git's credential helpers hold for github.com
//! (`git credential fill`). Nobody types a password or a token into the app, the token is
//! held in memory for one push and never stored, logged or shown, and prompts are turned off,
//! so a missing sign-in fails with a plain message instead of waiting.

use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncWriteExt as _;

use super::PublishFailure;
use crate::projects::github::GitTools;

const TOKEN_TIMEOUT: Duration = Duration::from_secs(20);

/// The token of the computer's GitHub sign-in.
///
/// # Errors
/// [`PublishFailure::ToolsMissing`] with neither `git` nor `gh`; [`PublishFailure::SignInNeeded`]
/// when neither knows a sign-in for github.com.
pub async fn find_token(tools: Option<GitTools>) -> Result<String, PublishFailure> {
    let Some(tools) = tools else { return Err(PublishFailure::ToolsMissing) };
    if let Some(gh) = &tools.gh {
        let mut command = tokio::process::Command::new(gh);
        base_command(&mut command, &tools);
        command.args(["auth", "token", "--hostname", "github.com"]);
        if let Some(token) = run(command, None).await {
            return Ok(token);
        }
    }
    let mut command = tokio::process::Command::new(&tools.git);
    base_command(&mut command, &tools);
    command.args(["credential", "fill"]);
    run(command, Some("protocol=https\nhost=github.com\n\n"))
        .await
        .and_then(|output| output.lines().find_map(|line| line.strip_prefix("password=").map(str::to_owned)))
        .filter(|token| !token.is_empty())
        .ok_or(PublishFailure::SignInNeeded)
}

fn base_command(command: &mut tokio::process::Command, tools: &GitTools) {
    crate::child_env::apply_tokio(command);
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "")
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    crate::projects::github::hide_console_window(command);
    if let Some(path_env) = &tools.path_env {
        command.env("PATH", path_env);
    }
}

/// Runs the command and gives what it printed on success; `None` for any failure.
async fn run(mut command: tokio::process::Command, input: Option<&str>) -> Option<String> {
    command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = command.spawn().ok()?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(text.as_bytes()).await.ok()?;
        drop(stdin);
    }
    let output = tokio::time::timeout(TOKEN_TIMEOUT, child.wait_with_output()).await.ok()?.ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}
