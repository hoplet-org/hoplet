import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { Button } from '../components/button'
import { Checkbox } from '../components/checkbox'
import { ConfirmDialog } from '../components/confirm-dialog'
import { InputCopy } from '../components/input-copy'
import { toast } from '../components/toast'
import { Status, type Tone } from './state'

export interface MachineGatewayEndpoint {
  address: string
  certificate_sha256: string
}

export interface MachineGatewayInfo {
  status: 'unreported' | 'pending' | 'approved' | 'changed'
  advertised?: MachineGatewayEndpoint | null
  approved?: MachineGatewayEndpoint | null
}

export interface MachineGatewayActions {
  get: (id: string) => Promise<MachineGatewayInfo>
  approve: (id: string, endpoint: MachineGatewayEndpoint) => Promise<unknown>
  withdraw: (id: string) => Promise<unknown>
}

const STATUS: Record<MachineGatewayInfo['status'], { tone: Tone; label: string }> = {
  unreported: { tone: 'idle', label: 'Not reported' },
  pending: { tone: 'warn', label: 'Needs approval' },
  approved: { tone: 'ok', label: 'Approved' },
  changed: { tone: 'fail', label: 'Changed since approval' },
}

/** Run these on the machine. They read what the agent itself holds, not what it told the controller. */
const ADDRESS_COMMAND = `sudo grep -o '"listen"[^,}]*' /etc/hoplet-agent/agent.json`
const FINGERPRINT_COMMAND =
  'sudo jq -r .certificate_pem /var/lib/hoplet-agent/runtime/gateway.json | openssl x509 -noout -fingerprint -sha256'

/** The way `openssl x509 -fingerprint` prints it, so the two can be compared as they are. */
function fingerprint(hex: string): string {
  return (hex.toUpperCase().match(/.{1,2}/g) ?? []).join(':')
}

function Endpoint({ label, endpoint }: { label: string; endpoint: MachineGatewayEndpoint }) {
  return (
    <dl aria-label={label} className="min-w-0 space-y-1 text-caption">
      <dt className="text-muted-foreground">{label} address</dt>
      <dd className="font-mono break-all text-foreground tabular-nums">{endpoint.address}</dd>
      <dt className="text-muted-foreground">{label} certificate SHA-256</dt>
      <dd className="font-mono break-all text-foreground">{fingerprint(endpoint.certificate_sha256)}</dd>
    </dl>
  )
}

