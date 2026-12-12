import { site } from '@/lib/site';
import { Lede, Section, SectionTitle } from './section';

const points = [
  {
    title: 'Bring over existing containers',
    body: 'Rig can adopt containers from Docker, Coolify or Dokploy. A dry run shows what would change. Your volumes stay where they are.',
    code: 'rig adopt --node prod --dry-run',
  },
  {
    title: 'Run services with systemd',
    body: 'Export Podman Quadlet files for the containers you adopt. You can then run them under systemd without Rig.',
    code: 'rig adopt --dry-run --export-quadlets ./quadlets',
  },
  {
    title: 'Move to a new VPS',
    body: 'Restore a snapshot on the new server. Rig re-encrypts your secrets with that server’s key.',
    code: 'rig snapshot download',
  },
  {
    title: 'Read the source',
    body: `Rig’s source is on GitHub under ${site.license}. Each release converts to Apache 2.0 two years after it ships.`,
    code: site.repository.replace('https://', ''),
  },
];

export function Yours() {
  return (
    <div className="border-y border-basalt-700 bg-basalt-950">
      <Section labelledBy="yours-title">
        <div className="grid gap-12 lg:grid-cols-[minmax(0,0.8fr)_minmax(0,1.2fr)] lg:gap-20">
          <div className="flex flex-col gap-5 lg:sticky lg:top-28 lg:self-start">
            <SectionTitle id="yours-title">What if you stop using Rig?</SectionTitle>
            <Lede>
              The uninstaller leaves your containers running and Caddy serving their domains. It also leaves your data on disk in case you want to reinstall.
            </Lede>
          </div>
          <ul className="grid gap-px overflow-hidden rounded-xl border border-basalt-700 bg-basalt-700 sm:grid-cols-2">
            {points.map((p) => (
              <li key={p.title} className="flex flex-col gap-3 bg-basalt-950 p-6 sm:p-7">
                <h3 className="font-display text-[19px] leading-snug font-semibold text-porcelain">{p.title}</h3>
                <p className="text-[15px] leading-relaxed text-mist-300">{p.body}</p>
                <code className="mt-auto block break-all pt-2 font-mono text-[12px] text-mist-400">{p.code}</code>
              </li>
            ))}
          </ul>
        </div>
      </Section>
    </div>
  );
}
