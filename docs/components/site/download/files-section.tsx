'use client';

import { headingCls, linkCls } from '@/components/site/download/styles';
import {
  CLI_ASSETS,
  DESKTOP_ASSETS,
  formatBytes,
  RELEASES_URL,
  serverArchiveAssets,
  SHA256SUMS_ASSET,
  type ComputerOs,
  type DetectedArch,
} from '@/lib/downloads';
import { releaseFile, type LatestReleaseState } from '@/lib/use-latest-release';
import { archLabel, OS_LABELS } from '@/components/site/download/computer-section';
import { cn } from '@/lib/cn';

const ROWS = (['macos', 'windows', 'linux'] as const).flatMap((os) =>
  (os === 'macos' ? (['arm64', 'x64'] as const) : (['x64', 'arm64'] as const)).map((arch) => ({ os, arch })),
);

const AGENT_FILES = [
  { name: 'hoplet-agent-linux-x64.tar.gz', label: 'x64 .tar.gz' },
  { name: 'hoplet-agent-linux-arm64.tar.gz', label: 'ARM64 .tar.gz' },
  { name: 'hoplet-agent.service', label: 'systemd unit' },
];

const rowCls =
  'grid grid-cols-[minmax(0,1fr)] gap-x-6 gap-y-1 px-4 py-3 sm:grid-cols-[minmax(0,1fr)_minmax(0,1.5fr)_minmax(0,1fr)] sm:items-center sm:px-5';

function FileLink({ name, label, state }: { name: string; label: string; state: LatestReleaseState }) {
  const file = releaseFile(state, name);
  if (!file.href) {
    return <span className="inline-flex min-h-11 items-center text-[14.5px] text-ash-400">{label} not available</span>;
  }
  return (
    <a
      href={file.href}
      title={name}
      aria-label={`Download ${name}`}
      className="inline-flex min-h-11 items-center gap-2 rounded-sm text-[14.5px] text-paper underline decoration-ink-600 underline-offset-4 hover:decoration-paper focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
    >
      {label}
      {file.size ? <span className="text-[13px] text-ash-400">{formatBytes(file.size)}</span> : null}
    </a>
  );
}

function Files({
  heading,
  files,
  state,
}: {
  heading: string;
  files: readonly { name: string; label: string }[];
  state: LatestReleaseState;
}) {
  return (
    <div className="grid min-w-0 grid-cols-[72px_minmax(0,1fr)] items-baseline sm:block">
      <span className="text-[13px] text-ash-400 sm:sr-only">{heading}</span>
      <div className="flex min-w-0 flex-wrap gap-x-5">
        {files.map((f) => (
          <FileLink key={f.name} name={f.name} label={f.label} state={state} />
        ))}
      </div>
    </div>
  );
}

export function FilesSection({
  releaseState,
  os,
  arch,
}: {
  releaseState: LatestReleaseState;
  os: ComputerOs;
  arch: DetectedArch;
}) {
  if (releaseState.status === 'unreleased') return null;
  const release = releaseState.status === 'ready' ? releaseState.release : null;
  const sums = releaseFile(releaseState, SHA256SUMS_ASSET);

  return (
    <section
      id="files"
      aria-labelledby="files-heading"
      className="scroll-mt-24 border-t border-ink-700 py-12 md:py-16"
    >
      <h2 id="files-heading" className={headingCls}>
        All files{release ? ` in v${release.version}` : ''}
      </h2>

      <div className="mt-7 divide-y divide-ink-800 overflow-hidden rounded-xl border border-ink-700 bg-ink-950">
        <div aria-hidden="true" className={cn(rowCls, 'hidden text-[13px] text-ash-400 sm:grid')}>
          <span>Platform</span>
          <span>Desktop app</span>
          <span>Command line</span>
        </div>
        {ROWS.map((row) => {
          const match = (a: { os: string; arch: string }) => a.os === row.os && a.arch === row.arch;
          const toFile = (a: { name: string; format: string }) => ({
            name: a.name,
            label: a.format === 'Installer (.exe)' ? '.exe' : a.format,
          });
          return (
            <div key={`${row.os}-${row.arch}`} className={cn(rowCls, match({ os, arch }) && 'bg-ink-850')}>
              <h3 className="text-[15px] font-medium text-paper">
                {OS_LABELS[row.os]} <span className="font-normal text-ash-300">{archLabel(row.os, row.arch)}</span>
              </h3>
              <Files heading="Desktop" files={DESKTOP_ASSETS.filter(match).map(toFile)} state={releaseState} />
              <Files heading="CLI" files={CLI_ASSETS.filter(match).map(toFile)} state={releaseState} />
            </div>
          );
        })}
        <div className={rowCls}>
          <h3 className="text-[15px] font-medium text-paper">
            Server <span className="font-normal text-ash-300">Linux only</span>
          </h3>
          {release ? (
            <div className="flex flex-wrap gap-x-5 sm:col-span-2">
              {serverArchiveAssets(release.version).map((a) => (
                <FileLink
                  key={a.name}
                  name={a.name}
                  label={`${a.archLabel.replace('Linux ', '')} .tar.gz`}
                  state={releaseState}
                />
              ))}
            </div>
          ) : (
            <a href={`${RELEASES_URL}/latest`} className={cn(linkCls, 'sm:col-span-2')}>
              See the release on GitHub
            </a>
          )}
        </div>
        {release && AGENT_FILES.some(({ name }) => release.assets[name]) && (
          <div className={rowCls}>
            <h3 className="text-[15px] font-medium text-paper">
              Machine agent <span className="font-normal text-ash-300">Linux only</span>
            </h3>
            <div className="flex flex-wrap gap-x-5 sm:col-span-2">
              {AGENT_FILES.map(({ name, label }) => (
                <FileLink key={name} name={name} label={label} state={releaseState} />
              ))}
            </div>
          </div>
        )}
      </div>

      <div className="mt-3 flex flex-wrap gap-x-6">
        {sums.href && (
          <a href={sums.href} className={linkCls}>
            SHA256SUMS
          </a>
        )}
        <a href={release?.htmlUrl ?? `${RELEASES_URL}/latest`} className={linkCls}>
          Release notes
        </a>
        <a href={RELEASES_URL} className={linkCls}>
          Older versions
        </a>
      </div>
    </section>
  );
}
