import assert from 'node:assert/strict'
import test from 'node:test'
import { summarizeTokenStorage } from './tokenStorage.ts'

test('summarizeTokenStorage only reports confirmed keychain storage', () => {
  assert.deepEqual(summarizeTokenStorage(null), {
    backend: 'unknown',
    label: '—',
    detail: null,
    sessionTokenLabel: null,
    legacyFilePath: null,
  })
  assert.deepEqual(
    summarizeTokenStorage({
      token_storage_backend: 'os_keychain',
      session_token_count: 0,
      legacy_token_file_path: null,
    }),
    {
      backend: 'os_keychain',
      label: 'Operating system keychain',
      detail: null,
      sessionTokenLabel: null,
      legacyFilePath: null,
    },
  )
})

test('summarizeTokenStorage reports session-only memory accurately with counts', () => {
  assert.deepEqual(
    summarizeTokenStorage({
      token_storage_backend: 'session_memory',
      session_token_count: 0,
    }),
    {
      backend: 'session_memory',
      label: 'Keychain unavailable',
      detail: null,
      sessionTokenLabel: null,
      legacyFilePath: null,
    },
  )
  assert.deepEqual(
    summarizeTokenStorage({
      token_storage_backend: 'session_memory',
      session_token_count: 1,
    }),
    {
      backend: 'session_memory',
      label: 'Session only',
      detail: 'Pair again after quitting Desktop. Unlock your keychain to save new tokens.',
      sessionTokenLabel: '1 token',
      legacyFilePath: null,
    },
  )
  assert.deepEqual(
    summarizeTokenStorage({
      token_storage_backend: 'session_memory',
      session_token_count: 3,
      legacy_token_file_path: '/tmp/tokens.fallback.json',
    }),
    {
      backend: 'session_memory',
      label: 'Session only',
      detail: 'Pair again after quitting Desktop. Unlock your keychain to save new tokens.',
      sessionTokenLabel: '3 tokens',
      legacyFilePath: '/tmp/tokens.fallback.json',
    },
  )
})

test('summarizeTokenStorage surfaces legacy file path without enabling file fallback', () => {
  const result = summarizeTokenStorage({
    token_storage_backend: 'os_keychain',
    legacy_token_file_path: '/home/user/.config/hoplet-desktop/tokens.fallback.json',
  })
  assert.equal(result.backend, 'os_keychain')
  assert.equal(result.legacyFilePath, '/home/user/.config/hoplet-desktop/tokens.fallback.json')
})
