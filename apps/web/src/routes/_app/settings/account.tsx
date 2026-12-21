import { queryOptions, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, Link, useNavigate } from '@tanstack/react-router'
import {
  ArrowRight,
  Camera,
  Check,
  Clock,
  Globe,
  Home,
  KeyRound,
  Laptop,
  Lock,
  LogOut,
  Monitor,
  Moon,
  Palette,
  PanelLeft,
  Plus,
  RotateCcw,
  ShieldCheck,
  Sliders,
  Square,
  Sun,
  SunMoon,
  TerminalSquare,
  Trash2,
  type LucideIcon,
} from 'lucide-react'
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { api, unwrap, type Schemas } from '@/api/client'
import { devicesQuery, membersQuery, meQuery, sessionsQuery, tokensQuery } from '@/api/queries'
import { CopyButton } from '@/components/app/copy-button'
import { ImagePicker } from '@/components/app/image-picker'
import { Page, Panel } from '@rig/ui/app/page'
import { UserAvatar } from '@/components/app/user-avatar'
import { Badge } from '@rig/ui/badge'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@rig/ui/dialog'
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { InputCopy } from '@rig/ui/input-copy'
import { PasswordInput } from '@rig/ui/password-input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@rig/ui/select'
import { Switch } from '@rig/ui/switch'
import { Tabs, TabsItem } from '@rig/ui/tabs'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { formatSessionAgent, isTokenExpired, safeAccountSection, type AccountSection } from '@/lib/account-helpers'
import { fullDate, timeAgo } from '@/lib/format'
import { hasRole, ROLES } from '@/lib/nav'
import {
  ACCENT_PRESETS,
  type AccentChoice,
  type DefaultHomeRoute,
  type HourCycleMode,
  type LogFontSize,
  type SidebarStyleVariant,
  type TimeStyle,
  type TimeZoneMode,
  usePreferences,
} from '@/lib/preferences'
import type { ShapeVariant } from '@rig/ui/lib/shape-context'
import type { SizeVariant } from '@rig/ui/lib/size-context'
import { useTheme, type Theme } from '@/lib/theme'
import { cn } from '@rig/ui/lib/utils'

export const Route = createFileRoute('/_app/settings/account')({
  staticData: { crumb: 'Account' },
  validateSearch: (search: Record<string, unknown>): { tab?: AccountSection } => ({
    tab: search.tab === 'preferences' ? 'preferences' : undefined,
  }),
  loader: ({ context }) => {
    void context.queryClient.prefetchQuery(tokensQuery)
    void context.queryClient.prefetchQuery(devicesQuery)
    void context.queryClient.prefetchQuery(sessionsQuery)
  },
  component: AccountPage,
})

const THEME_OPTIONS: { value: Theme; label: string; icon: LucideIcon }[] = [
  { value: 'light', label: 'Light', icon: Sun },
  { value: 'dark', label: 'Dark', icon: Moon },
  { value: 'system', label: 'System', icon: Monitor },
]

const DENSITY_OPTIONS: { value: SizeVariant; label: string }[] = [
  { value: 'default', label: 'Default' },
  { value: 'compact', label: 'Compact' },
]

const SHAPE_OPTIONS: { value: ShapeVariant; label: string }[] = [
  { value: 'rounded', label: 'Rounded' },
  { value: 'sharp', label: 'Sharp' },
  { value: 'pill', label: 'Pill' },
]

const SIDEBAR_VARIANT_OPTIONS: { value: SidebarStyleVariant; label: string }[] = [
  { value: 'sidebar', label: 'Classic' },
  { value: 'floating', label: 'Floating' },
  { value: 'inset', label: 'Inset' },
]

const HOME_OPTIONS: { value: DefaultHomeRoute; label: string }[] = [
  { value: '/', label: 'Overview' },
  { value: '/projects', label: 'Projects' },
  { value: '/databases', label: 'Databases' },
]

const TIME_STYLE_OPTIONS: { value: TimeStyle; label: string }[] = [
  { value: 'relative', label: 'Relative' },
  { value: 'exact', label: 'Exact' },
]

const TZ_OPTIONS: { value: TimeZoneMode; label: string }[] = [
  { value: 'local', label: 'Local' },
  { value: 'utc', label: 'UTC' },
]

const HOUR_OPTIONS: { value: HourCycleMode; label: string }[] = [
  { value: 'auto', label: 'Auto' },
  { value: '12h', label: '12h' },
  { value: '24h', label: '24h' },
]

const LOG_FONT_OPTIONS: { value: LogFontSize; label: string }[] = [
  { value: 12, label: '12px' },
  { value: 13, label: '13px' },
  { value: 14, label: '14px' },
]

function AccountPage() {
  const me = useQuery(meQuery).data
  const search = Route.useSearch()
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const [editingProfile, setEditingProfile] = useState(false)
  const section: AccountSection = safeAccountSection(search.tab)

  function setSection(next: AccountSection) {
    void navigate({
      to: '/settings/account',
      search: next === 'preferences' ? { tab: 'preferences' } : {},
      replace: true,
    })
  }

  const signOut = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/auth/logout')),
    onSettled: async () => {
      queryClient.clear()
      await navigate({ to: '/login' })
    },
  })

  return (
    <Page title="Account">
      <Panel>
        <div className="flex flex-col gap-3.5 sm:flex-row sm:items-center sm:justify-between">
          <div className="flex min-w-0 flex-1 items-center gap-3.5">
            <button
              type="button"
              onClick={() => setEditingProfile(true)}
              aria-label="Change avatar and profile"
              className="group relative shrink-0 rounded-xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <UserAvatar
                name={me?.user.name ?? '?'}
                avatarUrl={me?.user.avatar_url}
                className="size-14 rounded-xl"
                fallbackClassName="text-sm font-semibold"
              />
              <span className="absolute -right-1 -bottom-1 grid size-6 place-items-center rounded-full border border-border bg-card text-muted-foreground shadow-xs transition-colors group-hover:bg-primary group-hover:text-primary-foreground">
                <Camera className="size-3" />
              </span>
            </button>

            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-2">
                <h2 className="truncate text-[15px] font-semibold text-foreground">{me?.user.name}</h2>
                {me?.role ? (
                  <Badge variant="solid" color="emerald" size="compact" className="shrink-0 capitalize">
                    {me.role}
                  </Badge>
                ) : null}
              </div>
              <p className="mt-0.5 truncate text-[13px] text-muted-foreground">
                {me?.user.email}
                {me?.org.name ? <span> · {me.org.name}</span> : null}
              </p>
            </div>
          </div>

          <div className="flex shrink-0 flex-wrap items-center gap-2">
            <Button variant="outline" size="sm" onClick={() => setEditingProfile(true)}>
              Edit profile
            </Button>
            <Button
              variant="outline"
              size="sm"
              disabled={signOut.isPending}
              onClick={() => signOut.mutate()}
            >
              <LogOut data-icon="inline-start" />
              Sign out
            </Button>
          </div>
        </div>
      </Panel>

      {me ? (
        <EditProfileDialog open={editingProfile} onOpenChange={setEditingProfile} user={me.user} />
      ) : null}

      <Tabs
        selectedIndex={section === 'security' ? 0 : 1}
        onSelect={(i) => setSection(i === 0 ? 'security' : 'preferences')}
        aria-label="Account sections"
        className="w-fit max-w-full overflow-x-auto border border-border/80 bg-card/70"
      >
        <TabsItem index={0} icon={ShieldCheck} label="Security" />
        <TabsItem index={1} icon={Sliders} label="Preferences" />
      </Tabs>

      {section === 'security' ? (
        <>
          <SecurityPanel />
          <PairedDevicesPanel />
          <ActiveSessionsPanel />
        </>
      ) : (
        <>
          <AppearancePanel />
          <WorkspacePrefsPanel />
        </>
      )}
    </Page>
  )
}

