import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import test from 'node:test'
import { fileURLToPath } from 'node:url'
import { terminalTheme } from '../../../packages/ui/src/lib/terminal-theme.ts'

test('dashboard components use the shared type scale', () => {
  const root = fileURLToPath(new URL('../../../', import.meta.url))
  const violations = []
  for (const dir of ['apps/web/src', 'apps/desktop/src', 'packages/ui/src']) {
    for (const path of readdirSync(join(root, dir), { recursive: true })) {
      if (!path.endsWith('.tsx')) continue
      const source = readFileSync(join(root, dir, path), 'utf8')
      if (/\btext-\[[\d.]+(?:px|rem)\]/.test(source)) violations.push(join(dir, path))
    }
  }
  assert.deepEqual(violations, [])
})

function luminance(hex) {
  const linear = hex.slice(1).match(/../g).map(channel => {
    const c = parseInt(channel, 16) / 255
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
}

for (const dark of [true, false]) {
  test(`ANSI foregrounds meet 4.5:1 on the ${dark ? 'dark' : 'light'} terminal`, () => {
    const theme = terminalTheme(dark)
    const bg = luminance(theme.background) + 0.05
    for (const [key, color] of Object.entries(theme)) {
      if (['background', 'selectionBackground', 'cursorAccent'].includes(key)) continue
      const fg = luminance(color) + 0.05
      assert.ok(Math.max(fg / bg, bg / fg) >= 4.5, key)
    }
  })
}
