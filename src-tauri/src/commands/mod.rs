//! Tauri commands, grouped by feature. Each one only validates arguments and
//! delegates to its module; the frontend wrappers live in `src/api/`.
//! Argument names are camelCase on the JavaScript side (Tauri's default).

pub mod abilities;
pub mod agent_files;
pub mod agent_graph;
pub mod agent_tools;
pub mod agents;
pub mod app_settings;
pub mod app_update;
pub mod browser_recorder;
pub mod builder;
pub mod chains;
pub mod channels;
pub mod chatbot_setup;
pub mod collab;
pub mod conversations;
pub mod cost;
pub mod crash_reports;
pub mod credentials;
pub mod deploy;
pub mod heal;
pub mod knowledge;
pub mod learning;
pub mod mcp;
pub mod node_runtime;
pub mod notifications;
pub mod phone_access;
pub mod plugin_triggers;
pub mod plugins;
pub mod problems;
pub mod projects;
pub mod quality;
pub mod recordings;
pub mod run_review;
pub mod run_summary;
pub mod runs;
pub mod schedule_rules;
pub mod skills;
pub mod teams;
pub mod triggers;
pub mod trusted_hosts;
pub mod usage_summary;
pub mod versions;
