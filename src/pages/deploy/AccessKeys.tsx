import { useCallback, useEffect, useState } from 'react'
import { addDeploymentApiKey, listDeploymentApiKeys, revokeDeploymentApiKey } from '@/api/deploy'
import type { DeployEnvironment, NamedApiKeys, NewNamedApiKey } from '@/api/deployTypes'
import { Button } from '@/components/ui'
import { messages } from '@/i18n'
import { getCredentialStoreName } from '@/lib/platform'
import { plainErrorMessage } from './deployDisplay'

interface AccessKeysProps {
  agentId: string
  /** The dev or prod copy (Studio); the one that is live when left out. */
  environment?: DeployEnvironment
}

/**
 * The access keys of an agent online on AWS, one per person or app: add a key with a name (shown
 * once, kept encrypted), turn one off without touching the others. Shows nothing where the agent
 * can have one key only ("Make a new key" is all there is then).
 */
export function AccessKeys({ agentId, environment }: AccessKeysProps) {
  const [keys, setKeys] = useState<NamedApiKeys | null>(null)
  const [name, setName] = useState('')
  const [isBusy, setIsBusy] = useState(false)
  const [turningOff, setTurningOff] = useState<string | null>(null)
  const [added, setAdded] = useState<NewNamedApiKey | null>(null)
  const [isCopied, setIsCopied] = useState(false)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  const load = useCallback(async () => {
    try {
      setKeys(await listDeploymentApiKeys(agentId, environment))
    } catch (error) {
      setErrorMessage(plainErrorMessage(error))
    }
  }, [agentId, environment])

  useEffect(() => {
    void load()
  }, [load])

  async function add() {
    setIsBusy(true)
    setErrorMessage(null)
    try {
      const result = await addDeploymentApiKey(agentId, name.trim(), environment)
      setAdded(result)
      setKeys({ supported: true, keys: result.keys })
      setName('')
      setIsCopied(false)
    } catch (error) {
      setErrorMessage(plainErrorMessage(error))
    } finally {
      setIsBusy(false)
    }
  }

  async function turnOff(keyName: string) {
    setIsBusy(true)
    setErrorMessage(null)
    try {
      setKeys(await revokeDeploymentApiKey(agentId, keyName, environment))
      setTurningOff(null)
      if (added?.name === keyName) setAdded(null)
    } catch (error) {
      setErrorMessage(plainErrorMessage(error))
    } finally {
      setIsBusy(false)
    }
  }

  if (!keys?.supported) return errorMessage ? <p role="alert" className="m-0 text-[13px] text-danger">{errorMessage}</p> : null

  return (
    <div className="flex flex-col gap-2">
      <span className="font-medium text-ink-2">{messages().deploy.accessKeys}</span>
      <span className="text-[12px] text-muted">{messages().deploy.accessKeysHelp}</span>
      <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
        {keys.keys.map((key) => (
          <li key={key.name} className="flex flex-col gap-1">
            <span className="flex flex-wrap items-center gap-2">
              <code className="font-mono text-[12px]">{key.name}</code>
              <span className="text-[12px] text-muted">
                {key.legacy ? messages().deploy.accessKeyOlder : key.saved ? messages().deploy.accessKeyKeptHere : messages().deploy.accessKeyNotKeptHere}
              </span>
              {turningOff !== key.name && (
                <Button size="sm" variant="ghost" onClick={() => setTurningOff(key.name)} disabled={isBusy || keys.keys.length < 2}>
                  {messages().deploy.turnOffAccessKey}
                </Button>
              )}
            </span>
            {turningOff === key.name && (
              <span className="flex flex-col gap-1.5">
                <span className="leading-normal">{messages().deploy.turnOffAccessKeyQuestion(key.name)}</span>
                <span className="flex flex-wrap gap-2">
                  <Button size="sm" variant="secondary" onClick={() => void turnOff(key.name)} disabled={isBusy}>
                    {isBusy ? messages().deploy.turningOffAccessKey : messages().deploy.turnOffThisKey}
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => setTurningOff(null)} disabled={isBusy}>
                    {messages().deploy.cancel}
                  </Button>
                </span>
              </span>
            )}
          </li>
        ))}
      </ul>
      {added && (
        <div className="flex flex-col gap-1.5">
          <span className="font-medium text-ink-2">{messages().deploy.newKeyNamed(added.name)}</span>
          <code className="break-all rounded-lg bg-subtle px-3 py-2 font-mono text-[12px]">{added.apiKey}</code>
          <span className="flex flex-wrap items-center gap-2">
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                void navigator.clipboard?.writeText(added.apiKey)
                setIsCopied(true)
              }}
            >
              {isCopied ? messages().deploy.copied : messages().deploy.copyKey}
            </Button>
            <span className="text-[12px] text-muted">{messages().deploy.shownOnceKeptIn}{' '}{getCredentialStoreName()}{messages().deploy.forRuns}</span>
          </span>
        </div>
      )}
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(event) => {
          event.preventDefault()
          void add()
        }}
      >
        <label className="flex flex-col gap-1 text-[12px] text-muted">
          {messages().deploy.accessKeyName}
          <input
            value={name}
            onChange={(event) => setName(event.target.value)}
            placeholder={messages().deploy.accessKeyNameExample}
            maxLength={32}
            className="rounded-lg border border-line bg-surface px-2 py-1 text-[13px] text-ink"
          />
        </label>
        <Button size="sm" variant="secondary" type="submit" disabled={isBusy || name.trim() === ''}>
          {isBusy && turningOff === null ? messages().deploy.addingAccessKey : messages().deploy.addAccessKey}
        </Button>
      </form>
      {errorMessage && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {errorMessage}
        </p>
      )}
    </div>
  )
}
