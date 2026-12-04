import { joinClassNames } from './cn'

/**
 * A grey placeholder block that pulses softly while the real content loads. Shape it with
 * `className` (height, width, radius) to match what will replace it, so the page does not
 * jump when the data arrives. With reduced motion it stays still. `tone="accent"` tints it
 * with the brand teal, for the one block that leads the eye (e.g. a status dot or an avatar).
 * Decorative only: name what is loading in text for screen readers (VisuallyHidden).
 *
 * @param className - Size and shape, e.g. `h-4 w-40` (string, optional)
 * @param tone - 'neutral' (default) or 'accent' (brand teal tint)
 *
 * @example
 * <Skeleton className="h-4 w-40" />
 */
export function Skeleton({ className, tone = 'neutral' }: { className?: string; tone?: 'neutral' | 'accent' }) {
  return (
    <span
      aria-hidden="true"
      data-skeleton=""
      className={joinClassNames('block shrink-0 rounded-md motion-safe:animate-pulse', tone === 'accent' ? 'bg-teal/25' : 'bg-chip', className)}
    />
  )
}
