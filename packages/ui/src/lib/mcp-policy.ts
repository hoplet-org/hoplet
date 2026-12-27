/**
 * The permission profile of one remote MCP connection: presets, constraints and summaries.
 * Shared by the consent page and both connection screens; the server enforces the result.
 */

export type McpCapability =
  | 'apps:read'
  | 'apps:deploy'
  | 'apps:restart'
  | 'previews:manage'
  | 'logs:read'
  | 'env:read_keys'
  | 'env:write'
  | 'databases:read'
  | 'databases:backup'
  | 'databases:mutate'
  | 'storage:manage'
  | 'system:read'

export type McpEnvironment = 'preview' | 'staging' | 'production'
export type McpApprovalRule = 'block' | 'require_approval' | 'allow'
export type McpSensitiveAction = 'destructive' | 'prod_deploy' | 'ram_increase'
export type McpPresetId = 'observer' | 'preview_sandbox' | 'project_developer' | 'custom'
export type McpPolicyRole = 'viewer' | 'developer' | 'admin'

/** Mirrors `McpScopePolicy` in `crates/hoplet-api`. */
export interface McpScopePolicy {
  preset: McpPresetId
  /** `null` covers every project, including ones created later. */
  project_ids: string[] | null
  environments: McpEnvironment[]
  capabilities: McpCapability[]
  approvals: Record<McpSensitiveAction, McpApprovalRule>
  /** Combined memory ceiling for previews and their databases. `null` leaves the server budget. */
  preview_ram_limit_mb: number | null
  /** Most previews the connection may have at once. `null` leaves the server default. */
  max_previews: number | null
  /** RFC 3339. `null` never expires. */
  expires_at: string | null
}

export const MCP_CAPABILITIES: readonly {
  id: McpCapability
  label: string
  role: McpPolicyRole
  requires?: McpCapability
}[] = [
  { id: 'apps:read', label: 'See apps', role: 'viewer' },
  { id: 'apps:deploy', label: 'Deploy apps', role: 'developer', requires: 'apps:read' },
  { id: 'apps:restart', label: 'Restart apps', role: 'developer', requires: 'apps:read' },
  { id: 'previews:manage', label: 'Manage previews', role: 'developer', requires: 'apps:read' },
  { id: 'logs:read', label: 'Read logs', role: 'viewer' },
  { id: 'env:read_keys', label: 'See variable names', role: 'viewer' },
  { id: 'env:write', label: 'Change variables', role: 'developer', requires: 'env:read_keys' },
  { id: 'databases:read', label: 'See databases', role: 'viewer' },
  { id: 'databases:backup', label: 'Back up databases', role: 'developer', requires: 'databases:read' },
  { id: 'databases:mutate', label: 'Change databases', role: 'developer', requires: 'databases:read' },
  { id: 'storage:manage', label: 'Manage storage', role: 'admin' },
  { id: 'system:read', label: 'See server health', role: 'viewer' },
]

export const MCP_ENVIRONMENTS: readonly { id: McpEnvironment; label: string }[] = [
  { id: 'preview', label: 'Previews' },
  { id: 'staging', label: 'Staging' },
  { id: 'production', label: 'Production' },
]

export const MCP_APPROVAL_RULES: readonly { value: McpApprovalRule; label: string }[] = [
  { value: 'block', label: 'Block' },
  { value: 'require_approval', label: 'Ask first' },
  { value: 'allow', label: 'Allow' },
]

export const MCP_SENSITIVE_ACTIONS: readonly { id: McpSensitiveAction; label: string }[] = [
  { id: 'destructive', label: 'Delete or restore' },
  { id: 'prod_deploy', label: 'Change production apps' },
  { id: 'ram_increase', label: 'Raise memory limits' },
]

