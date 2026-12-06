import { Moon, Plus, Settings, Sun } from 'lucide-react'
import { motion } from 'motion/react'
import { useState } from 'react'
import { Logo } from '@rig/ui/app/logo'
import { Tooltip, TooltipGroup } from '@rig/ui/tooltip'
import { accentHex, healthDotClass, healthLabel, initials, MOD_KEY } from '@/lib/format'
import { useShape } from '@rig/ui/lib/shape-context'
import { spring } from '@rig/ui/lib/springs'
import type { ServerView } from '@/lib/types'
import { cn } from '@rig/ui/lib/utils'

interface ServerRailProps {
  servers: ServerView[]
  activeId: string | null
  appSettingsOpen: boolean
  onSelect: (id: string) => void
  onAdd: () => void
  onReorder: (orderedIds: string[]) => void
  onOpenAppSettings: () => void
  theme: 'dark' | 'light'
  onToggleTheme: () => void
}

export function ServerRail({
  servers,
  activeId,
  appSettingsOpen,
  onSelect,
  onAdd,
  onReorder,
  onOpenAppSettings,
  theme,
  onToggleTheme,
}: ServerRailProps) {
  const shape = useShape()
  const [dragId, setDragId] = useState<string | null>(null)
  const [overId, setOverId] = useState<string | null>(null)

  function handleDrop(targetId: string) {
    if (!dragId || dragId === targetId) {
      setDragId(null)
      setOverId(null)
      return
    }
    const ids = servers.map((s) => s.id)
    const from = ids.indexOf(dragId)
    const to = ids.indexOf(targetId)
    if (from === -1 || to === -1) return
    ids.splice(from, 1)
    ids.splice(to, 0, dragId)
    onReorder(ids)
    setDragId(null)
    setOverId(null)
  }

  return (
    <aside
      aria-label="Rig servers"
      className="flex w-[60px] shrink-0 flex-col items-center border-r border-sidebar-border bg-rail py-3 select-none"
    >
      <div className="mb-3 flex size-9 items-center justify-center rounded-lg">
        <Logo className="size-6.5" />
      </div>

      <TooltipGroup>
        <div className="flex min-h-0 flex-1 flex-col items-center gap-2 overflow-y-auto px-2 py-1 scrollbar-hide">
          {servers.map((server, idx) => {
            const active = !appSettingsOpen && server.id === activeId
            const color = accentHex(server.accent)
            const isDropTarget = overId === server.id && dragId !== server.id
            const statusText = healthLabel(server.health)
            const tooltipLabel = server.health_error
              ? `${server.name} · ${statusText} (${server.health_error})`
              : `${server.name} · ${statusText}`
            return (
              <div
                key={server.id}
                draggable
                onDragStart={(e) => {
                  e.dataTransfer.setData('text/plain', server.id)
                  e.dataTransfer.effectAllowed = 'move'
                  setDragId(server.id)
                }}
                onDragOver={(e) => {
                  e.preventDefault()
                  if (overId !== server.id) setOverId(server.id)
                }}
                onDragLeave={() => {
                  if (overId === server.id) setOverId(null)
                }}
                onDrop={(e) => {
                  e.preventDefault()
                  handleDrop(server.id)
                }}
                onDragEnd={() => {
                  setDragId(null)
                  setOverId(null)
                }}
                className="relative flex w-full items-center justify-center"
              >
                {active && (
                  <motion.span
                    layoutId="server-rail-active-indicator"
                    transition={spring.moderate}
                    className="absolute -left-2 h-5 w-[3px] rounded-r-full"
                    style={{ backgroundColor: color }}
                  />
                )}
                <Tooltip
                  side="right"
                  content={tooltipLabel}
                  shortcut={idx < 9 ? [MOD_KEY, String(idx + 1)] : undefined}
                >
                  <button
                    type="button"
                    onClick={() => onSelect(server.id)}
                    aria-label={`${server.name} (${statusText})`}
                    aria-current={active ? 'true' : undefined}
                    className={cn(
                      'group relative flex size-10 items-center justify-center text-[12.5px] font-semibold tracking-tight transition-[transform,background-color,box-shadow,color] duration-100 active:scale-95',
                      shape.container,
                      active
                        ? 'text-white shadow-[var(--shadow-2)]'
                        : 'bg-card/85 text-foreground/80 shadow-[var(--shadow-1)] hover:bg-surface-4 hover:text-foreground',
                      isDropTarget && 'ring-2 ring-primary',
                    )}
                    style={
                      active
                        ? {
                            backgroundColor: color,
                            boxShadow: `inset 0 1px 0 rgba(255,255,255,0.2), 0 1px 2px rgba(0,0,0,0.28)`,
                          }
                        : undefined
                    }
                  >
                    <span>{initials(server.name)}</span>
                    <span
                      aria-hidden="true"
                      className={cn(
                        'absolute -right-0.5 -bottom-0.5 size-2.5 rounded-full border-2 border-rail',
                        healthDotClass(server.health),
                      )}
                    />
                  </button>
                </Tooltip>
              </div>
            )
          })}

          <Tooltip side="right" content="Add Rig Server" shortcut={[MOD_KEY, 'N']}>
            <button
              type="button"
              onClick={onAdd}
              aria-label="Add Rig Server"
              className={cn(
                'mt-0.5 flex size-10 items-center justify-center border border-dashed border-border text-muted-foreground transition-colors duration-80 hover:border-primary/60 hover:bg-hover hover:text-foreground active:scale-95',
                shape.container,
              )}
            >
              <Plus className="size-4" strokeWidth={1.75} />
            </button>
          </Tooltip>
        </div>

        <div className="mt-2 flex w-full flex-col items-center gap-1 border-t border-sidebar-border/80 px-2 pt-2.5">
          <Tooltip
            side="right"
            content={theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'}
          >
            <button
              type="button"
              onClick={onToggleTheme}
              aria-label={theme === 'dark' ? 'Switch to light theme' : 'Switch to dark theme'}
              className={cn(
                'flex size-9 items-center justify-center text-muted-foreground transition-colors duration-80 hover:bg-hover hover:text-foreground',
                shape.button,
              )}
            >
              {theme === 'dark' ? (
                <Sun className="size-4" strokeWidth={1.65} />
              ) : (
                <Moon className="size-4" strokeWidth={1.65} />
              )}
            </button>
          </Tooltip>
          <div className="relative flex w-full items-center justify-center">
            {appSettingsOpen && (
              <motion.span
                layoutId="server-rail-active-indicator"
                transition={spring.moderate}
                className="absolute -left-2 h-5 w-[3px] rounded-r-full bg-primary"
              />
            )}
            <Tooltip side="right" content="App settings" shortcut={[MOD_KEY, ',']}>
              <button
                type="button"
                onClick={onOpenAppSettings}
                aria-label="App settings"
                aria-current={appSettingsOpen ? 'page' : undefined}
                className={cn(
                  'flex size-9 items-center justify-center transition-colors duration-80',
                  shape.button,
                  appSettingsOpen
                    ? 'bg-active text-primary'
                    : 'text-muted-foreground hover:bg-hover hover:text-foreground',
                )}
              >
                <Settings className="size-4" strokeWidth={appSettingsOpen ? 2 : 1.65} />
              </button>
            </Tooltip>
          </div>
        </div>
      </TooltipGroup>
    </aside>
  )
}
