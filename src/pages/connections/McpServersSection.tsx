import { useState, type FormEvent } from 'react'
import type { McpAuthKind, McpServerDefinition, McpServerInput } from '@/api/connectionTypes'
import { addMcpServer, removeMcpServer, testMcpServer } from '@/api/mcpServers'
import { Badge, Button, Icon, StatusDot, joinClassNames, type StatusDotTone, Select } from '@/components/ui'
import type { AsyncDataState } from '@/hooks/useAsyncData'
import { describeError } from '@/lib/agentDisplay'
import { ConnectionsNotice, ConnectionsSection, connectionsCardClassNames, useOpensAddForm } from './ConnectionsSection'
import { messages } from '@/i18n'
import { McpSignInRow, McpToolApprovals } from './McpSignIn'

const inputClassNames = 'box-border h-9 min-w-0 rounded-[9px] border border-line-strong bg-surface px-3 text-[14px] font-normal text-ink outline-none focus:border-ink'
const fieldLabelClassNames = 'flex flex-col gap-1 text-[12px] font-medium text-muted'

/** "npx -y server" or the URL. */
export function describeTransport(server: McpServerDefinition): string {
  return server.transport.kind === 'stdio' ? [server.transport.command, ...server.transport.args].join(' ') : server.transport.url
}

/** "Connected · 3 tools: a, b, c", "Could not connect: …" or "Not tested yet". */
export function describeCheck(server: McpServerDefinition): string {
  const { lastCheck, knownTools } = server
  if (!lastCheck) return messages().connections.notTestedYet
  if (!lastCheck.connected) return messages().connections.couldNotConnect(lastCheck.error ?? null)
  const toolsText = knownTools.length === 1 ? messages().connections.n1Tool : messages().connections.valueTools(knownTools.length)
  const toolNames = knownTools.map((tool) => tool.name).join(', ')
  return knownTools.length > 0 ? messages().connections.connectedToolstextToolnames(toolsText, toolNames) : messages().connections.connectedNoTools
}

function splitNames(text: string, separator: RegExp): string[] {
  return text.split(separator).map((part) => part.trim()).filter(Boolean)
}

interface McpServerCardProps {
  server: McpServerDefinition
  onChanged: () => Promise<void>
}

