import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { forgetSlackEvents, getSlackEventsSetup, saveSlackEvents } from '@/api/channels'
import type { SlackEventsInput, SlackEventsSetup as SlackEventsSetupState } from '@/api/channelTypes'
import { openCardLink } from '@/api/runSummary'
import { Button, LinkButton } from '@/components/ui'
import { plainError } from './plainError'
import { getCredentialStoreName } from '@/lib/platform'
import { agentPath } from '@/routes'
import { messages } from '@/i18n'
import { SetupStep } from './SetupStep'
import { CopyRow, SecretField } from './WhatsAppChatbotChannels'

const slackAppsUrl = 'https://api.slack.com/apps'
const emptyInput: SlackEventsInput = { botToken: '', signingSecret: '' }

/**
 * Screen 05, "Slack" in Graphrt Studio. A published chatbot runs only when it is called, so it
 * answers Slack through the Events API instead of Socket Mode: make a Slack app, save its bot
 * token and signing secret (the token is checked with Slack, both are kept on the server),
 * publish the chatbot with Slack on, then paste the Request URL into the app.
 */
export function SlackEventsSetup({ agentId }: { agentId: string }) {
  const c = messages().channels
  const [setup, setSetup] = useState<SlackEventsSetupState | null>(null)
  const [input, setInput] = useState<SlackEventsInput>(emptyInput)
  const [isSaving, setIsSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const load = useCallback(async () => {
    try {
      setSetup(await getSlackEventsSetup(agentId))
    } catch (loadError) {
      setError(plainError(loadError))
    }
  }, [agentId])

  useEffect(() => {
    void load()
  }, [load])

  async function save(event: FormEvent) {
    event.preventDefault()
    setIsSaving(true)
    setError(null)
    try {
      await saveSlackEvents(agentId, input)
      setInput(emptyInput)
      await load()
    } catch (saveError) {
      setError(plainError(saveError))
    } finally {
      setIsSaving(false)
    }
  }

  async function forget() {
    try {
      await forgetSlackEvents(agentId)
      await load()
    } catch (forgetError) {
      setError(plainError(forgetError))
    }
  }

  const canSave = input.botToken.trim() !== '' && input.signingSecret.trim() !== '' && !isSaving
  return (
    <section aria-labelledby="slack-events-h" className="flex flex-col gap-3 rounded-xl border border-line p-4">
      <h3 id="slack-events-h" className="m-0 text-[15px] font-semibold">
        {c.slackEventsTitle}
      </h3>
      <p className="m-0 text-[13px] text-body">{c.slackEventsWhyOnline}</p>
      <ol aria-label={c.slackEventsTitle} className="m-0 flex list-none flex-col gap-4 p-0">
        <SetupStep number={1} title={c.slackEventsMakeApp} isDone={setup?.saved ?? false}>
          <span className="text-[13px] text-body">{c.slackEventsMakeAppBody}</span>
          <span>
            <button
              type="button"
              onClick={() => void openCardLink(slackAppsUrl).catch(() => undefined)}
              className="cursor-pointer border-0 bg-transparent p-0 text-left text-[13px] font-medium text-brand underline"
            >
              {slackAppsUrl.replace('https://', '')}
            </button>
          </span>
        </SetupStep>
        <SetupStep number={2} title={c.slackEventsSaveValues} isDone={setup?.saved ?? false}>
          {setup?.saved ? (
            <div className="flex flex-col gap-2">
              <p role="status" className="m-0 text-[13px] font-medium text-ok-strong">
                {c.slackEventsValuesSaved}
              </p>
              <span className="text-[12px] text-muted">{c.valuesStayIn(getCredentialStoreName())}</span>
              <span>
                <Button variant="secondary" size="sm" onClick={() => void forget()}>
                  {c.removeValues}
                </Button>
              </span>
            </div>
          ) : (
            <form onSubmit={(event) => void save(event)} aria-label={c.slackEventsSaveValues} className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <SecretField label={c.slackEventsBotToken} help={c.slackEventsBotTokenHelp} value={input.botToken} onChange={(botToken) => setInput({ ...input, botToken })} />
              <SecretField label={c.slackEventsSigningSecret} help={c.slackEventsSigningSecretHelp} value={input.signingSecret} onChange={(signingSecret) => setInput({ ...input, signingSecret })} />
              <span className="sm:col-span-2">
                <Button type="submit" size="sm" disabled={!canSave}>
                  {isSaving ? c.checkingWithSlack : c.checkWithSlack}
                </Button>
              </span>
            </form>
          )}
        </SetupStep>
        <SetupStep number={3} title={c.slackEventsPublishStep} isDone={setup?.online ?? false}>
          {setup?.online ? (
            <span className="text-[13px] font-medium text-ok-strong">{c.slackEventsIsOnline}</span>
          ) : (
            setup?.saved && (
              <div className="flex flex-col gap-2">
                <span className="text-[13px] text-body">{setup.toolsReady ? c.slackEventsPublishBody : c.slackEventsNeedsAppUpdate}</span>
                {setup.toolsReady && (
                  <span>
                    <LinkButton to={agentPath('putOnline', agentId)} variant="secondary" size="sm">
                      {c.openPublish}
                    </LinkButton>
                  </span>
                )}
              </div>
            )
          )}
        </SetupStep>
        <SetupStep number={4} title={c.slackEventsTellSlack} isDone={false}>
          {setup?.online && setup.requestUrl && (
            <div className="flex flex-col gap-3">
              <span className="text-[13px] text-body">{c.slackEventsTellSlackBody}</span>
              <CopyRow label={c.slackRequestUrl} value={setup.requestUrl} />
            </div>
          )}
        </SetupStep>
      </ol>
      {error && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {error}
        </p>
      )}
    </section>
  )
}
