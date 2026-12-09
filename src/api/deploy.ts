import { callBackend, hasRealBackend, listenToBackend } from './client'
import type {
  CliInfo,
  CompatibilityFix,
  CompatibilityReport,
  DeployAccount,
  DeployAccountInput,
  DeployEnvironment,
  DeployEvent,
  EnvironmentKey,
  DeployedVersion,
  DevicePairing,
  AwsProfile,
  DeployLink,
  DeployOptions,
  GoogleConsolePage,
  GoogleProject,
  DeployOutcome,
  DeployProvider,
  DeployReview,
  DeploymentView,
  LiveFeatures,
  ManageAction,
  OnlineFeatures,
  OnlineRuns,
  OnlineTarget,
  OwnServerInstructions,
  OwnServerView,
  PairedDevice,
  NamedApiKeys,
  NewNamedApiKey,
  RotatedApiKey,
  RuntimeUpdatePlan,
  RuntimeUpdateResult,
} from './deployTypes'
import { sampleDeployBackend, subscribeToSampleDeployEvents } from './sampleBackend/deploy'
import { samplePhoneAccessBackend } from './sampleBackend/phoneAccess'
import type { Agent } from './types'
import { getHost, hostCan } from '@/host'
import { messages } from '@/i18n'

/**
 * "Put it online": the graphrt tools, online accounts, the compatibility checklist, deploying
 * an agent, its online state, online runs and "My own server" (see `src-tauri/src/deploy`).
 * Sample data outside the desktop app.
 */

const useSample = () => __SAMPLE_BACKEND__ && !hasRealBackend()

export function getGraphrtCliInfo(): Promise<CliInfo> {
  return useSample() ? sampleDeployBackend.graphrtCliInfo() : callBackend('graphrt_cli_info')
}

/** Downloads the pinned graphrt tools. Call only after the person allowed the download. */
export function installGraphrtCli(): Promise<CliInfo> {
  return useSample() ? sampleDeployBackend.installGraphrtCli() : callBackend('install_graphrt_cli')
}

export function listDeployAccounts(): Promise<DeployAccount[]> {
  return useSample() ? sampleDeployBackend.listDeployAccounts() : callBackend('list_deploy_accounts')
}

/**
 * Checks and saves an online account in the keychain (never shown again).
 *
 * @throws BackendError - `invalid_input` with a plain sentence when the details can't be used
 */
export function connectDeployAccount(account: DeployAccountInput): Promise<DeployAccount> {
  return useSample() ? sampleDeployBackend.connectDeployAccount(account) : callBackend('connect_deploy_account', { account })
}

export function disconnectDeployAccount(provider: DeployProvider): Promise<void> {
  return useSample() ? sampleDeployBackend.disconnectDeployAccount(provider) : callBackend('disconnect_deploy_account', { provider })
}

/** The contexts of a dropped kubeconfig (the backend reads the file). */
/**
 * "Sign in with Google" for Google Cloud: the browser opens, and the sign in is kept in the
 * keychain once the person allowed it.
 *
 * @throws BackendError - `invalid_input` when the person cancelled or this build cannot sign in
 */
export function signInGoogleCloud(): Promise<DeployAccount> {
  return useSample() ? sampleDeployBackend.signInGoogleCloud() : callBackend('sign_in_google_cloud')
}

/** "Cancel" while "Sign in with Google" waits for the browser: the pending sign in fails. */
export function cancelGoogleCloudSignIn(): Promise<void> {
  return useSample() ? sampleDeployBackend.cancelGoogleCloudSignIn() : callBackend('cancel_google_cloud_sign_in')
}

/** The signed-in Google account's active projects, with billing on first. */
export function listGoogleCloudProjects(): Promise<GoogleProject[]> {
  return useSample() ? sampleDeployBackend.listGoogleCloudProjects() : callBackend('list_google_cloud_projects')
}

/** Opens a Google Cloud console page (billing, permissions…) of a project in the browser. */
export function openGoogleCloudPage(page: GoogleConsolePage, project: string | null): Promise<void> {
  return useSample() ? sampleDeployBackend.openDeployLink() : callBackend('open_google_cloud_page', { page, project })
}

