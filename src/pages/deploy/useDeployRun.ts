import { useCallback, useEffect, useState } from 'react'
import { cancelDeploy, deployAgent, subscribeToDeployEvents } from '@/api/deploy'
import type { DeployOutcome, DeployProblem, DeployProvider } from '@/api/deployTypes'
import { applyDeployEvent, plainErrorMessage, type StepStates } from './deployDisplay'
import { deployProblemOf } from './googleCloud'
import type { DeployChoice } from './ReviewStep'

/** Deploy progress, cancel and the outcome for one agent. */
export function useDeployRun(agentId: string) {
  const [stepStates, setStepStates] = useState<StepStates>({})
  const [logLines, setLogLines] = useState<string[]>([])
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const [problem, setProblem] = useState<DeployProblem | null>(null)
  const [outcome, setOutcome] = useState<DeployOutcome | null>(null)
  const [isCancelling, setIsCancelling] = useState(false)

  useEffect(() => {
    let unsubscribe: (() => void) | null = null
    let isActive = true
    void subscribeToDeployEvents((event) => {
      if (event.agentId !== agentId) return
      if (event.kind === 'log') setLogLines((lines) => [...lines.slice(-400), event.line])
      else setStepStates((states) => applyDeployEvent(states, event))
    }).then((stop) => {
      if (isActive) unsubscribe = stop
      else stop()
    })
    return () => {
      isActive = false
      unsubscribe?.()
    }
  }, [agentId])

  const start = useCallback(
    async (provider: DeployProvider, { mode, area, image, features, cloudPlace, region, environment }: DeployChoice) => {
      setStepStates({})
      setLogLines([])
      setErrorMessage(null)
      setProblem(null)
      setOutcome(null)
      setIsCancelling(false)
      try {
        const result = await deployAgent(agentId, { provider, mode, area, image, features, cloudPlace, region, environment })
        setOutcome(result)
        return true
      } catch (error) {
        setErrorMessage(plainErrorMessage(error))
        setProblem(deployProblemOf(error))
        return false
      }
    },
    [agentId],
  )

  const cancel = useCallback(async () => {
    setIsCancelling(true)
    await cancelDeploy(agentId)
  }, [agentId])

  return { stepStates, logLines, errorMessage, problem, outcome, isCancelling, start, cancel }
}
