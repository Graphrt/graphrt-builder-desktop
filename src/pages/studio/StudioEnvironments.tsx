import { useCallback, useEffect, useState } from 'react'
import { getAgentDeployment, listEnvironmentKeys, promoteAgentToProd, refreshAgentDeployment, setEnvironmentKey } from '@/api/deploy'
import type { DeployEnvironment, DeploymentView, EnvironmentKey } from '@/api/deployTypes'
import { Badge, Button, LinkButton, StatusDot } from '@/components/ui'
import { useT } from '@/i18n'
import { AgentOnlinePanel, useCanManageDeployment } from '@/pages/deploy/AgentOnlinePanel'
import { CopyButton } from '@/pages/deploy/CopyButton'
import { describeDeploymentStatus, plainErrorMessage } from '@/pages/deploy/deployDisplay'
import { agentPath } from '@/routes'

const environments: readonly DeployEnvironment[] = ['dev', 'prod']

/** What prod would do for a promotion: nothing to promote, a first one, or a newer version. */
export type PromotionState = 'nothing_in_dev' | 'first' | 'newer' | 'same'

/**
 * Whether dev has something prod does not run yet. Compared by the agent version each one runs,
 * which is what a promotion moves.
 */
export function promotionState(dev: DeploymentView | null, prod: DeploymentView | null): PromotionState {
  if (!dev || dev.deployment.status === 'failed' || dev.deployment.deployedAgentVersion === null) return 'nothing_in_dev'
  if (!prod || prod.deployment.status === 'failed') return 'first'
  return prod.deployment.deployedAgentVersion === dev.deployment.deployedAgentVersion ? 'same' : 'newer'
}

function EnvironmentTab({ environment, view, isSelected, onSelect }: { environment: DeployEnvironment; view: DeploymentView | null; isSelected: boolean; onSelect: () => void }) {
  const t = useT().studio.publish.environments
  const display = view && view.deployment.status !== 'failed' ? describeDeploymentStatus(view.deployment.status) : null
  return (
    <button
      type="button"
      role="tab"
      aria-selected={isSelected}
      onClick={onSelect}
      className={`flex min-w-[140px] flex-1 cursor-pointer flex-col gap-0.5 rounded-[12px] border px-4 py-2.5 text-left ${isSelected ? 'border-ink bg-surface' : 'border-line bg-subtle hover:bg-surface'}`}
    >
      <span className="flex items-center justify-between gap-2">
        <span className="font-semibold text-ink">{environment === 'dev' ? t.dev : t.prod}</span>
        {display && (
          <Badge tone={display.tone}>
            <StatusDot tone={display.dot} />
            {display.label}
          </Badge>
        )}
      </span>
      <span className="text-[12px] text-muted">{environment === 'dev' ? t.devHint : t.prodHint}</span>
    </button>
  )
}

interface PromoteCardProps {
  agentId: string
  state: PromotionState
  canManage: boolean
  /** Prod after the promotion. */
  onPromoted: (view: DeploymentView) => void
}

/** "Promote to prod": asks first, then puts what is in dev into prod and says how it ended. */
function PromoteCard({ agentId, state, canManage, onPromoted }: PromoteCardProps) {
  const publish = useT().studio.publish
  const t = publish.environments
  const [phase, setPhase] = useState<'idle' | 'asking' | 'promoting' | 'done'>('idle')
  const [apiKey, setApiKey] = useState<string | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  async function promote() {
    setPhase('promoting')
    setErrorMessage(null)
    try {
      const outcome = await promoteAgentToProd(agentId)
      setApiKey(outcome.apiKey)
      setPhase('done')
      onPromoted(outcome.view)
    } catch (error) {
      setErrorMessage(plainErrorMessage(error))
      setPhase('idle')
    }
  }

  if (phase === 'done') {
    return (
      <div role="status" className="flex flex-col gap-2 rounded-[14px] border border-ok-soft bg-ok-tint p-4">
        <span className="font-medium text-ink">{t.promoted}</span>
        {apiKey && (
          <>
            <span className="text-[13px] text-body">{t.prodKeyOnce}</span>
            <span className="flex items-center gap-2">
              <code className="min-w-0 flex-1 overflow-x-auto rounded-lg bg-surface px-3 py-2 font-mono text-[13px] whitespace-nowrap">{apiKey}</code>
              <CopyButton text={apiKey} label={publish.copy} copiedLabel={publish.copied} />
            </span>
          </>
        )}
      </div>
    )
  }
  if (state === 'nothing_in_dev') return null
  const sentence = state === 'first' ? t.promoteFirst : state === 'newer' ? t.promoteNext : t.same
  return (
    <div className="flex flex-col gap-2 rounded-[14px] border border-line bg-surface p-4">
      <span className="text-[13px] text-body">{sentence}</span>
      {canManage && state !== 'same' && phase !== 'asking' && phase !== 'promoting' && (
        <Button size="sm" className="w-fit" onClick={() => setPhase('asking')}>
          {t.promoteButton}
        </Button>
      )}
      {(phase === 'asking' || phase === 'promoting') && (
        <div role="alertdialog" aria-label={t.promoteButton} className="flex flex-col gap-2 rounded-lg border border-amber-line bg-amber-tint p-3">
          <span className="text-[13px] text-body">{t.promoteConfirm}</span>
          <span className="flex flex-wrap gap-2">
            <Button size="sm" onClick={() => void promote()} disabled={phase === 'promoting'}>
              {phase === 'promoting' ? t.promoting : t.promoteYes}
            </Button>
            <Button size="sm" variant="secondary" onClick={() => setPhase('idle')} disabled={phase === 'promoting'}>
              {t.cancel}
            </Button>
          </span>
        </div>
      )}
      {errorMessage && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {errorMessage}
        </p>
      )}
    </div>
  )
}