function McpServerCard({ server, onChanged }: McpServerCardProps) {
  const [pendingAction, setPendingAction] = useState<'test' | 'remove' | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const secretNames = [...server.secretEnv, ...(server.bearerTokenSecret ? [server.bearerTokenSecret] : [])]

  async function runAction(action: 'test' | 'remove') {
    setPendingAction(action)
    setErrorMessage(null)
    try {
      if (action === 'test') await testMcpServer(server.name)
      else await removeMcpServer(server.name)
      await onChanged()
    } catch (actionError) {
      setErrorMessage(action === 'test' ? messages().connections.couldNotTestServer(server.name, describeError(actionError)) : messages().connections.couldNotRemoveServer(server.name, describeError(actionError)))
    } finally {
      setPendingAction(null)
    }
  }

  const checkTone: StatusDotTone = server.lastCheck?.connected === true ? 'ok' : server.lastCheck?.connected === false ? 'danger' : 'paused'
  const checkTextClassName = checkTone === 'ok' ? 'text-ok-strong' : checkTone === 'danger' ? 'text-danger' : 'text-muted'
  return (
    <article aria-label={server.name} className={`flex min-w-0 flex-col gap-2 p-4 ${connectionsCardClassNames}`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="flex min-w-0 items-center gap-2">
          <b className="min-w-0 text-[14px] font-semibold [overflow-wrap:anywhere]">{server.name}</b>
          {server.plugin && <Badge tone="brand">{messages().connections.mcpAuth.fromPlugin(server.plugin)}</Badge>}
        </span>
        <span className="flex gap-1">
          <Button variant="secondary" size="sm" aria-label={messages().connections.testName(server.name)} disabled={pendingAction !== null} onClick={() => void runAction('test')}>
            {pendingAction === 'test' ? messages().connections.testing : messages().connections.testConnection}
          </Button>
{!server.plugin && (
          <Button
            variant="ghost"
            size="sm"
            aria-label={messages().connections.removeName(server.name)}
            disabled={pendingAction !== null}
            onClick={() => void runAction('remove')}
            className="!text-danger hover:!bg-danger-tint"
          >
            {pendingAction === 'remove' ? messages().connections.removing : messages().connections.remove}
          </Button>
          )}
        </span>
      </div>
      <code className="block self-start rounded-lg bg-subtle px-2.5 py-1.5 font-mono text-[12px] text-body [overflow-wrap:anywhere]">{describeTransport(server)}</code>
      {server.auth === 'oauth' && <McpSignInRow server={server} onChanged={onChanged} />}
      <span className="flex items-start gap-2">
        <StatusDot tone={checkTone} className="mt-[5px]" />
        <span className={joinClassNames('text-[13px] leading-normal', checkTextClassName)}>{describeCheck(server)}</span>
      </span>
      <McpToolApprovals server={server} onChanged={onChanged} />
      {secretNames.length > 0 && <span className="text-[12px] text-muted [overflow-wrap:anywhere]">{messages().connections.secrets}{' '}{secretNames.join(', ')}</span>}
      {errorMessage && (
        <span role="alert" className="text-[13px] text-danger">
          {errorMessage}
        </span>
      )}
    </article>
  )
}

type TransportKind = McpServerInput['transport']['kind']

interface AddFormValues {
  name: string
  transportKind: TransportKind
  command: string
  argumentsText: string
  url: string
  secretsText: string
  /** How a URL server is reached: a bearer token secret, a sign-in (OAuth) or nothing. */
  urlAuth: McpAuthKind
}

const emptyFormValues: AddFormValues = { name: '', transportKind: 'stdio', command: '', argumentsText: '', url: '', secretsText: '', urlAuth: 'bearer' }

function toUrlAuthKind(value: string): McpAuthKind {
  return value === 'oauth' || value === 'none' ? value : 'bearer'
}

/** The backend input for the form (arguments split on spaces, secret names on commas). */
export function buildServerInput(values: AddFormValues): McpServerInput {
  const secretNames = splitNames(values.secretsText, /[,\s]+/)
  if (values.transportKind === 'stdio') {
    return {
      name: values.name,
      transport: { kind: 'stdio', command: values.command, args: splitNames(values.argumentsText, /\s+/) },
      secretEnv: secretNames,
      bearerTokenSecret: null,
    }
  }
  if (values.urlAuth === 'oauth') {
    return { name: values.name, transport: { kind: 'http', url: values.url }, secretEnv: [], bearerTokenSecret: null, auth: 'oauth' }
  }
  const bearerTokenSecret = values.urlAuth === 'bearer' ? (secretNames[0] ?? null) : null
  return { name: values.name, transport: { kind: 'http', url: values.url }, secretEnv: [], bearerTokenSecret, auth: bearerTokenSecret ? 'bearer' : 'none' }
}

function AddMcpServerForm({ onAdded, onClose }: { onAdded: () => Promise<void>; onClose: () => void }) {
  const [formValues, setFormValues] = useState<AddFormValues>(emptyFormValues)
  const [isSaving, setIsSaving] = useState(false)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const isStdio = formValues.transportKind === 'stdio'
  const target = isStdio ? formValues.command : formValues.url
  const canSave = formValues.name.trim().length > 0 && target.trim().length > 0 && !isSaving

  function updateField<Key extends keyof AddFormValues>(key: Key, value: AddFormValues[Key]) {
    setFormValues((previousValues) => ({ ...previousValues, [key]: value }))
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!canSave) return
    setIsSaving(true)
    setErrorMessage(null)
    try {
      await addMcpServer(buildServerInput(formValues))
      setFormValues(emptyFormValues)
      await onAdded()
    } catch (addError) {
      setErrorMessage(messages().connections.couldNotAddTheServerReason(describeError(addError)))
    } finally {
      setIsSaving(false)
    }
  }

  return (
    <form onSubmit={handleSubmit} aria-label={messages().connections.addAnMcpServer} className={`flex flex-col gap-3 p-4 shadow-[0_2px_8px_rgba(0,0,0,0.06)] ${connectionsCardClassNames}`}>
      <span className="flex flex-col gap-0.5">
        <span className="text-[14px] font-semibold">{messages().connections.addAnMcpServer}</span>
        <span className="text-[12px] leading-normal text-muted">
          {messages().connections.agentsUseItsToolsAs}{' '}<code className="font-mono">{messages().connections.nameTool}</code>{messages().connections.graphrtStartsOrConnectsToIt}
        </span>
      </span>
      <div className="flex flex-wrap gap-3">
        <label className={`${fieldLabelClassNames} flex-[1_1_160px]`}>
          {messages().connections.name}
          <input value={formValues.name} placeholder={messages().connections.github} onChange={(event) => updateField('name', event.target.value)} className={inputClassNames} />
        </label>
        <label className={`${fieldLabelClassNames} flex-[1_1_160px]`}>
          {messages().connections.howGraphrtReachesIt}
          <Select
            value={formValues.transportKind}
            onChange={(kind) => updateField('transportKind', kind === 'http' ? 'http' : 'stdio')}
            options={[
              { value: 'stdio', label: messages().connections.startACommandOnThisComputer },
              { value: 'http', label: messages().connections.connectToAUrl },
            ]}
            className={inputClassNames}
          />
        </label>
      </div>
      {isStdio ? (
        <div className="flex flex-wrap gap-3">
          <label className={`${fieldLabelClassNames} flex-[1_1_140px]`}>
            {messages().connections.command}
            <input value={formValues.command} placeholder={messages().connections.npx} onChange={(event) => updateField('command', event.target.value)} className={inputClassNames} />
          </label>
          <label className={`${fieldLabelClassNames} flex-[3_1_260px]`}>
            {messages().connections.arguments}
            <input value={formValues.argumentsText} placeholder={messages().connections.yModelcontextprotocolServerGithub} onChange={(event) => updateField('argumentsText', event.target.value)} className={inputClassNames} />
          </label>
        </div>
      ) : (
        <div className="flex flex-wrap gap-3">
          <label className={`${fieldLabelClassNames} flex-[3_1_260px]`}>
            {messages().connections.serverUrl}
            <input type="url" value={formValues.url} placeholder={messages().connections.httpsMcpExampleComMcp} onChange={(event) => updateField('url', event.target.value)} className={inputClassNames} />
          </label>
          <label className={`${fieldLabelClassNames} flex-[1_1_180px]`}>
            {messages().connections.mcpAuth.howGraphrtSignsIn}
            <Select
              value={formValues.urlAuth}
              onChange={(kind) => updateField('urlAuth', toUrlAuthKind(kind))}
              options={[
                { value: 'bearer', label: messages().connections.mcpAuth.bearerSecret },
                { value: 'oauth', label: messages().connections.mcpAuth.oauth },
                { value: 'none', label: messages().connections.mcpAuth.none },
              ]}
              className={inputClassNames}
            />
          </label>
        </div>
      )}
      {(isStdio || formValues.urlAuth === 'bearer') && (
        <>
          <label className={fieldLabelClassNames}>
            {isStdio ? messages().connections.secretsItNeedsNamesGivenAs : messages().connections.secretSentAsTheBearerToken}
            <input value={formValues.secretsText} placeholder={isStdio ? 'GITHUB_TOKEN' : 'MCP_TOKEN'} onChange={(event) => updateField('secretsText', event.target.value)} className={inputClassNames} />
          </label>
          <span className="text-[12px] text-muted">{messages().connections.setTheSecretValuesUnderSecrets}</span>
        </>
      )}
      {!isStdio && formValues.urlAuth === 'oauth' && <span className="text-[12px] text-muted">{messages().connections.mcpAuth.signInAfterAdding}</span>}
      {errorMessage && (
        <span role="alert" className="text-[13px] text-danger">
          {errorMessage}
        </span>
      )}
      <div className="flex justify-end gap-2 border-t border-chip pt-3">
        <Button variant="ghost" size="sm" onClick={onClose}>
          {messages().connections.cancel}
        </Button>
        <Button type="submit" size="sm" disabled={!canSave}>
          {isSaving ? messages().connections.adding : messages().connections.addServer}
        </Button>
      </div>
    </form>
  )
}

