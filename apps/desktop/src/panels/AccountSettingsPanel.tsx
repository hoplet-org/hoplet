import { useQuery, useQueryClient } from '@tanstack/react-query'
import { save as saveDialog } from '@tauri-apps/plugin-dialog'
import {
  CheckCircle2,
  Copy,
  Download,
  Globe,
  KeyRound,
  Lock,
  Pencil,
  Plus,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
} from 'lucide-react'
import { useEffect, useRef, useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { Panel } from '@rig/ui/app/page'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@rig/ui/banner'
import { Button } from '@rig/ui/button'
import { ConfirmDialog } from '@rig/ui/confirm-dialog'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@rig/ui/dialog'
import { Field, FieldDescription, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { PasswordInput } from '@rig/ui/password-input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@rig/ui/select'
import { ImagePicker } from '../components/ImagePicker'
import { UserAvatar } from '../components/MediaImage'
import { relativeTime, sentenceCaseError } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { ApiToken, CreatedApiToken, Me, Role, TotpEnrollment } from '@/lib/types'

const ALL_ROLES: { value: Role; label: string; rank: number }[] = [
  { value: 'viewer', label: 'Viewer', rank: 0 },
  { value: 'developer', label: 'Developer', rank: 1 },
  { value: 'admin', label: 'Admin', rank: 2 },
  { value: 'owner', label: 'Owner', rank: 3 },
]

function allowedRolesFor(role: Role | undefined): { value: Role; label: string }[] {
  const maxRank = ALL_ROLES.find((r) => r.value === role)?.rank ?? 0
  return ALL_ROLES.filter((r) => r.rank <= maxRank)
}

function isExpired(iso?: string | null): boolean {
  if (!iso) return false
  const ts = Date.parse(iso)
  return !Number.isNaN(ts) && ts < Date.now()
}

function formatSessionAgent(ua?: string | null): string {
  if (!ua) return 'Browser session'
  const browser = ua.includes('Edg/')
    ? 'Edge'
    : ua.includes('Firefox/')
      ? 'Firefox'
      : ua.includes('Chrome/')
        ? 'Chrome'
        : ua.includes('Safari/')
          ? 'Safari'
          : 'Browser'
  const os =
    ua.includes('Macintosh') || ua.includes('Mac OS')
      ? 'macOS'
      : ua.includes('Windows')
        ? 'Windows'
        : ua.includes('Android')
          ? 'Android'
          : ua.includes('iPhone') || ua.includes('iPad')
            ? 'iOS'
            : ua.includes('Linux')
              ? 'Linux'
              : ''
  return os ? `${browser} on ${os}` : browser
}

interface AccountSettingsPanelProps {
  serverId: string
  serverName: string
  serverUrl: string
  me: Me | null | undefined
  tokens: ApiToken[]
  onChanged: () => void
}

export function AccountSettingsPanel({
  serverId,
  serverName,
  serverUrl,
  me,
  tokens,
  onChanged,
}: AccountSettingsPanelProps) {
  const qc = useQueryClient()
  const [profileOpen, setProfileOpen] = useState(false)
  const [passwordOpen, setPasswordOpen] = useState(false)
  const [totpDialog, setTotpDialog] = useState<'enable' | 'disable' | 'regenerate' | null>(null)
  const [createTokenOpen, setCreateTokenOpen] = useState(false)
  const [createdToken, setCreatedToken] = useState<CreatedApiToken | null>(null)
  const [revokingSessionId, setRevokingSessionId] = useState<string | null>(null)
  const [confirmState, setConfirmState] = useState<{
    title: string
    description: string
    target?: string
    confirmLabel: string
    tone: 'danger' | 'warning'
    action: () => void | Promise<void>
  } | null>(null)

  const totpQuery = useQuery({
    queryKey: ['desktop', serverId, 'totp-status'],
    queryFn: () => desktopApi.getTotpStatus(serverId),
    enabled: Boolean(me),
  })

  const sessionsQuery = useQuery({
    queryKey: ['desktop', serverId, 'sessions'],
    queryFn: () => desktopApi.listSessions(serverId),
    enabled: Boolean(me),
  })

  const totp = totpQuery.data
  const sessions = sessionsQuery.data ?? []

  function refreshAll() {
    void totpQuery.refetch()
    void sessionsQuery.refetch()
    void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'me'] })
    void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'settings'] })
    onChanged()
  }

  async function handleRevokeSession(sessionId: string) {
    setRevokingSessionId(sessionId)
    try {
      await desktopApi.revokeSession(serverId, sessionId)
      toast.success('Browser session signed out')
      void sessionsQuery.refetch()
    } catch (err) {
      toast.error(sentenceCaseError(err))
    } finally {
      setRevokingSessionId(null)
    }
  }

  return (
    <div className="space-y-4">
      {/* Profile & Avatar */}
      <Panel flush>
        <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3.5">
          {me ? (
            <div className="flex min-w-0 items-center gap-3.5">
              <UserAvatar
                serverId={serverId}
                name={me.user.name}
                avatarUrl={me.user.avatar_url}
                className="size-11 shrink-0 text-[15px]"
              />
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="truncate text-[14.5px] font-semibold text-foreground">
                    {me.user.name}
                  </span>
                  <Badge variant="solid" color="emerald" size="compact" className="capitalize">
                    {me.role}
                  </Badge>
                </div>
                <div className="mt-0.5 truncate font-mono text-[12px] text-muted-foreground">
                  {me.user.email}
                </div>
              </div>
            </div>
          ) : (
            <div className="flex items-center gap-3.5">
              <div className="size-11 animate-pulse rounded-full bg-muted" />
              <div className="space-y-1.5">
                <div className="h-3.5 w-32 animate-pulse rounded bg-muted" />
                <div className="h-3 w-44 animate-pulse rounded bg-muted/70" />
              </div>
            </div>
          )}

          <Button
            type="button"
            variant="secondary"
            size="compact"
            leadingIcon={Pencil}
            disabled={!me}
            onClick={() => setProfileOpen(true)}
          >
            Edit Profile
          </Button>
        </div>
      </Panel>

      {/* Password & 2FA Security */}
      <Panel
        title={
          <>
            <Lock className="size-4 text-primary" />
            Security
          </>
        }
        flush
      >
        <div className="divide-y divide-border/80">
          <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3.5">
            <div className="min-w-0">
              <div className="text-[13.5px] font-medium text-foreground">Password</div>
              <div className="mt-0.5 text-[12px] text-muted-foreground">
                Signs out browser sessions; paired desktop devices stay connected.
              </div>
            </div>
            <Button
              type="button"
              variant="tertiary"
              size="compact"
              leadingIcon={KeyRound}
              disabled={!me}
              onClick={() => setPasswordOpen(true)}
            >
              Change Password
            </Button>
          </div>

          <div className="space-y-3 px-4 py-3.5">
            <div className="flex flex-wrap items-center justify-between gap-4">
              <div className="min-w-0">
                <div className="flex items-center gap-2 text-[13.5px] font-medium text-foreground">
                  {totp?.enabled ? (
                    <ShieldCheck className="size-4 text-ok" />
                  ) : (
                    <ShieldAlert className="size-4 text-warn" />
                  )}
                  <span>Two-Factor Authentication (TOTP)</span>
                  {totp?.enabled && (
                    <Badge variant="dot" color="emerald" size="compact">
                      Enabled
                    </Badge>
                  )}
                </div>
                <div className="mt-0.5 text-[12px] text-muted-foreground tabular-nums">
                  {totpQuery.isPending
                    ? 'Checking status…'
                    : totp?.enabled
                      ? `${totp.enabled_at ? `Active since ${relativeTime(totp.enabled_at)} · ` : ''}${totp.recovery_codes_left} recovery ${totp.recovery_codes_left === 1 ? 'code' : 'codes'} left`
                      : 'Off · Require an authenticator code on browser sign-ins and password pairings.'}
                </div>
              </div>

              {totp?.enabled ? (
                <div className="flex flex-wrap items-center gap-2">
                  <Button
                    type="button"
                    variant="tertiary"
                    size="compact"
                    leadingIcon={RefreshCw}
                    onClick={() => setTotpDialog('regenerate')}
                  >
                    New Recovery Codes
                  </Button>
                  <Button
                    type="button"
                    variant="destructive"
                    size="compact"
                    onClick={() => setTotpDialog('disable')}
                  >
                    Turn Off 2FA
                  </Button>
                </div>
              ) : (
                <Button
                  type="button"
                  variant="primary"
                  size="compact"
                  leadingIcon={ShieldCheck}
                  disabled={!me || totpQuery.isPending}
                  onClick={() => setTotpDialog('enable')}
                >
                  Enable 2FA
                </Button>
              )}
            </div>

            {totp?.enabled && totp.recovery_codes_left <= 2 && (
              <Banner status="warning" contrast="high" size="compact">
                <BannerDescription>
                  Low on recovery codes — generate a fresh set so you do not lose access if your
                  authenticator device is unavailable.
                </BannerDescription>
              </Banner>
            )}
          </div>
        </div>
      </Panel>

      {/* Active Browser Sessions */}
      <Panel
        title={
          <>
            <Globe className="size-4 text-primary" />
            <span className="tabular-nums">
              Active Browser Sessions{sessionsQuery.data ? ` (${sessions.length})` : ''}
            </span>
          </>
        }
        flush
      >
        <div className="divide-y divide-border/80 text-[13.5px]">
          {sessionsQuery.isPending ? (
            <div className="px-4 py-4 text-[13px] text-muted-foreground">Loading sessions…</div>
          ) : sessionsQuery.isError ? (
            <div className="px-4 py-4 text-[13px] text-fail">
              {sentenceCaseError(sessionsQuery.error)}
            </div>
          ) : sessions.length === 0 ? (
            <div className="px-4 py-6 text-[13px] text-muted-foreground">
              No active browser sessions.
            </div>
          ) : (
            sessions.map((s) => (
              <div
                key={s.id}
                className="flex items-center justify-between gap-3 px-4 py-3"
              >
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="truncate font-medium text-foreground">
                      {formatSessionAgent(s.user_agent)}
                    </span>
                    {s.current && (
                      <Badge variant="solid" color="emerald" size="compact">
                        Current
                      </Badge>
                    )}
                  </div>
                  <div className="mt-0.5 truncate text-[12px] text-muted-foreground tabular-nums">
                    {s.ip ? <span className="font-mono">{s.ip} · </span> : null}
                    Active {relativeTime(s.last_active_at ?? s.created_at)} · Signed in{' '}
                    {relativeTime(s.created_at)}
                  </div>
                </div>
                {!s.current && (
                  <Button
                    type="button"
                    variant="ghost"
                    size="compact"
                    leadingIcon={Trash2}
                    loading={revokingSessionId === s.id}
                    onClick={() => void handleRevokeSession(s.id)}
                    className="text-muted-foreground hover:text-fail"
                  >
                    Revoke
                  </Button>
                )}
              </div>
            ))
          )}
        </div>
      </Panel>

      {/* Personal API & CLI Tokens */}
      <Panel
        title={
          <>
            <KeyRound className="size-4 text-busy" />
            <span className="tabular-nums">Personal API &amp; CLI Tokens ({tokens.length})</span>
          </>
        }
        actions={
          <Button
            type="button"
            variant="secondary"
            size="compact"
            leadingIcon={Plus}
            disabled={!me}
            onClick={() => setCreateTokenOpen(true)}
          >
            New Token
          </Button>
        }
        flush
      >
        <div className="divide-y divide-border/80 text-[13.5px]">
          {tokens.length === 0 ? (
            <div className="px-4 py-6 text-[13px] text-muted-foreground">
              No personal API tokens yet. Create one for CI pipelines, the CLI, or MCP clients.
            </div>
          ) : (
            tokens.map((tok) => {
              const expired = isExpired(tok.expires_at)
              return (
                <div
                  key={tok.id}
                  className="flex items-center justify-between gap-3 px-4 py-3"
                >
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate font-medium text-foreground">{tok.name}</span>
                      <Badge variant="solid" color="gray" size="compact" className="capitalize">
                        {tok.role}
                      </Badge>
                      {expired && (
                        <Badge variant="solid" color="amber" size="compact">
                          Expired
                        </Badge>
                      )}
                    </div>
                    <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[12px] text-muted-foreground tabular-nums">
                      <span className="font-mono">{tok.prefix}…</span>
                      <span>·</span>
                      <span>
                        Last used{' '}
                        {tok.last_used_at ? relativeTime(tok.last_used_at) : 'Never'}
                        {tok.last_ip ? ` (${tok.last_ip})` : ''}
                      </span>
                      <span>·</span>
                      <span>
                        {expired
                          ? 'Expired'
                          : `Expires ${tok.expires_at ? relativeTime(tok.expires_at) : 'Never'}`}
                      </span>
                    </div>
                  </div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-compact"
                    aria-label={`Revoke token ${tok.name}`}
                    onClick={() =>
                      setConfirmState({
                        title: 'Revoke API Token',
                        description:
                          'Permanently invalidates this token. Any CLI, MCP server, or CI workflow using it will fail to authenticate.',
                        target: `${tok.name} (${tok.prefix}…)`,
                        confirmLabel: 'Revoke Token',
                        tone: 'danger',
                        action: async () => {
                          try {
                            await desktopApi.revokeToken(serverId, tok.id)
                            toast.success(`Revoked token ${tok.name}`)
                            refreshAll()
                          } catch (e) {
                            toast.error(sentenceCaseError(e))
                          }
                        },
                      })
                    }
                    title="Revoke token"
                    className="text-muted-foreground hover:text-fail"
                  >
                    <Trash2 />
                  </Button>
                </div>
              )
            })
          )}
        </div>
      </Panel>

      {/* Edit Profile Dialog */}
      {me && (
        <EditProfileDialog
          open={profileOpen}
          serverId={serverId}
          me={me}
          onClose={() => setProfileOpen(false)}
          onSaved={refreshAll}
        />
      )}

      {/* Change Password Dialog */}
      <ChangePasswordDialog
        open={passwordOpen}
        serverId={serverId}
        onClose={() => setPasswordOpen(false)}
        onChanged={refreshAll}
      />

      {/* Enable TOTP Wizard Dialog */}
      <EnableTotpDialog
        open={totpDialog === 'enable'}
        serverId={serverId}
        serverName={serverName}
        onClose={() => setTotpDialog(null)}
        onComplete={refreshAll}
      />

      {/* Disable or Regenerate TOTP Dialog */}
      <ManageTotpDialog
        mode={totpDialog === 'disable' || totpDialog === 'regenerate' ? totpDialog : null}
        serverId={serverId}
        serverName={serverName}
        onClose={() => setTotpDialog(null)}
        onComplete={refreshAll}
      />

      {/* Create Personal API Token Dialog */}
      {me && (
        <CreateApiTokenDialog
          open={createTokenOpen}
          serverId={serverId}
          myRole={me.role}
          onClose={() => setCreateTokenOpen(false)}
          onCreated={(created) => {
            setCreatedToken(created)
            refreshAll()
          }}
        />
      )}

      {/* One-time Created Token Secret Dialog */}
      <TokenSecretDialog
        created={createdToken}
        serverUrl={serverUrl}
        onClose={() => setCreatedToken(null)}
      />

      {confirmState && (
        <ConfirmDialog
          open={Boolean(confirmState)}
          onOpenChange={(open) => {
            if (!open) setConfirmState(null)
          }}
          title={confirmState.title}
          description={confirmState.description}
          target={confirmState.target}
          confirmLabel={confirmState.confirmLabel}
          tone={confirmState.tone}
          onConfirm={async () => {
            const act = confirmState.action
            setConfirmState(null)
            await act()
          }}
        />
      )}
    </div>
  )
}

