//! The project config `graphrt.yaml` (or `graphrt.yml`) at the root of an imported folder,
//! read the way `graphrt run` reads it (graphrt#224): relative paths against the file's
//! folder, `~/` against the home folder, unknown keys refused.
//!
//! The app uses `plugins` (plugin folders), `env_file` (where the project keeps its
//! credentials, only ever read after the person says so), `workflows` (the folder of the
//! workflow files), `model` (every AI step's model, when it names a provider the app connects)
//! and the `run` budgets. The other keys are listed back as settings the app does not use
//! (`providers`, `mcp`, `knowledge`, ...; see `docs/import-project.md` for why).

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{AppError, AppResult};

/// File names of a project config, in the order they are looked for.
pub const FILE_NAMES: [&str; 2] = ["graphrt.yaml", "graphrt.yml"];

/// Largest project config read (it holds a handful of paths).
const MAX_CONFIG_BYTES: u64 = 64 * 1024;

/// `env_file` as written: a path, or `{ path, optional }` (graphrt#239).
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum EnvFileEntry {
    Path(String),
    Detailed {
        path: String,
        #[serde(default)]
        optional: bool,
    },
}

/// The `run` block: budgets of every run.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunDefaults {
    timeout_ms: Option<u64>,
    max_steps: Option<u64>,
    max_tokens_per_run: Option<u64>,
    max_cost_per_run: Option<f64>,
}

/// A project config as written (the keys of graphrt's `ProjectFile`).
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile {
    #[serde(default)]
    plugins: Vec<String>,
    default_plugins: Option<bool>,
    #[serde(default)]
    trust_plugins: Vec<String>,
    env_file: Option<EnvFileEntry>,
    providers: Option<String>,
    mcp: Option<String>,
    knowledge: Option<String>,
    workflows: Option<String>,
    model: Option<String>,
    #[serde(default)]
    run: RunDefaults,
}

/// The credential file a project names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvFileRef {
    /// As written in the config (shown to people: `~/.config/...` reads better than a full path).
    pub written: String,
    /// Absolute.
    pub path: PathBuf,
    /// `{ optional: true }`: a missing file is not a problem.
    pub optional: bool,
}

/// What a project config gives the app, its paths made absolute.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProjectConfig {
    /// The config's file name (`graphrt.yaml`).
    pub file_name: String,
    /// Plugin folders: each holds plugin folders (like `graphrt run --plugins`).
    pub plugin_dirs: Vec<PathBuf>,
    pub env_file: Option<EnvFileRef>,
    /// Folder of the workflow files, when the config names one.
    pub workflows: Option<PathBuf>,
    pub timeout_ms: Option<u64>,
    pub max_steps: Option<u64>,
    pub max_tokens_per_run: Option<u64>,
    /// `model: provider/name`, applied to every AI step like `graphrt run --model`, when the
    /// provider is one the app connects.
    pub model: Option<(crate::credentials::ModelProvider, String)>,
    /// Keys the app reads but does not apply, by name (`providers`, `mcp`, ...).
    pub unused_keys: Vec<String>,
}

/// The project config at the root of `folder`, `None` when it has none.
///
/// # Errors
/// `InvalidInput` in plain words when the file cannot be read, is not YAML, or holds a key
/// or value graphrt would refuse.
pub fn find(folder: &Path) -> AppResult<Option<ProjectConfig>> {
    let Some(path) = FILE_NAMES.iter().map(|name| folder.join(name)).find(|path| path.is_file()) else {
        return Ok(None);
    };
    let file_name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let size = std::fs::metadata(&path).map(|metadata| metadata.len()).unwrap_or(0);
    if size > MAX_CONFIG_BYTES {
        return Err(AppError::InvalidInput(format!("{file_name} is larger than 64 KB, which no project config is")));
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|error| AppError::InvalidInput(format!("{file_name} could not be read ({error})")))?;
    parse(&text, &file_name, folder, home_dir().as_deref()).map(Some)
}

