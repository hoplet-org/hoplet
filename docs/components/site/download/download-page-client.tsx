'use client';

import { useEffect, useState } from 'react';
import Link from 'next/link';
import { McpInstall } from '@/components/site/mcp-install';
import { ServerSection } from '@/components/site/download/server-section';
import { CliSection } from '@/components/site/download/cli-section';
import { DesktopSection } from '@/components/site/download/desktop-section';
import { HelpSection } from '@/components/site/download/help-section';
import { detectPlatform, type PlatformInfo } from '@/lib/downloads';
import { useLatestRelease } from '@/lib/use-latest-release';

const JUMP_LINKS = [
  { href: '#server', label: 'Server' },
  { href: '#cli', label: 'CLI' },
  { href: '#desktop', label: 'Desktop' },
  { href: '#ai-clients', label: 'AI clients' },
  { href: '#help', label: 'Help' },
] as const;

const DEFAULT_PLATFORM: PlatformInfo = {
  os: 'other',
  arch: 'unknown',
  cliTab: 'unix',
};

interface NavigatorWithUaData extends Navigator {
  userAgentData?: {
    platform?: string;
    getHighEntropyValues?: (hints: string[]) => Promise<{ platform?: string; architecture?: string }>;
  };
}

export function DownloadPageClient() {
  const releaseState = useLatestRelease();
  const [platform, setPlatform] = useState<PlatformInfo>(DEFAULT_PLATFORM);

  useEffect(() => {
    const nav = navigator as NavigatorWithUaData;
    const ua = nav.userAgent ?? '';
    const basePlatform = nav.userAgentData?.platform;
    setPlatform(detectPlatform(ua, basePlatform));

    if (nav.userAgentData?.getHighEntropyValues) {
      let active = true;
      nav.userAgentData
        .getHighEntropyValues(['architecture', 'platform'])
        .then((hints) => {
          if (!active) return;
          setPlatform(detectPlatform(ua, hints.platform ?? basePlatform, hints.architecture));
        })
        .catch(() => {
          // Ignore browsers that block high-entropy hints.
        });
      return () => {
        active = false;
      };
    }
    return undefined;
  }, []);

  const releaseSummary =
    releaseState.status === 'ready'
      ? `Latest release: v${releaseState.release.version}`
      : releaseState.status === 'unreleased'
        ? 'The first release is not out yet.'
        : '';

  return (
    <div className="mx-auto w-full max-w-[1200px] px-5 py-10 sm:px-8 sm:py-16">
      <header className="flex max-w-[720px] flex-col gap-5">
        <h1 className="font-display text-[clamp(2.5rem,6vw,4rem)] leading-[1] font-semibold tracking-[-0.025em] text-paper">
          Get Hoplet
        </h1>
        <p className="text-[17px] leading-relaxed text-ash-300">
          Install Hoplet on a Linux server, add the CLI or Desktop app if you want them, or connect
          an AI client. Most people need only the server.
        </p>

        <nav aria-label="On this page" className="flex flex-wrap items-center gap-2 pt-1">
          {JUMP_LINKS.map((item) => (
            <a
              key={item.href}
              href={item.href}
              className="inline-flex min-h-11 items-center rounded-full border border-ink-700 bg-ink-950 px-4 text-[14px] font-medium text-ash-300 transition-colors duration-150 hover:border-ink-600 hover:bg-ink-900 hover:text-paper sm:min-h-9 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
            >
              {item.label}
            </a>
          ))}
        </nav>

        <p
          aria-live="polite"
          className="min-h-5 text-[13.5px] text-ash-400 tabular-nums"
        >
          {releaseSummary}
        </p>
      </header>

      <div className="mt-4 sm:mt-8">
        <ServerSection releaseState={releaseState} />

        <CliSection initialTab={platform.cliTab} releaseState={releaseState} />

        <DesktopSection platform={platform} releaseState={releaseState} />

        <section
          id="ai-clients"
          aria-labelledby="ai-clients-heading"
          className="scroll-mt-24 grid grid-cols-[minmax(0,1fr)] gap-6 border-t border-ink-700 py-10 md:grid-cols-[220px_minmax(0,1fr)] md:gap-12 md:py-14"
        >
          <div className="flex min-w-0 flex-col gap-2">
            <h2
              id="ai-clients-heading"
              className="font-display text-[28px] leading-tight font-semibold tracking-[-0.015em] text-paper"
            >
              AI clients
            </h2>
            <p className="text-sm text-ash-300">Optional</p>
          </div>
          <div className="flex min-w-0 max-w-[66ch] flex-col gap-5">
            <p className="text-[16px] leading-relaxed text-ash-300">
              Connect Cursor, VS Code, LM Studio, Claude, ChatGPT, Gemini, or a terminal agent to
              your Hoplet server over MCP.
            </p>
            <McpInstall />
            <div className="flex flex-wrap items-center gap-x-6 gap-y-1">
              <Link
                href="/docs/mcp/remote/"
                className="inline-flex min-h-11 items-center rounded-sm text-[14.5px] text-ash-300 underline underline-offset-4 hover:text-paper focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper"
              >
                Remote MCP guide
              </Link>
              <Link
                href="/docs/mcp/client-setup/"
                className="inline-flex min-h-11 items-center rounded-sm text-[14.5px] text-ash-300 underline underline-offset-4 hover:text-paper focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper"
              >
                Local stdio setup
              </Link>
            </div>
          </div>
        </section>

        <HelpSection releaseState={releaseState} />
      </div>
    </div>
  );
}
