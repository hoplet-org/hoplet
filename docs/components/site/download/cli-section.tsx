'use client';

import { useEffect, useId, useState, type KeyboardEvent } from 'react';
import Link from 'next/link';
import { ArrowRight, Download } from 'lucide-react';
import { CopyCommand } from '@/components/site/copy-command';
import {
  CLI_ASSETS,
  CLI_INSTALL_UNIX,
  CLI_INSTALL_WINDOWS,
  CLI_LOGIN_EXAMPLE,
  CLI_SOURCE_INSTALL,
  downloadUrl,
  formatBytes,
  SHA256SUMS_URL,
  type CliOsTab,
} from '@/lib/downloads';
import type { LatestReleaseState } from '@/lib/use-latest-release';
import { cn } from '@/lib/cn';

const CLI_TABS: readonly { id: CliOsTab; label: string }[] = [
  { id: 'unix', label: 'macOS / Linux' },
  { id: 'windows', label: 'Windows' },
];

const inlineCodeCls = 'font-mono text-[0.9em] text-paper break-words [overflow-wrap:anywhere]';

const linkCls =
  'group inline-flex min-h-11 w-fit items-center gap-1.5 rounded-sm text-[15px] font-medium text-paper underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper';

const secondaryLinkCls =
  'inline-flex min-h-11 w-fit items-center rounded-sm text-[15px] text-ash-300 underline-offset-4 hover:text-paper hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper';

