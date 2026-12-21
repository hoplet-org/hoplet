'use client';

import { useEffect, useRef, useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { cn } from '@/lib/cn';

export function CopyCommand({
  command,
  className,
  label = 'Copy command',
  context,
}: {
  command: string;
  className?: string;
  label?: string;
  context?: string;
}) {
  const [copied, setCopied] = useState(false);
  const [failed, setFailed] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current);
  }, []);

  async function copy() {
    if (timer.current) {
      clearTimeout(timer.current);
      timer.current = null;
    }

    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error('Clipboard API unavailable');
      }
      await navigator.clipboard.writeText(command);
      setCopied(true);
      setFailed(false);
      timer.current = setTimeout(() => {
        setCopied(false);
      }, 2000);
    } catch {
      setCopied(false);
      setFailed(true);
    }
  }

  const isMultiline = command.includes('\n');

  return (
    <div
      className={cn(
        'group flex min-w-0 w-full flex-col overflow-hidden rounded-lg border border-basalt-600 bg-basalt-950/80 transition-colors duration-150 hover:border-mist-400/50',
        className,
      )}
    >
      <div className="flex items-center justify-between gap-2 border-b border-basalt-700/80 bg-basalt-900/60 px-3.5 py-2">
        <span className="min-w-0 truncate text-[12px] font-medium text-mist-400">
          {context ?? 'Command'}
        </span>
        <button
          type="button"
          onClick={copy}
          aria-label={label}
          className="inline-flex min-h-9 shrink-0 items-center gap-1.5 rounded-md border border-basalt-600/80 bg-basalt-900 px-2.5 py-1 text-[12px] font-medium whitespace-nowrap text-mist-300 transition-colors duration-150 hover:border-mist-400/60 hover:bg-basalt-800 hover:text-porcelain focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-mulberry-soft sm:min-h-8"
        >
          {copied ? (
            <Check className="size-3.5 text-sage" aria-hidden="true" />
          ) : (
            <Copy className="size-3.5" aria-hidden="true" />
          )}
          <span>{copied ? 'Copied' : 'Copy'}</span>
        </button>
      </div>

      <div className="flex min-w-0 items-start gap-2.5 px-3.5 py-3 font-mono text-[13px] leading-relaxed text-porcelain">
        {!isMultiline && (
          <span aria-hidden="true" className="shrink-0 select-none text-mulberry-soft">
            $
          </span>
        )}
        {isMultiline ? (
          <code className="min-w-0 flex-1 select-all whitespace-pre-wrap break-words [overflow-wrap:anywhere]">
            {command}
          </code>
        ) : (
          <div className="min-w-0 flex-1 overflow-x-auto pb-0.5">
            <code className="block w-max select-all whitespace-pre">
              {command}
            </code>
          </div>
        )}
      </div>

      {failed && (
        <p className="border-t border-amber/30 bg-amber/10 px-3.5 py-2 text-[12px] leading-snug text-amber">
          Copy failed. Select the command manually.
        </p>
      )}

      <span className="sr-only" aria-live="polite">
        {copied ? 'Copied' : failed ? 'Copy failed. Select the command manually.' : ''}
      </span>
    </div>
  );
}
