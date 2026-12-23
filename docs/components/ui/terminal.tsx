'use client';
// Adapted from Magic UI: https://magicui.design/docs/components/terminal

import { useEffect, useRef, useState, type ReactNode } from 'react';
import { useInView, useReducedMotion } from 'motion/react';
import { cn } from '@/lib/cn';

export type TerminalLine =
  /** Typed out after a prompt. */
  | { cmd: string }
  /** Printed at once. `wait` is how long the command works before this line, in ms. */
  | { out: string; tone?: 'ok' | 'bad' | 'dim'; wait?: number }
  /** A spinner that turns into nothing once the next line prints, like the real CLI. */
  | { spin: string; wait?: number };

const PER_LETTER = 26;

export function TerminalFrame({ title, action, children, className }: { title: string; action?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <div className={cn('terminal', className)}>
      <div className="terminal-bar">
        <span aria-hidden="true" className="flex gap-[7px]"><i /><i /><i /></span>
        <span className="min-w-0 truncate">{title}</span>
        <span className="flex justify-end">{action}</span>
      </div>
      {children}
    </div>
  );
}

/**
 * Plays a session line by line once it scrolls into view. Lines hold their
 * space from the start, so nothing moves and screen readers get all of it.
 */
export function Terminal({ title, lines, action, className }: { title: string; lines: TerminalLine[]; action?: ReactNode; className?: string }) {
  const ref = useRef<HTMLPreElement>(null);
  const visible = useInView(ref, { amount: 0.4 });
  const still = useReducedMotion();
  const [line, setLine] = useState(0);
  const [letters, setLetters] = useState(0);
  const current = still ? undefined : lines[line];

  useEffect(() => {
    if (!visible || !current) return;
    const next = () => {
      setLine((n) => n + 1);
      setLetters(0);
    };
    if ('cmd' in current) {
      const typing = letters < current.cmd.length;
      const timer = setTimeout(() => (typing ? setLetters(letters + 1) : next()), typing ? (letters === 0 ? 450 : PER_LETTER) : 380);
      return () => clearTimeout(timer);
    }
    const timer = setTimeout(next, current.wait ?? 160);
    return () => clearTimeout(timer);
  }, [visible, current, letters]);

  return (
    <TerminalFrame title={title} action={action} className={className}>
      <pre ref={ref}>
        <code>
          {lines.map((item, i) => {
            const done = still || i < line;
            if ('cmd' in item) {
              const count = done ? item.cmd.length : i === line ? letters : 0;
              return (
                <span key={i} className="terminal-cmd" data-hidden={(!done && i !== line) || undefined}>
                  <b aria-hidden="true">$ </b>
                  <Command text={item.cmd} typed={i === line && !still ? count : undefined} />
                </span>
              );
            }
            if ('spin' in item) {
              return (
                <span key={i} aria-hidden="true" className="terminal-spin" data-hidden={i !== line || undefined}>
                  <span>{i === line && item.spin}</span>
                </span>
              );
            }
            return <span key={i} data-tone={item.tone} data-hidden={!done || undefined}>{item.out}</span>;
          })}
          <span className="terminal-cmd" aria-hidden="true" data-hidden={(!still && line < lines.length) || undefined}>
            <b>$ </b><i className="terminal-cursor" />
          </span>
        </code>
      </pre>
    </TerminalFrame>
  );
}

/** Program in bold, flags and strings set apart, as a shell with highlighting does it. */
export function Command({ text, typed }: { text: string; /** Letters shown so far. The rest keep their place. */ typed?: number }) {
  let start = 0;
  return text.split(/(\s+)/).map((part, i) => {
    const shown = typed === undefined ? part.length : Math.max(0, Math.min(part.length, typed - start));
    const cursor = typed !== undefined && typed >= start && typed < start + part.length;
    start += part.length;
    return (
      <span key={i} className={cn(part.trim() && 'whitespace-nowrap max-sm:whitespace-normal', i === 0 ? 'font-bold text-white' : part.startsWith('-') && 'whitespace-nowrap! text-ash-400')}>
        {part.slice(0, shown)}
        {cursor && <i className="terminal-cursor" />}
        {shown < part.length && <span className="opacity-0">{part.slice(shown)}</span>}
      </span>
    );
  });
}

/** hoplet.toml with line numbers and highlighting. */
export function TomlFile({ title, source, action, className }: { title: string; source: string; action?: ReactNode; className?: string }) {
  return (
    <TerminalFrame title={title} action={action} className={className}>
      <pre className="terminal-file">
        <code>
          {source.split('\n').map((text, i) => (
            <span key={i} style={{ animationDelay: `${i * 35}ms` }}>
              {text.split(/(^\[.*\]$|"[^"]*"|^\w+(?= =)|\b\w+(?= = ")|\b\d+\b)/).map((part, j) => (
                <span
                  key={j}
                  className={
                    part.startsWith('[') && part.endsWith(']') ? 'font-bold text-white'
                      : /^("|\d)/.test(part) ? 'text-term-ok'
                        : /^\w+$/.test(part) ? 'text-paper' : 'text-ash-400'
                  }
                >
                  {part}
                </span>
              ))}
              {'\n'}
            </span>
          ))}
        </code>
      </pre>
    </TerminalFrame>
  );
}
