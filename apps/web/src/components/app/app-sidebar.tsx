import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, useLocation, useNavigate } from '@tanstack/react-router'
import { BookOpen, Boxes, PinOff } from 'lucide-react'
import { useMemo } from 'react'
import { api, unwrap, type Schemas } from '@/api/client'
import { metaQuery, projectsQuery } from '@/api/queries'
import { OrgMark } from '@hoplet/ui/app/logo'
import { Badge } from '@hoplet/ui/badge'
import { ProfileMenu } from '@hoplet/ui/profile-menu'
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuAction,
  SidebarMenuButton,
  SidebarMenuItem,
  useSidebar,
} from '@hoplet/ui/sidebar'
import { PERSONAL_NAV, sidebarNavFor } from '@/lib/nav'
import { isEnvBadgeColor, usePreferences } from '@/lib/preferences'

function isNavActive(pathname: string, to: string): boolean {
  if (to === '/') return pathname === '/'
  return pathname === to || pathname.startsWith(`${to}/`)
}

export function AppSidebar({
  me,
  onMobileNavigate,
}: {
  me: Schemas['Me']
  onMobileNavigate?: () => void
}) {
  const { pathname } = useLocation()
  const { prefs, togglePinnedProject } = usePreferences()
  const { isMobile, setOpenMobile } = useSidebar()
  const projects = useQuery({
    ...projectsQuery,
    enabled: prefs.pinnedProjects.length > 0,
  })
  const meta = useQuery(metaQuery).data
  const groups = sidebarNavFor(me.role, meta?.mode ? (meta.capabilities ?? []) : [])

  const handleNavClick = () => {
    if (!isMobile) return
    setOpenMobile(false)
    onMobileNavigate?.()
  }

  const pinned = useMemo(() => {
    if (prefs.pinnedProjects.length === 0 || !projects.data) return []
    const byId = new Map(projects.data.map((p) => [p.id, p]))
    return prefs.pinnedProjects
      .map((id) => byId.get(id))
      .filter((p): p is Schemas['Project'] => Boolean(p))
  }, [prefs.pinnedProjects, projects.data])

  const envColor = isEnvBadgeColor(me.org.env_color) ? me.org.env_color : 'emerald'

  return (
    <Sidebar variant={prefs.sidebarVariant} collapsible="offcanvas">
      <SidebarHeader className="px-2.5 pt-3 pb-1">
        <SidebarMenu>
          <SidebarMenuItem>
            <SidebarMenuButton size="lg" render={<Link to="/" onClick={handleNavClick} />}>
              <OrgMark logoUrl={me.org.logo_url} name={me.org.name} className="size-7 shrink-0 rounded-lg" />
              <span className="flex min-w-0 flex-1 items-center gap-2 leading-tight">
                <span className="truncate font-semibold text-foreground">{me.org.name}</span>
                {me.org.env_label ? (
                  <Badge variant="solid" color={envColor} size="compact" className="shrink-0">
                    {me.org.env_label}
                  </Badge>
                ) : null}
              </span>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarHeader>

      <SidebarContent className="px-2 py-2">
        {groups.map((group, idx) => {
          const isSettings = group.label === 'Settings'
          return (
            <div key={group.label}>
              {idx === 1 && pinned.length > 0 ? (
                <SidebarGroup collapsible defaultOpen>
                  <SidebarGroupLabel>Pinned</SidebarGroupLabel>
                  <SidebarGroupContent>
                    <SidebarMenu>
                      {pinned.map((project) => {
                        const to = `/projects/${project.id}`
                        const active = isNavActive(pathname, to)
                        return (
                          <SidebarMenuItem key={project.id}>
                            <SidebarMenuButton
                              isActive={active}
                              icon={Boxes}
                              render={
                                <Link
                                  to="/projects/$projectId"
                                  params={{ projectId: project.id }}
                                  aria-current={active ? 'page' : undefined}
                                  onClick={handleNavClick}
                                />
                              }
                            >
                              {project.name}
                            </SidebarMenuButton>
                            <SidebarMenuAction
                              showOnHover
                              className="pointer-coarse:opacity-100"
                              aria-label={`Unpin ${project.name}`}
                              title="Unpin project"
                              onClick={() => togglePinnedProject(project.id)}
                            >
                              <PinOff className="size-3.5" />
                            </SidebarMenuAction>
                          </SidebarMenuItem>
                        )
                      })}
                    </SidebarMenu>
                  </SidebarGroupContent>
                </SidebarGroup>
              ) : null}

              <SidebarGroup collapsible={isSettings} defaultOpen>
                <SidebarGroupLabel>{group.label}</SidebarGroupLabel>
                <SidebarGroupContent>
                  <SidebarMenu>
                    {group.items.map((item) => {
                      const active = isNavActive(pathname, item.to)
                      return (
                        <SidebarMenuItem key={item.to}>
                          <SidebarMenuButton
                            isActive={active}
                            icon={item.icon}
                            render={
                              <Link
                                to={item.to}
                                aria-current={active ? 'page' : undefined}
                                onClick={handleNavClick}
                              />
                            }
                          >
                            {item.title}
                          </SidebarMenuButton>
                        </SidebarMenuItem>
                      )
                    })}
                  </SidebarMenu>
                </SidebarGroupContent>
              </SidebarGroup>
            </div>
          )
        })}
      </SidebarContent>

      <SidebarFooter className="border-t border-sidebar-border/70 px-2 py-2">
        <UserMenu me={me} onNavigate={handleNavClick} />
      </SidebarFooter>
    </Sidebar>
  )
}

function UserMenu({ me, onNavigate }: { me: Schemas['Me']; onNavigate: () => void }) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const signOut = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/auth/logout')),
    onSettled: async () => {
      queryClient.clear()
      await navigate({ to: '/login' })
    },
  })

  const go = (to: (typeof PERSONAL_NAV.items)[number]['to']) => () => {
    onNavigate()
    void navigate({ to })
  }

  return (
    <ProfileMenu
      name={me.user.name}
      detail={<span className="capitalize">{me.role}</span>}
      menuDetail={me.user.email}
      avatarUrl={me.user.avatar_url}
      items={[
        ...PERSONAL_NAV.items.map((item) => ({
          id: item.to,
          label: item.title,
          icon: item.icon,
          onSelect: go(item.to),
        })),
        {
          id: 'api-reference',
          label: 'API reference',
          icon: BookOpen,
          separated: true,
          onSelect: () => window.open('/api/docs', '_blank', 'noreferrer'),
        },
      ]}
      onSignOut={() => signOut.mutate()}
      signingOut={signOut.isPending}
    />
  )
}
