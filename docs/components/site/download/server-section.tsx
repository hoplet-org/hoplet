'use client';

import { useId, useState } from 'react';
import Link from 'next/link';
import { ChevronDown } from 'lucide-react';
import { Command, TerminalFrame } from '@/components/ui/terminal';
import { CopyButton } from '@/components/site/copy-command';
import { RadioPicker } from '@/components/site/download/radio-picker';
import { channelOf } from '@/components/site/download/release-files';
import { headingCls, inlineLinkCls, linkCls } from '@/components/site/download/styles';
import {
  buildServerInstallCommand,
  installerSourceUrl,
  PRERELEASE_VERSION,
  type InstallMode,
  type ServerAccess,
  type ServerEngine,
} from '@/lib/downloads';
import type { LatestReleaseState } from '@/lib/use-latest-release';

const requirements = [
  ['System', 'x86_64 or ARM64 Linux with systemd'],
  ['Supported', 'Debian 12+, Ubuntu 24.04+, Fedora 40+, RHEL 9+'],
  ['Containers', 'Podman 4.9+ or Docker'],
  ['Memory', '1 GB RAM recommended, plus room for your apps'],
  ['Disk', '10 GB free'],
  ['Ports', '80 and 443 open'],
] as const;

const MODE_OPTIONS: readonly { value: InstallMode; label: string }[] = [
  { value: 'interactive', label: 'Interactive' },
  { value: 'unattended', label: 'Unattended' },
];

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
  { value: 'local', label: 'SSH only' },
];

// Unattended has no questions to ask, so every access choice must be explicit.
const UNATTENDED_ACCESS_OPTIONS = ACCESS_OPTIONS.filter((o) => o.value !== 'ask');

const summaryCls =
  'flex min-h-11 cursor-pointer list-none items-center gap-2 rounded-sm text-[14.5px] text-ash-300 hover:text-paper focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper [&::-webkit-details-marker]:hidden';

