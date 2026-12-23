import { createContext, use, useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import { useShapeContext, type ShapeVariant } from '@hoplet/ui/lib/shape-context'
import { useSizeContext, type SizeVariant } from '@hoplet/ui/lib/size-context'

export type SidebarStyleVariant = 'sidebar' | 'floating' | 'inset'
export type SidebarPeekMode = 'none' | 'hover'
export type TimeStyle = 'relative' | 'exact'
export type TimeZoneMode = 'local' | 'utc'
export type HourCycleMode = 'auto' | '12h' | '24h'
export type DefaultHomeRoute = '/' | '/projects' | '/databases'
export type LogFontSize = 12 | 13 | 14
export type EnvBadgeColor = 'emerald' | 'amber' | 'red' | 'blue' | 'purple' | 'gray'

export const ENV_COLORS: { value: EnvBadgeColor; label: string; dot: string }[] = [
  { value: 'emerald', label: 'Emerald', dot: 'bg-emerald-500' },
  { value: 'amber', label: 'Amber', dot: 'bg-amber-500' },
  { value: 'red', label: 'Red', dot: 'bg-red-500' },
  { value: 'blue', label: 'Blue', dot: 'bg-blue-500' },
  { value: 'purple', label: 'Purple', dot: 'bg-purple-500' },
  { value: 'gray', label: 'Gray', dot: 'bg-zinc-400' },
]

export interface UserPreferences {
  density: SizeVariant
  shape: ShapeVariant
  sidebarVariant: SidebarStyleVariant
  sidebarPeek: SidebarPeekMode
  timeStyle: TimeStyle
  timeZone: TimeZoneMode
  hourCycle: HourCycleMode
  defaultHome: DefaultHomeRoute
  pinnedProjects: string[]
  logFontSize: LogFontSize
  logWrap: boolean
}

export const DEFAULT_PREFS: UserPreferences = {
  density: 'default',
  shape: 'rounded',
  sidebarVariant: 'sidebar',
  sidebarPeek: 'none',
  timeStyle: 'relative',
  timeZone: 'local',
  hourCycle: 'auto',
  defaultHome: '/',
  pinnedProjects: [],
  logFontSize: 12,
  logWrap: true,
}

const STORAGE_KEY = 'hoplet-prefs'

export function isEnvBadgeColor(v: unknown): v is EnvBadgeColor {
  return typeof v === 'string' && ENV_COLORS.some((c) => c.value === v)
}

function parsePrefs(): UserPreferences {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return DEFAULT_PREFS
    const p = JSON.parse(raw) as Partial<UserPreferences>
    return {
      density: p.density === 'compact' || p.density === 'default' ? p.density : DEFAULT_PREFS.density,
      shape: p.shape === 'rounded' || p.shape === 'sharp' || p.shape === 'pill' ? p.shape : DEFAULT_PREFS.shape,
      sidebarVariant:
        p.sidebarVariant === 'sidebar' || p.sidebarVariant === 'floating' || p.sidebarVariant === 'inset'
          ? p.sidebarVariant
          : DEFAULT_PREFS.sidebarVariant,
      sidebarPeek: p.sidebarPeek === 'hover' || p.sidebarPeek === 'none' ? p.sidebarPeek : DEFAULT_PREFS.sidebarPeek,
      timeStyle: p.timeStyle === 'exact' || p.timeStyle === 'relative' ? p.timeStyle : DEFAULT_PREFS.timeStyle,
      timeZone: p.timeZone === 'utc' || p.timeZone === 'local' ? p.timeZone : DEFAULT_PREFS.timeZone,
      hourCycle:
        p.hourCycle === '12h' || p.hourCycle === '24h' || p.hourCycle === 'auto'
          ? p.hourCycle
          : DEFAULT_PREFS.hourCycle,
      defaultHome:
        p.defaultHome === '/' || p.defaultHome === '/projects' || p.defaultHome === '/databases'
          ? p.defaultHome
          : DEFAULT_PREFS.defaultHome,
      pinnedProjects: Array.isArray(p.pinnedProjects)
        ? p.pinnedProjects.filter((id): id is string => typeof id === 'string')
        : DEFAULT_PREFS.pinnedProjects,
      logFontSize: p.logFontSize === 12 || p.logFontSize === 13 || p.logFontSize === 14 ? p.logFontSize : DEFAULT_PREFS.logFontSize,
      logWrap: typeof p.logWrap === 'boolean' ? p.logWrap : DEFAULT_PREFS.logWrap,
    }
  } catch {
    return DEFAULT_PREFS
  }
}

