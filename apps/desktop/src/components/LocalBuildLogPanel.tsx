import {
  ArrowDown,
  Ban,
  CheckCircle2,
  Copy,
  ExternalLink,
  GitBranch,
  Loader2,
  ScrollText,
  Square,
  X,
  XCircle,
} from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerDescription } from '@rig/ui/banner'
import { Button } from '@rig/ui/button'
import { formatDurationMs } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import {
  cancelLocalBuildJob,
  dismissLocalBuildJob,
  stageLabel,
  type LocalBuildJob,
} from '@/lib/localBuilds'
import { cn } from '@rig/ui/lib/utils'

interface LocalBuildLogPanelProps {
  job: LocalBuildJob
  compact?: boolean
  onOpenDeployment?: (deploymentId: string, targetAppId: string) => void
  onOpenPreview?: () => void
}

export function LocalBuildLogPanel({
  job,
  compact = false,
  onOpenDeployment,
  onOpenPreview,
}: LocalBuildLogPanelProps) {
  const panelRef = useRef<HTMLDivElement>(null)
  const scrollRef = useRef<HTMLDivElement>(null)
  const [follow, setFollow] = useState(true)
  const [cancelling, setCancelling] = useState(false)
  const [now, setNow] = useState(() => Date.now())

  useEffect(() => {
    setCancelling(false)
    if (job.status === 'running') {
      panelRef.current?.scrollIntoView({ behavior: 'smooth', block: 'nearest' })
    }
  }, [job.id, job.status])

  useEffect(() => {
    if (job.status !== 'running') return
    const timer = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(timer)
  }, [job.status])

  useEffect(() => {
    if (!follow) return
    const el = scrollRef.current
    if (el) el.scrollTop = el.scrollHeight
  }, [follow, job.logs.length])

  const elapsedMs = Math.max(0, (job.finishedAt ?? now) - job.startedAt)

  const statusColor =
    job.status === 'running'
      ? 'purple'
      : job.status === 'succeeded'
        ? 'emerald'
        : job.status === 'cancelled'
          ? 'amber'
          : 'red'

  const modeTitle =
    job.mode === 'local'
      ? 'Local Build & Layer Upload'
      : job.mode === 'binary'
        ? 'Direct Binary Deploy'
        : 'Local Source Upload'

  return (
    <div ref={panelRef} className="rounded-xl border border-border bg-surface/85 p-3.5">
      <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
        <div
          className="flex min-w-0 flex-wrap items-center gap-2 text-[12.5px]"
          aria-live="polite"
        >
          {job.status === 'running' ? (
            <Loader2 className="size-3.5 shrink-0 animate-spin text-primary" />
          ) : job.status === 'succeeded' ? (
            <CheckCircle2 className="size-3.5 shrink-0 text-ok" />
          ) : job.status === 'cancelled' ? (
            <Ban className="size-3.5 shrink-0 text-amber-400" />
          ) : (
            <XCircle className="size-3.5 shrink-0 text-fail" />
          )}
          <span className="font-medium text-foreground">{modeTitle}</span>
          {job.targetKind === 'preview' && job.previewName ? (
            <Badge variant="solid" color="blue" size="compact" icon={GitBranch} className="font-mono">
              preview: {job.previewName}
            </Badge>
          ) : (
            <Badge variant="solid" color="gray" size="compact" className="font-mono">
              main
            </Badge>
          )}
          <Badge variant="solid" color={statusColor} size="compact" className="font-mono">
            {job.status === 'running' ? stageLabel(job.stage, job.mode) : job.stage}
          </Badge>
          <span className="font-mono text-[11.5px] text-muted-foreground tabular-nums">
            {formatDurationMs(elapsedMs)}
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {job.status === 'running' && (
            <Button
              type="button"
              variant="secondary"
              size="compact"
              leadingIcon={Square}
              loading={cancelling}
              disabled={cancelling}
              onClick={() => {
                setCancelling(true)
                void cancelLocalBuildJob(job.id)
              }}
            >
              Cancel
            </Button>
          )}
          {job.previewUrl && job.status === 'succeeded' && (
            <Button
              type="button"
              variant="tertiary"
              size="compact"
              trailingIcon={ExternalLink}
              onClick={() => void desktopApi.openExternalUrl(job.previewUrl!)}
            >
              Open Preview
            </Button>
          )}
          {job.status === 'succeeded' && job.targetKind === 'preview' && onOpenPreview && (
            <Button
              type="button"
              variant="tertiary"
              size="compact"
              onClick={onOpenPreview}
            >
              View Previews
            </Button>
          )}
          {job.status === 'succeeded' &&
            job.targetKind === 'main' &&
            job.deploymentId &&
            onOpenDeployment && (
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                leadingIcon={ScrollText}
                onClick={() => onOpenDeployment(job.deploymentId!, job.targetAppId)}
              >
                Server Logs
              </Button>
            )}
          <Button
            type="button"
            variant="ghost"
            size="icon-compact"
            title="Copy build & upload logs"
            aria-label="Copy build logs"
            onClick={() => {
              const text = job.logs.map((e) => `[${e.stage}] ${e.line}`).join('\n')
              void navigator.clipboard.writeText(text)
              toast.success(`Copied ${job.logs.length} log line${job.logs.length === 1 ? '' : 's'}`)
            }}
          >
            <Copy />
          </Button>
          {job.status !== 'running' && (
            <Button
              type="button"
              variant="ghost"
              size="icon-compact"
              title="Dismiss log panel"
              aria-label="Dismiss log panel"
              onClick={() => dismissLocalBuildJob(job.id)}
            >
              <X />
            </Button>
          )}
        </div>
      </div>

      {job.summary && job.status === 'succeeded' && (
        <div className="mb-2 text-[12px] text-muted-foreground">{job.summary}</div>
      )}

      {job.error && job.status === 'failed' && (
        <Banner status="error" contrast="high" size="compact" className="mb-2.5">
          <BannerDescription className="whitespace-pre-wrap break-words font-mono text-[11.5px]">
            {job.error}
          </BannerDescription>
        </Banner>
      )}

      <div className="relative">
        <div
          ref={scrollRef}
          onScroll={(e) => {
            const el = e.currentTarget
            const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight <= 24
            setFollow(nearBottom)
          }}
          className={cn(
            'overflow-y-auto rounded-lg bg-terminal p-3 font-mono text-[11.5px] leading-relaxed text-terminal-foreground',
            compact ? 'max-h-44' : 'max-h-64',
          )}
        >
          {job.logs.map((entry, idx) => (
            <div key={idx} className="whitespace-pre-wrap break-all">
              <span
                className={cn(
                  'mr-2',
                  entry.stage === 'error'
                    ? 'text-rose-400'
                    : entry.stage === 'cancelled'
                      ? 'text-amber-400'
                      : entry.stage === 'clone'
                        ? 'text-amber-300'
                        : entry.stage === 'upload'
                          ? 'text-sky-400'
                          : entry.stage === 'deploy'
                            ? 'text-emerald-400'
                            : 'text-primary',
                )}
              >
                [{entry.stage}]
              </span>
              <span className={entry.stage === 'error' ? 'text-rose-300' : 'text-zinc-200/95'}>
                {entry.line}
              </span>
            </div>
          ))}
        </div>
        {!follow && (
          <button
            type="button"
            onClick={() => {
              setFollow(true)
              const el = scrollRef.current
              if (el) el.scrollTop = el.scrollHeight
            }}
            className="absolute right-3 bottom-3 inline-flex items-center gap-1 rounded-full border border-border/80 bg-card/95 px-2.5 py-1 text-[11.5px] font-medium text-foreground shadow-sm backdrop-blur-xs hover:bg-hover"
          >
            <ArrowDown className="size-3" />
            Follow
          </button>
        )}
      </div>
    </div>
  )
}