function EditProfileDialog({
  open,
  serverId,
  me,
  onClose,
  onSaved,
}: {
  open: boolean
  serverId: string
  me: Me
  onClose: () => void
  onSaved: () => void
}) {
  const [name, setName] = useState(me.user.name)
  const [avatarUrl, setAvatarUrl] = useState<string | null | undefined>(me.user.avatar_url)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const wasOpenRef = useRef(false)

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      setName(me.user.name)
      setAvatarUrl(me.user.avatar_url)
      setError(null)
    } else if (open) {
      setAvatarUrl(me.user.avatar_url)
    }
    wasOpenRef.current = open
  }, [open, me.user.name, me.user.avatar_url])

  async function saveName(e: FormEvent) {
    e.preventDefault()
    const trimmed = name.trim()
    if (!trimmed || trimmed === me.user.name) return
    setSaving(true)
    setError(null)
    try {
      await desktopApi.updateProfile(serverId, { name: trimmed })
      toast.success('Profile updated')
      onSaved()
      onClose()
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent size="lg">
        <DialogHeader>
          <DialogTitle>Edit Profile</DialogTitle>
          <DialogDescription>
            Update your display name or pick a preset, uploaded photo, or image URL.
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-5">
          {error && (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerDescription>{error}</BannerDescription>
            </Banner>
          )}

          <div className="flex items-center gap-4 rounded-xl border border-border/80 bg-surface/60 p-3.5">
            <UserAvatar
              serverId={serverId}
              name={name || me.user.name}
              avatarUrl={avatarUrl}
              className="size-14 text-[18px]"
            />
            <div className="min-w-0">
              <div className="truncate text-[14.5px] font-semibold text-foreground">
                {name || me.user.name}
              </div>
              <div className="truncate font-mono text-[12px] text-muted-foreground">
                {me.user.email}
              </div>
            </div>
          </div>

          <ImagePicker
            presets
            square
            currentUrl={avatarUrl}
            busy={saving}
            onUpload={async (contentType, dataBase64) => {
              const updated = await desktopApi.uploadAvatar(serverId, {
                content_type: contentType,
                data_base64: dataBase64,
              })
              setAvatarUrl(updated.avatar_url)
              toast.success('Avatar uploaded')
              onSaved()
            }}
            onSelectUrl={async (url) => {
              const updated = await desktopApi.updateProfile(serverId, { avatar_url: url })
              setAvatarUrl(updated.avatar_url)
              toast.success('Avatar updated')
              onSaved()
            }}
            onReset={async () => {
              const updated = await desktopApi.deleteAvatar(serverId)
              setAvatarUrl(updated.avatar_url)
              toast.success('Avatar reset to initials')
              onSaved()
            }}
          />

          <form onSubmit={saveName} className="space-y-4 border-t border-border/80 pt-4">
            <Field>
              <FieldLabel htmlFor="acct-name">Display Name</FieldLabel>
              <Input
                id="acct-name"
                type="text"
                required
                maxLength={80}
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
            </Field>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={onClose}>
                Close
              </Button>
              <Button
                type="submit"
                variant="primary"
                loading={saving}
                disabled={!name.trim() || name.trim() === me.user.name}
              >
                Save Name
              </Button>
            </DialogFooter>
          </form>
        </div>
      </DialogContent>
    </Dialog>
  )
}

