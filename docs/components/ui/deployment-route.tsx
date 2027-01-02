'use client';

// Adapted from the Tracing Beam by Aceternity UI (Manu Arora): a dot-capped rail lit by a travelling gradient.
// https://ui.aceternity.com/components/tracing-beam
// Here the scroll-driven SVG path is a staged route: vertical on small screens, horizontal from `sm` up.

import { motion, useReducedMotion, type Variants } from 'motion/react';
import type { LucideIcon } from 'lucide-react';

export type RouteStop = { icon: LucideIcon; name: string; role: string };

const STEP = 0.4;

export function DeploymentRoute({ label, stops, className = '' }: {
  label: string; stops: RouteStop[]; className?: string;
}) {
  const still = useReducedMotion();
  const timed = (delay: number, duration: number) =>
    still ? { duration: 0 } : { delay, duration, ease: 'easeInOut' as const };
  const draw = (from: { scaleX: number } | { scaleY: number }, i: number): Variants => ({
    idle: from,
    lit: { scaleX: 1, scaleY: 1, transition: timed(i * STEP, STEP) },
  });
  const arrive = (i: number): Variants => ({
    idle: { opacity: 0 },
    lit: { opacity: 1, transition: timed(i * STEP, 0.25) },
  });

  return (
    <motion.ol aria-label={label} initial="idle" whileInView="lit" viewport={{ once: true, amount: 0.3 }}
      className={`mx-auto grid w-fit list-none sm:w-full sm:grid-cols-4 ${className}`}>
      {stops.map(({ icon: Icon, name, role }, i) => {
        const last = i === stops.length - 1;
        // The final leg turns green as it reaches the selected machine.
        const tone = i === stops.length - 2 ? 'from-paper to-term-ok' : 'from-ink-600 to-paper';
        return (
          <li key={role} className="relative flex items-center gap-4 pb-8 last:pb-0 sm:flex-col sm:gap-2 sm:pb-0 sm:text-center">
            {!last && (
              <span aria-hidden>
                <span className="absolute top-14 bottom-0 left-7 w-px bg-ink-600 sm:hidden">
                  <motion.span variants={draw({ scaleY: 0 }, i)} className={`absolute inset-0 origin-top bg-gradient-to-b ${tone}`} />
                </span>
                <span className="absolute top-7 left-[calc(50%+1.75rem)] hidden h-px w-[calc(100%-3.5rem)] bg-ink-600 sm:block">
                  <motion.span variants={draw({ scaleX: 0 }, i)} className={`absolute inset-0 origin-left bg-gradient-to-r ${tone}`} />
                </span>
              </span>
            )}
            <span className="relative grid size-14 shrink-0 place-items-center rounded-2xl border border-ink-600 bg-ink-900 shadow-xl">
              <motion.span aria-hidden variants={arrive(i)}
                className={`absolute -inset-px rounded-2xl border ${last ? 'border-term-ok bg-term-ok/10 shadow-[0_0_32px_-4px] shadow-term-ok/50' : 'border-ash-400'}`} />
              <Icon aria-hidden size={24} strokeWidth={1.5} className={`relative ${last ? 'text-term-ok' : ''}`} />
            </span>
            <span className="grid gap-0.5">
              <code className={`text-sm ${last ? 'font-semibold text-term-ok' : ''}`}>{name}</code>
              <span className="text-sm text-ash-400">{role}</span>
            </span>
          </li>
        );
      })}
    </motion.ol>
  );
}
