import { useState } from 'react'
import { estimateAgentCost } from '@/api/cost'
import type { CostEstimate } from '@/api/costTypes'
import { listRecordedRuns } from '@/api/recordings'
import { Button } from '@/components/ui'
import { toError } from '@/lib/errors'
import { formatRupiah, formatRupiahRange } from '@/lib/rupiah'
import { useT } from '@/i18n'

/** The estimate of one run: the expected cost, the range and what each step adds. */
export function CostEstimateView({ estimate }: { estimate: CostEstimate }) {
  const t = useT().runTools.cost
  if (estimate.noModelSteps) return <p className="m-0 leading-normal text-body">{t.noModel}</p>
  return (
    <div className="flex flex-col gap-2">
      <p className="m-0 text-[17px] font-semibold">{t.expected(formatRupiah(estimate.total.expected))}</p>
      <p className="m-0 text-body">{t.range(formatRupiahRange(estimate.total.low, estimate.total.high))}</p>
      <p className="m-0 text-[13px] text-muted">{estimate.fromRecording ? t.fromRecording : t.fromDocument}</p>
      {estimate.steps.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-1 p-0 text-[13px]">
          {estimate.steps.map((step, index) => (
            // One step can have several rows (one per call).
            <li key={`${index}-${step.step}`} className="flex flex-wrap justify-between gap-2">
              <span>{t.stepLine(step.step, step.model, step.calls)}</span>
              <span className="text-body">{formatRupiahRange(step.cost.low, step.cost.high)}</span>
            </li>
          ))}
        </ul>
      )}
      {estimate.notPriced.length > 0 && <p className="m-0 text-[13px] text-muted">{t.notPriced(estimate.notPriced.join(', '))}</p>}
      <p className="m-0 text-[12px] text-muted">{t.note}</p>
    </div>
  )
}

/**
 * Before a run, on the agent's test screen: what one run is expected to cost in rupiah. It asks
 * the Graphrt price list only when the person presses the button, and uses the newest recorded
 * run of the agent when there is one (a far better figure than a guess from the instructions).
 * What is sent (model names and the size of each call) is said before the click and stays shown.
 */
export function CostEstimateCard({ agentId }: { agentId: string }) {
  const t = useT().runTools.cost
  const [estimate, setEstimate] = useState<CostEstimate | null>(null)
  const [isAsking, setIsAsking] = useState(false)
  const [error, setError] = useState<Error | null>(null)

  const ask = async () => {
    setIsAsking(true)
    setError(null)
    try {
      const recorded = await listRecordedRuns(agentId).catch(() => [])
      setEstimate(await estimateAgentCost(agentId, recorded[0]?.runId ?? null))
    } catch (askError) {
      setError(toError(askError))
    } finally {
      setIsAsking(false)
    }
  }

  return (
    <section aria-labelledby={`cost-${agentId}`} className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-4">
      <h3 id={`cost-${agentId}`} className="m-0 text-[15px] font-semibold">
        {t.heading}
      </h3>
      {estimate ? (
        <CostEstimateView estimate={estimate} />
      ) : (
        <div>
          <Button variant="secondary" onClick={() => void ask()} disabled={isAsking}>
            {isAsking ? t.estimating : t.estimate}
          </Button>
        </div>
      )}
      <p className="m-0 text-[13px] text-muted">{t.sends}</p>
      {error && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {t.couldNot(error.message)}
        </p>
      )}
    </section>
  )
}