/** Opens the fix of a deploy problem (a Google Cloud console page the backend named). */
export function openDeployFix(url: string): Promise<void> {
  return useSample() ? sampleDeployBackend.openDeployLink() : callBackend('open_deploy_fix', { url })
}

/** The AWS profiles of this computer (`~/.aws`), never their keys. */
export function listAwsProfiles(): Promise<AwsProfile[]> {
  return useSample() ? sampleDeployBackend.listAwsProfiles() : callBackend('list_aws_profiles')
}

/**
 * Connects AWS with the access key of a profile of this computer (checked with AWS, kept in the keychain).
 *
 * @throws BackendError - `invalid_input` when the profile has no key or AWS refuses it
 */
export function connectAwsProfile(profile: string): Promise<DeployAccount> {
  return useSample() ? sampleDeployBackend.connectAwsProfile(profile) : callBackend('connect_aws_profile', { profile })
}

export function readKubeconfigContexts(path: string): Promise<string[]> {
  return useSample() ? sampleDeployBackend.readKubeconfigContexts(path) : callBackend('read_kubeconfig_contexts', { path })
}

export function checkDeployCompatibility(agentId: string): Promise<CompatibilityReport> {
  return useSample() ? sampleDeployBackend.checkDeployCompatibility(agentId) : callBackend('check_deploy_compatibility', { agentId })
}

/** Applies a model switch from the checklist; returns the agent at its new version. */
export function applyDeployFix(agentId: string, fix: CompatibilityFix): Promise<Agent> {
  return useSample() ? sampleDeployBackend.applyDeployFix(agentId, fix) : callBackend('apply_deploy_fix', { agentId, fix })
}

export function getDeployReview(agentId: string, provider: DeployProvider, environment?: DeployEnvironment): Promise<DeployReview> {
  return useSample() ? sampleDeployBackend.getDeployReview(agentId, provider) : callBackend('get_deploy_review', { agentId, provider, environment })
}

/** Puts the agent online (or updates it). Progress arrives through {@link subscribeToDeployEvents}. */
export function deployAgent(agentId: string, options: DeployOptions): Promise<DeployOutcome> {
  return useSample() ? sampleDeployBackend.deployAgent(agentId, options) : callBackend('deploy_agent', { agentId, options })
}

export function cancelDeploy(agentId: string): Promise<boolean> {
  return useSample() ? sampleDeployBackend.cancelDeploy() : callBackend('cancel_deploy', { agentId })
}

export function getAgentDeployment(agentId: string, environment?: DeployEnvironment): Promise<DeploymentView | null> {
  return useSample() ? sampleDeployBackend.getAgentDeployment(agentId, environment) : callBackend('get_agent_deployment', { agentId, environment })
}

/** Checks the online copy (health) and returns its state. */
export function refreshAgentDeployment(agentId: string, environment?: DeployEnvironment): Promise<DeploymentView | null> {
  return useSample() ? sampleDeployBackend.refreshAgentDeployment(agentId, environment) : callBackend('refresh_agent_deployment', { agentId, environment })
}

/** Pause, resume, roll back or take offline; null once offline. */
export function manageAgentDeployment(agentId: string, action: ManageAction, environment?: DeployEnvironment): Promise<DeploymentView | null> {
  return useSample() ? sampleDeployBackend.manageAgentDeployment(agentId, action, environment) : callBackend('manage_agent_deployment', { agentId, action, environment })
}

/**
 * "Make a new key": the online copy gets a new access key (shown once) and the old one stops working.
 *
 * @throws BackendError - with a plain sentence when the provider refused (the old key still works)
 */
export function rotateDeploymentApiKey(agentId: string, environment?: DeployEnvironment): Promise<RotatedApiKey> {
  return useSample() ? sampleDeployBackend.rotateDeploymentApiKey(agentId, environment) : callBackend('rotate_deployment_api_key', { agentId, environment })
}

/**
 * "Promote to prod": the agent file that is in dev goes into prod as it is.
 *
 * @throws BackendError - `invalid_input` when nothing worked in dev yet
 */
