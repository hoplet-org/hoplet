'use client';

import { useId, useState, type KeyboardEvent } from 'react';
import Link from 'next/link';
import { ArrowRight } from 'lucide-react';
import { BorderBeam } from '@/components/ui/border-beam';
import { Command, TerminalFrame } from '@/components/ui/terminal';
import { CopyButton } from '@/components/site/copy-command';
import { ServerInstallCommands } from '@/components/site/server-install-commands';
import {
  buildServerInstallCommand,
  downloadUrl,
  serverArchiveAssets,
  SOURCE_CLONE_AND_PACKAGE,
  SOURCE_SERVER_INSTALL,
  SOURCE_UPLOAD_BUNDLE,
  formatBytes,
  type ServerAccess,
  type ServerEngine,
} from '@/lib/downloads';
import type { LatestReleaseState } from '@/lib/use-latest-release';
import { cn } from '@/lib/cn';

const requirements = [
  ['System', 'x86_64 or ARM64 Linux with systemd'],
  ['Supported', 'Debian 12+, Ubuntu 24.04+, Fedora 40+, RHEL 9+'],
  ['Containers', 'Podman 4.9+ or Docker'],
  ['Memory', '1 GB RAM recommended, plus room for your apps'],
  ['Disk', '10 GB free'],
  ['Ports', '80 and 443 open'],
] as const;

const ENGINE_OPTIONS: readonly { value: ServerEngine; label: string }[] = [
  { value: 'auto', label: 'Auto' },
  { value: 'podman', label: 'Podman' },
  { value: 'docker', label: 'Docker' },
];

const ACCESS_OPTIONS: readonly { value: ServerAccess; label: string }[] = [
  { value: 'ask', label: 'Ask me' },
  { value: 'domain', label: 'Domain (HTTPS)' },
  { value: 'tailscale', label: 'Tailscale' },
  { value: 'lan', label: 'LAN' },
];

const inlineCodeCls = 'font-mono text-[0.9em] text-paper break-words [overflow-wrap:anywhere]';

const primaryLinkCls =
  'group inline-flex min-h-11 w-fit items-center gap-1.5 rounded-sm text-[15px] font-medium text-paper underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper';

const secondaryLinkCls =
  'inline-flex min-h-11 w-fit items-center rounded-sm text-[15px] text-ash-300 underline-offset-4 hover:text-paper hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper';

function RadioPicker<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: readonly { value: T; label: string }[];
  value: T;
  onChange: (next: T) => void;
}) {
  const groupId = useId();

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const idx = options.findIndex((o) => o.value === value);
    let next = -1;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (idx + 1) % options.length;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (idx - 1 + options.length) % options.length;
    if (e.key === 'Home') next = 0;
    if (e.key === 'End') next = options.length - 1;
    if (next < 0) return;
    e.preventDefault();
    const target = options[next];
    onChange(target.value);
    document.getElementById(`${groupId}-${target.value}`)?.focus();
  }

  return (
    <div className="flex min-w-0 flex-col gap-2">
      <span id={`${groupId}-label`} className="text-[13px] font-medium text-ash-400">
        {label}
      </span>
      <div
        role="radiogroup"
        aria-labelledby={`${groupId}-label`}
        onKeyDown={onKeyDown}
        className="flex w-fit max-w-full flex-wrap gap-1 rounded-xl border border-ink-700 bg-ink-950 p-1"
      >
        {options.map((opt) => {
          const checked = opt.value === value;
          return (
            <button
              key={opt.value}
              id={`${groupId}-${opt.value}`}
              role="radio"
              type="button"
              aria-checked={checked}
              tabIndex={checked ? 0 : -1}
              onClick={() => onChange(opt.value)}
              className={cn(
                'min-h-11 rounded-lg px-3 text-[13.5px] font-medium transition-[background-color,color] duration-150 sm:min-h-9 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-paper',
                checked
                  ? 'bg-paper text-ink-950'
                  : 'text-ash-300 hover:bg-ink-850 hover:text-paper',
              )}
            >
              {opt.label}
            </button>
          );
        })}
      </div>
    </div>
  );
}

