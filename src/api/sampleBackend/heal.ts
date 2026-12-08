import { BackendError } from '../client'
import type { HealReport } from '../healTypes'
import type { Agent } from '../types'
import { respondWith } from './sampleResponse'
import { sampleAgentsBackend } from './agents'
import { sampleRunHasRecording } from './recordings'

/** A proposed fix for the failed sample run, for the browser preview and tests. */

const sampleDiff = `--- agent.yaml
+++ agent.yaml
@@ -18,7 +18,7 @@
       code: |
         function main({ emails }) {
-          return { count: emails.items.length };
+          return { count: emails.length };
         }
`

export const sampleHealBackend = {
  proposeRunFix: (runId: string): Promise<HealReport> =>
    respondWith(() => {
      if (!sampleRunHasRecording(runId)) throw new BackendError('not_found', `a recording of run ${runId} was not found`)
      return {
        status: 'proposal',
        proposalId: 'sample-proposal',
        failed: { step: 'count_emails', message: "cannot read properties of undefined (reading 'length')" },
        cause: 'a field is missing or renamed',
        explanation: 'The mail service now returns the list of emails directly, not inside "items". The step reads the list from where it is now.',
        diff: sampleDiff,
        steps: ['count_emails'],
        provedAgainst: [
          { runId, isTheFailedRun: true },
          { runId: 'morning-digest-0700', isTheFailedRun: false },
        ],
      }
    }),
  applyRunFix: (_proposalId: string): Promise<Agent> => sampleAgentsBackend.getAgent('morning-digest'),
  rejectRunFix: (_proposalId: string): Promise<void> => respondWith(() => undefined),
}
