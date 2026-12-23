'use client';

import { useEffect, useRef, useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { Command, TerminalFrame } from '@/components/ui/terminal';
import { cn } from '@/lib/cn';

export function CopyButton({ text, label, onFail }: { text: string; label: string; onFail?: (failed: boolean) => void }) {
  const [state, setState] = useState<'idle' | 'copied' | 'failed'>('idle');
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current);
  }, []);

  async function copy() {
    if (timer.current) clearTimeout(timer.current);
    try {
      if (!navigator.clipboard?.writeText) throw new Error('Clipboard API unavailable');
      await navigator.clipboard.writeText(text);
      setState('copied');
      onFail?.(false);
      timer.current = setTimeout(() => setState('idle'), 2000);
    } catch {
      setState('failed');
      onFail?.(true);
    }
  }

  const Icon = state === 'copied' ? Check : Copy;
  return (
    <>
      <button type="button" onClick={copy} aria-label={label} className="terminal-copy">
        <Icon size={14} aria-hidden /> {state === 'copied' ? 'Copied' : 'Copy'}
      </button>
      <span className="sr-only" aria-live="polite">
        {state === 'copied' ? 'Copied' : state === 'failed' ? 'Copy failed. Select the text manually.' : ''}
      </span>
    </>
  );
}

export function CopyCommand({
  command,
  className,
  label = 'Copy command',
  context = 'Terminal',
}: {
  command: string;
  className?: string;
  label?: string;
  context?: string;
}) {
  const [failed, setFailed] = useState(false);
  return (
    <TerminalFrame title={context} action={<CopyButton text={command} label={label} onFail={setFailed} />} className={cn('w-full', className)}>
      <pre>
        <code className="select-all">
          {command.split('\n').map((line, i) => (
            <span key={i} className="terminal-cmd">
              <b aria-hidden="true" className="select-none">{i === 0 ? '$ ' : '> '}</b>
              {i === 0 ? <Command text={line} /> : line}
              {'\n'}
            </span>
          ))}
        </code>
      </pre>
      {failed && (
        <p className="border-t border-amber/30 bg-amber/10 px-4 py-2 text-[13px] leading-snug text-amber">
          Copy failed. Select the command manually.
        </p>
      )}
    </TerminalFrame>
  );
}
