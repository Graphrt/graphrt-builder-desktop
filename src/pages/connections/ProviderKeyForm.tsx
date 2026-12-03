import { useId, useState, type FormEvent } from 'react'
import { Button } from '@/components/ui'
import { getCredentialStoreName } from '@/lib/platform'
import { describeError } from '@/lib/agentDisplay'
import { DeployDialog } from '@/pages/deploy/DeployDialog'
import { messages } from '@/i18n'
import { DialogError, DialogField, dialogInputClassNames } from './providerDialogParts'

interface ProviderKeyFormProps {
  providerName: string
  /** True when a key is stored already, so the form replaces it. */
  isReplacing: boolean
  /** Saves the key; rejects with the backend error to show. */
  onSave: (apiKey: string) => Promise<void>
  onCancel: () => void
}

/**
 * Popup for pasting a model provider key on the Connections screen (21): "Add OpenAI key" or
 * "Replace OpenAI key". Saving stores the key in the OS credential store; the caller closes
 * the popup once it is saved, an error stays inside it.
 */
export function ProviderKeyForm({ providerName, isReplacing, onSave, onCancel }: ProviderKeyFormProps) {
  const t = messages().connections
  const formId = useId()
  const [apiKey, setApiKey] = useState('')
  const [isSaving, setIsSaving] = useState(false)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const canSave = apiKey.trim().length > 0 && !isSaving

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!canSave) return
    setIsSaving(true)
    setErrorMessage(null)
    try {
      await onSave(apiKey.trim())
    } catch (saveError) {
      setErrorMessage(t.couldNotSaveTheKeyReason(describeError(saveError)))
      setIsSaving(false)
    }
  }

  const footer = (
    <>
      <Button variant="ghost" onClick={onCancel}>
        {t.cancel}
      </Button>
      <Button type="submit" form={formId} disabled={!canSave}>
        {isSaving ? t.saving : t.saveKey}
      </Button>
    </>
  )

  return (
    <DeployDialog
      title={isReplacing ? t.replaceProviderKeyTitle(providerName) : t.addProviderKeyTitle(providerName)}
      onClose={onCancel}
      footer={footer}
      initialFocus="firstField"
      closeOnOverlayClick
    >
      <form id={formId} onSubmit={(event) => void handleSubmit(event)} aria-label={t.providernameKey(providerName)} className="flex flex-col gap-4">
        <p className="m-0 text-[13px] leading-normal text-muted">{t.providerKeyHint(providerName)}</p>
        <DialogField label={t.apiKey} hint={`${t.savedIn} ${getCredentialStoreName()}${t.neverShownAgain}`}>
          <input
            type="password"
            aria-label={t.providernameApiKey(providerName)}
            placeholder={isReplacing ? t.pasteTheNewKey : t.pasteYourApiKey}
            value={apiKey}
            autoComplete="off"
            onChange={(event) => setApiKey(event.target.value)}
            className={dialogInputClassNames}
          />
        </DialogField>
        {errorMessage && <DialogError problems={[errorMessage]} />}
      </form>
    </DeployDialog>
  )
}
