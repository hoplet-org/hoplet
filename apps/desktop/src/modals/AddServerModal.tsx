import {
  ArrowRight,
  Copy,
  KeyRound,
  Lock,
  Server,
  ShieldAlert,
  ShieldCheck,
} from 'lucide-react'
import { useEffect, useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { Badge } from '@rig/ui/badge'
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
import { Field, FieldDescription, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { PasswordInput } from '@rig/ui/password-input'
import { SegmentedControl } from '../components/SegmentedControl'
import { formatFingerprintRows, sentenceCaseError } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { ProbeServerResult, ServerView } from '@/lib/types'

interface AddServerModalProps {
  open: boolean
  reauthServer?: ServerView | null
  onClose: () => void
  onAdded: (server: ServerView) => void
}

type AuthTab = 'pair' | 'password' | 'setup'

function hostPortFromUrl(rawUrl: string): string {
  try {
    const u = new URL(rawUrl)
    return `${u.hostname}:${u.port || (u.protocol === 'https:' ? '443' : '80')}`
  } catch {
    return rawUrl
  }
}

export function AddServerModal({
  open,
  reauthServer = null,
  onClose,
  onAdded,
}: AddServerModalProps) {
  const isReauth = Boolean(reauthServer)
  const [step, setStep] = useState<'url' | 'tls' | 'auth'>('url')
  const [url, setUrl] = useState('')
  const [serverName, setServerName] = useState('')
  const [probe, setProbe] = useState<ProbeServerResult | null>(null)
  const [pinnedFp, setPinnedFp] = useState<string | null>(null)
  const [tab, setTab] = useState<AuthTab>('pair')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const [pairCode, setPairCode] = useState('')
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [totpCode, setTotpCode] = useState('')
  const [challengeToken, setChallengeToken] = useState<string | null>(null)
  const [needsPasswordChange, setNeedsPasswordChange] = useState(false)
  const [newPassword, setNewPassword] = useState('')
  const [confirmNewPassword, setConfirmNewPassword] = useState('')

  const [setupToken, setSetupToken] = useState('')
  const [orgName, setOrgName] = useState('')
  const [ownerName, setOwnerName] = useState('')

  useEffect(() => {
    if (!open) return
    if (reauthServer) {
      setStep('auth')
      setUrl(reauthServer.url)
      setServerName(reauthServer.name)
      setProbe(null)
      setPinnedFp(reauthServer.pinned_tls_sha256 ?? null)
      setTab('pair')
      setError(null)
      setPairCode('')
      setEmail(reauthServer.user_email ?? '')
      setPassword('')
      clearAuthChallenges()
    }
  }, [open, reauthServer])

  function clearAuthChallenges() {
    setChallengeToken(null)
    setTotpCode('')
    setNeedsPasswordChange(false)
    setNewPassword('')
    setConfirmNewPassword('')
  }

  function reset() {
    setStep('url')
    setUrl('')
    setServerName('')
    setProbe(null)
    setPinnedFp(null)
    setTab('pair')
    setError(null)
    setPairCode('')
    setEmail('')
    setPassword('')
    clearAuthChallenges()
    setSetupToken('')
    setOrgName('')
    setOwnerName('')
  }

  function goBackToUrl() {
    setError(null)
    setPinnedFp(null)
    clearAuthChallenges()
    setStep('url')
  }

  function handleClose() {
    reset()
    onClose()
  }

  async function runProbe(acceptFingerprint?: string) {
    setBusy(true)
    setError(null)
    try {
      const res = await desktopApi.probeServer(url, acceptFingerprint)
      setProbe(res)
      setUrl(res.normalized_url)
      if (res.needs_tls_pin_confirmation) {
        setPinnedFp(null)
        setStep('tls')
        return
      }
      if (!res.api_compatible) {
        setError(res.compatibility_note ?? 'Server API version is incompatible.')
        return
      }
      setPinnedFp(acceptFingerprint ?? null)
      if (res.setup && !res.setup.setup_complete) {
        setTab('setup')
      } else {
        setTab('pair')
      }
      clearAuthChallenges()
      setStep('auth')
    } catch (e) {
      setError(sentenceCaseError(e))
    } finally {
      setBusy(false)
    }
  }

  async function handleUrlSubmit(e: FormEvent) {
    e.preventDefault()
    await runProbe()
  }

  async function handleTrustFingerprint() {
    const fp = probe?.tls.fingerprint_sha256
    if (!fp) return
    await runProbe(fp)
  }

  async function handlePairSubmit(e: FormEvent) {
    e.preventDefault()
    setBusy(true)
    setError(null)
    try {
      const server = await desktopApi.pairServer({
        url,
        code: pairCode,
        serverName: serverName.trim() || undefined,
        pinnedTlsSha256: pinnedFp,
        replaceServerId: reauthServer?.id ?? null,
      })
      toast.success(isReauth ? `Re-authenticated ${server.name}` : `Paired with ${server.name}`)
      reset()
      onAdded(server)
      onClose()
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setBusy(false)
    }
  }

  async function handleLoginSubmit(e: FormEvent) {
    e.preventDefault()
    setError(null)
    if (needsPasswordChange) {
      if (newPassword.length < 10) {
        setError('New password must be at least 10 characters.')
        return
      }
      if (newPassword !== confirmNewPassword) {
        setError('The two new passwords do not match.')
        return
      }
      if (newPassword === password) {
        setError('New password must differ from the temporary password.')
        return
      }
    }
    setBusy(true)
    try {
      const rawCode = totpCode.trim()
      const normalizedCode =
        rawCode && /^[0-9\s-]+$/.test(rawCode) ? rawCode.replace(/[\s-]+/g, '') : rawCode
      const res = await desktopApi.loginServer({
        url,
        email: challengeToken ? '' : email,
        password: challengeToken ? '' : password,
        totpCode: normalizedCode || undefined,
        challengeToken: challengeToken ?? undefined,
        newPassword: needsPasswordChange ? newPassword : undefined,
        serverName: serverName.trim() || undefined,
        pinnedTlsSha256: pinnedFp,
        replaceServerId: reauthServer?.id ?? null,
      })
      if (res.status === 'second_factor_required') {
        setChallengeToken(res.challenge_token ?? null)
        setTotpCode('')
        return
      }
      if (res.status === 'challenge_expired') {
        setChallengeToken(null)
        setTotpCode('')
        setError('Your sign-in session expired. Enter your password again.')
        return
      }
      if (res.status === 'password_change_required') {
        setChallengeToken(null)
        setTotpCode('')
        setNeedsPasswordChange(true)
        return
      }
      toast.success(
        isReauth ? `Re-authenticated ${res.server.name}` : `Connected to ${res.server.name}`,
      )
      reset()
      onAdded(res.server)
      onClose()
    } catch (err) {
      setError(sentenceCaseError(err))
    } finally {
      setBusy(false)
    }
  }

  async function handleSetupSubmit(e: FormEvent) {
    e.preventDefault()
    setBusy(true)
    setError(null)
    try {
      const server = await desktopApi.initServerSetup({
        url,
        pinnedTlsSha256: pinnedFp,
        serverName: serverName.trim() || undefined,
        setupToken,
        orgName,
        name: ownerName,
        email,
        password,
      })
      toast.success(`Initialized and connected to ${server.name}`)
      reset()
      onAdded(server)
      onClose()
    } catch (err) {
      const msg = sentenceCaseError(err)
      const prefix = 'SETUP_COMPLETE_LOGIN_FAILED:'
      if (msg.includes(prefix)) {
        const clean = msg.slice(msg.indexOf(prefix) + prefix.length).trim()
        setProbe((prev) => (prev ? { ...prev, setup: { setup_complete: true } } : prev))
        setTab('password')
        setError(clean)
      } else {
        setError(msg)
      }
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) handleClose()
      }}
    >
      <DialogContent size="lg">
        <DialogHeader>
          <div className="flex items-center justify-between gap-3 pr-8">
            <DialogTitle className="flex items-center gap-2.5">
              <Server className="size-4.5 text-primary" />
              {isReauth ? `Re-authenticate ${reauthServer?.name}` : 'Add Rig Server'}
            </DialogTitle>
            {!isReauth && (
              <span className="font-mono text-[11.5px] text-muted-foreground tabular-nums">
                {step === 'url'
                  ? 'Step 1 of 2 · Connect'
                  : step === 'tls'
                    ? 'Verify TLS'
                    : 'Step 2 of 2 · Authenticate'}
              </span>
            )}
          </div>
          <DialogDescription>
            {isReauth
              ? 'Sign in with a new pairing code or your password to replace the revoked device token while keeping your saved server settings.'
              : 'Connect public HTTPS, LAN (internal CA), or Tailscale servers.'}
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-4">
          {error && (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerDescription>{error}</BannerDescription>
            </Banner>
          )}

          {step === 'url' && (
            <form onSubmit={handleUrlSubmit} className="space-y-4">
              <Field>
                <FieldLabel htmlFor="srv-url">Server URL</FieldLabel>
                <Input
                  id="srv-url"
                  type="text"
                  autoFocus
                  required
                  spellCheck={false}
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                  placeholder="https://rig.example.com or http://127.0.0.1:7460"
                  className="font-mono"
                />
                <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-[11.5px]">
                  <span className="text-muted-foreground">Quick fill:</span>
                  <button
                    type="button"
                    onClick={() => setUrl('http://127.0.0.1:7460')}
                    className="rounded-md border border-border/80 bg-surface px-2 py-0.5 font-mono text-muted-foreground transition-colors hover:border-primary/50 hover:text-foreground"
                  >
                    http://127.0.0.1:7460
                  </button>
                </div>
              </Field>
              <Field>
                <FieldLabel htmlFor="srv-name">
                  Display Name <span className="opacity-70">(optional)</span>
                </FieldLabel>
                <Input
                  id="srv-name"
                  type="text"
                  value={serverName}
                  onChange={(e) => setServerName(e.target.value)}
                  placeholder="Production EU, Homelab, Staging…"
                />
              </Field>
              <DialogFooter>
                <Button type="button" variant="ghost" onClick={handleClose}>
                  Cancel
                </Button>
                <Button type="submit" variant="primary" trailingIcon={ArrowRight} loading={busy}>
                  Continue
                </Button>
              </DialogFooter>
            </form>
          )}

          {step === 'tls' && probe && (
            <div className="space-y-4">
              <Banner status="warning" contrast="high" icon={ShieldAlert}>
                <BannerTitle>Self-signed / Internal CA Certificate</BannerTitle>
                <BannerDescription>
                  Verify this SHA-256 fingerprint matches your LAN server before pinning it. All
                  future requests, SSE streams, and terminals will require this exact certificate.
                </BannerDescription>
              </Banner>

              <div className="rounded-lg border border-border bg-surface p-3.5">
                <div className="mb-1.5 flex items-center justify-between gap-2">
                  <span className="text-[11.5px] font-medium tracking-wider text-muted-foreground uppercase">
                    Leaf Certificate SHA-256
                  </span>
                  {probe.tls.fingerprint_sha256 && (
                    <Button
                      type="button"
                      variant="ghost"
                      size="compact"
                      leadingIcon={Copy}
                      onClick={() => {
                        void navigator.clipboard.writeText(probe.tls.fingerprint_sha256 ?? '')
                        toast.success('Copied SHA-256 fingerprint')
                      }}
                    >
                      Copy
                    </Button>
                  )}
                </div>
                <div className="overflow-x-auto font-mono text-[12.5px] leading-relaxed text-ok">
                  {formatFingerprintRows(probe.tls.fingerprint_sha256).map((row) => (
                    <div key={row} className="whitespace-nowrap">
                      {row}
                    </div>
                  ))}
                </div>
              </div>

              <div className="flex items-center justify-between gap-2 rounded-lg border border-border/80 bg-surface/60 px-3 py-2 text-[11.5px] text-muted-foreground">
                <code className="min-w-0 flex-1 truncate font-mono text-foreground">
                  {`openssl s_client -connect ${hostPortFromUrl(url)} </dev/null 2>/dev/null | openssl x509 -noout -fingerprint -sha256`}
                </code>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-compact"
                  aria-label="Copy OpenSSL verification command"
                  onClick={() => {
                    void navigator.clipboard.writeText(
                      `openssl s_client -connect ${hostPortFromUrl(url)} </dev/null 2>/dev/null | openssl x509 -noout -fingerprint -sha256`,
                    )
                    toast.success('Copied verification command')
                  }}
                >
                  <Copy />
                </Button>
              </div>

              <DialogFooter className="justify-between">
                <Button type="button" variant="ghost" onClick={goBackToUrl}>
                  Back
                </Button>
                <Button
                  type="button"
                  variant="primary"
                  leadingIcon={ShieldCheck}
                  loading={busy}
                  onClick={handleTrustFingerprint}
                >
                  Trust & Pin Certificate
                </Button>
              </DialogFooter>
            </div>
          )}

          {step === 'auth' && (
            <div className="space-y-4">
              <div className="flex items-center justify-between gap-2 rounded-lg border border-border bg-surface px-3.5 py-2.5 text-[13px]">
                <div className="min-w-0 truncate font-mono text-foreground">{url}</div>
                <div className="flex shrink-0 items-center gap-1.5">
                  {pinnedFp && (
                    <Badge variant="solid" color="emerald" size="compact">
                      TLS Pinned
                    </Badge>
                  )}
                  {probe?.meta && (
                    <Badge variant="solid" color="gray" size="compact" className="font-mono">
                      v{probe.meta.server_version}
                    </Badge>
                  )}
                </div>
              </div>

              {probe?.compatibility_note && (
                <Banner status="info" contrast="low" size="compact">
                  <BannerDescription>{probe.compatibility_note}</BannerDescription>
                </Banner>
              )}

              {probe?.setup && !probe.setup.setup_complete ? (
                <div className="rounded-lg border border-primary/30 bg-primary/8 px-3.5 py-2 text-[12.5px] text-foreground">
                  This server has not been initialized yet. Create the initial owner account below.
                </div>
              ) : (
                <SegmentedControl<'pair' | 'password'>
                  aria-label="Authentication method"
                  value={tab === 'password' ? 'password' : 'pair'}
                  onChange={(next) => {
                    setTab(next)
                    setError(null)
                    clearAuthChallenges()
                  }}
                  options={[
                    { value: 'pair', label: 'Pair Code', icon: KeyRound },
                    { value: 'password', label: 'Password', icon: Lock },
                  ]}
                />
              )}

              {tab === 'pair' && (
                <form onSubmit={handlePairSubmit} className="space-y-4">
                  <Field>
                    <FieldLabel htmlFor="pair-code">One-time Pairing Code</FieldLabel>
                    <Input
                      id="pair-code"
                      type="text"
                      autoFocus
                      required
                      spellCheck={false}
                      value={pairCode}
                      onChange={(e) => setPairCode(e.target.value.toUpperCase())}
                      placeholder="ABCD-EFGH"
                      className="h-11 text-center font-mono text-base tracking-[0.25em] uppercase"
                    />
                    <FieldDescription>
                      Generate in the web dashboard, via{' '}
                      <code className="rounded bg-surface px-1.5 py-0.5 font-mono text-foreground">
                        rig devices pair
                      </code>
                      , or on the host with{' '}
                      <code className="rounded bg-surface px-1.5 py-0.5 font-mono text-foreground">
                        sudo -u rig rig-server --data-dir /var/lib/rig devices pair
                      </code>
                      .
                    </FieldDescription>
                  </Field>
                  <DialogFooter className="justify-between">
                    <Button
                      type="button"
                      variant="ghost"
                      onClick={isReauth ? handleClose : goBackToUrl}
                    >
                      {isReauth ? 'Cancel' : 'Back'}
                    </Button>
                    <Button type="submit" variant="primary" loading={busy}>
                      {isReauth ? 'Re-authenticate' : 'Pair Device'}
                    </Button>
                  </DialogFooter>
                </form>
              )}

              {tab === 'password' && (
                <form onSubmit={handleLoginSubmit} className="space-y-3.5">
                  {challengeToken ? (
                    <>
                      <Banner status="info" contrast="low" size="compact" icon={ShieldCheck}>
                        <BannerTitle>Two-factor verification</BannerTitle>
                        <BannerDescription>
                          Enter the 6-digit code from your authenticator app or a recovery code for{' '}
                          <span className="font-medium text-foreground">{email}</span>.
                        </BannerDescription>
                      </Banner>
                      <Field>
                        <FieldLabel htmlFor="login-totp">Authenticator / Recovery Code</FieldLabel>
                        <Input
                          id="login-totp"
                          type="text"
                          autoFocus
                          required
                          autoComplete="one-time-code"
                          spellCheck={false}
                          value={totpCode}
                          onChange={(e) => setTotpCode(e.target.value)}
                          placeholder="123 456"
                          className="font-mono tracking-widest"
                        />
                      </Field>
                      <DialogFooter className="justify-between">
                        <Button
                          type="button"
                          variant="ghost"
                          onClick={() => {
                            setChallengeToken(null)
                            setTotpCode('')
                            setError(null)
                          }}
                        >
                          Back
                        </Button>
                        <Button type="submit" variant="primary" loading={busy}>
                          Verify &amp; Pair
                        </Button>
                      </DialogFooter>
                    </>
                  ) : needsPasswordChange ? (
                    <>
                      <Banner status="info" contrast="low" size="compact" icon={KeyRound}>
                        <BannerTitle>Set a permanent password</BannerTitle>
                        <BannerDescription>
                          <span className="font-medium text-foreground">{email}</span> has a
                          temporary password. Choose a permanent password to finish signing in.
                        </BannerDescription>
                      </Banner>
                      <Field>
                        <FieldLabel htmlFor="login-new-pass">New Password</FieldLabel>
                        <PasswordInput
                          id="login-new-pass"
                          required
                          autoFocus
                          minLength={10}
                          autoComplete="new-password"
                          value={newPassword}
                          onChange={(e) => setNewPassword(e.target.value)}
                          placeholder="At least 10 characters"
                        />
                        <FieldDescription>Minimum 10 characters.</FieldDescription>
                      </Field>
                      <Field>
                        <FieldLabel htmlFor="login-confirm-pass">Confirm New Password</FieldLabel>
                        <PasswordInput
                          id="login-confirm-pass"
                          required
                          minLength={10}
                          autoComplete="new-password"
                          value={confirmNewPassword}
                          onChange={(e) => setConfirmNewPassword(e.target.value)}
                        />
                      </Field>
                      <DialogFooter className="justify-between">
                        <Button
                          type="button"
                          variant="ghost"
                          onClick={() => {
                            setNeedsPasswordChange(false)
                            setNewPassword('')
                            setConfirmNewPassword('')
                            setError(null)
                          }}
                        >
                          Back
                        </Button>
                        <Button type="submit" variant="primary" loading={busy}>
                          Update Password &amp; Pair
                        </Button>
                      </DialogFooter>
                    </>
                  ) : (
                    <>
                      <Field>
                        <FieldLabel htmlFor="login-email">Email</FieldLabel>
                        <Input
                          id="login-email"
                          type="email"
                          required
                          spellCheck={false}
                          autoComplete="username"
                          value={email}
                          onChange={(e) => {
                            setEmail(e.target.value)
                            clearAuthChallenges()
                          }}
                        />
                      </Field>
                      <Field>
                        <FieldLabel htmlFor="login-pass">Password</FieldLabel>
                        <PasswordInput
                          id="login-pass"
                          required
                          autoComplete="current-password"
                          value={password}
                          onChange={(e) => {
                            setPassword(e.target.value)
                            clearAuthChallenges()
                          }}
                        />
                      </Field>
                      <DialogFooter className="justify-between">
                        <Button
                          type="button"
                          variant="ghost"
                          onClick={isReauth ? handleClose : goBackToUrl}
                        >
                          {isReauth ? 'Cancel' : 'Back'}
                        </Button>
                        <Button type="submit" variant="primary" loading={busy}>
                          {isReauth ? 'Sign In & Re-authenticate' : 'Sign In & Pair'}
                        </Button>
                      </DialogFooter>
                    </>
                  )}
                </form>
              )}

              {tab === 'setup' && (
                <form onSubmit={handleSetupSubmit} className="space-y-3.5">
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="setup-tok">Setup Token</FieldLabel>
                      <Input
                        id="setup-tok"
                        type="text"
                        autoFocus
                        required
                        spellCheck={false}
                        value={setupToken}
                        onChange={(e) => setSetupToken(e.target.value)}
                        placeholder="Paste one-time token"
                        className="font-mono"
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="setup-org">Organization</FieldLabel>
                      <Input
                        id="setup-org"
                        type="text"
                        required
                        value={orgName}
                        onChange={(e) => setOrgName(e.target.value)}
                        placeholder="Northstar Labs"
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="setup-owner">Owner Name</FieldLabel>
                      <Input
                        id="setup-owner"
                        type="text"
                        required
                        value={ownerName}
                        onChange={(e) => setOwnerName(e.target.value)}
                        placeholder="Jordan Patel"
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="setup-email">Owner Email</FieldLabel>
                      <Input
                        id="setup-email"
                        type="email"
                        required
                        value={email}
                        onChange={(e) => setEmail(e.target.value)}
                      />
                    </Field>
                  </div>
                  <FieldDescription>
                    Need a fresh token? Run{' '}
                    <code className="rounded bg-surface px-1.5 py-0.5 font-mono text-[11.5px] text-foreground">
                      sudo -u rig rig-server --data-dir /var/lib/rig setup-token
                    </code>{' '}
                    on the host.
                  </FieldDescription>
                  <Field>
                    <div className="flex items-center justify-between gap-2">
                      <FieldLabel htmlFor="setup-pass">Owner Password</FieldLabel>
                      <span
                        className={
                          password.length >= 10
                            ? 'font-mono text-[11px] text-ok tabular-nums'
                            : 'font-mono text-[11px] text-muted-foreground tabular-nums'
                        }
                      >
                        {password.length}/10+ chars
                      </span>
                    </div>
                    <PasswordInput
                      id="setup-pass"
                      required
                      minLength={10}
                      autoComplete="new-password"
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      placeholder="At least 10 characters"
                    />
                  </Field>
                  <DialogFooter className="justify-between">
                    <Button type="button" variant="ghost" onClick={goBackToUrl}>
                      Back
                    </Button>
                    <Button type="submit" variant="primary" loading={busy}>
                      Initialize & Connect
                    </Button>
                  </DialogFooter>
                </form>
              )}
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  )
}