export const MCP_PRESETS: readonly { id: McpPresetId; label: string; description: string }[] = [
  { id: 'observer', label: 'Observer', description: 'Reads status, logs and settings. Changes nothing.' },
  {
    id: 'preview_sandbox',
    label: 'Preview sandbox',
    description: 'Reads projects and manages temporary previews. Production stays untouched.',
  },
  {
    id: 'project_developer',
    label: 'Project developer',
    description: 'Deploys and changes chosen projects. Restores and destructive plans need approval.',
  },
  { id: 'custom', label: 'Custom', description: 'Pick projects, permissions and approval rules.' },
]

const ROLE_RANK: Record<McpPolicyRole, number> = { viewer: 0, developer: 1, admin: 2 }
const ALL_ENVIRONMENTS: McpEnvironment[] = ['preview', 'staging', 'production']
const READ_CAPABILITIES: McpCapability[] = [
  'apps:read',
  'logs:read',
  'env:read_keys',
  'databases:read',
  'system:read',
]

type PresetBody = Pick<McpScopePolicy, 'environments' | 'capabilities' | 'approvals'>

const BLOCK_ALL: McpScopePolicy['approvals'] = {
  destructive: 'block',
  prod_deploy: 'block',
  ram_increase: 'block',
}

const PRESET_BODIES: Record<Exclude<McpPresetId, 'custom'>, PresetBody> = {
  observer: { environments: ALL_ENVIRONMENTS, capabilities: READ_CAPABILITIES, approvals: BLOCK_ALL },
  preview_sandbox: {
    environments: ALL_ENVIRONMENTS,
    capabilities: [...READ_CAPABILITIES, 'previews:manage'],
    approvals: BLOCK_ALL,
  },
  project_developer: {
    environments: ALL_ENVIRONMENTS,
    capabilities: [
      ...READ_CAPABILITIES,
      'apps:deploy',
      'apps:restart',
      'previews:manage',
      'env:write',
      'databases:backup',
      'databases:mutate',
    ],
    approvals: { destructive: 'require_approval', prod_deploy: 'allow', ram_increase: 'require_approval' },
  },
}

function capability(id: McpCapability) {
  return MCP_CAPABILITIES.find((c) => c.id === id)!
}

export function isCapabilityGrantable(id: McpCapability, maxRole: McpPolicyRole): boolean {
  return ROLE_RANK[capability(id).role] <= ROLE_RANK[maxRole]
}

export function isPresetGrantable(preset: McpPresetId, maxRole: McpPolicyRole): boolean {
  if (preset === 'custom') return true
  return PRESET_BODIES[preset].capabilities.every((c) => isCapabilityGrantable(c, maxRole))
}

/** Switches preset, keeping the chosen projects, preview limit and expiry. */
export function applyPreset(policy: McpScopePolicy, preset: McpPresetId): McpScopePolicy {
  if (preset === 'custom') return { ...policy, preset }
  const body = PRESET_BODIES[preset]
  return {
    ...policy,
    preset,
    // Project developer is always limited to chosen projects.
    project_ids: preset === 'project_developer' ? (policy.project_ids ?? []) : policy.project_ids,
    environments: [...body.environments],
    capabilities: [...body.capabilities],
    approvals: { ...body.approvals },
  }
}

export function defaultPolicy(preset: McpPresetId): McpScopePolicy {
  return applyPreset(
    {
      preset: 'custom',
      project_ids: null,
      environments: [...ALL_ENVIRONMENTS],
      capabilities: ['apps:read'],
      approvals: { ...BLOCK_ALL },
      preview_ram_limit_mb: null,
      max_previews: null,
      expires_at: null,
    },
    preset,
  )
}

/** Turning a permission on adds what it needs; turning one off drops what depended on it. */
export function toggleCapability(policy: McpScopePolicy, id: McpCapability, on: boolean): McpScopePolicy {
  const next = new Set(policy.capabilities)
  if (on) {
    next.add(id)
    const needed = capability(id).requires
    if (needed) next.add(needed)
  } else {
    next.delete(id)
    for (const c of MCP_CAPABILITIES) if (c.requires === id) next.delete(c.id)
  }
  return {
    ...policy,
    preset: 'custom',
    capabilities: MCP_CAPABILITIES.map((c) => c.id).filter((c) => next.has(c)),
  }
}

