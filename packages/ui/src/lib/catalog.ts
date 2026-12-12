import templates from './catalog.json'

export type CatalogCategory =
  | 'Productivity'
  | 'Developer tools'
  | 'Monitoring'
  | 'Media'

export interface CatalogVariable {
  key: string
  /** Default value. Omit when `generate` is set or the user must supply it. */
  value?: string
  /** Fill with a random 32-char URL-safe string when the app is created. */
  generate?: 'password'
  secret?: boolean
  /** The dashboard asks the user for a value when true and no value/generate is given. */
  required?: boolean
  /** One short sentence shown under the input. */
  description?: string
}

export interface CatalogTemplate {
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
  website: string // project homepage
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

/** Two-character monogram using word initials when multi-word (e.g. "UK", "AB", "SP"). */
export function catalogMonogram(name: string): string {
  const words = name.split(/[\s-]+/).filter(Boolean)
  if (words.length >= 2) return `${words[0]![0]}${words[1]![0]}`.toUpperCase()
  return name.slice(0, 2).toUpperCase()
}

/**
 * Cryptographically strong URL-safe secret using `crypto.getRandomValues` rejection sampling.
 * Never falls back to `Math.random()`.
 */
export function generateCatalogSecret(length = 32): string {
  const cryptoObj = globalThis.crypto
  if (!cryptoObj?.getRandomValues) {
    throw new Error('Secure CSPRNG (crypto.getRandomValues) is unavailable in this environment.')
  }
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_'
  // 64-character alphabet divides 256 evenly (0..255 & 63 has zero modulo bias).
  const bytes = new Uint8Array(length)
  cryptoObj.getRandomValues(bytes)
  let out = ''
  for (let i = 0; i < length; i++) {
    out += alphabet[bytes[i]! & 63]
  }
  return out
}

/** Orphan-free responsive grid column classes based on item count. */
export function catalogGridColsClass(count: number): string {
  if (count <= 1) return 'grid-cols-1 sm:max-w-md'
  if (count === 2 || count === 4) return 'grid-cols-1 sm:grid-cols-2'
  return 'grid-cols-1 sm:grid-cols-2 lg:grid-cols-3'
}
