'use client';

import { useEffect, useRef, useState } from 'react';
import { motion, useInView, useReducedMotion, useSpring, useTransform } from 'motion/react';
import { Plus, RotateCcw } from 'lucide-react';
import { HopletMark } from '@/components/hoplet-mark';
import { cn } from '@/lib/cn';
import { Section, SectionTitle } from './section';

/** Measured for hoplet-server after startup: docs/performance-optimization-2026-11-24.md */
const HOPLET_MB = 16.9;
/** What Hoplet's memory budget leaves for the system (hoplet-server/src/budget.rs). */
const RESERVE_MB = 512;

/** Every square is about 17 MB at every size, so Hoplet is always exactly one. */
const sizes = [
  { gb: 1, cols: 12, rows: 5 },
  { gb: 2, cols: 17, rows: 7 },
  { gb: 4, cols: 24, rows: 10 },
];
const apps = [
  { name: 'Postgres', mb: 256, shade: '#a6a6a6' },
  { name: 'API', mb: 128, shade: '#767676' },
  { name: 'Website', mb: 64, shade: '#505050' },
];
const opening = [0, 1, 2];

const room = (gb: number, added: number[]) => gb * 1024 - HOPLET_MB - RESERVE_MB - added.reduce((sum, i) => sum + apps[i].mb, 0);

// docs/benchmarks/2027-01-01/direct-routing, in platform order below.
const platforms = ['Hoplet', 'Dokploy', 'Coolify'];
const metrics = [
  { label: 'Idle RAM', values: [80.3, 335.2, 639.8], unit: ' MiB',
    note: 'Median memory used by platform services and the reverse proxy. Excludes the container runtime and the app.' },
  { label: 'Idle CPU', values: [0.22, 0.93, 7.83], unit: '%',
    note: 'CPU use across the whole VM over one idle minute. 100% means one fully busy vCPU.' },
  { label: 'Redeploy', values: [2.78, 4.38, 7.08], unit: ' s',
    note: 'Time from starting a redeployment to the first correct page. One run per platform with the image already cached.' },
  { label: 'Throughput', values: [12307, 9284, 10329], unit: ' req/s',
    note: 'Median requests per second across three 15-second runs with 16 connections. The load generator shared the two vCPUs.' },
];

function Benchmarks() {
  const [metric, select] = useState(metrics[0]);
  const still = useReducedMotion();
  return (
    <div className="my-8 border-y border-ink-700 py-8">
      <div role="group" aria-label="Benchmark metric" className="memory-sizes benchmark-switch">
        {metrics.map((item) => (
          <button key={item.label} type="button" aria-pressed={item === metric} onClick={() => select(item)}>
            {item.label}
          </button>
        ))}
      </div>
      <div aria-live="polite" aria-atomic="true">
        <dl className="my-7 space-y-5" aria-label={metric.label}>
          {platforms.map((name, i) => (
            <div key={name} className={cn('grid grid-cols-2 items-baseline gap-y-2', i ? 'text-ash-300' : 'font-semibold text-paper')}>
              <dt>{name}</dt>
              <dd className="text-right tabular-nums">{metric.values[i].toLocaleString('en-US')}{metric.unit}</dd>
              <div aria-hidden="true" className="col-span-2 h-2 overflow-hidden rounded-full bg-ink-700">
                <motion.div className={cn('h-full origin-left', i ? 'bg-ash-400' : 'bg-paper')}
                  initial={false} animate={{ scaleX: metric.values[i] / Math.max(...metric.values) }}
                  transition={{ duration: still ? 0 : 0.35 }} />
              </div>
            </div>
          ))}
        </dl>
        <p className="text-sm leading-relaxed text-ash-300">{metric.note}</p>
      </div>
      <p className="mt-5 text-sm leading-relaxed text-ash-400">
        Hoplet used opt-in direct Docker routing. All three ran separately on Debian 12 · 2 vCPUs · 4 GiB RAM · One Nginx app
      </p>
      <a className="mt-2 inline-block text-sm underline underline-offset-4" href="/docs/benchmarks/">See all results and how we tested</a>
    </div>
  );
}