/** The address and certificate the controller's edge may send this machine's traffic to. */
export function MachineGatewaySection({
  machineId,
  machineName,
  canManage,
  actions,
}: {
  machineId: string
  machineName: string
  /** Owners only. Everyone else reads. */
  canManage: boolean
  actions: MachineGatewayActions
}) {
  const [gateway, setGateway] = useState<MachineGatewayInfo | null>(null)
  const [error, setError] = useState<string | null>(null)
  // What the operator is looking at. A later advertisement never replaces it.
  const [reviewing, setReviewing] = useState<MachineGatewayEndpoint | null>(null)
  const [verified, setVerified] = useState(false)
  const [withdrawing, setWithdrawing] = useState(false)
  const verifiedId = useId()
  const latest = useRef(actions)
  useEffect(() => {
    latest.current = actions
  })

  const requestId = useRef(0)
  const load = useCallback(async () => {
    const id = ++requestId.current
    try {
      const result = await latest.current.get(machineId)
      if (id !== requestId.current) return
      setGateway(result)
      setError(null)
    } catch (e) {
      if (id !== requestId.current) return
      setError(e instanceof Error ? e.message : String(e))
    }
  }, [machineId])
  useEffect(() => {
    void load()
    const timer = setInterval(() => void load(), 5_000)
    return () => clearInterval(timer)
  }, [load])

  const advertised = gateway?.advertised
  const stillCurrent = Boolean(
    !error && reviewing && advertised &&
      reviewing.address === advertised.address &&
      reviewing.certificate_sha256 === advertised.certificate_sha256,
  )
  const approved = gateway?.approved
  const status = gateway ? STATUS[gateway.status] : null
  const reviewable = gateway?.status === 'pending' || gateway?.status === 'changed'

  return (
    <section aria-label="Gateway" className="flex min-w-0 flex-col gap-2">
      <div className="flex items-center justify-between gap-3">
        <h3 className="text-body font-medium text-foreground">Gateway</h3>
        {status && !error ? (
          <Status tone={status.tone} size="compact">
            {status.label}
          </Status>
        ) : null}
      </div>

      {error ? (
        <div className="flex items-center justify-between gap-3">
          <p role="alert" className="min-w-0 text-body break-words text-fail-text">
            {error}
          </p>
          <Button variant="tertiary" size="sm" onClick={() => void load()}>
            Retry
          </Button>
        </div>
      ) : !gateway ? (
        <p className="text-caption text-muted-foreground">Loading…</p>
      ) : gateway.status === 'unreported' ? (
        <p className="text-caption text-muted-foreground">
          Add the runtime block to agent.json on the machine, then restart hoplet-agent.
        </p>
      ) : (
        <>
          {gateway.status === 'changed' && approved ? <Endpoint label="Approved" endpoint={approved} /> : null}
          {advertised ? (
            <Endpoint label={gateway.status === 'approved' ? 'Approved' : 'Advertised'} endpoint={advertised} />
          ) : null}
          {canManage ? (
            <div className="flex flex-wrap justify-end gap-2">
              {approved ? (
                <Button variant="tertiary" size="sm" onClick={() => setWithdrawing(true)}>
                  Withdraw approval
                </Button>
              ) : null}
              {reviewable && advertised ? (
                <Button
                  size="sm"
                  onClick={() => {
                    setVerified(false)
                    setReviewing(advertised)
                  }}
                >
                  Review and approve
                </Button>
              ) : null}
            </div>
          ) : null}
        </>
      )}

      <ConfirmDialog
        open={reviewing !== null}
        onOpenChange={(next) => (next ? undefined : setReviewing(null))}
        tone="warning"
        title="Approve gateway?"
        description={`Traffic for services on ${machineName} is sent to this address and certificate. Compare both with what the machine itself reports.`}
        confirmLabel="Approve"
        confirmDisabled={!verified || !stillCurrent}
        onConfirm={async () => {
          if (!reviewing || !verified || !stillCurrent) throw new Error("Review the current gateway before approving.")
          try {
            await actions.approve(machineId, reviewing)
          } finally {
            void load()
          }
          toast.success(`Approved the gateway on ${machineName}`)
        }}
      >
        {reviewing ? (
          <div className="flex max-h-[45vh] min-w-0 flex-col gap-3 overflow-y-auto">
            <Endpoint label="Advertised" endpoint={reviewing} />
            {!stillCurrent ? (
              <p role="alert">The gateway changed or could not be verified. Close this dialog and review it again.</p>
            ) : null}
            <InputCopy label="Address, on the machine" value={ADDRESS_COMMAND} />
            <InputCopy label="Fingerprint, on the machine" value={FINGERPRINT_COMMAND} />
            <label htmlFor={verifiedId} className="flex items-start gap-2 text-body text-foreground">
              <Checkbox id={verifiedId} checked={verified} onCheckedChange={setVerified} className="mt-0.5" />
              <span>I checked the address and fingerprint on the machine and both match.</span>
            </label>
          </div>
        ) : null}
      </ConfirmDialog>
      <ConfirmDialog
        open={withdrawing}
        onOpenChange={(next) => (next ? undefined : setWithdrawing(false))}
        title="Withdraw gateway approval?"
        description="The edge stops sending traffic to this machine until a gateway is approved again. Its containers keep running."
        target={machineName}
        confirmLabel="Withdraw"
        onConfirm={async () => {
          await actions.withdraw(machineId)
          await load()
          toast.success(`Withdrew the gateway on ${machineName}`)
        }}
      />
    </section>
  )
}
