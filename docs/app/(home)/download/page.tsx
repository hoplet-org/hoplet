import type { Metadata } from 'next';
import Link from 'next/link';
import { ArrowRight } from 'lucide-react';
import { site } from '@/lib/site';
import { CopyCommand } from '@/components/site/copy-command';

export const metadata: Metadata = {
  title: 'Get Rig',
  description:
    'Build and install Rig from source on an x86_64 Linux server, then optionally add the CLI or build the desktop app.',
  alternates: { canonical: '/download/' },
};

const requirements = [
  ['System', 'x86_64 Linux with systemd'],
  ['Tested on', 'Debian 12+, Ubuntu 24.04+, Fedora 40+, RHEL 9+'],
  ['Containers', 'Podman 4.9+ (rootless works) or Docker'],
  ['Memory', '1 GB host RAM recommended (16.9 MiB measured for rig-server at idle; excludes Caddy, container runtime, and apps)'],
  ['Disk', '10 GB free'],
] as const;

function Block({
  id,
  title,
  status,
  children,
}: {
  id: string;
  title: string;
  status?: string;
  children: React.ReactNode;
}) {
  return (
    <section
      aria-labelledby={id}
      className="grid grid-cols-[minmax(0,1fr)] gap-6 border-t border-basalt-700 py-8 md:py-14 md:grid-cols-[220px_minmax(0,1fr)] md:gap-12"
    >
      <div className="flex min-w-0 flex-col gap-2">
        <h2 id={id} className="font-display text-[28px] leading-tight font-semibold tracking-[-0.01em] text-porcelain">
          {title}
        </h2>
        {status && (
          <span className="text-sm text-mist-300">
            {status}
          </span>
        )}
      </div>
      <div className="flex min-w-0 max-w-[58ch] flex-col gap-5">{children}</div>
    </section>
  );
}

const inlineCodeCls = 'font-mono text-[0.9em] text-porcelain break-words [overflow-wrap:anywhere]';

const linkCls =
  'group inline-flex w-fit items-center gap-1.5 rounded-sm text-[15px] font-medium text-porcelain underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft';

const secondaryLinkCls =
  'inline-flex w-fit items-center rounded-sm text-[15px] text-mist-300 underline-offset-4 hover:text-porcelain hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft';

export default function DownloadPage() {
  return (
    <div className="mx-auto w-full max-w-[1200px] px-5 py-10 sm:px-8 sm:py-20">
      <header className="flex max-w-[720px] flex-col gap-5">
        <h1 className="font-display text-[clamp(2.5rem,6vw,4rem)] leading-[1] font-semibold tracking-[-0.025em] text-porcelain">
          Get Rig
        </h1>
        <p className="text-[17px] leading-relaxed text-mist-300">
          Rig is available from source. Build the server package on your laptop, then install it on Linux.
          The browser dashboard comes with the server. The CLI and desktop app are optional.
        </p>
      </header>

      <div className="mt-9 sm:mt-14">
        <Block
          id="server"
          title="Server"
          status={site.publishedRelease ? `v${site.version}` : undefined}
        >
          <p className="text-[16px] leading-relaxed text-mist-300">
            You’ll need Git, Node.js, pnpm and Docker. For Podman, run{' '}
            <code className={inlineCodeCls}>export ENGINE=podman</code> before building.
            Replace <code className={inlineCodeCls}>you@your-server</code> with your SSH destination.
          </p>
          <div className="flex min-w-0 flex-col gap-3">
            <CopyCommand
              context="Build on your laptop"
              command={site.cloneAndPackageCommand}
              label="Copy build command"
            />
            <CopyCommand
              context="Upload from your laptop"
              command={site.uploadBundleCommand}
              label="Copy upload command"
            />
            <CopyCommand
              context="Install over SSH"
              command={site.serverInstallCommand}
              label="Copy server install command"
            />
          </div>
          <p className="text-[14px] leading-relaxed text-mist-400">
            <code className={inlineCodeCls}>install.sh</code> sets up rootless Podman or Docker with Caddy and prints a
            one-time setup token valid for 30 minutes. Open the printed URL in your browser to claim your server before
            the token expires.
          </p>
          <dl className="grid gap-px overflow-hidden rounded-lg border border-basalt-700 bg-basalt-700 text-[14px]">
            {requirements.map(([k, v]) => (
              <div
                key={k}
                className="grid grid-cols-1 gap-1.5 bg-basalt-950 px-4 py-3 sm:grid-cols-[120px_minmax(0,1fr)] sm:gap-4"
              >
                <dt className="text-mist-400">{k}</dt>
                <dd className="min-w-0 text-porcelain">{v}</dd>
              </div>
            ))}
          </dl>
          <div className="flex flex-wrap items-center gap-x-6 gap-y-3">
            <Link href={site.sourceInstallHref} className={linkCls}>
              Build from source guide
              <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden="true" />
            </Link>
            <Link href={site.claimServerHref} className={secondaryLinkCls}>
              Claim your server (30-min token)
            </Link>
          </div>
        </Block>

        <Block id="cli" title="CLI" status="Optional">
          <p className="text-[16px] leading-relaxed text-mist-300">
            The server installer already puts <code className={inlineCodeCls}>rig</code> on your server at{' '}
            <code className={inlineCodeCls}>/usr/local/bin/rig</code>. To deploy from your laptop or run{' '}
            <code className={inlineCodeCls}>rig up</code> on local folders, install it from your checkout with Cargo.
          </p>
          <CopyCommand
            context="On your laptop (inside the rig checkout)"
            command="cargo install --path crates/rig-cli"
            label="Copy CLI install command"
          />
          <p className="text-[14px] leading-relaxed text-mist-400">
            Point it at your server with <code className={inlineCodeCls}>rig login https://your-server</code>. The same
            binary also starts the stdio MCP server for coding agents when you run{' '}
            <code className={inlineCodeCls}>rig mcp</code>.
          </p>
          <Link href="/docs/cli/" className={linkCls}>
            CLI reference
            <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden="true" />
          </Link>
        </Block>

        <Block id="desktop" title="Desktop" status="Optional · build from source">
          <p className="text-[16px] leading-relaxed text-mist-300">
            A single-server setup needs no desktop app because the browser dashboard ships inside{' '}
            <code className={inlineCodeCls}>rig-server</code>. If you manage multiple servers on Linux, macOS, or
            Windows, build Rig Desktop locally from your checkout (signed installers are not published yet).
          </p>
          <CopyCommand
            context="On your laptop (inside the rig checkout)"
            command="pnpm --dir apps/desktop tauri:build"
            label="Copy desktop build command"
          />
          <a href={site.repository} className={linkCls}>
            View on GitHub
            <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden="true" />
          </a>
        </Block>
      </div>
    </div>
  );
}
