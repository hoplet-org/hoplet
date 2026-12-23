import {
  Box,
  Database,
  ExternalLink,
  FolderGit2,
  HardDriveDownload,
  Info,
  KeyRound,
  Layers,
  LayoutDashboard,
  LayoutGrid,
  Moon,
  Palette,
  Plus,
  RefreshCw,
  Rocket,
  RotateCcw,
  ScrollText,
  Server,
  Settings,
  ShieldAlert,
  ShieldCheck,
  Sliders,
  Sun,
  Terminal,
  Users,
  ZoomIn,
  ZoomOut,
} from 'lucide-react'
import { useMemo } from 'react'
import {
  CommandMenu,
  CommandMenuDialog,
  CommandMenuFooter,
  CommandMenuInput,
  CommandMenuList,
  type CommandMenuItemData,
} from '@hoplet/ui/command-menu'
import type { DesktopSettingsTab } from '../views/DesktopSettingsView'
import { domainToUrl } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import { usePreferences } from '@/lib/preferences'
import { canDeployWorkloads, canManageServerSnapshots } from '@/lib/team'
import { roleSettingsTabsSummary } from '@/lib/ux'
import type { App, Database as DbType, Role, ServerView } from '@/lib/types'

interface CommandPaletteProps {
  open: boolean
  onClose: () => void
  servers: ServerView[]
  activeServer: ServerView | null
  activeRole?: Role
  apps: App[]
  databases: DbType[]
  onSelectServer: (id: string) => void
  onNavigate: (
    section:
      | 'overview'
      | 'topology'
      | 'apps'
      | 'catalog'
      | 'local'
      | 'databases'
      | 'settings'
      | 'account',
    appId?: string,
    tab?: string,
  ) => void
  onOpenDatabase: (dbId: string) => void
  onRefreshServer: () => void
  onReconnectServer: () => void
  onAddServer: () => void
  onDeployApp: () => void
  onCreateDatabase: () => void
  onOpenAppSettings: (tab?: DesktopSettingsTab) => void
}

