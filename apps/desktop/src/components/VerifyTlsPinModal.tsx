import { Copy, RefreshCw, ShieldAlert, ShieldCheck } from 'lucide-react'
import { useCallback, useEffect, useState } from 'react'
import { toast } from 'sonner'
import { Banner, BannerDescription, BannerTitle } from '@rig/ui/banner'
import { Button } from '@rig/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@rig/ui/dialog'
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
            <div className="rounded-lg border border-border bg-surface p-3.5">
              <div className="mb-1.5 text-[11.5px] font-medium tracking-wider text-muted-foreground uppercase">
                Previously Pinned SHA-256
              </div>
              <div className="overflow-x-auto font-mono text-[12px] leading-relaxed text-muted-foreground">
                {formatFingerprintRows(server.pinned_tls_sha256).map((row) => (
                  <div key={row} className="whitespace-nowrap">
                    {row}
                  </div>
                ))}
              </div>
            </div>
          )}

          <div className="rounded-lg border border-border bg-surface p-3.5">
            <div className="mb-1.5 flex items-center justify-between gap-2">
              <span className="text-[11.5px] font-medium tracking-wider text-muted-foreground uppercase">
                Presented Certificate SHA-256
              </span>
              <div className="flex items-center gap-1">
                {newFp && (
                  <Button
                    type="button"
                    variant="ghost"
                    size="compact"
                    leadingIcon={Copy}
                    onClick={() => {
                      void navigator.clipboard.writeText(newFp)
                      toast.success('Copied SHA-256 fingerprint')
                    }}
                  >
                    Copy
                  </Button>
                )}
                {server && (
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
                )}
              </div>
            </div>
            {probing && !probe ? (
              <div className="font-mono text-[12px] text-muted-foreground">
                Inspecting server certificate…
              </div>
            ) : (
              <div className="overflow-x-auto font-mono text-[12.5px] leading-relaxed text-ok">
                {formatFingerprintRows(newFp).map((row) => (
                  <div key={row} className="whitespace-nowrap">
                    {row}
                  </div>
                ))}
              </div>
            )}
          </div>

          {verifyCmd && (
            <div className="flex items-center justify-between gap-2 rounded-lg border border-border/80 bg-surface/60 px-3 py-2 text-[11.5px] text-muted-foreground">
              <code className="min-w-0 flex-1 truncate font-mono text-foreground">{verifyCmd}</code>
              <Button
                type="button"
                variant="ghost"
                size="icon-compact"
                aria-label="Copy OpenSSL verification command"
                onClick={() => {
                  void navigator.clipboard.writeText(verifyCmd)
                  toast.success('Copied verification command')
                }}
              >
                <Copy />
              </Button>
            </div>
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
