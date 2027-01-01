//! graphrt desktop backend.
//!
//! The UI is the React app in `../src`. This crate owns everything that needs
//! the operating system or the graphrt runtime:
//!
//! - [`storage`]: agents, versions, runs, events and schedules in SQLite
//! - [`credentials`]: provider API keys in the OS credential store
//! - [`flow`]: graphrt workflow validation and step summaries
//! - [`agent_builder`]: drafting an agent's workflow from plain language
//! - [`engine`]: running agents on graphrt and streaming events to the UI
//! - [`run_summary`]: plain-language run summaries and weekly agent stats
//! - [`run_provenance`]: where the figures of a run's answer come from (facts, sources, figures without one)
//! - [`usage_summary`]: run and model-token totals since a date (Home "This month")
//! - [`run_review`]: what a paused run waits for (review screen)
//! - [`scheduler`]: starting scheduled runs while the app is running
//! - [`conversations`]: chatbot conversations, the bot's replies and hand-offs
//! - [`chatbot_setup`]: a chatbot's persona, hand-off rules, knowledge and channels
//! - [`teams`]: a team's activity, guardrails and coordinator chat
//! - [`agent_steps`]: agents used as steps and team members (the `agents` tool provider)
//! - [`chains`]: starting the next agent of a chain when a run finishes
//! - [`knowledge`]: knowledge bases (graphrt-rag) agents can search
//! - [`node_runtime`]: the Node.js plugins run on (downloaded on demand) and Playwright's browser
//! - [`plugins`]: graphrt plugins from the catalog (node kinds and tools for every run)
//! - [`plugin_triggers`]: plugin events ("When a meeting is recorded") that start agents
//! - [`live_view`]: live frames of the headless browser a plugin step drives
//! - [`problems`]: what went wrong (failed runs, missing keys, plugins, schedules) and retries
//! - [`mcp`]: MCP servers the user adds; their tools for every run (graphrt-mcp)
//! - [`workflow_secrets`]: every workflow secret across agents and MCP servers
//! - [`desktop`]: menu bar / tray icon, notifications, keep running when closed, launch at login
//! - [`crash_reports`]: local, scrubbed crash reports (panic hook, frontend errors); no telemetry
//! - [`deploy`]: Put it online: running agents with an online provider or on an IT team's server
//! - [`commands`]: the Tauri commands the frontend calls

pub mod agent_builder;
pub mod agent_files;
pub mod agent_graph;
pub mod agent_steps;
pub mod azure_openai;
pub mod bedrock;
pub mod blank_agent;
pub mod browser_recorder;
pub mod chains;
pub mod chatbot_setup;
pub mod child_env;
pub mod collab;
pub mod commands;
pub mod conversations;
pub mod cost;
pub mod crash_reports;
pub mod credentials;
pub mod deck_map;
pub mod deploy;
pub mod desktop;
pub mod engine;
pub mod error;
pub mod flow;
pub mod graphrt_credit;
pub mod heal;
pub mod host;
pub mod knowledge;
pub mod learning;
#[cfg(target_os = "linux")]
pub mod linux_display;
pub mod live_view;
pub mod local_cli;
mod local_model;
#[cfg(feature = "desktop")]
mod logging;
pub mod mcp;
pub mod memory;
pub mod model_catalog;
pub mod model_fallbacks;
pub mod model_lifecycle;
pub mod model_rules;
pub mod node_runtime;
pub mod notifications;
pub mod ollama_check;
#[cfg(feature = "phone-access")]
pub mod phone_access;
#[cfg(not(feature = "phone-access"))]
#[path = "phone_access_disabled.rs"]
pub mod phone_access;
pub mod plugin_triggers;
pub mod plugins;
pub mod problems;
pub mod projects;
pub mod quality;
pub mod recordings;
pub mod run_budget;
pub mod run_files;
pub mod run_prefill;
pub mod run_provenance;
pub mod run_review;
pub mod run_summary;
pub mod scheduler;
pub mod scratch;
pub mod skills;
pub mod state;
pub mod storage;
pub mod teams;
pub mod ui_blocks;
pub mod usage_summary;
pub mod workflow_secrets;

// Only Unix tests write fake executables.
#[cfg(all(test, unix))]
mod test_support;

use std::path::PathBuf;
use std::sync::Arc;

#[cfg(feature = "desktop")]
use tauri::Manager;

use crate::chains::{ChainRunner, ChainingSink};
use crate::conversations::ConversationEventSink;
use crate::credentials::CredentialStore;
use crate::engine::tauri_sink::TauriRunEventSink;
use crate::engine::{RunEventSink, RunManager};
use crate::host::EventHandle;
use crate::state::AppState;
use crate::storage::Database;

