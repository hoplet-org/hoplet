import Link from 'next/link';
import { RigWordmark } from '@/components/rig-logo';
import { site } from '@/lib/site';

const columns = [
  {
    title: 'Product',
    links: [
      { href: '/download/', label: 'Download' },
      { href: '/changelog/', label: 'Changelog' },
      { href: '/docs/', label: 'Documentation' },
    ],
  },
  {
    title: 'Docs',
    links: [
      { href: '/docs/installation/', label: 'Install a server' },
      { href: '/docs/cli/', label: 'CLI' },
      { href: '/docs/mcp/', label: 'MCP server' },
    ],
  },
  {
    title: 'Project',
    links: [
      { href: site.repository, label: 'GitHub' },
      { href: `${site.repository}/blob/main/CONTRIBUTING.md`, label: 'Contributing' },
      { href: `${site.repository}/security/policy`, label: 'Security' },
      { href: `${site.repository}/blob/main/LICENSE`, label: 'License' },
    ],
  },
];

export function SiteFooter() {
  return (
    <footer className="border-t border-basalt-700 bg-basalt-950">
      <div className="mx-auto grid max-w-[1200px] gap-12 px-5 py-14 sm:px-8 md:grid-cols-[1.4fr_repeat(3,1fr)]">
        <div className="flex flex-col gap-4">
          <Link href="/" aria-label="Rig home" className="w-fit text-porcelain">
            <RigWordmark className="text-[17px]" />
          </Link>
          <p className="max-w-[30ch] text-[14px] leading-relaxed text-mist-400">
            Deploy apps and run databases on your own Linux server.
          </p>
        </div>
        {columns.map((c) => (
          <div key={c.title}>
            <h2 className="text-[13px] font-medium text-porcelain">{c.title}</h2>
            <ul className="mt-4 flex flex-col gap-2.5">
              {c.links.map((l) => (
                <li key={l.href}>
                  <a href={l.href} className="text-[14px] text-mist-400 transition-colors duration-150 hover:text-porcelain">
                    {l.label}
                  </a>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
      <div className="mx-auto max-w-[1200px] px-5 sm:px-8">
        <div className="flex flex-col gap-2 border-t border-basalt-800 py-6 text-[13px] text-mist-400 sm:flex-row sm:justify-between">
          <p>© 2026 Saurav K. Source-available under {site.license}.</p>
          <p className="tabular-nums">v{site.version}</p>
        </div>
      </div>
    </footer>
  );
}
