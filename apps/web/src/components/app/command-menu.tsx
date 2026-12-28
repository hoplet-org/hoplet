import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { Boxes, Database, Rocket, Search } from 'lucide-react'
import { useMemo, useState } from 'react'
import type { Schemas } from '@/api/client'
import { appsQuery, databasesQuery, metaQuery, projectsQuery } from '@/api/queries'
import { THEMES } from '@/components/app/theme-toggle'
import {
  CommandMenu as FluidCommandMenu,
  CommandMenuDialog,
  CommandMenuEmpty,
  CommandMenuFooter,
  CommandMenuInput,
  CommandMenuList,
  type CommandMenuItemData,
} from '@hoplet/ui/command-menu'
import { Button } from '@/components/ui/button'
import { KeyCaps } from '@hoplet/ui/lib/key-cap'
import { navFor } from '@/lib/nav'
import { APP_STATUS } from '@/lib/status'
import { useTheme } from '@/lib/theme'

const IS_MAC = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)

export function CommandMenu({ me }: { me: Schemas['Me'] }) {
  const [open, setOpen] = useState(false)
  const navigate = useNavigate()
  const { setTheme } = useTheme()

  const projects = useQuery({ ...projectsQuery, enabled: open, staleTime: 30_000 })
  const apps = useQuery({ ...appsQuery, enabled: open, staleTime: 30_000 })
  const databases = useQuery({ ...databasesQuery, enabled: open, staleTime: 30_000 })

  const meta = useQuery(metaQuery).data

  const items = useMemo<CommandMenuItemData[]>(() => {
    const projectList = projects.data ?? []
    const projectById = new Map(projectList.map((p) => [p.id, p]))

    const navItems: CommandMenuItemData[] = navFor(me.role, meta?.mode ? (meta.capabilities ?? []) : []).flatMap((group) =>
      group.items.map((item) => ({
        value: `nav:${item.to}`,
        label: item.title,
        group: group.label,
        icon: item.icon,
        keywords: item.keywords?.split(' ').filter(Boolean),
        onSelect: () => void navigate({ to: item.to }),
      })),
    )

    const projectItems: CommandMenuItemData[] = projectList.map((project) => ({
      value: `project:${project.id}`,
      label: project.name,
      description: project.description || project.slug,
      group: 'Projects',
      icon: Boxes,
      keywords: ['project', project.slug, project.name, project.description].filter(Boolean),
      onSelect: () => void navigate({ to: '/projects/$projectId', params: { projectId: project.id } }),
    }))

    const appItems: CommandMenuItemData[] = (apps.data ?? []).map((app) => {
      const project = projectById.get(app.project_id)
      const projectName = project?.name ?? app.project_name
      const statusLabel = app.sleeping
        ? 'Sleeping'
        : (APP_STATUS[app.status]?.label ?? app.status)
      return {
        value: `app:${app.id}`,
        label: app.name,
        description: projectName ? `${projectName} · ${statusLabel}` : statusLabel,
        group: 'Apps',
        icon: Rocket,
        keywords: [
          'app',
          app.slug,
          app.name,
          app.status,
          statusLabel,
          projectName,
          project?.slug,
        ].filter((v): v is string => Boolean(v)),
        onSelect: () => void navigate({ to: '/apps/$appId', params: { appId: app.id } }),
      }
    })

    const dbItems: CommandMenuItemData[] = (databases.data ?? []).map((db) => {
      const project = projectById.get(db.project_id)
      return {
        value: `db:${db.id}`,
        label: db.name,
        description: project ? `${db.engine} · ${project.name}` : db.engine,
        group: 'Databases',
        icon: Database,
        keywords: ['database', 'db', db.engine, db.name, project?.name, project?.slug].filter(
          (v): v is string => Boolean(v),
        ),
        onSelect: () => void navigate({ to: '/databases' }),
      }
    })

    const themeItems: CommandMenuItemData[] = THEMES.map(({ value, label, icon }) => ({
      value: `theme:${value}`,
      label,
      group: 'Theme',
      icon,
      keywords: ['theme', 'appearance', value],
      onSelect: () => setTheme(value),
    }))

    return [...navItems, ...projectItems, ...appItems, ...dbItems, ...themeItems]
  }, [apps.data, databases.data, me.role, meta, navigate, projects.data, setTheme])

  const loadingResources = open && (projects.isPending || apps.isPending || databases.isPending)

  return (
    <>
      <Button
        variant="outline"
        size="default"
        onClick={() => setOpen(true)}
        className="w-9 justify-center px-0 text-muted-foreground pointer-coarse:min-h-11 pointer-coarse:min-w-11 sm:w-52 sm:justify-between sm:px-2.5"
        aria-label="Search and jump to"
      >
        <span className="inline-flex items-center gap-1.5">
          <Search className="size-4" strokeWidth={1.75} />
          <span className="hidden text-caption sm:inline">Jump to…</span>
        </span>
        <KeyCaps keys={IS_MAC ? '⌘K' : ['Ctrl', 'K']} className="hidden sm:inline-flex" />
      </Button>

      <CommandMenuDialog
        open={open}
        onOpenChange={setOpen}
        shortcut="mod+k"
        title="Jump to"
        description="Search pages, projects, apps, databases, and actions"
      >
        <FluidCommandMenu items={items}>
          <CommandMenuInput placeholder="Search pages, projects, apps, and actions…" />
          <CommandMenuList />
          <CommandMenuEmpty>
            {loadingResources ? 'Loading resources…' : 'Nothing matches that.'}
          </CommandMenuEmpty>
          <CommandMenuFooter />
        </FluidCommandMenu>
      </CommandMenuDialog>
    </>
  )
}
