import type { ChangeEvent, ReactNode } from 'react'
import { ArrowUpRight, TriangleAlert } from 'lucide-react'
import { Field, FieldDescription, FieldLabel } from '../components/field'
import { Input } from '../components/input'
import { PasswordInput } from '../components/password-input'
import type { CatalogTemplate, CatalogVariable } from '../lib/catalog'
import { cn } from '../lib/utils'
import { CatalogMark } from './marks'

/** Opens a URL outside the app. Desktop passes one; the web dashboard uses plain links. */
type OpenUrl = (url: string) => void

function ExternalLink({ href, label, onOpenUrl, className, children }: {
  href: string
  label: string
  onOpenUrl?: OpenUrl
  className?: string
  children: ReactNode
}) {
  const props = {
    'aria-label': label,
    title: href,
    className: cn(
      'inline-flex cursor-pointer items-center gap-0.5 rounded-sm text-left underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring',
      className,
    ),
  }
  return onOpenUrl ? (
    <button type="button" onClick={() => onOpenUrl(href)} {...props}>{children}</button>
  ) : (
    <a href={href} target="_blank" rel="noopener noreferrer" {...props}>{children}</a>
  )
}

export function CatalogLinks({ template, onOpenUrl }: { template: CatalogTemplate; onOpenUrl?: OpenUrl }) {
  const { name, website, docs, repository } = template
  const links = [
    // Some projects have no site of their own, so their website is the repository.
    ...(website === repository ? [] : [{ text: 'Website', href: website }]),
    ...(docs ? [{ text: 'Docs', href: docs }] : []),
    { text: 'Source', href: repository },
  ]
  return (
    <div className="flex flex-wrap gap-x-3 gap-y-1 text-caption">
      {links.map(({ text, href }) => (
        <ExternalLink
          key={text}
          href={href}
          label={`${text}: ${name}`}
          onOpenUrl={onOpenUrl}
          className="text-muted-foreground hover:text-foreground"
        >
          {text}
          <ArrowUpRight aria-hidden className="size-3" />
        </ExternalLink>
      ))}
    </div>
  )
}

/** Keep required inputs visible and allow overrides of generated credentials. */
export function CatalogFields({ template, values, onChange }: {
  template: CatalogTemplate
  values: Record<string, string>
  onChange: (key: string, value: string) => void
}) {
  const required = template.variables.filter(v => v.public_url || (v.required && !v.generate))
  const optional = template.variables.filter(v => !required.includes(v))
  function field(v: CatalogVariable) {
    const props = {
      id: `cat-var-${v.key}`,
      name: `cat-var-${v.key}`,
      required: required.includes(v),
      value: values[v.key] ?? '',
      onChange: (e: ChangeEvent<HTMLInputElement>) => onChange(v.key, e.target.value),
      className: 'font-mono',
    }
    return (
      <Field key={v.key}>
        <FieldLabel htmlFor={props.id} className="break-all font-mono text-caption">
          {v.public_url ? 'Public URL' : v.key}
        </FieldLabel>
        {v.secret || v.generate ? (
          <PasswordInput {...props} autoComplete="new-password" placeholder={v.generate ? 'Generate automatically' : v.value} />
        ) : (
          <Input {...props} autoComplete="off" type={v.public_url ? 'url' : 'text'} placeholder={v.public_url ? 'https://app.example.com' : v.value} />
        )}
        {v.public_url ? (
          <FieldDescription>Set {v.key} now, then add this hostname in Domains after deployment.</FieldDescription>
        ) : v.description ? <FieldDescription>{v.description}</FieldDescription> : null}
      </Field>
    )
  }
  return (
    <>
      {required.map(field)}
      {optional.length > 0 && (
        <details className="rounded-lg border border-border/80 bg-surface/60 p-3">
          <summary className="cursor-pointer text-caption font-medium">
            Environment overrides ({optional.length})
          </summary>
          <div className="mt-3 space-y-3">{optional.map(field)}</div>
        </details>
      )}
    </>
  )
}

export function CatalogSetup({ template }: { template: CatalogTemplate }) {
  const { services, setup } = template
  if (!services?.length && !setup) return null
  return (
    <div className="space-y-1 text-caption text-muted-foreground">
      {services?.length ? (
        <p className="break-words">
          <strong className="font-medium text-foreground">Compose · {services.length} services</strong>
          {' · '}{services.join(', ')}
        </p>
      ) : null}
      {setup && <p>{setup}</p>}
    </div>
  )
}

export function CatalogCard({ template, onOpenUrl, action }: {
  template: CatalogTemplate
  onOpenUrl?: OpenUrl
  action?: ReactNode
}) {
  const { id, name, category, description, volumes, memoryMb, variables, image, website, license, notice } = template
  return (
    <article className="flex min-w-0 flex-col gap-3 rounded-xl bg-card p-4 shadow-[var(--shadow-2)]">
      <header className="flex items-center gap-3">
        <CatalogMark id={id} className="size-10" />
        <div className="min-w-0">
          <h2 className="text-subtitle font-medium [overflow-wrap:anywhere]">
            <ExternalLink href={website} label={`Open ${name} website`} onOpenUrl={onOpenUrl}>{name}</ExternalLink>
          </h2>
          <p className="text-caption text-muted-foreground">{category} · {license}</p>
        </div>
      </header>
      <div className="flex-1 space-y-2">
        <p className="text-body">{description}</p>
        {notice && (
          <p className="flex gap-1.5 text-caption text-muted-foreground">
            <TriangleAlert aria-hidden className="mt-0.5 size-3.5 shrink-0" />
            {notice}
          </p>
        )}
      </div>
      <CatalogLinks template={template} onOpenUrl={onOpenUrl} />
      <div className="flex flex-wrap gap-x-3 gap-y-1 text-caption text-muted-foreground tabular-nums">
        <span>{memoryMb} MB</span>
        <span title={(template.services ?? volumes).join(', ')}>
          {template.services?.length ? `${template.services.length} services` : volumes.length ? `${volumes.length} volume${volumes.length === 1 ? '' : 's'}` : 'Stateless'}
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
