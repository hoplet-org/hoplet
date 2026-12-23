import { useInfiniteQuery, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Bell,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  ExternalLink,
  GitBranch,
  Globe,
  HardDriveDownload,
  History,
  House,
  KeyRound,
  Laptop,
  Lock,
  Network,
  Pencil,
  Plus,
  RefreshCw,
  Save,
  Send,
  ShieldCheck,
  Trash2,
  UserPlus,
  Users,
  X,
} from 'lucide-react'
import { useEffect, useMemo, useState, type ComponentType, type FormEvent } from 'react'
import { toast } from 'sonner'
import { GithubConnectPanel } from '../panels/GithubConnectPanel'
import { ImagePicker } from '../components/ImagePicker'
import { ServerOrgMark } from '../components/MediaImage'
import { SearchInput } from '../components/SearchInput'
import { SegmentedControl } from '../components/SegmentedControl'
import { ServerSnapshotPanel } from '../panels/ServerSnapshotPanel'
import { SkeletonRows } from '../components/SkeletonRows'
import { TlsFingerprintCard } from '../modals/VerifyTlsPinModal'
import { Page, Panel } from '@rig/ui/app/page'
import { EmptyState } from '@rig/ui/app/state'
import { Badge, type BadgeProps } from '@rig/ui/badge'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@rig/ui/banner'
import { Button } from '@rig/ui/button'
import { Checkbox } from '@rig/ui/checkbox'
import { ConfirmDialog } from '@rig/ui/confirm-dialog'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@rig/ui/dialog'
import { Field, FieldDescription, FieldError, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@rig/ui/select'
import { Switch } from '@rig/ui/switch'
import { Tabs, TabsItem } from '@rig/ui/tabs'
import { formatFullTimestamp, isContainerBridge, relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import { ACCENT_PRESETS, usePreferences } from '@/lib/preferences'
import {
  canAccessAudit,
  canManageAlerts,
  canManageMember,
  canManageOrganization,
  formatAuditSpan,
  grantableRoles,
} from '@/lib/team'
import type {
  AccessMode,
  AlertChannel,
  AlertEvent,
  AuditEntry,
  MemberWithPassword,
  NetworkInfo,
  PairingCode,
  Role,
  ServerView,
} from '@/lib/types'
import { cn } from '@rig/ui/lib/utils'

export type SettingsTab =
  | 'general'
  | 'backup'
  | 'github'
  | 'team'
  | 'devices'
  | 'alerts'
  | 'audit'

interface SettingsViewProps {
  server: ServerView
  servers: ServerView[]
  tab: SettingsTab
  onTabChange: (tab: SettingsTab) => void
  onServersChanged: () => void
  onRefreshServer: () => void
}

type DesktopTlsMode = 'auto' | 'internal' | 'tailscale' | 'off'

const RECOVERY_ACCESS_CMD = 'sudo -u rig rig-server --data-dir /var/lib/rig dashboard-access public'
const RECOVERY_DOMAIN_CMD = 'sudo -u rig rig-server --data-dir /var/lib/rig dashboard-domain --clear'

const TLS_ITEMS: { value: DesktopTlsMode; label: string }[] = [
  { value: 'auto', label: "Automatic (Let's Encrypt)" },
  { value: 'internal', label: 'Private CA' },
  { value: 'tailscale', label: 'Tailscale' },
  { value: 'off', label: 'Off (plain HTTP)' },
]

const ACCESS_MODES: { value: AccessMode; title: string; hint: string; icon: typeof Globe }[] = [
  { value: 'public', title: 'Anywhere', hint: 'Any network that can reach this server.', icon: Globe },
  { value: 'lan', title: 'Local network', hint: 'Private LAN ranges (192.168.x.x, 10.x.x.x).', icon: House },
  { value: 'tailscale', title: 'Tailnet', hint: 'Devices authenticated on your Tailscale network.', icon: Network },
  { value: 'local', title: 'Local only', hint: 'Loopback 127.0.0.1 / ::1 only; Caddy drops the dashboard route.', icon: Lock },
]

function isIpLiteral(value: string): boolean {
  const s = value.trim().replace(/^\[|\]$/g, '')
  if (!s) return false
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(s)) {
    return s.split('.').every((part) => Number(part) <= 255)
  }
  return s.includes(':')
}

const ALL_ALERT_EVENTS: { id: AlertEvent; label: string }[] = [
  { id: 'deploy_failed', label: 'Deploy failed' },
  { id: 'app_crashed', label: 'App crashed' },
  { id: 'app_down', label: 'App down' },
  { id: 'disk_low', label: 'Disk low' },
  { id: 'backup_failed', label: 'Backup failed' },
]

const ENV_COLORS: {
  value: string
  label: string
  dot: string
  badgeColor: NonNullable<BadgeProps['color']>
}[] = [
  { value: 'emerald', label: 'Emerald', dot: 'bg-ok', badgeColor: 'emerald' },
  { value: 'amber', label: 'Amber', dot: 'bg-warn', badgeColor: 'amber' },
  { value: 'red', label: 'Red', dot: 'bg-fail', badgeColor: 'red' },
  { value: 'blue', label: 'Blue', dot: 'bg-busy', badgeColor: 'blue' },
  { value: 'gray', label: 'Neutral', dot: 'bg-idle', badgeColor: 'gray' },
]

const ROLE_ORDER: Role[] = ['viewer', 'developer', 'admin', 'owner']
const PAIRING_TTLS: { value: string; label: string; secs: number }[] = [
  { value: '300', label: '5 min', secs: 300 },
  { value: '600', label: '10 min', secs: 600 },
  { value: '900', label: '15 min', secs: 900 },
]

function CopyPill({ value, label, wrap = false }: { value: string; label?: string; wrap?: boolean }) {
  return (
    <span
      className={cn(
        'inline-flex max-w-full gap-1 rounded-md border border-border/80 bg-surface/70 py-0.5 pr-1 pl-2 font-mono text-caption text-foreground',
        wrap ? 'items-start' : 'items-center',
      )}
    >
      <span className={cn('min-w-0', wrap ? 'whitespace-pre-wrap break-all py-0.5' : 'truncate')}>
        {value}
      </span>
      <Button
        type="button"
        variant="ghost"
        size="icon-compact"
        className="size-5 shrink-0"
        aria-label={label ?? `Copy ${value}`}
        onClick={() => {
          void navigator.clipboard.writeText(value)
          toast.success(`Copied ${value}`)
        }}
      >
        <Copy className="size-3" />
      </Button>
    </span>
  )
}

export function SettingsView({
  server,
  servers,
  tab,
  onTabChange,
  onServersChanged,
  onRefreshServer,
}: SettingsViewProps) {
  const qc = useQueryClient()
  const { resolvedTheme } = usePreferences()
  const setTab = onTabChange
  const [pairing, setPairing] = useState<PairingCode | null>(null)
  const [pairRole, setPairRole] = useState<Role | null>(null)
  const [pairTtl, setPairTtl] = useState<string>('300')
  const [creatingPair, setCreatingPair] = useState(false)
  const [showBridges, setShowBridges] = useState(false)
  const [addMemberOpen, setAddMemberOpen] = useState(false)
  const [addAlertOpen, setAddAlertOpen] = useState(false)

  const mcpPolicyQuery = useQuery({
    queryKey: ['desktop', server.id, 'mcp-policy'],
    queryFn: () => desktopApi.getMcpPolicy(server.id),
    enabled: tab === 'general',
  })
  const [savingMcpPolicy, setSavingMcpPolicy] = useState(false)

  // Org settings (valid preset accent names + env badge color)
  const [orgName, setOrgName] = useState('')
  const [accentColor, setAccentColor] = useState('emerald')
  const [envLabel, setEnvLabel] = useState('')
  const [envColor, setEnvColor] = useState('emerald')
  const [orgDirty, setOrgDirty] = useState(false)
  const [logoEditorOpen, setLogoEditorOpen] = useState(false)
  const [savingOrg, setSavingOrg] = useState(false)

  // Team
  const [memberName, setMemberName] = useState('')
  const [memberEmail, setMemberEmail] = useState('')
  const [memberRole, setMemberRole] = useState<Role>('developer')
  const [addingMember, setAddingMember] = useState(false)
  const [tempCreds, setTempCreds] = useState<MemberWithPassword | null>(null)

  // GitHub repos search
  const [ghRepoFilter, setGhRepoFilter] = useState('')

  // Alerts
  const [alertName, setAlertName] = useState('')
  const [alertUrl, setAlertUrl] = useState('')
  const [alertEvents, setAlertEvents] = useState<AlertEvent[]>(['deploy_failed', 'app_crashed'])
  const [addingAlert, setAddingAlert] = useState(false)
  const [editingAlert, setEditingAlert] = useState<AlertChannel | null>(null)
  const [editAlertName, setEditAlertName] = useState('')
  const [editAlertEvents, setEditAlertEvents] = useState<AlertEvent[]>([])
  const [savingAlert, setSavingAlert] = useState(false)
  const [togglingAlertId, setTogglingAlertId] = useState<string | null>(null)
  const [testingAlertId, setTestingAlertId] = useState<string | null>(null)
  const [lastSigningSecret, setLastSigningSecret] = useState<string | null>(null)

  const [auditFilter, setAuditFilter] = useState('')
  const [debouncedAuditFilter, setDebouncedAuditFilter] = useState('')
  const [auditSince, setAuditSince] = useState('')
  const [auditUntil, setAuditUntil] = useState('')
  const [selectedAuditEntry, setSelectedAuditEntry] = useState<AuditEntry | null>(null)
  const [confirmState, setConfirmState] = useState<{
    title: string
    description: string
    target?: string
    confirmLabel: string
    tone: 'danger' | 'warning'
    action: () => void | Promise<void>
  } | null>(null)

  const settingsQuery = useQuery({
    queryKey: ['desktop', server.id, 'settings'],
    queryFn: () => desktopApi.getServerSettings(server.id),
  })

  const data = settingsQuery.data
  const ghApp = data?.github?.app ?? null
  const myRole = data?.me?.role
  const myUserId = data?.me?.user.id
  const isAdmin = canAccessAudit(myRole)
  const canEditOrg = canManageOrganization(myRole)
  const canEditAlerts = canManageAlerts(myRole)
  const isDeveloper = myRole === 'developer' || isAdmin
  const isOwner = myRole === 'owner'
  const allowedGrantRoles = useMemo(() => grantableRoles(myRole), [myRole])
  const effectiveMemberRole: Role = allowedGrantRoles.some((r) => r.value === memberRole)
    ? memberRole
    : (allowedGrantRoles.find((r) => r.value === 'developer')?.value ??
      allowedGrantRoles[0]?.value ??
      'viewer')
  const membersSection = data?.sections?.members

  useEffect(() => {
    const t = setTimeout(() => setDebouncedAuditFilter(auditFilter.trim()), 250)
    return () => clearTimeout(t)
  }, [auditFilter])

  useEffect(() => {
    if (myRole && !isAdmin && (tab === 'audit' || tab === 'alerts')) {
      setTab('general')
    }
  }, [isAdmin, myRole, setTab, tab])

  const auditRangeInvalid = Boolean(auditSince && auditUntil && auditSince > auditUntil)
  const auditQuery = useInfiniteQuery({
    queryKey: [
      'desktop',
      server.id,
      'audit',
      { q: debouncedAuditFilter, since: auditSince, until: auditUntil },
    ],
    queryFn: ({ pageParam }) =>
      desktopApi.queryAudit(server.id, {
        limit: 50,
        before: pageParam ?? null,
        q: debouncedAuditFilter || null,
        since: auditSince || null,
        until: auditUntil || null,
      }),
    initialPageParam: null as string | null,
    getNextPageParam: (lastPage) =>
      lastPage.has_more ? (lastPage.next_cursor ?? undefined) : undefined,
    enabled: tab === 'audit' && isAdmin && !auditRangeInvalid,
  })

  const auditEntries = useMemo(
    () => auditQuery.data?.pages.flatMap((page) => page.entries) ?? [],
    [auditQuery.data],
  )
  const auditSpan = formatAuditSpan(auditEntries, formatFullTimestamp)
  const hasAuditFilters = Boolean(auditFilter.trim() || auditSince || auditUntil)

  const githubReposQuery = useQuery({
    queryKey: ['desktop', server.id, 'github-repos'],
    queryFn: () => desktopApi.listGithubRepos(server.id),
    enabled: tab === 'github' && Boolean(ghApp) && isDeveloper,
  })

  useEffect(() => {
    if (!data?.me?.org || orgDirty) return
    setOrgName(data.me.org.name)
    const presetMatch = ACCENT_PRESETS.some((p) => p.value === data.me?.org.accent_color)
    setAccentColor(presetMatch ? data.me.org.accent_color : 'emerald')
    setEnvLabel(data.me.org.env_label ?? '')
    const envMatch = ENV_COLORS.some((c) => c.value === data.me?.org.env_color)
    setEnvColor(envMatch && data.me.org.env_color ? data.me.org.env_color : 'emerald')
  }, [data?.me?.org, orgDirty])

  const filteredGhRepos = useMemo(() => {
    const repos = githubReposQuery.data ?? []
    const q = ghRepoFilter.trim().toLowerCase()
    if (!q) return repos
    return repos.filter(
      (r) =>
        r.full_name.toLowerCase().includes(q) ||
        r.default_branch.toLowerCase().includes(q),
    )
  }, [ghRepoFilter, githubReposQuery.data])

  const lanAddresses = data?.network?.lan_addresses ?? []
  const primaryLan = lanAddresses.filter((ip) => !isContainerBridge(ip))
  const bridgeLan = lanAddresses.filter((ip) => isContainerBridge(ip))
  const visibleLan = primaryLan.length > 0 ? (showBridges ? lanAddresses : primaryLan) : lanAddresses

  async function saveOrg(e: FormEvent) {
    e.preventDefault()
    setSavingOrg(true)
    try {
      const trimmedEnv = envLabel.trim()
      await desktopApi.updateOrganization(server.id, {
        name: orgName.trim() || undefined,
        accent_color: accentColor,
        env_label: trimmedEnv,
        env_color: trimmedEnv ? envColor : '',
      })
      setOrgDirty(false)
      toast.success('Updated organization settings')
      void settingsQuery.refetch()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setSavingOrg(false)
    }
  }

  const maxPairRole: Role = myRole ?? 'viewer'
  const allowedPairRoles = ROLE_ORDER.slice(0, ROLE_ORDER.indexOf(maxPairRole) + 1)
  const effectivePairRole: Role =
    pairRole && allowedPairRoles.includes(pairRole) ? pairRole : maxPairRole

  async function generateCode() {
    setCreatingPair(true)
    try {
      const ttlSecs = PAIRING_TTLS.find((t) => t.value === pairTtl)?.secs ?? 300
      const p = await desktopApi.createPairingCode(server.id, {
        role: effectivePairRole,
        expiresInSecs: ttlSecs,
      })
      setPairing(p)
    } catch (e) {
      toast.error(String(e))
    } finally {
      setCreatingPair(false)
    }
  }

  async function handleAddMember(e: FormEvent) {
    e.preventDefault()
    if (!memberName.trim() || !memberEmail.trim()) return
    setAddingMember(true)
    try {
      const created = await desktopApi.addMember(server.id, {
        name: memberName.trim(),
        email: memberEmail.trim(),
        role: effectiveMemberRole,
      })
      setTempCreds(created)
      setMemberName('')
      setMemberEmail('')
      setAddMemberOpen(false)
      toast.success(`Added ${created.member.name}`)
      void settingsQuery.refetch()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setAddingMember(false)
    }
  }

  async function handleAddAlert(e: FormEvent) {
    e.preventDefault()
    if (!alertName.trim() || !alertUrl.trim() || alertEvents.length === 0) return
    setAddingAlert(true)
    try {
      const res = await desktopApi.createAlertChannel(server.id, {
        name: alertName.trim(),
        url: alertUrl.trim(),
        events: alertEvents,
      })
      setLastSigningSecret(res.signing_secret)
      setAlertName('')
      setAlertUrl('')
      setAddAlertOpen(false)
      toast.success('Alert channel created')
      void settingsQuery.refetch()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setAddingAlert(false)
    }
  }

  function openEditAlert(ch: AlertChannel) {
    setEditingAlert(ch)
    setEditAlertName(ch.name)
    setEditAlertEvents([...ch.events])
  }

  async function handleSaveAlertEdit(e: FormEvent) {
    e.preventDefault()
    if (!editingAlert || !editAlertName.trim() || editAlertEvents.length === 0) return
    setSavingAlert(true)
    try {
      await desktopApi.updateAlertChannel(server.id, editingAlert.id, {
        name: editAlertName.trim(),
        events: editAlertEvents,
      })
      setEditingAlert(null)
      toast.success('Alert channel updated')
      void settingsQuery.refetch()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setSavingAlert(false)
    }
  }

  async function handleToggleAlert(ch: AlertChannel) {
    setTogglingAlertId(ch.id)
    try {
      await desktopApi.updateAlertChannel(server.id, ch.id, { enabled: !ch.enabled })
      toast.success(ch.enabled ? `Paused ${ch.name}` : `Enabled ${ch.name}`)
      void settingsQuery.refetch()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setTogglingAlertId(null)
    }
  }

  const accessCount = (data?.members.length ?? 0) + (data?.devices.length ?? 0)
  const settingsTabs: {
    id: SettingsTab
    label: string
    icon: ComponentType<{ size?: number; strokeWidth?: number; className?: string }>
  }[] = [
    { id: 'general', label: 'General', icon: Globe },
    { id: 'github', label: 'GitHub', icon: GitBranch },
    {
      id: tab === 'team' ? 'team' : 'devices',
      label: accessCount ? `Access (${accessCount})` : 'Access',
      icon: Users,
    },
    ...(canEditAlerts
      ? [
          {
            id: 'alerts' as SettingsTab,
            label: data?.alerts.length ? `Alerts (${data.alerts.length})` : 'Alerts',
            icon: Bell,
          },
        ]
      : []),
    { id: 'backup', label: 'Backup', icon: HardDriveDownload },
    ...(isAdmin ? [{ id: 'audit' as SettingsTab, label: 'Audit', icon: History }] : []),
  ]
  const activeTabIndex = Math.max(
    0,
    settingsTabs.findIndex((t) =>
      t.label.startsWith('Access') ? tab === 'team' || tab === 'devices' : t.id === tab,
    ),
  )

  const webhookFullUrl =
    data?.github?.webhook_full_url ||
    (data?.github?.webhook_url
      ? `${server.url.replace(/\/$/, '')}${data.github.webhook_url}`
      : null)

  return (
    <Page
      title="Settings"
      description={
        <span className="inline-flex flex-wrap items-center gap-2 font-mono text-caption">
          <span className="font-sans font-medium text-foreground">{server.name}</span>
          <span>·</span>
          <span>{server.url}</span>
          {data?.me?.role && (
            <Badge variant="solid" color="gray" size="compact" className="font-sans capitalize">
              {data.me.role}
            </Badge>
          )}
        </span>
      }
      actions={
        <Button
          type="button"
          variant="tertiary"
          leadingIcon={RefreshCw}
          loading={settingsQuery.isFetching || (tab === 'audit' && auditQuery.isFetching)}
          onClick={() => {
            void settingsQuery.refetch()
            if (tab === 'audit' && isAdmin && !auditRangeInvalid) {
              void auditQuery.refetch()
            }
          }}
        >
          Refresh
        </Button>
      }
    >
      {settingsQuery.isError && (
        <Banner role="alert" status="error" contrast="high" size="compact">
          <BannerTitle>Could not load server settings</BannerTitle>
          <BannerDescription>{String(settingsQuery.error)}</BannerDescription>
          <BannerActions>
            <BannerAction onClick={() => void settingsQuery.refetch()}>Retry</BannerAction>
          </BannerActions>
        </Banner>
      )}

      {/* Full-width single-column settings with horizontal tab navigation */}
      <div className="scroll-fade-x overflow-x-auto border-b border-border/80 pb-2.5 scrollbar-hide">
        <Tabs
          variant="underline"
          size="compact"
          selectedIndex={activeTabIndex}
          onSelect={(idx) => {
            const next = settingsTabs[idx]
            if (next) setTab(next.id)
          }}
          aria-label="Settings sections"
        >
          {settingsTabs.map((item, idx) => (
            <TabsItem key={item.id} index={idx} label={item.label} />
          ))}
        </Tabs>
      </div>

      {/* GENERAL & NETWORK */}
      {tab === 'general' && (
        <div className="space-y-4">
          <Panel
            title="Organization & Branding"
            actions={
              orgDirty ? (
                <Badge variant="solid" color="amber" size="compact">
                  Unsaved changes
                </Badge>
              ) : undefined
            }
            flush
          >
            {/* Flush identity & logo bar (outside saveOrg form so ImagePicker never nests a form) */}
            <div className="border-b border-border/80 px-4 py-3.5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex min-w-0 items-center gap-3">
                  <ServerOrgMark
                    serverId={server.id}
                    logoUrl={data?.me?.org.logo_url}
                    name={orgName || data?.me?.org.name || server.name}
                    className="size-10 shrink-0"
                  />
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-subtitle font-semibold text-foreground">
                        {orgName.trim() || data?.me?.org.name || server.name}
                      </span>
                      {envLabel.trim() && (
                        <Badge
                          variant="solid"
                          color={
                            ENV_COLORS.find((c) => c.value === envColor)?.badgeColor ?? 'gray'
                          }
                          size="compact"
                        >
                          {envLabel.trim()}
                        </Badge>
                      )}
                    </div>
                    <div className="truncate font-mono text-caption text-muted-foreground">
                      {server.url}
                    </div>
                  </div>
                </div>
                {canEditOrg && (
                  <Button
                    type="button"
                    variant="tertiary"
                    size="compact"
                    onClick={() => setLogoEditorOpen((v) => !v)}
                  >
                    {logoEditorOpen ? 'Hide Logo Picker' : 'Change Logo'}
                  </Button>
                )}
              </div>

              {canEditOrg && logoEditorOpen && (
                <div className="mt-3.5 border-t border-border/70 pt-3.5">
                  <ImagePicker
                    currentUrl={data?.me?.org.logo_url}
                    onUpload={async (contentType, dataBase64) => {
                      await desktopApi.uploadOrgLogo(server.id, {
                        content_type: contentType,
                        data_base64: dataBase64,
                      })
                      toast.success('Uploaded organization logo')
                      void settingsQuery.refetch()
                    }}
                    onSelectUrl={async (url) => {
                      await desktopApi.updateOrganization(server.id, { logo_url: url })
                      toast.success('Updated organization logo URL')
                      void settingsQuery.refetch()
                    }}
                    onReset={async () => {
                      await desktopApi.deleteOrgLogo(server.id)
                      toast.success('Reset organization logo to default mark')
                      void settingsQuery.refetch()
                    }}
                  />
                </div>
              )}
            </div>

            {canEditOrg ? (
            <form onSubmit={saveOrg} className="space-y-4 p-4">
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <Field>
                  <FieldLabel htmlFor="org-name">Organization Name</FieldLabel>
                  <Input
                    id="org-name"
                    type="text"
                    value={orgName}
                    onChange={(e) => {
                      setOrgName(e.target.value)
                      setOrgDirty(true)
                    }}
                    placeholder="My Homelab"
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="org-env">Environment Badge</FieldLabel>
                  <div className="flex items-center gap-1.5">
                    <Input
                      id="org-env"
                      type="text"
                      value={envLabel}
                      onChange={(e) => {
                        setEnvLabel(e.target.value)
                        setOrgDirty(true)
                      }}
                      placeholder="production, staging, homelab…"
                      maxLength={24}
                      className="flex-1"
                    />
                    {envLabel.trim() && (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        aria-label="Clear environment badge"
                        title="Clear badge"
                        onClick={() => {
                          setEnvLabel('')
                          setOrgDirty(true)
                        }}
                      >
                        <X />
                      </Button>
                    )}
                  </div>
                </Field>
              </div>

              {envLabel.trim().length > 0 && (
                <Field>
                  <FieldLabel>Environment Badge Color</FieldLabel>
                  <div className="flex flex-wrap items-center gap-1.5">
                    {ENV_COLORS.map((c) => {
                      const active = envColor === c.value
                      return (
                        <button
                          key={c.value}
                          type="button"
                          onClick={() => {
                            setEnvColor(c.value)
                            setOrgDirty(true)
                          }}
                          className={cn(
                            'inline-flex h-7 items-center gap-1.5 rounded-full border px-2.5 text-caption transition-colors',
                            active
                              ? 'border-primary bg-primary/12 font-medium text-foreground'
                              : 'border-border bg-surface text-muted-foreground hover:text-foreground',
                          )}
                        >
                          <span className={cn('size-2 rounded-full', c.dot)} />
                          {c.label}
                        </button>
                      )
                    })}
                  </div>
                </Field>
              )}

              <Field>
                <FieldLabel>Organization Accent Color</FieldLabel>
                <div className="flex flex-wrap gap-1.5">
                  {ACCENT_PRESETS.map((preset) => {
                    const active = accentColor === preset.value
                    const swatch =
                      resolvedTheme === 'dark' ? preset.swatchDark : preset.swatchLight
                    return (
                      <button
                        key={preset.value}
                        type="button"
                        onClick={() => {
                          setAccentColor(preset.value)
                          setOrgDirty(true)
                        }}
                        className={cn(
                          'inline-flex items-center gap-2 rounded-full border px-2.5 py-1 text-caption font-medium transition-colors duration-80',
                          active
                            ? 'border-primary bg-primary/12 text-foreground'
                            : 'border-border bg-surface text-muted-foreground hover:bg-hover hover:text-foreground',
                        )}
                      >
                        <span
                          className="flex size-3.5 items-center justify-center rounded-full"
                          style={{ backgroundColor: swatch }}
                        >
                          {active && (
                            <Check className="size-2.5 text-primary-foreground" strokeWidth={2.5} />
                          )}
                        </span>
                        {preset.label}
                      </button>
                    )
                  })}
                </div>
              </Field>

              <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border/80 pt-3.5">
                <span className="truncate text-caption text-muted-foreground">
                  Signed in as{' '}
                  <span className="font-mono text-foreground">
                    {data?.me?.user.email ?? server.user_email ?? '—'}
                  </span>{' '}
                  ({data?.me?.role ?? 'member'})
                </span>
                <Button type="submit" variant="primary" size="compact" leadingIcon={Save} loading={savingOrg}>
                  Save Organization
                </Button>
              </div>
            </form>
            ) : (
              <dl className="divide-y divide-border/70 text-body">
                <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                  <dt className="text-caption text-muted-foreground">Organization Name</dt>
                  <dd className="truncate font-medium text-foreground">
                    {data?.me?.org.name || server.name}
                  </dd>
                </div>
                <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                  <dt className="text-caption text-muted-foreground">Environment Badge</dt>
                  <dd className="text-foreground">
                    {envLabel.trim() ? (
                      <Badge
                        variant="solid"
                        color={
                          ENV_COLORS.find((c) => c.value === envColor)?.badgeColor ?? 'gray'
                        }
                        size="compact"
                      >
                        {envLabel.trim()}
                      </Badge>
                    ) : (
                      <span className="text-muted-foreground">None</span>
                    )}
                  </dd>
                </div>
                <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                  <dt className="text-caption text-muted-foreground">Accent Color</dt>
                  <dd className="flex items-center gap-2 capitalize text-foreground">
                    <span
                      className="size-3 rounded-full"
                      style={{
                        backgroundColor:
                          (resolvedTheme === 'dark'
                            ? ACCENT_PRESETS.find((p) => p.value === accentColor)?.swatchDark
                            : ACCENT_PRESETS.find((p) => p.value === accentColor)?.swatchLight) ??
                          '#10b981',
                      }}
                    />
                    {accentColor}
                  </dd>
                </div>
                <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 text-caption text-muted-foreground">
                  <span>
                    Signed in as{' '}
                    <span className="font-mono text-foreground">
                      {data?.me?.user.email ?? server.user_email ?? '—'}
                    </span>{' '}
                    ({data?.me?.role ?? 'member'})
                  </span>
                  <span>Admin role required to edit organization settings.</span>
                </div>
              </dl>
            )}
          </Panel>

          <Panel title="MCP Agent Config Policy" flush>
            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2.5 px-4 py-3.5">
              <div className="min-w-0">
                <div className="text-body font-medium text-foreground">
                  Default policy for <code className="font-mono text-caption">rig_apply_config</code>
                </div>
                <div className="mt-0.5 text-caption text-muted-foreground">
                  {(mcpPolicyQuery.data?.mcp_apply ?? 'approval') === 'deny'
                    ? 'All MCP and non-interactive config changes are blocked.'
                    : 'Destructive rig.toml operations always require approval.'}
                  {!isAdmin && ' · Admin role required to change.'}
                </div>
              </div>
              <SegmentedControl<'allow' | 'approval' | 'deny'>
                aria-label="MCP apply policy"
                disabled={savingMcpPolicy || !isAdmin}
                value={mcpPolicyQuery.data?.mcp_apply ?? 'approval'}
                onChange={async (mode) => {
                  if (!isAdmin) return
                  setSavingMcpPolicy(true)
                  try {
                    await desktopApi.setMcpPolicy(server.id, mode)
                    toast.success(`MCP apply policy set to ${mode}`)
                    void mcpPolicyQuery.refetch()
                  } catch (e) {
                    toast.error(String(e))
                  } finally {
                    setSavingMcpPolicy(false)
                  }
                }}
                options={[
                  { value: 'allow', label: 'Allow safe' },
                  { value: 'approval', label: 'Require approval' },
                  { value: 'deny', label: 'Deny all' },
                ]}
              />
            </div>
          </Panel>

          <Panel
            title={
              <>
                <ShieldCheck className="size-4 text-muted-foreground" />
                Network &amp; Connection
              </>
            }
            flush
          >
            <dl className="divide-y divide-border/70 text-body">
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">Connected Endpoint</dt>
                <dd className="min-w-0">
                  <CopyPill value={server.url} label="Copy connected endpoint" />
                </dd>
              </div>
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">Server Version</dt>
                <dd className="font-mono text-caption text-foreground tabular-nums">
                  {server.meta
                    ? `v${server.meta.server_version} (API v${server.meta.api_version}) · ${server.meta.mode ?? 'full'} · ${server.meta.access ?? data?.network?.dashboard_access ?? '—'}`
                    : 'Unknown'}
                </dd>
              </div>
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">Public IP</dt>
                <dd className="min-w-0">
                  {data?.network?.public_ip ? (
                    <CopyPill value={data.network.public_ip} label="Copy server public IP" />
                  ) : (
                    <span className="font-mono text-caption text-muted-foreground">
                      {settingsQuery.isPending ? 'Detecting…' : 'Not detected'}
                    </span>
                  )}
                </dd>
              </div>
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">Your Address</dt>
                <dd className="font-mono text-caption text-foreground">
                  {data?.network?.your_address ?? '—'}
                </dd>
              </div>

              {data?.network && (
                <>
                  <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                    <dt className="text-caption text-muted-foreground">LAN Addresses</dt>
                    <dd className="flex flex-wrap items-center gap-1.5">
                      {visibleLan.length > 0 ? (
                        visibleLan.map((ip) => <CopyPill key={ip} value={ip} />)
                      ) : (
                        <span className="font-mono text-caption text-muted-foreground">—</span>
                      )}
                      {primaryLan.length > 0 && bridgeLan.length > 0 && (
                        <button
                          type="button"
                          onClick={() => setShowBridges((v) => !v)}
                          className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-caption text-muted-foreground transition-colors hover:bg-hover hover:text-foreground"
                        >
                          {showBridges ? 'Hide bridges' : `+${bridgeLan.length} bridge`}
                          <ChevronDown
                            className={cn('size-3 transition-transform', showBridges && 'rotate-180')}
                          />
                        </button>
                      )}
                    </dd>
                  </div>

                  <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                    <dt className="text-caption text-muted-foreground">Tailscale</dt>
                    <dd className="flex flex-wrap items-center gap-1.5">
                      {data.network.tailscale ? (
                        <>
                          {data.network.tailscale.dns_name && (
                            <CopyPill value={data.network.tailscale.dns_name} />
                          )}
                          {data.network.tailscale.addresses.map((ip) => (
                            <CopyPill key={ip} value={ip} />
                          ))}
                        </>
                      ) : (
                        <span className="font-mono text-caption text-muted-foreground">
                          Not detected
                        </span>
                      )}
                    </dd>
                  </div>

                  {data.network.dashboard_domain && (
                    <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                      <dt className="text-caption text-muted-foreground">Dashboard Domain</dt>
                      <dd className="flex flex-wrap items-center gap-2">
                        <CopyPill value={data.network.dashboard_domain.host} />
                        <Badge variant="solid" color="gray" size="compact" className="font-mono">
                          TLS: {data.network.dashboard_domain.tls_mode}
                        </Badge>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          aria-label="Open dashboard in browser"
                          onClick={() => {
                            const d = data.network!.dashboard_domain!
                            const scheme = d.tls_mode === 'off' ? 'http' : 'https'
                            void desktopApi.openExternalUrl(`${scheme}://${d.host}/`)
                          }}
                        >
                          <ExternalLink />
                        </Button>
                      </dd>
                    </div>
                  )}
                </>
              )}

              {server.pinned_tls_sha256 && (
                <div className="px-4 py-3">
                  <TlsFingerprintCard
                    label="Pinned TLS certificate SHA-256"
                    fingerprint={server.pinned_tls_sha256}
                    tone="muted"
                  />
                </div>
              )}
            </dl>
          </Panel>

          {data?.network && (
            <>
              <DesktopDashboardDomainPanel
                serverId={server.id}
                network={data.network}
                canEdit={isOwner}
                onSaved={() => {
                  void settingsQuery.refetch()
                  onRefreshServer()
                }}
              />
              <DesktopDashboardAccessPanel
                serverId={server.id}
                network={data.network}
                canEdit={isOwner}
                onSaved={() => {
                  void settingsQuery.refetch()
                  onRefreshServer()
                }}
              />
            </>
          )}
        </div>
      )}

      {/* FULL SERVER SNAPSHOT BACKUP, REMINDERS & CROSS-SERVER RESTORE */}
      {tab === 'backup' && (
        <ServerSnapshotPanel
          server={server}
          servers={servers}
          role={myRole}
          onServersChanged={onServersChanged}
          onRefreshServer={onRefreshServer}
        />
      )}

      {/* GITHUB INTEGRATION */}
      {tab === 'github' && (
        <div className="space-y-4">
          {settingsQuery.isPending && !data ? (
            <Panel flush>
              <SkeletonRows rows={3} />
            </Panel>
          ) : !ghApp ? (
            isAdmin ? (
              <Panel
                title="Connect GitHub App"
                description="One private GitHub App shared across all projects on this server."
              >
                <GithubConnectPanel
                  serverId={server.id}
                  serverUrl={server.url}
                  onConnected={(status) => {
                    qc.setQueryData(['desktop', server.id, 'github-status'], status)
                    void settingsQuery.refetch()
                    void qc.invalidateQueries({ queryKey: ['desktop', server.id, 'github-repos'] })
                  }}
                />
              </Panel>
            ) : (
              <Panel>
                <div className="flex items-center gap-2.5 text-body text-muted-foreground">
                  <GitBranch className="size-4 shrink-0 text-muted-foreground/80" />
                  <span>No GitHub App connected. Ask an admin to connect one.</span>
                </div>
              </Panel>
            )
          ) : (
            <>
              <Panel flush>
                <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3.5">
                  <div className="min-w-0">
                    <div className="flex items-center gap-2 text-subtitle font-medium text-foreground">
                      <GitBranch className="size-4 shrink-0 text-muted-foreground" />
                      <span className="truncate">{ghApp.name}</span>
                    </div>
                    <div className="mt-0.5 text-caption text-muted-foreground">
                      Owned by {ghApp.owner} · connected {relativeTime(ghApp.created_at)}
                    </div>
                  </div>
                  {isAdmin && (
                    <div className="flex flex-wrap items-center gap-2">
                      <Button
                        type="button"
                        variant="primary"
                        size="compact"
                        trailingIcon={ExternalLink}
                        onClick={() => void desktopApi.openExternalUrl(ghApp.install_url)}
                      >
                        Install on Repositories
                      </Button>
                      <Button
                        type="button"
                        variant="tertiary"
                        size="compact"
                        trailingIcon={ExternalLink}
                        onClick={() => void desktopApi.openExternalUrl(ghApp.html_url)}
                      >
                        App Settings
                      </Button>
                    </div>
                  )}
                </div>
              </Panel>

              {isDeveloper && (
                <Panel
                  title={
                    <span className="tabular-nums">
                      Installed Repositories ({githubReposQuery.data?.length ?? 0})
                    </span>
                  }
                  actions={
                    <div className="flex items-center gap-2">
                      <SearchInput
                        value={ghRepoFilter}
                        onChange={setGhRepoFilter}
                        placeholder="Filter repos…"
                        className="w-44"
                      />
                      <Button
                        type="button"
                        variant="tertiary"
                        size="compact"
                        leadingIcon={RefreshCw}
                        loading={githubReposQuery.isFetching}
                        onClick={() => void githubReposQuery.refetch()}
                      >
                        Refresh
                      </Button>
                    </div>
                  }
                  flush
                >
                  {githubReposQuery.isPending ? (
                    <SkeletonRows rows={4} />
                  ) : githubReposQuery.isError ? (
                    <div className="p-4">
                      <Banner status="error" contrast="high" size="compact">
                        <BannerDescription>{String(githubReposQuery.error)}</BannerDescription>
                      </Banner>
                    </div>
                  ) : filteredGhRepos.length === 0 ? (
                    <div className="p-6">
                      <EmptyState
                        icon={GitBranch}
                        title={
                          (githubReposQuery.data?.length ?? 0) === 0
                            ? 'No repositories installed yet'
                            : 'No matching repositories'
                        }
                        action={
                          isAdmin && (githubReposQuery.data?.length ?? 0) === 0 ? (
                            <Button
                              type="button"
                              variant="primary"
                              trailingIcon={ExternalLink}
                              onClick={() => void desktopApi.openExternalUrl(ghApp.install_url)}
                            >
                              Choose Repositories on GitHub
                            </Button>
                          ) : undefined
                        }
                      >
                        {(githubReposQuery.data?.length ?? 0) === 0
                          ? isAdmin
                            ? 'Install the App on the repositories you want to deploy, then click Refresh.'
                            : 'Ask an admin to install the App on repositories.'
                          : 'Try a different search term.'}
                      </EmptyState>
                    </div>
                  ) : (
                    <div className="divide-y divide-border/80 text-body">
                      {filteredGhRepos.map((repo) => (
                        <div
                          key={repo.full_name}
                          className="flex items-center justify-between gap-3 px-4 py-2.5"
                        >
                          <div className="flex min-w-0 items-center gap-2.5">
                            {repo.private ? (
                              <Lock className="size-3.5 shrink-0 text-muted-foreground" />
                            ) : (
                              <Globe className="size-3.5 shrink-0 text-muted-foreground/70" />
                            )}
                            <span className="truncate font-medium text-foreground">
                              {repo.full_name}
                            </span>
                            <Badge variant="solid" color="gray" size="compact" className="font-mono">
                              {repo.default_branch}
                            </Badge>
                          </div>
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-compact"
                            title="Copy clone URL"
                            aria-label={`Copy clone URL for ${repo.full_name}`}
                            onClick={() => {
                              void navigator.clipboard.writeText(repo.clone_url)
                              toast.success(`Copied ${repo.clone_url}`)
                            }}
                          >
                            <Copy />
                          </Button>
                        </div>
                      ))}
                    </div>
                  )}
                </Panel>
              )}
            </>
          )}

          {ghApp && data?.github && (
            <Banner status="info" contrast="low">
              <BannerTitle>Webhooks &amp; Private Network Polling</BannerTitle>
              <BannerDescription>
                {data.github.poll_interval > 0
                  ? `Rig polls deploy-on-push branches every ${data.github.poll_interval}s when GitHub webhooks cannot reach this server.`
                  : 'Branch polling is disabled on this server (--poll-interval 0).'}
                {webhookFullUrl && (
                  <div className="mt-2 min-w-0">
                    <CopyPill value={webhookFullUrl} label="Copy GitHub webhook URL" wrap />
                  </div>
                )}
              </BannerDescription>
            </Banner>
          )}

          {ghApp && isAdmin && (
            <Panel tone="danger" flush>
              <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3.5">
                <div className="min-w-0">
                  <div className="text-body font-medium text-fail">Disconnect GitHub App</div>
                  <div className="mt-0.5 text-caption text-muted-foreground">
                    Removes App keys from this server and stops private clones and push webhooks.
                  </div>
                </div>
                <Button
                  type="button"
                  variant="destructive"
                  size="compact"
                  leadingIcon={Trash2}
                  onClick={() =>
                    setConfirmState({
                      title: 'Disconnect GitHub App',
                      description:
                        'Removes the GitHub App keys from this Rig server. Private repositories will stop cloning and push-to-deploy webhooks will stop until reconnected. Delete the App on GitHub too if no longer needed.',
                      target: `${ghApp.name} (${ghApp.owner})`,
                      confirmLabel: 'Disconnect GitHub',
                      tone: 'danger',
                      action: async () => {
                        try {
                          await desktopApi.disconnectGithub(server.id)
                          toast.success('Disconnected GitHub App')
                          void settingsQuery.refetch()
                          void qc.invalidateQueries({
                            queryKey: ['desktop', server.id, 'github-status'],
                          })
                          void qc.invalidateQueries({
                            queryKey: ['desktop', server.id, 'github-repos'],
                          })
                        } catch (e) {
                          toast.error(String(e))
                        }
                      },
                    })
                  }
                >
                  Disconnect
                </Button>
              </div>
            </Panel>
          )}
        </div>
      )}

      {/* TEAM & MEMBERS */}
      {tab === 'team' && (
        <div className="space-y-4">
          <div className="flex items-center">
            <SegmentedControl<'team' | 'devices'>
              aria-label="Access section"
              value="team"
              onChange={(next) => setTab(next)}
              options={[
                {
                  value: 'team',
                  label: data?.members.length ? `Team (${data.members.length})` : 'Team',
                  icon: Users,
                },
                {
                  value: 'devices',
                  label: data?.devices.length ? `Devices (${data.devices.length})` : 'Devices',
                  icon: Laptop,
                },
              ]}
            />
          </div>
          {tempCreds && (
            <Banner status="success" contrast="high">
              <BannerTitle>Temporary password for {tempCreds.member.email}</BannerTitle>
              <BannerDescription className="font-mono text-body">
                {tempCreds.temporary_password}
              </BannerDescription>
              <BannerActions>
                <BannerAction
                  variant="secondary"
                  onClick={() => {
                    void navigator.clipboard.writeText(tempCreds.temporary_password)
                    toast.success('Copied temporary password')
                  }}
                >
                  Copy Password
                </BannerAction>
              </BannerActions>
            </Banner>
          )}

          {membersSection?.status === 'error' && (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerTitle>Could not load team members</BannerTitle>
              <BannerDescription>{membersSection.message}</BannerDescription>
              <BannerActions>
                <BannerAction onClick={() => void settingsQuery.refetch()}>Retry</BannerAction>
              </BannerActions>
            </Banner>
          )}

          <Panel
            title={<span className="tabular-nums">Team Members ({data?.members.length ?? 0})</span>}
            actions={
              isAdmin ? (
                <Button
                  type="button"
                  variant="primary"
                  size="compact"
                  leadingIcon={UserPlus}
                  onClick={() => setAddMemberOpen(true)}
                >
                  Add Member
                </Button>
              ) : undefined
            }
            flush
          >
            <div className="divide-y divide-border/80 text-body">
              {settingsQuery.isPending ? (
                <div className="p-4">
                  <SkeletonRows rows={3} />
                </div>
              ) : membersSection?.status === 'forbidden' || (myRole && !isAdmin) ? (
                <div className="px-4 py-8 text-center text-muted-foreground">
                  Team management requires Admin or Owner access.
                </div>
              ) : membersSection?.status === 'error' ? (
                <div className="flex flex-col items-center gap-2 px-4 py-8 text-center text-muted-foreground">
                  <span>Unable to load team members.</span>
                  <Button
                    type="button"
                    variant="tertiary"
                    size="compact"
                    onClick={() => void settingsQuery.refetch()}
                  >
                    Retry
                  </Button>
                </div>
              ) : (data?.members ?? []).length === 0 ? (
                <div className="px-4 py-8 text-center text-muted-foreground">
                  No team members found.
                </div>
              ) : (
                (data?.members ?? []).map((m) => {
                  const isSelf = m.user_id === myUserId
                  const manageable = canManageMember(myRole, myUserId, m)
                  return (
                    <div
                      key={m.user_id}
                      className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className="truncate font-medium text-foreground">{m.name}</span>
                          {isSelf && (
                            <Badge variant="solid" color="emerald" size="compact">
                              You
                            </Badge>
                          )}
                        </div>
                        <div className="mt-0.5 truncate font-mono text-caption text-muted-foreground">
                          {m.email} · last login {relativeTime(m.last_login_at)}
                        </div>
                      </div>
                      <div className="flex shrink-0 flex-wrap items-center gap-2">
                        {manageable ? (
                          <>
                            <Select
                              size="compact"
                              value={m.role}
                              onValueChange={async (v) => {
                                const role = v as Role
                                if (role === m.role) return
                                try {
                                  await desktopApi.updateMember(server.id, m.user_id, { role })
                                  toast.success(`Updated ${m.name} to ${role}`)
                                  void settingsQuery.refetch()
                                } catch (err) {
                                  toast.error(String(err))
                                }
                              }}
                            >
                              <SelectTrigger aria-label={`Role for ${m.name}`} className="w-[126px]" />
                              <SelectContent>
                                {allowedGrantRoles.map((option, idx) => (
                                  <SelectItem key={option.value} index={idx} value={option.value}>
                                    {option.label}
                                  </SelectItem>
                                ))}
                              </SelectContent>
                            </Select>
                            <Button
                              type="button"
                              variant="tertiary"
                              size="compact"
                              aria-label={`Reset password for ${m.name}`}
                              onClick={() =>
                                setConfirmState({
                                  title: 'Reset Member Password',
                                  description:
                                    'Generates a new one-time temporary password and invalidates this member’s current password immediately.',
                                  target: `${m.name} (${m.email})`,
                                  confirmLabel: 'Reset Password',
                                  tone: 'warning',
                                  action: async () => {
                                    try {
                                      const res = await desktopApi.resetMemberPassword(
                                        server.id,
                                        m.user_id,
                                      )
                                      setTempCreds(res)
                                      toast.success(`Reset password for ${m.name}`)
                                    } catch (err) {
                                      toast.error(String(err))
                                    }
                                  },
                                })
                              }
                            >
                              Reset Password
                            </Button>
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon-compact"
                              aria-label={`Remove ${m.name}`}
                              onClick={() =>
                                setConfirmState({
                                  title: 'Remove Team Member',
                                  description:
                                    'Revokes this user’s access to the Rig server immediately.',
                                  target: `${m.name} (${m.email})`,
                                  confirmLabel: 'Remove Member',
                                  tone: 'danger',
                                  action: async () => {
                                    try {
                                      await desktopApi.removeMember(server.id, m.user_id)
                                      toast.success(`Removed ${m.name}`)
                                      void settingsQuery.refetch()
                                    } catch (err) {
                                      toast.error(String(err))
                                    }
                                  },
                                })
                              }
                              className="text-muted-foreground hover:text-fail"
                            >
                              <Trash2 />
                            </Button>
                          </>
                        ) : (
                          <Badge variant="solid" color="gray" size="compact" className="capitalize">
                            {m.role}
                          </Badge>
                        )}
                      </div>
                    </div>
                  )
                })
              )}
            </div>
          </Panel>
        </div>
      )}

      {/* DEVICES & API TOKENS */}
      {tab === 'devices' && (
        <div className="space-y-4">
          <div className="flex items-center">
            <SegmentedControl<'team' | 'devices'>
              aria-label="Access section"
              value="devices"
              onChange={(next) => setTab(next)}
              options={[
                {
                  value: 'team',
                  label: data?.members.length ? `Team (${data.members.length})` : 'Team',
                  icon: Users,
                },
                {
                  value: 'devices',
                  label: data?.devices.length ? `Devices (${data.devices.length})` : 'Devices',
                  icon: Laptop,
                },
              ]}
            />
          </div>
          <Panel
            title={
              <>
                <Laptop className="size-4 text-muted-foreground" />
                <span className="tabular-nums">Paired Devices ({data?.devices.length ?? 0})</span>
              </>
            }
            actions={
              <div className="flex flex-wrap items-center gap-2">
                <Select
                  value={effectivePairRole}
                  onValueChange={(v) => setPairRole(v as Role)}
                >
                  <SelectTrigger
                    aria-label="Paired device role"
                    size="compact"
                    className="w-28 capitalize"
                  />
                  <SelectContent>
                    {allowedPairRoles.map((r, i) => (
                      <SelectItem key={r} index={i} value={r} className="capitalize">
                        {r}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                <Select value={pairTtl} onValueChange={(v) => v && setPairTtl(v)}>
                  <SelectTrigger
                    aria-label="Pairing code lifetime"
                    size="compact"
                    className="w-24"
                  />
                  <SelectContent>
                    {PAIRING_TTLS.map((t, i) => (
                      <SelectItem key={t.value} index={i} value={t.value}>
                        {t.label}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                <Button
                  type="button"
                  variant="secondary"
                  size="compact"
                  leadingIcon={KeyRound}
                  loading={creatingPair}
                  onClick={generateCode}
                >
                  Pair Device
                </Button>
              </div>
            }
            flush
          >
            {pairing && (
              <div className="border-b border-border/80 p-4">
                <div className="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-ok/35 bg-ok/8 p-3.5">
                  <div className="min-w-0 flex-1 space-y-1.5">
                    <div className="flex flex-wrap items-center gap-2 text-body font-medium text-foreground">
                      <span>One-time pairing code</span>
                      <Badge variant="solid" color="emerald" size="compact" className="capitalize">
                        {pairing.role}
                      </Badge>
                      <span className="text-caption font-normal text-muted-foreground tabular-nums">
                        Single use · expires {relativeTime(pairing.expires_at)}
                      </span>
                    </div>
                    <div className="font-mono text-xl font-bold tracking-[0.2em] text-foreground select-all">
                      {pairing.code}
                    </div>
                  </div>
                  <div className="flex shrink-0 flex-wrap items-center gap-2">
                    <Button
                      type="button"
                      variant="secondary"
                      size="compact"
                      leadingIcon={Copy}
                      onClick={() => {
                        void navigator.clipboard.writeText(pairing.code)
                        toast.success('Copied pairing code')
                      }}
                    >
                      Copy Code
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="compact"
                      onClick={() => setPairing(null)}
                    >
                      Dismiss
                    </Button>
                  </div>
                </div>
              </div>
            )}

            <div className="divide-y divide-border/80 text-body">
              {(data?.devices ?? []).length === 0 ? (
                <div className="px-4 py-8 text-center text-muted-foreground">
                  No paired devices found.
                </div>
              ) : (
                (data?.devices ?? []).map((dev) => (
                  <div
                    key={dev.id}
                    className="flex items-center justify-between gap-3 px-4 py-3"
                  >
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate font-medium text-foreground">{dev.name}</span>
                        {dev.current && (
                          <Badge variant="solid" color="emerald" size="compact">
                            This device
                          </Badge>
                        )}
                      </div>
                      <div className="mt-0.5 truncate font-mono text-caption text-muted-foreground tabular-nums">
                        {dev.prefix}… · {dev.role} · IP {dev.last_ip ?? '—'} · last seen{' '}
                        {relativeTime(dev.last_used_at)}
                      </div>
                    </div>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-compact"
                      aria-label={`Revoke ${dev.name}`}
                      onClick={() =>
                        setConfirmState({
                          title: dev.current ? 'Revoke This Device?' : 'Revoke Paired Device',
                          description: dev.current
                            ? 'This is your active Rig Desktop session. Revoking it immediately disconnects this computer and requires re-authenticating.'
                            : 'Immediately disconnects this device and terminates its active log/event streams.',
                          target: `${dev.name} (${dev.prefix}…)`,
                          confirmLabel: 'Revoke Device',
                          tone: 'danger',
                          action: async () => {
                            try {
                              await desktopApi.revokeDevice(server.id, dev.id)
                              toast.success(`Revoked ${dev.name}`)
                              void settingsQuery.refetch()
                            } catch (e) {
                              toast.error(String(e))
                            }
                          },
                        })
                      }
                      title="Revoke device token"
                      className="text-muted-foreground hover:text-fail"
                    >
                      <Trash2 />
                    </Button>
                  </div>
                ))
              )}
            </div>
          </Panel>
        </div>
      )}

      {/* ALERTS */}
      {tab === 'alerts' && canEditAlerts && (
        <div className="space-y-4">
          {lastSigningSecret && (
            <Banner status="success" contrast="high">
              <BannerTitle>Webhook signing secret</BannerTitle>
              <BannerDescription className="font-mono">{lastSigningSecret}</BannerDescription>
              <BannerActions>
                <BannerAction
                  variant="secondary"
                  leadingIcon={Copy}
                  onClick={() => {
                    void navigator.clipboard.writeText(lastSigningSecret)
                    toast.success('Copied signing secret')
                  }}
                >
                  Copy
                </BannerAction>
              </BannerActions>
            </Banner>
          )}

          <Panel
            title={<span className="tabular-nums">Alert Channels ({data?.alerts.length ?? 0})</span>}
            actions={
              <Button
                type="button"
                variant="primary"
                size="compact"
                leadingIcon={Plus}
                onClick={() => setAddAlertOpen(true)}
              >
                Add Channel
              </Button>
            }
            flush
          >
            <div className="divide-y divide-border/80 text-body">
              {(data?.alerts ?? []).length === 0 ? (
                <div className="px-4 py-8 text-center text-muted-foreground">
                  No alert channels configured yet.
                </div>
              ) : (
                (data?.alerts ?? []).map((ch) => {
                  const lastAttemptAt = ch.last_attempt_at ?? (ch.last_error ? ch.last_sent_at : null)
                  const deliverySummary = ch.last_error
                    ? [
                        lastAttemptAt
                          ? `Last attempt ${relativeTime(lastAttemptAt)} (failed)`
                          : 'Last attempt failed',
                        ch.last_sent_at && ch.last_sent_at !== lastAttemptAt
                          ? `Last delivered ${relativeTime(ch.last_sent_at)}`
                          : null,
                      ]
                        .filter(Boolean)
                        .join(' · ')
                    : ch.last_sent_at
                      ? `Last delivered ${relativeTime(ch.last_sent_at)}`
                      : ch.last_attempt_at
                        ? `Last attempt ${relativeTime(ch.last_attempt_at)}`
                        : 'No deliveries yet'
                  return (
                    <div
                      key={ch.id}
                      className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2 font-medium text-foreground">
                          <span className="truncate">{ch.name}</span>
                          <span className="truncate font-mono text-caption text-muted-foreground">
                            {ch.url_host}
                          </span>
                          {!ch.enabled && (
                            <Badge variant="solid" color="amber" size="compact">
                              Paused
                            </Badge>
                          )}
                        </div>
                        <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                          {ch.events.map((ev) => (
                            <Badge key={ev} variant="solid" color="gray" size="compact" className="font-mono">
                              {ev}
                            </Badge>
                          ))}
                          <span className="text-caption text-muted-foreground">· {deliverySummary}</span>
                        </div>
                        {ch.last_error && (
                          <div className="mt-1.5 text-caption text-fail">
                            Last attempt failed: {ch.last_error}
                          </div>
                        )}
                      </div>
                      <div className="flex shrink-0 items-center gap-2">
                        <Switch
                          checked={ch.enabled}
                          disabled={togglingAlertId === ch.id}
                          onToggle={() => void handleToggleAlert(ch)}
                          aria-label={`Send alerts to ${ch.name}`}
                        />
                        <Button
                          type="button"
                          variant="tertiary"
                          size="compact"
                          leadingIcon={Send}
                          loading={testingAlertId === ch.id}
                          disabled={testingAlertId !== null}
                          title={
                            ch.enabled
                              ? 'Send a test alert now'
                              : 'Send a test alert (runs even while automatic alerts are paused)'
                          }
                          onClick={async () => {
                            setTestingAlertId(ch.id)
                            try {
                              const res = await desktopApi.testAlertChannel(server.id, ch.id)
                              if (res.ok) toast.success(`Test sent to ${ch.name}`)
                              else toast.error(res.error ?? 'Test failed')
                              void settingsQuery.refetch()
                            } catch (err) {
                              toast.error(String(err))
                            } finally {
                              setTestingAlertId(null)
                            }
                          }}
                        >
                          Test
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          aria-label={`Edit ${ch.name}`}
                          title={`Edit ${ch.name}`}
                          onClick={() => openEditAlert(ch)}
                        >
                          <Pencil />
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          aria-label={`Delete ${ch.name}`}
                          onClick={() =>
                            setConfirmState({
                              title: 'Delete Alert Channel',
                              description:
                                'Removes this webhook alert channel. Future deploy failures and crash alerts will no longer be delivered here.',
                              target: `${ch.name} (${ch.url_host})`,
                              confirmLabel: 'Delete Channel',
                              tone: 'danger',
                              action: async () => {
                                try {
                                  await desktopApi.deleteAlertChannel(server.id, ch.id)
                                  toast.success(`Deleted ${ch.name}`)
                                  void settingsQuery.refetch()
                                } catch (err) {
                                  toast.error(String(err))
                                }
                              },
                            })
                          }
                          className="text-muted-foreground hover:text-fail"
                        >
                          <Trash2 />
                        </Button>
                      </div>
                    </div>
                  )
                })
              )}
            </div>
          </Panel>
        </div>
      )}

      {/* AUDIT LOG */}
      {tab === 'audit' && (
        <div className="space-y-4">
          {!isAdmin && myRole ? (
            <Banner role="status" status="info" contrast="high" size="compact">
              <BannerTitle>Audit log unavailable</BannerTitle>
              <BannerDescription>Audit log access requires an Admin or Owner role.</BannerDescription>
            </Banner>
          ) : (
            <>
              <div className="flex flex-wrap items-center gap-2.5">
                <SearchInput
                  value={auditFilter}
                  onChange={setAuditFilter}
                  size="default"
                  placeholder="Search audit history by actor, action, target, detail, or IP…"
                  className="min-w-[220px] flex-1"
                />
                <div className="flex flex-wrap items-center gap-2">
                  <label className="flex items-center gap-1.5 text-caption text-muted-foreground">
                    <span>From</span>
                    <Input
                      type="date"
                      size="compact"
                      aria-label="Audit from date"
                      value={auditSince}
                      onChange={(e) => setAuditSince(e.target.value)}
                      className="w-[144px] font-mono text-caption"
                    />
                  </label>
                  <label className="flex items-center gap-1.5 text-caption text-muted-foreground">
                    <span>To</span>
                    <Input
                      type="date"
                      size="compact"
                      aria-label="Audit to date"
                      value={auditUntil}
                      onChange={(e) => setAuditUntil(e.target.value)}
                      className="w-[144px] font-mono text-caption"
                    />
                  </label>
                  {hasAuditFilters && (
                    <Button
                      type="button"
                      variant="ghost"
                      size="compact"
                      onClick={() => {
                        setAuditFilter('')
                        setAuditSince('')
                        setAuditUntil('')
                      }}
                    >
                      Clear
                    </Button>
                  )}
                </div>
              </div>

              {auditRangeInvalid && (
                <Banner role="alert" status="warning" contrast="high" size="compact">
                  <BannerTitle>Invalid date range</BannerTitle>
                  <BannerDescription>
                    The start date must be earlier than or equal to the end date.
                  </BannerDescription>
                </Banner>
              )}

              {auditQuery.data?.pages[0]?.legacy_window && (
                <p className="text-xs text-muted-foreground">
                  This server only supports searching the latest 200 events. Update Rig Server for older history and date filters.
                </p>
              )}
              {!auditRangeInvalid && auditQuery.isSuccess && (
                <div className="flex flex-wrap items-center justify-between gap-2 text-caption text-muted-foreground">
                  <span className="font-mono tabular-nums">
                    {auditEntries.length} {auditEntries.length === 1 ? 'entry' : 'entries'} loaded
                    {auditQuery.hasNextPage ? ' (more available)' : ''}
                  </span>
                  {auditSpan && (
                    <span className="font-mono tabular-nums">Range: {auditSpan}</span>
                  )}
                </div>
              )}

              <Panel flush>
                <div className="divide-y divide-border/80 text-body">
                  {settingsQuery.isPending || (auditQuery.isPending && !auditRangeInvalid) ? (
                    <div className="p-4">
                      <SkeletonRows rows={6} />
                    </div>
                  ) : auditRangeInvalid ? (
                    <div className="px-5 py-10 text-center text-muted-foreground">
                      Adjust the date range to search audit history.
                    </div>
                  ) : auditQuery.isError && auditEntries.length === 0 ? (
                    <div className="flex flex-col items-center gap-2 px-5 py-10 text-center text-muted-foreground">
                      <span>Audit history could not be loaded.</span>
                      <span role="alert" className="break-words">{String(auditQuery.error)}</span>
                      <Button
                        type="button"
                        variant="tertiary"
                        size="compact"
                        onClick={() => void auditQuery.refetch()}
                      >
                        Retry
                      </Button>
                    </div>
                  ) : auditEntries.length === 0 ? (
                    <div className="flex flex-col items-center gap-2 px-5 py-10 text-center text-muted-foreground">
                      <span>
                        {hasAuditFilters
                          ? 'No matching audit entries.'
                          : 'No audit entries yet.'}
                      </span>
                      {hasAuditFilters && (
                        <Button
                          type="button"
                          variant="tertiary"
                          size="compact"
                          onClick={() => {
                            setAuditFilter('')
                            setAuditSince('')
                            setAuditUntil('')
                          }}
                        >
                          Clear filters
                        </Button>
                      )}
                    </div>
                  ) : (
                    auditEntries.map((entry) => (
                      <button
                        key={entry.id}
                        type="button"
                        onClick={() => setSelectedAuditEntry(entry)}
                        aria-label={`Inspect audit event ${entry.action} by ${entry.actor}`}
                        className="flex w-full items-start justify-between gap-3 px-4 py-2.5 text-left transition-colors hover:bg-muted/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="font-mono font-semibold text-primary">
                              {entry.action}
                            </span>
                            <span className="truncate text-foreground">{entry.actor}</span>
                            {entry.token_name && (
                              <span className="truncate text-caption text-muted-foreground">
                                via {entry.token_name}
                              </span>
                            )}
                            {entry.target && (
                              <span className="truncate font-mono text-caption text-muted-foreground">
                                {entry.target}
                              </span>
                            )}
                          </div>
                          {entry.detail && (
                            <div className="mt-0.5 line-clamp-2 break-words text-caption text-muted-foreground">
                              {entry.detail}
                            </div>
                          )}
                        </div>
                        <div className="flex shrink-0 items-center gap-2 font-mono text-caption text-muted-foreground tabular-nums">
                          <span>
                            {entry.ip ? `${entry.ip} · ` : ''}
                            <time
                              dateTime={entry.created_at}
                              title={formatFullTimestamp(entry.created_at)}
                            >
                              {relativeTime(entry.created_at)}
                            </time>
                          </span>
                          <ChevronRight className="size-3.5 opacity-60" aria-hidden="true" />
                        </div>
                      </button>
                    ))
                  )}
                </div>
                {auditQuery.hasNextPage && (
                  <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/80 px-4 py-2.5">
                    {auditQuery.isFetchNextPageError ? (
                      <span className="text-caption text-fail">
                        {String(auditQuery.error)}
                      </span>
                    ) : (
                      <span className="text-caption text-muted-foreground">
                        Older matching events exist in server history.
                      </span>
                    )}
                    <Button
                      type="button"
                      variant="tertiary"
                      size="compact"
                      loading={auditQuery.isFetchingNextPage}
                      onClick={() => void auditQuery.fetchNextPage()}
                    >
                      {auditQuery.isFetchNextPageError ? 'Retry older events' : 'Load older events'}
                    </Button>
                  </div>
                )}
              </Panel>
            </>
          )}
        </div>
      )}

      {/* Audit Event Detail Dialog */}
      <Dialog
        open={selectedAuditEntry !== null}
        onOpenChange={(open) => {
          if (!open) setSelectedAuditEntry(null)
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle className="font-mono text-subtitle">
              {selectedAuditEntry?.action}
            </DialogTitle>
            <DialogDescription>
              {selectedAuditEntry ? formatFullTimestamp(selectedAuditEntry.created_at) : ''}
            </DialogDescription>
          </DialogHeader>
          {selectedAuditEntry && (
            <dl className="space-y-3 text-body">
              <div className="space-y-1">
                <dt className="text-caption font-medium text-muted-foreground">Exact timestamp</dt>
                <dd className="flex flex-wrap items-center gap-2">
                  <time
                    dateTime={selectedAuditEntry.created_at}
                    className="font-mono text-caption text-foreground tabular-nums"
                  >
                    {formatFullTimestamp(selectedAuditEntry.created_at)}
                  </time>
                  <CopyPill
                    value={selectedAuditEntry.created_at}
                    label="Copy exact ISO timestamp"
                  />
                </dd>
              </div>
              <div className="space-y-1">
                <dt className="text-caption font-medium text-muted-foreground">Actor</dt>
                <dd className="flex flex-wrap items-center gap-2 break-all text-foreground">
                  <CopyPill value={selectedAuditEntry.actor} label="Copy actor" />
                </dd>
              </div>
              {selectedAuditEntry.token_name && (
                <div className="space-y-1">
                  <dt className="text-caption font-medium text-muted-foreground">
                    {selectedAuditEntry.token_kind === 'device' ? 'Paired device' : 'API token'}
                  </dt>
                  <dd className="flex flex-wrap items-center gap-2 break-all text-foreground">
                    <CopyPill value={selectedAuditEntry.token_name} label="Copy token name" />
                  </dd>
                </div>
              )}
              <div className="space-y-1">
                <dt className="text-caption font-medium text-muted-foreground">Target</dt>
                <dd className="break-all font-mono text-caption text-foreground">
                  {selectedAuditEntry.target ? (
                    <div className="flex items-start justify-between gap-2 rounded-md border border-border/80 bg-surface/60 px-2.5 py-2">
                      <span className="min-w-0 flex-1 break-all">{selectedAuditEntry.target}</span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        className="size-6 shrink-0"
                        aria-label="Copy target"
                        onClick={() => {
                          void navigator.clipboard.writeText(selectedAuditEntry.target ?? '')
                          toast.success('Copied target')
                        }}
                      >
                        <Copy className="size-3" />
                      </Button>
                    </div>
                  ) : (
                    <span className="text-muted-foreground">—</span>
                  )}
                </dd>
              </div>
              <div className="space-y-1">
                <dt className="text-caption font-medium text-muted-foreground">Detail</dt>
                <dd className="break-words text-foreground">
                  {selectedAuditEntry.detail ? (
                    <div className="flex items-start justify-between gap-2 rounded-md border border-border/80 bg-surface/60 px-2.5 py-2">
                      <span className="min-w-0 flex-1 whitespace-pre-wrap break-words">
                        {selectedAuditEntry.detail}
                      </span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        className="size-6 shrink-0"
                        aria-label="Copy detail"
                        onClick={() => {
                          void navigator.clipboard.writeText(selectedAuditEntry.detail ?? '')
                          toast.success('Copied detail')
                        }}
                      >
                        <Copy className="size-3" />
                      </Button>
                    </div>
                  ) : (
                    <span className="text-muted-foreground">—</span>
                  )}
                </dd>
              </div>
              <div className="grid grid-cols-2 gap-3">
                <div className="space-y-1">
                  <dt className="text-caption font-medium text-muted-foreground">Source IP</dt>
                  <dd className="font-mono text-caption text-foreground tabular-nums">
                    {selectedAuditEntry.ip ?? '—'}
                  </dd>
                </div>
                <div className="space-y-1">
                  <dt className="text-caption font-medium text-muted-foreground">Event ID</dt>
                  <dd className="break-all font-mono text-caption text-muted-foreground">
                    {selectedAuditEntry.id}
                  </dd>
                </div>
              </div>
            </dl>
          )}
          <DialogFooter>
            <Button
              type="button"
              variant="secondary"
              onClick={() => setSelectedAuditEntry(null)}
            >
              Close
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* Add Member Dialog */}
      <Dialog open={addMemberOpen} onOpenChange={setAddMemberOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Add Team Member</DialogTitle>
            <DialogDescription>
              Create an account on {server.name}. A one-time temporary password will be generated.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={handleAddMember} className="space-y-4">
            <Field>
              <FieldLabel htmlFor="add-member-name">Full name</FieldLabel>
              <Input
                id="add-member-name"
                type="text"
                required
                autoFocus
                value={memberName}
                onChange={(e) => setMemberName(e.target.value)}
                placeholder="Jordan Patel"
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="add-member-email">Email</FieldLabel>
              <Input
                id="add-member-email"
                type="email"
                required
                value={memberEmail}
                onChange={(e) => setMemberEmail(e.target.value)}
                placeholder="jordan@example.com"
              />
            </Field>
            <Field>
              <FieldLabel>Role</FieldLabel>
              <Select
                value={effectiveMemberRole}
                onValueChange={(v) => setMemberRole(v as Role)}
              >
                <SelectTrigger className="w-full" placeholder="Role" />
                <SelectContent>
                  {allowedGrantRoles.map((option, idx) => (
                    <SelectItem key={option.value} index={idx} value={option.value}>
                      {option.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setAddMemberOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" leadingIcon={UserPlus} loading={addingMember}>
                Add Member
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      {/* Add Webhook Alert Channel Dialog */}
      <Dialog open={addAlertOpen} onOpenChange={setAddAlertOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Add Webhook Alert Channel</DialogTitle>
            <DialogDescription>
              Send signed JSON notifications when server or app events occur.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={handleAddAlert} className="space-y-4">
            <Field>
              <FieldLabel htmlFor="new-alert-name">Channel name</FieldLabel>
              <Input
                id="new-alert-name"
                type="text"
                required
                autoFocus
                value={alertName}
                onChange={(e) => setAlertName(e.target.value)}
                placeholder="Discord Ops, Slack Alerts…"
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="new-alert-url">Webhook URL</FieldLabel>
              <Input
                id="new-alert-url"
                type="url"
                required
                value={alertUrl}
                onChange={(e) => setAlertUrl(e.target.value)}
                placeholder="https://discord.com/api/webhooks/…"
                className="font-mono"
              />
            </Field>
            <Field>
              <FieldLabel>Events</FieldLabel>
              <div className="flex flex-wrap gap-x-4 gap-y-2 pt-1">
                {ALL_ALERT_EVENTS.map((ev) => {
                  const checked = alertEvents.includes(ev.id)
                  return (
                    <label
                      key={ev.id}
                      className="inline-flex cursor-pointer items-center gap-2 text-body text-muted-foreground hover:text-foreground"
                    >
                      <Checkbox
                        checked={checked}
                        onCheckedChange={(isChecked) => {
                          setAlertEvents((prev) =>
                            isChecked ? [...prev, ev.id] : prev.filter((x) => x !== ev.id),
                          )
                        }}
                      />
                      {ev.label}
                    </label>
                  )
                })}
              </div>
            </Field>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setAddAlertOpen(false)}>
                Cancel
              </Button>
              <Button
                type="submit"
                variant="primary"
                leadingIcon={Plus}
                loading={addingAlert}
                disabled={alertEvents.length === 0}
              >
                Add Channel
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      {/* Edit Webhook Alert Channel Dialog */}
      <Dialog
        open={editingAlert !== null}
        onOpenChange={(open) => {
          if (!open) setEditingAlert(null)
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Edit Alert Channel</DialogTitle>
            <DialogDescription>Update the display name or subscribed events.</DialogDescription>
          </DialogHeader>
          <form onSubmit={handleSaveAlertEdit} className="space-y-4">
            <Field>
              <FieldLabel htmlFor="edit-alert-name">Channel name</FieldLabel>
              <Input
                id="edit-alert-name"
                type="text"
                required
                maxLength={60}
                autoFocus
                value={editAlertName}
                onChange={(e) => setEditAlertName(e.target.value)}
              />
            </Field>
            <Field>
              <FieldLabel>Destination</FieldLabel>
              <div className="rounded-lg border border-border/80 bg-surface/60 px-3 py-2 font-mono text-caption text-muted-foreground">
                {editingAlert?.url_host}
              </div>
              <FieldDescription>
                Webhook URLs cannot be edited in place. To replace the destination, add a new channel and delete this
                one.
              </FieldDescription>
            </Field>
            <Field>
              <FieldLabel>Events</FieldLabel>
              <div className="flex flex-wrap gap-x-4 gap-y-2 pt-1">
                {ALL_ALERT_EVENTS.map((ev) => {
                  const checked = editAlertEvents.includes(ev.id)
                  return (
                    <label
                      key={ev.id}
                      className="inline-flex cursor-pointer items-center gap-2 text-body text-muted-foreground hover:text-foreground"
                    >
                      <Checkbox
                        checked={checked}
                        onCheckedChange={(isChecked) => {
                          setEditAlertEvents((prev) =>
                            isChecked ? [...prev, ev.id] : prev.filter((x) => x !== ev.id),
                          )
                        }}
                      />
                      {ev.label}
                    </label>
                  )
                })}
              </div>
            </Field>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setEditingAlert(null)}>
                Cancel
              </Button>
              <Button
                type="submit"
                variant="primary"
                leadingIcon={Save}
                loading={savingAlert}
                disabled={!editAlertName.trim() || editAlertEvents.length === 0}
              >
                Save Changes
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <ConfirmDialog
        open={Boolean(confirmState)}
        onOpenChange={(open) => {
          if (!open) setConfirmState(null)
        }}
        title={confirmState?.title ?? ''}
        description={confirmState?.description ?? ''}
        target={confirmState?.target}
        confirmLabel={confirmState?.confirmLabel}
        tone={confirmState?.tone}
        onConfirm={async () => {
          await confirmState?.action()
        }}
      />
    </Page>
  )
}

function DesktopDashboardDomainPanel({
  serverId,
  network,
  canEdit,
  onSaved,
}: {
  serverId: string
  network: NetworkInfo
  canEdit: boolean
  onSaved: () => void
}) {
  const current = network.dashboard_domain ?? null
  const currentHost = current?.host ?? ''
  const currentTls: DesktopTlsMode = (current?.tls_mode as DesktopTlsMode | undefined) ?? 'auto'
  const hasTailscale = Boolean(network.tailscale)

  const [host, setHost] = useState(currentHost)
  const [tls, setTls] = useState<DesktopTlsMode>(currentTls)
  const [dirty, setDirty] = useState(false)
  const [saving, setSaving] = useState(false)
  const [fieldError, setFieldError] = useState('')

  useEffect(() => {
    if (!dirty) {
      setHost(currentHost)
      setTls(currentTls)
    }
  }, [currentHost, currentTls, dirty])

  const trimmed = host.trim().toLowerCase()
  const unchanged = trimmed === currentHost && tls === currentTls
  const ipWithAuto = trimmed.length > 0 && tls === 'auto' && isIpLiteral(trimmed)

  async function saveDomain(nextHost: string | null, nextTls: DesktopTlsMode) {
    setSaving(true)
    setFieldError('')
    try {
      const updated = await desktopApi.setDashboardDomain(serverId, nextHost, nextTls)
      setDirty(false)
      setHost(updated.dashboard_domain?.host ?? '')
      setTls((updated.dashboard_domain?.tls_mode as DesktopTlsMode | undefined) ?? 'auto')
      toast.success(nextHost ? 'Dashboard address saved' : 'Dashboard domain cleared')
      onSaved()
    } catch (err) {
      setFieldError(String(err))
    } finally {
      setSaving(false)
    }
  }

  function handleSubmit(e: FormEvent) {
    e.preventDefault()
    if (ipWithAuto) {
      setFieldError("Automatic (Let's Encrypt) requires a domain name, not an IP address.")
      return
    }
    void saveDomain(trimmed || null, tls)
  }

  return (
    <Panel
      title="Dashboard Address"
      description={
        current
          ? `Served at ${current.tls_mode === 'off' ? 'http' : 'https'}://${current.host}/`
          : undefined
      }
    >
      <form onSubmit={handleSubmit} className="space-y-4">
        <div className="grid max-w-2xl gap-4 sm:grid-cols-[minmax(0,1fr)_14rem]">
          <Field data-invalid={fieldError || ipWithAuto ? true : undefined}>
            <FieldLabel htmlFor="desktop-dashboard-host">Domain</FieldLabel>
            <Input
              id="desktop-dashboard-host"
              value={host}
              onChange={(e) => {
                setHost(e.target.value)
                setDirty(true)
                setFieldError('')
              }}
              placeholder="rig.example.com"
              autoComplete="off"
              spellCheck={false}
              aria-invalid={fieldError || ipWithAuto ? true : undefined}
              disabled={!canEdit}
            />
            {fieldError ? (
              <FieldError>{fieldError}</FieldError>
            ) : ipWithAuto ? (
              <FieldError className="flex flex-wrap items-center gap-2">
                <span>Automatic HTTPS requires a domain name, not an IP address.</span>
                <button
                  type="button"
                  onClick={() => {
                    setTls('internal')
                    setDirty(true)
                    setFieldError('')
                  }}
                  className="font-medium text-foreground underline underline-offset-2 hover:text-primary"
                >
                  Use Private CA
                </button>
              </FieldError>
            ) : null}
          </Field>
          <Field>
            <FieldLabel htmlFor="desktop-dashboard-tls">HTTPS</FieldLabel>
            <Select
              value={tls}
              onValueChange={(v) => {
                setTls(v as DesktopTlsMode)
                setDirty(true)
                setFieldError('')
              }}
              disabled={!canEdit}
            >
              <SelectTrigger id="desktop-dashboard-tls" className="w-full" />
              <SelectContent>
                {TLS_ITEMS.map((item, i) => (
                  <SelectItem
                    key={item.value}
                    index={i}
                    value={item.value}
                    disabled={item.value === 'tailscale' && !hasTailscale}
                  >
                    {item.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Field>
        </div>
        <FieldDescription className="flex flex-wrap items-center gap-1.5">
          <span>Point the DNS A record at this server first. Clear from SSH:</span>
          <CopyPill value={RECOVERY_DOMAIN_CMD} label="Copy dashboard-domain recovery command" wrap />
        </FieldDescription>
        <div className="flex flex-wrap items-center justify-end gap-2 border-t border-border/70 pt-3.5">
          {canEdit ? (
            <>
              {current && (
                <Button
                  type="button"
                  variant="ghost"
                  size="compact"
                  disabled={saving}
                  onClick={() => void saveDomain(null, 'off')}
                >
                  Clear Domain
                </Button>
              )}
              <Button
                type="submit"
                variant="primary"
                size="compact"
                leadingIcon={Save}
                loading={saving}
                disabled={unchanged || ipWithAuto}
              >
                Save Address
              </Button>
            </>
          ) : (
            <span className="text-caption text-muted-foreground">Owner only</span>
          )}
        </div>
      </form>
    </Panel>
  )
}

function DesktopDashboardAccessPanel({
  serverId,
  network,
  canEdit,
  onSaved,
}: {
  serverId: string
  network: NetworkInfo
  canEdit: boolean
  onSaved: () => void
}) {
  const current = network.dashboard_access
  const hasTailscale = Boolean(network.tailscale)
  const [choice, setChoice] = useState<AccessMode>(current)
  const [dirty, setDirty] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState('')

  useEffect(() => {
    if (!dirty) setChoice(current)
  }, [current, dirty])

  async function saveAccess() {
    setSaving(true)
    setError('')
    try {
      const updated = await desktopApi.setDashboardAccess(serverId, choice)
      setDirty(false)
      setChoice(updated.dashboard_access)
      toast.success(`Dashboard access set to ${updated.dashboard_access}`)
      onSaved()
    } catch (err) {
      setError(String(err))
    } finally {
      setSaving(false)
    }
  }

  return (
    <Panel title="Dashboard Access" description="Webhooks remain reachable regardless of access mode.">
      <div role="radiogroup" aria-label="Who may reach this Rig server" className="grid gap-2.5 sm:grid-cols-2">
        {ACCESS_MODES.map((m) => {
          const selected = choice === m.value
          const unavailable = m.value === 'tailscale' && !hasTailscale
          const Icon = m.icon
          return (
            <button
              key={m.value}
              type="button"
              role="radio"
              aria-checked={selected}
              disabled={!canEdit || unavailable}
              onClick={() => {
                setChoice(m.value)
                setDirty(m.value !== current)
                setError('')
              }}
              className={cn(
                'flex flex-col items-start gap-1.5 rounded-lg p-3.5 text-left transition-[box-shadow,background-color] duration-150 outline-none',
                'shadow-[0_0_0_1px_var(--border)] focus-visible:ring-1 focus-visible:ring-[color:var(--focus-ring)] disabled:cursor-not-allowed disabled:opacity-55',
                selected ? 'bg-tint shadow-[0_0_0_1.5px_var(--foreground)]' : 'hover:bg-hover',
              )}
            >
              <span className="flex w-full items-center gap-2 text-body font-medium text-foreground">
                <Icon className="size-4 text-muted-foreground" aria-hidden />
                {m.title}
                {current === m.value && (
                  <Badge variant="solid" color="emerald" size="compact" className="ml-auto">
                    Active
                  </Badge>
                )}
              </span>
              <span className="text-caption leading-snug text-muted-foreground">
                {unavailable ? 'Tailscale is not running.' : m.hint}
              </span>
            </button>
          )
        })}
      </div>
      {error && (
        <div role="alert" className="mt-3 rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-caption text-fail">
          {error}
        </div>
      )}
      <div className="mt-4 flex flex-wrap items-center justify-between gap-3 border-t border-border/70 pt-3.5">
        <div className="flex min-w-0 flex-wrap items-center gap-1.5 text-caption text-muted-foreground">
          <span>Locked out? Run on host:</span>
          <CopyPill value={RECOVERY_ACCESS_CMD} label="Copy dashboard-access recovery command" wrap />
        </div>
        {canEdit ? (
          <Button
            type="button"
            variant="primary"
            size="compact"
            leadingIcon={Save}
            className="ml-auto"
            loading={saving}
            disabled={choice === current}
            onClick={() => void saveAccess()}
          >
            Save Access
          </Button>
        ) : (
          <span className="ml-auto text-caption text-muted-foreground">Owner only</span>
        )}
      </div>
    </Panel>
  )
}
