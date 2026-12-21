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
      'Inspect memory usage around a crash and receive a webhook when Linux kills a container for hitting its memory cap.',
    label: 'Example crash event',
    evidence: [
      'acme/web · exit 137 · oom_killed=true',
      'ran out of memory (limit 512 MB)',
      'alert webhook delivered (app_crashed)',
    ],
    href: '/docs/operations/troubleshooting/#app-crashes-with-ran-out-of-memory-limit-512-mb',
    linkLabel: 'Memory & crash troubleshooting',
    icon: Activity,
  },
  {
    title: 'Databases and encrypted backups',
    detail:
      'Run Postgres, MySQL, MariaDB, Redis, or MongoDB on your project’s private network. Scheduled backups are encrypted on disk and ready to download.',
    label: 'Managed database',
    evidence: [
      'postgres:16 · reachable as db:5432',
      'pg_dump · encrypted at rest on disk',
      'rig backup create acme/db --wait',
    ],
    href: '/docs/platform/databases-and-backups/',
    linkLabel: 'Databases & backups',
    icon: Database,
  },
  {
    title: 'HTTPS on public and private networks',
    detail:
      'Caddy renews Let’s Encrypt certificates for public domains. On a LAN or homelab, use an internal certificate authority or Tailscale TLS.',
    label: 'Reverse proxy (Caddy)',
    evidence: [
      'public: automatic ACME certificates',
      'lan: local CA · tailscale: MagicDNS TLS',
      'routes stay active across control-plane restarts',
    ],
    href: '/docs/platform/domains-and-networking/',
    linkLabel: 'Domains & HTTPS',
    icon: LockKeyhole,
  },
];

const otherCapabilities = [
  {
    title: 'Preview environments',
    detail:
      'Give a teammate a URL for a branch or local build. Set an expiry so the preview cleans itself up.',
    icon: GitBranch,
  },
  {
    title: 'Project vault secrets',
    detail:
      'Keep API keys in the project vault. Only vault:KEY references go into rig.toml.',
    icon: KeyRound,
  },
  {
    title: 'Idle apps',
    detail:
      'Let staging or low-traffic apps sleep when idle. The next HTTP request wakes the container.',
    icon: Zap,
  },
  {
    title: 'Team access & audit log',
    detail:
      'Grant read-only Viewer access to investigate an outage, or Developer access to deploy. Every change is recorded.',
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
