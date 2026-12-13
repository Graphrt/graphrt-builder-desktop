import type { ReviewStep } from '@/api/browserRecorderTypes'
import type { Messages } from '@/i18n/messages'

/** A step of the review as a sentence in the person's language ("Click “Done”"). */
export function describeReviewStep(t: Messages['browserRecorder'], step: ReviewStep): string {
  const target = step.target ?? ''
  switch (step.op) {
    case 'click':
      return t.stepClick(target)
    case 'type':
      return t.stepType(target)
    case 'press':
      return t.stepPress(step.detail ?? '')
    case 'select':
      return t.stepSelect(target, step.detail ?? '')
    case 'wait_for':
      return t.stepWait(target)
    default:
      return t.stepOther(step.op)
  }
}

/** The plugin's warning that the person resumed on another page, which it writes in English, in the person's language. */
const RESUMED_ELSEWHERE = 'The recording was resumed on a different page'

/** A warning of the plugin as the person reads it: the pause one is translated, the rest are shown as the plugin wrote them. */
export function warningText(t: Messages['browserRecorder'], warning: string): string {
  return warning.startsWith(RESUMED_ELSEWHERE) ? t.resumedElsewhere : warning
}
