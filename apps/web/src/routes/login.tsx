import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, redirect, useNavigate } from '@tanstack/react-router'
import { ArrowLeft, KeyRound, ShieldCheck } from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { api, ApiError, setCsrfToken, unwrap, type Schemas } from '@/api/client'
import { meQuery, setupStatusQuery } from '@/api/queries'
import { AuthLayout } from '@/components/app/auth-layout'
import { CodeSlots } from '@hoplet/ui/code-slots'
import { Field, FieldError, FieldGroup, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { PasswordInput } from '@hoplet/ui/password-input'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { useSyncBranding } from '@/lib/branding'
import { getDefaultHome } from '@/lib/preferences'

/** Only same-site paths are followed after sign-in. Parsed the way the browser will, so `//host`, `/\host` and embedded tabs cannot leave the site. */
function safeNext(next: unknown): string | undefined {
  if (typeof next !== 'string' || !next.startsWith('/')) return undefined
  try {
    const url = new URL(next, window.location.origin)
    if (url.origin !== window.location.origin) return undefined
    const path = `${url.pathname}${url.search}${url.hash}`
    return path.startsWith('//') ? undefined : path
  } catch {
    return undefined
  }
}

export const Route = createFileRoute('/login')({
  validateSearch: (search): { next?: string } => ({ next: safeNext(search.next) }),
  beforeLoad: async ({ context, search }) => {
    const status = await context.queryClient.ensureQueryData(setupStatusQuery)
    if (!status.setup_complete) throw redirect({ to: '/setup' })
    try {
      await context.queryClient.ensureQueryData(meQuery)
      throw redirect(search.next ? { to: '/', href: search.next } : { to: getDefaultHome() })
    } catch (e) {
      if (e instanceof ApiError && e.status === 401) return
      throw e
    }
  },
  component: LoginPage,
})

function LoginPage() {
  const { next } = Route.useSearch()
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const { data: status } = useQuery(setupStatusQuery)
  const [error, setError] = useState('')
  const [challenge, setChallenge] = useState<{ email: string; token: string } | null>(null)
  const [useRecovery, setUseRecovery] = useState(false)
  const [totp, setTotp] = useState('')

  const branding = status?.branding
  useSyncBranding({
    orgName: branding?.org_name,
    logoUrl: branding?.logo_url,
  })

  const login = useMutation({
    mutationFn: (body: Schemas['LoginRequest']) => unwrap(api.POST('/api/v1/auth/login', { body })),
    meta: { quietError: true },
    onSuccess: async (me) => {
      setCsrfToken(me.csrf_token)
      queryClient.setQueryData(['me'], me)
      try {
        sessionStorage.setItem('hoplet-home-applied', '1')
      } catch {
        // Ignore storage errors.
      }
      await navigate(next ? { to: '/', href: next } : { to: getDefaultHome() })
    },
    onError: (e, body) => {
      if (body.code) setTotp('')
      if (e instanceof ApiError && e.code === 'second_factor_required' && e.challengeToken) {
        setChallenge({ email: body.email ?? '', token: e.challengeToken })
        return
      }
      if (e instanceof ApiError && e.code === 'challenge_expired') {
        setChallenge(null)
        setUseRecovery(false)
        setError('Your sign-in session expired. Enter your password again.')
        return
      }
      if (e instanceof ApiError && e.status === 401) {
        setError(
          body.code
            ? 'That code did not work. Try again.'
            : 'That email and password do not match.',
        )
        return
      }
      setError(e.message)
    },
  })

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    setError('')
    const form = new FormData(e.currentTarget)
    if (challenge) {
      login.mutate({
        email: '',
        password: '',
        challenge_token: challenge.token,
        code: String(form.get('code') ?? '').trim(),
      })
      return
    }
    login.mutate({ email: String(form.get('email')), password: String(form.get('password')) })
  }

  if (challenge) {
    return (
      <AuthLayout
        mode="login"
        title="Two-factor sign-in"
        description={
          useRecovery
            ? 'Enter one of your single-use recovery codes to complete sign-in.'
            : 'Enter the six-digit code from your authenticator app.'
        }
        branding={branding}
      >
        <form onSubmit={submit} key={useRecovery ? 'recovery' : 'totp'} className="space-y-5">
          <div className="flex items-center gap-2.5 rounded-xl border border-border/80 bg-surface/60 px-3.5 py-2.5 text-caption text-muted-foreground">
            {useRecovery ? (
              <KeyRound className="size-4 shrink-0 text-muted-foreground" aria-hidden />
            ) : (
              <ShieldCheck className="size-4 shrink-0 text-muted-foreground" aria-hidden />
            )}
            <span className="truncate">
              Signing in as <span className="font-medium text-foreground">{challenge.email}</span>
            </span>
          </div>

          <FieldGroup>
            <Field data-invalid={error ? true : undefined}>
              <FieldLabel htmlFor="code">{useRecovery ? 'Recovery code' : 'Authenticator code'}</FieldLabel>
              {useRecovery ? (
                <Input
                  id="code"
                  name="code"
                  required
                  autoFocus
                  autoComplete="one-time-code"
                  spellCheck={false}
                  aria-invalid={error ? true : undefined}
                  className="font-mono text-body tracking-[0.06em] tabular-nums"
                  placeholder="xxxx-xxxx-xxxx-xxxx"
                  maxLength={32}
                />
              ) : (
                <CodeSlots
                  id="code"
                  name="code"
                  required
                  autoFocus
                  value={totp}
                  onChange={setTotp}
                  invalid={Boolean(error)}
                  groupSize={3}
                />
              )}
              {error ? <FieldError>{error}</FieldError> : null}
            </Field>
            <Button type="submit" size="lg" className="w-full" disabled={login.isPending}>
              {login.isPending ? <Spinner data-icon="inline-start" /> : null}
              Verify and sign in
            </Button>
          </FieldGroup>

          <div className="flex items-center justify-between border-t border-border/70 pt-4 text-body">
            <button
              type="button"
              className="rounded-sm text-muted-foreground underline-offset-4 transition-colors hover:text-foreground hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              onClick={() => {
                setError('')
                setTotp('')
                setUseRecovery((r) => !r)
              }}
            >
              {useRecovery ? 'Use authenticator app' : 'Use a recovery code'}
            </button>
            <button
              type="button"
              className="inline-flex items-center gap-1 rounded-sm text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              onClick={() => {
                setError('')
                setUseRecovery(false)
                setTotp('')
                setChallenge(null)
              }}
            >
              <ArrowLeft className="size-3.5" />
              Back
            </button>
          </div>
        </form>
      </AuthLayout>
    )
  }

  return (
    <AuthLayout
      mode="login"
      title={branding?.org_name ? `Sign in to ${branding.org_name}` : 'Sign in'}
      branding={branding}
    >
      <form onSubmit={submit} noValidate={false}>
        <FieldGroup>
          <Field>
            <FieldLabel htmlFor="email">Email</FieldLabel>
            <Input
              id="email"
              name="email"
              type="email"
              placeholder="you@company.com"
              autoComplete="username"
              spellCheck={false}
              required
              autoFocus
            />
          </Field>
          <Field>
            <FieldLabel htmlFor="password">Password</FieldLabel>
            <PasswordInput
              id="password"
              name="password"
              placeholder="••••••••••"
              autoComplete="current-password"
              required
            />
          </Field>
          {error ? (
            <div role="alert" className="rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-body text-fail">
              {error}
            </div>
          ) : null}
          <Button type="submit" size="lg" className="mt-1 w-full" disabled={login.isPending}>
            {login.isPending ? <Spinner data-icon="inline-start" /> : null}
            Sign in
          </Button>
        </FieldGroup>
      </form>
    </AuthLayout>
  )
}
