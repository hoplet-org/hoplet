'use client';

import { useEffect, useRef, useState } from 'react';
import { motion, useInView, useReducedMotion } from 'motion/react';
import { Check, Database, Globe, RotateCcw, Server } from 'lucide-react';
import { RigMark } from '@/components/rig-logo';
import { cn } from '@/lib/cn';

const STEPS = ['Pull', 'Build', 'Check', 'Swap', 'Live'] as const;

const servers = [
  { name: 'hetzner-1', access: 'public', services: 6, active: true },
  { name: 'homelab', access: 'tailscale', services: 9, active: false },
  { name: 'staging', access: 'lan', services: 4, active: false },
];

type Row = {
  name: string;
  kind: 'app' | 'db';
  detail: string;
  mem: string;
  status: 'live' | 'deploying' | 'running';
};

export function DashboardMock() {
  const ref = useRef<HTMLDivElement>(null);
  const inView = useInView(ref, { once: true, amount: 0.4 });
  const reduce = useReducedMotion();
  const [step, setStep] = useState(0);

  useEffect(() => {
    if (reduce) {
      setStep(STEPS.length - 1);
      return;
    }
    if (!inView) return;
    if (step >= STEPS.length - 1) return;
    const t = setTimeout(() => setStep((s) => s + 1), step === 0 ? 900 : 760);
    return () => clearTimeout(t);
  }, [inView, step, reduce]);

  const done = step === STEPS.length - 1;

  const rows: Row[] = [
    { name: 'web', kind: 'app', detail: 'shop.example.com', mem: '184 MB', status: 'live' },
    { name: 'api', kind: 'app', detail: 'api.shop.example.com', mem: done ? '96 MB' : '—', status: done ? 'live' : 'deploying' },
    { name: 'worker', kind: 'app', detail: 'no domain', mem: '71 MB', status: 'live' },
    { name: 'db', kind: 'db', detail: 'PostgreSQL 16 · daily backups', mem: '142 MB', status: 'running' },
  ];

  return (
    <div
      ref={ref}
      className="overflow-hidden rounded-xl border border-basalt-700 bg-basalt-850 text-left shadow-[0_40px_80px_-40px_rgb(0_0_0/0.7)]"
      role="img"
      aria-label="Illustration of the Rig dashboard: three servers in a sidebar, the shop project on hetzner-1 with four services, and the api service finishing a deploy through pull, build, check, swap and live."
    >
      {/* title bar */}
      <div className="flex h-10 items-center gap-3 border-b border-basalt-700 px-4">
        <div className="flex gap-1.5" aria-hidden>
          <span className="size-2.5 rounded-full bg-basalt-600" />
          <span className="size-2.5 rounded-full bg-basalt-600" />
          <span className="size-2.5 rounded-full bg-basalt-600" />
        </div>
        <span className="mx-auto font-mono text-[11px] text-mist-400">Rig Desktop</span>
        <span className="w-[42px]" aria-hidden />
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-[208px_1fr]">
        {/* servers rail */}
        <aside className="hidden border-r border-basalt-700 bg-basalt-900/60 p-3 sm:block" aria-hidden>
          <div className="flex items-center gap-2 px-2 pt-1 pb-4 text-porcelain">
            <RigMark className="size-3.5" squareClassName="fill-mulberry" />
            <span className="font-display text-[15px] font-semibold leading-none">rig</span>
          </div>
          <p className="px-2 pb-2 text-[11px] font-medium text-mist-400">Servers</p>
          <ul className="flex flex-col gap-0.5">
            {servers.map((s) => (
              <li
                key={s.name}
                className={cn(
                  'flex items-center gap-2.5 rounded-md px-2 py-2 text-[13px]',
                  s.active ? 'bg-basalt-700/70 text-porcelain' : 'text-mist-300',
                )}
              >
                <Server className={cn('size-3.5', s.active ? 'text-mulberry-soft' : 'text-mist-400')} />
                <span className="flex-1 truncate">{s.name}</span>
                <span className="font-mono text-[10.5px] text-mist-400 tabular-nums">{s.services}</span>
              </li>
            ))}
          </ul>
          <div className="mt-6 border-t border-basalt-700 px-2.5 pt-4">
            <p className="text-[11px] text-mist-400">hetzner-1 memory</p>
            <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-basalt-700">
              <div className="h-full w-[41%] rounded-full bg-indigo" />
            </div>
            <p className="mt-1.5 font-mono text-[10.5px] text-mist-300 tabular-nums">1.6 of 4 GB</p>
          </div>
        </aside>

        {/* project */}
        <div className="min-w-0 p-4 sm:p-5" aria-hidden>
          <div className="flex items-baseline justify-between gap-4">
            <div>
              <p className="text-[11px] text-mist-400">hetzner-1 / project</p>
              <p className="font-display text-[22px] font-semibold leading-tight text-porcelain">shop</p>
            </div>
            <span className="rounded-md bg-mulberry px-2.5 py-1.5 text-[12px] font-semibold text-basalt-950">Deploy</span>
          </div>

          <ul className="mt-4 divide-y divide-basalt-700 rounded-lg border border-basalt-700">
            {rows.map((r) => (
              <li key={r.name} className="flex items-center gap-3 px-3 py-2.5 text-[13px]">
                {r.kind === 'db' ? (
                  <Database className="size-3.5 shrink-0 text-indigo-soft" />
                ) : (
                  <Globe className="size-3.5 shrink-0 text-mist-400" />
                )}
                <span className="w-14 shrink-0 font-medium text-porcelain">{r.name}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-[11.5px] text-mist-400">{r.detail}</span>
                <span className="hidden w-14 text-right font-mono text-[11px] text-mist-400 tabular-nums md:block">{r.mem}</span>
                <StatusPill status={r.status} />
              </li>
            ))}
          </ul>

          {/* deploy strip */}
          <div className="mt-4 rounded-lg border border-basalt-700 bg-basalt-900/60 p-3">
            <div className="flex items-center justify-between text-[12px]">
              <span className="text-mist-300">
                Deploying <span className="text-porcelain">api</span>{' '}
                <span className="font-mono text-mist-400">a3f9c21</span>
              </span>
              <span className="font-mono text-[11px] text-mist-400 tabular-nums">{done ? '0:41' : `0:${String(8 + step * 8).padStart(2, '0')}`}</span>
            </div>
            <ol className="mt-3 grid grid-cols-5 gap-1.5">
              {STEPS.map((label, i) => {
                const state = i < step || done ? 'done' : i === step ? 'active' : 'todo';
                return (
                  <li key={label} className="flex flex-col gap-1.5">
                    <div className="h-1 overflow-hidden rounded-full bg-basalt-700">
                      <motion.div
                        className={cn('h-full rounded-full', i === STEPS.length - 1 ? 'bg-sage' : 'bg-mulberry-soft')}
                        initial={false}
                        animate={{ width: state === 'todo' ? '0%' : state === 'active' && !done ? '60%' : '100%' }}
                        transition={{ duration: reduce ? 0 : 0.5, ease: [0.25, 1, 0.5, 1] }}
                      />
                    </div>
                    <span
                      className={cn(
                        'font-mono text-[10.5px] transition-colors duration-200',
                        state === 'todo' ? 'text-mist-400/60' : 'text-mist-300',
                      )}
                    >
                      {label}
                    </span>
                  </li>
                );
              })}
            </ol>
          </div>

          <motion.div
            initial={false}
            animate={{ opacity: done ? 1 : 0, y: done ? 0 : 6 }}
            transition={{ duration: reduce ? 0 : 0.28, ease: [0.25, 1, 0.5, 1] }}
            className="mt-3 flex items-start gap-2.5 rounded-lg border border-basalt-700 px-3 py-2.5 text-[12.5px] leading-snug text-mist-300"
          >
            <Check className="mt-0.5 size-3.5 shrink-0 text-sage" />
            <span className="min-w-0">
              <span className="text-porcelain">api is live at https://api.shop.example.com.</span>{' '}
              The previous release is kept for rollback.
            </span>
            <RotateCcw className="ml-auto mt-0.5 hidden size-3.5 shrink-0 text-mist-400 sm:block" />
          </motion.div>
        </div>
      </div>
    </div>
  );
}

function StatusPill({ status }: { status: Row['status'] }) {
  const map = {
    live: { label: 'Live', dot: 'bg-sage', text: 'text-mist-300' },
    running: { label: 'Running', dot: 'bg-sage', text: 'text-mist-300' },
    deploying: { label: 'Deploying', dot: 'bg-mulberry-soft', text: 'text-porcelain' },
  }[status];
  return (
    <span className={cn('inline-flex w-[84px] shrink-0 items-center justify-end gap-1.5 text-[11.5px]', map.text)}>
      <span className={cn('size-1.5 rounded-full', map.dot)} />
      {map.label}
    </span>
  );
}
