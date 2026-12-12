import {
  Activity,
  Archive,
  ArrowRight,
  Box,
  Check,
  Database,
  GitBranch,
  KeyRound,
  LockKeyhole,
  ShieldCheck,
  Users,
  Zap,
} from 'lucide-react';
import styles from './features.module.css';
import { Section, SectionTitle } from './section';

const deployStages = [
  { label: 'Build', icon: Box },
  { label: 'Health check', icon: Activity },
  { label: 'Live', icon: Check },
];

const otherCapabilities = [
  {
    title: 'Preview environments',
    detail: 'Give a teammate a URL for a branch or local build. Set an expiry so the preview cleans itself up.',
    icon: GitBranch,
  },
  {
    title: 'Secrets',
    detail: 'Put the API key in the project vault. Only its name goes into rig.toml.',
    icon: KeyRound,
  },
  {
    title: 'Server snapshots',
    detail: 'Take a copy of your projects, databases and secrets before you move hosts. You can encrypt the archive with a passphrase.',
    icon: Archive,
  },
  {
    title: 'Idle apps',
    detail: 'Let a staging app sleep overnight. The next request wakes it up.',
    icon: Zap,
  },
  {
    title: 'Team access',
    detail: 'Give someone read-only access to investigate a problem, or let them deploy. The audit log shows who changed what.',
    icon: Users,
  },
];

const features = [
  {
    title: 'Health checks before the switch',
    detail: 'For stateless apps, the old release keeps serving until the new one passes its health check. Apps with persistent volumes stop before the replacement starts.',
    illustration: (
      <div className={styles.pipeline}>
        {deployStages.map(({ label, icon: Icon }) => (
          <div key={label} className={styles.pipelineStage}>
            <span className={styles.pipelineNode}><Icon size={17} strokeWidth={1.7} /></span>
            <span>{label}</span>
          </div>
        ))}
      </div>
    ),
  },
  {
    title: 'Find out why an app stopped',
    detail: 'Check memory use around the time of a crash. You can also get a webhook when the server kills a container for running out of memory.',
    illustration: (
      <div className={styles.metrics}>
        <div className={styles.metricHeader}>
          <span><Activity size={13} /> CPU usage</span>
          <span>24.8%</span>
        </div>
        <div className={styles.sparkline}>
          <div className={styles.sparkTrace}>
            <span className={styles.sparkArea} />
            <span className={styles.sparkStroke} />
            <span className={styles.sparkPoint} />
          </div>
        </div>
      </div>
    ),
  },
  {
    title: 'Databases and backups',
    detail: 'Your app can reach Postgres by name on a private network. Rig encrypts backups on disk and lets you download a copy.',
    illustration: (
      <div className={styles.backupStack}>
        <div className={styles.backupRow}>
          <span className={styles.backupIcon}><Database size={17} strokeWidth={1.7} /></span>
          <div className={styles.backupDetails}>
            <strong>PostgreSQL</strong>
            <span>pg_dump</span>
          </div>
          <span className={styles.backupLock}><LockKeyhole size={13} /> Encrypted</span>
        </div>
      </div>
    ),
  },
  {
    title: 'HTTPS on public and private networks',
    detail: 'Caddy renews certificates for public domains. At home, you can use a private certificate authority or a Tailscale certificate.',
    illustration: (
      <div className={styles.domain}>
        <div className={styles.domainRow}>
          <LockKeyhole size={15} strokeWidth={1.8} />
          <span>api.example.com</span>
          <span className={styles.httpsStatus}><ShieldCheck size={15} /> HTTPS</span>
        </div>
        <div className={styles.domainRoute}>
          <span>DNS verified</span>
          <ArrowRight size={12} />
          <span>Certificate active</span>
        </div>
      </div>
    ),
  },
];

export function Handled() {
  return (
    <div className={styles.sectionBand}>
      <Section labelledBy="handled-title">
        <SectionTitle id="handled-title" className="max-w-[20ch]">
          After the first deploy
        </SectionTitle>
        <div className={styles.bento}>
          {[features.slice(0, 2), features.slice(2)].map((row) => (
            <div key={row[0].title} className={styles.bentoRow}>
              {row.map(({ title, detail, illustration }) => (
                <article key={title} className={styles.feature}>
                  <div className={styles.featureIllustration} aria-hidden="true">{illustration}</div>
                  <div className={styles.featureCopy}>
                    <h3>{title}</h3>
                    <p>{detail}</p>
                  </div>
                </article>
              ))}
            </div>
          ))}
        </div>
        <dl className={styles.capabilities}>
          {otherCapabilities.map(({ title, detail, icon: Icon }) => (
            <div key={title} className={styles.capability}>
              <dt><Icon size={16} strokeWidth={1.7} aria-hidden="true" /> {title}</dt>
              <dd>{detail}</dd>
            </div>
          ))}
        </dl>
      </Section>
    </div>
  );
}
