import { channelFileUrl, PRERELEASE_VERSION, type ReleaseChannel } from '@/lib/downloads';
import type { LatestReleaseState } from '@/lib/use-latest-release';

export interface ReleaseFile {
  /** Null only when a confirmed stable release does not contain this file. */
  href: string | null;
  size: number | null;
  sha256: string | null;
}

/** Stable only when GitHub confirms a stable release. Otherwise every command is pinned to the prerelease. */
export function channelOf(state: LatestReleaseState): ReleaseChannel {
  return state.status === 'ready' ? 'stable' : 'prerelease';
}

/** The version the page is offering, for headings and file names. */
export function releaseVersion(state: LatestReleaseState): string {
  return state.status === 'ready' ? state.release.version : PRERELEASE_VERSION;
}

/**
 * Where to download a file. A confirmed stable release links only files it really has.
 * Otherwise the file is linked from the pinned prerelease, so the links work before, during, and after a failed lookup.
 */
export function releaseFile(state: LatestReleaseState, name: string): ReleaseFile {
  if (state.status !== 'ready') {
    return { href: channelFileUrl(name, 'prerelease'), size: null, sha256: null };
  }
  const asset = state.release.assets[name];
  if (!asset) return { href: null, size: null, sha256: null };
  return { href: asset.url, size: asset.size, sha256: asset.sha256 };
}