/// Calls `$callback!` with every command the UI can call: the one list both hosts serve
/// (Tauri's `invoke_handler` in the app, `/rpc/<name>` in Graphrt Studio, where the
/// desktop-only ones answer `desktop_only`).
#[macro_export]
#[doc(hidden)]
macro_rules! for_each_command {
    ($callback:ident) => {
        $callback! {
            commands::agents::list_agents,
            commands::agents::get_agent,
            commands::agents::create_blank_agent,
            commands::agents::rename_agent,
            commands::agents::set_agent_status,
            commands::agents::delete_agent,
            commands::agents::list_agent_versions,
            commands::agents::restore_agent_version,
            commands::credentials::set_api_key,
            commands::credentials::delete_api_key,
            commands::credentials::connect_azure_openai,
            commands::credentials::connect_bedrock,
            commands::credentials::connect_graphrt_credit,
            commands::credentials::get_graphrt_credit_balance,
            commands::credentials::confirm_graphrt_credit_step,
            commands::credentials::sign_in_graphrt_credit,
            commands::credentials::graphrt_credit_uses_account,
            commands::credentials::start_graphrt_top_up,
            commands::credentials::list_provider_statuses,
            commands::credentials::check_ollama,
            commands::credentials::get_default_model,
            commands::credentials::get_default_model_closing,
            commands::credentials::set_default_model,
            commands::credentials::set_ollama_base_url,
            commands::credentials::list_available_models,
            commands::credentials::set_local_cli_enabled,
            commands::credentials::set_local_cli_uses_own_plan,
            commands::credentials::check_local_cli,
            commands::credentials::open_model_install_page,
            commands::credentials::get_welcome_choice,
            commands::credentials::set_welcome_choice,
            commands::credentials::list_workflow_secrets,
            commands::credentials::set_workflow_secret,
            commands::credentials::set_agent_setting,
            commands::credentials::add_workflow_secret,
            commands::credentials::delete_workflow_secret,
            commands::credentials::list_all_workflow_secrets,
            commands::mcp::list_mcp_servers,
            commands::mcp::add_mcp_server,
            commands::mcp::remove_mcp_server,
            commands::mcp::test_mcp_server,
            commands::mcp::sign_in_mcp_server,
            commands::mcp::cancel_mcp_sign_in,
            commands::mcp::sign_out_mcp_server,
            commands::mcp::set_mcp_tool_approval,
            commands::builder::build_agent,
            commands::builder::answer_build_spend,
            commands::builder::list_build_modes,
            commands::builder::suggest_file_roles,
            commands::builder::inspect_builder_attachments,
            commands::builder::revise_agent,
            commands::builder::list_builder_messages,
            commands::builder::stop_agent_revision,
            commands::builder::test_run_agent,
            commands::builder::get_flow_summary,
            commands::agent_graph::get_agent_graph,
            commands::agent_graph::get_node_kinds,
            commands::agent_graph::save_agent_graph,
            commands::agent_graph::get_node_layout,
            commands::agent_graph::save_node_layout,
            commands::agent_graph::validate_agent_graph,
            commands::agent_graph::get_canvas_notes,
            commands::agent_graph::save_canvas_notes,
            commands::agent_graph::get_agent_edit_state,
            commands::agent_graph::get_tool_input_schemas,
            commands::runs::start_run,
            commands::runs::resume_run,
            commands::runs::abort_run,
            commands::runs::list_runs,
            commands::runs::get_run,
            commands::runs::list_run_events,
            commands::run_summary::get_run_summary,
            commands::run_summary::get_run_provenance,
            commands::run_summary::list_agent_run_stats,
            commands::run_summary::list_partial_runs,
            commands::run_summary::open_card_link,
            commands::run_summary::open_run_file,
            commands::run_summary::open_run_file_folder,
            commands::usage_summary::get_usage_summary,
            commands::heal::propose_run_fix,
            commands::heal::apply_run_fix,
            commands::heal::reject_run_fix,
            commands::cost::estimate_agent_cost,
            commands::cost::get_savings_plan,
            commands::cost::try_cheaper_models,
            commands::cost::apply_model_changes,
            commands::cost::list_closing_models,
            commands::cost::replace_closing_models,
            commands::recordings::get_run_recording,
            commands::recordings::list_recorded_runs,
            commands::recordings::replay_run,
            commands::recordings::run_again_recorded,
            commands::recordings::compare_run_recordings,
            commands::recordings::delete_run_recording,
            commands::run_review::get_run_review,
            commands::run_review::get_run_inputs,
            commands::run_review::get_last_run_inputs,
            commands::triggers::list_triggers,
            commands::triggers::create_trigger,
            commands::triggers::update_trigger,
            commands::triggers::set_trigger_enabled,
            commands::triggers::delete_trigger,
            commands::triggers::preview_schedule,
            commands::agent_files::get_agent_file_abilities,
            commands::agent_files::pick_chat_attachments,
            commands::agent_files::attach_dropped_chat_files,
            commands::agent_files::discard_chat_attachment,
            commands::agent_files::list_run_files,
            commands::agent_files::preview_agent_file,
            commands::agent_files::save_agent_file,
            commands::conversations::list_conversations,
            commands::conversations::count_conversations,
            commands::conversations::get_conversation,
            commands::conversations::start_test_conversation,
            commands::conversations::send_customer_message,
            commands::conversations::send_customer_card_answer,
            commands::conversations::take_over,
            commands::conversations::hand_back,
            commands::conversations::send_operator_reply,
            commands::conversations::close_conversation,
            commands::conversations::set_bot_enabled,
            commands::conversations::get_bot_enabled,
            commands::versions::compare_agent_versions,
            commands::versions::get_version_flow_summary,
            commands::quality::get_agent_quality,
            commands::quality::add_agent_tests,
            commands::quality::update_agent_test,
            commands::quality::delete_agent_test,
            commands::quality::suggest_agent_tests,
            commands::quality::start_agent_check,
            commands::quality::get_agent_check,
            commands::quality::set_agent_quality_settings,
            commands::quality::create_agent_release,
            commands::quality::use_agent_release,
            commands::chains::list_chains,
            commands::chains::get_chain,
            commands::chains::create_chain,
            commands::chains::update_chain,
            commands::chains::delete_chain,
            commands::chains::set_chain_status,
            commands::chains::test_chain,
            commands::agent_tools::list_agent_steps,
            commands::agent_tools::get_team,
            commands::agent_tools::add_agent_step,
            commands::agent_tools::add_team_member,
            commands::teams::list_team_activity,
            commands::teams::get_team_guardrails,
            commands::teams::set_team_max_agent_calls,
            commands::teams::list_coordinator_chat,
            commands::teams::send_coordinator_message,
            commands::trusted_hosts::list_trusted_lookup_hosts,
            commands::trusted_hosts::add_trusted_lookup_host,
            commands::trusted_hosts::remove_trusted_lookup_host,
            commands::chatbot_setup::get_chatbot_setup,
            commands::channels::check_telegram_token,
            commands::channels::connect_telegram,
            commands::channels::disconnect_telegram,
            commands::channels::get_telegram_connection,
            commands::channels::check_slack_tokens,
            commands::channels::connect_slack,
            commands::channels::disconnect_slack,
            commands::channels::get_slack_connection,
            commands::channels::get_whatsapp_web_channel,
            commands::channels::set_whatsapp_web_chatbot,
            commands::channels::get_whatsapp_business_setup,
            commands::channels::save_whatsapp_business,
            commands::channels::reveal_whatsapp_verify_token,
            commands::channels::forget_whatsapp_business,
            commands::channels::get_teams_setup,
            commands::channels::save_teams_bot,
            commands::channels::forget_teams_bot,
            commands::channels::get_online_chat_apps,
            commands::channels::save_online_chat_apps,
            commands::channels::forget_online_chat_app,
            commands::channels::get_slack_events_setup,
            commands::channels::save_slack_events,
            commands::channels::forget_slack_events,
            commands::chatbot_setup::save_chatbot_settings,
            commands::chatbot_setup::attach_chatbot_knowledge,
            commands::chatbot_setup::detach_chatbot_knowledge,
            commands::knowledge::list_knowledge_bases,
            commands::knowledge::get_knowledge_base,
            commands::knowledge::create_knowledge_base,
            commands::knowledge::rename_knowledge_base,
            commands::knowledge::delete_knowledge_base,
            commands::knowledge::add_knowledge_source,
            commands::knowledge::remove_knowledge_source,
            commands::knowledge::sync_knowledge_base,
            commands::knowledge::update_knowledge_settings,
            commands::knowledge::search_knowledge,
            commands::knowledge::add_knowledge_connector_source,
            commands::knowledge::set_knowledge_source_schedule,
            commands::knowledge::sync_knowledge_source,
            commands::knowledge::knowledge_connector_sign_in_setup,
            commands::knowledge::sign_in_knowledge_connector,
            commands::knowledge::start_knowledge_connector_web_sign_in,
            commands::knowledge::wait_knowledge_connector_web_sign_in,
            commands::knowledge::list_knowledge_documents,
            commands::knowledge::list_knowledge_chunks,
            commands::knowledge::preview_knowledge_retrieval,
            commands::app_settings::get_app_settings,
            commands::notifications::list_notifications,
            commands::notifications::get_unread_notification_count,
            commands::notifications::mark_notifications_read,
            commands::notifications::mark_all_notifications_read,
            commands::notifications::clear_read_notifications,
            commands::notifications::get_notification_preferences,
            commands::notifications::set_notification_preference,
            commands::notifications::send_test_notification,
            commands::app_update::notify_app_update,
            commands::app_update::get_update_install_blocker,
            commands::app_update::relaunch_after_update,
            commands::app_update::quit_app,
            commands::app_update::open_release_notes_link,
            commands::app_settings::update_app_settings,
            commands::app_settings::export_agents,
            commands::app_settings::delete_all_data,
            commands::app_settings::get_data_folder_path,
            commands::app_settings::reveal_data_folder,
            commands::app_settings::get_onboarding_tour_status,
            commands::app_settings::set_onboarding_tour_status,
            commands::deploy::graphrt_cli_info,
            commands::deploy::install_graphrt_cli,
            commands::deploy::list_deploy_accounts,
            commands::deploy::connect_deploy_account,
            commands::deploy::disconnect_deploy_account,
            commands::deploy::connect_fly_account,
            commands::deploy::connect_google_service_account,
            commands::deploy::sign_in_google_cloud,
            commands::deploy::cancel_google_cloud_sign_in,
            commands::deploy::list_aws_profiles,
            commands::deploy::connect_aws_profile,
            commands::deploy::list_google_cloud_projects,
            commands::deploy::open_google_cloud_page,
            commands::deploy::open_deploy_fix,
            commands::deploy::read_kubeconfig_contexts,
            commands::deploy::check_deploy_compatibility,
            commands::deploy::apply_deploy_fix,
            commands::deploy::get_deploy_review,
            commands::deploy::deploy_agent,
            commands::deploy::cancel_deploy,
            commands::deploy::get_agent_deployment,
            commands::deploy::refresh_agent_deployment,
            commands::deploy::manage_agent_deployment,
            commands::deploy::rotate_deployment_api_key,
            commands::deploy::promote_agent_to_prod,
            commands::deploy::list_environment_keys,
            commands::deploy::set_environment_key,
            commands::deploy::list_deployment_api_keys,
            commands::deploy::add_deployment_api_key,
            commands::deploy::revoke_deployment_api_key,
            commands::deploy::plan_runtime_update,
            commands::deploy::update_agent_runtime,
            commands::deploy::list_deployed_versions,
            commands::deploy::list_online_runs,
            commands::deploy::list_own_servers,
            commands::deploy::connect_own_server,
            commands::deploy::remove_own_server,
            commands::deploy::export_agent_file,
            commands::deploy::get_own_server_instructions,
            commands::deploy::get_live_online_features,
            commands::deploy::list_paired_devices,
            commands::deploy::pair_device,
            commands::deploy::show_device_pairing,
            commands::deploy::revoke_paired_device,
            commands::collab::collab_status,
            commands::collab::collab_check_server,
            commands::collab::collab_set_server,
            commands::collab::collab_sign_in,
            commands::collab::collab_sign_out,
            commands::collab::collab_preview_invite,
            commands::collab::collab_join,
            commands::collab::collab_workspaces,
            commands::collab::collab_create_workspace,
            commands::collab::collab_workspace,
            commands::collab::collab_invite,
            commands::collab::collab_set_member,
            commands::collab::collab_share_agent,
            commands::collab::collab_open_project,
            commands::collab::collab_stop_sharing,
            commands::collab::collab_agent,
            commands::collab::collab_set_focus,
            commands::phone_access::phone_access_status,
            commands::phone_access::save_phone_access,
            commands::phone_access::phone_access_activity,
            commands::deploy::open_deploy_link,
            commands::node_runtime::node_runtime_info,
            commands::node_runtime::install_browser_runtime,
            commands::node_runtime::install_node_runtime,
            commands::node_runtime::remove_node_runtime,
            commands::abilities::get_agent_abilities,
            commands::abilities::set_agent_ability,
            commands::abilities::set_agent_spending_limit,
            commands::abilities::get_agent_memory,
            commands::abilities::list_memory_notes,
            commands::abilities::get_memory_graph,
            commands::abilities::delete_memory_note,
            commands::abilities::decide_memory_note,
            commands::abilities::forget_memory_person,
            commands::learning::get_agent_learning,
            commands::learning::decide_lesson,
            commands::learning::edit_lesson,
            commands::learning::delete_lesson,
            commands::learning::apply_lesson_to_everyone,
            commands::learning::forget_learning_person,
            commands::learning::add_learning_note,
            commands::learning::set_auto_learn,
            commands::learning::set_agent_uses_learning,
            commands::learning::record_run_feedback,
            commands::learning::record_reply_feedback,
            commands::learning::suggest_notes_from_runs,
            commands::learning::draft_skill_from_notes,
            commands::skills::list_installed_skills,
            commands::skills::list_skill_catalog,
            commands::skills::review_catalog_skill,
            commands::skills::install_catalog_skill,
            commands::skills::draft_skill,
            commands::skills::get_authored_skill_draft,
            commands::skills::review_authored_skill,
            commands::skills::install_authored_skill,
            commands::skills::set_skill_permissions,
            commands::skills::set_skill_enabled,
            commands::skills::remove_skill,
            commands::skills::list_agent_skills,
            commands::skills::set_agent_step_skills,
            commands::plugins::list_plugin_catalog,
            commands::plugins::list_plugin_catalog_steps,
            commands::plugins::list_plugin_versions,
            commands::plugins::install_plugin_version,
            commands::plugins::search_plugin_catalog,
            commands::plugins::list_installed_plugins,
            commands::plugins::list_plugin_templates,
            commands::plugins::create_agent_from_plugin_template,
            commands::plugins::install_plugin,
            commands::plugins::install_local_plugin,
            commands::projects::inspect_project_folder,
            commands::projects::clone_github_project,
            commands::projects::download_github_project,
            commands::projects::unpack_project_zip,
            commands::projects::discard_github_project,
            commands::projects::prepare_project_plugin_environment,
            commands::projects::link_project_plugin,
            commands::projects::import_project,
            commands::projects::use_project_env_file,
            commands::projects::get_agent_project,
            commands::projects::list_agent_files,
            commands::projects::read_agent_file,
            commands::projects::set_builder_writes,
            commands::projects::save_project_file,
            commands::projects::export_agent_project,
            commands::projects::plan_sample_check,
            commands::projects::write_sample_check,
            commands::projects::github_push_status,
            commands::projects::github_push_repositories,
            commands::projects::github_push_preview,
            commands::projects::github_push_run,
            commands::projects::reload_agent_project,
            commands::plugins::update_plugin,
            commands::plugins::update_all_plugins,
            commands::plugins::list_plugin_auto_updates,
            commands::plugins::remove_plugin,
            commands::plugins::set_plugin_trusted,
            commands::plugins::set_plugin_tool_runs_without_asking,
            commands::plugins::set_plugin_config,
            commands::plugins::delete_plugin_config,
            commands::plugins::browser_runtime_status,
            commands::plugins::plugin_browser_status,
            commands::plugins::install_plugin_browser,
            commands::plugins::run_plugin_action,
            commands::plugins::check_plugin_session,
            commands::browser_recorder::begin_browser_recording,
            commands::browser_recorder::browser_watch_support,
            commands::browser_recorder::finish_browser_login,
            commands::browser_recorder::get_browser_recording,
            commands::browser_recorder::pause_browser_recording,
            commands::browser_recorder::resume_browser_recording,
            commands::browser_recorder::mark_browser_step_sensitive,
            commands::browser_recorder::stop_browser_recording,
            commands::browser_recorder::cancel_browser_recording,
            commands::browser_recorder::save_browser_recording,
            commands::plugins::list_agent_plugin_requirements,
            commands::plugins::open_plugin_readme,
            commands::plugins::open_plugin_repository,
            commands::plugins::get_plugin_icon,
            commands::problems::list_problems,
            commands::problems::get_failed_run_report,
            commands::problems::retry_run,
            commands::schedule_rules::get_schedule_rules,
            commands::schedule_rules::update_schedule_rules,
            commands::schedule_rules::list_scheduled_runs,
            commands::crash_reports::list_crash_reports,
            commands::crash_reports::get_crash_report,
            commands::crash_reports::delete_all_crash_reports,
            commands::crash_reports::export_crash_reports,
            commands::crash_reports::report_frontend_error,
            commands::crash_reports::get_crash_notice,
            commands::crash_reports::dismiss_crash_notice,
            commands::crash_reports::get_crash_report_sharing,
            commands::crash_reports::set_crash_report_sharing,
            commands::crash_reports::open_crash_report_issue,
            commands::crash_reports::open_problem_report,
            commands::crash_reports::get_problem_report_details,
            commands::plugin_triggers::list_plugin_triggers,
            commands::plugin_triggers::get_agent_plugin_trigger,
            commands::plugin_triggers::set_agent_plugin_trigger,
        }
    };
}

