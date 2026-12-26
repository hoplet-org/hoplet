import { useEffect, useState } from 'react'
import QRCode from 'qrcode'
import { pairingQrPayload } from '@/lib/pairing-qr'

export function PairingQr({ url, code }: { url: string; code: string }) {
  const [src, setSrc] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false
    QRCode.toDataURL(pairingQrPayload(url, code), { margin: 4, width: 176, errorCorrectionLevel: 'M' })
      .then((dataUrl) => {
        if (!cancelled) setSrc(dataUrl)
      })
      .catch(() => {
        if (!cancelled) setSrc(null)
      })
    return () => {
      cancelled = true
    }
  }, [url, code])

  return (
    <div className="flex size-[176px] shrink-0 items-center justify-center rounded-lg border border-border bg-white p-1.5">
      {src ? (
        <img src={src} alt="Pairing QR code" width={164} height={164} className="size-[164px]" />
      ) : (
        <span className="text-caption text-muted-foreground">QR unavailable</span>
      )}
    </div>
  )
}
