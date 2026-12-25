import { AlertTriangle, RotateCcw } from 'lucide-react'
import { Component, type ErrorInfo, type ReactNode } from 'react'
import { Button } from '@hoplet/ui/button'
import { errorPlace } from '../lib/errorPlace'
import { countTelemetry } from '../lib/ipc'

interface ErrorBoundaryProps {
  children: ReactNode
  /** When this key changes, any caught error state resets automatically. */
  resetKey?: string
  title?: string
}

interface ErrorBoundaryState {
  error: Error | null
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null }

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error }
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('[Hoplet Desktop] UI render error:', error, info.componentStack)
    countTelemetry('error.ui', errorPlace(error))
  }

  componentDidUpdate(prevProps: ErrorBoundaryProps) {
    if (this.state.error && prevProps.resetKey !== this.props.resetKey) {
      this.setState({ error: null })
    }
  }

  render() {
    const { error } = this.state
    if (!error) return this.props.children

    return (
      <div className="flex flex-1 items-center justify-center p-6">
        <div className="w-full max-w-lg rounded-xl bg-card p-6 shadow-[var(--shadow-3)] space-y-4">
          <div className="flex items-start gap-3">
            <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-fail/15 text-fail">
              <AlertTriangle className="size-5" strokeWidth={1.75} />
            </div>
            <div className="min-w-0 flex-1">
              <h2 className="text-subtitle font-semibold text-foreground">
                {this.props.title ?? 'Something went wrong in this view'}
              </h2>
              <p className="mt-1 text-body text-muted-foreground">
                An unexpected UI error occurred. You can retry this view or reload the window.
              </p>
            </div>
          </div>

          <pre className="max-h-36 overflow-auto rounded-lg border border-border/70 bg-surface/70 p-3 font-mono text-caption text-fail whitespace-pre-wrap break-words">
            {error.message || String(error)}
          </pre>

          <div className="flex items-center justify-end gap-2">
            <Button
              type="button"
              variant="tertiary"
              size="compact"
              onClick={() => window.location.reload()}
            >
              Reload Window
            </Button>
            <Button
              type="button"
              variant="primary"
              size="compact"
              leadingIcon={RotateCcw}
              onClick={() => this.setState({ error: null })}
            >
              Try Again
            </Button>
          </div>
        </div>
      </div>
    )
  }
}
