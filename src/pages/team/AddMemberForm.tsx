import { useState, type FormEvent } from 'react'
import type { AgentStepInfo } from '@/api/chainTypes'
import { messages } from '@/i18n'
import { Select } from '@/components/ui'

interface AddMemberFormProps {
  candidates: AgentStepInfo[]
  isAdding: boolean
  onAdd: (agentId: string) => void
  onCancel: () => void
}

/** Picks one of your agents to give the coordinator as a new member. */
export function AddMemberForm({ candidates, isAdding, onAdd, onCancel }: AddMemberFormProps) {
  const [chosenAgentId, setChosenAgentId] = useState(candidates[0]?.agentId ?? '')
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (chosenAgentId) onAdd(chosenAgentId)
  }
  if (candidates.length === 0) {
    return <p className="m-0 text-[13px] text-muted">{messages().team.everyAgentThatCanRunAs}</p>
  }
  return (
    <form onSubmit={submit} className="flex flex-wrap items-center gap-2 rounded-xl border border-line p-3">
      <label className="flex flex-auto flex-wrap items-center gap-2 text-[13px] text-ink-2">
        {messages().team.newMember}
        <Select
          value={chosenAgentId}
          onChange={setChosenAgentId}
          options={candidates.map((agent) => ({ value: agent.agentId, label: agent.name }))}
          className="h-9 min-w-0 flex-auto rounded-lg px-2.5 text-[13px]"
        />
      </label>
      <button type="submit" disabled={isAdding} className="h-9 cursor-pointer rounded-lg border-0 bg-ink px-3.5 text-[13px] font-medium text-inverse hover:bg-ink-2">
        {isAdding ? messages().team.adding : messages().team.addToTeam}
      </button>
      <button type="button" onClick={onCancel} className="h-9 cursor-pointer rounded-lg border border-line-strong bg-surface px-3.5 text-[13px] font-medium text-ink hover:bg-subtle">
        {messages().team.cancel}
      </button>
    </form>
  )
}