/// `tauri::generate_handler!` over [`for_each_command!`].
#[cfg(feature = "desktop")]
macro_rules! tauri_handler {
    ($($($segment:ident)::+),* $(,)?) => {
        tauri::generate_handler![$($($segment)::+),*]
    };
}

/// Graphrt Studio's command table over [`for_each_command!`]: `(name, handler)` pairs.
#[cfg(all(feature = "studio", not(feature = "desktop")))]
macro_rules! rpc_table {
    ($($($segment:ident)::+),* $(,)?) => {
        &[$(($($segment)::+::NAME, $($segment)::+::rpc as $crate::host::rpc::RpcHandler)),*]
    };
}

/// Every command Graphrt Studio serves, by name.
#[cfg(all(feature = "studio", not(feature = "desktop")))]
pub fn rpc_commands() -> &'static [(&'static str, host::rpc::RpcHandler)] {
    for_each_command!(rpc_table)
}

#[cfg(all(feature = "studio", feature = "desktop"))]
compile_error!("build Graphrt Studio without the desktop app: --no-default-features --features studio");

pub const DATABASE_FILE_NAME: &str = "graphrt.db";

/// How long Graphrt Studio waits for an earlier server's lock on the database to go.
#[cfg(all(feature = "studio", not(feature = "desktop")))]
const STUDIO_DATABASE_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(90);

