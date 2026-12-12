import { site } from '@/lib/site';
import { Binary, Database, Globe } from 'lucide-react';
import { Section, SectionTitle } from './section';

const parts = [
  { name: 'rig-server', icon: Binary, note: 'One Rust binary serves the dashboard and API. On a small VPS, you can build images on your laptop to leave more memory for your apps.' },
  { name: 'SQLite', icon: Database, note: 'Rig keeps project settings and deployment history in a local SQLite file. You don’t need a separate database to run Rig.' },
  { name: 'Caddy', icon: Globe, note: 'When you add a domain, Rig updates the routes in Caddy. You can leave the Caddyfile alone.' },
];

export function Light() {
  return (
    <Section id="memory" labelledBy="light-title" className="pt-0 pb-0 scroll-mt-24">
      <SectionTitle id="light-title">How much RAM does Rig use?</SectionTitle>
      <div className="mt-8 flex flex-wrap items-center gap-x-14 gap-y-4">
        <p className="font-display text-6xl font-semibold tracking-tight tabular-nums">16.9 MiB</p>
        <p className="max-w-[58ch] leading-relaxed text-mist-300">
          That’s the resident memory of <code>rig-server</code> at idle after a fresh start in our{' '}
          <a className="text-porcelain underline underline-offset-4" href={`${site.repository}/blob/main/docs/performance-optimization-2026-11-24.md`}>Linux benchmark</a>.
          Caddy, the container engine and your workloads use additional memory.
        </p>
      </div>
      <div className="mt-10 grid gap-8 sm:grid-cols-3">
        {parts.map(({ name, icon: Icon, note }) => (
          <div key={name} className="group border-t border-basalt-700 pt-6 transition-colors hover:border-mulberry">
            <Icon aria-hidden className="mb-5 text-mist-300 transition-transform group-hover:-translate-y-1" />
            <h3 className="font-display text-2xl font-semibold">{name}</h3>
            <p className="mt-2 text-[15px] leading-relaxed text-mist-300">{note}</p>
          </div>
        ))}
      </div>
    </Section>
  );
}
