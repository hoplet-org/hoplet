'use client';

import Link from 'next/link';
import { ChevronDown } from 'lucide-react';
import { CopyCommand } from '@/components/site/copy-command';
import { GITHUB_URL, SETUP_TOKEN_COMMAND, SHA256SUMS_URL } from '@/lib/downloads';
import type { LatestReleaseState } from '@/lib/use-latest-release';

const inlineCodeCls = 'font-mono text-[0.9em] text-paper break-words [overflow-wrap:anywhere]';

const linkCls =
  'inline-flex min-h-11 items-center rounded-sm text-[14.5px] text-ash-300 underline underline-offset-4 hover:text-paper focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper';

export function HelpSection({ releaseState }: { releaseState?: LatestReleaseState }) {
  const isUnreleased = releaseState?.status === 'unreleased';
  return (
    <section
      id="help"
      aria-labelledby="help-heading"
      className="scroll-mt-24 grid grid-cols-[minmax(0,1fr)] gap-6 border-t border-ink-700 py-10 md:grid-cols-[220px_minmax(0,1fr)] md:gap-12 md:py-14"
    >
      <div className="flex min-w-0 flex-col gap-2">
        <h2
          id="help-heading"
          className="font-display text-[28px] leading-tight font-semibold tracking-[-0.015em] text-paper"
        >
          Help
        </h2>
        <p className="text-sm text-ash-400">Common issues</p>
      </div>

      <div className="flex min-w-0 max-w-[66ch] flex-col gap-6">
        <div className="divide-y divide-ink-700 overflow-hidden rounded-xl border border-ink-700 bg-ink-950">
          <details className="group">
            <summary className="flex min-h-12 cursor-pointer list-none items-center justify-between gap-3 px-4 py-3 text-[15px] font-medium text-paper hover:bg-ink-900 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper [&::-webkit-details-marker]:hidden">
              <span>hoplet: command not found</span>
              <ChevronDown
                className="size-4 shrink-0 text-ash-400 transition-transform duration-150 group-open:rotate-180"
                aria-hidden="true"
              />
            </summary>
            <p className="px-4 pb-4 text-[14.5px] leading-relaxed text-ash-300">
              Open a new terminal so it picks up your updated <code className={inlineCodeCls}>PATH</code>.
              On macOS and Linux the CLI lives in <code className={inlineCodeCls}>~/.local/bin</code>.
              On Windows it lives in <code className={inlineCodeCls}>%LOCALAPPDATA%\Programs\Hoplet</code>.
            </p>
          </details>

          <details className="group">
            <summary className="flex min-h-12 cursor-pointer list-none items-center justify-between gap-3 px-4 py-3 text-[15px] font-medium text-paper hover:bg-ink-900 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper [&::-webkit-details-marker]:hidden">
              <span>Checksum verification failed</span>
              <ChevronDown
                className="size-4 shrink-0 text-ash-400 transition-transform duration-150 group-open:rotate-180"
                aria-hidden="true"
              />
            </summary>
            <p className="px-4 pb-4 text-[14.5px] leading-relaxed text-ash-300">
              Do not run the file. The download may have been cut short or tampered with. Delete it,
              download again, and compare against{' '}
              {isUnreleased ? (
                <code className={inlineCodeCls}>SHA256SUMS</code>
              ) : (
                <a
                  href={SHA256SUMS_URL}
                  className="text-paper underline underline-offset-4 hover:opacity-80"
                >
                  SHA256SUMS
                </a>
              )}
              .
            </p>
          </details>

          <details className="group">
            <summary className="flex min-h-12 cursor-pointer list-none items-center justify-between gap-3 px-4 py-3 text-[15px] font-medium text-paper hover:bg-ink-900 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper [&::-webkit-details-marker]:hidden">
              <span>Port 80 or 443 is already in use</span>
              <ChevronDown
                className="size-4 shrink-0 text-ash-400 transition-transform duration-150 group-open:rotate-180"
                aria-hidden="true"
              />
            </summary>
            <p className="px-4 pb-4 text-[14.5px] leading-relaxed text-ash-300">
              Before starting Caddy, <code className={inlineCodeCls}>install.sh</code> checks ports 80
              and 443 with <code className={inlineCodeCls}>ss</code> and prints which process owns the
              port. Stop that service first, then run the installer again.
            </p>
          </details>

          <details className="group">
            <summary className="flex min-h-12 cursor-pointer list-none items-center justify-between gap-3 px-4 py-3 text-[15px] font-medium text-paper hover:bg-ink-900 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper [&::-webkit-details-marker]:hidden">
              <span>Setup token expired</span>
              <ChevronDown
                className="size-4 shrink-0 text-ash-400 transition-transform duration-150 group-open:rotate-180"
                aria-hidden="true"
              />
            </summary>
            <div className="flex flex-col gap-3 px-4 pb-4 text-[14.5px] leading-relaxed text-ash-300">
              <p>The first setup token lasts 30 minutes. Generate a fresh one on your server:</p>
              <CopyCommand
                context="On your server over SSH"
                command={SETUP_TOKEN_COMMAND}
                label="Copy setup-token command"
              />
            </div>
          </details>
        </div>

        <div className="flex flex-wrap items-center gap-x-6 gap-y-1">
          <Link href="/docs/operations/troubleshooting/" className={linkCls}>
            Troubleshooting docs
          </Link>
          <Link href="/docs/installation/" className={linkCls}>
            Install guide
          </Link>
          <a href={`${GITHUB_URL}/discussions`} className={linkCls}>
            GitHub Discussions
          </a>
          <a href={`${GITHUB_URL}/issues`} className={linkCls}>
            GitHub Issues
          </a>
        </div>
      </div>
    </section>
  );
}