function KeyChoice({ agentId, keyInfo, environment, onKeys }: { agentId: string; keyInfo: EnvironmentKey; environment: DeployEnvironment; onKeys: (keys: EnvironmentKey[]) => void }) {
  const t = useT().studio.publish.environments
  const hasOwn = environment === 'dev' ? keyInfo.devOwn : keyInfo.prodOwn
  const environmentName = environment === 'dev' ? t.dev : t.prod
  const [isEditing, setIsEditing] = useState(false)
  const [value, setValue] = useState('')
  const [isSaving, setIsSaving] = useState(false)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  async function change(next: string | null) {
    setIsSaving(true)
    setErrorMessage(null)
    try {
      onKeys(await setEnvironmentKey(agentId, environment, keyInfo.envName, next))
      setIsEditing(false)
      setValue('')
    } catch (error) {
      setErrorMessage(plainErrorMessage(error))
    } finally {
      setIsSaving(false)
    }
  }

  return (
    <div className="flex flex-col gap-1.5">
      <span className="flex flex-wrap items-center justify-between gap-2 text-[13px]">
        <span>
          <span className="font-medium text-ink">{environmentName}</span> <span className="text-muted">{hasOwn ? t.ownKey : t.teamKey}</span>
        </span>
        {!isEditing && (
          <span className="flex gap-1.5">
            <Button size="sm" variant="ghost" onClick={() => setIsEditing(true)} disabled={isSaving}>
              {t.useOwn}
            </Button>
            {hasOwn && (
              <Button size="sm" variant="ghost" onClick={() => void change(null)} disabled={isSaving}>
                {t.useTeam}
              </Button>
            )}
          </span>
        )}
      </span>
      {isEditing && (
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={(event) => {
            event.preventDefault()
            void change(value)
          }}
        >
          <input
            type="password"
            autoComplete="off"
            aria-label={t.keyLabel(keyInfo.friendlyName, environmentName)}
            placeholder={t.keyPlaceholder}
            value={value}
            onChange={(event) => setValue(event.target.value)}
            className="h-9 min-w-0 flex-1 rounded-lg border border-line-strong bg-surface px-3 text-[14px]"
          />
          <Button size="sm" type="submit" disabled={isSaving || value.trim() === ''}>
            {isSaving ? t.keySaving : t.keySave}
          </Button>
          <Button size="sm" variant="secondary" onClick={() => setIsEditing(false)} disabled={isSaving}>
            {t.cancel}
          </Button>
          <span className="w-full text-[12px] text-muted">{t.keyApplies}</span>
        </form>
      )}
      {errorMessage && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {errorMessage}
        </p>
      )}
    </div>
  )
}