/** Whether anything in the policy can reach this approval rule. */
export function isSensitiveActionReachable(policy: McpScopePolicy, action: McpSensitiveAction): boolean {
  const any = (...ids: McpCapability[]) => ids.some((c) => policy.capabilities.includes(c))
  switch (action) {
    case 'destructive':
      return any('apps:deploy', 'env:write', 'databases:mutate', 'storage:manage')
    case 'prod_deploy':
      return (
        any('apps:deploy', 'apps:restart', 'env:write', 'databases:mutate') &&
        policy.environments.includes('production')
      )
    case 'ram_increase':
      return any('apps:deploy', 'databases:mutate')
  }
}

/** Why the policy cannot be saved, or `null`. */
export function policyError(policy: McpScopePolicy, maxRole: McpPolicyRole): string | null {
  if (policy.project_ids?.length === 0) return 'Choose at least one project.'
  if (policy.environments.length === 0) return 'Choose at least one environment.'
  if (policy.capabilities.length === 0) return 'Choose at least one permission.'
  if (policy.capabilities.some((c) => !isCapabilityGrantable(c, maxRole))) {
    return 'This includes permissions above your role.'
  }
  const limit = policy.preview_ram_limit_mb
  if (limit !== null && (!Number.isInteger(limit) || limit < 64)) {
    return 'Preview memory must be at least 64 MB.'
  }
  const previews = policy.max_previews
  if (previews !== null && (!Number.isInteger(previews) || previews < 1)) {
    return 'Allow at least one preview.'
  }
  if (policy.expires_at !== null && Date.parse(policy.expires_at) <= Date.now()) {
    return 'This connection has expired. Choose a new expiry.'
  }
  return null
}

/**
 * Lowest role that lets the policy work, sent alongside it as the connection's ceiling.
 * Never above `maxRole`.
 */
export function roleForPolicy(policy: McpScopePolicy, maxRole: McpPolicyRole): McpPolicyRole {
  // Deleting a database outright is an admin action. Only a custom policy that opens
  // destructive changes asks for it; presets never do.
  const deletesDatabases =
    policy.preset === 'custom' &&
    policy.capabilities.includes('databases:mutate') &&
    policy.approvals.destructive === 'allow'
  const role = policy.capabilities.reduce<McpPolicyRole>(
    (highest, id) => {
      const needed = capability(id).role
      return ROLE_RANK[needed] > ROLE_RANK[highest] ? needed : highest
    },
    deletesDatabases ? 'admin' : 'viewer',
  )
  return ROLE_RANK[role] > ROLE_RANK[maxRole] ? maxRole : role
}

export function summarizePolicy(policy: McpScopePolicy): string {
  const preset = MCP_PRESETS.find((p) => p.id === policy.preset)?.label ?? 'Custom'
  const count = policy.project_ids?.length
  const projects = count === undefined ? 'All projects' : `${count} ${count === 1 ? 'project' : 'projects'}`
  return `${preset} · ${projects}`
}

export function expiryFromDays(days: number): string {
  return new Date(Date.now() + days * 86_400_000).toISOString()
}

/** Fills the fields a server may leave out. A missing grant is read as no grant, never a default one. */
export function normalizePolicy(
  policy: Pick<McpScopePolicy, 'preset'> &
    Partial<Omit<McpScopePolicy, 'approvals'>> & { approvals?: Partial<McpScopePolicy['approvals']> },
): McpScopePolicy {
  return {
    preset: policy.preset,
    // The server reads a missing list as every project, so this changes nothing.
    project_ids: policy.project_ids ?? null,
    environments: policy.environments ?? [],
    capabilities: policy.capabilities ?? [],
    approvals: { ...BLOCK_ALL, ...policy.approvals },
    preview_ram_limit_mb: policy.preview_ram_limit_mb ?? null,
    max_previews: policy.max_previews ?? null,
    expires_at: policy.expires_at ?? null,
  }
}