/// Graphrt Studio keeps the file on a network volume and is its only user (see
/// `Database::open_exclusive`); the desktop app keeps the usual shared mode.
#[cfg(all(feature = "studio", not(feature = "desktop")))]
fn open_database(path: &std::path::Path) -> error::AppResult<Database> {
    Database::open_exclusive(path, STUDIO_DATABASE_LOCK_WAIT)
}

#[cfg(not(all(feature = "studio", not(feature = "desktop"))))]
fn open_database(path: &std::path::Path) -> error::AppResult<Database> {
    Database::open(path)
}

/// What the host program adds around the backend: the desktop app's notifications, tray
/// and keep-awake; nothing in Graphrt Studio.
pub trait HostHooks {
    /// Wraps the sink that sends run events to the UI.
    fn run_sink(&self, ui_sink: Arc<dyn RunEventSink>, _db: &Arc<Database>) -> Arc<dyn RunEventSink> {
        ui_sink
    }

    /// Wraps the sink that sends conversation events to the UI.
    fn conversation_sink(
        &self,
        ui_sink: Arc<dyn ConversationEventSink>,
        _db: &Arc<Database>,
    ) -> Arc<dyn ConversationEventSink> {
        ui_sink
    }

    /// Starts the host's own background work once every service is up.
    fn started(&self, _db: &Arc<Database>) {}

