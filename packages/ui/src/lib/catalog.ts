import templates from './catalog.json' with { type: 'json' }

export type CatalogCategory =
  | 'Productivity'
  | 'Developer tools'
  | 'Monitoring'
  | 'Media'

export interface CatalogVariable {
  key: string
  public_url?: boolean
  /** Default value. Omit when `generate` is set or the user must supply it. */
  value?: string
  /** Fill with a random 256-bit hexadecimal key when the app is created. */
  generate?: 'password'
  secret?: boolean
  /** The dashboard asks the user for a value when true and no value/generate is given. */
  required?: boolean
  /** One short sentence shown under the input. */
  description?: string
}

export interface CatalogTemplate {
  services?: string[]
  setup?: string
  id: string // kebab-case, unique
  name: string // product name
  description: string // one sentence, <= 90 chars, plain and factual, no marketing words
  category: CatalogCategory
  image: string // pinned to a major version tag where the project publishes one, else a stable tag
  port: number // port the container listens on
  healthPath: string | null // HTTP path answering 2xx/3xx without auth once started, or null for a TCP check
  memoryMb: number // default memory limit
  volumes: string[] // absolute mount paths that hold the app's data; [] for stateless
  variables: CatalogVariable[]
  website: string // project homepage, or the repository when it has none
  repository: string // source code
  docs?: string // documentation for people running the app
  license: string // SPDX id where one applies
  notice?: string // risk to know before deploying, e.g. the project is archived
}

export const CATALOG: readonly CatalogTemplate[] = templates.map(
  ({ health_path, memory_mb, ...template }) => ({
    ...template,
    healthPath: health_path,
    memoryMb: memory_mb,
  }),
) as CatalogTemplate[]

export const CATALOG_CATEGORIES: readonly CatalogCategory[] = [
  'Productivity',
  'Developer tools',
  'Monitoring',
  'Media',
]

/** Catalog recipes are bundled with the server, so redeploy needs no upload. */
export function isCatalogStack(app?: { source_kind: string; build_type?: string | null; compose_path?: string | null } | null) {
  return app?.source_kind === 'local' && app.build_type === 'compose' &&
    CATALOG.some(t => t.services?.length && app.compose_path === `hoplet-catalog-${t.id}.yml`)
}

function generateCatalogSecret() {
  const bytes = globalThis.crypto.getRandomValues(new Uint8Array(32))
  return Array.from(bytes, byte => byte.toString(16).padStart(2, '0')).join('')
}

/** Shared by the dashboard and Desktop. Validate before creating a project. */
export function prepareCatalogApp(t: CatalogTemplate, values: Record<string, string>) {
  const generatedSecrets: { key: string; value: string; description?: string }[] = []
  const env = t.variables.flatMap(v => {
    let value = (values[v.key] ?? v.value ?? '').trim()
    if (v.public_url && (!URL.canParse(value) || !/^https:\/\/[a-z0-9.-]+(:[0-9]+)?$/i.test(value))) {
      throw new Error(`Enter the public URL for ${v.key}, such as https://app.example.com`)
    }
    if (v.key === 'SB_USER' && !/^[^:]+:.+$/.test(value)) {
      throw new Error('Enter a username and password separated by a colon.')
    }
    if (value && ((t.id === 'umami' && v.key === 'DB_PASSWORD') || (t.id === 'paperless-ngx' && v.key === 'REDIS_PASSWORD')) && !/^[a-zA-Z0-9._~-]+$/.test(value)) {
      throw new Error(`Use only URL-safe characters in ${v.key} or leave it blank to generate a password.`)
    }
    if (!value && v.generate === 'password') {
      value = generateCatalogSecret()
      generatedSecrets.push({ key: v.key, value, description: v.description })
    }
    if (!value && v.required) throw new Error(`Enter a value for ${v.key}.`)
    return value ? [{ key: v.key, value, is_secret: Boolean(v.secret || v.generate) }] : []
  })
  if (t.id === 'nextcloud') {
    env.push({ key: 'NEXTCLOUD_TRUSTED_DOMAINS', value: new URL(values.OVERWRITECLIURL).hostname, is_secret: false })
  }
  const source = t.services?.length
    ? {
        source_kind: 'local' as const,
        build_type: 'compose' as const,
        compose_path: `hoplet-catalog-${t.id}.yml`,
        compose_service: 'web',
        health_grace_secs: 180,
        volumes: [],
      }
    : { source_kind: 'image' as const, image: t.image, volumes: t.volumes }
  return { source, env, generatedSecrets }
}

/** Orphan-free responsive grid column classes based on item count. */
export function catalogGridColsClass(count: number): string {
  if (count <= 1) return 'grid-cols-1 sm:max-w-md'
  if (count === 2 || count === 4) return 'grid-cols-1 sm:grid-cols-2'
  return 'grid-cols-1 sm:grid-cols-2 lg:grid-cols-3'
}