function EditProfileDialog({
  open,
  onOpenChange,
  user,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  user: Schemas['User']
}) {
  const queryClient = useQueryClient()
  const [name, setName] = useState(user.name)
  const [error, setError] = useState('')
  const wasOpenRef = useRef(false)

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      setName(user.name)
      setError('')
    }
    wasOpenRef.current = open
  }, [open, user.name])

  function applyUser(updated: Schemas['User']) {
    setError('')
    queryClient.setQueryData<Schemas['Me']>(meQuery.queryKey, (old) => (old ? { ...old, user: updated } : old))
    void queryClient.invalidateQueries({ queryKey: membersQuery.queryKey })
  }

  const updateProfile = useMutation({
    mutationFn: (body: Schemas['UpdateProfileRequest']) =>
      unwrap(api.PATCH('/api/v1/account/profile', { body })),
    meta: { quietError: true, success: 'Profile updated' },
    onSuccess: applyUser,
    onError: (e) => setError(e.message),
  })

  const uploadAvatar = useMutation({
    mutationFn: (body: Schemas['UploadImageRequest']) =>
      unwrap(api.POST('/api/v1/account/avatar', { body })),
    meta: { quietError: true, success: 'Avatar updated' },
    onSuccess: applyUser,
    onError: (e) => setError(e.message),
  })

  const removeAvatar = useMutation({
    mutationFn: () => unwrap(api.DELETE('/api/v1/account/avatar')),
    meta: { quietError: true, success: 'Avatar reset to initials' },
    onSuccess: applyUser,
    onError: (e) => setError(e.message),
  })

  const busy = updateProfile.isPending || uploadAvatar.isPending || removeAvatar.isPending

  function submitName(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    setError('')
    const trimmed = name.trim()
    if (!trimmed || trimmed === user.name) return
    updateProfile.mutate({ name: trimmed })
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent size="lg">
        <DialogHeader>
          <DialogTitle>Edit profile</DialogTitle>
          <DialogDescription>
            Update your display name or choose an avatar from presets, an uploaded image, or an image link.
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-5">
          {error ? (
            <div role="alert" className="rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-[13px] text-fail">
              {error}
            </div>
          ) : null}

          <form onSubmit={submitName} className="flex flex-col gap-3 sm:flex-row sm:items-end">
            <UserAvatar
              name={name.trim() || user.name}
              avatarUrl={user.avatar_url}
              className="size-12 shrink-0 rounded-xl"
              fallbackClassName="text-sm font-semibold"
            />
            <Field className="flex-1">
              <FieldLabel htmlFor="profile-name">Display name</FieldLabel>
              <Input
                id="profile-name"
                value={name}
                onChange={(e) => setName(e.target.value)}
                required
                maxLength={80}
                autoComplete="name"
              />
            </Field>
            <Button
              type="submit"
              size="sm"
              disabled={busy || !name.trim() || name.trim() === user.name}
            >
              {updateProfile.isPending ? <Spinner data-icon="inline-start" /> : null}
              Save name
            </Button>
          </form>

          <div className="border-t border-border/80 pt-4">
            <p className="mb-2.5 text-[13px] font-medium text-foreground">Avatar</p>
            <ImagePicker
              currentUrl={user.avatar_url}
              showPresets
              square
              pending={busy}
              onUpload={(payload) => uploadAvatar.mutate(payload)}
              onSetUrl={(avatar_url) => updateProfile.mutate({ avatar_url })}
              onSelectPreset={(avatar_url) => updateProfile.mutate({ avatar_url })}
              onRemove={() => removeAvatar.mutate()}
              removeLabel="Reset to initials"
            />
          </div>
        </div>

        <DialogFooter>
          <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
            Done
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function SettingRow({
  icon: Icon,
  title,
  badge,
  description,
  actions,
}: {
  icon: LucideIcon
  title: string
  badge?: ReactNode
  description: ReactNode
  actions: ReactNode
}) {
  return (
    <div className="flex flex-col gap-3 px-4 py-3.5 sm:flex-row sm:items-center sm:justify-between">
      <div className="flex min-w-0 items-start gap-3">
        <span className="mt-0.5 grid size-8 shrink-0 place-items-center rounded-lg bg-surface text-muted-foreground shadow-[0_0_0_1px_var(--border)]">
          <Icon className="size-4" aria-hidden />
        </span>
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[13.5px] font-medium text-foreground">{title}</span>
            {badge}
          </div>
          <p className="mt-0.5 text-[12.5px] text-muted-foreground">{description}</p>
        </div>
      </div>
      <div className="flex shrink-0 flex-wrap items-center gap-2 pl-11 sm:pl-0">{actions}</div>
    </div>
  )
}

function AppearancePanel() {
  const { theme, setTheme, resolved } = useTheme()
  const { prefs, orgAccent, updatePrefs } = usePreferences()

  const themeIndex = Math.max(0, THEME_OPTIONS.findIndex((t) => t.value === theme))
  const densityIndex = Math.max(0, DENSITY_OPTIONS.findIndex((d) => d.value === prefs.density))
  const shapeIndex = Math.max(0, SHAPE_OPTIONS.findIndex((s) => s.value === prefs.shape))
  const sidebarIndex = Math.max(
    0,
    SIDEBAR_VARIANT_OPTIONS.findIndex((v) => v.value === prefs.sidebarVariant),
  )

  const orgPreset = ACCENT_PRESETS.find((a) => a.value === orgAccent) ?? ACCENT_PRESETS[0]
  const orgSwatch = resolved === 'dark' ? orgPreset.swatchDark : orgPreset.swatchLight

  return (
    <Panel title="Appearance" description="Stored on this browser." flush>
      <div className="divide-y divide-border/80">
        <SettingRow
          icon={SunMoon}
          title="Theme"
          description="Light, dark, or match your operating system."
          actions={
            <Tabs
              size="compact"
              selectedIndex={themeIndex}
              onSelect={(i) => setTheme(THEME_OPTIONS[i].value)}
              aria-label="Theme"
              className="border border-border/80 bg-surface/60"
            >
              {THEME_OPTIONS.map((opt, i) => (
                <TabsItem key={opt.value} index={i} icon={opt.icon} label={opt.label} />
              ))}
            </Tabs>
          }
        />

        <div className="px-4 py-3.5">
          <div className="flex items-start gap-3">
            <span className="mt-0.5 grid size-8 shrink-0 place-items-center rounded-lg bg-surface text-muted-foreground shadow-[0_0_0_1px_var(--border)]">
              <Palette className="size-4" aria-hidden />
            </span>
            <div className="min-w-0 flex-1">
              <span className="text-[13.5px] font-medium text-foreground">Accent color</span>
              <p className="mt-0.5 text-[12.5px] text-muted-foreground">
                Follow the organization accent ({orgPreset.label}) or pick a personal override.
              </p>
              <div className="mt-3 flex flex-wrap items-center gap-1.5" role="radiogroup" aria-label="Accent color">
                <button
                  type="button"
                  role="radio"
                  aria-checked={prefs.accent === 'org'}
                  onClick={() => updatePrefs({ accent: 'org' })}
                  className={cn(
                    'inline-flex h-8 items-center gap-2 rounded-full border px-3 text-[12.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                    prefs.accent === 'org'
                      ? 'border-primary bg-primary/[0.08] font-medium text-foreground'
                      : 'border-border/80 bg-card text-muted-foreground hover:text-foreground',
                  )}
                >
                  <span
                    className="size-3 rounded-full ring-1 ring-border/60"
                    style={{ backgroundColor: orgSwatch }}
                  />
                  Org default
                </button>
                {ACCENT_PRESETS.map((preset) => {
                  const active = prefs.accent === preset.value
                  const swatch = resolved === 'dark' ? preset.swatchDark : preset.swatchLight
                  return (
                    <button
                      key={preset.value}
                      type="button"
                      role="radio"
                      aria-checked={active}
                      title={preset.label}
                      onClick={() => updatePrefs({ accent: preset.value as AccentChoice })}
                      className={cn(
                        'inline-flex h-8 items-center gap-1.5 rounded-full border px-2.5 text-[12.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                        active
                          ? 'border-primary bg-primary/[0.08] font-medium text-foreground'
                          : 'border-border/80 bg-card text-muted-foreground hover:text-foreground',
                      )}
                    >
                      <span
                        className="grid size-3.5 place-items-center rounded-full"
                        style={{ backgroundColor: swatch }}
                      >
                        {active ? <Check className="size-2.5 text-white mix-blend-difference" /> : null}
                      </span>
                      {preset.label}
                    </button>
                  )
                })}
              </div>
            </div>
          </div>
        </div>

        <SettingRow
          icon={Sliders}
          title="UI density"
          description="Compact reduces control heights and padding for denser tables and toolbars."
          actions={
            <Tabs
              size="compact"
              selectedIndex={densityIndex}
              onSelect={(i) => updatePrefs({ density: DENSITY_OPTIONS[i].value })}
              aria-label="UI density"
              className="border border-border/80 bg-surface/60"
            >
              {DENSITY_OPTIONS.map((opt, i) => (
                <TabsItem key={opt.value} index={i} label={opt.label} />
              ))}
            </Tabs>
          }
        />

        <SettingRow
          icon={Square}
          title="Corner style"
          description="Adjust border radius across controls, menus, and navigation."
          actions={
            <Tabs
              size="compact"
              selectedIndex={shapeIndex}
              onSelect={(i) => updatePrefs({ shape: SHAPE_OPTIONS[i].value })}
              aria-label="Corner style"
              className="border border-border/80 bg-surface/60"
            >
              {SHAPE_OPTIONS.map((opt, i) => (
                <TabsItem key={opt.value} index={i} label={opt.label} />
              ))}
            </Tabs>
          }
        />

        <SettingRow
          icon={PanelLeft}
          title="Sidebar layout"
          description="Choose classic, floating, or inset framing, and hover-peek when collapsed."
          actions={
            <div className="flex flex-wrap items-center gap-3">
              <Tabs
                size="compact"
                selectedIndex={sidebarIndex}
                onSelect={(i) => updatePrefs({ sidebarVariant: SIDEBAR_VARIANT_OPTIONS[i].value })}
                aria-label="Sidebar style"
                className="border border-border/80 bg-surface/60"
              >
                {SIDEBAR_VARIANT_OPTIONS.map((opt, i) => (
                  <TabsItem key={opt.value} index={i} label={opt.label} />
                ))}
              </Tabs>
              <Switch
                size="compact"
                label="Hover peek"
                checked={prefs.sidebarPeek === 'hover'}
                onToggle={() => updatePrefs({ sidebarPeek: prefs.sidebarPeek === 'hover' ? 'none' : 'hover' })}
              />
            </div>
          }
        />
      </div>
    </Panel>
  )
}

function WorkspacePrefsPanel() {
  const { prefs, updatePrefs, resetPrefs } = usePreferences()

  const homeIndex = Math.max(0, HOME_OPTIONS.findIndex((o) => o.value === prefs.defaultHome))
  const timeStyleIndex = Math.max(0, TIME_STYLE_OPTIONS.findIndex((o) => o.value === prefs.timeStyle))
  const tzIndex = Math.max(0, TZ_OPTIONS.findIndex((o) => o.value === prefs.timeZone))
  const hourIndex = Math.max(0, HOUR_OPTIONS.findIndex((o) => o.value === prefs.hourCycle))
  const fontIndex = Math.max(0, LOG_FONT_OPTIONS.findIndex((o) => o.value === prefs.logFontSize))

  const sampleIso = new Date(Date.now() - 4 * 60_000).toISOString()

  return (
    <Panel
      title="Workspace & personal"
      actions={
        <Button type="button" variant="ghost" size="sm" onClick={resetPrefs}>
          <RotateCcw data-icon="inline-start" />
          Reset defaults
        </Button>
      }
      flush
    >
      <div className="divide-y divide-border/80">
        <SettingRow
          icon={Home}
          title="Default home page"
          description="Where signing in or opening the dashboard lands first."
          actions={
            <Tabs
              size="compact"
              selectedIndex={homeIndex}
              onSelect={(i) => updatePrefs({ defaultHome: HOME_OPTIONS[i].value })}
              aria-label="Default home page"
              className="border border-border/80 bg-surface/60"
            >
              {HOME_OPTIONS.map((opt, i) => (
                <TabsItem key={opt.value} index={i} label={opt.label} />
              ))}
            </Tabs>
          }
        />

        <div className="px-4 py-3.5">
          <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
            <div className="flex min-w-0 items-start gap-3">
              <span className="mt-0.5 grid size-8 shrink-0 place-items-center rounded-lg bg-surface text-muted-foreground shadow-[0_0_0_1px_var(--border)]">
                <Clock className="size-4" aria-hidden />
              </span>
              <div className="min-w-0">
                <span className="text-[13.5px] font-medium text-foreground">Timestamps</span>
                <p className="mt-0.5 text-[12.5px] text-muted-foreground">
                  Preview: <span className="font-mono text-foreground">{timeAgo(sampleIso)}</span>
                  <span className="mx-1.5">·</span>
                  <span className="font-mono">{fullDate(sampleIso)}</span>
                </p>
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-2 pl-11 sm:justify-end sm:pl-0">
              <Tabs
                size="compact"
                selectedIndex={timeStyleIndex}
                onSelect={(i) => updatePrefs({ timeStyle: TIME_STYLE_OPTIONS[i].value })}
                aria-label="Timestamp style"
                className="border border-border/80 bg-surface/60"
              >
                {TIME_STYLE_OPTIONS.map((opt, i) => (
                  <TabsItem key={opt.value} index={i} label={opt.label} />
                ))}
              </Tabs>
              <Tabs
                size="compact"
                selectedIndex={tzIndex}
                onSelect={(i) => updatePrefs({ timeZone: TZ_OPTIONS[i].value })}
                aria-label="Timezone"
                className="border border-border/80 bg-surface/60"
              >
                {TZ_OPTIONS.map((opt, i) => (
                  <TabsItem key={opt.value} index={i} label={opt.label} />
                ))}
              </Tabs>
              <Tabs
                size="compact"
                selectedIndex={hourIndex}
                onSelect={(i) => updatePrefs({ hourCycle: HOUR_OPTIONS[i].value })}
                aria-label="Clock format"
                className="border border-border/80 bg-surface/60"
              >
                {HOUR_OPTIONS.map((opt, i) => (
                  <TabsItem key={opt.value} index={i} label={opt.label} />
                ))}
              </Tabs>
            </div>
          </div>
        </div>

        <SettingRow
          icon={TerminalSquare}
          title="Logs & terminal"
          description="Monospace font size and default line-wrapping in log panes and shell sessions."
          actions={
            <div className="flex flex-wrap items-center gap-3">
              <Tabs
                size="compact"
                selectedIndex={fontIndex}
                onSelect={(i) => updatePrefs({ logFontSize: LOG_FONT_OPTIONS[i].value })}
                aria-label="Log and terminal font size"
                className="border border-border/80 bg-surface/60"
              >
                {LOG_FONT_OPTIONS.map((opt, i) => (
                  <TabsItem key={opt.value} index={i} label={opt.label} />
                ))}
              </Tabs>
              <Switch
                size="compact"
                label="Wrap lines"
                checked={prefs.logWrap}
                onToggle={() => updatePrefs({ logWrap: !prefs.logWrap })}
              />
            </div>
          }
        />
      </div>
    </Panel>
  )
}

const PAIRING_TTL_OPTIONS = [
  { value: '300', label: '5 minutes' },
  { value: '600', label: '10 minutes' },
  { value: '900', label: '15 minutes' },
]

function PairedDevicesPanel() {
  const queryClient = useQueryClient()
  const devices = useQuery(devicesQuery)
  const me = useQuery(meQuery).data
  const allowedRoles = ROLES.filter((r) => me && hasRole(me.role, r.value))
  const [pairDialogOpen, setPairDialogOpen] = useState(false)
  const [pairRole, setPairRole] = useState<Schemas['Role']>('developer')
  const [pairTtl, setPairTtl] = useState('300')
  const [pairing, setPairing] = useState<Schemas['PairingCode'] | null>(null)
  const [revoking, setRevoking] = useState<Schemas['ApiToken'] | null>(null)

  const effectiveRole: Schemas['Role'] = allowedRoles.some((r) => r.value === pairRole)
    ? pairRole
    : (me?.role ?? allowedRoles.at(-1)?.value ?? 'viewer')

  const createPair = useMutation({
    mutationFn: (body: Schemas['CreatePairingRequest']) =>
      unwrap(api.POST('/api/v1/devices/pair', { body })),
    onSuccess: (res) => {
      setPairDialogOpen(false)
      setPairing(res)
    },
  })

  const revoke = useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE('/api/v1/devices/{id}', { params: { path: { id } } })),
    meta: { success: 'Paired device revoked' },
    onSuccess: async () => {
      setRevoking(null)
      await queryClient.invalidateQueries({ queryKey: devicesQuery.queryKey })
    },
  })

  function submitPair(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    createPair.mutate({
      role: effectiveRole,
      expires_in_secs: Number(pairTtl) || 300,
    })
  }

  return (
    <>
      <Panel
        title={
          devices.data ? `Paired devices (${devices.data.length})` : 'Paired devices'
        }
        actions={
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => {
              if (me?.role) setPairRole(me.role)
              setPairDialogOpen(true)
            }}
          >
            <Plus data-icon="inline-start" />
            Pair device
          </Button>
        }
        flush
      >
        {pairing ? (
          <div className="border-b border-border/80 bg-surface/50 p-4">
            <div className="flex flex-col gap-3 rounded-xl border border-ok/35 bg-ok/8 p-3.5 sm:flex-row sm:items-center sm:justify-between">
              <div className="min-w-0 space-y-1.5">
                <div className="flex flex-wrap items-center gap-2 text-[13px] font-medium text-foreground">
                  <span>One-time pairing code</span>
                  <Badge variant="solid" color="emerald" size="compact" className="capitalize">
                    {pairing.role}
                  </Badge>
                  <span className="text-[12px] font-normal text-muted-foreground tabular-nums">
                    Single use · expires {timeAgo(pairing.expires_at)}
                  </span>
                </div>
                <div className="font-mono text-xl font-bold tracking-[0.2em] text-foreground select-all">
                  {pairing.code}
                </div>
                <div className="max-w-xl pt-1">
                  <InputCopy
                    label="CLI command"
                    value={`rig login ${window.location.origin} --pair ${pairing.code}`}
                    variant="button"
                  />
                </div>
              </div>
              <div className="flex shrink-0 flex-wrap items-center gap-2">
                <CopyButton value={pairing.code} label="Copy code" />
                <Button type="button" variant="ghost" size="sm" onClick={() => setPairing(null)}>
                  Dismiss
                </Button>
              </div>
            </div>
          </div>
        ) : null}

        {devices.isPending ? (
          <div className="space-y-2 p-4">
            <Skeleton className="h-10" />
            <Skeleton className="h-10" />
          </div>
        ) : devices.isError ? (
          <div className="px-4 py-4 text-[13px] text-fail">{devices.error.message}</div>
        ) : devices.data.length === 0 ? (
          <div className="px-4 py-6 text-[13px] text-muted-foreground">
            No paired Rig Desktop or CLI devices yet.
          </div>
        ) : (
          <div className="divide-y divide-border/80">
            {devices.data.map((d) => (
              <div
                key={d.id}
                className="flex flex-col gap-2.5 px-4 py-3 sm:flex-row sm:items-center sm:justify-between"
              >
                <div className="flex min-w-0 items-start gap-3">
                  <span className="mt-0.5 grid size-8 shrink-0 place-items-center rounded-lg bg-surface text-muted-foreground shadow-[0_0_0_1px_var(--border)]">
                    <Laptop className="size-4" aria-hidden />
                  </span>
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-[13.5px] font-medium text-foreground">
                        {d.name}
                      </span>
                      <Badge variant="solid" color="gray" size="compact" className="capitalize">
                        {d.role}
                      </Badge>
                      {d.current ? (
                        <Badge variant="solid" color="emerald" size="compact">
                          This device
                        </Badge>
                      ) : null}
                    </div>
                    <p className="mt-0.5 break-words text-[12px] text-muted-foreground tabular-nums sm:truncate">
                      <span className="font-mono">{d.prefix}…</span>
                      {d.last_ip ? <span className="font-mono"> · {d.last_ip}</span> : null}
                      {' · '}
                      Active {d.last_used_at ? timeAgo(d.last_used_at) : 'never'} · Paired{' '}
                      {timeAgo(d.created_at)}
                    </p>
                  </div>
                </div>
                <div className="shrink-0 pl-11 sm:pl-0">
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    aria-label={`Revoke device ${d.name} (${d.prefix}…)`}
                    onClick={() => setRevoking(d)}
                  >
                    <Trash2 data-icon="inline-start" />
                    Revoke
                  </Button>
                </div>
              </div>
            ))}
          </div>
        )}
      </Panel>

      <Dialog open={pairDialogOpen} onOpenChange={setPairDialogOpen}>
        <DialogContent size="sm">
          <form onSubmit={submitPair} className="contents">
            <DialogHeader>
              <DialogTitle>Pair a device</DialogTitle>
              <DialogDescription>
                Generate a single-use code for Rig Desktop or the Rig CLI.
              </DialogDescription>
            </DialogHeader>
            <FieldGroup>
              <div className="grid gap-4 sm:grid-cols-2">
                <Field>
                  <FieldLabel htmlFor="pair-role">Role</FieldLabel>
                  <Select value={effectiveRole} onValueChange={(v) => setPairRole(v as Schemas['Role'])}>
                    <SelectTrigger id="pair-role" className="w-full" />
                    <SelectContent>
                      {allowedRoles.map((r, i) => (
                        <SelectItem key={r.value} index={i} value={r.value}>
                          {r.label}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </Field>
                <Field>
                  <FieldLabel htmlFor="pair-ttl">Expires after</FieldLabel>
                  <Select value={pairTtl} onValueChange={(v) => v && setPairTtl(v)}>
                    <SelectTrigger id="pair-ttl" className="w-full" />
                    <SelectContent>
                      {PAIRING_TTL_OPTIONS.map((t, i) => (
                        <SelectItem key={t.value} index={i} value={t.value}>
                          {t.label}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </Field>
              </div>
              <FieldDescription>
                {ROLES.find((r) => r.value === effectiveRole)?.hint}.
              </FieldDescription>
            </FieldGroup>
            <DialogFooter>
              <Button type="button" variant="outline" onClick={() => setPairDialogOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" disabled={createPair.isPending}>
                {createPair.isPending ? <Spinner data-icon="inline-start" /> : null}
                Generate code
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <AlertDialog open={revoking !== null} onOpenChange={(open) => (!open ? setRevoking(null) : undefined)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Revoke “{revoking?.name}”?</AlertDialogTitle>
            <AlertDialogDescription>
              This device is immediately disconnected and its active event and log streams are closed.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep device</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={revoke.isPending}
              onClick={() => revoking && revoke.mutate(revoking.id)}
            >
              Revoke device
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}

function ActiveSessionsPanel() {
  const queryClient = useQueryClient()
  const sessions = useQuery(sessionsQuery)
  const [revokingId, setRevokingId] = useState<string | null>(null)

  const revoke = useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE('/api/v1/account/sessions/{id}', { params: { path: { id } } })),
    meta: { success: 'Session signed out' },
    onMutate: (id) => setRevokingId(id),
    onSettled: () => setRevokingId(null),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: sessionsQuery.queryKey }),
  })

  return (
    <Panel
      title={
        sessions.data
          ? `Active browser sessions (${sessions.data.length})`
          : 'Active browser sessions'
      }
      flush
    >
      {sessions.isPending ? (
        <div className="space-y-2 p-4">
          <Skeleton className="h-10" />
          <Skeleton className="h-10" />
        </div>
      ) : sessions.isError ? (
        <div className="px-4 py-4 text-[13px] text-fail">{sessions.error.message}</div>
      ) : sessions.data.length === 0 ? (
        <div className="px-4 py-6 text-[13px] text-muted-foreground">No active browser sessions.</div>
      ) : (
        <div className="divide-y divide-border/80">
          {sessions.data.map((s) => (
            <div
              key={s.id}
              className="flex flex-col gap-2.5 px-4 py-3 sm:flex-row sm:items-center sm:justify-between"
            >
              <div className="flex min-w-0 items-start gap-3">
                <span className="mt-0.5 grid size-8 shrink-0 place-items-center rounded-lg bg-surface text-muted-foreground shadow-[0_0_0_1px_var(--border)]">
                  <Globe className="size-4" aria-hidden />
                </span>
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="truncate text-[13.5px] font-medium text-foreground">
                      {formatSessionAgent(s.user_agent)}
                    </span>
                    {s.current ? (
                      <Badge variant="solid" color="emerald" size="compact">
                        Current
                      </Badge>
                    ) : null}
                  </div>
                  <p className="mt-0.5 break-words text-[12px] text-muted-foreground tabular-nums sm:truncate">
                    {s.ip ? <span className="font-mono">{s.ip} · </span> : null}
                    Active {timeAgo(s.last_active_at ?? s.created_at)} · Signed in {timeAgo(s.created_at)}
                  </p>
                </div>
              </div>
              {!s.current ? (
                <div className="shrink-0 pl-11 sm:pl-0">
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    aria-label={`Revoke session ${formatSessionAgent(s.user_agent)}${s.ip ? ` from ${s.ip}` : ''}, active ${timeAgo(s.last_active_at ?? s.created_at)} (${s.id.slice(-6)})`}
                    disabled={revoke.isPending && revokingId === s.id}
                    onClick={() => revoke.mutate(s.id)}
                  >
                    {revoke.isPending && revokingId === s.id ? (
                      <Spinner data-icon="inline-start" />
                    ) : (
                      <Trash2 data-icon="inline-start" />
                    )}
                    Revoke
                  </Button>
                </div>
              ) : null}
            </div>
          ))}
        </div>
      )}
    </Panel>
  )
}

function SecurityPanel() {
  const [changingPassword, setChangingPassword] = useState(false)
  const queryClient = useQueryClient()
  const status = useQuery(totpQuery)
  const tokens = useQuery(tokensQuery)
  const activeTokens = tokens.data?.filter((t) => !isTokenExpired(t.expires_at)).length ?? 0
  const expiredTokens = (tokens.data?.length ?? 0) - activeTokens
  const [step, setStep] = useState<Step>({ kind: 'idle' })
  const [dialogError, setDialogError] = useState('')
  const close = () => {
    setDialogError('')
    setStep({ kind: 'idle' })
  }
  const refresh = () => {
    void queryClient.invalidateQueries({ queryKey: totpQuery.queryKey })
    void queryClient.invalidateQueries({ queryKey: sessionsQuery.queryKey })
  }

  const setup = useMutation({
    mutationFn: (password: string) => unwrap(api.POST('/api/v1/account/totp/setup', { body: { password } })),
    meta: { quietError: true },
    onMutate: () => setDialogError(''),
    onSuccess: (enrollment) => setStep({ kind: 'scan', enrollment }),
    onError: (e) => setDialogError(e.message),
  })
  const enable = useMutation({
    mutationFn: (code: string) => unwrap(api.POST('/api/v1/account/totp/enable', { body: { code } })),
    meta: { quietError: true, success: 'Two-factor sign-in is on. Other sessions were signed out.' },
    onMutate: () => setDialogError(''),
    onSuccess: ({ codes }) => {
      setStep({ kind: 'codes', codes })
      refresh()
    },
    onError: (e) => setDialogError(e.message),
  })
  const disable = useMutation({
    mutationFn: (body: Schemas['TotpDisable']) => unwrap(api.POST('/api/v1/account/totp/disable', { body })),
    meta: { quietError: true, success: 'Two-factor sign-in is off.' },
    onMutate: () => setDialogError(''),
    onSuccess: () => {
      close()
      refresh()
    },
    onError: (e) => setDialogError(e.message),
  })
  const regenerate = useMutation({
    mutationFn: (body: Schemas['TotpDisable']) => unwrap(api.POST('/api/v1/account/totp/recovery-codes', { body })),
    meta: { quietError: true, success: 'New recovery codes made. The old ones no longer work.' },
    onMutate: () => setDialogError(''),
    onSuccess: ({ codes }) => {
      setStep({ kind: 'codes', codes })
      refresh()
    },
    onError: (e) => setDialogError(e.message),
  })

  const data = status.data
  const lowCodes = data?.enabled && data.recovery_codes_left <= 3

  return (
    <Panel title="Security" flush>
      <div className="divide-y divide-border/80">
        <SettingRow
          icon={Lock}
          title="Password"
          description="Updating your password signs out other browsers. Access tokens stay active."
          actions={
            <Button variant="outline" size="sm" onClick={() => setChangingPassword(true)}>
              Change password
            </Button>
          }
        />

        <SettingRow
          icon={ShieldCheck}
          title="Two-factor sign-in"
          badge={
            data ? (
              data.enabled ? (
                <Badge variant="solid" color="emerald" size="compact">
                  On
                </Badge>
              ) : (
                <Badge variant="dot" color="gray" size="compact">
                  Off
                </Badge>
              )
            ) : null
          }
          description={
            !data ? (
              <Skeleton className="mt-1 h-4 w-56" />
            ) : data.enabled ? (
              <span className={cn('tabular-nums', lowCodes ? 'text-warn' : undefined)}>
                {data.recovery_codes_left} of 10 recovery codes remaining.
                {lowCodes ? ' Generate new codes before running out.' : ''}
              </span>
            ) : (
              'Protect sign-in with an authenticator app (1Password, Bitwarden, Google Authenticator, Aegis).'
            )
          }
          actions={
            !data ? (
              <Skeleton className="h-7 w-20" />
            ) : data.enabled ? (
              <>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => {
                    setDialogError('')
                    setStep({ kind: 'confirm', action: 'regenerate' })
                  }}
                >
                  New recovery codes
                </Button>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => {
                    setDialogError('')
                    setStep({ kind: 'confirm', action: 'disable' })
                  }}
                >
                  Turn off
                </Button>
              </>
            ) : (
              <Button
                size="sm"
                onClick={() => {
                  setDialogError('')
                  setStep({ kind: 'password' })
                }}
              >
                Turn on
              </Button>
            )
          }
        />

        <SettingRow
          icon={KeyRound}
          title="Access tokens"
          description={
            tokens.isPending ? (
              'Personal tokens for the CLI, MCP clients, and scripts.'
            ) : tokens.data && tokens.data.length > 0 ? (
              <span className="tabular-nums">
                {`${activeTokens} active token${activeTokens === 1 ? '' : 's'}${
                  expiredTokens > 0 ? ` · ${expiredTokens} expired` : ''
                }.`}
              </span>
            ) : (
              'No access tokens created yet.'
            )
          }
          actions={
            <Button variant="outline" size="sm" nativeButton={false} render={<Link to="/settings/tokens" />}>
              Manage tokens
              <ArrowRight data-icon="inline-end" />
            </Button>
          }
        />
      </div>

      <ChangePasswordDialog open={changingPassword} onOpenChange={setChangingPassword} />

      <Dialog open={step.kind !== 'idle'} onOpenChange={(open) => !open && step.kind !== 'codes' && close()}>
        <DialogContent size="sm">
          {step.kind === 'password' ? (
            <PasswordStep
              pending={setup.isPending}
              error={dialogError}
              onCancel={close}
              onSubmit={(password) => setup.mutate(password)}
            />
          ) : step.kind === 'scan' ? (
            <ScanStep
              enrollment={step.enrollment}
              pending={enable.isPending}
              error={dialogError}
              onCancel={close}
              onSubmit={(code) => enable.mutate(code)}
            />
          ) : step.kind === 'codes' ? (
            <CodesStep codes={step.codes} onDone={close} />
          ) : step.kind === 'confirm' ? (
            <ConfirmStep
              action={step.action}
              pending={disable.isPending || regenerate.isPending}
              error={dialogError}
              onCancel={close}
              onSubmit={(body) => (step.action === 'disable' ? disable.mutate(body) : regenerate.mutate(body))}
            />
          ) : null}
        </DialogContent>
      </Dialog>
    </Panel>
  )
}

function ChangePasswordDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent size="sm">
        {open ? <ChangePasswordForm onClose={() => onOpenChange(false)} /> : null}
      </DialogContent>
    </Dialog>
  )
}

function ChangePasswordForm({ onClose }: { onClose: () => void }) {
  const queryClient = useQueryClient()
  const [mismatch, setMismatch] = useState(false)
  const [error, setError] = useState('')
  const change = useMutation({
    mutationFn: (body: Schemas['ChangePasswordRequest']) => unwrap(api.POST('/api/v1/auth/password', { body })),
    meta: { quietError: true, success: 'Password changed. Other sessions were signed out.' },
    onMutate: () => setError(''),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: sessionsQuery.queryKey })
      onClose()
    },
    onError: (e) => setError(e.message),
  })

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    setError('')
    const form = new FormData(e.currentTarget)
    const next = String(form.get('new') ?? '')
    if (next !== String(form.get('confirm') ?? '')) {
      setMismatch(true)
      return
    }
    setMismatch(false)
    change.mutate({ current_password: String(form.get('current') ?? ''), new_password: next })
  }

  return (
    <form onSubmit={submit} className="contents">
      <DialogHeader>
        <DialogTitle>Change password</DialogTitle>
        <DialogDescription>Other browser sessions will be signed out. Access tokens keep working.</DialogDescription>
      </DialogHeader>
      <FieldGroup>
        {error ? (
          <div role="alert" className="rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-[13px] text-fail">
            {error}
          </div>
        ) : null}
        <Field>
          <FieldLabel htmlFor="pw-current">Current password</FieldLabel>
          <PasswordInput id="pw-current" name="current" required autoFocus autoComplete="current-password" />
        </Field>
        <Field>
          <FieldLabel htmlFor="pw-new">New password</FieldLabel>
          <PasswordInput id="pw-new" name="new" required minLength={10} autoComplete="new-password" />
          <FieldDescription>At least 10 characters.</FieldDescription>
        </Field>
        <Field data-invalid={mismatch || undefined}>
          <FieldLabel htmlFor="pw-confirm">Repeat new password</FieldLabel>
          <PasswordInput
            id="pw-confirm"
            name="confirm"
            required
            autoComplete="new-password"
            aria-invalid={mismatch || undefined}
            onChange={() => mismatch && setMismatch(false)}
          />
          {mismatch ? <FieldError>The two new passwords do not match.</FieldError> : null}
        </Field>
      </FieldGroup>
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" disabled={change.isPending}>
          {change.isPending ? <Spinner data-icon="inline-start" /> : null}
          Change password
        </Button>
      </DialogFooter>
    </form>
  )
}