function ChangePasswordDialog({
  open,
  serverId,
  onClose,
  onChanged,
}: {
  open: boolean
  serverId: string
  onClose: () => void
  onChanged: () => void
}) {
  const [currentPassword, setCurrentPassword] = useState('')
  const [newPassword, setNewPassword] = useState('')
  const [confirmPassword, setConfirmPassword] = useState('')
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!open) return
    setCurrentPassword('')
    setNewPassword('')
    setConfirmPassword('')
    setError(null)
  }, [open])

  async function handleSubmit(e: FormEvent) {
    e.preventDefault()
    if (newPassword.length < 10) {
      setError('New password must be at least 10 characters.')
      return
    }
    if (newPassword !== confirmPassword) {
      setError('New passwords do not match.')
      return
    }
    setSaving(true)
    setError(null)
    try {
      await desktopApi.changePassword(serverId, {
        current_password: currentPassword,
        new_password: newPassword,
      })
      toast.success('Password changed')
      onChanged()
      onClose()
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Change Password</DialogTitle>
          <DialogDescription>
            Enter your current password and choose a new password of at least 10 characters.
          </DialogDescription>
        </DialogHeader>
        <form onSubmit={handleSubmit} className="space-y-4">
          {error && (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerDescription>{error}</BannerDescription>
            </Banner>
          )}
          <Field>
            <FieldLabel htmlFor="pw-current">Current Password</FieldLabel>
            <PasswordInput
              id="pw-current"
              required
              autoFocus
              autoComplete="current-password"
              value={currentPassword}
              onChange={(e) => setCurrentPassword(e.target.value)}
            />
          </Field>
          <Field>
            <FieldLabel htmlFor="pw-new">New Password</FieldLabel>
            <PasswordInput
              id="pw-new"
              required
              minLength={10}
              autoComplete="new-password"
              value={newPassword}
              onChange={(e) => setNewPassword(e.target.value)}
            />
            <FieldDescription>Minimum 10 characters.</FieldDescription>
          </Field>
          <Field>
            <FieldLabel htmlFor="pw-confirm">Confirm New Password</FieldLabel>
            <PasswordInput
              id="pw-confirm"
              required
              minLength={10}
              autoComplete="new-password"
              value={confirmPassword}
              onChange={(e) => setConfirmPassword(e.target.value)}
            />
          </Field>
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" loading={saving}>
              Update Password
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function RecoveryCodesBlock({
  codes,
  serverName,
}: {
  codes: string[]
  serverName: string
}) {
  const joined = codes.join('\n')

  async function saveToFile() {
    const slug = serverName.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'rig'
    const dest = await saveDialog({
      defaultPath: `${slug}-recovery-codes.txt`,
      filters: [{ name: 'Text File', extensions: ['txt'] }],
      title: 'Save Rig Recovery Codes',
    })
    if (!dest) return
    try {
      const content = `# Rig 2FA Recovery Codes (${serverName})\n# Each code can be used once.\n\n${joined}\n`
      await desktopApi.saveTextFile(dest, content)
      toast.success(`Saved recovery codes to ${dest}`)
    } catch (err) {
      toast.error(String(err))
    }
  }

  return (
    <div className="space-y-3">
      <Banner status="warning" contrast="high" size="compact">
        <BannerTitle>Save these recovery codes now</BannerTitle>
        <BannerDescription>
          Each code works once if you lose access to your authenticator app. They will not be shown
          again.
        </BannerDescription>
      </Banner>
      <div className="grid grid-cols-2 gap-2 rounded-xl border border-border/80 bg-surface p-3.5 font-mono text-[13px] text-foreground">
        {codes.map((c) => (
          <div key={c} className="rounded bg-card px-2.5 py-1.5 text-center select-all">
            {c}
          </div>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="secondary"
          size="compact"
          leadingIcon={Copy}
          onClick={() => {
            void navigator.clipboard.writeText(joined)
            toast.success('Copied all recovery codes')
          }}
        >
          Copy All
        </Button>
        <Button
          type="button"
          variant="tertiary"
          size="compact"
          leadingIcon={Download}
          onClick={() => void saveToFile()}
        >
          Save as .txt…
        </Button>
      </div>
    </div>
  )
}

function EnableTotpDialog({
  open,
  serverId,
  serverName,
  onClose,
  onComplete,
}: {
  open: boolean
  serverId: string
  serverName: string
  onClose: () => void
  onComplete: () => void
}) {
  const [step, setStep] = useState<'password' | 'scan' | 'codes'>('password')
  const [password, setPassword] = useState('')
  const [enrollment, setEnrollment] = useState<TotpEnrollment | null>(null)
  const [code, setCode] = useState('')
  const [codes, setCodes] = useState<string[]>([])
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!open) return
    setStep('password')
    setPassword('')
    setEnrollment(null)
    setCode('')
    setCodes([])
    setError(null)
  }, [open])

  async function startSetup(e: FormEvent) {
    e.preventDefault()
    setBusy(true)
    setError(null)
    try {
      const res = await desktopApi.totpSetup(serverId, password)
      setEnrollment(res)
      setStep('scan')
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setBusy(false)
    }
  }

  async function verifyCode(e: FormEvent) {
    e.preventDefault()
    setBusy(true)
    setError(null)
    try {
      const normalized = code.trim().replace(/[\s-]+/g, '')
      const res = await desktopApi.totpEnable(serverId, normalized)
      setCodes(res.codes)
      setStep('codes')
      toast.success('Two-factor authentication enabled')
      onComplete()
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => !next && step !== 'codes' && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <ShieldCheck className="size-4 text-primary" />
            {step === 'password'
              ? 'Confirm Your Password'
              : step === 'scan'
                ? 'Scan QR Code'
                : 'Two-Factor Enabled'}
          </DialogTitle>
          <DialogDescription>
            {step === 'password'
              ? 'Confirm your password to generate a new authenticator secret.'
              : step === 'scan'
                ? 'Scan this QR code in 1Password, Authy, Bitwarden, or Google Authenticator, then enter the 6-digit code.'
                : 'Store your backup recovery codes somewhere safe before closing.'}
          </DialogDescription>
        </DialogHeader>

        {error && (
          <Banner role="alert" status="error" contrast="high" size="compact">
            <BannerDescription>{error}</BannerDescription>
          </Banner>
        )}

        {step === 'password' && (
          <form onSubmit={startSetup} className="space-y-4">
            <Field>
              <FieldLabel htmlFor="totp-pw">Account Password</FieldLabel>
              <PasswordInput
                id="totp-pw"
                required
                autoFocus
                autoComplete="current-password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
              />
            </Field>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" loading={busy} disabled={!password}>
                Continue
              </Button>
            </DialogFooter>
          </form>
        )}

        {step === 'scan' && enrollment && (
          <form onSubmit={verifyCode} className="space-y-4">
            <div className="flex flex-col items-center gap-3 rounded-xl border border-border/80 bg-surface/60 p-4">
              <img
                src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(enrollment.qr_svg)}`}
                alt="QR code for your authenticator app"
                width={176}
                height={176}
                className="size-44 rounded-lg bg-white p-2.5 shadow-sm"
              />
              <div className="flex max-w-full items-center gap-1.5 rounded-md border border-border bg-card px-2.5 py-1 font-mono text-[12px]">
                <span className="truncate select-all">{enrollment.secret}</span>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-compact"
                  aria-label="Copy manual key"
                  onClick={() => {
                    void navigator.clipboard.writeText(enrollment.secret)
                    toast.success('Copied setup key')
                  }}
                >
                  <Copy className="size-3.5" />
                </Button>
              </div>
            </div>
            <Field>
              <FieldLabel htmlFor="totp-verify-code">6-Digit Authenticator Code</FieldLabel>
              <Input
                id="totp-verify-code"
                type="text"
                inputMode="numeric"
                autoComplete="one-time-code"
                required
                autoFocus
                value={code}
                onChange={(e) => setCode(e.target.value)}
                placeholder="123456"
                className="font-mono tracking-widest"
              />
            </Field>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" loading={busy} disabled={code.trim().length < 6}>
                Verify &amp; Enable
              </Button>
            </DialogFooter>
          </form>
        )}

        {step === 'codes' && (
          <div className="space-y-4">
            <RecoveryCodesBlock codes={codes} serverName={serverName} />
            <DialogFooter>
              <Button type="button" variant="primary" leadingIcon={CheckCircle2} onClick={onClose}>
                I&rsquo;ve Saved These Codes
              </Button>
            </DialogFooter>
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}

function ManageTotpDialog({
  mode,
  serverId,
  serverName,
  onClose,
  onComplete,
}: {
  mode: 'disable' | 'regenerate' | null
  serverId: string
  serverName: string
  onClose: () => void
  onComplete: () => void
}) {
  const [password, setPassword] = useState('')
  const [code, setCode] = useState('')
  const [newCodes, setNewCodes] = useState<string[] | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!mode) return
    setPassword('')
    setCode('')
    setNewCodes(null)
    setError(null)
  }, [mode])

  async function handleSubmit(e: FormEvent) {
    e.preventDefault()
    if (!mode) return
    setBusy(true)
    setError(null)
    try {
      if (mode === 'disable') {
        await desktopApi.totpDisable(serverId, password, code.trim())
        toast.success('Two-factor authentication turned off')
        onComplete()
        onClose()
      } else {
        const res = await desktopApi.totpRegenerateRecoveryCodes(serverId, password, code.trim())
        setNewCodes(res.codes)
        toast.success('Generated new recovery codes')
        onComplete()
      }
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog open={Boolean(mode)} onOpenChange={(next) => !next && !newCodes && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            {mode === 'disable' ? 'Turn Off Two-Factor Authentication' : 'Regenerate Recovery Codes'}
          </DialogTitle>
          <DialogDescription>
            {mode === 'disable'
              ? 'Confirm your password and a current authenticator or recovery code to disable 2FA.'
              : 'Your previous recovery codes will stop working immediately once new ones are generated.'}
          </DialogDescription>
        </DialogHeader>

        {newCodes ? (
          <div className="space-y-4">
            <RecoveryCodesBlock codes={newCodes} serverName={serverName} />
            <DialogFooter>
              <Button type="button" variant="primary" leadingIcon={CheckCircle2} onClick={onClose}>
                I&rsquo;ve Saved These Codes
              </Button>
            </DialogFooter>
          </div>
        ) : (
          <form onSubmit={handleSubmit} className="space-y-4">
            {error && (
              <Banner role="alert" status="error" contrast="high" size="compact">
                <BannerDescription>{error}</BannerDescription>
              </Banner>
            )}
            <Field>
              <FieldLabel htmlFor="totp-mgr-pw">Account Password</FieldLabel>
              <PasswordInput
                id="totp-mgr-pw"
                required
                autoFocus
                autoComplete="current-password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="totp-mgr-code">Authenticator or Recovery Code</FieldLabel>
              <Input
                id="totp-mgr-code"
                type="text"
                required
                autoComplete="one-time-code"
                spellCheck={false}
                value={code}
                onChange={(e) => setCode(e.target.value)}
                placeholder="123456 or ABCD-EFGH"
                className="font-mono"
              />
            </Field>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={onClose}>
                Cancel
              </Button>
              <Button
                type="submit"
                variant={mode === 'disable' ? 'destructive' : 'primary'}
                loading={busy}
                disabled={!password || !code.trim()}
              >
                {mode === 'disable' ? 'Turn Off 2FA' : 'Generate New Codes'}
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  )
}

function CreateApiTokenDialog({
  open,
  serverId,
  myRole,
  onClose,
  onCreated,
}: {
  open: boolean
  serverId: string
  myRole: Role
  onClose: () => void
  onCreated: (created: CreatedApiToken) => void
}) {
  const allowed = allowedRolesFor(myRole)
  const defaultRole: Role = allowed.some((r) => r.value === 'developer')
    ? 'developer'
    : (allowed.at(-1)?.value ?? 'viewer')
  const [name, setName] = useState('')
  const [role, setRole] = useState<Role>(defaultRole)
  const [expiryDays, setExpiryDays] = useState('90')
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!open) return
    setName('')
    setRole(defaultRole)
    setExpiryDays('90')
    setError(null)
  }, [open, defaultRole])

  const effectiveRole = allowed.some((r) => r.value === role) ? role : defaultRole

  async function handleSubmit(e: FormEvent) {
    e.preventDefault()
    if (!name.trim()) return
    setSaving(true)
    setError(null)
    try {
      const days = expiryDays.trim() ? Number(expiryDays) : null
      const res = await desktopApi.createToken(serverId, {
        name: name.trim(),
        role: effectiveRole,
        expires_in_days: days && Number.isFinite(days) && days > 0 ? days : null,
      })
      toast.success(`Created API token "${res.token.name}"`)
      onCreated(res)
      onClose()
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Create API / CLI Token</DialogTitle>
          <DialogDescription>
            Generate a personal bearer token for CI pipelines, the Rig CLI, or MCP clients. The
            secret is shown once.
          </DialogDescription>
        </DialogHeader>
        <form onSubmit={handleSubmit} className="space-y-4">
          {error && (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerDescription>{error}</BannerDescription>
            </Banner>
          )}
          <Field>
            <FieldLabel htmlFor="acct-new-token-name">Token name</FieldLabel>
            <Input
              id="acct-new-token-name"
              type="text"
              required
              autoFocus
              maxLength={60}
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="GitHub Actions CI, Laptop CLI…"
            />
          </Field>
          <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
            <Field>
              <FieldLabel>Role</FieldLabel>
              <Select value={effectiveRole} onValueChange={(v) => setRole(v as Role)}>
                <SelectTrigger className="w-full" placeholder="Role" />
                <SelectContent>
                  {allowed.map((r, i) => (
                    <SelectItem key={r.value} index={i} value={r.value}>
                      {r.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel htmlFor="acct-new-token-expiry">Expiry (days)</FieldLabel>
              <Input
                id="acct-new-token-expiry"
                type="number"
                min={1}
                max={3650}
                value={expiryDays}
                onChange={(e) => setExpiryDays(e.target.value)}
                placeholder="Blank = never"
                className="font-mono"
              />
            </Field>
          </div>
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={onClose}>
              Cancel
            </Button>
            <Button
              type="submit"
              variant="primary"
              leadingIcon={Plus}
              loading={saving}
              disabled={!name.trim()}
            >
              Create Token
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function TokenSecretDialog({
  created,
  serverUrl,
  onClose,
}: {
  created: CreatedApiToken | null
  serverUrl: string
  onClose: () => void
}) {
  const secret = created?.secret ?? ''
  const origin = serverUrl.replace(/\/$/, '')
  const cliCmd = `rig login ${origin}`
  const envCmd = `export RIG_URL=${origin} RIG_TOKEN=${secret}`

  return (
    <Dialog open={Boolean(created)} onOpenChange={() => undefined}>
      <DialogContent size="lg">
        <DialogHeader>
          <DialogTitle>Copy your token now</DialogTitle>
          <DialogDescription>
            Shown once for &ldquo;{created?.token.name}&rdquo;. Rig stores only its hash.
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-3.5">
          <div className="space-y-1.5">
            <div className="text-[12px] font-medium text-muted-foreground">Token secret</div>
            <div className="flex items-center gap-2 rounded-lg border border-border bg-surface px-3 py-2">
              <code className="min-w-0 flex-1 break-all font-mono text-[12.5px] text-foreground select-all">
                {secret}
              </code>
              <Button
                type="button"
                variant="secondary"
                size="compact"
                leadingIcon={Copy}
                onClick={() => {
                  void navigator.clipboard.writeText(secret)
                  toast.success('Copied token secret')
                }}
              >
                Copy
              </Button>
            </div>
          </div>

          <div className="space-y-1.5">
            <div className="text-[12px] font-medium text-muted-foreground">
              Interactive CLI sign-in
            </div>
            <div className="flex items-center gap-2 rounded-lg border border-border bg-surface px-3 py-2">
              <code className="min-w-0 flex-1 truncate font-mono text-[12.5px] text-foreground">
                {cliCmd}
              </code>
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                leadingIcon={Copy}
                onClick={() => {
                  void navigator.clipboard.writeText(cliCmd)
                  toast.success('Copied CLI sign-in command')
                }}
              >
                Copy
              </Button>
            </div>
          </div>

          <div className="space-y-1.5">
            <div className="text-[12px] font-medium text-muted-foreground">
              Environment variables (CI / scripts)
            </div>
            <div className="flex items-center gap-2 rounded-lg border border-border bg-surface px-3 py-2">
              <code className="min-w-0 flex-1 truncate font-mono text-[12.5px] text-foreground">
                {envCmd}
              </code>
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                leadingIcon={Copy}
                onClick={() => {
                  void navigator.clipboard.writeText(envCmd)
                  toast.success('Copied environment export snippet')
                }}
              >
                Copy
              </Button>
            </div>
          </div>

          <p className="text-[12px] text-muted-foreground">
            Avoid passing <code className="font-mono">--token</code> on the command line so the
            secret stays out of shell history.
          </p>
        </div>
        <DialogFooter>
          <Button type="button" variant="primary" leadingIcon={CheckCircle2} onClick={onClose}>
            I&rsquo;ve Copied It
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