    /// The ways this host reaches people outside the app (the operating system's notification
    /// in the desktop app, browser push in Studio), added to the notification center.
    fn notification_channels(&self) -> Vec<Arc<dyn notifications::NotificationChannel>> {
        Vec::new()
    }
}

/// A host without additions (Graphrt Studio, tools).
#[derive(Debug, Default)]
pub struct NoHostHooks;

impl HostHooks for NoHostHooks {}

/// Where a host keeps the backend's data and how the backend reaches the UI.
pub struct HostSetup<'h> {
    /// The folder of `graphrt.db`, knowledge bases, plugins and agent files.
    pub data_dir: PathBuf,
    /// Where keys and secrets are kept (the OS keychain in the app, the encrypted
    /// store in Studio).
    pub credentials: Arc<CredentialStore>,
    /// UI events (Tauri events in the app, the SSE broadcast in Studio).
    pub events: EventHandle,
    pub hooks: &'h dyn HostHooks,
    /// Graphrt Studio: publish to Lambda with the server's role (`None` in the app).
    pub deploy_server: Option<deploy::server::ServerDeploy>,
    /// Graphrt Studio air-gapped: a folder that mirrors the plugin catalog, the plugin files and the
    /// Node.js runtime (see [`plugins::download::MirrorDownloader`]). Plugins and the runtime are then
    /// read from it and nothing is downloaded; the online plugin search is off. `None`: the internet.
    pub plugin_mirror: Option<PathBuf>,
}

/// Opens storage, wires the run engine and scheduler, and returns the state every
/// command uses.
///
/// Only what the first screen and the first runs need happens here: migrations,
/// interrupted-run recovery, the installed plugins and MCP servers (published before
/// the scheduler starts, since its first tick may start a run at once). Pruning old
/// run events and publishing the saved plugin catalog wait for
/// [`spawn_deferred_startup`], after the UI is shown.
///
/// The variable a Studio host sets on a process it starts after it stopped the previous one for using
/// more memory than the team's limit; the value is the limit in MB.
const STOPPED_FOR_MEMORY_ENV: &str = "STUDIO_STOPPED_FOR_MEMORY_MB";

/// The memory limit (MB) the host stopped the previous process for, when it says so.
fn memory_limit_of_last_stop(read: &dyn Fn(&str) -> Option<String>) -> Option<u64> {
    read(STOPPED_FOR_MEMORY_ENV)?.trim().parse().ok().filter(|limit| *limit > 0)
}

