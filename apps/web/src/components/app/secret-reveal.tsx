import { useState, type ReactNode } from 'react'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import { Button } from '@/components/ui/button'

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
export function SecretRevealDialog(props: SecretRevealDialogProps) {
  const { open, onDone } = props
  // Callers clear the secret to close; keep showing it through the exit.
  const [lastOpen, setLastOpen] = useState(props)
  if (open && lastOpen !== props) setLastOpen(props)
  const { title, description, size = 'lg', doneLabel = 'Done', children } = open ? props : lastOpen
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
