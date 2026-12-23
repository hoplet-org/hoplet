import Link from 'next/link';
import { HopletWordmark } from '@/components/hoplet-logo';
import { site } from '@/lib/site';

const columns = [
  {
    title: 'Product',
    links: [
      { href: '/download/', label: 'Get Hoplet' },
      { href: '/changelog/', label: 'Changelog' },
      { href: '/docs/', label: 'Documentation' },
    ],
  },
  {
    title: 'Docs',
    links: [
      { href: '/docs/installation/#build-and-install-from-source', label: 'Build from source' },
      { href: '/docs/quickstart/', label: 'Quickstart' },
      { href: '/docs/cli/', label: 'CLI' },
      { href: '/docs/mcp/', label: 'Coding agents' },
      { href: '/llms.txt', label: 'llms.txt' },
    ],
  },
  {
    title: 'Project',
    links: [
      { href: site.repository, label: 'GitHub' },
      { href: `${site.repository}/blob/main/CONTRIBUTING.md`, label: 'Contributing' },
      { href: `${site.repository}/security/policy`, label: 'Security' },
    ],
  },
];

const footerLinkCls =
  'rounded-sm text-[14px] text-ash-400 transition-colors duration-150 hover:text-paper focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper';

export function SiteFooter() {
  return (
    <footer className="border-t border-ink-700 bg-ink-950">
      <div className="mx-auto grid max-w-[1200px] gap-12 px-5 py-14 sm:px-8 md:grid-cols-[1.4fr_repeat(3,1fr)]">
        <div className="flex flex-col gap-4">
          <Link
            href="/"
            aria-label="Hoplet home"
            className="w-fit rounded-sm text-paper focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper"
          >
            <HopletWordmark className="text-[24px]" />
          </Link>
          <p className="max-w-[30ch] text-[14px] leading-relaxed text-ash-400">
            A light, fast way to run apps and databases on your own Linux server.
          </p>
        </div>
        {columns.map((c) => (
          <div key={c.title}>
            <h2 className="text-[13px] font-medium text-paper">{c.title}</h2>
            <ul className="mt-4 flex flex-col gap-2.5">
              {c.links.map((l) => (
                <li key={l.href}>
                  {l.href.endsWith('/') || l.href.startsWith('/docs/') ? (
                    <Link href={l.href} className={footerLinkCls}>
                      {l.label}
                    </Link>
                  ) : (
                    <a href={l.href} className={footerLinkCls}>
                      {l.label}
                    </a>
                  )}
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
      <div className="mx-auto max-w-[1200px] px-5 sm:px-8">
        <div className="flex flex-col gap-2 border-t border-ink-800 py-6 text-[13px] text-ash-400 sm:flex-row sm:justify-between">
          <p>© 2026 Saurav K.</p>
          <p className="tabular-nums">{site.publishedRelease ? `v${site.version}` : 'Unreleased'}</p>
        </div>
      </div>
    </footer>
  );
}
