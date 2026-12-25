'use client';

import { useId, useState } from 'react';
import Link from 'next/link';
import { Command, TerminalFrame } from '@/components/ui/terminal';
import { CopyButton } from '@/components/site/copy-command';
import { RadioPicker } from '@/components/site/download/radio-picker';
import { ServerInstallCommands } from '@/components/site/server-install-commands';
import { headingCls, inlineLinkCls, linkCls } from '@/components/site/download/styles';
import {
  buildServerInstallCommand,
  SOURCE_CLONE_AND_PACKAGE,
  SOURCE_SERVER_INSTALL,
  SOURCE_UPLOAD_BUNDLE,
  type DetectedArch,
  type ServerAccess,
  type ServerEngine,
  INSTALLER_SOURCE_BASE,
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

export function ServerSection({
  releaseState,
  buildArch,
}: {
  releaseState: LatestReleaseState;
  buildArch: DetectedArch;
}) {
  const [engine, setEngine] = useState<ServerEngine>('auto');
  const [access, setAccess] = useState<ServerAccess>('ask');
  const [domain, setDomain] = useState('');
  const [copyFailed, setCopyFailed] = useState(false);
  const domainId = useId();
  const domainHelpId = useId();

  const { command, domainError, ready } = buildServerInstallCommand({ engine, access, domain });
  const isUnreleased = releaseState.status === 'unreleased';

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
        {isUnreleased
          ? 'Build Hoplet on your computer, copy it to your Linux server, and install it there. The bundle only runs on servers with the same type of CPU as the computer you build on.'
          : 'Run this over SSH. It installs Hoplet, its browser dashboard, Caddy for HTTPS, and a container engine if you need one.'}
      </p>

      <div className="mt-8 grid grid-cols-[minmax(0,1fr)] gap-10 lg:grid-cols-[minmax(0,1fr)_320px] lg:gap-14">
        <div className="flex min-w-0 flex-col gap-6">
          {isUnreleased ? (
            <ServerInstallCommands
              cloneAndPackageCommand={SOURCE_CLONE_AND_PACKAGE}
              uploadBundleCommand={SOURCE_UPLOAD_BUNDLE}
              serverInstallCommand={SOURCE_SERVER_INSTALL}
              buildArch={buildArch === 'arm64' ? 'arm64' : 'x64'}
            />
          ) : (
            <div className="flex min-w-0 flex-col gap-5">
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

              <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 text-[13px] text-ash-400">
                <a
                  href={`${INSTALLER_SOURCE_BASE}/install.sh`}
                  className="inline-flex min-h-11 items-center text-ash-300 underline underline-offset-4 hover:text-paper sm:min-h-8 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper"
                >
                  Read install.sh before running
                </a>
                {access === 'ask' && (
                  <span>The installer asks a few questions as it runs.</span>
                )}
              </div>
            </div>
          )}
          <p className="max-w-[62ch] text-[15px] leading-relaxed text-ash-300">
            When it finishes, it prints a dashboard address and a setup token that lasts 30 minutes.
            Open the address and{' '}
            <Link
              href="/docs/quickstart/#claim-the-server-and-create-the-owner-account"
              className={inlineLinkCls}
            >
              create your owner account
            </Link>
            .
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
