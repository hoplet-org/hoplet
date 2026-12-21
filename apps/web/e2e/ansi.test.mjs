import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import { parseAnsiLine, stripAnsi } from '../src/lib/ansi.ts'

describe('parseAnsiLine / stripAnsi', () => {
  it('takes the fast path for plain text without escape sequences', () => {
    const res = parseAnsiLine('Listening on 0.0.0.0:8080')
    assert.equal(res.plain, 'Listening on 0.0.0.0:8080')
    assert.deepEqual(res.spans, [])
  })

  it('parses standard SGR colors, bold, dim, and reset while preserving plain text', () => {
    const raw = '\x1b[31;1mERROR\x1b[0m: build \x1b[2mfailed\x1b[22m in \x1b[92m2s\x1b[0m'
    const res = parseAnsiLine(raw)
    assert.equal(res.plain, 'ERROR: build failed in 2s')
    assert.equal(stripAnsi(raw), 'ERROR: build failed in 2s')
    assert.equal(res.spans.length, 5)
    assert.deepEqual(res.spans[0], { text: 'ERROR', fgIdx: 1, bold: true })
    assert.deepEqual(res.spans[1], { text: ': build ' })
    assert.deepEqual(res.spans[2], { text: 'failed', dim: true })
    assert.deepEqual(res.spans[3], { text: ' in ' })
    assert.deepEqual(res.spans[4], { text: '2s', fgIdx: 10 })
  })

  it('supports 256-color and 24-bit RGB SGR codes', () => {
    const raw = '\x1b[38;5;208morange\x1b[39m \x1b[38;2;12;34;56mrgb\x1b[0m'
    const res = parseAnsiLine(raw)
    assert.equal(res.plain, 'orange rgb')
    assert.equal(res.spans[0].fgCss, 'rgb(255, 135, 0)')
    assert.equal(res.spans[2].fgCss, 'rgb(12, 34, 56)')
  })

  it('strips unsupported CSI, OSC hyperlinks, and raw control characters', () => {
    const raw = '\x1b[2K\x1b]8;;https://example.com\x07click\x1b]8;;\x1b\\\r\x07\x1b[1Gdone'
    const res = parseAnsiLine(raw)
    assert.equal(res.plain, 'clickdone')
    assert.deepEqual(res.spans, [])
    assert.equal(res.plain.includes('\x1b'), false)
    assert.equal(res.plain.includes('\r'), false)
  })
})