export function promoteAgentToProd(agentId: string): Promise<DeployOutcome> {
  return useSample() ? sampleDeployBackend.promoteAgentToProd(agentId) : callBackend('promote_agent_to_prod', { agentId })
}

/** The keys the agent needs and where dev and prod each get them from. */
export function listEnvironmentKeys(agentId: string): Promise<EnvironmentKey[]> {
  return useSample() ? sampleDeployBackend.listEnvironmentKeys(agentId) : callBackend('list_environment_keys', { agentId })
}

/** Gives a key a value of its own in dev or prod; a null value takes it away (the team's value is used again). Returns the keys as they are now. */
export function setEnvironmentKey(agentId: string, environment: DeployEnvironment, envName: string, value: string | null): Promise<EnvironmentKey[]> {
  return useSample() ? sampleDeployBackend.setEnvironmentKey(agentId, environment, envName, value) : callBackend('set_environment_key', { agentId, environment, envName, value })
}

/** The API keys of an agent online on AWS, by name. `supported` is false for one key only. */
export function listDeploymentApiKeys(agentId: string, environment?: DeployEnvironment): Promise<NamedApiKeys> {
  return useSample() ? sampleDeployBackend.listDeploymentApiKeys(agentId, environment) : callBackend('list_deployment_api_keys', { agentId, environment })
}

/**
 * "Add a key": a key with a name, shown once and kept encrypted. The other keys keep working.
 *
 * @throws BackendError - with a plain sentence for a name that is taken or not allowed
 */
export function addDeploymentApiKey(agentId: string, name: string, environment?: DeployEnvironment): Promise<NewNamedApiKey> {
  return useSample() ? sampleDeployBackend.addDeploymentApiKey(agentId, name, environment) : callBackend('add_deployment_api_key', { agentId, name, environment })
}

/**
 * "Turn off" one key by name: it stops working, the others keep working.
 *
 * @throws BackendError - with a plain sentence (the last key cannot be turned off)
 */
export function revokeDeploymentApiKey(agentId: string, name: string, environment?: DeployEnvironment): Promise<NamedApiKeys> {
  return useSample() ? sampleDeployBackend.revokeDeploymentApiKey(agentId, name, environment) : callBackend('revoke_deployment_api_key', { agentId, name, environment })
}

/** What "Update" would do for an online agent: the graphrt it moves to and what changes for it. */
export function planRuntimeUpdate(agentId: string): Promise<RuntimeUpdatePlan> {
  return useSample() ? sampleDeployBackend.planRuntimeUpdate(agentId) : callBackend('plan_runtime_update', { agentId })
}

/**
 * "Update": moves the online agent to the graphrt of this app's tools (same agent version), back
 * to the old version when the new one does not answer.
 */
export function updateAgentRuntime(agentId: string): Promise<RuntimeUpdateResult> {
  return useSample() ? sampleDeployBackend.updateAgentRuntime(agentId) : callBackend('update_agent_runtime', { agentId })
}

export function listDeployedVersions(agentId: string, environment?: DeployEnvironment): Promise<DeployedVersion[]> {
  return useSample() ? sampleDeployBackend.listDeployedVersions(agentId, environment) : callBackend('list_deployed_versions', { agentId, environment })
}

export function listOnlineRuns(limit = 50): Promise<OnlineRuns> {
  return useSample() ? sampleDeployBackend.listOnlineRuns() : callBackend('list_online_runs', { limit })
}

export function listOwnServers(): Promise<OwnServerView[]> {
  return useSample() ? sampleDeployBackend.listOwnServers() : callBackend('list_own_servers')
}

/** Tests the server (health + its runs with the key), then saves it. */
export function connectOwnServer(name: string, url: string, apiKey: string): Promise<OwnServerView> {
  return useSample() ? sampleDeployBackend.connectOwnServer(name, url, apiKey) : callBackend('connect_own_server', { name, url, apiKey })
}

