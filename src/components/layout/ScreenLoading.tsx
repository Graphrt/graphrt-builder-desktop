import { LogoLockup, Skeleton, VisuallyHidden, joinClassNames } from '@/components/ui'
import { useT } from '@/i18n'
import { pageFramePaddingClassName } from './PageFrame'

/** A card-shaped placeholder: a title line, a short line and a wider one, like an agent or run card. */
function CardSkeleton() {
  return (
    <div className="flex flex-col gap-3 rounded-[14px] border border-line bg-surface p-4">
      <div className="flex items-center gap-2.5">
        <Skeleton tone="accent" className="size-2.5 rounded-full" />
        <Skeleton className="h-4 w-40" />
      </div>
      <Skeleton className="h-3 w-3/4" />
      <Skeleton className="h-3 w-1/2" />
    </div>
  )
}

/**
 * What shows while a lazily loaded screen downloads its code: the shape of an app screen
 * (sidebar, page title, a few cards) in soft grey, so the window never flashes empty and the
 * real screen replaces it without a jump. From the app's own files this takes a few
 * milliseconds; it is announced to screen readers only.
 *
 * @param label - What is loading, read by screen readers (string, default "Loading")
 * @param className - Extra classes, e.g. to fill a panel instead of the window (string, optional)
 *
 * @example
 * <Suspense fallback={<ScreenLoading />}><RunsPage /></Suspense>
 */
export function ScreenLoading({ label, className }: { label?: string; className?: string }) {
  const t = useT()
  return (
    <div role="status" className={joinClassNames('box-border flex min-h-screen flex-1 flex-wrap bg-canvas', className)}>
      <div className="box-border hidden flex-[1_1_232px] flex-col gap-[18px] px-3.5 py-5 md:flex md:max-w-[232px]">
        <div className="px-1.5">
          <LogoLockup />
        </div>
        <Skeleton className="h-10 rounded-[10px]" />
        <div className="flex flex-col gap-3 px-2.5">
          {[0, 1, 2, 3].map((row) => (
            <Skeleton key={row} className="h-4 w-3/4" />
          ))}
        </div>
      </div>
      <div className="m-2 box-border min-w-0 flex-[999_1_560px] overflow-hidden rounded-2xl border border-line bg-surface md:ml-0">
        <div className={joinClassNames('flex flex-col gap-6', pageFramePaddingClassName)}>
          <div className="flex flex-col gap-2.5">
            <Skeleton className="h-7 w-56" />
            <Skeleton className="h-4 w-80 max-w-full" />
          </div>
          <div className="flex flex-col gap-3">
            <CardSkeleton />
            <CardSkeleton />
            <CardSkeleton />
          </div>
        </div>
      </div>
      <VisuallyHidden>{label ?? t.common.loading}</VisuallyHidden>
    </div>
  )
}
