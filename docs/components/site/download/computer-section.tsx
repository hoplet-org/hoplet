'use client';

import type { ReactNode } from 'react';
import Link from 'next/link';
import { Download } from 'lucide-react';
import { CopyButton, CopyCommand } from '@/components/site/copy-command';
import { RadioPicker } from '@/components/site/download/radio-picker';
import {
  headingCls,
  inlineCodeCls,
  linkCls,
  primaryButtonCls,
  secondaryButtonCls,
} from '@/components/site/download/styles';
import {
  CLI_INSTALL_UNIX,
  CLI_INSTALL_WINDOWS,
  CLI_LOGIN_EXAMPLE,
  CLI_SOURCE_INSTALL,
  cliAssetsFor,
  DESKTOP_SOURCE_BUILD,
  desktopAssetsFor,
  formatBytes,
  type ComputerOs,
  type DetectedArch,
  type DownloadAssetSpec,
  type PlatformInfo,
  INSTALLER_SOURCE_BASE,
} from '@/lib/downloads';
import { releaseFile, type LatestReleaseState } from '@/lib/use-latest-release';

export const OS_LABELS: Record<ComputerOs, string> = {
  macos: 'macOS',
  windows: 'Windows',
  linux: 'Linux',
};

const OS_OPTIONS = (Object.keys(OS_LABELS) as ComputerOs[]).map((value) => ({
  value,
  label: OS_LABELS[value],
}));

export function archLabel(os: ComputerOs, arch: DetectedArch): string {
  if (arch === 'unknown') return '';
  if (os === 'macos') return arch === 'arm64' ? 'Apple silicon' : 'Intel';
  return arch === 'arm64' ? 'ARM64' : 'x64';
}

/** What to call each Linux package besides the AppImage. */
const LINUX_PACKAGES: Record<string, string> = {
  '.deb': 'Debian, Ubuntu',
  '.rpm': 'Fedora, RHEL',
};

function firstLaunch(os: ComputerOs, assets: DownloadAssetSpec[]): ReactNode {
  if (os === 'macos') {
    return 'macOS may block the first launch. If it does, open System Settings → Privacy & Security and choose Open Anyway.';
  }
  if (os === 'windows') {
    return 'The installer is not signed, so SmartScreen may warn you. Choose More info → Run anyway.';
  }
  const appImage = assets.find((a) => a.format === 'AppImage');
  return (
    <>
      Make the AppImage executable first:{' '}
      <code className={inlineCodeCls}>chmod +x {appImage?.name ?? 'hoplet-desktop-linux-x64.AppImage'}</code>
    </>
  );
}

function DesktopFile({
  asset,
  releaseState,
  buttonCls,
  children,
}: {
  asset: DownloadAssetSpec;
  releaseState: LatestReleaseState;
  buttonCls: string;
  children: ReactNode;
}) {
  const file = releaseFile(releaseState, asset.name);
  if (!file.href) {
    return (
      <p className="flex min-h-12 items-center text-[14.5px] text-ash-400">
        {asset.label} is not in this release.
      </p>
    );
  }
  return (
    <a href={file.href} className={buttonCls}>
      <Download className="size-4 shrink-0" aria-hidden="true" />
      <span>{children}</span>
      {file.size ? (
        <span className="hidden font-normal whitespace-nowrap opacity-70 sm:inline">{formatBytes(file.size)}</span>
      ) : null}
    </a>
  );
}

function Checksum({ asset, releaseState }: { asset: DownloadAssetSpec; releaseState: LatestReleaseState }) {
  const { sha256 } = releaseFile(releaseState, asset.name);
  if (!sha256) return null;
  return (
    <div className="flex min-w-0 items-center gap-2 text-[13px] text-ash-400">
      <span className="shrink-0">SHA-256</span>
      <span className="min-w-0 truncate font-mono text-ash-300" title={sha256}>
        {sha256}
      </span>
      <CopyButton text={sha256} label={`Copy SHA-256 of ${asset.name}`} />
    </div>
  );
}

