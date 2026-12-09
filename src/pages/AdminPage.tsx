import { Navigate, useParams } from 'react-router-dom'
import { AppShell, PageFrame, PageTitleBlock } from '@/components/layout'
import { useAdminAccess } from '@/hooks/useAdminAccess'
import { adminTabPath, adminTabs, routePaths, type AdminTab } from '@/routes'
import { useT } from '@/i18n'
import { AdminTabBar } from './admin/AdminParts'
import { AuditTab } from './admin/AuditTab'
import { ChangesCard } from './admin/ChangesCard'
import { MembersTab } from './admin/MembersTab'
import { OverviewTab } from './admin/OverviewTab'

/** `/admin`: opens the overview. */
export function AdminPage() {
  return <Navigate to={adminTabPath('overview')} replace />
}

function isAdminTab(value: string | undefined): value is AdminTab {
  return adminTabs.some((tab) => tab === value)
}

/**
 * Admin of Graphrt Studio, for owners of the team: Overview (runs, tokens, failures, secrets),
 * Members (roles and invites) and the Activity log. Everyone else, and the desktop app, is
 * sent Home; the server checks the role again on every call.
 */
export function AdminTabPage() {
  const { adminTab } = useParams()
  const t = useT().admin
  const access = useAdminAccess()
  if (!isAdminTab(adminTab)) return <Navigate to={adminTabPath('overview')} replace />
  if (access.status === 'hidden') return <Navigate to={routePaths.home} replace />
  return (
    <AppShell activeNav="admin">
      <PageFrame ariaLabel={t.title}>
        <PageTitleBlock title={t.title} subtitle={access.status === 'owner' && access.team ? `${t.teamLabel} ${access.team}. ${t.subtitle}` : t.subtitle} />
        <AdminTabBar activeTab={adminTab} />
        {access.status === 'loading' && <p className="m-0 text-muted">{t.loading}</p>}
        {access.status === 'owner' && adminTab === 'overview' && <OverviewTab />}
        {access.status === 'owner' && adminTab === 'members' && <MembersTab />}
        {access.status === 'owner' && adminTab === 'audit' && (
          <>
            <AuditTab />
            <ChangesCard />
          </>
        )}
      </PageFrame>
    </AppShell>
  )
}