// Module-level snapshot so non-React helpers (like format.ts) always see live time preferences.
let liveSnapshot: UserPreferences = typeof window !== 'undefined' ? parsePrefs() : DEFAULT_PREFS

export function getTimePreferences(): Pick<UserPreferences, 'timeStyle' | 'timeZone' | 'hourCycle'> {
  return {
    timeStyle: liveSnapshot.timeStyle,
    timeZone: liveSnapshot.timeZone,
    hourCycle: liveSnapshot.hourCycle,
  }
}

export function getDefaultHome(): DefaultHomeRoute {
  return liveSnapshot.defaultHome
}

interface PreferencesContextValue {
  prefs: UserPreferences
  updatePrefs: (patch: Partial<UserPreferences>) => void
  togglePinnedProject: (projectId: string) => void
  isProjectPinned: (projectId: string) => boolean
  resetPrefs: () => void
}

const Context = createContext<PreferencesContextValue | null>(null)

export function PreferencesProvider({ children }: { children: ReactNode }) {
  const [prefs, setPrefs] = useState<UserPreferences>(parsePrefs)

  liveSnapshot = prefs

  const persist = useCallback((next: UserPreferences) => {
    liveSnapshot = next
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next))
    } catch {
      // Ignore private browsing errors.
    }
  }, [])

  const updatePrefs = useCallback(
    (patch: Partial<UserPreferences>) => {
      setPrefs((prev) => {
        const next = { ...prev, ...patch }
        persist(next)
        return next
      })
    },
    [persist],
  )

  const togglePinnedProject = useCallback(
    (projectId: string) => {
      setPrefs((prev) => {
        const exists = prev.pinnedProjects.includes(projectId)
        const pinnedProjects = exists
          ? prev.pinnedProjects.filter((id) => id !== projectId)
          : [...prev.pinnedProjects, projectId]
        const next = { ...prev, pinnedProjects }
        persist(next)
        return next
      })
    },
    [persist],
  )

  const isProjectPinned = useCallback(
    (projectId: string) => prefs.pinnedProjects.includes(projectId),
    [prefs.pinnedProjects],
  )

  const resetPrefs = useCallback(() => {
    setPrefs(DEFAULT_PREFS)
    persist(DEFAULT_PREFS)
  }, [persist])

  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === STORAGE_KEY) {
        const next = parsePrefs()
        liveSnapshot = next
        setPrefs(next)
      }
    }
    window.addEventListener('storage', onStorage)
    return () => window.removeEventListener('storage', onStorage)
  }, [])

  const value = useMemo<PreferencesContextValue>(
    () => ({
      prefs,
      updatePrefs,
      togglePinnedProject,
      isProjectPinned,
      resetPrefs,
    }),
    [prefs, updatePrefs, togglePinnedProject, isProjectPinned, resetPrefs],
  )

  return <Context value={value}>{children}</Context>
}

export function usePreferences(): PreferencesContextValue {
  const ctx = use(Context)
  if (!ctx) throw new Error('usePreferences must be used inside PreferencesProvider')
  return ctx
}

/** Keeps FluidProvider's ShapeContext and SizeContext synced with stored preferences. */
export function FluidPreferencesSync() {
  const { prefs } = usePreferences()
  const { shape, setShape } = useShapeContext()
  const { size, setSize } = useSizeContext()

  useEffect(() => {
    if (shape !== prefs.shape) setShape(prefs.shape)
  }, [prefs.shape, shape, setShape])

  useEffect(() => {
    if (size !== prefs.density) setSize(prefs.density)
  }, [prefs.density, size, setSize])

  return null
}
