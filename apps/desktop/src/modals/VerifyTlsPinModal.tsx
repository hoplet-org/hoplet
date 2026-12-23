import { Copy, RefreshCw, ShieldAlert, ShieldCheck } from 'lucide-react'
import { useCallback, useEffect, useState } from 'react'
import { Banner, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import { copyText } from '@hoplet/ui/lib/clipboard'
import { toast } from '@hoplet/ui/toast'
import { formatFingerprintRows, sentenceCaseError } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { ProbeServerResult, ServerView } from '@/lib/types'

interface VerifyTlsPinModalProps {
  server: ServerView | null
  onClose: () => void
  onUpdated: (server: ServerView) => void
}

function hostPortFromUrl(rawUrl: string): string {
  try {
    const u = new URL(rawUrl)
    return `${u.hostname}:${u.port || (u.protocol === 'https:' ? '443' : '80')}`
  } catch {
    return rawUrl
  }
}

async function copy(text: string, done: string) {
  if (await copyText(text)) toast.success(done)
  else toast.error('Copy blocked. Select the text.')
}

export function TlsFingerprintCard({
  label,
  fingerprint,
  tone = 'ok',
  actions,
  verifyCommand,
}: {
  label: string
  fingerprint: string | null | undefined
  tone?: 'ok' | 'muted'
  actions?: React.ReactNode
  verifyCommand?: string
}) {
  return (
    <div className="space-y-2.5">
      <div className="rounded-lg border border-border bg-surface p-3.5">
        <div className="mb-1.5 flex items-center justify-between gap-2">
          <span className="text-caption font-medium text-muted-foreground">{label}</span>
          <div className="flex items-center gap-1">
            {fingerprint && (
              <Button
                type="button"
                variant="ghost"
                size="compact"
                leadingIcon={Copy}
                onClick={() => void copy(fingerprint, 'Copied SHA-256 fingerprint')}
              >
                Copy
              </Button>
            )}
            {actions}
          </div>
        </div>
        <div
          className={
            tone === 'muted'
              ? 'font-mono text-caption leading-relaxed text-muted-foreground break-all'
              : 'font-mono text-caption leading-relaxed text-ok-text break-all'
          }
        >
          {formatFingerprintRows(fingerprint).map((row, index) => (
            <div key={index}>{row}</div>
          ))}
        </div>
      </div>

      {verifyCommand && (
        <div className="flex items-start justify-between gap-2 rounded-lg border border-border/80 bg-surface/60 px-3 py-2 text-caption text-muted-foreground">
          <code className="min-w-0 flex-1 whitespace-pre-wrap break-all font-mono text-foreground">
            {verifyCommand}
          </code>
          <Button
            type="button"
            variant="ghost"
            size="icon-compact"
            aria-label="Copy OpenSSL verification command"
            onClick={() => void copy(verifyCommand, 'Copied verification command')}
          >
            <Copy />
          </Button>
        </div>
      )}
    </div>
  )
}

export function VerifyTlsPinModal({ server, onClose, onUpdated }: VerifyTlsPinModalProps) {
  const [probing, setProbing] = useState(false)
  const [saving, setSaving] = useState(false)
  const [probe, setProbe] = useState<ProbeServerResult | null>(null)
  const [error, setError] = useState<string | null>(null)

  const runProbe = useCallback(async (url: string) => {
    setProbing(true)
    setError(null)
    try {
      const res = await desktopApi.probeServer(url)
      setProbe(res)
    } catch (e) {
      setError(sentenceCaseError(e))
    } finally {
      setProbing(false)
    }
  }, [])

  useEffect(() => {
    if (server) {
      setProbe(null)
      void runProbe(server.url)
    }
  }, [runProbe, server])

  async function applyPin(nextPin: string | null) {
    if (!server) return
    setSaving(true)
    setError(null)
    try {
      const updated = await desktopApi.updateServerTlsPin(server.id, nextPin)
      toast.success(
        nextPin
          ? `Updated pinned TLS certificate for ${server.name}`
          : `Switched ${server.name} to standard CA trust`,
      )
      onUpdated(updated)
      onClose()
    } catch (e) {
      setError(sentenceCaseError(e))
    } finally {
      setSaving(false)
    }
  }

  const newFp = probe?.tls.fingerprint_sha256 ?? null
  const trustedByRoots = Boolean(probe?.tls.trusted_by_roots)
  const verifyCmd = server
    ? `openssl s_client -connect ${hostPortFromUrl(server.url)} </dev/null 2>/dev/null | openssl x509 -noout -fingerprint -sha256`
    : ''

  return (
    <Dialog
      open={Boolean(server)}
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
    >
      <DialogContent size="lg">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2.5 pr-8">
            <ShieldAlert className="size-4.5 text-fail" />
            Verify Server TLS Certificate
          </DialogTitle>
          <DialogDescription>
            {server
              ? `${server.name} (${server.url}) presented a different TLS certificate than the one pinned on this machine.`
              : ''}
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-4">
          {error && (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerDescription>{error}</BannerDescription>
            </Banner>
          )}

          <Banner status="warning" contrast="high" size="compact" icon={ShieldAlert}>
            <BannerTitle>Confirm this change before re-pinning</BannerTitle>
            <BannerDescription>
              Internal CA leaf certificates rotate periodically, but an unexpected change can also
              indicate network interception. Compare the new SHA-256 fingerprint against the host.
            </BannerDescription>
          </Banner>

          {server?.pinned_tls_sha256 && (
            <TlsFingerprintCard
              label="Previously pinned SHA-256"
              fingerprint={server.pinned_tls_sha256}
              tone="muted"
            />
          )}

          {probing && !probe ? (
            <div className="rounded-lg border border-border bg-surface p-3.5">
              <div className="mb-1.5 text-caption font-medium text-muted-foreground">
                Presented certificate SHA-256
              </div>
              <div className="font-mono text-caption text-muted-foreground">
                Inspecting server certificate…
              </div>
            </div>
          ) : (
            <TlsFingerprintCard
              label="Presented certificate SHA-256"
              fingerprint={newFp}
              verifyCommand={verifyCmd || undefined}
              actions={
                server ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="compact"
                    leadingIcon={RefreshCw}
                    loading={probing}
                    onClick={() => void runProbe(server.url)}
                  >
                    Re-probe
                  </Button>
                ) : undefined
              }
            />
          )}

          <DialogFooter className="justify-between">
            <Button type="button" variant="ghost" onClick={onClose}>
              Cancel
            </Button>
            <div className="flex items-center gap-2">
              {trustedByRoots && (
                <Button
                  type="button"
                  variant="secondary"
                  loading={saving}
                  onClick={() => void applyPin(null)}
                >
                  Use Standard CA Trust
                </Button>
              )}
              <Button
                type="button"
                variant="primary"
                leadingIcon={ShieldCheck}
                loading={saving}
                disabled={probing || !newFp}
                onClick={() => void applyPin(newFp)}
              >
                Trust &amp; Update Pin
              </Button>
            </div>
          </DialogFooter>
        </div>
      </DialogContent>
    </Dialog>
  )
}
