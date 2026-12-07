import { listTeamActivity } from '@/api/teamActivity'
import type { TeamActivityResult } from '@/api/teamActivityTypes'
import { hostCan } from '@/host'
import { useLoadedData, useRunEventSubscription } from '@/hooks/useRunData'
import { HomeSectionHeader } from './HomeSectionHeader'
import { describeTeamEvent, describeTeamEventTime } from './teamActivityText'
import { useT } from '@/i18n'

function TeamActivityBody({ data, error }: { data: TeamActivityResult | null; error: Error | null }) {
  const t = useT().home
  if (error && !data) return <p className="m-0 text-muted">{t.teamActivityCouldNotLoad(error.message)}</p>
  if (!data) return <p className="m-0 text-muted">{t.teamActivityLoading}</p>
  if (data.events.length === 0) return <p className="m-0 leading-normal text-muted">{t.teamActivityEmpty}</p>
  return (
    <ul className="m-0 flex list-none flex-col gap-3 p-0">
      {data.events.map((event) => (
        <li key={event.id} className="flex flex-col gap-0.5">
          <span className="text-body">{describeTeamEvent(event)}</span>
          <span className="text-[12px] text-muted">{describeTeamEventTime(event)}</span>
        </li>
      ))}
    </ul>
  )
}

function TeamActivityCard() {
  const t = useT().home
  const { data, error, reload } = useLoadedData(() => listTeamActivity(), [], 'team-activity')
  // A run that starts or finishes is the team's news too.
  useRunEventSubscription((payload) => {
    if (payload.event.type === 'status_changed') reload()
  })
  // The server does not know the team commands yet: nothing to show, not an error.
  if (data && !data.supported) return null
  return (
    <section aria-labelledby="home-team-activity" className="flex min-w-0 flex-col gap-3">
      <HomeSectionHeader headingId="home-team-activity" heading={t.teamActivity} />
      <div className="flex flex-col gap-3.5 rounded-[14px] border border-line bg-surface p-[18px]">
        <TeamActivityBody data={data} error={error} />
      </div>
    </section>
  )
}

/**
 * "Team activity" on Home: who did what with the team's agents. Studio only: on a computer on
 * its own there is no team, so the desktop app shows nothing here, not an empty box. It also
 * stays hidden while the Studio server does not know the team commands.
 */
export function TeamActivitySection() {
  if (!hostCan('teamCollaboration')) return null
  return <TeamActivityCard />
}
