import { BackendError } from '../client'
import { respondWith } from './sampleResponse'
import {
  isReportLink,
  isScreenPattern,
  reportEmailUrl,
  reportFormUrl,
  type ProblemReportContext,
  type ProblemReportDetails,
  type ReportChannel,
  type ReportField,
} from '@/lib/reportProblem'
import { messages } from '@/i18n'

/**
 * "Report a problem" in the browser preview and tests: the same fields and links the desktop app's
 * Rust side builds, for a pretend copy of the app. Opened links are kept in memory (nothing opens),
 * so tests can read exactly what the person's browser would get.
 */

const SAMPLE_VERSION = '0.4.13'
const CRASH_ID = /^\d{8}T\d{9}Z-[0-9a-f]{8}$/
const NEW_ISSUE_URL = 'https://github.com/Graphrt/graphrt-builder-desktop/issues/new'

let openedLinks: string[] = []

function sampleFields(context: ProblemReportContext): ReportField[] {
  const fields: ReportField[] = [
    { key: 'produk', value: 'desktop' },
    { key: 'versi', value: SAMPLE_VERSION },
    { key: 'sistem', value: 'Linux' },
    { key: 'arsitektur', value: 'x86_64' },
  ]
  if (context.screen) {
    if (!isScreenPattern(context.screen)) throw new BackendError('invalid_input', 'invalid input: the layar of a problem report has the wrong shape')
    fields.push({ key: 'layar', value: context.screen })
  }
  if (context.crashReportId) {
    if (!CRASH_ID.test(context.crashReportId)) throw new BackendError('invalid_input', 'invalid input: the nomor_crash of a problem report has the wrong shape')
    fields.push({ key: 'nomor_crash', value: context.crashReportId })
  }
  return fields
}

function sampleLink(context: ProblemReportContext, channel: ReportChannel): string {
  const fields = sampleFields(context)
  if (channel === 'form') return reportFormUrl(fields)
  if (channel === 'email') return reportEmailUrl(fields, messages().reportProblem)
  return `${NEW_ISSUE_URL}?title=Problem%3A%20`
}

export const sampleProblemReportBackend = {
  openProblemReport: (context: ProblemReportContext, channel: ReportChannel): Promise<void> =>
    respondWith(() => {
      const link = sampleLink(context, channel)
      if (channel !== 'github_issue' && !isReportLink(link)) throw new BackendError('invalid_input', 'invalid input: not a report link')
      openedLinks = [...openedLinks, link]
    }),
  getProblemReportDetails: (context: ProblemReportContext): Promise<ProblemReportDetails> =>
    respondWith(() => {
      const fields = sampleFields(context)
      return { fields, formUrl: reportFormUrl(fields), supportEmail: 'hello@graphrt.com' }
    }),
}

/** Every link "opened" in the browser preview or a test, oldest first. */
export function sampleOpenedReportLinks(): readonly string[] {
  return openedLinks
}

/** Forgets the opened links (use in test `beforeEach`). */
export function resetSampleProblemReports(): void {
  openedLinks = []
}