export function ServerSection({ releaseState }: { releaseState: LatestReleaseState }) {
  const [engine, setEngine] = useState<ServerEngine>('auto');
  const [access, setAccess] = useState<ServerAccess>('ask');
  const [domain, setDomain] = useState('');
  const [copyFailed, setCopyFailed] = useState(false);
  const domainId = useId();
  const domainHelpId = useId();

  const { command, domainError, ready } = buildServerInstallCommand({ engine, access, domain });
  const isUnreleased = releaseState.status === 'unreleased';
  const versionLabel =
    releaseState.status === 'ready' ? `v${releaseState.release.version}` : undefined;
  const serverArchives =
    releaseState.status === 'ready' ? serverArchiveAssets(releaseState.release.version) : [];

  return (
    <section
      id="server"
      aria-labelledby="server-heading"
      className="scroll-mt-24 grid grid-cols-[minmax(0,1fr)] gap-6 border-t border-ink-700 py-10 md:grid-cols-[220px_minmax(0,1fr)] md:gap-12 md:py-14"
    >
      <div className="flex min-w-0 flex-col gap-2">
        <h2
          id="server-heading"
          className="font-display text-[28px] leading-tight font-semibold tracking-[-0.015em] text-paper"
        >
          Server
        </h2>
        <p className="min-h-5 text-sm text-ash-300 tabular-nums">
          {versionLabel ? `Latest: ${versionLabel}` : isUnreleased ? 'Source build only' : 'Recommended'}
        </p>
      </div>

      <div className="flex min-w-0 max-w-[66ch] flex-col gap-6">
        {isUnreleased ? (
          <>
            <div
              role="status"
              className="rounded-xl border border-amber/35 bg-amber/10 px-4 py-3.5 text-[14.5px] leading-relaxed text-paper"
            >
              The first release is not out yet. Prebuilt installers are hidden until it ships, so build
              Hoplet from source on your laptop and copy it to your server.
            </div>
            <ServerInstallCommands
              cloneAndPackageCommand={SOURCE_CLONE_AND_PACKAGE}
              uploadBundleCommand={SOURCE_UPLOAD_BUNDLE}
              serverInstallCommand={SOURCE_SERVER_INSTALL}
            />
          </>
        ) : (
          <>
            <p className="text-[16px] leading-relaxed text-ash-300">
              Run this on your Linux server over SSH. It installs Hoplet, the browser dashboard, Caddy,
              and your container engine.
            </p>

            <div className="flex flex-col gap-4 rounded-2xl border border-ink-700 bg-ink-900/60 p-4 sm:p-5">
              <div className="flex flex-wrap items-end gap-4">
                <RadioPicker
                  label="Container engine"
                  options={ENGINE_OPTIONS}
                  value={engine}
                  onChange={setEngine}
                />
                <RadioPicker
                  label="Dashboard access"
                  options={ACCESS_OPTIONS}
                  value={access}
                  onChange={setAccess}
                />
              </div>

              {access === 'domain' && (
                <div className="flex flex-col gap-1.5">
                  <label htmlFor={domainId} className="text-[13.5px] font-medium text-paper">
                    Dashboard domain
                  </label>
                  <input
                    id={domainId}
                    type="text"
                    inputMode="url"
                    autoComplete="off"
                    spellCheck={false}
                    value={domain}
                    onChange={(e) => setDomain(e.target.value)}
                    placeholder="hoplet.example.com"
                    aria-invalid={domainError !== null}
                    aria-describedby={domainHelpId}
                    className="min-h-11 w-full max-w-sm rounded-lg border border-ink-600 bg-ink-950 px-3.5 text-[15px] text-paper placeholder:text-ash-400/70 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-paper"
                  />
                  <p
                    id={domainHelpId}
                    className={cn(
                      'text-[13px] leading-relaxed',
                      domainError ? 'text-amber' : 'text-ash-400',
                    )}
                    role={domainError ? 'alert' : undefined}
                  >
                    {domainError ??
                      'Point this domain at your server IP before running the installer. Only plain hostname characters are accepted.'}
                  </p>
                </div>
              )}

              <div className="relative overflow-hidden rounded-[13px]">
                <TerminalFrame
                  title="On your Linux server"
                  action={
                    ready ? (
                      <CopyButton
                        text={command}
                        label="Copy server install command"
                        onFail={setCopyFailed}
                      />
                    ) : (
                      <span className="inline-flex min-h-9 items-center px-2.5 text-[12.5px] text-ash-400">
                        Enter domain
                      </span>
                    )
                  }
                >
                  <pre>
                    <code className="select-all">
                      <span className="terminal-cmd">
                        <b aria-hidden="true" className="select-none">$ </b>
                        <Command text={command} />
                      </span>
                    </code>
                  </pre>
                  {copyFailed && (
                    <p className="border-t border-amber/30 bg-amber/10 px-4 py-2 text-[13px] leading-snug text-amber">
                      Copy failed. Select the command manually.
                    </p>
                  )}
                </TerminalFrame>
                <BorderBeam size={140} duration={10} />
              </div>

              <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 text-[13px] text-ash-400">
                <a
                  href="/install.sh"
                  className="inline-flex min-h-11 items-center text-ash-300 underline underline-offset-4 hover:text-paper sm:min-h-8 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
                >
                  Read install.sh before running
                </a>
                {access === 'ask' && (
                  <span>Opens an interactive setup wizard in your terminal.</span>
                )}
              </div>
            </div>

            {serverArchives.length > 0 && (
              <div className="flex flex-col gap-2 text-[13.5px] text-ash-400">
                <p>Server release archives ({versionLabel}):</p>
                <ul className="flex flex-col divide-y divide-ink-800 rounded-xl border border-ink-700 bg-ink-950">
                  {serverArchives.map((archive) => {
                    const meta =
                      releaseState.status === 'ready'
                        ? releaseState.release.assets[archive.name]
                        : undefined;
                    const href = meta?.url ?? downloadUrl(archive.name);
                    return (
                      <li
                        key={archive.name}
                        className="grid grid-cols-1 gap-2 px-4 py-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center sm:gap-4"
                      >
                        <div className="min-w-0">
                          <span className="block text-[14px] text-paper">{archive.archLabel}</span>
                          <span className="block font-mono text-[12px] text-ash-400 break-words [overflow-wrap:anywhere]">
                            {archive.name}
                          </span>
                        </div>
                        <div className="flex items-center justify-between gap-4 sm:justify-end">
                          <span className="text-[13px] text-ash-400 tabular-nums sm:min-w-[4.5rem] sm:text-right">
                            {meta ? formatBytes(meta.size) : ''}
                          </span>
                          <a
                            href={href}
                            className="inline-flex min-h-11 items-center text-[13.5px] font-medium text-paper underline underline-offset-4 hover:opacity-80 sm:min-h-8"
                          >
                            Download
                          </a>
                        </div>
                      </li>
                    );
                  })}
                </ul>
              </div>
            )}
          </>
        )}

        <div className="flex flex-col gap-2 text-[14.5px] leading-relaxed text-ash-300">
          <h3 className="text-[15px] font-semibold text-paper">What happens next</h3>
          <p>
            The installer finishes by printing a dashboard URL and a one-time setup token that lasts
            30 minutes. Open that URL and create your owner account before it expires.
          </p>
          <p className="text-[14px] text-ash-400">
            macOS and Windows cannot host <code className={inlineCodeCls}>hoplet-server</code> (it needs
            Linux and systemd). Use the CLI or Desktop app on those systems to manage a remote server.
          </p>
        </div>

        <dl className="grid gap-px overflow-hidden rounded-xl border border-ink-700 bg-ink-700 text-[14px]">
          {requirements.map(([k, v]) => (
            <div
              key={k}
              className="grid grid-cols-1 gap-1 bg-ink-950 px-4 py-3 sm:grid-cols-[120px_minmax(0,1fr)] sm:gap-4"
            >
              <dt className="text-ash-400">{k}</dt>
              <dd className="min-w-0 text-paper">{v}</dd>
            </div>
          ))}
        </dl>

        <div className="flex flex-wrap items-center gap-x-6 gap-y-1">
          <Link href="/docs/quickstart/#claim-the-server-and-create-the-owner-account" className={primaryLinkCls}>
            Claim your server
            <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden="true" />
          </Link>
          <Link href="/docs/operations/upgrade-and-uninstall/#upgrade-the-server" className={secondaryLinkCls}>
            Upgrade
          </Link>
          <Link href="/docs/operations/upgrade-and-uninstall/#uninstall-the-server" className={secondaryLinkCls}>
            Uninstall
          </Link>
          <Link href="/docs/installation/#build-and-install-from-source" className={secondaryLinkCls}>
            Build from source
          </Link>
        </div>
      </div>
    </section>
  );
}
