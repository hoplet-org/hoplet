import { Format, cancel, checkPermissions, requestPermissions, scan } from '@tauri-apps/plugin-barcode-scanner'

export class CameraDenied extends Error {
  constructor() {
    super('Camera access is off')
  }
}

export async function scanQr(onCameraReady: () => void): Promise<string> {
  let permission = await checkPermissions()
  if (permission !== 'granted') permission = await requestPermissions()
  if (permission !== 'granted') throw new CameraDenied()
  onCameraReady()
  const result = await scan({ windowed: true, formats: [Format.QRCode] })
  return result.content
}

export function cancelScan() {
  void cancel().catch(() => {})
}
