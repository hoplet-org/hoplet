import type { ReactNode } from 'react';
import Link from 'next/link';
import { Server } from 'lucide-react';
import { Globe } from '@/components/ui/globe';
import { Terminal } from '@/components/ui/terminal';
import { AgentSteps } from '@/components/ui/ai-steps';
import { BorderBeam } from '@/components/ui/border-beam';
import { ServiceExample } from './service-example';
import { cn } from '@/lib/cn';
import { DeploymentExample } from './deployment-example';
import { Section, SectionTitle } from './section';

const highlights = [
  {
    className: 'lg:col-span-7 lg:border-r',
    children: (
      <Terminal
        title="Local build · example"
        className="mt-auto"
        lines={[
          { cmd: 'hoplet up --node prod --wait-healthy' },
          { out: 'Building OCI image locally with `docker` (Dockerfile)', wait: 200 },
          { out: 'Hashing image layers for deduplication', wait: 900 },
          { out: 'Layer diff: 2 changed, 9 already cached on server', tone: 'ok', wait: 500 },
        ]}
      />
    ),
    title: 'Leave more RAM for your apps',
    text: 'Run Hoplet on a small VPS. For Dockerfile projects, hoplet up builds on your laptop and sends only changed layers for faster repeat deploys.',
    href: '#memory', link: 'Try the memory calculator',
  },
  {
    className: 'lg:col-span-5',
    children: (
      <div className="relative mt-auto rounded-xl border border-ink-600 bg-ink-900 p-4" aria-label="Example MCP session">
        <p className="mb-4 ml-auto w-fit rounded-2xl rounded-br-sm bg-paper px-4 py-2 text-sm font-medium text-ink-950">
          Preview checkout for two hours.
        </p>
        <AgentSteps steps={[
          { id: 'branch', label: 'list_github_branches', result: 'Found checkout', status: 'done', lines: [] },
          { id: 'preview', label: 'create_ephemeral_preview', result: 'Live for 2 hours', status: 'done', lines: [] },
        ]} />
        <BorderBeam size={90} duration={9} colorFrom="#555" colorTo="#fff" className="motion-reduce:hidden" />
      </div>
    ),
    title: 'Give your agent direct access',
    text: 'Hoplet has a built-in MCP server. Your agent can launch a preview, check logs or roll back a release with the permissions you give it.',
    href: '#agents', link: 'Watch an agent at work',
  },
  {
    className: 'lg:col-span-5 lg:border-r',
    children: (
      <div className="relative mt-auto h-64">
        <Globe className="absolute -right-44 -bottom-60 w-[520px] max-w-none sm:-right-32" />
        <ul aria-label="Example servers" className="pointer-events-none relative grid w-fit gap-2 pt-10">
          {['Production', 'Staging', 'Home lab'].map((name, index) => (
            <li key={name} style={{ marginLeft: index * 12 }} className="flex w-44 items-center gap-3 rounded-xl border border-ink-600 bg-ink-900/90 p-3 text-sm shadow-xl backdrop-blur-sm">
              <Server size={16} aria-hidden /> {name}
              <span className="ml-auto size-2 rounded-full bg-term-ok" />
            </li>
          ))}
        </ul>
      </div>
    ),
    title: 'All your servers in one desktop app',
    text: 'Pair your home server, staging VPS and production server with Hoplet Desktop. Switch between them to check resource use, read logs and deploy.',
    href: '/docs/desktop/', link: 'Explore Hoplet Desktop',
  },
  {
    className: 'lg:col-span-7',
    children: <ServiceExample />,
    title: 'Apps keep running if Hoplet stops',
    text: 'Docker or Podman runs your containers. Caddy serves traffic. If Hoplet updates or crashes, running apps stay online. Sleeping apps need Hoplet to wake up.',
    href: '/docs/architecture/#what-runs-on-your-server', link: 'See how it works',
  },
];

export function Features() {
  return (
    <Section id="features" labelledBy="features-title">
      <SectionTitle id="features-title" className="text-center">Why run Hoplet?</SectionTitle>
      <div className="mt-10 grid overflow-hidden rounded-2xl border border-ink-700 lg:grid-cols-12">
        {highlights.map((item) => (
          <Feature key={item.title} {...item} className={cn('border-b', item.className)} />
        ))}
        <Feature
          id="releases"
          className="lg:col-span-12 lg:grid lg:grid-cols-2 lg:items-center"
          title="A failed deploy won’t replace a working one"
          text="Hoplet starts the new version and checks that it responds before moving traffic. If the check fails, your visitors stay on the old version."
          href="/docs/architecture/#what-happens-when-you-deploy"
          link="How deploys work"
        >
          <DeploymentExample />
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