interface McpServersSectionProps {
  /** Added servers, loaded by the page so the tab bar can count them. */
  servers: AsyncDataState<McpServerDefinition[]>
  /** Called after a change, so the Secrets tab picks up new or removed secret names. */
  onServersChanged: () => Promise<void>
}

/**
 * The MCP servers tab of screen 21: every added server (a command or a URL) with Test and
 * Remove, and "Add server" at the top-right, which unfolds the form. `?add=1` opens the form
 * on arrival. Agents use the tools as `<name>/<tool>`.
 */
export function McpServersSection({ servers, onServersChanged }: McpServersSectionProps) {
  const opensAddForm = useOpensAddForm()
  const [isAdding, setIsAdding] = useState(opensAddForm)

  async function handleChanged() {
    await Promise.all([servers.reload(), onServersChanged()])
  }

  return (
    <ConnectionsSection
      id="connections-mcp"
      title={messages().connections.mcpServers}
      description={messages().connections.giveAgentsToolsFromAnyMcp}
      action={
        !isAdding && (
          <Button variant="secondary" size="sm" onClick={() => setIsAdding(true)}>
            <Icon name="plus" size={14} />
            {messages().connections.addServer}
          </Button>
        )
      }
    >
      {isAdding && <AddMcpServerForm onAdded={handleChanged} onClose={() => setIsAdding(false)} />}
      {servers.error && <ConnectionsNotice tone="danger">{messages().connections.couldNotLoadMcpServers}{' '}{describeError(servers.error)}</ConnectionsNotice>}
      {!servers.error && !servers.data && <ConnectionsNotice>{messages().connections.loadingMcpServers}</ConnectionsNotice>}
      {servers.data?.length === 0 && <ConnectionsNotice>{messages().connections.noMcpServersYetAddOne}</ConnectionsNotice>}
      {servers.data && servers.data.length > 0 && (
        <div className="flex flex-col gap-3">
          {servers.data.map((server) => (
            <McpServerCard key={server.name} server={server} onChanged={handleChanged} />
          ))}
        </div>
      )}
    </ConnectionsSection>
  )
}