const totpQuery = queryOptions({
  queryKey: ['account', 'totp'],
  queryFn: () => unwrap(api.GET('/api/v1/account/totp')),
})

type Step =
  | { kind: 'idle' }
  | { kind: 'password' }
  | { kind: 'scan'; enrollment: Schemas['TotpEnrollment'] }
  | { kind: 'codes'; codes: string[] }
  | { kind: 'confirm'; action: 'disable' | 'regenerate' }

function PasswordStep({
  pending,
  error,
  onCancel,
  onSubmit,
}: {
  pending: boolean
  error: string
  onCancel: () => void
  onSubmit: (password: string) => void
}) {
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        onSubmit(String(new FormData(e.currentTarget).get('password') ?? ''))
      }}
      className="contents"
    >
      <DialogHeader>
        <DialogTitle>Confirm your password</DialogTitle>
        <DialogDescription>Enter your current password to enable two-factor sign-in.</DialogDescription>
      </DialogHeader>
      <FieldGroup>
        {error ? (
          <div role="alert" className="rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-[13px] text-fail">
            {error}
          </div>
        ) : null}
        <Field>
          <FieldLabel htmlFor="tfa-password">Password</FieldLabel>
          <PasswordInput id="tfa-password" name="password" required autoFocus autoComplete="current-password" />
        </Field>
      </FieldGroup>
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onCancel}>
          Cancel
        </Button>
        <Button type="submit" disabled={pending}>
          {pending ? <Spinner data-icon="inline-start" /> : null}
          Continue
        </Button>
      </DialogFooter>
    </form>
  )
}