/// @throws Box<dyn Error> - when the data folder or the database cannot be opened, or an
///         HTTP client cannot be built
pub fn build_app_state(setup: HostSetup<'_>) -> Result<AppState, Box<dyn std::error::Error>> {
    let HostSetup { data_dir, credentials, events, hooks, deploy_server, plugin_mirror } = setup;
    std::fs::create_dir_all(&data_dir)?;
    let db = Arc::new(open_database(&data_dir.join(DATABASE_FILE_NAME))?);
    match db.fail_interrupted_runs_with(memory_limit_of_last_stop(&|name| std::env::var(name).ok())) {
        Ok(count) if count > 0 => log::info!("marked {count} interrupted runs as failed"),
        Ok(_) => {}
        Err(error) => log::warn!("could not clean up interrupted runs: {error}"),
    }
    let notifications = Arc::new(notifications::NotificationCenter::new(db.clone(), events.clone()));
    for channel in hooks.notification_channels() {
        notifications.add_channel(channel);
    }
    let live_view_waker = live_view::spawn(
        data_dir.join(live_view::LIVE_VIEW_DIR_NAME),
        Arc::new(live_view::TauriLiveViewSink::new(events.clone())),
    );
    let ui_sink: Arc<dyn RunEventSink> = Arc::new(notifications::sinks::RunNotifyingSink::new(
        Arc::new(TauriRunEventSink::new(events.clone())),
        notifications.clone(),
        db.clone(),
    ));
    let host_sink = hooks.run_sink(ui_sink, &db);
    let chain_runner = Arc::new(ChainRunner::new(db.clone()));
    let chaining_sink = Arc::new(ChainingSink::new(host_sink, chain_runner.clone()));
    let sink = Arc::new(live_view::WakeOnRunActivity::new(chaining_sink, live_view_waker));
    #[cfg(feature = "phone-access")]
    let phone_access = Arc::new(phone_access::PhoneAccess::new(
        db.clone(),
        &data_dir,
        Arc::new(phone_access::TauriPhoneAccessEvents::new(events.clone())),
    ));
    #[cfg(feature = "phone-access")]
    let sink = Arc::new(phone_access::push::PhonePushSink::new(sink, phone_access.clone()));
    #[cfg(not(feature = "phone-access"))]
    let phone_access = Arc::new(phone_access::PhoneAccess);
    let agent_files = Arc::new(agent_files::AgentFiles::new(&data_dir));
    let recordings = Arc::new(recordings::RecordingStore::new(&data_dir));
    let runs = Arc::new(
        RunManager::new(db.clone(), credentials.clone(), sink)
            .with_agent_files(agent_files.clone())
            .with_recordings(recordings.clone()),
    );
    chain_runner.attach(&runs);
    phone_access.attach(runs.clone());
    let conversation_sink = hooks.conversation_sink(
        Arc::new(notifications::sinks::ChatNotifyingSink::new(
            Arc::new(conversations::tauri_sink::TauriConversationEventSink::new(events.clone())),
            notifications.clone(),
            db.clone(),
        )),
        &db,
    );
    let telegram = Arc::new(conversations::channels::telegram::TelegramService::new(db.clone(), credentials.clone())?);
    let slack = Arc::new(conversations::channels::slack::SlackService::new(db.clone(), credentials.clone())?);
    let knowledge = Arc::new(knowledge::KnowledgeService::new(
        db.clone(),
        credentials.clone(),
        data_dir.join(knowledge::KNOWLEDGE_DIR_NAME),
        Arc::new(notifications::producers::NotifyingKnowledgeSink::new(
            Arc::new(knowledge::events::TauriKnowledgeEventSink::new(events.clone())),
            notifications.clone(),
            db.clone(),
        )),
    ));
    let downloader: Arc<dyn plugins::download::Downloader> = Arc::new(plugins::download::HttpsDownloader::new()?);
    let deploy = Arc::new(deploy::DeployService::new(deploy::DeployServiceConfig {
        app_data_dir: data_dir.clone(),
        db: db.clone(),
        credentials: credentials.clone(),
        downloader: Some(downloader),
        http: Arc::new(deploy::http::ReqwestDeployHttp::new()?),
        events: Arc::new(notifications::producers::NotifyingDeploySink::new(
            Arc::new(deploy::TauriDeployEventSink::new(events.clone())),
            notifications.clone(),
            db.clone(),
        )),
        server: deploy_server,
    }));
    let node_runtime = Arc::new(
        node_runtime::NodeRuntime::new(data_dir.clone())
            // nodejs.org is pinned and the archive checked against a pinned SHA-256, so this
            // download accepts the addresses VPN / proxy apps answer with (see `for_pinned_source`).
            .with_downloader(match &plugin_mirror {
                Some(mirror) => Arc::new(plugins::download::MirrorDownloader::new(mirror)),
                None => Arc::new(plugins::download::HttpsDownloader::for_pinned_source()?),
            })
            .with_event_sink(Arc::new(node_runtime::TauriNodeRuntimeEventSink::new(events.clone()))),
    );
    // The official catalog is signed and lists a sha256 for every file, so its GitHub hosts
    // accept the addresses VPN / proxy apps answer with (see `for_official_catalog`).
    let catalog_downloader: Arc<dyn plugins::download::Downloader> = match &plugin_mirror {
        Some(mirror) => Arc::new(plugins::download::MirrorDownloader::new(mirror)),
        None => Arc::new(plugins::download::HttpsDownloader::for_official_catalog()?),
    };
    let plugin_service = plugins::PluginService::new(plugins::PluginServiceConfig {
        app_data_dir: data_dir.clone(),
        catalog_url: plugins::DEFAULT_CATALOG_URL.to_owned(),
        db: db.clone(),
        credentials: credentials.clone(),
        node_runtime: node_runtime.clone(),
        downloader: catalog_downloader,
        events: Arc::new(notifications::producers::NotifyingPluginSink::new(
            Arc::new(plugins::events::TauriPluginEventSink::new(events.clone())),
            notifications.clone(),
            db.clone(),
        )),
    });
    // From a mirror folder there is no online marketplace to search.
    let plugins = Arc::new(if plugin_mirror.is_some() {
        plugin_service
    } else {
        plugin_service.with_marketplace(plugins::DEFAULT_MARKETPLACE_URL)
    });
    plugins.activate_installed();
    plugins.publish_search();
    // Who belongs to the person's team, before the first approval check.
    desktop::app_settings::publish_internal_recipients(&db);
    // The person's choice about the marketplace plugin search, before the first build can ask.
    plugins.set_plugin_search_enabled(desktop::app_settings::AppSettings::load_or_default(&db).plugin_search_enabled);
    let browser_recorder = Arc::new(browser_recorder::BrowserRecorder::new(plugins.clone(), db.clone()));
    let whatsapp_web =
        Arc::new(conversations::channels::whatsapp_web::WhatsAppWebService::new(db.clone(), plugins.clone()));
    let whatsapp_online = Arc::new(conversations::channels::whatsapp_online::WhatsAppOnlineService::new(
        db.clone(),
        credentials.clone(),
        deploy.clone(),
        Arc::new(deploy::http::ReqwestDeployHttp::new()?),
    )?);
    let teams_online = Arc::new(conversations::channels::teams_online::TeamsOnlineService::new(
        db.clone(),
        credentials.clone(),
        deploy.clone(),
        Arc::new(deploy::http::ReqwestDeployHttp::new()?),
    )?);
    let slack_events = Arc::new(conversations::channels::slack_events::SlackEventsService::new(
        db.clone(),
        credentials.clone(),
        deploy.clone(),
    )?);
    // Customer channels: messages land in the Inbox, the bot answers, the owner takes over.
    let conversations = Arc::new(
        conversations::ConversationManager::new(db.clone(), credentials.clone(), conversation_sink)
            .with_agent_files(agent_files.clone())
            .with_channel(telegram.adapter())
            .with_channel(slack.adapter())
            .with_channel(whatsapp_web.adapter())
            .with_channel(whatsapp_online.adapter())
            .with_channel(teams_online.adapter()),
    );
    telegram.attach(&conversations);
    slack.attach(&conversations);
    whatsapp_web.attach(&conversations);
    whatsapp_online.attach(&conversations);
    teams_online.attach(&conversations);
    let draft_model = Arc::new(skills::DefaultDraftModel { db: db.clone(), credentials: credentials.clone() });
    let skills = Arc::new(skills::SkillService::new(&data_dir, plugins.clone(), draft_model.clone()));
    let moved_skills = skills.migrate_legacy_origins();
    if moved_skills > 0 {
        log::info!("skills: updated how {moved_skills} skill(s) are saved");
    }
    skills.activate();
    let quality = Arc::new(quality::QualityService::new(
        quality::target::CheckDependencies {
            db: db.clone(),
            credentials: credentials.clone(),
            model_source: Arc::new(engine::KeychainModelRegistrySource),
            agent_files: Some(agent_files.clone()),
        },
        draft_model.clone(),
        Arc::new(quality::TauriCheckSink::new(events.clone())),
    ));
    let learning = Arc::new(learning::LearningService::new(&data_dir, db.clone(), credentials.clone(), draft_model));
    learning.activate();
    let memory = Arc::new(memory::MemoryService::new(&data_dir, db.clone()));
    memory.activate();
    mcp::publish_from_database(&db);
    conversations::file_cleanup::spawn(conversations.clone());
    telegram.start_saved();
    slack.start_saved();
    whatsapp_web.spawn();
    whatsapp_online.spawn();
    teams_online.spawn();
    let unanswered = conversations.clone();
    crate::host::spawn(async move {
        match unanswered.answer_unanswered_channel_messages().await {
            Ok(0) => {}
            Ok(count) => log::info!("answered {count} customer message(s) left unanswered at the last stop"),
            Err(error) => log::warn!("could not answer customer messages left unanswered: {error}"),
        }
    });
    engine::spawn_approval_expiry(runs.clone());
    let scheduler = scheduler::spawn(db.clone(), runs.clone());
    knowledge::connector_schedule::spawn(knowledge.clone());
    hooks.started(&db);
    notifications::daily_summary::spawn(db.clone(), notifications.clone());
    notifications::producers::spawn_credit_watch(notifications.clone(), db.clone(), credentials.clone());
    plugins::auto_update::spawn(plugins.clone());
    plugins::malware_yank::spawn(plugins.clone(), skills.store());
    let plugin_triggers =
        Arc::new(plugin_triggers::PluginTriggerService::new(db.clone(), plugins.clone(), runs.clone()));
    plugin_triggers.spawn();
    phone_access.spawn();
    let collab = Arc::new(collab::Collab::new(
        db.clone(),
        credentials.clone(),
        Arc::new(notifications::producers::NotifyingCollabEvents::new(
            Arc::new(collab::TauriCollabEvents::new(events.clone())),
            notifications.clone(),
            db.clone(),
        )),
    ));
    // Graphrt Credit asks the signed in account for the router's token on every request.
    graphrt_credit::account::register_account_tokens(collab.clone());
    // Shared agents sync again (only when this computer is signed in to a team server).
    collab.start_shared();
    Ok(AppState {
        collab,
        notifications,
        db,
        credentials,
        runs,
        recordings,
        heal: Arc::new(heal::proposals::HealProposals::default()),
        scheduler,
        conversations,
        chains: chain_runner,
        knowledge,
        node_runtime,
        browser_recorder,
        plugins,
        skills,
        learning,
        memory,
        model_catalog: Arc::new(model_catalog::ModelCatalog::with_http()?),
        deploy,
        quality,
        agent_files,
        plugin_triggers,
        phone_access,
        telegram,
        slack,
        whatsapp_web,
        whatsapp_online,
        teams_online,
        slack_events,
        data_dir,
    })
}

