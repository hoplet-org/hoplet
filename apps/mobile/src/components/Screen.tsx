import { ChevronLeft } from 'lucide-react'
import type { ReactNode } from 'react'
import { Button } from '@hoplet/ui/button'

/** A full-height screen: fixed header, scrolling body, inset from notches and the home bar. */
export function Screen({
  title,
  subtitle,
  onBack,
  leading,
  actions,
  children,
}: {
  title: string
  subtitle?: ReactNode
  onBack?: () => void
  leading?: ReactNode
  actions?: ReactNode
  children: ReactNode
}) {
  return (
    <div className="app-shell flex h-full flex-col bg-background pl-[var(--safe-left)] pr-[var(--safe-right)]">
      <header className="shrink-0 border-b border-border/80 pt-[var(--safe-top)]">
        <div className="mx-auto flex min-h-14 w-full max-w-2xl items-center gap-2 px-3 py-1.5">
          {onBack ? (
            <Button variant="ghost" className="size-11 shrink-0 px-0" aria-label="Back" onClick={onBack}>
              <ChevronLeft className="size-5" aria-hidden />
            </Button>
          ) : (
            leading
          )}
          <div className="min-w-0 flex-1 px-1">
            <h1 className="truncate text-title font-semibold tracking-tight">{title}</h1>
            {subtitle ? <div className="truncate text-caption text-muted-foreground">{subtitle}</div> : null}
          </div>
          {actions}
        </div>
      </header>
      <main className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
        <div className="mx-auto flex w-full max-w-2xl flex-col gap-4 px-4 pt-4 pb-[calc(var(--safe-bottom)+1.5rem)]">
          {children}
        </div>
      </main>
    </div>
  )
}
