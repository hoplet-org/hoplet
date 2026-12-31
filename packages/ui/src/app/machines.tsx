import { Plus, Server } from 'lucide-react'
import { useCallback, useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { Badge } from '../components/badge'
import { Button } from '../components/button'
import { Checkbox } from '../components/checkbox'
import { ConfirmDialog } from '../components/confirm-dialog'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '../components/dialog'
import { Field, FieldDescription, FieldLabel } from '../components/field'
import { Input } from '../components/input'
import { InputCopy } from '../components/input-copy'
import { KeyReveal } from '../components/key-reveal'
import { Switch } from '../components/switch'
import { toast } from '../components/toast'
import { MachineGatewaySection, type MachineGatewayActions } from './machine-gateway'
import { Panel } from './page'
import { EmptyState, Status, type Tone } from './state'

export type MachineRole = 'build' | 'run'

export interface MachineInfo {
  id: string
  name: string
  local: boolean
  lifecycle: 'pending' | 'ready' | 'draining' | 'revoked'
  connectivity: 'offline' | 'connecting' | 'ready' | 'stale'
  roles: MachineRole[]
  agent_version?: string | null
  platform?: string | null
  engine?: string | null
  cpus?: number | null
  memory_bytes?: number | null
  free_disk_bytes?: number | null
  slots?: number | null
  available_slots?: number | null
  last_seen_at?: string | null
}

export interface MachineInvitationInfo {
  machine: MachineInfo
  invitation: string
  expires_at: string
  controller_url: string
}

export interface MachineProjectInfo {
  id: string
  name: string
  slug: string
}

/** What the screen needs from the app around it. Every call rejects with a readable error. */
export interface MachineActions {
  create: (name: string, roles: MachineRole[]) => Promise<MachineInvitationInfo>
  invite: (id: string) => Promise<MachineInvitationInfo>
  drain: (id: string) => Promise<unknown>
  resume: (id: string) => Promise<unknown>
  revoke: (id: string) => Promise<unknown>
  listProjects: (id: string) => Promise<MachineProjectInfo[]>
  grant: (id: string, projectId: string) => Promise<unknown>
  ungrant: (id: string, projectId: string) => Promise<unknown>
  gateway: MachineGatewayActions
}

const ROLE_LABEL: Record<MachineRole, string> = { build: 'Build', run: 'Run' }

const INSTALL =
  'curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-agent.sh | sudo sh'

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

/** Administrative state wins over connectivity: a revoked machine is never "Offline". */
function state(m: MachineInfo): { tone: Tone; label: string; rank: number } {
  if (m.lifecycle === 'revoked') return { tone: 'idle', label: 'Revoked', rank: 5 }
  if (m.lifecycle === 'pending') return { tone: 'idle', label: 'Waiting to join', rank: 2 }
  if (m.connectivity === 'offline') return { tone: 'fail', label: 'Offline', rank: 0 }
  if (m.connectivity === 'stale') return { tone: 'warn', label: 'Not responding', rank: 1 }
  if (m.lifecycle === 'draining') return { tone: 'warn', label: 'Draining', rank: 3 }
  if (m.connectivity === 'connecting') return { tone: 'busy', label: 'Connecting', rank: 2 }
  return { tone: 'ok', label: 'Ready', rank: 4 }
}

/** Machine inventory and access, shared by the dashboard and Hoplet Desktop. */
export function MachinesSettings({
  machines,
  projects,
  canManage,
  remoteRuntimes,
  actions,
  onChanged,
  timeAgo,
  formatBytes,
}: {
  machines: MachineInfo[]
  projects: MachineProjectInfo[]
  /** Owners only. Everyone else reads. */
  canManage: boolean
  /** The server has the `remote_runtimes` capability, so machines can also run services. */
  remoteRuntimes: boolean
  actions: MachineActions
  /** Refetch the inventory. */
  onChanged: () => void
  timeAgo: (iso: string) => string
  formatBytes: (n: number) => string
}) {
  const [adding, setAdding] = useState(false)
  const [openId, setOpenId] = useState<string | null>(null)
  const [invitation, setInvitation] = useState<MachineInvitationInfo | null>(null)

  // Keep showing the machine while its dialog closes.
  const opened = machines.find((m) => m.id === openId) ?? null
  const [shown, setShown] = useState(opened)
  if (opened && opened !== shown) setShown(opened)

  const sorted = [...machines].sort((a, b) => state(a).rank - state(b).rank || a.name.localeCompare(b.name))
  const addButton = canManage ? (
    <Button leadingIcon={Plus} size="sm" onClick={() => setAdding(true)}>
      Add machine
    </Button>
  ) : undefined

  return (
    <>
      {sorted.length === 0 ? (
        <EmptyState icon={Server} title="No machines" bordered action={addButton}>
          {canManage
            ? `Add a Linux server with Docker to ${remoteRuntimes ? 'build or run services' : 'run builds'} on it.`
            : 'An owner can add one.'}
        </EmptyState>
      ) : (
        <Panel
          flush
          title={<span className="tabular-nums">Machines ({sorted.length})</span>}
          actions={addButton}
        >
          <ul className="divide-y divide-border/80">
            {sorted.map((m) => {
              const s = state(m)
              const facts = [
                m.platform,
                m.roles.includes('build') && m.slots != null ? `${m.available_slots ?? 0} of ${m.slots} build slots free` : null,
                m.free_disk_bytes != null ? `${formatBytes(m.free_disk_bytes)} disk free` : null,
                !m.local && m.lifecycle !== 'pending'
                  ? m.last_seen_at
                    ? `seen ${timeAgo(m.last_seen_at)}`
                    : 'never seen'
                  : null,
              ].filter(Boolean)
              return (
                <li key={m.id} className="flex items-center justify-between gap-3 px-4 py-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-body font-medium text-foreground" title={m.name}>
                        {m.name}
                      </span>
                      <Status tone={s.tone} size="compact">
                        {s.label}
                      </Status>
                      {m.local ? (
                        <Badge variant="solid" color="gray" size="compact">
                          Controller
                        </Badge>
                      ) : (
                        m.roles.map((role) => (
                          <Badge key={role} variant="solid" color="gray" size="compact">
                            {ROLE_LABEL[role]}
                          </Badge>
                        ))
                      )}
                    </div>
                    {facts.length ? (
                      <p className="mt-0.5 truncate text-caption text-muted-foreground tabular-nums">
                        {facts.join(' · ')}
                      </p>
                    ) : null}
                  </div>
                  <Button
                    variant="tertiary"
                    size="sm"
                    aria-label={`Details for ${m.name}`}
                    onClick={() => setOpenId(m.id)}
                  >
                    Details
                  </Button>
                </li>
              )
            })}
          </ul>
        </Panel>
      )}

      {canManage && adding ? (
        <AddDialog
          remoteRuntimes={remoteRuntimes}
          onClose={() => setAdding(false)}
          onAdd={async (name, roles) => {
            const result = await actions.create(name, roles)
            setAdding(false)
            setInvitation(result)
            onChanged()
          }}
        />
      ) : null}

      {shown ? (
        <MachineDialog
          key={shown.id}
          open={opened !== null}
          machine={shown}
          projects={projects}
          canManage={canManage}
          remoteRuntimes={remoteRuntimes}
          actions={actions}
          onClose={() => setOpenId(null)}
          onChanged={onChanged}
          onInvited={(result) => {
            setOpenId(null)
            setInvitation(result)
            onChanged()
          }}
          timeAgo={timeAgo}
          formatBytes={formatBytes}
        />
      ) : null}

      {canManage && invitation ? <InvitationDialog shown={invitation} onDone={() => setInvitation(null)} /> : null}
    </>
  )
}

function AddDialog({
  remoteRuntimes,
  onAdd,
  onClose,
}: {
  remoteRuntimes: boolean
  onAdd: (name: string, roles: MachineRole[]) => Promise<void>
  onClose: () => void
}) {
  const [name, setName] = useState('')
  const [build, setBuild] = useState(true)
  const [serve, setServe] = useState(false)
  const id = useId()
  const roles: MachineRole[] = [
    ...(build ? (['build'] as const) : []),
    ...(serve && remoteRuntimes ? (['run'] as const) : []),
  ]
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (pending || !name.trim() || !roles.length) return
    setPending(true)
    setError(null)
    try {
      await onAdd(name.trim(), roles)
    } catch (err) {
      setError(message(err))
      setPending(false)
    }
  }

  return (
    <Dialog open onOpenChange={(open) => (open || pending ? undefined : onClose())}>
      <DialogContent>
        <form onSubmit={(e) => void submit(e)} className="contents">
          <DialogHeader>
            <DialogTitle>Add machine</DialogTitle>
          </DialogHeader>
          <Field>
            <FieldLabel htmlFor="machine-name">Name</FieldLabel>
            <Input
              id="machine-name"
              required
              autoFocus
              maxLength={64}
              pattern="[A-Za-z0-9][A-Za-z0-9_.\-]*"
              autoComplete="off"
              spellCheck={false}
              placeholder="builder-1"
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
            <FieldDescription>Letters, digits, - _ and . Used in hoplet.toml.</FieldDescription>
          </Field>
          {remoteRuntimes ? (
            <fieldset className="flex flex-col gap-2">
              <legend className="mb-2 text-body font-medium text-foreground">Roles</legend>
              <label htmlFor={`${id}-build`} className="flex items-center gap-2 text-body text-foreground">
                <Checkbox id={`${id}-build`} checked={build} onCheckedChange={setBuild} />
                Build images
              </label>
              <label htmlFor={`${id}-run`} className="flex items-center gap-2 text-body text-foreground">
                <Checkbox id={`${id}-run`} checked={serve} onCheckedChange={setServe} />
                Run services
              </label>
              {roles.length === 0 ? <p className="text-caption text-muted-foreground">Choose at least one.</p> : null}
            </fieldset>
          ) : null}
          {error ? (
            <p role="alert" className="text-body break-words text-fail-text">
              {error}
            </p>
          ) : null}
          <DialogFooter>
            <Button type="button" variant="tertiary" disabled={pending} onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" loading={pending} disabled={pending || !name.trim() || roles.length === 0}>
              Add machine
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function InvitationDialog({ shown, onDone }: { shown: MachineInvitationInfo; onDone: () => void }) {
  const runs = shown.machine.roles.includes('run')
  const id = useId()
  const [gateway, setGateway] = useState('')
  const [peer, setPeer] = useState('')
  const ready = !runs || (/^(?:[0-9.]+|\[[0-9a-fA-F:]+\]):\d{1,5}$/.test(gateway) && /^[0-9a-fA-F.:]+$/.test(peer))
  const runtime = runs ? ` --runtime --gateway '${gateway}' --edge-peer '${peer}'` : ''
  return (
    <Dialog open dismissible={false}>
      <DialogContent size="lg" showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>Connect {shown.machine.name}</DialogTitle>
          <DialogDescription>
            The invitation is shown once, works once and expires {new Date(shown.expires_at).toLocaleString()}.
          </DialogDescription>
        </DialogHeader>
        <div className="flex max-h-[60vh] min-w-0 flex-col gap-3 overflow-y-auto">
          <InputCopy label="1. Install the agent on the machine" value={INSTALL} />
          {runs ? (
            <>
              <Field>
                <FieldLabel htmlFor={`${id}-gateway`}>Private gateway address and port</FieldLabel>
                <Input id={`${id}-gateway`} value={gateway} placeholder="100.64.12.7:8444" spellCheck={false}
                  onChange={(event) => setGateway(event.target.value.trim())} />
              </Field>
              <Field>
                <FieldLabel htmlFor={`${id}-peer`}>Controller IP as seen by this machine</FieldLabel>
                <Input id={`${id}-peer`} value={peer} placeholder="100.64.0.2" spellCheck={false}
                  onChange={(event) => setPeer(event.target.value.trim())} />
              </Field>
            </>
          ) : null}
          {ready ? (
            <InputCopy
              label="2. Join, then paste the invitation when asked"
              value={`sudo hoplet-agent join --controller '${shown.controller_url.replaceAll("'", "'\\''")}'${runtime}`}
            />
          ) : (
            <p className="text-caption text-muted-foreground">Enter both addresses to generate the join command.</p>
          )}
          <KeyReveal key={shown.machine.id} label="Invitation" value={shown.invitation} defaultRevealed wrap />
          <InputCopy label="3. Start the agent" value={`${INSTALL} -s -- --start`} />
          {runs ? (
            <p className="text-caption text-muted-foreground">
              Then open the machine’s details to check and approve its gateway. No traffic reaches it before that.
            </p>
          ) : null}
        </div>
        <DialogFooter>
          <Button type="button" onClick={onDone}>
            Done
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function MachineDialog({
  open,
  machine,
  projects,
  canManage,
  remoteRuntimes,
  actions,
  onClose,
  onChanged,
  onInvited,
  timeAgo,
  formatBytes,
}: {
  open: boolean
  machine: MachineInfo
  projects: MachineProjectInfo[]
  canManage: boolean
  remoteRuntimes: boolean
  actions: MachineActions
  onClose: () => void
  onChanged: () => void
  onInvited: (result: MachineInvitationInfo) => void
  timeAgo: (iso: string) => string
  formatBytes: (n: number) => string
}) {
  const [busy, setBusy] = useState<'invite' | 'resume' | null>(null)
  const [confirming, setConfirming] = useState<'drain' | 'revoke' | null>(null)
  const revoked = machine.lifecycle === 'revoked'
  const remote = !machine.local
  const s = state(machine)
  const builds = machine.roles.includes('build')
  const runs = machine.roles.includes('run')

  async function run(kind: 'invite' | 'resume') {
    setBusy(kind)
    try {
      if (kind === 'invite') onInvited(await actions.invite(machine.id))
      else {
        await actions.resume(machine.id)
        toast.success(`${machine.name} accepts new work`)
        onChanged()
      }
    } catch (e) {
      toast.error(message(e))
    } finally {
      setBusy(null)
    }
  }

  const facts: [string, ReactNode][] = []
  if (remote) facts.push(['Roles', machine.roles.map((role) => ROLE_LABEL[role]).join(', ')])
  if (machine.platform) facts.push(['Platform', machine.platform])
  if (machine.engine) facts.push(['Engine', machine.engine])
  if (machine.agent_version) facts.push(['Agent', machine.agent_version])
  if (machine.cpus != null) facts.push(['CPUs', machine.cpus])
  if (machine.memory_bytes != null) facts.push(['Memory', formatBytes(machine.memory_bytes)])
  if (machine.free_disk_bytes != null) facts.push(['Disk free', formatBytes(machine.free_disk_bytes)])
  if (builds && machine.slots != null) facts.push(['Build slots', `${machine.available_slots ?? 0} of ${machine.slots} free`])
  if (remote && machine.last_seen_at) facts.push(['Last seen', timeAgo(machine.last_seen_at)])

  return (
    <>
      <Dialog open={open} onOpenChange={(next) => (next ? undefined : onClose())}>
        <DialogContent size="lg">
          <DialogHeader>
            <DialogTitle className="break-all">{machine.name}</DialogTitle>
            <DialogDescription>{machine.local ? 'The server Hoplet runs on.' : s.label}</DialogDescription>
          </DialogHeader>
          <div className="flex max-h-[60vh] min-w-0 flex-col gap-4 overflow-y-auto">
            {facts.length ? (
              <dl className="divide-y divide-border/80 text-body">
                {facts.map(([label, value]) => (
                  <div key={label} className="flex justify-between gap-6 py-1.5">
                    <dt className="shrink-0 text-muted-foreground">{label}</dt>
                    <dd className="min-w-0 text-right break-words text-foreground tabular-nums">{value}</dd>
                  </div>
                ))}
              </dl>
            ) : null}
            {remote && runs && remoteRuntimes && !revoked ? (
              <MachineGatewaySection
                machineId={machine.id}
                machineName={machine.name}
                canManage={canManage}
                actions={actions.gateway}
              />
            ) : null}
            {remote ? (
              <ProjectAccess
                machine={machine}
                projects={projects}
                canManage={canManage}
                actions={actions}
              />
            ) : null}
            {canManage && remote && !revoked ? (
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-fail/30 bg-fail/[0.03] p-3">
                <p className="min-w-0 flex-1 text-caption text-muted-foreground">
                  Revoking is permanent. This identity can never reconnect.
                </p>
                <Button variant="tertiary" size="sm" onClick={() => setConfirming('revoke')}>
                  Revoke
                </Button>
              </div>
            ) : null}
          </div>
          {canManage && remote && !revoked ? (
            <DialogFooter>
              <Button
                variant="tertiary"
                loading={busy === 'invite'}
                disabled={busy !== null}
                onClick={() => void run('invite')}
              >
                New invitation
              </Button>
              {machine.lifecycle === 'ready' ? (
                <Button variant="secondary" onClick={() => setConfirming('drain')}>
                  Drain
                </Button>
              ) : null}
              {machine.lifecycle === 'draining' ? (
                <Button loading={busy === 'resume'} disabled={busy !== null} onClick={() => void run('resume')}>
                  Resume
                </Button>
              ) : null}
            </DialogFooter>
          ) : null}
        </DialogContent>
      </Dialog>
      <ConfirmDialog
        open={confirming === 'drain'}
        onOpenChange={(next) => (next ? undefined : setConfirming(null))}
        tone="warning"
        title="Drain machine?"
        description="No new work is placed here until you resume it. Running work is left alone."
        target={machine.name}
        confirmLabel="Drain"
        onConfirm={async () => {
          await actions.drain(machine.id)
          toast.success(`${machine.name} is draining`)
          onChanged()
        }}
      />
      <ConfirmDialog
        open={confirming === 'revoke'}
        onOpenChange={(next) => (next ? undefined : setConfirming(null))}
        title="Revoke machine?"
        description={`Its agent is disconnected and its certificate rejected. Containers already on it keep running${
          runs ? ', but the edge stops sending them traffic' : ''
        }.`}
        target={machine.name}
        confirmLabel="Revoke"
        onConfirm={async () => {
          await actions.revoke(machine.id)
          toast.success(`Revoked ${machine.name}`)
          onChanged()
        }}
      />
    </>
  )
}

/** Which projects may place work here. Switches apply immediately; removing access confirms first. */
function ProjectAccess({
  machine,
  projects,
  canManage,
  actions,
}: {
  machine: MachineInfo
  projects: MachineProjectInfo[]
  canManage: boolean
  actions: MachineActions
}) {
  const [granted, setGranted] = useState<Set<string> | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState<string | null>(null)
  const [removing, setRemoving] = useState<MachineProjectInfo | null>(null)
  const latest = useRef(actions)
  useEffect(() => {
    latest.current = actions
  })

  const load = useCallback(async () => {
    setError(null)
    try {
      const list = await latest.current.listProjects(machine.id)
      setGranted(new Set(list.map((p) => p.id)))
    } catch (e) {
      setError(message(e))
    }
  }, [machine.id])
  useEffect(() => {
    void load()
  }, [load])

  const revoked = machine.lifecycle === 'revoked'

  async function grant(project: MachineProjectInfo) {
    setBusy(project.id)
    try {
      await actions.grant(machine.id, project.id)
      await load()
    } catch (e) {
      toast.error(message(e))
    } finally {
      setBusy(null)
    }
  }

  // A revoked machine takes no new grants, so only what it still has is listed.
  const listed = revoked ? projects.filter((p) => granted?.has(p.id)) : projects

  return (
    <section aria-label="Project access">
      <h3 className="mb-1 text-body font-medium text-foreground tabular-nums">
        Project access{granted ? ` (${granted.size})` : ''}
      </h3>
      {error ? (
        <div className="flex items-center justify-between gap-3">
          <p role="alert" className="min-w-0 text-body break-words text-fail-text">
            {error}
          </p>
          <Button variant="tertiary" size="sm" onClick={() => void load()}>
            Retry
          </Button>
        </div>
      ) : !granted ? (
        <p className="text-caption text-muted-foreground">Loading…</p>
      ) : listed.length === 0 ? (
        <p className="text-caption text-muted-foreground">No projects</p>
      ) : (
        <ul className="divide-y divide-border/80">
          {listed.map((p) => (
            <li key={p.id} className="flex items-center justify-between gap-3 py-1.5">
              <span className="min-w-0 truncate text-body text-foreground" title={p.name}>
                {p.name}
              </span>
              {canManage ? (
                <Switch
                  aria-label={`Allow ${p.name}`}
                  checked={granted.has(p.id)}
                  disabled={busy !== null}
                  onToggle={() => (granted.has(p.id) ? setRemoving(p) : void grant(p))}
                />
              ) : (
                <span className="text-caption text-muted-foreground">
                  {granted.has(p.id) ? 'Allowed' : 'Not allowed'}
                </span>
              )}
            </li>
          ))}
        </ul>
      )}
      <ConfirmDialog
        open={removing !== null}
        onOpenChange={(next) => (next ? undefined : setRemoving(null))}
        title="Remove project access?"
        description={
          machine.roles.includes('build')
            ? 'The project’s unfinished builds on this machine are canceled.'
            : 'The project can no longer place services on this machine.'
        }
        target={removing?.name}
        confirmLabel="Remove access"
        onConfirm={async () => {
          if (!removing) return
          await actions.ungrant(machine.id, removing.id)
          await load()
        }}
      />
    </section>
  )
}
