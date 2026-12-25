'use client';

import { useEffect, useState } from 'react';
import { downloadUrl, LATEST_RELEASE_API } from '@/lib/downloads';

export interface ReleaseAssetInfo {
  name: string;
  size: number;
  url: string;
  /** Hex SHA-256 that GitHub computed on upload, when the API reports one. */
  sha256: string | null;
}

export interface LatestReleaseData {
  tag: string;
  version: string;
  publishedAt: string | null;
  htmlUrl: string;
  assets: Record<string, ReleaseAssetInfo>;
}

export type LatestReleaseState =
  | { status: 'loading'; release: null }
  | { status: 'ready'; release: LatestReleaseData }
  | { status: 'unreleased'; release: null }
  | { status: 'fallback'; release: null };

interface CachedEntry {
  at: number;
  state: LatestReleaseState;
}

const CACHE_KEY = 'hoplet:latest-release:v2';
const CACHE_TTL_MS = 10 * 60 * 1000;
// Check again soon when GitHub had no release or could not be reached.
const RETRY_TTL_MS = 60 * 1000;
const TIMEOUT_MS = 5000;

function readCache(): LatestReleaseState | null {
  try {
    const raw = window.sessionStorage.getItem(CACHE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as CachedEntry;
    if (!parsed || typeof parsed.at !== 'number' || !parsed.state) return null;
    if (parsed.state.status === 'loading') return null;
    const ttl = parsed.state.status === 'ready' ? CACHE_TTL_MS : RETRY_TTL_MS;
    if (Date.now() - parsed.at > ttl) return null;
    return parsed.state;
  } catch {
    return null;
  }
}

function writeCache(state: LatestReleaseState) {
  if (state.status === 'loading') return;
  try {
    const entry: CachedEntry = { at: Date.now(), state };
    window.sessionStorage.setItem(CACHE_KEY, JSON.stringify(entry));
  } catch {
    // Ignore storage quota or private browsing errors.
  }
}

interface GithubReleasePayload {
  tag_name?: unknown;
  published_at?: unknown;
  html_url?: unknown;
  assets?: unknown;
}

interface GithubAssetPayload {
  name?: unknown;
  size?: unknown;
  browser_download_url?: unknown;
  digest?: unknown;
}

function sha256FromDigest(digest: unknown): string | null {
  const match = typeof digest === 'string' ? /^sha256:([0-9a-f]{64})$/i.exec(digest) : null;
  return match ? match[1].toLowerCase() : null;
}

function parseRelease(payload: unknown): LatestReleaseData | null {
  if (!payload || typeof payload !== 'object') return null;
  const data = payload as GithubReleasePayload;
  if (typeof data.tag_name !== 'string' || !data.tag_name.trim()) return null;
  const tag = data.tag_name.trim();
  const version = tag.replace(/^v/, '');
  const htmlUrl =
    typeof data.html_url === 'string' && data.html_url.startsWith('https://')
      ? data.html_url
      : `https://github.com/hoplet-org/hoplet/releases/tag/${encodeURIComponent(tag)}`;
  const publishedAt = typeof data.published_at === 'string' ? data.published_at : null;
  const assets: Record<string, ReleaseAssetInfo> = {};

  if (Array.isArray(data.assets)) {
    for (const item of data.assets as GithubAssetPayload[]) {
      if (
        item &&
        typeof item === 'object' &&
        typeof item.name === 'string' &&
        typeof item.size === 'number' &&
        typeof item.browser_download_url === 'string'
      ) {
        assets[item.name] = {
          name: item.name,
          size: item.size,
          url: item.browser_download_url,
          sha256: sha256FromDigest(item.digest),
        };
      }
    }
  }

  return { tag, version, publishedAt, htmlUrl, assets };
}

export function useLatestRelease(): LatestReleaseState {
  const [state, setState] = useState<LatestReleaseState>({ status: 'loading', release: null });

  useEffect(() => {
    const cached = readCache();
    if (cached) {
      setState(cached);
      return;
    }

    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), TIMEOUT_MS);
    let active = true;

    fetch(LATEST_RELEASE_API, {
      signal: controller.signal,
      headers: { Accept: 'application/vnd.github+json' },
    })
      .then(async (res) => {
        if (!active) return;
        if (res.status === 404) {
          const next: LatestReleaseState = { status: 'unreleased', release: null };
          writeCache(next);
          setState(next);
          return;
        }
        if (!res.ok) {
          const next: LatestReleaseState = { status: 'fallback', release: null };
          writeCache(next);
          setState(next);
          return;
        }
        const json = await res.json();
        const release = parseRelease(json);
        const next: LatestReleaseState = release
          ? { status: 'ready', release }
          : { status: 'fallback', release: null };
        writeCache(next);
        setState(next);
      })
      .catch(() => {
        if (!active) return;
        const next: LatestReleaseState = { status: 'fallback', release: null };
        writeCache(next);
        setState(next);
      })
      .finally(() => {
        window.clearTimeout(timer);
      });

    return () => {
      active = false;
      window.clearTimeout(timer);
      controller.abort();
    };
  }, []);

  return state;
}

export interface ReleaseFile {
  /** Null when the release does not have this file. */
  href: string | null;
  size: number | null;
  sha256: string | null;
}

/**
 * Where to download a file from. A known release only links files it really has.
 * Until GitHub answers, or if it cannot be reached, the permanent link is used.
 */
export function releaseFile(state: LatestReleaseState, name: string): ReleaseFile {
  if (state.status === 'unreleased') return { href: null, size: null, sha256: null };
  if (state.status !== 'ready') return { href: downloadUrl(name), size: null, sha256: null };
  const asset = state.release.assets[name];
  if (!asset) return { href: null, size: null, sha256: null };
  return { href: asset.url, size: asset.size, sha256: asset.sha256 };
}