export function CommandPalette({
  open,
  onClose,
  servers,
  activeServer,
  activeRole,
  apps,
  databases,
  onSelectServer,
  onNavigate,
  onOpenDatabase,
  onRefreshServer,
  onReconnectServer,
  onAddServer,
  onDeployApp,
  onCreateDatabase,
  onOpenAppSettings,
}: CommandPaletteProps) {
  const { prefs, resolvedTheme, updatePrefs, zoomIn, zoomOut, resetZoom } = usePreferences()

  const items = useMemo<CommandMenuItemData[]>(() => {
    const out: CommandMenuItemData[] = []

    const isAdmin = activeRole === 'admin' || activeRole === 'owner'
    const canDeploy = canDeployWorkloads(activeRole)
    const canSnapshot = canManageServerSnapshots(activeRole)
    if (activeServer) {
      out.push(
        ...(canDeploy
          ? [
              {
                value: 'act-deploy-app',
                group: 'Quick Actions',
                label: 'Deploy App…',
                description: 'Repo, local folder, or image',
                icon: Rocket,
                keywords: ['deploy', 'create', 'app', 'new', 'github'],
                onSelect: onDeployApp,
              },
              {
                value: 'act-create-db',
                group: 'Quick Actions',
                label: 'Create Database…',
                description: 'Managed SQL, Redis, or Mongo',
                icon: Database,
                keywords: ['database', 'postgres', 'redis', 'mysql', 'mariadb', 'mongo'],
                onSelect: onCreateDatabase,
              },
            ]
          : []),
        {
          value: 'act-refresh-server',
          group: 'Quick Actions',
          label: `Refresh ${activeServer.name}`,
          description: 'Reload host & workloads',
          icon: RefreshCw,
          keywords: ['refresh', 'reload', 'sync'],
          onSelect: onRefreshServer,
        },
        ...(activeServer.health === 'offline' || activeServer.health === 'degraded'
          ? [
              {
                value: 'act-reconnect-server',
                group: 'Quick Actions',
                label: `Reconnect ${activeServer.name}`,
                description: activeServer.health_error ?? 'Restart server stream',
                icon: RefreshCw,
                keywords: ['reconnect', 'retry', 'offline'],
                onSelect: onReconnectServer,
              },
            ]
          : []),
        {
          value: 'nav-overview',
          group: 'Navigation',
          label: 'Overview',
          description: 'Health, usage, events',
          icon: LayoutDashboard,
          onSelect: () => onNavigate('overview'),
        },
        {
          value: 'nav-topology',
          group: 'Navigation',
          label: 'Topology & hoplet.toml',
          description: 'Spec sync, secrets, approvals',
          icon: Layers,
          keywords: ['topology', 'hoplet.toml', 'hoplet.toml', 'spec', 'secrets', 'drift', 'approvals'],
          onSelect: () => onNavigate('topology', undefined, 'services'),
        },
        {
          value: 'nav-approvals',
          group: 'Navigation',
          label: 'Approvals Inbox',
          description: 'Pending MCP & spec plans',
          icon: ShieldAlert,
          keywords: ['approvals', 'mcp', 'agent', 'plan', 'pending'],
          onSelect: () => onNavigate('topology', undefined, 'approvals'),
        },
        {
          value: 'nav-apps',
          group: 'Navigation',
          label: 'Applications',
          description: `${apps.filter((a) => !a.parent_app_id).length} apps`,
          icon: Box,
          onSelect: () => onNavigate('apps'),
        },
        {
          value: 'nav-catalog',
          group: 'Navigation',
          label: 'App Catalog',
          description: 'One-click self-hosted templates',
          icon: LayoutGrid,
          keywords: ['catalog', 'templates', 'store', 'self-hosted', 'docker'],
          onSelect: () => onNavigate('catalog'),
        },
        {
          value: 'nav-local',
          group: 'Navigation',
          label: 'Local Repositories',
          description: 'Projects on this machine',
          icon: FolderGit2,
          onSelect: () => onNavigate('local'),
        },
        {
          value: 'nav-dbs',
          group: 'Navigation',
          label: 'Databases',
          description: `${databases.length} managed databases`,
          icon: Database,
          onSelect: () => onNavigate('databases'),
        },
        {
          value: 'nav-backup',
          group: 'Navigation',
          label: canSnapshot ? 'Snapshot Backup & Restore' : 'Backup Reminders',
          description: canSnapshot ? 'Export or restore server' : 'Local reminder schedules',
          icon: HardDriveDownload,
          keywords: ['snapshot', 'backup', 'restore', 'migrate', 'reminder', 'export'],
          onSelect: () => onNavigate('settings', undefined, 'backup'),
        },
        {
          value: 'nav-account',
          group: 'Navigation',
          label: 'Account & 2FA',
          description: 'Profile, password, TOTP',
          icon: ShieldCheck,
          keywords: ['account', 'profile', 'avatar', 'password', '2fa', 'totp'],
          onSelect: () => onNavigate('account'),
        },
        {
          value: 'nav-settings',
          group: 'Navigation',
          label: 'Server Settings',
          description: roleSettingsTabsSummary(activeRole),
          icon: Settings,
          onSelect: () => onNavigate('settings', undefined, 'general'),
        },
        ...(isAdmin
          ? [
              {
                value: 'nav-team',
                group: 'Navigation',
                label: 'Team Members',
                description: 'Members, roles, invites',
                icon: Users,
                keywords: ['team', 'members', 'roles', 'users', 'invite'],
                onSelect: () => onNavigate('settings', undefined, 'team'),
              },
              {
                value: 'nav-audit',
                group: 'Navigation',
                label: 'Audit Log',
                description: 'Security & deploy history',
                icon: ScrollText,
                keywords: ['audit', 'history', 'events', 'activity', 'log'],
                onSelect: () => onNavigate('settings', undefined, 'audit'),
              },
            ]
          : []),
      )

      for (const app of apps.filter((a) => !a.parent_app_id)) {
        out.push({
          value: `app-${app.id}`,
          group: 'Apps',
          label: app.name,
          description: `${app.project_name} · ${app.sleeping ? 'sleeping' : app.status}`,
          icon: Box,
          keywords: [app.project_name, app.status, app.source_kind, ...app.domains],
          onSelect: () => onNavigate('apps', app.id, 'deployments'),
        })
        out.push({
          value: `logs-${app.id}`,
          group: 'App Actions',
          label: `Logs: ${app.name}`,
          description: 'Live container logs',
          icon: ScrollText,
          keywords: ['logs', 'stdout', 'stderr', app.name],
          onSelect: () => onNavigate('apps', app.id, 'logs'),
        })
        out.push({
          value: `env-${app.id}`,
          group: 'App Actions',
          label: `Env: ${app.name}`,
          description: 'Variables & .env diff',
          icon: KeyRound,
          keywords: ['env', 'secrets', 'dotenv', app.name],
          onSelect: () => onNavigate('apps', app.id, 'env'),
        })
        if (app.domains[0]) {
          const url = app.primary_url ?? domainToUrl(app.domains[0])
          out.push({
            value: `open-url-${app.id}`,
            group: 'App Actions',
            label: `Open ${app.domains[0]}`,
            description: `Open ${app.name}`,
            icon: ExternalLink,
            keywords: ['open', 'browser', 'url', 'domain', app.name, app.domains[0]],
            onSelect: () => void desktopApi.openExternalUrl(url),
          })
        }
        if (canDeploy && app.status === 'running' && !app.sleeping) {
          out.push({
            value: `term-${app.id}`,
            group: 'App Actions',
            label: `Terminal: ${app.name}`,
            description: 'Container shell',
            icon: Terminal,
            keywords: ['shell', 'exec', 'ssh', app.name],
            onSelect: () => onNavigate('apps', app.id, 'terminal'),
          })
        }
      }

      for (const db of databases) {
        out.push({
          value: `db-${db.id}`,
          group: 'Databases',
          label: db.name,
          description: `${db.engine} ${db.version} · ${db.status}`,
          icon: Database,
          keywords: ['database', db.engine, db.project_name, db.status],
          onSelect: () => onOpenDatabase(db.id),
        })
      }
    }

    servers.forEach((s, idx) => {
      out.push({
        value: `srv-${s.id}`,
        group: 'Switch Server',
        label: s.name,
        description: s.url,
        icon: Server,
        shortcut: idx < 9 ? `mod+${idx + 1}` : undefined,
        onSelect: () => onSelectServer(s.id),
      })
    })

    out.push(
      {
        value: 'act-add-server',
        group: 'Switch Server',
        label: 'Add Hoplet Server…',
        description: 'Pair code or password',
        icon: Plus,
        shortcut: 'mod+n',
        onSelect: onAddServer,
      },
      {
        value: 'act-zoom-in',
        group: 'Interface',
        label: 'Zoom In',
        description: `${Math.round(prefs.zoom * 100)}%`,
        icon: ZoomIn,
        shortcut: 'mod++',
        keywords: ['scale', 'larger', 'bigger', 'font', 'size'],
        onSelect: zoomIn,
      },
      {
        value: 'act-zoom-out',
        group: 'Interface',
        label: 'Zoom Out',
        description: `${Math.round(prefs.zoom * 100)}%`,
        icon: ZoomOut,
        shortcut: 'mod+-',
        keywords: ['scale', 'smaller', 'font', 'size'],
        onSelect: zoomOut,
      },
      {
        value: 'act-zoom-reset',
        group: 'Interface',
        label: 'Reset Zoom to 100%',
        icon: RotateCcw,
        shortcut: 'mod+0',
        keywords: ['scale', 'default', 'reset'],
        onSelect: resetZoom,
      },
      {
        value: 'act-theme',
        group: 'Interface',
        label: resolvedTheme === 'dark' ? 'Switch to Light Mode' : 'Switch to Dark Mode',
        icon: resolvedTheme === 'dark' ? Sun : Moon,
        keywords: ['theme', 'dark', 'light'],
        onSelect: () => updatePrefs({ theme: resolvedTheme === 'dark' ? 'light' : 'dark' }),
      },
      {
        value: 'act-app-settings',
        group: 'App Settings',
        label: 'General Preferences',
        description: 'Startup, sidebar, logs, notifications',
        icon: Sliders,
        shortcut: 'mod+,',
        keywords: ['preferences', 'settings', 'general', 'desktop'],
        onSelect: () => onOpenAppSettings('general'),
      },
      {
        value: 'act-appearance',
        group: 'App Settings',
        label: 'Appearance & Zoom',
        description: 'Theme, surface, density',
        icon: Palette,
        keywords: ['theme', 'color', 'zoom', 'appearance'],
        onSelect: () => onOpenAppSettings('appearance'),
      },
      {
        value: 'act-manage-servers',
        group: 'App Settings',
        label: 'Manage Servers',
        description: 'Rename, reorder, disconnect',
        icon: Server,
        keywords: ['servers', 'manage', 'rename', 'reorder'],
        onSelect: () => onOpenAppSettings('servers'),
      },
      {
        value: 'act-cli',
        group: 'App Settings',
        label: 'CLI & MCP Setup',
        description: 'CLI binary & MCP config',
        icon: Terminal,
        keywords: ['cli', 'mcp', 'command line'],
        onSelect: () => onOpenAppSettings('cli'),
      },
      {
        value: 'act-updates',
        group: 'App Settings',
        label: 'Versions & Updates',
        description: 'Updates & diagnostics',
        icon: Info,
        keywords: ['version', 'update', 'diagnostics', 'about'],
        onSelect: () => onOpenAppSettings('updates'),
      },
    )

    return out
  }, [
    activeRole,
    activeServer,
    apps,
    databases,
    onAddServer,
    onCreateDatabase,
    onDeployApp,
    onNavigate,
    onOpenAppSettings,
    onOpenDatabase,
    onReconnectServer,
    onRefreshServer,
    onSelectServer,
    prefs.zoom,
    resetZoom,
    resolvedTheme,
    servers,
    updatePrefs,
    zoomIn,
    zoomOut,
  ])

  return (
    <CommandMenuDialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose()
      }}
      shortcut={null}
      title="Command Menu"
      description="Jump to servers, apps, databases, terminals, or adjust UI settings"
    >
      <CommandMenu items={items}>
        <CommandMenuInput
          placeholder={
            activeServer
              ? `Search ${activeServer.name} apps, deploy, zoom, servers…`
              : 'Search servers and actions…'
          }
        />
        <CommandMenuList />
        <CommandMenuFooter />
      </CommandMenu>
    </CommandMenuDialog>
  )
}
