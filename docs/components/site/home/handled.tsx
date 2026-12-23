import Link from 'next/link';
import { Section, SectionTitle } from './section';

const operationalPillars = [
  {
    title: 'Find out why an app stopped',
    detail:
      'See the reason for the last crash and memory use before it. Get a Slack or Discord message when it happens.',
    label: 'Example alert',
    evidence: [
      'web crashed and was restarted',
      'ran out of memory (limit 512 MB)',
      'event: app.crashed',
    ],
    href: '/docs/operations/troubleshooting/#the-app-ran-out-of-memory',
    linkLabel: 'Fix a crashing app',
  },
  {
    title: 'Run a database and back it up',
    detail:
      'Add Postgres, MySQL, MariaDB, Redis or MongoDB to a project’s private network. Back it up on a schedule or whenever you like. Hoplet encrypts every backup on disk.',
    label: 'Terminal and hoplet.toml',
    evidence: [
      'hoplet db create db --project acme --engine postgres',
      'hoplet backup create acme/db --wait',
      'backups = { schedule = "daily", keep = 7 }',
    ],
    href: '/docs/platform/databases-and-backups/',
    linkLabel: 'Databases and backups',
  },
  {
    title: 'Serve it on the internet or just at home',
    detail:
      'Hoplet gets and renews certificates for public domains. Keep other apps on your LAN or tailnet, with HTTPS there too.',
    label: 'Terminal',
    evidence: [
      'hoplet domains add acme/web app.example.com',
      'hoplet domains add acme/admin nas.lan --tls internal --access lan',
    ],
    href: '/docs/platform/domains-and-networking/',
    linkLabel: 'Domains and HTTPS',
  },
];

const otherCapabilities = [
  {
    title: 'Previews',
    detail:
      'Give previews a domain, then share a link to a branch or a local build. Each one deletes itself 7 days after its last deploy.',
  },
  {
    title: 'Secrets',
    detail:
      'Keep API keys encrypted on the server. hoplet.toml only holds their names.',
  },
  {
    title: 'Idle apps',
    detail:
      'Let staging sites sleep when nobody’s using them. The next visit wakes them.',
  },
  {
    title: 'Team access',
    detail:
      'Let someone look without letting them deploy. The audit log shows who changed what.',
  },
];

export function Handled() {
  return (
    <Section id="operate" labelledBy="handled-title">
      <SectionTitle id="handled-title">After the first deploy</SectionTitle>
      <ul className="ops">
        {operationalPillars.map(({ title, detail, label, evidence, href, linkLabel }) => (
          <li key={title}>
            <div>
              <h3>{title}</h3>
              <p>{detail}</p>
              <Link href={href}>{linkLabel}</Link>
            </div>
            <figure>
              <figcaption>{label}</figcaption>
              <pre>
                <code>{evidence.join('\n')}</code>
              </pre>
            </figure>
          </li>
        ))}
      </ul>
      <dl className="also">
        {otherCapabilities.map(({ title, detail }) => (
          <div key={title}>
            <dt>{title}</dt>
            <dd>{detail}</dd>
          </div>
        ))}
      </dl>
    </Section>
  );
}
