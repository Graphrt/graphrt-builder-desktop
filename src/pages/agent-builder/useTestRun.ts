import { useCallback, useRef, useState } from 'react'
import { testRunAgent } from '@/api/builder'
import type { TestRunMode, TestRunReport } from '@/api/testRunTypes'
import { useIsMountedRef } from '@/hooks/useIsMountedRef'
import { describeError } from '@/lib/agentDisplay'

/** What the "Test run" card shows. */
export type TestRunState =
  | { phase: 'idle' }
  | { phase: 'running'; mode: TestRunMode; progress: string | null }
  | { phase: 'done'; report: TestRunReport }
  /** The call itself failed (the backend could not be reached); a test that fails is a `done` report. */
  | { phase: 'error'; mode: TestRunMode; message: string }

interface UseTestRunOptions {
  agentId: string
  /** Called after a test in which the builder fixed the agent, to reload its steps. */
  onAgentFixed: () => Promise<void>
}

/**
 * The "Test run" of an agent in the builder chat: `start('fixture')` runs it on sample data (no
 * model call, nothing sent), `start('real')` with its real reads and models. One test runs at a
 * time. The result is the report the card shows.
 *
 * @returns The state and `start` (a test in progress is not started again)
 */
export function useTestRun({ agentId, onAgentFixed }: UseTestRunOptions) {
  const [state, setState] = useState<TestRunState>({ phase: 'idle' })
  const isRunningRef = useRef(false)
  const isMountedRef = useIsMountedRef()

  const start = useCallback(
    async (mode: TestRunMode) => {
      if (isRunningRef.current) return
      isRunningRef.current = true
      setState({ phase: 'running', mode, progress: null })
      try {
        const report = await testRunAgent(agentId, mode, (progress) => {
          if (isMountedRef.current) setState({ phase: 'running', mode, progress: progress.message })
        })
        if (report.fixAttempts > 0) await onAgentFixed()
        if (isMountedRef.current) setState({ phase: 'done', report })
      } catch (testError) {
        if (isMountedRef.current) setState({ phase: 'error', mode, message: describeError(testError) })
      } finally {
        isRunningRef.current = false
      }
    },
    [agentId, onAgentFixed, isMountedRef],
  )

  return { state, start }
}
