/** JSON payload a phone reads from the pairing QR. Stable contract; bump `v` to change it. */
export function pairingQrPayload(url: string, code: string): string {
  return JSON.stringify({ v: 1, url, code })
}
