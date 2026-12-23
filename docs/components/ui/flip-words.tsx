'use client';
// Adapted from Aceternity UI: https://ui.aceternity.com/components/flip-words

import { AnimatePresence, motion } from 'motion/react';
import { cn } from '@/lib/cn';

/** Animates between words. The parent owns which one is showing. */
export function FlipWords({ word, className }: { word: string; className?: string }) {
  return (
    <span className={cn('relative inline-block whitespace-nowrap', className)}>
      <AnimatePresence initial={false}>
        <motion.span
          key={word}
          initial={{ opacity: 0, y: 10 }}
          animate={{ opacity: 1, y: 0, position: 'relative' }}
          exit={{ opacity: 0, y: -32, x: 32, filter: 'blur(8px)', scale: 1.6, position: 'absolute' }}
          transition={{ type: 'spring', stiffness: 110, damping: 14 }}
          className="top-0 left-0 inline-block"
        >
          {[...word].map((letter, i) => (
            <motion.span
              key={i}
              initial={{ opacity: 0, y: 10, filter: 'blur(8px)' }}
              animate={{ opacity: 1, y: 0, filter: 'blur(0px)' }}
              transition={{ delay: i * 0.03, duration: 0.2 }}
              className="inline-block whitespace-pre"
            >
              {letter}
            </motion.span>
          ))}
        </motion.span>
      </AnimatePresence>
    </span>
  );
}
