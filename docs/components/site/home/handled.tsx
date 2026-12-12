import { Lede, Section, SectionTitle } from './section';

const items = [
  { t: 'Domains and HTTPS', d: 'Add a domain, get a certificate. Internal CA for LAN, Tailscale certs for your tailnet.' },
  { t: 'Deploys without downtime', d: 'The new release has to pass its health check before traffic moves. The old one stays for rollback.' },
  { t: 'Databases and backups', d: 'Five engines, scheduled encrypted backups, restore from the dashboard.' },
  { t: 'Preview environments', d: 'Give a branch or a local build its own URL. It expires on its own.' },
  { t: 'Secrets', d: 'A per-project vault. rig.toml refers to secrets by name, never by value.' },
  { t: 'Server snapshots', d: 'Export the whole server to one file, optionally passphrase-encrypted, and restore it elsewhere.' },
  { t: 'Metrics and alerts', d: 'CPU, memory, disk and network per app. Crashes and out-of-memory kills send a signed webhook.' },
  { t: 'Idle apps', d: 'Apps nobody is using can stop and start again on the next request.' },
  { t: 'People and roles', d: 'Viewer, developer, admin and owner. Two-factor sign-in and an audit log.' },
];

export function Handled() {
  return (
    <Section labelledBy="handled-title" className="py-28 sm:py-36">
      <div className="flex flex-col gap-6">
        <SectionTitle id="handled-title" className="max-w-[20ch]">The chores you’d otherwise script yourself.</SectionTitle>
        <Lede>Built in, configured from the same screen as your apps.</Lede>
      </div>
      <dl className="mt-14 grid gap-x-12 border-t border-basalt-700 sm:grid-cols-2 lg:grid-cols-3">
        {items.map((i) => (
          <div key={i.t} className="border-b border-basalt-700 py-7">
            <dt className="text-[16px] font-medium text-porcelain">{i.t}</dt>
            <dd className="mt-2 text-[15px] leading-relaxed text-mist-300">{i.d}</dd>
          </div>
        ))}
      </dl>
    </Section>
  );
}