/// Parses a project config whose relative paths are read against `base`.
fn parse(text: &str, file_name: &str, base: &Path, home: Option<&Path>) -> AppResult<ProjectConfig> {
    let invalid = |why: String| AppError::InvalidInput(format!("{file_name} is not a valid project config: {why}"));
    let file: ProjectFile = if text.trim().is_empty() {
        ProjectFile::default()
    } else {
        let value: serde_json::Value = serde_saphyr::from_str(text).map_err(|error| invalid(error.to_string()))?;
        serde_json::from_value(value).map_err(|error| invalid(error.to_string()))?
    };
    let resolve = |raw: &str| resolve_path(raw, base, home);
    let mut unused_keys = Vec::new();
    let mut note = |used: bool, key: &str| {
        if used {
            unused_keys.push(key.to_owned());
        }
    };
    note(file.default_plugins.is_some(), "default_plugins");
    note(!file.trust_plugins.is_empty(), "trust_plugins");
    note(file.providers.is_some(), "providers");
    note(file.mcp.is_some(), "mcp");
    note(file.knowledge.is_some(), "knowledge");
    let model = file.model.as_deref().and_then(model_override);
    note(file.model.is_some() && model.is_none(), "model");
    note(file.run.max_cost_per_run.is_some(), "run.max_cost_per_run");
    let env_file = file.env_file.map(|entry| {
        let (written, optional) = match entry {
            EnvFileEntry::Path(path) => (path, false),
            EnvFileEntry::Detailed { path, optional } => (path, optional),
        };
        EnvFileRef { path: resolve(&written), written, optional }
    });
    Ok(ProjectConfig {
        file_name: file_name.to_owned(),
        plugin_dirs: file.plugins.iter().map(|dir| resolve(dir)).collect(),
        env_file,
        workflows: file.workflows.as_deref().map(resolve),
        model,
        timeout_ms: file.run.timeout_ms,
        max_steps: file.run.max_steps,
        max_tokens_per_run: file.run.max_tokens_per_run,
        unused_keys,
    })
}

/// `provider/name` with a provider the app connects (not a CLI of this computer, which the app
/// only uses when the person turns it on), else `None`.
fn model_override(raw: &str) -> Option<(crate::credentials::ModelProvider, String)> {
    let (provider, name) = raw.split_once('/')?;
    let provider: crate::credentials::ModelProvider =
        serde_json::from_value(serde_json::Value::String(provider.trim().to_owned())).ok()?;
    let name = name.trim();
    (provider.local_cli().is_none() && !name.is_empty()).then(|| (provider, name.to_owned()))
}

/// `raw` made absolute: `~/` against `home`, a relative path against `base`.
fn resolve_path(raw: &str, base: &Path, home: Option<&Path>) -> PathBuf {
    if let (Some(rest), Some(home)) = (raw.strip_prefix("~/"), home) {
        return home.join(rest);
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn parse_text(text: &str) -> AppResult<ProjectConfig> {
        parse(text, "graphrt.yaml", Path::new("/work/shop"), Some(Path::new("/home/me")))
    }

    #[test]
    fn reads_plugins_env_file_and_budgets() {
        let config = parse_text(
            "plugins: [plugins]\nenv_file: ~/.config/shop/.env\nrun:\n  timeout_ms: 900000\n  max_steps: 300\n",
        )
        .unwrap();
        assert_eq!(config.plugin_dirs, [PathBuf::from("/work/shop/plugins")]);
        let env_file = config.env_file.unwrap();
        assert_eq!(env_file.path, PathBuf::from("/home/me/.config/shop/.env"));
        assert_eq!(env_file.written, "~/.config/shop/.env");
        assert!(!env_file.optional);
        assert_eq!((config.timeout_ms, config.max_steps), (Some(900_000), Some(300)));
        assert!(config.unused_keys.is_empty());
    }

    #[test]
    fn an_optional_env_file_and_keys_the_app_does_not_apply() {
        let config =
            parse_text("env_file: {path: secrets.env, optional: true}\nmodel: openai/gpt-5.4-mini\nmcp: mcp.json\n")
                .unwrap();
        let env_file = config.env_file.unwrap();
        assert_eq!(env_file.path, PathBuf::from("/work/shop/secrets.env"));
        assert!(env_file.optional);
        // A provider the app connects: applied, not listed as unused.
        assert_eq!(config.model, Some((crate::credentials::ModelProvider::Openai, "gpt-5.4-mini".to_owned())));
        assert_eq!(config.unused_keys, ["mcp"]);
        let unknown = parse_text("model: my-gateway/llama\n").unwrap();
        assert_eq!((unknown.model, unknown.unused_keys), (None, vec!["model".to_owned()]));
    }

    #[test]
    fn an_empty_file_is_a_config_without_settings() {
        assert_eq!(parse_text("  \n").unwrap().plugin_dirs, Vec::<PathBuf>::new());
    }

    #[test]
    fn unknown_keys_are_refused_in_plain_words() {
        let error = parse_text("plugin: [plugins]\n").unwrap_err().to_string();
        assert!(error.contains("graphrt.yaml is not a valid project config"), "{error}");
        assert!(error.contains("plugin"), "{error}");
        let error = parse_text("run:\n  timeout: 5\n").unwrap_err().to_string();
        assert!(error.contains("timeout"), "{error}");
    }
}
