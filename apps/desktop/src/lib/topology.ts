import type { ServiceSpec } from './types'

/** Only declare edges backed by hoplet.toml references. Never return environment values. */
export function referencedDatabases(service: ServiceSpec, names: string[]): string[] {
  const values = [...Object.values(service.env ?? {}), ...Object.values(service.build_env ?? {})]
  const refs = new Set<string>()
  for (const value of values) {
    for (const match of value.matchAll(/\$\{databases\.([^{}]+?)\.[\w]+\}/g)) {
      refs.add(match[1]!)
    }
  }
  return names.filter(name => refs.has(name))
}
