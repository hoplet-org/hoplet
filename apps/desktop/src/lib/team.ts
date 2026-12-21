import type { AuditEntry, Member, Role } from './types'

const ROLE_RANK: Record<Role, number> = {
  viewer: 0,
  developer: 1,
  admin: 2,
  owner: 3,
}

export const ROLE_OPTIONS: { value: Role; label: string }[] = [
  { value: 'viewer', label: 'Viewer' },
  { value: 'developer', label: 'Developer' },
  { value: 'admin', label: 'Admin' },
  { value: 'owner', label: 'Owner' },
]

export function hasRole(role: Role | undefined, min: Role): boolean {
  if (!role) return false
  return ROLE_RANK[role] >= ROLE_RANK[min]
}

/**
 * Mirrors server `check_can_manage`:
 * - requires admin or owner
 * - nobody can manage their own membership
 * - only an owner can manage another admin or owner
 */
export function canManageMember(
  actorRole: Role | undefined,
  actorUserId: string | undefined,
  target: Pick<Member, 'user_id' | 'role'>,
): boolean {
  if (!actorRole || !actorUserId) return false
  if (!hasRole(actorRole, 'admin')) return false
  if (target.user_id === actorUserId) return false
  return actorRole === 'owner' || !hasRole(target.role, 'admin')
}

/** Mirrors server `check_can_grant`: a caller can only grant roles <= their own. */
export function grantableRoles(actorRole: Role | undefined): { value: Role; label: string }[] {
  if (!actorRole) return []
  return ROLE_OPTIONS.filter((option) => hasRole(actorRole, option.value))
}

export function canAccessAudit(role: Role | undefined): boolean {
  return hasRole(role, 'admin')
}

export function canDeployWorkloads(role: Role | undefined): boolean {
  return hasRole(role, 'developer')
}

export function canManageOrganization(role: Role | undefined): boolean {
  return hasRole(role, 'admin')
}

export function canManageAlerts(role: Role | undefined): boolean {
  return hasRole(role, 'admin')
}

export function canManageDatabaseLifecycle(role: Role | undefined): boolean {
  return hasRole(role, 'developer')
}

export function canAdminDatabase(role: Role | undefined): boolean {
  return hasRole(role, 'admin')
}

export function canManageServerSnapshots(role: Role | undefined): boolean {
  return hasRole(role, 'owner')
}

export function canInspectServerSnapshots(role: Role | undefined): boolean {
  return hasRole(role, 'admin')
}

/** Summarizes the loaded date span (oldest -> newest) for an audit list ordered newest-first. */
export function formatAuditSpan(
  entries: Pick<AuditEntry, 'created_at'>[],
  formatDate: (iso: string) => string,
): string | null {
  if (entries.length === 0) return null
  const newest = entries[0]?.created_at
  const oldest = entries[entries.length - 1]?.created_at
  if (!newest || !oldest) return null
  const oldestText = formatDate(oldest)
  const newestText = formatDate(newest)
  return oldestText === newestText ? newestText : `${oldestText} – ${newestText}`
}
