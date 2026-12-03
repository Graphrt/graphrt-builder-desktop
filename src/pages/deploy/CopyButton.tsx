import { useState } from 'react'
import { Button } from '@/components/ui'

/** A small "Copy" button that says "Copied" afterwards. */
export function CopyButton({ text, label, copiedLabel, variant = 'secondary' }: { text: string; label: string; copiedLabel: string; variant?: 'secondary' | 'ghost' }) {
  const [isCopied, setIsCopied] = useState(false)
  return (
    <Button
      size="sm"
      variant={variant}
      className="w-fit"
      onClick={() => {
        void navigator.clipboard?.writeText(text)
        setIsCopied(true)
      }}
    >
      {isCopied ? copiedLabel : label}
    </Button>
  )
}
