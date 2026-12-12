import type { ReactNode } from 'react';
import { cn } from '@/lib/cn';

export function Section({
  id,
  children,
  className,
  labelledBy,
}: {
  id?: string;
  children: ReactNode;
  className?: string;
  labelledBy?: string;
}) {
  return (
    <section id={id} aria-labelledby={labelledBy} className={cn('mx-auto w-full max-w-[1200px] px-5 py-[clamp(60px,7vw,104px)] sm:px-8', className)}>
      {children}
    </section>
  );
}

export function SectionTitle({ id, children, className }: { id: string; children: ReactNode; className?: string }) {
  return (
    <h2
      id={id}
      className={cn(
        'font-display text-[clamp(2rem,4.2vw,3.25rem)] leading-[1.04] font-semibold tracking-[-0.02em] text-balance text-porcelain',
        className,
      )}
    >
      {children}
    </h2>
  );
}

export function Lede({ children, className }: { children: ReactNode; className?: string }) {
  return <p className={cn('max-w-[58ch] text-[17px] leading-[1.6] text-pretty text-mist-300', className)}>{children}</p>;
}
