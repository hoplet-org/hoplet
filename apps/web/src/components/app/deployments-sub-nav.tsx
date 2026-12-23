import { Link } from '@tanstack/react-router'
import { cn } from '@rig/ui/lib/utils'

/** Secondary underline nav shared by Deployments (History) and Previews. */
export function DeploymentsSubNav({ appId, active }: { appId: string; active: 'history' | 'previews' }) {
  return (
    <nav aria-label="Deployments views" className="flex items-center gap-5 border-b border-border/80 text-body">
      <Link
        to="/apps/$appId/deployments"
        params={{ appId }}
        aria-current={active === 'history' ? 'page' : undefined}
        className={cn(
          '-mb-px border-b-2 pb-2 font-medium transition-colors',
          active === 'history'
            ? 'border-foreground text-foreground'
            : 'border-transparent text-muted-foreground hover:text-foreground',
        )}
      >
        History
      </Link>
      <Link
        to="/apps/$appId/previews"
        params={{ appId }}
        aria-current={active === 'previews' ? 'page' : undefined}
        className={cn(
          '-mb-px border-b-2 pb-2 font-medium transition-colors',
          active === 'previews'
            ? 'border-foreground text-foreground'
            : 'border-transparent text-muted-foreground hover:text-foreground',
        )}
      >
        Previews
      </Link>
    </nav>
  )
}
