import { AlertTriangle, Check, GitMerge } from 'lucide-react'
import { useEffect, useState } from 'react'
import { toast } from '@hoplet/ui/toast'
import { Badge } from '@hoplet/ui/badge'
import { Button } from '@hoplet/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import { Input } from '@hoplet/ui/input'
import { desktopApi } from '@/lib/ipc'
import type { ProjectSpec, SpecConflict, SpecMergeResponse } from '@/lib/types'
import { cn } from '@hoplet/ui/lib/utils'

interface ConflictResolverModalProps {
  open: boolean
  serverId: string
  projectId: string
  conflict: SpecConflict | null
  oursSpec: ProjectSpec | null
  onClose: () => void
  onResolved: (merged: SpecMergeResponse) => void
}

function formatVal(v: unknown): string {
  if (v === undefined || v === null) return '(unset)'
  if (typeof v === 'string') return v
  return JSON.stringify(v, null, 2)
}

export function ConflictResolverModal({
  open,
  serverId,
  projectId,
  conflict,
  oursSpec,
  onClose,
  onResolved,
}: ConflictResolverModalProps) {
  const [choices, setChoices] = useState<Record<string, 'local' | 'remote' | 'custom'>>({})
  const [customValues, setCustomValues] = useState<Record<string, string>>({})
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    if (!conflict) return
    const init: Record<string, 'local' | 'remote' | 'custom'> = {}
    const initCustom: Record<string, string> = {}
    for (const c of conflict.conflicts) {
      init[c.path] = 'local'
      initCustom[c.path] = formatVal(c.local ?? c.remote ?? c.base)
    }
    setChoices(init)
    setCustomValues(initCustom)
  }, [conflict])

  if (!conflict || !oursSpec) return null

  async function handleMerge() {
    if (!conflict || !oursSpec) return
    setBusy(true)
    try {
      const fields: Record<string, 'local' | 'remote'> = {}
      const overrides: Record<string, unknown> = {}
      for (const c of conflict.conflicts) {
        const pick = choices[c.path] ?? 'local'
        if (pick === 'custom') {
          const raw = (customValues[c.path] ?? '').trim()
          if (raw === '' || raw === '(unset)') {
            overrides[c.path] = null
          } else {
            try {
              overrides[c.path] = JSON.parse(raw)
            } catch {
              overrides[c.path] = raw
            }
          }
        } else {
          fields[c.path] = pick
        }
      }
      const merged = await desktopApi.mergeProjectSpec(serverId, projectId, {
        base_revision: conflict.base_revision,
        spec: oursSpec,
        strategy: 'per_field',
        fields: Object.keys(fields).length > 0 ? fields : null,
        overrides: Object.keys(overrides).length > 0 ? overrides : null,
      })
      toast.success('Merged conflict resolution')
      onResolved(merged)
    } catch (e) {
      toast.error(String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-3xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <AlertTriangle className="size-4 text-warn-text" />
            Resolve hoplet.toml conflict
          </DialogTitle>
          <DialogDescription className="tabular-nums">
            Local file is based on rev {conflict.base_revision}, while server is at rev{' '}
            {conflict.head_revision}. Pick which value to keep for each conflicting field.
          </DialogDescription>
        </DialogHeader>

        {conflict.conflicts.length > 1 && (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/80 bg-surface/60 px-3 py-2 text-caption">
            <span className="text-muted-foreground tabular-nums">
              {conflict.conflicts.length} conflicting fields
            </span>
            <div className="flex items-center gap-1.5">
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                onClick={() => {
                  const next: Record<string, 'local' | 'remote'> = {}
                  for (const c of conflict.conflicts) next[c.path] = 'local'
                  setChoices(next)
                }}
              >
                Keep all local
              </Button>
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                onClick={() => {
                  const next: Record<string, 'local' | 'remote'> = {}
                  for (const c of conflict.conflicts) next[c.path] = 'remote'
                  setChoices(next)
                }}
              >
                Keep all server
              </Button>
            </div>
          </div>
        )}

        <div className="divide-y divide-border/70 border-y border-border/70">
          {conflict.auto_merged.length > 0 && (
            <div className="py-2.5 text-caption text-muted-foreground">
              <Check className="mr-1.5 inline size-3.5 text-ok-text" />
              {conflict.auto_merged.length} non-overlapping field
              {conflict.auto_merged.length === 1 ? '' : 's'} merged automatically.
            </div>
          )}

          {conflict.conflicts.map((item) => {
            const pick = choices[item.path] ?? 'local'
            return (
              <div
                key={item.path}
                className="space-y-2.5 py-3.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <code className="font-mono text-body font-medium text-foreground">
                    {item.path}
                  </code>
                  {item.remote_origin && (
                    <Badge variant="solid" color="gray" size="compact">
                      Server edited via {item.remote_origin.origin}
                      {item.remote_origin.author ? ` by ${item.remote_origin.author}` : ''}
                    </Badge>
                  )}
                </div>

                <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                  <div className="flex flex-col items-start rounded-md border border-dashed border-border/60 bg-surface/25 p-2.5 text-left text-muted-foreground">
                    <span className="mb-1 text-caption font-medium tabular-nums">
                      Original base (rev {conflict.base_revision})
                    </span>
                    <pre className="w-full overflow-x-auto whitespace-pre-wrap break-all font-mono text-caption">
                      {formatVal(item.base)}
                    </pre>
                  </div>
                  {(
                    [
                      { key: 'local', label: 'Local hoplet.toml', val: item.local },
                      {
                        key: 'remote',
                        label: `Server (rev ${conflict.head_revision})`,
                        val: item.remote,
                      },
                    ] as const
                  ).map((col) => {
                    const selected = pick === col.key
                    const differs = formatVal(col.val) !== formatVal(item.base)
                    return (
                      <button
                        key={col.key}
                        type="button"
                        aria-pressed={selected}
                        onClick={() => setChoices((prev) => ({ ...prev, [item.path]: col.key }))}
                        className={cn(
                          'flex flex-col items-start rounded-md border p-2.5 text-left transition-colors',
                          differs && 'border-l-2 border-l-warn',
                          selected
                            ? 'border-primary bg-primary/10 text-foreground'
                            : 'border-border/70 bg-surface/50 text-muted-foreground hover:border-border hover:text-foreground',
                        )}
                      >
                        <span className="mb-1 flex w-full items-center justify-between text-caption font-medium tabular-nums">
                          <span>{col.label}</span>
                          {selected ? (
                            <Check className="size-3.5 text-primary" />
                          ) : (
                            <span className="text-micro text-muted-foreground">Choose</span>
                          )}
                        </span>
                        <pre className="w-full overflow-x-auto whitespace-pre-wrap break-all font-mono text-caption">
                          {formatVal(col.val)}
                        </pre>
                      </button>
                    )
                  })}
                </div>

                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <Button
                    type="button"
                    variant={pick === 'custom' ? 'primary' : 'tertiary'}
                    size="compact"
                    aria-pressed={pick === 'custom'}
                    onClick={() =>
                      setChoices((prev) => ({
                        ...prev,
                        [item.path]: prev[item.path] === 'custom' ? 'local' : 'custom',
                      }))
                    }
                  >
                    Custom value
                  </Button>
                  {pick === 'custom' && (
                    <Input
                      size="compact"
                      type="text"
                      aria-label={`Custom value for ${item.path}`}
                      value={customValues[item.path] ?? ''}
                      onChange={(e) =>
                        setCustomValues((prev) => ({ ...prev, [item.path]: e.target.value }))
                      }
                      placeholder='JSON or string value (leave blank to unset)'
                      className="min-w-0 flex-1 font-mono text-caption"
                    />
                  )}
                </div>
              </div>
            )
          })}
        </div>

        <DialogFooter>
          <Button type="button" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="button"
            variant="primary"
            leadingIcon={GitMerge}
            loading={busy}
            onClick={() => void handleMerge()}
          >
            Apply Merge
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
