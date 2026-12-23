import { useMutation, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, redirect, useNavigate } from '@tanstack/react-router'
import { useState, type FormEvent } from 'react'
import { api, setCsrfToken, unwrap } from '@/api/client'
import { setupStatusQuery } from '@/api/queries'
import { AuthLayout } from '@/components/app/auth-layout'
import { CommandPill } from '@/components/app/command-pill'
import { Field, FieldDescription, FieldGroup, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { PasswordInput } from '@hoplet/ui/password-input'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { useSyncBranding } from '@/lib/branding'

export const Route = createFileRoute('/setup')({
  beforeLoad: async ({ context }) => {
    const status = await context.queryClient.ensureQueryData(setupStatusQuery)
    if (status.setup_complete) throw redirect({ to: '/login' })
  },
  component: SetupPage,
})

const SETUP_TOKEN_CMD = 'sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet setup-token'

function SetupPage() {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const [error, setError] = useState('')
  const [password, setPassword] = useState('')

  useSyncBranding(null)

  const setup = useMutation({
    mutationFn: (body: { token: string; name: string; email: string; password: string; org_name: string }) =>
      unwrap(api.POST('/api/v1/setup', { body })),
    meta: { quietError: true, success: 'Workspace is ready' },
    onSuccess: async (me) => {
      setCsrfToken(me.csrf_token)
      queryClient.setQueryData(['me'], me)
      queryClient.setQueryData(setupStatusQuery.queryKey, (old) =>
        old
          ? {
              ...old,
              setup_complete: true,
              branding: {
                org_name: me.org.name,
                logo_url: me.org.logo_url ?? null,
                accent_color: me.org.accent_color ?? 'emerald',
                env_label: me.org.env_label ?? null,
                env_color: me.org.env_color ?? null,
              },
            }
          : old,
      )
      await navigate({ to: '/' })
    },
    onError: (e) => setError(e.message),
  })

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    setError('')
    const f = new FormData(e.currentTarget)
    const get = (k: string) => String(f.get(k) ?? '')
    setup.mutate({
      token: get('token'),
      name: get('name'),
      email: get('email'),
      password: get('password'),
      org_name: get('org_name'),
    })
  }

  return (
    <AuthLayout
      mode="setup"
      title="Create owner account"
      description="Paste the one-time setup token from the installer output and name your organization."
    >
      <form onSubmit={submit}>
        <FieldGroup>
          <Field>
            <FieldLabel htmlFor="token">Setup token</FieldLabel>
            <Input
              id="token"
              name="token"
              required
              autoFocus
              autoComplete="off"
              spellCheck={false}
              placeholder="Paste token from server console"
              className="font-mono"
            />
            <FieldDescription className="flex flex-wrap items-center gap-1.5">
              <span>Valid 30m. New token on host:</span>
              <CommandPill command={SETUP_TOKEN_CMD} label="Copy setup-token command" className="w-full sm:w-full" />
            </FieldDescription>
          </Field>
          <Field>
            <FieldLabel htmlFor="org_name">Organization name</FieldLabel>
            <Input
              id="org_name"
              name="org_name"
              required
              maxLength={80}
              placeholder="Northstar Labs"
              autoComplete="organization"
            />
          </Field>
          <div className="grid gap-4 sm:grid-cols-2">
            <Field>
              <FieldLabel htmlFor="name">Your name</FieldLabel>
              <Input id="name" name="name" required maxLength={80} placeholder="Jordan Patel" autoComplete="name" />
            </Field>
            <Field>
              <FieldLabel htmlFor="email">Email</FieldLabel>
              <Input id="email" name="email" type="email" required placeholder="jordan@example.com" autoComplete="username" />
            </Field>
          </div>
          <Field>
            <div className="flex items-center justify-between gap-2">
              <FieldLabel htmlFor="password">Password</FieldLabel>
              <span
                className={
                  password.length >= 10
                    ? 'text-micro font-medium text-ok-text tabular-nums'
                    : 'text-micro text-muted-foreground tabular-nums'
                }
              >
                {password.length}/10+ chars
              </span>
            </div>
            <PasswordInput
              id="password"
              name="password"
              required
              minLength={10}
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              placeholder="At least 10 characters"
              autoComplete="new-password"
            />
          </Field>
          {error ? (
            <div role="alert" className="rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-body text-fail">
              {error}
            </div>
          ) : null}
          <Button type="submit" size="lg" className="mt-1 w-full" disabled={setup.isPending}>
            {setup.isPending ? <Spinner data-icon="inline-start" /> : null}
            Create owner account
          </Button>
        </FieldGroup>
      </form>
    </AuthLayout>
  )
}
