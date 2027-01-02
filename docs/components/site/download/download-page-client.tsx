'use client';

import { useState } from 'react';
import Link from 'next/link';
import { Download } from 'lucide-react';
import { McpInstall } from '@/components/site/mcp-install';
import { ServerSection } from '@/components/site/download/server-section';
import { archLabel, ComputerSection, OS_LABELS } from '@/components/site/download/computer-section';
import { FilesSection } from '@/components/site/download/files-section';
import { HelpSection } from '@/components/site/download/help-section';
import { headingCls, inlineLinkCls, primaryButtonCls, secondaryButtonCls } from '@/components/site/download/styles';
import { releaseFile } from '@/components/site/download/release-files';
import {
  desktopAssetsFor,
  PRERELEASE_URL,
  PRERELEASE_VERSION,
  type ComputerOs,
  type DetectedArch,
  type PlatformInfo,
} from '@/lib/downloads';
import { useLatestRelease, type LatestReleaseState } from '@/lib/use-latest-release';
import { usePlatform } from '@/lib/use-platform';

const dateFormat = new Intl.DateTimeFormat('en-GB', { dateStyle: 'long', timeZone: 'UTC' });

function releaseDate(iso: string | null): string {
  const date = iso ? new Date(iso) : null;
  return date && !Number.isNaN(date.getTime()) ? dateFormat.format(date) : '';
}

function ReleaseLine({ state }: { state: LatestReleaseState }) {
  if (state.status === 'ready') {
    const date = releaseDate(state.release.publishedAt);
    return (
      <>
        Latest release: v{state.release.version}
        {date && `, ${date}`}.{' '}
        <a href={state.release.htmlUrl} className={inlineLinkCls}>
          What’s new
        </a>
      </>
    );
  }
  if (state.status === 'loading') return null;
  return (
    <>
      {state.status === 'unreleased' ? 'No stable release yet' : 'Could not check for a stable release'}. Installs
      use prerelease v{PRERELEASE_VERSION}.{' '}
      <a href={PRERELEASE_URL} className={inlineLinkCls}>
        Release notes
      </a>
    </>
  );
}

/** One click for the visitor's own computer, or a jump to the choices when we can't be sure. */
function ComputerAction({ platform, state }: { platform: PlatformInfo | null; state: LatestReleaseState }) {
  if (!platform || platform.os === 'other') {
    return (
      <a href="#computer" className={secondaryButtonCls}>
        Get the desktop app
      </a>
    );
  }
  const file =
    platform.arch === 'unknown'
      ? null
      : releaseFile(state, desktopAssetsFor(platform.os, platform.arch)[0].name);
  if (!file?.href) {
    return (
      <a href="#computer" className={secondaryButtonCls}>
        Get the app for {OS_LABELS[platform.os]}
      </a>
    );
  }
  return (
    <a href={file.href} className={secondaryButtonCls}>
      <Download className="size-4 shrink-0" aria-hidden="true" />
      Desktop app for {OS_LABELS[platform.os]} ({archLabel(platform.os, platform.arch)})
    </a>
  );
}

export function DownloadPageClient() {
  const releaseState = useLatestRelease();
  const detected = usePlatform();
  const [picked, setPicked] = useState<{ os?: ComputerOs; arch?: DetectedArch }>({});

  const detectedOs = detected && detected.os !== 'other' ? detected.os : 'macos';
  const os = picked.os ?? detectedOs;
  // A detected chip only describes the detected OS.
  const arch = picked.arch ?? (detected?.os === os ? detected.arch : 'unknown');

  return (
    <div className="mx-auto w-full max-w-[1200px] px-5 pt-10 sm:px-8 sm:pt-16">
      <header className="flex max-w-[760px] flex-col gap-5 pb-12 md:pb-16">
        <h1 className="font-display text-[clamp(2.75rem,6.5vw,4.5rem)] leading-[1] font-[680] tracking-[-0.035em] text-paper">
          Get Hoplet
        </h1>
        <p className="max-w-[52ch] text-[18px] leading-relaxed text-ash-300">
          Install it on a Linux server. Add the desktop app or command line to your workstation if you
          want them.
        </p>
        <div className="flex flex-wrap gap-3 pt-1">
          <a href="#server" className={primaryButtonCls}>
            Install on a server
          </a>
          <ComputerAction platform={detected} state={releaseState} />
        </div>
        <p aria-live="polite" className="min-h-6 text-[14.5px] leading-relaxed text-ash-300">
          <ReleaseLine state={releaseState} />
        </p>
      </header>

      <div>
        <ServerSection releaseState={releaseState} />

        <ComputerSection
          detected={detected}
          os={os}
          arch={arch}
          onOsChange={(next) => setPicked({ os: next })}
          onArchChange={(next) => setPicked({ os, arch: next })}
          releaseState={releaseState}
        />

        <FilesSection releaseState={releaseState} os={os} arch={arch} />

        <section
          id="ai-clients"
          aria-labelledby="ai-clients-heading"
          className="scroll-mt-24 grid grid-cols-[minmax(0,1fr)] gap-6 border-t border-ink-700 py-10 md:grid-cols-[220px_minmax(0,1fr)] md:gap-12 md:py-14"
        >
          <div className="flex min-w-0 flex-col gap-2">
            <h2
              id="ai-clients-heading"
              className={headingCls}
            >
              AI clients
            </h2>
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
