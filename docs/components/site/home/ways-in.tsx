'use client';

import { useId, useState, type KeyboardEvent, type ReactNode } from 'react';
import Link from 'next/link';
import { ArrowRight } from 'lucide-react';
import { BorderBeam } from '@/components/ui/border-beam';
import { Lede, Section, SectionTitle } from './section';
import { Terminal, TomlFile, type TerminalLine } from '@/components/ui/terminal';
import { CopyButton } from '../copy-command';
import { cn } from '@/lib/cn';

type WorkflowExample = {
  id: string;
  label: string;
  heading: string;
  summary: string;
  note: ReactNode;
  fileLabel: string;
  command: string;
  /** What the command prints. Left out for a file. */
  output?: TerminalLine[];
  copyLabel: string;
  docHref: string;
  docLabel: string;
};

const exampleConfig = `version = 2

[project]
name = "acme"
server = "prod"

[services.web]
source = "./apps/web"
memory = { high = "256M", max = "512M" }

[services.web.env]
DATABASE_URL = "\${databases.db.url}"
STRIPE_KEY = "vault:STRIPE_KEY"

[databases.db]
engine = "postgres"
version = "16"
memory = { max = "512M" }`;

const examples: WorkflowExample[] = [
  {
    id: 'deploy',
    label: 'hoplet up',
    heading: 'Deploy the folder you’re in',
    summary:
      'If it has a Dockerfile, the image builds on your laptop and only the changed layers are uploaded. That leaves a small server free for your apps.',
    note: (
      <>
        Use the same CLI in CI with <code className="whitespace-nowrap">HOPLET_URL</code> and{' '}
        <code className="whitespace-nowrap">HOPLET_TOKEN</code>, or pass{' '}
        <code className="whitespace-nowrap">--json</code> for scripting.
      </>
    ),
    fileLabel: 'Terminal · acme',
    command: 'hoplet up --node prod --wait-healthy',
    output: [
      { out: '  Building OCI image locally with `docker` (Dockerfile)', wait: 200 },
      { out: '  Hashing image layers for deduplication', wait: 1100 },
      { out: '  Layer diff: 2 changed, 9 already cached on server', wait: 500 },
      { out: '  Uploaded layer 1/2 (1.4 MB)', tone: 'dim', wait: 450 },
      { out: '  Uploaded layer 2/2 (312 KB)', tone: 'dim', wait: 300 },
      { out: '  Reassembling image on server and starting zero-downtime swap', wait: 350 },
      { spin: 'Deploying web (7e41b0c2)', wait: 1700 },
      { out: 'Live at https://acme.com (14s)', tone: 'ok', wait: 100 },
    ],
    copyLabel: 'Copy hoplet up command',
    docHref: '/docs/cli/',
    docLabel: 'CLI reference',
  },
  {
    id: 'logs',
    label: 'Logs',
    heading: 'Find the error, then roll back',
    summary:
      'Search the last few minutes of logs. If the new release is the problem, hoplet rollback brings back the one before it.',
    note: 'Need a closer look? hoplet exec opens a shell in the container.',
    fileLabel: 'Terminal · acme',
    command: 'hoplet logs acme/web --since 15m --grep error',
    output: [
      { out: 'error: pool timeout on db:5432', tone: 'bad', wait: 500 },
      { out: 'error: pool timeout on db:5432', tone: 'bad', wait: 400 },
      { cmd: 'hoplet rollback acme/web' },
      { spin: 'Rolling back web (7e41b0c2)', wait: 1500 },
      { out: 'Live at https://acme.com (6s)', tone: 'ok', wait: 100 },
    ],
    copyLabel: 'Copy logs command',
    docHref: '/docs/cli/deployments-and-logs/',
    docLabel: 'Deploy and log commands',
  },
  {
    id: 'toml',
    label: 'hoplet.toml',
    heading: 'Keep the whole setup in one file',
    summary:
      'List your services, databases and memory limits, then commit the file. Run hoplet plan to see what would change before you apply it.',
    note: 'No file yet? hoplet init looks at your project and writes one.',
    fileLabel: 'hoplet.toml',
    command: exampleConfig,
    copyLabel: 'Copy hoplet.toml',
    docHref: '/docs/platform/hoplet-toml/',
    docLabel: 'hoplet.toml guide',
  },
];

