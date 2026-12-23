import { ExternalLink, GitBranch, Loader2, X } from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { toast } from '@hoplet/ui/toast'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { Field, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { desktopApi } from '@/lib/ipc'
import type { GithubStatus } from '@/lib/types'

interface GithubConnectPanelProps {
  serverId: string
  serverUrl?: string
  compact?: boolean
  onConnected: (status: GithubStatus) => void
  onUseGitUrl?: () => void
}

function isLegacySessionOnlyError(msg: string): boolean {
  return /sign in to the dashboard to connect a github app/i.test(msg)
}

export function GithubConnectPanel({
  serverId,
  serverUrl,
  compact = false,
  onConnected,
  onUseGitUrl,
}: GithubConnectPanelProps) {
  const [organization, setOrganization] = useState('')
  const [connecting, setConnecting] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const dashboardGithubUrl = serverUrl
    ? `${serverUrl.replace(/\/$/, '')}/settings/github`
    : null
  const legacyServerError = error ? isLegacySessionOnlyError(error) : false

  async function runConnect() {
    setError(null)
    setConnecting(true)
    try {
      const status = await desktopApi.connectGithubApp(serverId, organization)
      toast.success('GitHub App connected', {
        description: status.app
          ? `Connected ${status.app.name} (${status.app.owner}). Install it on your repositories to deploy.`
          : undefined,
      })
      onConnected(status)
    } catch (err) {
      const msg = String(err)
      if (!msg.toLowerCase().includes('cancelled')) {
        setError(msg)
      }
    } finally {
      setConnecting(false)
    }
  }

  function handleConnect(e: FormEvent) {
    e.preventDefault()
    void runConnect()
  }

  async function handleCancel() {
    await desktopApi.cancelGithubConnect()
    setConnecting(false)
  }

  if (compact) {
    return (
      <div className="space-y-3.5 rounded-xl border border-border/80 bg-surface/60 p-4">
        <div className="flex items-start justify-between gap-3">
          <div>
            <div className="flex items-center gap-2 text-body font-medium text-foreground">
              <GitBranch className="size-4 text-primary" />
              Connect a GitHub account to this server
            </div>
            <p className="mt-1 text-caption leading-relaxed text-muted-foreground">
              Creates a private GitHub App owned by your account or organization so you can pick
              private repositories, list branches, and deploy automatically on push.
            </p>
          </div>
        </div>

        {error && (
          <Banner
            role="alert"
            status="error"
            contrast="high"
            size="compact"
            dismissible
            onDismiss={() => setError(null)}
          >
            <BannerTitle>
              {legacyServerError
                ? 'Server update needed for in-app GitHub connect'
                : 'Could not connect GitHub'}
            </BannerTitle>
            <BannerDescription>
              {legacyServerError
                ? 'This server is running an older hoplet-server version that only accepts browser sessions for GitHub App setup. Update hoplet-server to connect directly from Hoplet Desktop, or connect once in the web dashboard.'
                : error}
            </BannerDescription>
            {legacyServerError && dashboardGithubUrl && (
              <BannerActions>
                <BannerAction
                  variant="primary"
                  onClick={() => void desktopApi.openExternalUrl(dashboardGithubUrl)}
                >
                  Open Web Dashboard
                </BannerAction>
              </BannerActions>
            )}
          </Banner>
        )}

        {connecting ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-primary/30 bg-primary/8 px-3.5 py-3">
            <div className="flex items-center gap-2.5 text-body text-foreground">
              <Loader2 className="size-4 shrink-0 animate-spin text-primary" />
              <span>Finish creating the GitHub App in your browser…</span>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="compact"
              leadingIcon={X}
              onClick={() => void handleCancel()}
            >
              Cancel
            </Button>
          </div>
        ) : (
          <div className="flex flex-wrap items-end gap-2.5">
            <Field className="min-w-[200px] flex-1">
              <FieldLabel htmlFor="gh-connect-org-compact">
                GitHub Organization <span className="opacity-70">(optional)</span>
              </FieldLabel>
              <Input
                id="gh-connect-org-compact"
                size="compact"
                type="text"
                spellCheck={false}
                value={organization}
                onChange={(e) => setOrganization(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault()
                    void runConnect()
                  }
                }}
                placeholder="Personal account if empty"
                autoComplete="off"
              />
            </Field>
            <Button
              type="button"
              variant="primary"
              size="compact"
              leadingIcon={ExternalLink}
              onClick={() => void runConnect()}
            >
              Connect GitHub
            </Button>
            {onUseGitUrl && (
              <Button type="button" variant="tertiary" size="compact" onClick={onUseGitUrl}>
                Use Git URL instead
              </Button>
            )}
          </div>
        )}
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-5">
      {error && (
        <Banner
          role="alert"
          status="error"
          contrast="high"
          dismissible
          onDismiss={() => setError(null)}
        >
          <BannerTitle>
            {legacyServerError
              ? 'Server update needed for in-app GitHub connect'
              : 'Could not connect GitHub'}
          </BannerTitle>
          <BannerDescription>
            {legacyServerError
              ? 'This server is running an older hoplet-server build that only accepts web dashboard sessions for GitHub App setup. Upgrade and restart hoplet-server on the host to connect directly from Hoplet Desktop, or connect once in the web dashboard and refresh.'
              : error}
          </BannerDescription>
          {legacyServerError && dashboardGithubUrl && (
            <BannerActions>
              <BannerAction
                variant="primary"
                onClick={() => void desktopApi.openExternalUrl(dashboardGithubUrl)}
              >
                Open Web Dashboard
              </BannerAction>
            </BannerActions>
          )}
        </Banner>
      )}

      <div className="space-y-4">
        <p className="text-body leading-relaxed text-muted-foreground">
          Opens GitHub in your browser to register a private App with read-only code and push
          webhook permissions. Once installed on your repositories, you can pick branches and
          auto-deploy on push from Hoplet Desktop.
        </p>

        <form onSubmit={handleConnect} className="space-y-3 border-t border-border/80 pt-4">
          {connecting ? (
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-primary/30 bg-primary/8 px-3.5 py-3">
              <div className="min-w-0">
                <div className="flex items-center gap-2 text-body font-medium text-foreground">
                  <Loader2 className="size-4 shrink-0 animate-spin text-primary" />
                  Waiting for GitHub callback…
                </div>
                <p className="mt-0.5 text-caption text-muted-foreground">
                  Complete the form in your browser. Hoplet Desktop will capture the callback
                  automatically.
                </p>
              </div>
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                leadingIcon={X}
                onClick={() => void handleCancel()}
              >
                Cancel
              </Button>
            </div>
          ) : (
            <div className="flex flex-col gap-3 sm:flex-row sm:items-end">
              <Field className="min-w-0 flex-1">
                <FieldLabel htmlFor="gh-connect-org">
                  GitHub Organization <span className="opacity-70">(optional)</span>
                </FieldLabel>
                <Input
                  id="gh-connect-org"
                  type="text"
                  value={organization}
                  onChange={(e) => setOrganization(e.target.value)}
                  placeholder="Personal account if empty"
                  autoComplete="off"
                />
              </Field>
              <Button
                type="submit"
                variant="primary"
                leadingIcon={ExternalLink}
                className="shrink-0"
              >
                Create &amp; Connect GitHub App
              </Button>
            </div>
          )}
        </form>
      </div>
    </div>
  )
}
