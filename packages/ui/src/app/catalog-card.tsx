import type { ReactNode } from 'react'
import type { CatalogTemplate } from '../lib/catalog'
import { CatalogMark } from './marks'

export function CatalogCard({ template, website, action }: {
  template: CatalogTemplate
  website: ReactNode
  action?: ReactNode
}) {
  const { id, category, description, volumes, memoryMb, variables, image } = template
  return (
    <article className="flex min-w-0 flex-col gap-3 rounded-xl bg-card p-4 shadow-[var(--shadow-2)]">
      <header className="flex items-center gap-3">
        <CatalogMark id={id} />
        <div className="min-w-0">
          <h2 className="text-subtitle font-medium [overflow-wrap:anywhere]">{website}</h2>
          <p className="text-caption text-muted-foreground">{category}</p>
        </div>
      </header>
      <p className="flex-1 text-body">{description}</p>
      <div className="flex flex-wrap gap-x-3 gap-y-1 text-caption text-muted-foreground tabular-nums">
        <span>{memoryMb} MB</span>
        <span title={volumes.join(', ')}>
          {volumes.length ? `${volumes.length} volume${volumes.length === 1 ? '' : 's'}` : 'Stateless'}
        </span>
        {variables.some(v => v.generate) && <span>Auto-secrets</span>}
      </div>
      <footer className="flex items-center justify-between gap-2 border-t border-border/70 pt-3">
        <span className="min-w-0 truncate font-mono text-caption text-muted-foreground" title={image}>{image}</span>
        {action}
      </footer>
    </article>
  )
}