const docLinkCls =
  'group inline-flex min-h-11 items-center gap-1.5 text-[14.5px] font-medium text-paper transition-colors duration-150 hover:text-white focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper';

export function WaysIn() {
  const [activeId, setActiveId] = useState(examples[0].id);
  const baseId = useId();
  const current = examples.find((item) => item.id === activeId) ?? examples[0];

  function handleTabKey(e: KeyboardEvent<HTMLDivElement>) {
    const idx = examples.findIndex((item) => item.id === current.id);
    let next = -1;
    if (e.key === 'ArrowRight') next = (idx + 1) % examples.length;
    if (e.key === 'ArrowLeft') next = (idx - 1 + examples.length) % examples.length;
    if (e.key === 'Home') next = 0;
    if (e.key === 'End') next = examples.length - 1;
    if (next < 0) return;
    e.preventDefault();
    const target = examples[next];
    setActiveId(target.id);
    document.getElementById(`${baseId}-tab-${target.id}`)?.focus();
  }

  return (
    <Section labelledBy="ways-title">
      <div className="flex flex-col gap-4">
        <SectionTitle id="ways-title">Deploy before your first commit</SectionTitle>
        <Lede>
          Run <code>hoplet up</code> in your project folder. You can check logs and roll back from the same terminal.
        </Lede>
      </div>

      <div className="relative mt-10 overflow-hidden rounded-xl border border-ink-700 bg-ink-900">
        <div
          role="tablist"
          aria-label="CLI and hoplet.toml examples"
          onKeyDown={handleTabKey}
          className="flex flex-wrap border-b border-ink-700 bg-ink-950/60 px-2 sm:px-4"
        >
          {examples.map((item) => {
            const selected = item.id === current.id;
            return (
              <button
                key={item.id}
                id={`${baseId}-tab-${item.id}`}
                role="tab"
                type="button"
                aria-selected={selected}
                aria-controls={`${baseId}-panel`}
                tabIndex={selected ? 0 : -1}
                onClick={() => setActiveId(item.id)}
                className={cn(
                  'relative -mb-px inline-flex min-h-[44px] items-center border-b-2 px-2 py-2.5 text-[13px] transition-colors duration-150 sm:px-4 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper',
                  selected
                    ? 'border-paper text-white'
                    : 'border-transparent text-ash-400 hover:text-paper',
                )}
              >
                {item.label}
              </button>
            );
          })}
        </div>

        <div
          id={`${baseId}-panel`}
          role="tabpanel"
          aria-labelledby={`${baseId}-tab-${current.id}`}
          className="grid grid-cols-1 divide-y divide-ink-700 lg:grid-cols-[minmax(0,0.82fr)_minmax(0,1.18fr)] lg:divide-x lg:divide-y-0"
        >
          <div className="flex min-w-0 flex-col justify-between gap-6 p-5 sm:p-7">
            <div className="flex flex-col gap-3">
              <h3 className="font-display text-[22px] leading-tight font-semibold tracking-[-0.015em] text-white">
                {current.heading}
              </h3>
              <p className="text-[15px] leading-relaxed text-ash-300">{current.summary}</p>
              <p className="text-[13.5px] leading-relaxed text-ash-400">{current.note}</p>
            </div>

            <div className="flex flex-wrap items-center gap-x-5 gap-y-2 border-t border-ink-700 pt-4">
              <Link href={current.docHref} className={docLinkCls}>
                {current.docLabel}
                <ArrowRight size={14} aria-hidden className="transition-transform duration-150 group-hover:translate-x-0.5" />
              </Link>
            </div>
          </div>

          <div className="grid min-w-0 lg:min-h-[400px]">
            {current.output ? (
              <Terminal
                key={current.id}
                title={current.fileLabel}
                lines={[{ cmd: current.command }, ...current.output]}
                action={<CopyButton text={current.command} label={current.copyLabel} />}
                className="rounded-none border-0"
              />
            ) : (
              <TomlFile
                title={current.fileLabel}
                source={current.command}
                action={<CopyButton text={current.command} label={current.copyLabel} />}
                className="rounded-none border-0"
              />
            )}
          </div>
        </div>
        <BorderBeam size={180} duration={9} />
      </div>
    </Section>
  );
}