export function CliSection({
  initialTab,
  releaseState,
}: {
  initialTab: CliOsTab;
  releaseState: LatestReleaseState;
}) {
  const [tab, setTab] = useState<CliOsTab>(initialTab);
  const [userPicked, setUserPicked] = useState(false);
  const baseId = useId();
  const isUnreleased = releaseState.status === 'unreleased';

  useEffect(() => {
    if (!userPicked) setTab(initialTab);
  }, [initialTab, userPicked]);

  function onTabKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const idx = CLI_TABS.findIndex((t) => t.id === tab);
    let next = -1;
    if (e.key === 'ArrowRight') next = (idx + 1) % CLI_TABS.length;
    if (e.key === 'ArrowLeft') next = (idx - 1 + CLI_TABS.length) % CLI_TABS.length;
    if (e.key === 'Home') next = 0;
    if (e.key === 'End') next = CLI_TABS.length - 1;
    if (next < 0) return;
    e.preventDefault();
    const target = CLI_TABS[next];
    setUserPicked(true);
    setTab(target.id);
    document.getElementById(`${baseId}-tab-${target.id}`)?.focus();
  }

  return (
    <section
      id="cli"
      aria-labelledby="cli-heading"
      className="scroll-mt-24 grid grid-cols-[minmax(0,1fr)] gap-6 border-t border-ink-700 py-10 md:grid-cols-[220px_minmax(0,1fr)] md:gap-12 md:py-14"
    >
      <div className="flex min-w-0 flex-col gap-2">
        <h2
          id="cli-heading"
          className="font-display text-[28px] leading-tight font-semibold tracking-[-0.015em] text-paper"
        >
          CLI
        </h2>
        <p className="text-sm text-ash-300">Optional</p>
      </div>

      <div className="flex min-w-0 max-w-[66ch] flex-col gap-6">
        <p className="text-[16px] leading-relaxed text-ash-300">
          Your server already includes <code className={inlineCodeCls}>hoplet</code>. Install it on
          your computer to deploy local folders with <code className={inlineCodeCls}>hoplet up</code>{' '}
          or connect coding agents via <code className={inlineCodeCls}>hoplet mcp</code>.
        </p>

        {isUnreleased ? (
          <>
            <p className="text-[14.5px] leading-relaxed text-amber">
              The first release is not out yet. Direct CLI downloads are unavailable; install from a
              local checkout with Cargo instead.
            </p>
            <CopyCommand
              context="Inside the Hoplet checkout"
              command={CLI_SOURCE_INSTALL}
              label="Copy CLI source install command"
            />
          </>
        ) : (
          <>
            <div className="flex flex-col gap-3">
              <div
                role="tablist"
                aria-label="CLI operating system"
                onKeyDown={onTabKeyDown}
                className="flex border-b border-ink-700"
              >
                {CLI_TABS.map((item) => {
                  const selected = item.id === tab;
                  return (
                    <button
                      key={item.id}
                      id={`${baseId}-tab-${item.id}`}
                      role="tab"
                      type="button"
                      aria-selected={selected}
                      aria-controls={`${baseId}-panel-${item.id}`}
                      tabIndex={selected ? 0 : -1}
                      onClick={() => {
                        setUserPicked(true);
                        setTab(item.id);
                      }}
                      className={cn(
                        'relative -mb-px inline-flex min-h-11 items-center border-b-2 px-4 text-[14px] font-medium transition-colors duration-150 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper',
                        selected
                          ? 'border-paper text-paper'
                          : 'border-transparent text-ash-400 hover:text-paper',
                      )}
                    >
                      {item.label}
                    </button>
                  );
                })}
              </div>

              <div
                id={`${baseId}-panel-${tab}`}
                role="tabpanel"
                aria-labelledby={`${baseId}-tab-${tab}`}
                className="flex flex-col gap-3"
              >
                {tab === 'unix' ? (
                  <>
                    <CopyCommand
                      context="macOS / Linux"
                      command={CLI_INSTALL_UNIX}
                      label="Copy macOS and Linux CLI install command"
                    />
                    <p className="text-[13.5px] leading-relaxed text-ash-400">
                      No root needed. Verifies against <code className={inlineCodeCls}>SHA256SUMS</code>{' '}
                      and installs to <code className={inlineCodeCls}>~/.local/bin</code>. Override
                      with <code className={inlineCodeCls}>HOPLET_VERSION</code> or{' '}
                      <code className={inlineCodeCls}>HOPLET_INSTALL_DIR</code>.
                    </p>
                  </>
                ) : (
                  <>
                    <CopyCommand
                      context="PowerShell"
                      command={CLI_INSTALL_WINDOWS}
                      label="Copy Windows CLI install command"
                    />
                    <p className="text-[13.5px] leading-relaxed text-ash-400">
                      No admin needed. Verifies against <code className={inlineCodeCls}>SHA256SUMS</code>{' '}
                      and installs to <code className={inlineCodeCls}>%LOCALAPPDATA%\Programs\Hoplet</code>.
                      Override with <code className={inlineCodeCls}>HOPLET_VERSION</code> or{' '}
                      <code className={inlineCodeCls}>HOPLET_INSTALL_DIR</code>.
                    </p>
                  </>
                )}
              </div>
            </div>

            <div className="flex flex-col gap-2">
              <p className="text-[14px] font-medium text-paper">Then sign in to your server</p>
              <CopyCommand
                context="Next command"
                command={CLI_LOGIN_EXAMPLE}
                label="Copy hoplet login command"
              />
            </div>

            <div className="flex flex-col gap-2">
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h3 className="text-[14px] font-medium text-ash-300">Direct downloads</h3>
                <a
                  href={SHA256SUMS_URL}
                  className="inline-flex min-h-11 items-center text-[13px] text-ash-400 underline underline-offset-4 hover:text-paper sm:min-h-8"
                >
                  SHA256SUMS
                </a>
              </div>
              <ul className="divide-y divide-ink-800 overflow-hidden rounded-xl border border-ink-700 bg-ink-950">
                {CLI_ASSETS.map((asset) => {
                  const meta =
                    releaseState.status === 'ready'
                      ? releaseState.release.assets[asset.name]
                      : undefined;
                  const href = meta?.url ?? downloadUrl(asset.name);
                  return (
                    <li
                      key={asset.id}
                      className="grid grid-cols-1 gap-2 px-4 py-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center sm:gap-4"
                    >
                      <div className="min-w-0">
                        <span className="text-[14.5px] font-medium text-paper">{asset.label}</span>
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
          </>
        )}

        <div className="flex flex-wrap items-center gap-x-6 gap-y-1">
          <Link href="/docs/cli/" className={linkCls}>
            CLI reference
            <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden="true" />
          </Link>
          <a
            href={tab === 'windows' ? '/install-cli.ps1' : '/install-cli.sh'}
            className={secondaryLinkCls}
          >
            Read {tab === 'windows' ? 'install-cli.ps1' : 'install-cli.sh'}
          </a>
        </div>
      </div>
    </section>
  );
}
