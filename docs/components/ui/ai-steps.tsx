'use client';
// Adapted from Kokonut UI (MIT): AI Loading and AI Text Loading
// https://kokonutui.com/docs/components/ai-loading

import { AnimatePresence, motion } from 'motion/react';
import { cn } from '@/lib/cn';

export type AgentStep = {
  id: string;
  label: string;
  /** Shown beside the label once the step has finished. */
  result: string;
  status: 'running' | 'done';
  /** Log lines so far. Only the running step shows them. */
  lines: string[];
};

const EASE_OUT = [0.23, 1, 0.32, 1] as const;

/** A soft brightness wave through the letters. */
export function WaveText({ text, className }: { text: string; className?: string }) {
  return (
    <span className={className}>
      {[...text].map((char, i) => (
        <span key={i} className="ai-wave whitespace-pre" style={{ animationDelay: `${i * 0.05}s` }}>
          {char}
        </span>
      ))}
    </span>
  );
}

export function AgentSteps({ steps }: { steps: AgentStep[] }) {
  return (
    <ol>
      {steps.map((step, i) => {
        const done = step.status === 'done';
        return (
          <motion.li
            key={step.id}
            initial={{ opacity: 0, height: 0 }}
            animate={{ opacity: 1, height: 'auto' }}
            transition={{ duration: 0.35, ease: EASE_OUT }}
            className="relative overflow-hidden"
          >
            <span
              aria-hidden="true"
              className={cn(
                'absolute top-7 bottom-0 left-[7.5px] w-px origin-top bg-ink-600 transition-transform duration-500 ease-out-expo',
                done && i < steps.length - 1 ? 'scale-y-100' : 'scale-y-0',
              )}
            />
            <div className="flex gap-3 pb-3">
              <StepIcon done={done} />
              <div className="min-w-0 flex-1">
                <p className="flex flex-wrap items-baseline gap-x-3 text-[14.5px] leading-6">
                  <code className={cn('text-[13.5px] transition-colors duration-200', done ? 'text-ash-300' : 'text-paper')}>
                    {done ? step.label : <WaveText text={step.label} />}
                  </code>
                  {done && (
                    <motion.span initial={{ opacity: 0, x: -4 }} animate={{ opacity: 1, x: 0 }} transition={{ duration: 0.3, ease: EASE_OUT }} className="text-ash-400">
                      {step.result}
                    </motion.span>
                  )}
                </p>
                <AnimatePresence initial={false}>
                  {!done && step.lines.length > 0 && (
                    <motion.div
                      initial={{ height: 0, opacity: 0 }}
                      animate={{ height: step.lines.length * 23 + 4, opacity: 1 }}
                      exit={{ height: 0, opacity: 0 }}
                      transition={{ duration: 0.3, ease: EASE_OUT }}
                      className="overflow-hidden font-mono text-[12.5px] leading-[23px] text-ash-400"
                    >
                      {step.lines.map((line) => (
                        <motion.p key={line} initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ duration: 0.25 }} className="truncate pt-1 -mb-1">
                          {line}
                        </motion.p>
                      ))}
                    </motion.div>
                  )}
                </AnimatePresence>
              </div>
            </div>
          </motion.li>
        );
      })}
    </ol>
  );
}

function StepIcon({ done }: { done: boolean }) {
  return (
    <span className="relative mt-1 grid size-4 shrink-0 place-items-center">
      {done ? (
        <svg viewBox="0 0 16 16" fill="none" className="size-4">
          <motion.path
            d="M3.5 8.5 6.5 11.5 12.5 4.5"
            initial={{ pathLength: 0 }}
            animate={{ pathLength: 1 }}
            transition={{ duration: 0.3, ease: EASE_OUT }}
            stroke="#fff"
            strokeWidth="1.75"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      ) : (
        <svg viewBox="0 0 16 16" fill="none" className="size-3.5 animate-spin [animation-duration:.8s]">
          <circle cx="8" cy="8" r="6.25" stroke="#3d3d3d" strokeWidth="1.5" />
          <path d="M8 1.75a6.25 6.25 0 0 1 6.25 6.25" stroke="#fff" strokeWidth="1.5" strokeLinecap="round" />
        </svg>
      )}
    </span>
  );
}
