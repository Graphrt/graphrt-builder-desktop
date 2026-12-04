//! The project config `graphrt.yaml` (or `graphrt.yml`) at the root of an imported folder,
//! read the way `graphrt run` reads it (graphrt#224): relative paths against the file's
//! folder, `~/` against the home folder, unknown keys refused.
//!
//! The app uses `plugins` (plugin folders), `env_file` (where the project keeps its
//! credentials, only ever read after the person says so), `workflows` (the folder of the
//! workflow files), `model` (every AI step's model, when it names a provider the app connects),
//! `plugin_env` (settings of plugins for the project's runs, see `plugins::run_env`) and the
//! `run` budgets. The other keys are listed back as settings the app does not use
//! (`providers`, `mcp`, `knowledge`, ...; see `docs/import-project.md` for why).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{AppError, AppResult};
use crate::plugins::run_env::PluginEnv;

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
    plugin_env: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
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
    /// `plugin_env`: variables per plugin name, `./` and `~/` items made absolute.
    pub plugin_env: PluginEnv,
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
    let mut config = parse(&text, &file_name, folder, home_dir().as_deref())?;
    if !cfg!(feature = "desktop") {
        config.confine_to(folder)?;
    }
    Ok(Some(config))
}

impl ProjectConfig {
    /// For Graphrt Studio, whose server is shared and holds other people's files: a project from a
    /// zip or a repository may only name folders inside itself, and the server never reads a
    /// credential file it names or hands plugins paths it names.
    ///
    /// - `plugins` and `workflows` must be folders inside `root` (a `..` part, an absolute path
    ///   elsewhere or `~` is refused, in plain words);
    /// - `env_file` is dropped (the keys are entered in Connections);
    /// - `plugin_env` is dropped and listed with the settings the app does not apply.
    ///
    /// # Errors
    /// `InvalidInput` naming the setting that points outside the project.
    pub fn confine_to(&mut self, root: &Path) -> AppResult<()> {
        let inside = |path: &Path| {
            path.starts_with(root) && path.components().all(|part| !matches!(part, std::path::Component::ParentDir))
        };
        let outside = |setting: &str, path: &Path| {
            AppError::InvalidInput(format!(
                "{} sets `{setting}` to {}, which is outside the project folder: in Graphrt Studio a project can only \
                 name folders inside itself",
                self.file_name,
                path.display()
            ))
        };
        for dir in &self.plugin_dirs {
            if !inside(dir) {
                return Err(outside("plugins", dir));
            }
        }
        if let Some(folder) = &self.workflows {
            if !inside(folder) {
                return Err(outside("workflows", folder));
            }
        }
        self.env_file = None;
        if !self.plugin_env.is_empty() {
            self.plugin_env = PluginEnv::default();
            self.unused_keys.push("plugin_env".to_owned());
        }
        Ok(())
    }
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
    let plugin_env = plugin_env(&file.plugin_env, base, home).map_err(invalid)?;
    Ok(ProjectConfig {
        file_name: file_name.to_owned(),
        plugin_dirs: file.plugins.iter().map(|dir| resolve(dir)).collect(),
        env_file,
        workflows: file.workflows.as_deref().map(resolve),
        model,
        plugin_env,
        timeout_ms: file.run.timeout_ms,
        max_steps: file.run.max_steps,
        max_tokens_per_run: file.run.max_tokens_per_run,
        unused_keys,
    })
}

/// The `plugin_env` block as `graphrt run` reads it: every value a text (numbers and booleans
/// as written), and every comma-separated item that starts with `./`, `../` or `~/` (or is `.`,
/// `..` or `~`) made absolute against `base`, so the project's folders work wherever it is.
fn plugin_env(
    raw: &BTreeMap<String, BTreeMap<String, serde_json::Value>>,
    base: &Path,
    home: Option<&Path>,
) -> Result<PluginEnv, String> {
    let mut env = PluginEnv::new();
    for (plugin, variables) in raw {
        let mut resolved = BTreeMap::new();
        for (name, value) in variables {
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(format!("plugin_env.{plugin}: `{name}` is not an environment variable name"));
            }
            let text = match value {
                serde_json::Value::String(text) => text.clone(),
                serde_json::Value::Number(number) => number.to_string(),
                serde_json::Value::Bool(flag) => flag.to_string(),
                _ => return Err(format!("plugin_env.{plugin}.{name} must be a text, number or boolean")),
            };
            resolved.insert(name.clone(), resolve_path_items(&text, base, home));
        }
        env.insert(plugin.clone(), resolved);
    }
    Ok(env)
}

