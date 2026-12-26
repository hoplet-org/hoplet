import { ScanLine, ShieldAlert } from 'lucide-react'
import { openAppSettings } from '@tauri-apps/plugin-barcode-scanner'
import { useEffect, useRef, useState, type FormEvent } from 'react'
import { createPortal } from 'react-dom'
import { Button } from '@hoplet/ui/button'
import { CodeSlots } from '@hoplet/ui/code-slots'
import { Field, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { Screen } from '../components/Screen'
import { errorText, ipc, type Server } from '../lib/ipc'
import { CODE_LENGTH, cleanCode, httpsUrl, parsePairingQr } from '../lib/pairing'
import { CameraDenied, cancelScan, scanQr } from '../lib/scanner'

const defaultDeviceName = () =>
  /android/i.test(navigator.userAgent) ? 'Android phone' : /ipad/i.test(navigator.userAgent) ? 'iPad' : 'iPhone'

export function PairView({
  initialUrl = '',
  replaceId,
  onBack,
  onPaired,
}: {
  initialUrl?: string
  replaceId?: string
  onBack: () => void
  /** `stillHere` is false once the person has left this screen. */
  onPaired: (server: Server, stillHere: () => boolean) => Promise<void>
}) {
  const [url, setUrl] = useState(initialUrl)
  const [code, setCode] = useState('')
  const [name, setName] = useState('')
  const [deviceName, setDeviceName] = useState(defaultDeviceName)
  /** Set while an untrusted certificate waits to be confirmed. */
  const [fingerprint, setFingerprint] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [scanning, setScanning] = useState(false)
  const [denied, setDenied] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const alive = useRef(true)
  const scanningRef = useRef(false)

  useEffect(() => {
    alive.current = true
    return () => {
      alive.current = false
      if (scanningRef.current) cancelScan()
      document.documentElement.classList.remove('scanning')
    }
  }, [])

  function endScan() {
    scanningRef.current = false
    document.documentElement.classList.remove('scanning')
    if (alive.current) setScanning(false)
  }

  async function startScan() {
    setError(null)
    setDenied(false)
    scanningRef.current = true
    try {
      const content = await scanQr(() => {
        if (!alive.current || !scanningRef.current) return
        document.documentElement.classList.add('scanning')
        setScanning(true)
      })
      if (!alive.current || !scanningRef.current) return
      const result = parsePairingQr(content)
      if (!result) {
        setError('Not a Hoplet pairing code')
        return
      }
      setCode(result.code)
      if (result.url) setUrl(result.url)
      setFingerprint(null)
    } catch (cause) {
      // Cancelling rejects too; only report a scan that failed on its own.
      if (!alive.current || !scanningRef.current) return
      if (cause instanceof CameraDenied) setDenied(true)
      else setError(errorText(cause))
    } finally {
      endScan()
    }
  }

  function stopScan() {
    cancelScan()
    endScan()
  }

  const address = httpsUrl(url)
  const ready = Boolean(address) && code.length === CODE_LENGTH && deviceName.trim().length > 0

  async function pair(pin: string | null) {
    if (!address) return
    const server = await ipc.pair({
      url: address,
      code,
      name: name.trim() || new URL(address).hostname,
      deviceName: deviceName.trim(),
      pin,
      replaceId,
    })
    await onPaired(server, () => alive.current)
  }

  async function submit(event: FormEvent) {
    event.preventDefault()
    if (!ready || !address || busy) return
    setBusy(true)
    setError(null)
    try {
      if (fingerprint) {
        await pair(fingerprint)
      } else {
        const untrusted = await ipc.probe(address)
        if (!alive.current) return
        if (untrusted) setFingerprint(untrusted)
        else await pair(null)
      }
    } catch (cause) {
      if (!alive.current) return
      // Probe again next time: the certificate may be why it failed.
      setFingerprint(null)
      setError(errorText(cause))
    } finally {
      if (alive.current) setBusy(false)
    }
  }

  return (
    <>
      <Screen title="Pair server" onBack={onBack}>
        <p className="text-body text-muted-foreground">In the dashboard, open Account → Paired devices → Pair device.</p>
        <Button
          type="button"
          variant="secondary"
          className="h-12 w-full"
          leadingIcon={ScanLine}
          disabled={busy || scanning}
          onClick={() => void startScan()}
        >
          Scan QR code
        </Button>

        {denied ? (
          <div role="alert" className="flex items-center justify-between gap-3 rounded-xl bg-card px-4 py-3">
            <span className="min-w-0">Camera access is off</span>
            <Button variant="secondary" className="h-11 shrink-0" onClick={() => void openAppSettings()}>
              Open settings
            </Button>
          </div>
        ) : null}

        <form onSubmit={submit} className="flex flex-col gap-4" noValidate>
          <Field>
            <FieldLabel htmlFor="pair-url">Server address</FieldLabel>
            <Input
              id="pair-url"
              type="url"
              inputMode="url"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              placeholder="https://hoplet.example.com"
              value={url}
              disabled={busy}
              aria-invalid={Boolean(url.trim()) && !address}
              onChange={(e) => {
                setUrl(e.target.value)
                setFingerprint(null)
              }}
              className="h-11 font-mono"
            />
            {url.trim() && !address ? <p className="text-caption text-fail-text">Use an HTTPS address without a path</p> : null}
          </Field>

          <Field>
            <FieldLabel htmlFor="pair-code">Pairing code</FieldLabel>
            <CodeSlots
              id="pair-code"
              length={CODE_LENGTH}
              groupSize={4}
              mode="alphanumeric"
              value={code}
              disabled={busy}
              onChange={(value) => setCode(cleanCode(value))}
            />
          </Field>

          <Field>
            <FieldLabel htmlFor="pair-name">Server name</FieldLabel>
            <Input
              id="pair-name"
              placeholder={address ? new URL(address).hostname : 'Optional'}
              value={name}
              disabled={busy}
              onChange={(e) => setName(e.target.value)}
              className="h-11"
            />
          </Field>

          <Field>
            <FieldLabel htmlFor="pair-device">This device</FieldLabel>
            <Input
              id="pair-device"
              value={deviceName}
              disabled={busy}
              onChange={(e) => setDeviceName(e.target.value)}
              className="h-11"
            />
          </Field>

          {fingerprint ? (
            <section aria-live="polite" className="rounded-xl border border-warn/40 bg-warn/10 p-4">
              <h2 className="flex items-center gap-2 text-subtitle font-medium">
                <ShieldAlert className="size-4 shrink-0 text-warn-text" aria-hidden />
                Untrusted certificate
              </h2>
              <p className="mt-1 text-caption text-muted-foreground">
                Continue only if this matches the fingerprint shown by your server.
              </p>
              <p className="mt-3 select-text break-all font-mono text-caption">{fingerprint}</p>
            </section>
          ) : null}

          {error ? (
            <p role="alert" className="break-words text-fail-text">
              {error}
            </p>
          ) : null}

          <Button type="submit" className="h-12 w-full" loading={busy} disabled={!ready}>
            {fingerprint ? 'Fingerprint matches, pair' : 'Pair'}
          </Button>
        </form>
      </Screen>

      {scanning
        ? createPortal(
            <div className="fixed inset-0 z-50 flex flex-col items-center justify-between px-6 pt-[calc(var(--safe-top)+1.5rem)] pb-[calc(var(--safe-bottom)+1.5rem)]">
              <p className="rounded-full bg-black/70 px-4 py-2 text-white">Point at the pairing QR code</p>
              <div className="aspect-square w-full max-w-72 rounded-3xl border-2 border-white shadow-[0_0_0_100vmax_rgb(0_0_0/0.5)]" />
              <Button variant="secondary" className="relative h-12 w-full max-w-72 bg-background" onClick={stopScan}>
                Cancel
              </Button>
            </div>,
            document.body,
          )
        : null}
    </>
  )
}
