'use client';

import { useId, useState } from 'react';
import { motion, AnimatePresence, useReducedMotion } from 'motion/react';
import { Lede, Section, SectionTitle } from './section';
import { cn } from '@/lib/cn';

type Way = {
  id: string;
  label: string;
  who: string;
  body: string;
  file: string;
  lines: { t: string; tone?: 'dim' | 'key' | 'str' | 'ok' | 'accent' }[];
};

const ways: Way[] = [
  {
    id: 'cli',
    label: 'CLI',
    who: 'From your laptop or CI',
    body: 'Sign in once and every server becomes a context you can switch to. Deploy a folder, tail logs, open a shell, roll back.',
    file: 'terminal',
    lines: [
      { t: '$ rig context use prod', tone: 'dim' },
      { t: '$ rig up --node prod' },
      { t: '  building image locally', tone: 'dim' },
      { t: '  uploading 2 changed layers', tone: 'dim' },
      { t: '  health check passed on :3000', tone: 'dim' },
      { t: '✓ web is live at https://acme.com', tone: 'ok' },
      { t: '  The previous release is kept for rollback.', tone: 'dim' },
    ],
  },
  {
    id: 'toml',
    label: 'rig.toml',
    who: 'In your repository',
    body: 'Describe a whole project in one file. Rig shows a plan before it changes anything, and tells you when the server has drifted from it.',
    file: 'rig.toml',
    lines: [
      { t: '[project]', tone: 'key' },
      { t: 'name = "acme"', tone: 'str' },
      { t: 'server = "prod"', tone: 'str' },
      { t: '' },
      { t: '[services.web]', tone: 'key' },
      { t: 'source = "./apps/web"', tone: 'str' },
      { t: 'domains = ["acme.com"]', tone: 'str' },
      { t: 'health = { path = "/api/health" }', tone: 'str' },
      { t: '' },
      { t: '[databases.db]', tone: 'key' },
      { t: 'engine = "postgres"', tone: 'str' },
      { t: 'backups = { schedule = "daily", keep = 7 }', tone: 'str' },
    ],
  },
  {
    id: 'mcp',
    label: 'MCP',
    who: 'From your coding agent',
    body: 'rig mcp gives Claude, Cursor and other agents the same tools you have. Turn on approvals and their plans wait for you before they run.',
    file: 'approval inbox',
    lines: [
      { t: 'Claude wants to add a Postgres database to shop.', tone: 'accent' },
      { t: 'Review the plan before it runs.', tone: 'dim' },
      { t: '' },
      { t: '+ databases.db  postgres 16, 512M', tone: 'ok' },
      { t: '~ services.api  DATABASE_URL → ${databases.db.url}', tone: 'key' },
      { t: '' },
      { t: 'RAM after apply: 1.21 of 2 GB', tone: 'dim' },
      { t: '[ Approve ]   [ Reject ]', tone: 'str' },
    ],
  },
];

const toneClass: Record<string, string> = {
  dim: 'text-mist-400',
  key: 'text-indigo-soft',
  str: 'text-porcelain',
  ok: 'text-sage',
  accent: 'text-mulberry-soft',
};

export function WaysIn() {
  const [active, setActive] = useState(ways[0].id);
  const reduce = useReducedMotion();
  const base = useId();
  const way = ways.find((w) => w.id === active) ?? ways[0];

  function onKey(e: React.KeyboardEvent<HTMLDivElement>) {
    const i = ways.findIndex((w) => w.id === active);
    let next = -1;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (i + 1) % ways.length;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (i - 1 + ways.length) % ways.length;
    if (e.key === 'Home') next = 0;
    if (e.key === 'End') next = ways.length - 1;
    if (next < 0) return;
    e.preventDefault();
    setActive(ways[next].id);
    document.getElementById(`${base}-tab-${ways[next].id}`)?.focus();
  }

  return (
    <Section labelledBy="ways-title" className="py-28 sm:py-36">
      <div className="flex flex-col gap-5">
        <SectionTitle id="ways-title">The dashboard is home. The terminal is still welcome.</SectionTitle>
        <Lede>
          Everything you can do in the web or desktop app, you can do from the command line, a config file in your repo,
          or an AI agent. Same server, same permissions, same audit log.
        </Lede>
      </div>

      <div className="mt-14 grid gap-8 lg:grid-cols-[minmax(0,0.9fr)_minmax(0,1.1fr)] lg:gap-14">
        <div role="tablist" aria-label="Ways to use Rig" aria-orientation="vertical" onKeyDown={onKey} className="flex flex-col">
          {ways.map((w) => {
            const selected = w.id === active;
            return (
              <button
                key={w.id}
                id={`${base}-tab-${w.id}`}
                role="tab"
                type="button"
                aria-selected={selected}
                aria-controls={`${base}-panel`}
                tabIndex={selected ? 0 : -1}
                onClick={() => setActive(w.id)}
                className={cn(
                  'group relative flex flex-col gap-1.5 border-t border-basalt-700 py-6 pl-5 text-left transition-colors duration-150 last:border-b focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-mulberry-soft',
                  selected ? 'text-porcelain' : 'text-mist-400 hover:text-porcelain',
                )}
              >
                {selected && (
                  <motion.span
                    layoutId={reduce ? undefined : 'ways-rail'}
                    aria-hidden
                    className="absolute top-6 bottom-6 left-0 w-[2px] bg-mulberry"
                    transition={{ duration: 0.18, ease: [0.25, 1, 0.5, 1] }}
                  />
                )}
                <span className="flex items-baseline gap-3">
                  <span className="font-display text-[22px] font-semibold tracking-[-0.01em]">{w.label}</span>
                  <span className="text-[13px] text-mist-400">{w.who}</span>
                </span>
                <span className={cn('max-w-[48ch] text-[15px] leading-relaxed', selected ? 'text-mist-300' : 'text-mist-400')}>
                  {w.body}
                </span>
              </button>
            );
          })}
        </div>

        <div
          id={`${base}-panel`}
          role="tabpanel"
          aria-labelledby={`${base}-tab-${way.id}`}
          className="min-w-0 overflow-hidden rounded-xl border border-basalt-700 bg-basalt-950"
        >
          <div className="flex items-center gap-2 border-b border-basalt-700 px-4 py-3">
            <span aria-hidden className="size-2.5 rounded-full bg-basalt-600" />
            <span aria-hidden className="size-2.5 rounded-full bg-basalt-600" />
            <span aria-hidden className="size-2.5 rounded-full bg-basalt-600" />
            <span className="ml-2 font-mono text-[12px] text-mist-400">{way.file}</span>
          </div>
          <AnimatePresence mode="wait" initial={false}>
            <motion.pre
              key={way.id}
              initial={reduce ? false : { opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={reduce ? undefined : { opacity: 0, y: -4 }}
              transition={{ duration: 0.16, ease: [0.25, 1, 0.5, 1] }}
              className="min-h-[300px] overflow-x-auto px-5 py-5 font-mono text-[13px] leading-[1.75]"
            >
              {way.lines.map((l, i) => (
                <span key={i} className={cn('block whitespace-pre', toneClass[l.tone ?? 'str'])}>
                  {l.t || ' '}
                </span>
              ))}
            </motion.pre>
          </AnimatePresence>
        </div>
      </div>
    </Section>
  );
}
