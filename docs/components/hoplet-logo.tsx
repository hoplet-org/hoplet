import { HopletMark } from '@/components/hoplet-mark';
import { cn } from '@/lib/cn';

/** Grasshopper and name. Size it with a font-size class. */
export function HopletWordmark({ className }: { className?: string }) {
  return (
    <span className={cn('inline-flex items-end gap-[0.3em]', className)}>
      <HopletMark className="mb-[0.08em] h-[1.02em] w-auto shrink-0" />
      <span className="leading-none font-[750] tracking-[-0.045em]">hoplet</span>
    </span>
  );
}
