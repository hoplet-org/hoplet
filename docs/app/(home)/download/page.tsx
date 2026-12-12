import type { Metadata } from 'next';
import Link from 'next/link';
import { ArrowRight } from 'lucide-react';
import { site } from '@/lib/site';
import { CopyCommand } from '@/components/site/copy-command';

export const metadata: Metadata = {
  title: 'Download',
  description: 'Install Rig on a Linux server, then add the CLI or build the desktop app for your machine.',
  alternates: { canonical: '/download/' },
};

const requirements = [
  ['System', 'x86_64 Linux with systemd'],
  ['Tested on', 'Debian 12+, Ubuntu 24.04+, Fedora 40+, RHEL 9+'],
  ['Containers', 'Podman 4.9+ (rootless works) or Docker'],
  ['Memory', '1 GB minimum'],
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
    <section aria-labelledby={id} className="grid gap-6 border-t border-basalt-700 py-14 md:grid-cols-[220px_minmax(0,1fr)] md:gap-12">
      <div className="flex flex-col gap-2">
        <h2 id={id} className="font-display text-[28px] leading-tight font-semibold tracking-[-0.01em] text-porcelain">
          {title}
        </h2>
        {status && <span className="w-fit rounded border border-basalt-600 px-1.5 py-0.5 font-mono text-[11px] text-mist-400">{status}</span>}
      </div>
      <div className="flex min-w-0 max-w-[58ch] flex-col gap-5">{children}</div>
    </section>
  );
}

const linkCls =
  'group inline-flex w-fit items-center gap-1.5 text-[15px] font-medium text-porcelain underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft';

export default function DownloadPage() {
  return (
    <div className="mx-auto w-full max-w-[1200px] px-5 py-20 sm:px-8 sm:py-28">
      <header className="hero-in flex max-w-[720px] flex-col gap-5">
        <h1 className="font-display text-[clamp(2.5rem,6vw,4rem)] leading-[1] font-semibold tracking-[-0.025em] text-porcelain">
          Get Rig
        </h1>
        <p className="text-[17px] leading-relaxed text-mist-300">
          Start by installing <code className="font-mono text-[0.9em] text-porcelain">rig-server</code> on the Linux
          machine that will host your containers. Once it is up, you can run everything from its embedded dashboard,
          the <code className="font-mono text-[0.9em] text-porcelain">rig</code> CLI, or Rig Desktop.
        </p>
      </header>

      <div className="mt-16">
        <Block id="server" title="Server" status={`v${site.version}`}>
          <p className="text-[16px] leading-relaxed text-mist-300">
            Run the installer over SSH. It downloads the release tarball, verifies its SHA-256 checksum, sets up
            rootless Podman or Docker with Caddy, and prints a 30-minute one-time setup token so you can claim the
            server in your browser.
          </p>
          <CopyCommand command={site.installCommand} />
          <dl className="grid gap-px overflow-hidden rounded-lg border border-basalt-700 bg-basalt-700 text-[14px]">
            {requirements.map(([k, v]) => (
              <div key={k} className="grid grid-cols-[120px_minmax(0,1fr)] gap-4 bg-basalt-950 px-4 py-3">
                <dt className="text-mist-400">{k}</dt>
                <dd className="text-porcelain">{v}</dd>
              </div>
            ))}
          </dl>
          <Link href="/docs/installation/" className={linkCls}>
            Installation options
            <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden />
          </Link>
        </Block>

        <Block id="cli" title="CLI" status="optional">
          <p className="text-[16px] leading-relaxed text-mist-300">
            The installer already puts <code className="font-mono text-[0.9em] text-porcelain">rig</code> on your server
            at <code className="font-mono text-[0.9em] text-porcelain">/usr/local/bin/rig</code>. To deploy from your
            laptop or run <code className="font-mono text-[0.9em] text-porcelain">rig up</code> on local folders,
            install it from a checkout with Cargo.
          </p>
          <CopyCommand command="cargo install --path crates/rig-cli" label="Copy CLI install command" />
          <p className="text-[14px] leading-relaxed text-mist-400">
            Point it at your server with{' '}
            <code className="font-mono text-porcelain">rig login https://your-server</code>. The same binary also starts
            the stdio MCP server for coding agents when you run{' '}
            <code className="font-mono text-porcelain">rig mcp</code>.
          </p>
          <Link href="/docs/cli/" className={linkCls}>
            CLI reference
            <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden />
          </Link>
        </Block>

        <Block id="desktop" title="Desktop" status="build from source">
          <p className="text-[16px] leading-relaxed text-mist-300">
            Rig Desktop runs on Linux, macOS and Windows. Signed installers aren’t available yet. To build it locally,
            run this command from the root of the Rig repository.
          </p>
          <CopyCommand command="pnpm --dir apps/desktop tauri:build" label="Copy desktop build command" />
          <a href={site.repository} className={linkCls}>
            Repository on GitHub
            <ArrowRight className="size-4 transition-transform duration-150 group-hover:translate-x-0.5" aria-hidden />
          </a>
        </Block>
      </div>
    </div>
  );
}