/// The desktop app's additions: notifications, the tray status and keep-awake.
#[cfg(feature = "desktop")]
struct DesktopHooks {
    app_handle: tauri::AppHandle,
    notifier: Arc<desktop::notify::SystemNotifier>,
}

#[cfg(feature = "desktop")]
impl HostHooks for DesktopHooks {
    fn run_sink(&self, ui_sink: Arc<dyn RunEventSink>, _db: &Arc<Database>) -> Arc<dyn RunEventSink> {
        let status_listener = desktop::desktop_status_listener(self.app_handle.clone());
        Arc::new(desktop::RunActivitySink::new(ui_sink, status_listener))
    }

    fn notification_channels(&self) -> Vec<Arc<dyn notifications::NotificationChannel>> {
        vec![self.notifier.clone()]
    }
}

/// The desktop app's state: the OS keychain, Tauri events and the desktop additions.
#[cfg(feature = "desktop")]
fn initialize_app_state(app: &tauri::App) -> Result<AppState, Box<dyn std::error::Error>> {
    let hooks = DesktopHooks {
        app_handle: app.handle().clone(),
        notifier: Arc::new(desktop::notify::SystemNotifier::install(app.handle().clone())),
    };
    build_app_state(HostSetup {
        data_dir: app.path().app_data_dir()?,
        credentials: Arc::new(CredentialStore::keychain()),
        events: EventHandle::tauri(app.handle().clone()),
        hooks: &hooks,
        deploy_server: None,
        plugin_mirror: None,
    })
}

