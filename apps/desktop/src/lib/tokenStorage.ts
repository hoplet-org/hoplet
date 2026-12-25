export interface TokenStorageSummary {
  backend: 'os_keychain' | 'session_memory' | 'unknown'
  label: string
  detail: string | null
  sessionTokenLabel: string | null
  legacyFilePath: string | null
}

export function summarizeTokenStorage(info?: {
  token_storage_backend?: string | null
  session_token_count?: number | null
  legacy_token_file_path?: string | null
} | null): TokenStorageSummary {
  const legacyFilePath = info?.legacy_token_file_path?.trim() || null
  if (info?.token_storage_backend === 'session_memory') {
    const count = Math.max(0, info.session_token_count ?? 0)
    return {
      backend: 'session_memory',
      label: count ? 'Session only' : 'Keychain unavailable',
      detail: count ? 'Pair again after quitting Desktop. Unlock your keychain to save new tokens.' : null,
      sessionTokenLabel: count > 0 ? `${count} ${count === 1 ? 'token' : 'tokens'}` : null,
      legacyFilePath,
    }
  }
  if (info?.token_storage_backend !== 'os_keychain') {
    return { backend: 'unknown', label: '—', detail: null, sessionTokenLabel: null, legacyFilePath }
  }
  return {
    backend: 'os_keychain',
    label: 'Operating system keychain',
    detail: null,
    sessionTokenLabel: null,
    legacyFilePath,
  }
}
