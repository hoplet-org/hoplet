import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, Link, useNavigate } from '@tanstack/react-router'
import { useEffect, useRef } from 'react'
import { toast } from '@hoplet/ui/toast'
import { api, unwrap } from '@/api/client'
import { meQuery } from '@/api/queries'
import { Page, Panel } from '@hoplet/ui/app/page'
import { Banner, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { hasRole } from '@/lib/nav'

const str = (v: unknown) => (typeof v === 'string' && v.length <= 200 ? v : undefined)

/** GitHub redirects here after the App is created, with a one-time code. */
export const Route = createFileRoute('/_app/settings/github/callback')({
  staticData: { crumb: 'GitHub' },
  validateSearch: (search: Record<string, unknown>): { code?: string; state?: string } => ({
    code: str(search.code),
    state: str(search.state),
  }),
  component: Callback,
})

function Callback() {
  const { code, state } = Route.useSearch()
  const navigate = useNavigate()
  const qc = useQueryClient()
  const me = useQuery(meQuery).data
  const isAdmin = me ? hasRole(me.role, 'admin') : false
  const started = useRef(false)

  const complete = useMutation({
    mutationFn: (body: { code: string; state: string }) =>
      unwrap(api.POST('/api/v1/github/manifest/complete', { body })),
    meta: { quietError: true },
    onSuccess: (status) => {
      qc.setQueryData(['github'], status)
      toast.success('GitHub connected', { description: 'Now install the App on your repositories.' })
      void navigate({ to: '/settings/github', replace: true })
    },
  })

  useEffect(() => {
    // Strict mode runs effects twice; the code is single-use.
    if (!isAdmin || started.current || !code || !state) return
    started.current = true
    complete.mutate({ code, state })
  }, [isAdmin, code, state, complete])

  const errorMessage = !isAdmin
    ? 'Admin role is required to connect a GitHub App.'
    : !code || !state
      ? 'GitHub did not send back a code. Start again from Settings → GitHub.'
      : complete.isError
        ? complete.error instanceof Error
          ? complete.error.message
          : 'Could not complete GitHub App setup.'
        : null

  return (
    <Page title="Connecting GitHub" className="max-w-3xl">
      {errorMessage ? (
        <Banner status="error" contrast="high">
          <BannerTitle>Could not connect GitHub App</BannerTitle>
          <BannerDescription>{errorMessage}</BannerDescription>
          <BannerActions>
            <Button nativeButton={false} render={<Link to="/settings/github" />}>
              Back to GitHub settings
            </Button>
          </BannerActions>
        </Banner>
      ) : (
        <Panel>
          <div className="flex items-center gap-3 text-body text-muted-foreground">
            <Spinner />
            Saving the App&apos;s keys…
          </div>
        </Panel>
      )}
    </Page>
  )
}
