'use client';

import Link from 'next/link';
import { ArrowRight, Download } from 'lucide-react';
import { CopyCommand } from '@/components/site/copy-command';
import {
  DESKTOP_ASSETS,
  DESKTOP_SOURCE_BUILD,
  downloadUrl,
  formatBytes,
  GITHUB_URL,
  primaryDesktopAssets,
  SHA256SUMS_URL,
  type DownloadAssetSpec,
  type PlatformInfo,
} from '@/lib/downloads';
import type { LatestReleaseState } from '@/lib/use-latest-release';

const OS_GROUPS: readonly { os: DownloadAssetSpec['os']; title: string }[] = [
  { os: 'macos', title: 'macOS' },
  { os: 'windows', title: 'Windows' },
  { os: 'linux', title: 'Linux' },
];

const inlineCodeCls = 'font-mono text-[0.9em] text-paper break-words [overflow-wrap:anywhere]';

const linkCls =
  'group inline-flex min-h-11 w-fit items-center gap-1.5 rounded-sm text-[15px] font-medium text-paper underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper';

const secondaryLinkCls =
  'inline-flex min-h-11 w-fit items-center rounded-sm text-[15px] text-ash-300 underline-offset-4 hover:text-paper hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper';

export function DesktopSection({
  platform,
  releaseState,
}: {
  platform: PlatformInfo;
  releaseState: LatestReleaseState;
}) {
  const isUnreleased = releaseState.status === 'unreleased';
  const primaryAssets = primaryDesktopAssets(platform);
  const primaryIds = new Set(primaryAssets.map((a) => a.id));

  const assetMeta = (name: string) =>
    releaseState.status === 'ready' ? releaseState.release.assets[name] : undefined;

  const isMacUnknown = platform.os === 'macos' && platform.arch === 'unknown';

  return (
    <section
      id="desktop"
      aria-labelledby="desktop-heading"
      className="scroll-mt-24 grid grid-cols-[minmax(0,1fr)] gap-6 border-t border-ink-700 py-10 md:grid-cols-[220px_minmax(0,1fr)] md:gap-12 md:py-14"
    >
      <div className="flex min-w-0 flex-col gap-2">
        <h2
          id="desktop-heading"
          className="font-display text-[28px] leading-tight font-semibold tracking-[-0.015em] text-paper"
        >
          Desktop
        </h2>
        <p className="text-sm text-ash-300">Optional</p>
      </div>

      <div className="flex min-w-0 max-w-[66ch] flex-col gap-6">
        <p className="text-[16px] leading-relaxed text-ash-300">
          For one server, the browser dashboard is enough. Hoplet Desktop keeps several servers in
          one window on macOS, Windows, and Linux.
        </p>

        {isUnreleased ? (
          <>
            <p className="text-[14.5px] leading-relaxed text-amber">
              The first release is not out yet. Desktop installers are unavailable until it ships;
              you can build the app from source in the meantime.
            </p>
            <CopyCommand
              context="Inside the Hoplet checkout"
              command={DESKTOP_SOURCE_BUILD}
              label="Copy desktop build command"
            />
          </>
        ) : (
          <>
            {primaryAssets.length > 0 && (
              <div className="flex flex-col gap-3">
                <div className="flex flex-wrap gap-3">
                  {primaryAssets.map((asset) => {
                    const meta = assetMeta(asset.name);
                    const href = meta?.url ?? downloadUrl(asset.name);
                    return (
                      <a
                        key={asset.id}
                        href={href}
                        className="inline-flex min-h-12 items-center gap-2 rounded-full bg-paper px-5 text-[15px] font-semibold text-ink-950 transition-[background-color,transform] duration-150 hover:bg-[#d9d9d9] active:scale-[0.98] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
                      >
                        <Download className="size-4 shrink-0" aria-hidden="true" />
                        <span>
                          Download for {asset.label}
                          {meta ? ` (${formatBytes(meta.size)})` : ''}
                        </span>
                      </a>
                    );
                  })}
                </div>
                {isMacUnknown && (
                  <p className="text-[13.5px] text-ash-400">
                    Your browser does not report whether this Mac is Apple silicon or Intel. Pick
                    the matching file above (Apple menu → About This Mac).
                  </p>
                )}
              </div>
            )}

            <div className="flex flex-col gap-4">
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h3 className="text-[14px] font-medium text-ash-300">
                  {primaryAssets.length > 0 ? 'All downloads' : 'Downloads by OS'}
                </h3>
                <a
                  href={SHA256SUMS_URL}
                  className="inline-flex min-h-11 items-center text-[13px] text-ash-400 underline underline-offset-4 hover:text-paper sm:min-h-8"
                >
                  SHA256SUMS
                </a>
              </div>

              <div className="flex flex-col divide-y divide-ink-700 overflow-hidden rounded-xl border border-ink-700 bg-ink-950">
                {OS_GROUPS.map((group) => {
                  const items = DESKTOP_ASSETS.filter((a) => a.os === group.os);
                  return (
                    <div key={group.os} className="flex flex-col">
                      <h4 className="bg-ink-900/70 px-4 py-2 text-[12.5px] font-medium text-ash-400">
                        {group.title}
                      </h4>
                      <ul className="divide-y divide-ink-800">
                        {items.map((asset) => {
                          const meta = assetMeta(asset.name);
                          const href = meta?.url ?? downloadUrl(asset.name);
                          const isCurrent = primaryIds.has(asset.id);
                          return (
                            <li
                              key={asset.id}
                              className="grid grid-cols-1 gap-2 px-4 py-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center sm:gap-4"
                            >
                              <div className="min-w-0">
                                <span className="flex flex-wrap items-baseline gap-x-2 text-[14.5px] font-medium text-paper">
                                  <span>{asset.archLabel} · {asset.format}</span>
                                  {isCurrent && (
                                    <span className="text-[12px] font-normal text-ash-400">
                                      Recommended
                                    </span>
                                  )}
                                </span>
                                <span className="block font-mono text-[12px] text-ash-400 break-words [overflow-wrap:anywhere]">
                                  {asset.name}
                                </span>
                              </div>
                              <div className="flex shrink-0 items-center justify-between gap-4 sm:justify-end">
                                <span className="text-[13px] text-ash-400 tabular-nums sm:min-w-[4.5rem] sm:text-right">
                                  {meta ? formatBytes(meta.size) : ''}
                                </span>
                                <a
                                  href={href}
                                  className="inline-flex min-h-11 items-center gap-1.5 rounded-md border border-ink-700 bg-ink-900 px-3 text-[13.5px] font-medium text-paper transition-colors duration-150 hover:border-ink-600 hover:bg-ink-800 sm:min-h-9 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
                                >
                                  <Download className="size-3.5" aria-hidden="true" />
                                  <span>Download</span>
                                </a>
                              </div>
                            </li>
                          );
                        })}
                      </ul>
                    </div>
                  );
                })}
              </div>
            </div>

            <div className="flex flex-col gap-2 rounded-xl border border-ink-700 bg-ink-900/50 p-4 text-[13.5px] leading-relaxed text-ash-300">
              <h3 className="text-[14px] font-semibold text-paper">First launch</h3>
              <ul className="flex flex-col gap-1.5">
                <li>
                  <strong className="font-medium text-paper">macOS:</strong> This build is not
                  notarized yet. If Gatekeeper blocks it, open System Settings → Privacy &amp;
                  Security → Open Anyway.
                </li>
                <li>
                  <strong className="font-medium text-paper">Windows:</strong> Unsigned installer.
                  On the SmartScreen prompt, choose More info → Run anyway.
                </li>
                <li>
                  <strong className="font-medium text-paper">Linux AppImage:</strong> Make it
                  executable first with{' '}
                  <code className={inlineCodeCls}>
                    chmod +x hoplet-desktop-linux-x64.AppImage
                  </code>{' '}
                  (or <code className={inlineCodeCls}>arm64</code>).
                </li>
              </ul>
            </div>
          </>
        )}

        <div className="flex flex-wrap items-center gap-x-6 gap-y-1">
          <a href={GITHUB_URL} className={linkCls}>
            View the source on GitHub
            <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden="true" />
          </a>
          {!isUnreleased && (
            <a href={SHA256SUMS_URL} className={secondaryLinkCls}>
              Checksums
            </a>
          )}
        </div>
      </div>
    </section>
  );
}
