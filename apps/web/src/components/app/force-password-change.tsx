import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { useState, type FormEvent } from 'react'
import { api, unwrap, type Schemas } from '@/api/client'
import { meQuery } from '@/api/queries'
import { AuthLayout } from '@/components/app/auth-layout'
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@hoplet/ui/field'
import { PasswordInput } from '@hoplet/ui/password-input'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'

export function ForcePasswordChange({
  me,
  signOutNext,
}: {
  me: Schemas['Me']
  signOutNext?: string
}) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [error, setError] = useState('')
  const [mismatch, setMismatch] = useState(false)

  const change = useMutation({
    mutationFn: (body: Schemas['ChangePasswordRequest']) =>
      unwrap(api.POST('/api/v1/auth/password', { body })),
    meta: { quietError: true, success: 'Password updated' },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: meQuery.queryKey })
    },
    onError: (e) => setError(e.message),
  })

  const signOut = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/auth/logout')),
    onSettled: async () => {
      queryClient.clear()
      await navigate({ to: '/login', search: signOutNext ? { next: signOutNext } : {} })
    },
  })

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    setError('')
    const form = new FormData(e.currentTarget)
    const next = String(form.get('new') ?? '')
    if (next !== String(form.get('confirm') ?? '')) {
      setMismatch(true)
      return
    }
    setMismatch(false)
    change.mutate({ current_password: String(form.get('current') ?? ''), new_password: next })
  }

  return (
    <AuthLayout
      mode="login"
      title="Set a permanent password"
      description={`Signed in as ${me.user.email} with a temporary password. Choose a new password to continue.`}
      branding={{
        org_name: me.org.name,
        logo_url: me.org.logo_url ?? null,
        accent_color: me.org.accent_color ?? 'emerald',
        env_label: me.org.env_label ?? null,
        env_color: me.org.env_color ?? null,
      }}
    >
      <form onSubmit={submit} className="space-y-4">
        <FieldGroup>
          <Field>
            <FieldLabel htmlFor="fpw-current">Temporary password</FieldLabel>
            <PasswordInput
              id="fpw-current"
              name="current"
              required
              autoFocus
              autoComplete="current-password"
            />
          </Field>
          <Field>
            <FieldLabel htmlFor="fpw-new">New password</FieldLabel>
            <PasswordInput
              id="fpw-new"
              name="new"
              required
              minLength={10}
              autoComplete="new-password"
            />
            <FieldDescription>At least 10 characters.</FieldDescription>
          </Field>
          <Field data-invalid={mismatch || undefined}>
            <FieldLabel htmlFor="fpw-confirm">Repeat new password</FieldLabel>
            <PasswordInput
              id="fpw-confirm"
              name="confirm"
              required
              autoComplete="new-password"
              aria-invalid={mismatch || undefined}
              onChange={() => mismatch && setMismatch(false)}
            />
            {mismatch ? <FieldError>The two new passwords do not match.</FieldError> : null}
          </Field>
          {error ? (
            <div role="alert" className="rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-body text-fail-text">
              {error}
            </div>
          ) : null}
          <Button type="submit" size="lg" className="w-full" disabled={change.isPending}>
            {change.isPending ? <Spinner data-icon="inline-start" /> : null}
            Update password and continue
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="w-full"
            disabled={signOut.isPending}
            onClick={() => signOut.mutate()}
          >
            Sign out
          </Button>
        </FieldGroup>
      </form>
    </AuthLayout>
  )
}