export function ComputerSection({
  detected,
  os,
  arch,
  onOsChange,
  onArchChange,
  releaseState,
}: {
  detected: PlatformInfo | null;
  os: ComputerOs;
  arch: DetectedArch;
  onOsChange: (os: ComputerOs) => void;
  onArchChange: (arch: DetectedArch) => void;
  releaseState: LatestReleaseState;
}) {
  const isUnreleased = releaseState.status === 'unreleased';
  const desktop = desktopAssetsFor(os, arch);
  // Linux gets one main file per chip. The packages are listed below it.
  const mainFiles = desktop.filter((a) => os !== 'linux' || a.format === 'AppImage');
  const packages = desktop.filter((a) => a.format in LINUX_PACKAGES);
  const cliFiles = cliAssetsFor(os, arch)
    .map((asset) => ({ asset, file: releaseFile(releaseState, asset.name) }))
    .filter(({ file }) => file.href);
  const isWindows = os === 'windows';

  let note = '';
  if (detected?.os === 'other') {
    note = 'These run on a computer. Open this page there and it picks the right files.';
  } else if (detected && detected.os === os && arch === 'unknown') {
    note =
      os === 'macos'
        ? 'Your browser hides which chip this Mac has. Check Apple menu → About This Mac.'
        : 'Your browser hides which chip this computer has. Most use x64.';
  } else if (detected && detected.os === os && detected.arch === arch) {
    note = `Picked for this computer: ${OS_LABELS[os]}, ${archLabel(os, arch)}.`;
  }

  return (
    <section
      id="computer"
      aria-labelledby="computer-heading"
      className="scroll-mt-24 border-t border-ink-700 py-12 md:py-16"
    >
      <h2 id="computer-heading" className={headingCls}>
        On your computer
      </h2>
      <p className="mt-3 max-w-[60ch] text-[16px] leading-relaxed text-ash-300">
        Both are optional. For one server, the dashboard in your browser is enough.
      </p>

      <div className="mt-8 flex flex-wrap items-end gap-4">
        <RadioPicker label="Operating system" options={OS_OPTIONS} value={os} onChange={onOsChange} />
        <RadioPicker<DetectedArch>
          label="Chip"
          options={(['arm64', 'x64'] as const).map((value) => ({ value, label: archLabel(os, value) }))}
          value={arch}
          onChange={onArchChange}
        />
      </div>
      <p aria-live="polite" className="mt-3 min-h-6 text-[14px] leading-relaxed text-ash-400">
        {note}
      </p>

      <div className="mt-6 grid grid-cols-[minmax(0,1fr)] gap-12 lg:grid-cols-2 lg:gap-14">
        <div id="desktop" className="flex min-w-0 scroll-mt-24 flex-col gap-4">
          <h3 className="text-[20px] font-semibold tracking-[-0.01em] text-paper">Hoplet Desktop</h3>
          <p className="text-[15.5px] leading-relaxed text-ash-300">
            Manage several servers in one window.
          </p>
          {isUnreleased ? (
            <>
              <p className="text-[14.5px] leading-relaxed text-ash-300">
                The {OS_LABELS[os]} download arrives with the first release. Until then, build it from a
                checkout:
              </p>
              <CopyCommand
                context="Inside the Hoplet checkout"
                command={DESKTOP_SOURCE_BUILD}
                label="Copy desktop build command"
              />
            </>
          ) : (
            <>
              <div className="flex flex-wrap gap-3">
                {mainFiles.map((asset) => (
                  <DesktopFile
                    key={asset.id}
                    asset={asset}
                    releaseState={releaseState}
                    buttonCls={mainFiles.length > 1 ? secondaryButtonCls : primaryButtonCls}
                  >
                    Download for {OS_LABELS[os]} ({asset.archLabel})
                  </DesktopFile>
                ))}
              </div>
              {mainFiles.length === 1 && <Checksum asset={mainFiles[0]} releaseState={releaseState} />}
              {packages.length > 0 && (
                <ul className="flex flex-wrap gap-x-5">
                  {packages.map((asset) => {
                    const file = releaseFile(releaseState, asset.name);
                    if (!file.href) return null;
                    return (
                      <li key={asset.id}>
                        <a href={file.href} className={linkCls}>
                          {asset.format} for {LINUX_PACKAGES[asset.format]}
                          {arch === 'unknown' ? ` (${asset.archLabel})` : ''}
                        </a>
                      </li>
                    );
                  })}
                </ul>
              )}
              <p className="max-w-[56ch] text-[14px] leading-relaxed text-ash-400">
                {firstLaunch(os, mainFiles)}
              </p>
            </>
          )}
          <Link href="/docs/desktop/" className={linkCls}>
            Desktop guide
          </Link>
        </div>

        <div id="cli" className="flex min-w-0 scroll-mt-24 flex-col gap-4">
          <h3 className="text-[20px] font-semibold tracking-[-0.01em] text-paper">Command line</h3>
          <p className="text-[15.5px] leading-relaxed text-ash-300">
            Deploy a folder with <code className={inlineCodeCls}>hoplet up</code>, or let coding agents
            work through <code className={inlineCodeCls}>hoplet mcp</code>.
          </p>
          {isUnreleased ? (
            <CopyCommand
              context="Inside the Hoplet checkout"
              command={CLI_SOURCE_INSTALL}
              label="Copy CLI source install command"
            />
          ) : (
            <>
              <CopyCommand
                context={isWindows ? 'PowerShell' : 'Terminal'}
                command={isWindows ? CLI_INSTALL_WINDOWS : CLI_INSTALL_UNIX}
                label="Copy CLI install command"
              />
              <p className="text-[14px] leading-relaxed text-ash-400">
                Checks the download, then installs to{' '}
                <code className={inlineCodeCls}>
                  {isWindows ? '%LOCALAPPDATA%\\Programs\\Hoplet' : '~/.local/bin'}
                </code>
                . {isWindows ? 'No admin rights needed.' : 'No root needed.'}
                {cliFiles.length > 0 && ' Or download it: '}
                {cliFiles.map(({ asset, file }, i) => (
                  <span key={asset.id}>
                    {i > 0 && ', '}
                    <a href={file.href!} className="text-ash-300 underline underline-offset-4 hover:text-paper">
                      {asset.archLabel} {asset.format}
                    </a>
                  </span>
                ))}
                {cliFiles.length > 0 && '.'}
              </p>
            </>
          )}
          <CopyCommand context="Then sign in" command={CLI_LOGIN_EXAMPLE} label="Copy hoplet login command" />
          <div className="flex flex-wrap gap-x-5">
            <Link href="/docs/cli/" className={linkCls}>
              CLI reference
            </Link>
            <a href={`${INSTALLER_SOURCE_BASE}/${isWindows ? 'install-cli.ps1' : 'install-cli.sh'}`} className={linkCls}>
              Read the install script
            </a>
          </div>
        </div>
      </div>
    </section>
  );
}