export function removeOwnServer(serverId: string): Promise<void> {
  return useSample() ? sampleDeployBackend.removeOwnServer(serverId) : callBackend('remove_own_server', { serverId })
}

/** Saves the agent file for an IT team at `path` (`.grt`, or `.yaml`). */
export async function exportAgentFile(agentId: string, path: string): Promise<string> {
  if (useSample()) return sampleDeployBackend.exportAgentFile(agentId, path)
  const written = await callBackend<string>('export_agent_file', { agentId, path })
  // Graphrt Studio writes the file in the person's download folder on the server; the browser then saves it.
  if (hostCan('fileUploads')) await getHost().files.download(written)
  return written
}

/**
 * The Docker instructions of "My own server", with the chosen chat page and phone page.
 *
 * @throws BackendError - `invalid_input` for a website or an email address that can't be used
 */
export function getOwnServerInstructions(agentId: string, features: OnlineFeatures): Promise<OwnServerInstructions> {
  return useSample() ? sampleDeployBackend.getOwnServerInstructions(agentId, features) : callBackend('get_own_server_instructions', { agentId, features })
}

/** What an online agent or a connected server offers right now (asked from the server). */
export function getLiveOnlineFeatures(target: OnlineTarget): Promise<LiveFeatures> {
  return useSample() ? sampleDeployBackend.getLiveOnlineFeatures(target) : callBackend('get_live_online_features', { target })
}

/** The phones paired with an online agent or a connected server, newest first. */
export function listPairedDevices(target: OnlineTarget): Promise<PairedDevice[]> {
  if (useSample() && target.kind === 'computer') return samplePhoneAccessBackend.listDevices()
  return useSample() ? sampleDeployBackend.listPairedDevices(target) : callBackend('list_paired_devices', { target })
}

/** Pairs a new phone. The returned link is the phone's key: show it, never store or log it. */
export function pairDevice(target: OnlineTarget, name: string): Promise<DevicePairing> {
  if (useSample() && target.kind === 'computer') return samplePhoneAccessBackend.pair(name)
  return useSample() ? sampleDeployBackend.pairDevice(target, name) : callBackend('pair_device', { target, name })
}

/** The kept code of a paired phone. Call only when the person asks to see it. */
export function showDevicePairing(target: OnlineTarget, deviceId: string): Promise<DevicePairing> {
  return useSample() ? sampleDeployBackend.showDevicePairing(target, deviceId) : callBackend('show_device_pairing', { target, deviceId })
}

/** Removes a paired phone: its key stops working at once. */
export function revokePairedDevice(target: OnlineTarget, deviceId: string): Promise<void> {
  if (useSample() && target.kind === 'computer') return samplePhoneAccessBackend.revoke(deviceId)
  return useSample() ? sampleDeployBackend.revokePairedDevice(target, deviceId) : callBackend('revoke_paired_device', { target, deviceId })
}

/** Asks where to save the agent file (desktop); a sample path in the preview. */
export async function pickAgentFileSavePath(suggestedName: string): Promise<string | null> {
  if (useSample()) return `~/Downloads/${suggestedName}.grt`
  const host = getHost()
  // A browser has no save dialog: the file goes to the download folder of the session and then to the browser.
  if (hostCan('fileUploads')) return host.paths.inDownloads(`${suggestedName}.grt`)
  return host.dialogs.save({
    title: messages().lib.saveAgentFile,
    defaultPath: await host.paths.inDownloads(`${suggestedName}.grt`),
    filters: [
      { name: messages().lib.agentFileFilter, extensions: ['grt'] },
      { name: 'YAML', extensions: ['yaml'] },
    ],
  })
}

export function openDeployLink(link: DeployLink): Promise<void> {
  return useSample() ? sampleDeployBackend.openDeployLink() : callBackend('open_deploy_link', { link })
}

/** Deploy progress (steps and technical log lines). Returns an unsubscribe function. */
export async function subscribeToDeployEvents(onEvent: (event: DeployEvent) => void): Promise<() => void> {
  if (useSample()) return subscribeToSampleDeployEvents(onEvent)
  return listenToBackend<DeployEvent>('deploy-event', onEvent)
}
