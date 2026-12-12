import { site } from '@/lib/site';
import { Lede, Section, SectionTitle } from './section';

const points = [
  {
    title: 'Come in from Coolify or Dokploy',
    body: 'rig adopt finds containers already running on the server, shows the config it would write, and moves them in. Volumes stay where they are. If the new container fails its health check, the old one comes back.',
    code: 'rig adopt --node prod --dry-run',
  },
  {
    title: 'Keep the config in plain files',
    body: 'A project is a rig.toml in your repository. Adopted containers can also be written out as Podman Quadlet units that systemd runs on its own.',
    code: 'rig adopt --dry-run --export-quadlets ./quadlets',
  },
  {
    title: 'Move the whole server',
    body: 'A snapshot carries projects, settings and secrets to another machine, optionally sealed with a passphrase you choose.',
    code: 'Settings → Snapshots → Export',
  },
  {
    title: 'Read every line',
    body: `The source is public under ${site.license}. Each release becomes Apache 2.0 two years after it ships.`,
    code: site.repository.replace('https://', ''),
  },
];

export function Yours() {
  return (
    <div className="border-y border-basalt-700 bg-basalt-950">
      <Section labelledBy="yours-title" className="py-28 sm:py-36">
        <div className="grid gap-12 lg:grid-cols-[minmax(0,0.8fr)_minmax(0,1.2fr)] lg:gap-20">
          <div className="flex flex-col gap-5 lg:sticky lg:top-28 lg:self-start">
            <SectionTitle id="yours-title">Your setup stays yours.</SectionTitle>
            <Lede>
              Rig runs on your server and keeps its state in one SQLite file next to it. Getting in is easy, and so is
              getting out.
            </Lede>
          </div>
          <ul className="grid gap-px overflow-hidden rounded-xl border border-basalt-700 bg-basalt-700 sm:grid-cols-2">
            {points.map((p) => (
              <li key={p.title} className="flex flex-col gap-3 bg-basalt-950 p-6 sm:p-7">
                <h3 className="font-display text-[19px] leading-snug font-semibold text-porcelain">{p.title}</h3>
                <p className="text-[15px] leading-relaxed text-mist-300">{p.body}</p>
                <code className="mt-auto block truncate pt-2 font-mono text-[12px] text-mist-400">{p.code}</code>
              </li>
            ))}
          </ul>
        </div>
      </Section>
    </div>
  );
}
