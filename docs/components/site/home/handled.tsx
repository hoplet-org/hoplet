import Link from 'next/link';
import {
  Activity,
  ArrowRight,
  Database,
  GitBranch,
  KeyRound,
  LockKeyhole,
  Users,
  Zap,
} from 'lucide-react';
import styles from './features.module.css';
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
    icon: Activity,
  },
  {
    title: 'Run a database and back it up',
    detail:
      'Add Postgres, MySQL, MariaDB, Redis or MongoDB to a project’s private network. Back it up on a schedule or whenever you like. Rig encrypts every backup on disk.',
    label: 'Terminal and rig.toml',
    evidence: [
      'rig db create db --project acme --engine postgres',
      'rig backup create acme/db --wait',
      'backups = { schedule = "daily", keep = 7 }',
    ],
    href: '/docs/platform/databases-and-backups/',
    linkLabel: 'Databases and backups',
    icon: Database,
  },
  {
    title: 'Serve it on the internet or just at home',
    detail:
      'Rig gets and renews certificates for public domains. Keep other apps on your LAN or tailnet, with HTTPS there too.',
    label: 'Terminal',
    evidence: [
      'rig domains add acme/web app.example.com',
      'rig domains add acme/admin nas.lan --tls internal --access lan',
    ],
    href: '/docs/platform/domains-and-networking/',
    linkLabel: 'Domains and HTTPS',
    icon: LockKeyhole,
  },
];

const otherCapabilities = [
  {
    title: 'Previews',
    detail:
      'Give previews a domain, then share a link to a branch or a local build. Each one deletes itself 7 days after its last deploy.',
    icon: GitBranch,
  },
  {
    title: 'Secrets',
    detail:
      'Keep API keys encrypted on the server. rig.toml only holds their names.',
    icon: KeyRound,
  },
  {
    title: 'Idle apps',
    detail:
      'Let staging sites sleep when nobody’s using them. The next visit wakes them.',
    icon: Zap,
  },
  {
    title: 'Team access',
    detail:
      'Let someone look without letting them deploy. The audit log shows who changed what.',
    icon: Users,
  },
];

export function Handled() {
  return (
    <div className={styles.sectionBand}>
      <Section labelledBy="handled-title">
        <SectionTitle id="handled-title" className="max-w-[20ch]">
          After the first deploy
        </SectionTitle>

        <ul className={styles.opsList}>
          {operationalPillars.map(({ title, detail, label, evidence, href, linkLabel, icon: Icon }) => (
            <li key={title} className={styles.opsRow}>
              <div className={styles.opsCopy}>
                <div className={styles.opsHeader}>
                  <Icon size={17} strokeWidth={1.7} aria-hidden="true" className={styles.opsIcon} />
                  <h3>{title}</h3>
                </div>
                <p className={styles.opsDetail}>{detail}</p>
                <Link href={href} className={styles.inlineLink}>
                  <span>{linkLabel}</span>
                  <ArrowRight size={13} aria-hidden="true" />
                </Link>
              </div>
              <div className={styles.opsEvidence}>
                <span className={styles.opsEvidenceLabel}>{label}</span>
                <pre className={styles.opsEvidenceCode}>
                  <code>{evidence.join('\n')}</code>
                </pre>
              </div>
            </li>
          ))}
        </ul>

        <dl className={styles.capabilities}>
          {otherCapabilities.map(({ title, detail, icon: Icon }) => (
            <div key={title} className={styles.capability}>
              <dt>
                <Icon size={16} strokeWidth={1.7} aria-hidden="true" />
                {title}
              </dt>
              <dd>{detail}</dd>
            </div>
          ))}
        </dl>
      </Section>
    </div>
  );
}