export function ServerSection({ releaseState }: { releaseState: LatestReleaseState }) {
  const [mode, setMode] = useState<InstallMode>('interactive');
  const [engine, setEngine] = useState<ServerEngine>('auto');
  const [access, setAccess] = useState<ServerAccess>('ask');
  const [domain, setDomain] = useState('');
  const [headless, setHeadless] = useState(false);
  const [copyFailed, setCopyFailed] = useState(false);
  const domainId = useId();
  const domainHelpId = useId();
  const headlessId = useId();

  const channel = channelOf(releaseState);
  const { command, error } = buildServerInstallCommand({ channel, mode, engine, access, domain, headless });
  const unattended = mode === 'unattended';

  return (
    <section
      id="server"
      aria-labelledby="server-heading"
      className="scroll-mt-24 border-t border-ink-700 py-12 md:py-16"
    >
      <h2 id="server-heading" className={headingCls}>
        On your server
      </h2>
      <p className="mt-3 max-w-[60ch] text-[16px] leading-relaxed text-ash-300">
        {headless
          ? 'Headless installs the API without the browser dashboard. Manage the server with the CLI or Hoplet Desktop.'
          : 'Linux only, over SSH. It installs Hoplet, its browser dashboard, Caddy for HTTPS, and a container engine if you need one.'}
        {channel === 'prerelease' && ` Until a stable release is out, this installs prerelease v${PRERELEASE_VERSION}.`}
      </p>

      <div className="mt-8 grid grid-cols-[minmax(0,1fr)] gap-10 lg:grid-cols-[minmax(0,1fr)_320px] lg:gap-14">
        <div className="flex min-w-0 flex-col gap-6">
          <div className="flex min-w-0 flex-col gap-5">
            <div className="flex flex-wrap items-end gap-4">
              <RadioPicker label="Install mode" options={MODE_OPTIONS} value={mode} onChange={setMode} />
              <RadioPicker label="Container engine" options={ENGINE_OPTIONS} value={engine} onChange={setEngine} />
              <RadioPicker<ServerAccess>
                label={headless ? 'Access' : 'Dashboard access'}
                options={unattended ? UNATTENDED_ACCESS_OPTIONS : ACCESS_OPTIONS}
                value={access}
                onChange={setAccess}
              />
            </div>
            <p className="text-[13.5px] leading-relaxed text-ash-400">
              {unattended
                ? 'No questions asked. Pick how people reach the server; the command does not guess.'
                : 'The installer asks a few questions as it runs.'}
            </p>

            {access === 'local' && (
              <p className="text-sm text-ash-300">
                Keep the SSH tunnel open while using Hoplet at http://127.0.0.1:7460.
                Run <code>ssh -L 7460:127.0.0.1:7460 you@your-server</code> on your computer.
              </p>
            )}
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
                  aria-invalid={error !== null}
                  aria-describedby={domainHelpId}
                  className="min-h-11 w-full max-w-sm rounded-lg border border-ink-600 bg-ink-950 px-3.5 text-[15px] text-paper placeholder:text-ash-400/70 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-paper"
                />
                <p id={domainHelpId} className="text-[13px] leading-relaxed text-ash-400">
                  Point this domain at your server IP before running the installer. Only plain hostname characters are accepted.
                </p>
              </div>
            )}

            <details className="group">
              <summary className={summaryCls}>
                <ChevronDown className="size-4 shrink-0 transition-transform duration-150 group-open:rotate-180" aria-hidden="true" />
                Advanced
              </summary>
              <div className="mt-3 flex flex-col gap-2 border-l border-ink-700 pl-4">
                <label htmlFor={headlessId} className="flex min-h-11 cursor-pointer items-center gap-3 text-[14.5px] text-paper">
                  <input
                    id={headlessId}
                    type="checkbox"
                    checked={headless}
                    onChange={(e) => setHeadless(e.target.checked)}
                    className="size-4 accent-paper focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
                  />
                  Headless: API only, no browser dashboard
                </label>
              </div>
            </details>

            <TerminalFrame
              title="On your Linux server"
              action={
                command ? (
                  <CopyButton text={command} label="Copy server install command" onFail={setCopyFailed} />
                ) : (
                  <span className="inline-flex min-h-9 items-center px-2.5 text-[12.5px] text-ash-400">Not ready</span>
                )
              }
            >
              <pre>
                <code className="select-all">
                  {command ? (
                    <span className="terminal-cmd">
                      <b aria-hidden="true" className="select-none">$ </b>
                      <Command text={command} />
                    </span>
                  ) : (
                    <span className="block px-4 py-3 text-ash-400">Finish the choices above to get the command.</span>
                  )}
                </code>
              </pre>
              {copyFailed && (
                <p className="border-t border-amber/30 bg-amber/10 px-4 py-2 text-[13px] leading-snug text-amber">
                  Copy failed. Select the command manually.
                </p>
              )}
            </TerminalFrame>
            {error && (
              <p role="alert" className="text-[13px] leading-relaxed text-amber">
                {error}
              </p>
            )}

            <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 text-[13px] text-ash-400">
              <p>
                Connect with <code className="font-mono text-paper">ssh you@your-server</code>, then run it there.
              </p>
              <a
                href={installerSourceUrl('install.sh', channel)}
                className="inline-flex min-h-11 items-center text-ash-300 underline underline-offset-4 hover:text-paper sm:min-h-8 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
              >
                Read install.sh before running
              </a>
            </div>
          </div>

          <p className="max-w-[62ch] text-[15px] leading-relaxed text-ash-300">
            {headless ? (
              <>
                When it finishes, it prints an API address and a setup token that lasts 30 minutes. Sign in from the
                CLI with that token, as in the{' '}
                <Link href="/docs/cli/auth-and-contexts/" className={inlineLinkCls}>
                  CLI sign-in guide
                </Link>
                .
              </>
            ) : (
              <>
                When it finishes, it prints a dashboard address and a setup token that lasts 30 minutes. Open the address
                and{' '}
                <Link
                  href="/docs/quickstart/#claim-the-server-and-create-the-owner-account"
                  className={inlineLinkCls}
                >
                  create your owner account
                </Link>
                .
              </>
            )}
          </p>
        </div>

        <div className="min-w-0">
          <h3 className="text-[15px] font-semibold text-paper">What the server needs</h3>
          <dl className="mt-3 flex flex-col gap-3 text-[14.5px] leading-snug">
            {requirements.map(([k, v]) => (
              <div key={k} className="grid grid-cols-[92px_minmax(0,1fr)] gap-3">
                <dt className="text-ash-400">{k}</dt>
                <dd className="text-paper">{v}</dd>
              </div>
            ))}
          </dl>
          <div className="mt-4 flex flex-wrap gap-x-5">
            <Link href="/docs/operations/upgrade-and-uninstall/#upgrade-the-server" className={linkCls}>
              Upgrade
            </Link>
            <Link href="/docs/operations/upgrade-and-uninstall/#uninstall-the-server" className={linkCls}>
              Uninstall
            </Link>
            <Link href="/docs/installation/#build-and-install-from-source" className={linkCls}>
              Build from source
            </Link>
          </div>
        </div>
      </div>
    </section>
  );
}
