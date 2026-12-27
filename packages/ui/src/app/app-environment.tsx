import { useState } from 'react'
import { Button } from '../components/button'
import { ConfirmDialog } from '../components/confirm-dialog'
import { RadioGroup, RadioItem } from '../components/radio-group'
import { Panel } from './page'

export type AppEnvironment = 'production' | 'staging'

const OPTIONS: { value: AppEnvironment; label: string }[] = [
  { value: 'production', label: 'Production' },
  { value: 'staging', label: 'Staging' },
]

/**
 * An app's production/staging classification. Applies on selection; moving to
 * staging loosens agent rules, so it is confirmed first.
 */
export function AppEnvironmentPanel({
  appName,
  value,
  pending,
  error,
  onRetry,
  onChange,
}: {
  appName: string
  /** Undefined while loading. */
  value: AppEnvironment | undefined
  pending: boolean
  error?: string | null
  onRetry: () => void
  /** Saves the value and reports its own errors; rejects on failure. */
  onChange: (next: AppEnvironment) => Promise<unknown>
}) {
  const [confirming, setConfirming] = useState(false)

  return (
    <Panel title="Environment">
      {error ? (
        <div role="alert" className="flex items-center justify-between gap-4 text-body text-fail-text">
          <span className="min-w-0">{error}</span>
          <Button type="button" variant="ghost" size="compact" onClick={onRetry}>
            Retry
          </Button>
        </div>
      ) : (
        <div className="space-y-2">
          <RadioGroup
            aria-label="Environment"
            aria-busy={pending || value === undefined}
            value={value ?? ''}
            onValueChange={(next) => {
              if (pending || value === undefined || next === value) return
              if (next === 'staging') setConfirming(true)
              else void onChange('production').catch(() => {})
            }}
          >
            {OPTIONS.map((o, i) => (
              <RadioItem key={o.value} index={i} value={o.value} label={o.label} />
            ))}
          </RadioGroup>
          <p className="text-caption text-muted-foreground">
            Staging apps are not covered by agent rules for production changes.
          </p>
        </div>
      )}
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        tone="warning"
        title="Mark as staging?"
        target={appName}
        description="Agents allowed in staging can change this app without production-change approval."
        confirmLabel="Hold to mark staging"
        onConfirm={async () => {
          await onChange('staging')
        }}
      />
    </Panel>
  )
}