/// Start-up work nothing on the first screen waits for, run on a blocking thread once
/// the window is up: pruning old run events (a large delete) and publishing the saved
/// plugin catalog (signature check and parse of a multi-megabyte file) for the builder.
pub fn spawn_deferred_startup(state: &AppState, app_data_dir: std::path::PathBuf) {
    let db = state.db.clone();
    let plugins = state.plugins.clone();
    crate::host::spawn_blocking(move || {
        let started = std::time::Instant::now();
        // Keep the event logs of finished runs for the chosen days (Settings > Privacy and
        // data, 30 by default); running / paused runs keep theirs.
        match desktop::app_settings::AppSettings::load_or_default(&db).prune_run_history(&db) {
            Ok(pruned) if pruned > 0 => log::info!("pruned {pruned} old run events"),
            Ok(_) => {}
            Err(error) => log::warn!("could not prune old run events: {error}"),
        }
        plugins.publish_known_catalog();
        // GitHub copies that never became an agent (a day old, nothing reads them).
        projects::github_cleanup::sweep_at_startup(&app_data_dir, &db, &plugins);
        log::info!("deferred start-up work took {} ms", started.elapsed().as_millis());
    });
}

#[cfg(feature = "desktop")]
/// `on_window_event` handler: records the files dropped onto a window, so a chat can
/// attach exactly those by path (`agent_files::AgentFiles::remember_dropped`). The webview
/// gets the same paths from Tauri, but a path it sends is taken only when it is known here.
fn remember_dropped_files(window: &tauri::Window, event: &tauri::WindowEvent) {
    let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event else { return };
    if let Some(state) = window.app_handle().try_state::<AppState>() {
        state.agent_files.remember_dropped(paths);
    }
}

#[cfg(feature = "desktop")]
/// Builds and runs the Tauri application.
///
/// # Panics
/// Panics if the Tauri runtime fails to start (for example, a malformed `tauri.conf.json`).
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    desktop::register_plugins(tauri::Builder::default())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // First, so a panic while the rest starts up is reported too.
            crash_reports::install(app)?;
            if cfg!(debug_assertions) {
                app.handle().plugin(crate::logging::plugin())?;
            }
            let app_state = initialize_app_state(app)?;
            spawn_deferred_startup(&app_state, app.path().app_data_dir()?);
            app.manage(app_state);
            commands::agent_graph::emit_edit_state_changes(EventHandle::tauri(app.handle().clone()));
            desktop::setup(app)?;
            desktop::updater::spawn_check_ticks(app.handle().clone());
            Ok(())
        })
        .on_window_event(desktop::window::handle_window_event)
        .on_window_event(remember_dropped_files)
        .invoke_handler(for_each_command!(tauri_handler))
        .build(tauri::generate_context!())
        .expect("failed to start the graphrt desktop app")
        .run(desktop::handle_run_event);
}

#[cfg(test)]
mod memory_stop_tests {
    use super::memory_limit_of_last_stop;

    #[test]
    fn the_limit_comes_from_the_hosts_variable_and_nothing_else_counts() {
        let with = |value: &'static str| move |_: &str| Some(value.to_owned());
        assert_eq!(memory_limit_of_last_stop(&with("1024")), Some(1024));
        assert_eq!(memory_limit_of_last_stop(&with(" 512\n")), Some(512));
        assert_eq!(memory_limit_of_last_stop(&with("0")), None);
        assert_eq!(memory_limit_of_last_stop(&with("lots")), None);
        assert_eq!(memory_limit_of_last_stop(&|_| None), None);
    }
}
