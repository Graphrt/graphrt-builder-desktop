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