/// `./data,./templates` -> `/repo/data,/repo/templates`; other items as written.
fn resolve_path_items(value: &str, base: &Path, home: Option<&Path>) -> String {
    value
        .split(',')
        .map(|item| {
            let trimmed = item.trim();
            let relative = [".", "..", "~"].contains(&trimmed)
                || ["./", "../", "~/", ".\\", "..\\", "~\\"].iter().any(|prefix| trimmed.starts_with(prefix));
            if !relative {
                return item.to_owned();
            }
            let inside = trimmed.strip_prefix("./").or_else(|| trimmed.strip_prefix(".\\")).unwrap_or(trimmed);
            let home_rest = inside.strip_prefix("~\\").or_else(|| (inside == "~").then_some(""));
            let path = match (home_rest, home) {
                (Some(rest), Some(home)) => home.join(rest),
                _ if inside == "." => base.to_path_buf(),
                _ => resolve_path(inside, base, home),
            };
            path.display().to_string()
        })
        .collect::<Vec<_>>()
        .join(",")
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
    fn studio_keeps_a_project_to_its_own_folder() {
        let root = Path::new("/work/shop");
        let mut inside = parse_text(
            "plugins: [plugins, ./more]\nworkflows: flows\nenv_file: .env\nplugin_env:\n  x:\n    A: /etc\n",
        )
        .unwrap();
        assert!(inside.env_file.is_some() && !inside.plugin_env.is_empty());
        inside.confine_to(root).unwrap();
        assert!(inside.env_file.is_none(), "a credential file is never read on the server");
        assert!(inside.plugin_env.is_empty() && inside.unused_keys == ["plugin_env"]);
        assert_eq!(inside.workflows.as_deref(), Some(Path::new("/work/shop/flows")));

        for text in [
            "plugins: [../other]\n",
            "plugins: [/data/studio-files]\n",
            "plugins: [~/plugins]\n",
            "workflows: ../../data\n",
            "workflows: /etc\n",
            "workflows: a/../../b\n",
        ] {
            let mut config = parse_text(text).unwrap();
            let error = config.confine_to(root).unwrap_err().to_string();
            assert!(error.contains("outside the project folder"), "{text}: {error}");
        }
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
    fn plugin_env_paths_are_read_against_the_config_folder() {
        let config = parse_text(
            "plugin_env:\n  pptx-template:\n    PPTX_TEMPLATE_INPUT_DIRS: ./data, ../shared,/abs\n    \
             PPTX_TEMPLATE_OUTPUT_DIR: .\n    PPTX_TEMPLATE_TIMEOUT_MS: 60000\n    MODE: fast\n  duckdb:\n    \
             DUCKDB_ALLOWED_DIRS: ~/sales\n",
        )
        .unwrap();
        let env = &config.plugin_env["pptx-template"];
        let shop = |rest: &str| Path::new("/work/shop").join(rest).display().to_string();
        assert_eq!(env["PPTX_TEMPLATE_INPUT_DIRS"], format!("{},{},/abs", shop("data"), shop("../shared")));
        assert_eq!(env["PPTX_TEMPLATE_OUTPUT_DIR"], "/work/shop");
        assert_eq!(env["PPTX_TEMPLATE_TIMEOUT_MS"], "60000");
        assert_eq!(env["MODE"], "fast");
        assert_eq!(
            config.plugin_env["duckdb"]["DUCKDB_ALLOWED_DIRS"],
            Path::new("/home/me").join("sales").display().to_string()
        );
        assert!(config.unused_keys.is_empty());
        for bad in ["plugin_env: { a: { BAD-NAME: x } }\n", "plugin_env: { a: { X: [1] } }\n", "plugin_env: [a]\n"] {
            assert!(parse_text(bad).is_err(), "{bad}");
        }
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
