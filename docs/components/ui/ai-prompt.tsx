'use client';
// Adapted from Kokonut UI (MIT): https://kokonutui.com/docs/components/ai-prompt
// A picture of a prompt box, not an input.

import { AnimatePresence, motion } from 'motion/react';
import { ArrowUp, Plus } from 'lucide-react';
import { HopletIcon } from '@/components/hoplet-mark';
import { cn } from '@/lib/cn';

export function AIPrompt({ text, placeholder, responding, pressed }: { text: string; placeholder: string; responding: boolean; pressed: boolean }) {
  return (
    <div className="rounded-[22px] bg-white/[0.05] p-1">
      <div className={cn('rounded-[18px] bg-ink-850 ring-1 transition-shadow duration-300', text ? 'ring-white/30' : 'ring-white/10')}>
        <div className="relative h-[58px] px-4 pt-3.5 text-[15.5px] leading-relaxed">
          <AnimatePresence initial={false}>
            {text ? (
              <motion.p key="text" exit={{ opacity: 0, y: -14 }} transition={{ duration: 0.25 }} className="absolute inset-x-4 truncate [direction:ltr]">
                {text}
                <span className="ml-px inline-block h-[1.15em] w-[2px] bg-white align-[-0.2em]" />
              </motion.p>
            ) : (
              <motion.p key={placeholder} initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.25 }} className="absolute inset-x-4 text-ash-400">
                {placeholder}
              </motion.p>
            )}
          </AnimatePresence>
        </div>
        <div className="flex items-center gap-2 px-2.5 pb-2.5">
          <span className="grid size-8 place-items-center rounded-full text-ash-300 ring-1 ring-white/15">
            <Plus size={15} />
          </span>
          <span className="flex h-8 items-center gap-1.5 rounded-full px-3 text-[13px] text-ash-300 ring-1 ring-white/15">
            <HopletIcon className="size-4" /> Hoplet MCP
          </span>
          <motion.span
            animate={{ scale: pressed ? 0.86 : 1 }}
            transition={{ duration: 0.14 }}
            className={cn(
              'relative ml-auto grid size-9 place-items-center rounded-full transition-colors duration-200',
              text || responding ? 'bg-white text-black' : 'bg-ink-700 text-ash-400',
            )}
          >
            <AnimatePresence initial={false} mode="wait">
              <motion.span
                key={String(responding)}
                initial={{ opacity: 0, scale: 0.6 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.6 }}
                transition={{ duration: 0.12 }}
              >
                {responding ? <span className="block size-3 rounded-[3px] bg-current" /> : <ArrowUp size={18} />}
              </motion.span>
            </AnimatePresence>
          </motion.span>
        </div>
      </div>
    </div>
  );
}
