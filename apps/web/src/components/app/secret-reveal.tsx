import { Check, Copy } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { toast } from 'sonner'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@rig/ui/dialog'
import { Button } from '@/components/ui/button'
import { cn } from '@rig/ui/lib/utils'

/**
 * Selectable mono secret/command readout with an explicit Copy button.
 * Keeps long values scrollable and highlightable so users can copy manually
 * when `navigator.clipboard` is blocked (e.g. plain-HTTP LAN origins).
 */
export function SecretValue({
  label,
  value,
  wrap = false,
  className,
}: {
  label?: string
  value: string
  wrap?: boolean
  className?: string
}) {
  const [copied, setCopied] = useState(false)

  useEffect(() => {
    if (!copied) return
    const t = setTimeout(() => setCopied(false), 1600)
    return () => clearTimeout(t)
  }, [copied])

  async function copy() {
    try {
      await navigator.clipboard.writeText(value)
      setCopied(true)
    } catch {
      toast.error('Copying is blocked by the browser. Select the text and copy it manually.')
    }
  }

  return (
    <div className={cn('min-w-0 space-y-1.5', className)}>
      {label ? (
        <div className="text-caption font-medium text-muted-foreground">{label}</div>
      ) : null}
      <div className="flex min-w-0 items-center gap-2 rounded-lg border border-border/80 bg-surface/60 py-1.5 pr-1.5 pl-3">
        <code
          className={cn(
            'min-w-0 flex-1 select-text font-mono text-caption text-foreground',
            wrap
              ? 'break-all whitespace-pre-wrap'
              : 'overflow-x-auto whitespace-nowrap py-0.5',
          )}
        >
          {value}
        </code>
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => void copy()}
          className="shrink-0"
          aria-label={copied ? 'Copied' : label ? `Copy ${label}` : 'Copy'}
        >
          {copied ? <Check className="text-ok-text" data-icon="inline-start" /> : <Copy data-icon="inline-start" />}
          {copied ? 'Copied' : 'Copy'}
        </Button>
      </div>
    </div>
  )
}

export interface SecretRevealDialogProps {
  open: boolean
  title: string
  description: ReactNode
  size?: 'sm' | 'lg'
  doneLabel?: string
  onDone: () => void
  children: ReactNode
}

/**
 * Shared one-time secret reveal dialog: non-dismissible so the user explicitly
 * acknowledges saving the secret, with no inert close button.
 */
export function SecretRevealDialog({
  open,
  title,
  description,
  size = 'lg',
  doneLabel = 'Done',
  onDone,
  children,
}: SecretRevealDialogProps) {
  return (
    <Dialog open={open} dismissible={false}>
      <DialogContent size={size} showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{description}</DialogDescription>
        </DialogHeader>
        <div className="min-w-0 space-y-4">{children}</div>
        <DialogFooter>
          <Button type="button" onClick={onDone}>
            {doneLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
