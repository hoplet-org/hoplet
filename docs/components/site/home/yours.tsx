import Link from 'next/link';
import { ArrowRight, ArrowUpRight } from 'lucide-react';
import { site } from '@/lib/site';
import { Lede, Section, SectionTitle } from './section';

const exitPaths = [
  {
    title: 'Export to systemd (Podman Quadlets)',
    body: 'Generate standard .container, .network, and .volume unit files from rig.toml so systemd can run your services directly without Rig.',
    code: 'rig export quadlet --out ./quadlets',
    href: '/docs/cli/auth-and-contexts/#declarative-topology-rigtoml-v2',
    linkLabel: 'Quadlet export instructions',
  },
  {
    title: 'Move to another Linux server',
    body: (
      <>
        Download a passphrase-encrypted snapshot of your projects, databases, and secrets, then restore it on a new host. Secrets are{' '}
        <span className="whitespace-nowrap">re-encrypted</span> under the target server’s key.
      </>
    ),
    code: 'rig snapshot download',
    href: '/docs/cli/env-and-databases/#portable-server-snapshots-rig-snapshot',
    linkLabel: 'Snapshot migration docs',
  },
];

const linkCls =
  'group inline-flex min-h-[36px] items-center gap-1.5 font-mono text-[12.5px] text-porcelain transition-colors duration-150 hover:text-white focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft';

export function Yours() {
  const repoDisplay = site.repository.replace('https://', '');

  return (
    <div className="border-y border-basalt-700 bg-basalt-950">
      <Section labelledBy="yours-title">
        <div className="grid gap-12 lg:grid-cols-[minmax(0,0.85fr)_minmax(0,1.15fr)] lg:gap-16">
          <div className="flex flex-col gap-5 lg:sticky lg:top-28 lg:self-start">
            <SectionTitle id="yours-title">Keep your workloads if you uninstall</SectionTitle>
            <Lede>
              Uninstalling removes <code>rig-server</code> and detaches the dashboard route. It leaves your apps, databases and Caddy running and keeps your data on disk.
            </Lede>
            <div>
              <Link href="/docs/installation/#uninstall-zero-workload-downtime" className={linkCls}>
                Uninstall instructions
                <ArrowRight size={14} aria-hidden className="transition-transform duration-150 group-hover:translate-x-0.5" />
              </Link>
            </div>
          </div>

          <ul className="divide-y divide-basalt-700 border-y border-basalt-700">
            {exitPaths.map((item) => (
              <li key={item.title} className="flex min-w-0 flex-col gap-3 py-6 first:pt-5 last:pb-5 sm:py-7">
                <h3 className="font-display text-[20px] leading-snug font-semibold text-porcelain">
                  {item.title}
                </h3>
                <p className="max-w-[54ch] text-[15px] leading-relaxed text-mist-300">
                  {item.body}
                </p>
                <div className="mt-1 flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
                  <code className="min-w-0 font-mono text-[12.5px] text-mist-400 whitespace-pre-wrap [overflow-wrap:anywhere]">
                    {item.code}
                  </code>
                  <Link href={item.href} className={linkCls}>
                    {item.linkLabel}
                    <ArrowRight size={13} aria-hidden className="transition-transform duration-150 group-hover:translate-x-0.5" />
                  </Link>
                </div>
              </li>
            ))}

            <li className="flex min-w-0 flex-col gap-3 py-6 sm:py-7">
              <h3 className="font-display text-[20px] leading-snug font-semibold text-porcelain">
                Read the source
              </h3>
              <p className="max-w-[54ch] text-[15px] leading-relaxed text-mist-300">
                Rig’s source is public under {site.license}. Each release converts to Apache 2.0 two years after it ships.
              </p>
              <div className="mt-1">
                <a
                  href={site.repository}
                  target="_blank"
                  rel="noopener noreferrer"
                  className={linkCls}
                >
                  {repoDisplay}
                  <ArrowUpRight size={14} aria-hidden className="transition-transform duration-150 group-hover:-translate-y-0.5 group-hover:translate-x-0.5" />
                </a>
              </div>
            </li>
          </ul>
        </div>
      </Section>
    </div>
  );
}
