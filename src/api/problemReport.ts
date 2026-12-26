import { callBackend, hasRealBackend } from './client'
import { sampleProblemReportBackend } from './sampleBackend/problemReport'
import { getHost } from '@/host'
import { getLocale, messages } from '@/i18n'
import {
  SUPPORT_EMAIL,
  isReportLink,
  reportEmailUrl,
  reportFormUrl,
  studioReportFields,
  type ProblemReportContext,
  type ProblemReportDetails,
  type ReportChannel,
  type ReportProduct,
} from '@/lib/reportProblem'

/**
 * "Report a problem". Nothing is sent from the app: it opens the report form in the browser, a mail
 * to support, or (desktop only) a GitHub issue, and the person sends it. The desktop app builds and
 * checks the link in Rust (`open_problem_report`); Graphrt Studio, which has no Rust of its own on
 * this side, builds it here with only the product and the screen.
 */

/** Which product the report form gets: Studio in the browser, the desktop app otherwise. */
export function reportProduct(): ReportProduct {
  return getHost().kind === 'web' ? 'studio' : 'desktop'
}

/** A GitHub issue of the public desktop repository: desktop only. */
export function canOpenGithubIssue(): boolean {
  return reportProduct() === 'desktop'
}

function openInNewTab(url: string): void {
  if (!isReportLink(url)) throw new Error('only the report form or the support email can be opened')
  if (url.startsWith('mailto:')) {
    window.location.href = url
    return
  }
  const opened = window.open(url, '_blank', 'noopener,noreferrer')
  if (opened === null) window.location.assign(url)
}

/**
 * Opens the report the way `channel` says.
 *
 * @throws BackendError invalid_input - when the context has the wrong shape (desktop)
 * @throws Error - when Studio is asked for a GitHub issue
 */
export async function openProblemReport(context: ProblemReportContext, channel: ReportChannel): Promise<void> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleProblemReportBackend.openProblemReport(context, channel)
  if (reportProduct() === 'studio') {
    const fields = studioReportFields(context)
    if (channel === 'form') return openInNewTab(reportFormUrl(fields))
    if (channel === 'email') return openInNewTab(reportEmailUrl(fields, messages().reportProblem))
    throw new Error('Graphrt Studio has no GitHub issue to open')
  }
  return callBackend('open_problem_report', { context, channel, language: getLocale() })
}

/** The fields and links "Copy details" copies. */
export async function getProblemReportDetails(context: ProblemReportContext): Promise<ProblemReportDetails> {
  if (__SAMPLE_BACKEND__ && !hasRealBackend()) return sampleProblemReportBackend.getProblemReportDetails(context)
  if (reportProduct() === 'studio') {
    const fields = studioReportFields(context)
    return { fields, formUrl: reportFormUrl(fields), supportEmail: SUPPORT_EMAIL }
  }
  return callBackend('get_problem_report_details', { context })
}

