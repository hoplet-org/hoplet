import { EmptyState } from '@hoplet/ui/app/state'
import { CircleAlert, RotateCw } from 'lucide-react'
import { Button } from '@/components/ui/button'

export { EmptyState, Status, statusTone, type Tone } from '@hoplet/ui/app/state'

export function ErrorState({ error, onRetry }: { error: unknown; onRetry?: () => void }) {
  const message = error instanceof Error ? error.message : 'Something went wrong.'
  return (
    <EmptyState
      icon={CircleAlert}
      title="This did not load"
      action={
        onRetry ? (
          <Button variant="outline" size="sm" onClick={onRetry}>
            <RotateCw data-icon="inline-start" />
            Try again
          </Button>
        ) : undefined
      }
    >
      {message}
    </EmptyState>
  )
}
