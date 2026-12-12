'use client';

import { useEffect, useRef, useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { cn } from '@/lib/cn';

export function CopyCommand({
  command,
  className,
  label = 'Copy install command',
}: {
  command: string;
  className?: string;
  label?: string;
}) {
  const [copied, setCopied] = useState(false);
  const [failed, setFailed] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current);
  }, []);

  async function copy() {
    try {
      await navigator.clipboard.writeText(command);
      setCopied(true);
      setFailed(false);
    } catch {
      setFailed(true);
    }
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      setCopied(false);
      setFailed(false);
    }, 1800);
  }

  return (
    <div
      className={cn(
        'group flex min-w-0 items-stretch overflow-hidden rounded-lg border border-basalt-600 bg-basalt-950/80 font-mono text-[13px] text-mist-300 transition-colors duration-150 hover:border-mist-400/50',
        className,
      )}
    >
      <span aria-hidden className="flex select-none items-center pl-4 text-mulberry-soft">
        $
      </span>
      <code className="min-w-0 flex-1 overflow-x-auto whitespace-nowrap px-3 py-3 [scrollbar-width:none]">
        {command}
      </code>
      <button
        type="button"
        onClick={copy}
        aria-label={label}
        className="flex shrink-0 items-center gap-1.5 border-l border-basalt-600 px-3.5 text-mist-400 transition-colors duration-150 hover:bg-basalt-800 hover:text-porcelain focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-mulberry-soft"
      >
        {copied ? <Check className="size-4 text-sage" aria-hidden /> : <Copy className="size-4" aria-hidden />}
        <span className="sr-only" aria-live="polite">
          {copied ? 'Copied' : failed ? 'Copy failed. Select the command and copy it manually.' : ''}
        </span>
      </button>
    </div>
  );
}
