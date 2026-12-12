import type { ReactNode } from 'react';
import { cn } from '@/lib/cn';

/**
 * Rig's structural device: four corner brackets around something that is "here".
 * Brackets sit just outside the box so the content keeps its own border.
 */
export function CornerFrame({
  children,
  className,
  bracketClassName = 'border-mist-400/70',
  size = 14,
  offset = 6,
}: {
  children: ReactNode;
  className?: string;
  bracketClassName?: string;
  size?: number;
  offset?: number;
}) {
  const style = { width: size, height: size };
  const o = -offset;
  return (
    <div className={cn('relative', className)}>
      <span aria-hidden className={cn('pointer-events-none absolute border-t border-l', bracketClassName)} style={{ ...style, top: o, left: o }} />
      <span aria-hidden className={cn('pointer-events-none absolute border-t border-r', bracketClassName)} style={{ ...style, top: o, right: o }} />
      <span aria-hidden className={cn('pointer-events-none absolute border-b border-l', bracketClassName)} style={{ ...style, bottom: o, left: o }} />
      <span aria-hidden className={cn('pointer-events-none absolute border-b border-r', bracketClassName)} style={{ ...style, bottom: o, right: o }} />
      {children}
    </div>
  );
}
