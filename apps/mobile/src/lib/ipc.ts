/**
 * The only bridge to the Rust core. The webview never calls a Hoplet server and
 * never sees a device token.
 */
import { invoke } from '@tauri-apps/api/core'

export interface Server {
  id: string
  url: string
  name: string
  pin: string | null
  role: string
}

export interface App {
  id: string
  name: string
  project_name: string
  status: string
  port?: number
  memory_mb?: number | null
  primary_url?: string | null
  git_branch?: string | null
  last_crash?: { at: string; reason: string; restarts: number } | null
}

export interface Database {
  id: string
  name: string
  project_name: string
  engine: string
  version: string
  status: string
  error?: string | null
}

export interface SystemInfo {
  version: string
  proxy_ready: boolean
  cpu_percent: number
  memory_used: number
  memory_total: number
  disk_used: number
  disk_total: number
  apps_running: number
  apps_total: number
}

export interface Snapshot {
  apps: App[]
  databases: Database[]
  system: SystemInfo | null
}

export type ResourceKind = 'app' | 'database'
export type Operation = 'start' | 'stop' | 'restart'

export const ipc = {
  servers: () => invoke<Server[]>('servers'),
  /** A string is an untrusted certificate fingerprint the person must confirm. */
  probe: (url: string) => invoke<string | null>('probe', { url }),
  /** `replaceId` swaps out an existing pairing atomically: it survives a failed exchange. */
  pair: (args: {
    url: string
    code: string
    name: string
    deviceName: string
    pin: string | null
    replaceId?: string
  }) => invoke<Server>('pair', args),
  forget: (id: string) => invoke<void>('forget', { id }),
  snapshot: (id: string) => invoke<Snapshot>('snapshot', { id }),
  action: (args: { id: string; kind: ResourceKind; target: string; operation: Operation }) =>
    invoke<void>('action', args),
}

export type Block = 'revoked' | 'pin_changed'

export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

export function blockFrom(error: unknown): Block | null {
  const text = errorText(error)
  return text === 'revoked' || text === 'pin_changed' ? text : null
}
