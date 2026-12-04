import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { ScreenLoading } from '@/components/layout/ScreenLoading'
import { Skeleton } from './Skeleton'

describe('Skeleton', () => {
  it('is decorative and takes the shape it is given', () => {
    const { container } = render(<Skeleton className="h-4 w-40" />)
    const block = container.querySelector('[data-skeleton]')
    expect(block).toHaveAttribute('aria-hidden', 'true')
    expect(block).toHaveClass('h-4', 'w-40')
  })

  it('tints with the brand teal in the accent tone', () => {
    const { container } = render(<Skeleton tone="accent" />)
    expect(container.querySelector('[data-skeleton]')?.className).toContain('bg-teal')
  })
})

describe('ScreenLoading', () => {
  it('shows the shape of a screen, announced as loading, with no spinner', () => {
    const { container } = render(<ScreenLoading />)
    expect(screen.getByRole('status')).toHaveTextContent('Loading')
    expect(container.querySelectorAll('[data-skeleton]').length).toBeGreaterThan(5)
    expect(container.querySelector('[data-spinner]')).toBeNull()
  })
})
