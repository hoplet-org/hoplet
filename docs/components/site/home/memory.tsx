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
      <div ref={root} className="memory">
        <div className="memory-head">
          <div>
            <SectionTitle id="memory-title" className="max-w-[11ch] text-[clamp(2.2rem,5vw,4rem)] leading-[1.02]">
              Your RAM is for your apps
            </SectionTitle>
            <p>
              Each square is 17 MB of a {gb} GB server. Hoplet takes <strong>one</strong>.
            </p>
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
          The striped squares are {RESERVE_MB} MB that Hoplet sets aside for Linux when it adds up your limits. App sizes are examples.{' '}
          <a href="https://github.com/hoplet-org/hoplet/blob/main/docs/performance-optimization-2026-11-24.md">
            hoplet-server measured {HOPLET_MB} MiB after startup
          </a>
          , and it uses more while it works.
        </p>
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
