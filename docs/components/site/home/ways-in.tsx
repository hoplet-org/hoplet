'use client';

import { useId, useState, type KeyboardEvent, type ReactNode } from 'react';
import Link from 'next/link';
import { ArrowRight } from 'lucide-react';
import { Lede, Section, SectionTitle } from './section';
import { CopyCommand } from '../copy-command';
import { cn } from '@/lib/cn';

type Tone = 'cmd' | 'key' | 'str' | 'dim' | 'ok';

type OutputLine = {
  t: string;
  tone?: Tone;
};

type WorkflowExample = {
  id: string;
  label: string;
  heading: string;
  summary: string;
  note: ReactNode;
  fileLabel: string;
  command: string;
  outputLabel?: string;
  outputLines?: OutputLine[];
  copyLabel: string;
  docHref: string;
  docLabel: string;
};

const toneClass: Record<Tone, string> = {
  cmd: 'text-white',
  key: 'text-porcelain',
  str: 'text-mist-300',
  dim: 'text-mist-400',
  ok: 'text-sage',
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
    label: 'rig up',
    heading: 'Deploy the current folder',
    summary:
      'With a Dockerfile, the image builds on your laptop and only changed layers are uploaded. Traffic switches after the health check.',
    note: (
      <>
        Use the same CLI in CI with <code className="whitespace-nowrap">RIG_URL</code> and{' '}
        <code className="whitespace-nowrap">RIG_TOKEN</code>, or pass{' '}
        <code className="whitespace-nowrap">--json</code> for scripting.
      </>
    ),
    fileLabel: 'Terminal · acme',
    command: 'rig up --node prod --wait-healthy',
    outputLabel: 'Example output',
    outputLines: [
      { t: 'building image locally (docker buildx)', tone: 'dim' },
      { t: 'uploading 2 changed layers', tone: 'dim' },
      { t: 'health check passed on :3000 (/health)', tone: 'dim' },
      { t: '✓ web live at https://acme.com', tone: 'ok' },
      { t: 'previous release kept for rig rollback', tone: 'dim' },
    ],
    copyLabel: 'Copy rig up command',
    docHref: '/docs/cli/',
    docLabel: 'CLI reference',
  },
  {
    id: 'logs',
    label: 'Logs',
    heading: 'Read logs, then roll back',
    summary:
      'Search recent output without leaving your terminal. If a release is broken, rig rollback brings back the previous one.',
    note: 'Need a closer look? rig exec opens a shell in the container.',
    fileLabel: 'Terminal · acme',
    command: 'rig logs acme/web --since 15m --grep error',
    outputLabel: 'Example output',
    outputLines: [
      { t: 'error: pool timeout on db:5432', tone: 'str' },
      { t: 'error: pool timeout on db:5432', tone: 'str' },
    ],
    copyLabel: 'Copy logs command',
    docHref: '/docs/cli/deployments-and-logs/',
    docLabel: 'Deploy and log commands',
  },
  {
    id: 'toml',
    label: 'rig.toml',
    heading: 'Keep the whole setup in one file',
    summary:
      'Describe your services, limits and databases, and commit the file. rig plan shows what would change before anything does.',
    note: 'rig init writes a first version by looking at your project.',
    fileLabel: 'rig.toml',
    command: exampleConfig,
    copyLabel: 'Copy rig.toml',
    docHref: '/docs/platform/rig-toml/',
    docLabel: 'rig.toml guide',
  },
];

const docLinkCls =
  'group inline-flex min-h-11 items-center gap-1.5 text-[14.5px] font-medium text-porcelain transition-colors duration-150 hover:text-white focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-mulberry-soft';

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
        <SectionTitle id="ways-title">Stay in your terminal</SectionTitle>
        <Lede>
          Deploy, search logs, and keep your settings in a file you can review.
        </Lede>
      </div>

      <div className="mt-10 overflow-hidden rounded-xl border border-basalt-700 bg-basalt-900">
        <div
          role="tablist"
          aria-label="CLI and rig.toml examples"
          onKeyDown={handleTabKey}
          className="flex flex-wrap border-b border-basalt-700 bg-basalt-950/60 px-2 sm:px-4"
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
                  'relative -mb-px inline-flex min-h-[44px] items-center border-b-2 px-2 py-2.5 text-[13px] transition-colors duration-150 sm:px-4 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-mulberry-soft',
                  selected
                    ? 'border-mulberry-soft text-white'
                    : 'border-transparent text-mist-400 hover:text-porcelain',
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
          className="grid grid-cols-1 divide-y divide-basalt-700 lg:grid-cols-[minmax(0,0.82fr)_minmax(0,1.18fr)] lg:divide-x lg:divide-y-0"
        >
          <div className="flex min-w-0 flex-col justify-between gap-6 p-5 sm:p-7">
            <div className="flex flex-col gap-3">
              <h3 className="font-display text-[22px] leading-tight font-semibold tracking-[-0.015em] text-white">
                {current.heading}
              </h3>
              <p className="text-[15px] leading-relaxed text-mist-300">{current.summary}</p>
              <p className="text-[13.5px] leading-relaxed text-mist-400">{current.note}</p>
            </div>

            <div className="flex flex-wrap items-center gap-x-5 gap-y-2 border-t border-basalt-700 pt-4">
              <Link href={current.docHref} className={docLinkCls}>
                {current.docLabel}
                <ArrowRight size={14} aria-hidden className="transition-transform duration-150 group-hover:translate-x-0.5" />
              </Link>
            </div>
          </div>

          <div className="flex min-w-0 flex-col gap-4 bg-basalt-950 p-4 sm:p-5">
            <CopyCommand key={current.id} context={current.fileLabel} label={current.copyLabel} command={current.command} />
            {current.outputLines && (
              <div>
                <p className="mb-2 text-sm text-mist-300">{current.outputLabel}</p>
                <pre className="m-0 font-mono text-[13px] leading-[1.68] whitespace-pre-wrap [overflow-wrap:anywhere]">
                  {current.outputLines.map((line, idx) => (
                    <span key={idx} className={cn('block', toneClass[line.tone ?? 'str'])}>
                      {line.t}
                    </span>
                  ))}
                </pre>
              </div>
            )}
          </div>
        </div>
      </div>
    </Section>
  );
}
