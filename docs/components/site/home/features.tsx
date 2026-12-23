import type { ReactNode } from 'react';
import Link from 'next/link';
import { HardDrive, Rocket, TriangleAlert } from 'lucide-react';
import { Terminal } from '@/components/ui/terminal';
import { Globe } from '@/components/ui/globe';
import { cn } from '@/lib/cn';
import { DeploymentExample } from './deployment-example';
import { Section, SectionTitle } from './section';

// Layout adapted from Aceternity UI: https://ui.aceternity.com/components/feature-sections-free

const alerts = [
  { icon: TriangleAlert, title: 'web crashed and was restarted', detail: 'app.crashed', tilt: '-rotate-3' },
  { icon: Rocket, title: 'A deploy failed', detail: 'deploy.failed', tilt: 'rotate-2 translate-x-4' },
  { icon: HardDrive, title: 'Disk space is low', detail: 'disk.low', tilt: '-rotate-1 -translate-x-1' },
];

const engines = ['PostgreSQL', 'MySQL', 'MariaDB', 'Redis', 'MongoDB'];

export function Features() {
  return (
    <Section id="features" labelledBy="features-title">
      <SectionTitle id="features-title" className="mx-auto max-w-[18ch] text-center">
        Then Hoplet keeps it running
      </SectionTitle>

      <div className="mt-[clamp(32px,5vw,64px)] grid overflow-hidden rounded-2xl border border-ink-700 lg:grid-cols-6">
        <Feature
          id="releases"
          className="border-b lg:col-span-4 lg:border-r"
          title="A failed deploy won’t replace a working one"
          text="Hoplet starts the new version and checks that it responds before moving traffic. If the check fails, your visitors stay on the old version."
          href="/docs/architecture/#what-happens-when-you-deploy"
          link="How deploys work"
        >
          <DeploymentExample />
        </Feature>

        <Feature
          className="border-b lg:col-span-2"
          title="Know when an app crashes, and why"
          text="Get a message in Slack or Discord, then open the app to see what caused its last crash."
          href="/docs/operations/troubleshooting/#the-app-ran-out-of-memory"
          link="Fix a crashing app"
        >
          <ul aria-label="Example alerts" className="flex flex-1 flex-col justify-center gap-2 py-4">
            {alerts.map(({ icon: Icon, title, detail, tilt }) => (
              <li
                key={title}
                className={cn(
                  'flex items-center gap-3 rounded-xl border border-ink-600 bg-ink-800 p-4 shadow-[0_16px_40px_-12px_#000] transition-transform duration-300 ease-out-quart hover:z-10 hover:scale-[1.04] hover:rotate-0',
                  tilt,
                )}
              >
                <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-paper text-ink-950">
                  <Icon size={17} aria-hidden />
                </span>
                <span className="min-w-0">
                  <span className="block text-[14.5px] leading-snug font-semibold">{title}</span>
                  <code className="text-[12.5px] text-ash-300">{detail}</code>
                </span>
              </li>
            ))}
          </ul>
        </Feature>

        <Feature
          className="border-b lg:col-span-3 lg:border-r lg:border-b-0"
          title="Add a database, with backups"
          text="It runs on your project’s private network. Schedule backups in hoplet.toml or take one now. They’re encrypted on the server’s disk."
          href="/docs/platform/databases-and-backups/"
          link="Databases and backups"
        >
          <ul className="flex flex-wrap gap-2">
            {engines.map((engine) => (
              <li key={engine} className="rounded-full border border-ink-600 px-3.5 py-1.5 text-[14px] text-ash-300">
                {engine}
              </li>
            ))}
          </ul>
          <Terminal
            title="Terminal"
            className="mt-auto"
            lines={[
              { cmd: 'hoplet db create db --project acme --engine postgres --wait' },
              { out: 'Created database acme/db (postgres 17, running)', tone: 'ok', wait: 900 },
              { cmd: 'hoplet backup create acme/db --wait' },
              { out: 'Backup 9c41d7e0 for db: ok', tone: 'ok', wait: 1400 },
            ]}
          />
        </Feature>

        <Feature
          className="min-h-[520px] lg:col-span-3"
          title="Open to everyone, or only to you"
          text="Point a domain at your server and Hoplet gets and renews the certificate. Or keep the app on your home network or tailnet, still with HTTPS."
          href="/docs/platform/domains-and-networking/"
          link="Domains and HTTPS"
        >
          <Globe className="absolute -right-16 -bottom-64 w-[560px] max-w-none sm:-right-10 sm:-bottom-72 sm:w-[600px]" />
        </Feature>
      </div>
    </Section>
  );
}

function Feature({
  id,
  title,
  text,
  href,
  link,
  className,
  children,
}: {
  id?: string;
  title: string;
  text: string;
  href: string;
  link: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <article id={id} className={cn('relative flex min-w-0 flex-col gap-6 overflow-hidden border-ink-700 p-6 sm:p-9', className)}>
      <div className="relative z-10">
        <h3 className="text-[clamp(1.35rem,2vw,1.7rem)] leading-tight font-[650] tracking-[-0.022em]">{title}</h3>
        <p className="mt-2.5 max-w-[48ch] text-[15.5px] leading-relaxed text-ash-300">{text}</p>
        <Link
          href={href}
          className="mt-1 inline-flex min-h-11 items-center text-[14.5px] font-medium underline decoration-ink-600 decoration-2 underline-offset-[6px] hover:decoration-white"
        >
          {link}
        </Link>
      </div>
      {children}
    </article>
  );
}