/** The keys the agent needs, with what dev and prod each use (the team's key, or one of their own). */
function EnvironmentKeys({ agentId, canManage }: { agentId: string; canManage: boolean }) {
  const t = useT().studio.publish.environments
  const [keys, setKeys] = useState<EnvironmentKey[]>([])
  useEffect(() => {
    let isActive = true
    listEnvironmentKeys(agentId)
      .then((loaded) => {
        if (isActive) setKeys(loaded)
      })
      .catch(() => {
        // The card is extra: without the list there is nothing to show.
        if (isActive) setKeys([])
      })
    return () => {
      isActive = false
    }
  }, [agentId])
  if (keys.length === 0) return null
  return (
    <section aria-label={t.keysTitle} className="flex flex-col gap-3 rounded-[14px] border border-line bg-surface p-4">
      <h3 className="m-0 text-[14px] font-semibold">{t.keysTitle}</h3>
      <span className="text-[12px] leading-normal text-muted">{t.keysHint}</span>
      {keys.map((key) => (
        <div key={key.envName} className="flex flex-col gap-2">
          <span className="text-[13px] font-medium text-ink">{key.friendlyName}</span>
          {canManage ? (
            environments.map((environment) => <KeyChoice key={environment} agentId={agentId} keyInfo={key} environment={environment} onKeys={setKeys} />)
          ) : (
            <span className="text-[12px] text-muted">{t.cannotChange}</span>
          )}
        </div>
      ))}
    </section>
  )
}

interface StudioEnvironmentsProps {
  agentId: string
  agentName: string
  /** Called after a copy changed, so the agent page keeps its status badge. */
  onChange?: () => void
}

/**
 * Dev and prod of a published agent: one tab each with the card of that copy (status, Versions
 * with going back, pause, take offline), what promoting would do, and the keys each uses.
 */
export function StudioEnvironments({ agentId, agentName, onChange }: StudioEnvironmentsProps) {
  const t = useT().studio.publish.environments
  const canManage = useCanManageDeployment()
  const [views, setViews] = useState<Record<DeployEnvironment, DeploymentView | null> | null>(null)
  const [selected, setSelected] = useState<DeployEnvironment | null>(null)

  const load = useCallback(async () => {
    const read = (environment: DeployEnvironment) => getAgentDeployment(agentId, environment).catch(() => null)
    const [dev, prod] = await Promise.all([read('dev'), read('prod')])
    setViews({ dev, prod })
    setSelected((current) => current ?? (dev ? 'dev' : 'prod'))
    // A first look also asks each copy whether it answers.
    for (const [environment, view] of [['dev', dev], ['prod', prod]] as const) {
      if (!view) continue
      void refreshAgentDeployment(agentId, environment)
        .then((fresh) => setViews((current) => (current ? { ...current, [environment]: fresh } : current)))
        .catch(() => undefined)
    }
  }, [agentId])

  useEffect(() => {
    void load()
  }, [load])

  if (!views || !selected) return null
  const setView = (environment: DeployEnvironment) => (view: DeploymentView | null) => {
    setViews((current) => (current ? { ...current, [environment]: view } : current))
    onChange?.()
  }
  // Always on (a copy that keeps running on Fly.io) has no dev: it is published to straight.
  if (!views.dev && views.prod?.deployment.provider === 'fly') {
    return <AgentOnlinePanel agentId={agentId} agentName={agentName} view={views.prod} onViewChange={setView('prod')} environment="prod" />
  }
  const shown = views[selected]
  const state = promotionState(views.dev, views.prod)
  return (
    <section aria-label={t.title} className="flex flex-col gap-3">
      <h2 className="m-0 text-[16px] font-semibold">{t.title}</h2>
      <div role="tablist" aria-label={t.title} className="flex flex-wrap gap-2">
        {environments.map((environment) => (
          <EnvironmentTab key={environment} environment={environment} view={views[environment]} isSelected={selected === environment} onSelect={() => setSelected(environment)} />
        ))}
      </div>
      <PromoteCard
        agentId={agentId}
        state={state}
        canManage={canManage}
        onPromoted={(view) => {
          setView('prod')(view)
          setSelected('prod')
        }}
      />
      {shown && shown.deployment.status !== 'failed' ? (
        <AgentOnlinePanel key={selected} agentId={agentId} agentName={agentName} view={shown} onViewChange={setView(selected)} environment={selected} />
      ) : (
        <div role="tabpanel" className="flex flex-col gap-2 rounded-[14px] border border-line bg-surface p-4">
          <span className="text-[13px] text-body">{selected === 'dev' ? t.notInDev : t.notInProd}</span>
          {selected === 'dev' && canManage && (
            <LinkButton to={agentPath('putOnline', agentId)} size="sm" className="w-fit">
              {t.publishToDev}
            </LinkButton>
          )}
        </div>
      )}
      <EnvironmentKeys agentId={agentId} canManage={canManage} />
    </section>
  )
}