export function Memory() {
  const root = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState(1);
  const [added, setAdded] = useState<number[]>([]);
  const [touched, setTouched] = useState(false);
  const visible = useInView(root, { amount: 0.4 });
  const still = useReducedMotion();
  const { gb, cols, rows } = sizes[size];
  const free = room(gb, added);

  // Deploy a few apps when the section comes into view, until someone takes over.
  useEffect(() => {
    if (!visible || touched || added.length === opening.length) return;
    const timer = setTimeout(() => setAdded(opening.slice(0, still ? opening.length : added.length + 1)), still ? 0 : 650);
    return () => clearTimeout(timer);
  }, [visible, touched, added, still]);

  function resize(next: number) {
    setTouched(true);
    setSize(next);
    setAdded((list) => {
      const kept = [...list];
      while (room(sizes[next].gb, kept) < 0) kept.pop();
      return kept;
    });
  }
  const change = (list: number[]) => {
    setTouched(true);
    setAdded(list);
  };

  // Turn megabytes into squares, rounding the running total so errors never add up.
  const count = cols * rows;
  const mbPerCell = (gb * 1024) / count;
  const reserveFrom = count - Math.round(RESERVE_MB / mbPerCell);
  const cells: { app: number; order: number }[] = [];
  let used = HOPLET_MB;
  for (const app of added) {
    const start = cells.length + 1;
    used += apps[app].mb;
    const end = Math.min(reserveFrom, Math.round(used / mbPerCell));
    for (let i = start; i < end; i++) cells.push({ app, order: i - start });
  }

  return (
    <Section id="memory" labelledBy="memory-title">
      <div className="memory">
        <div className="memory-head">
          <div>
            <SectionTitle id="memory-title" className="max-w-[16ch] text-[clamp(2.2rem,5vw,4rem)] leading-[1.02]">
              How lightweight is Hoplet?
            </SectionTitle>
            <p>
              With the dashboard on, Hoplet and Caddy used <strong>80.3 MiB</strong> at idle.
              That’s 76% less memory than Dokploy and 87% less than Coolify.
              With direct Docker routing enabled, Hoplet served <strong>12,307 requests per second</strong> at 6.21 ms p99 latency.
            </p>
          </div>
        </div>
        <Benchmarks />
        <div ref={root}>
          <div className="memory-head mb-4">
            <div>
              <h3 className="text-xl font-semibold">What fits on a {gb} GB server?</h3>
              <p>This example uses 16.9 MB for the Hoplet server alone at startup. It excludes the proxy and container runtime.</p>
            </div>
            <div role="group" aria-label="Server memory" className="memory-sizes">
              {sizes.map((option, i) => (
                <button key={option.gb} type="button" aria-pressed={i === size} onClick={() => resize(i)}>
                  {i === size && <motion.span layoutId="memory-size" transition={{ type: 'spring', stiffness: 380, damping: 32 }} />}
                  <span>{option.gb} GB</span>
                </button>
              ))}
            </div>
          </div>
          <div
            key={gb}
            className="memory-grid"
            data-live={visible || undefined}
            role="img"
            aria-label={`A ${gb} GB server as ${count} squares. Hoplet fills 1, your apps fill ${cells.length}, and ${count - reserveFrom} are kept for Linux.`}
            style={{ gridTemplateColumns: `repeat(${cols}, 1fr)`, gridTemplateRows: `repeat(${rows}, auto)` }}
          >
            {Array.from({ length: count }, (_, i) => {
              if (i === 0) return <span key={i} className="memory-hoplet"><HopletMark /></span>;
              const cell = cells[i - 1];
              const reserved = i >= reserveFrom;
              return (
                <span
                  key={i}
                  className={cn(reserved ? 'memory-reserved' : cell ? 'memory-used' : 'memory-free')}
                  style={{
                    backgroundColor: cell && apps[cell.app].shade,
                    transitionDelay: cell && `${cell.order * 22}ms`,
                    animationDelay: `${-((i * 0.618) % 1) * 5}s`,
                  }}
                />
              );
            })}
          </div>

          <div className="memory-foot">
            <div role="group" aria-label="Add an example app" className="memory-apps">
              {apps.map(({ name, mb, shade }, i) => {
                const n = added.filter((app) => app === i).length;
                return (
                  <button key={name} type="button" aria-label={`Add ${name}, ${mb} MB`} disabled={free < mb} onClick={() => change([...added, i])}>
                    <i style={{ background: shade }} />
                    <span>{name}{n > 1 && ` ×${n}`} <small>{mb} MB</small></span>
                    <Plus size={15} aria-hidden />
                  </button>
                );
              })}
              <button type="button" aria-label="Remove all apps" disabled={added.length === 0} onClick={() => change([])}>
                <RotateCcw size={15} aria-hidden />
              </button>
            </div>
            <p className="memory-room" aria-live="polite">
              <span className="sr-only">Room for {Math.floor(free)} MB more</span>
              <span aria-hidden="true"><Rolling value={Math.floor(free)} /> MB</span>
              <small aria-hidden="true">left for more apps</small>
            </p>
          </div>

          <p className="memory-note">
            The striped squares are {RESERVE_MB} MB that Hoplet sets aside for Linux when it adds up your limits. App sizes are examples. Memory use varies with workload.
          </p>
        </div>
      </div>
    </Section>
  );
}

/** Rolls to each new number, after Magic UI's Number Ticker. */
function Rolling({ value }: { value: number }) {
  const still = useReducedMotion();
  const spring = useSpring(value, { stiffness: 110, damping: 24 });
  const text = useTransform(spring, (n) => Math.round(n).toLocaleString('en-US'));
  useEffect(() => {
    if (still) spring.jump(value);
    else spring.set(value);
  }, [spring, still, value]);
  return <motion.span>{text}</motion.span>;
}