function ScanStep({
  enrollment,
  pending,
  error,
  onCancel,
  onSubmit,
}: {
  enrollment: Schemas['TotpEnrollment']
  pending: boolean
  error: string
  onCancel: () => void
  onSubmit: (code: string) => void
}) {
  const src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(enrollment.qr_svg)}`
  const grouped = enrollment.secret.match(/.{1,4}/g)?.join(' ') ?? enrollment.secret
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        const raw = String(new FormData(e.currentTarget).get('code') ?? '').trim()
        onSubmit(raw.replace(/[\s-]+/g, ''))
      }}
      className="contents"
    >
      <DialogHeader>
        <DialogTitle>Scan with your authenticator</DialogTitle>
        <DialogDescription>Enter the six-digit code it generates to finish.</DialogDescription>
      </DialogHeader>
      {error ? (
        <div role="alert" className="rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-[13px] text-fail">
          {error}
        </div>
      ) : null}
      <div className="flex flex-col items-center gap-3">
        <img src={src} alt="QR code for your authenticator app" width={192} height={192} className="rounded-lg border border-border bg-white p-1.5" />
        <details className="w-full rounded-lg border border-border/80 bg-surface/50 px-3 py-2 text-[13px]">
          <summary className="cursor-pointer font-medium text-muted-foreground hover:text-foreground">
            Can't scan? Enter the key by hand
          </summary>
          <div className="mt-2 flex items-center gap-2">
            <code className="min-w-0 flex-1 break-all rounded bg-card px-2 py-1 font-mono text-xs">{grouped}</code>
            <CopyButton value={enrollment.secret} label="Copy key" />
          </div>
        </details>
      </div>
      <Field>
        <FieldLabel htmlFor="tfa-code">Code</FieldLabel>
        <Input
          id="tfa-code"
          name="code"
          required
          autoFocus
          inputMode="numeric"
          autoComplete="one-time-code"
          spellCheck={false}
          maxLength={12}
          placeholder="123 456"
          className="font-mono tracking-widest"
        />
      </Field>
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onCancel}>
          Cancel
        </Button>
        <Button type="submit" disabled={pending}>
          {pending ? <Spinner data-icon="inline-start" /> : null}
          Turn on
        </Button>
      </DialogFooter>
    </form>
  )
}

function CodesStep({ codes, onDone }: { codes: string[]; onDone: () => void }) {
  const text = codes.join('\n')
  return (
    <>
      <DialogHeader>
        <DialogTitle>Save your recovery codes</DialogTitle>
        <DialogDescription>
          Each code works once if you lose your authenticator. They are not shown again.
        </DialogDescription>
      </DialogHeader>
      <ul
        className="grid grid-cols-2 gap-x-6 gap-y-1.5 rounded-lg border border-border/80 bg-surface/60 p-3 font-mono text-[13px]"
        data-testid="recovery-codes"
      >
        {codes.map((c) => (
          <li key={c}>{c}</li>
        ))}
      </ul>
      <DialogFooter>
        <CopyButton value={text} label="Copy codes" />
        <Button
          variant="outline"
          onClick={() => {
            const url = URL.createObjectURL(new Blob([`Rig recovery codes\n\n${text}\n`], { type: 'text/plain' }))
            const a = Object.assign(document.createElement('a'), { href: url, download: 'rig-recovery-codes.txt' })
            a.click()
            URL.revokeObjectURL(url)
          }}
        >
          Download
        </Button>
        <Button onClick={onDone}>I saved them</Button>
      </DialogFooter>
    </>
  )
}

function ConfirmStep({
  action,
  pending,
  error,
  onCancel,
  onSubmit,
}: {
  action: 'disable' | 'regenerate'
  pending: boolean
  error: string
  onCancel: () => void
  onSubmit: (body: Schemas['TotpDisable']) => void
}) {
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        const form = new FormData(e.currentTarget)
        onSubmit({ password: String(form.get('password') ?? ''), code: String(form.get('code') ?? '').trim() })
      }}
      className="contents"
    >
      <DialogHeader>
        <DialogTitle>{action === 'disable' ? 'Turn off two-factor sign-in' : 'Make new recovery codes'}</DialogTitle>
        <DialogDescription>
          {action === 'disable'
            ? 'Your password will be enough to sign in again. Other sessions are signed out.'
            : 'Existing recovery codes will stop working.'}
        </DialogDescription>
      </DialogHeader>
      <FieldGroup>
        {error ? (
          <div role="alert" className="rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-[13px] text-fail">
            {error}
          </div>
        ) : null}
        <Field>
          <FieldLabel htmlFor="tfa-confirm-password">Password</FieldLabel>
          <PasswordInput id="tfa-confirm-password" name="password" required autoFocus autoComplete="current-password" />
        </Field>
        <Field>
          <FieldLabel htmlFor="tfa-confirm-code">Authenticator or recovery code</FieldLabel>
          <Input id="tfa-confirm-code" name="code" required autoComplete="one-time-code" spellCheck={false} className="font-mono" />
        </Field>
      </FieldGroup>
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onCancel}>
          Cancel
        </Button>
        <Button type="submit" variant={action === 'disable' ? 'destructive' : 'default'} disabled={pending}>
          {pending ? <Spinner data-icon="inline-start" /> : null}
          {action === 'disable' ? 'Turn off' : 'Make new codes'}
        </Button>
      </DialogFooter>
    </form>
  )
}
