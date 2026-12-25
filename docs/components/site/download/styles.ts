export const inlineCodeCls = 'font-mono text-[0.9em] text-paper break-words [overflow-wrap:anywhere]';

export const focusCls =
  'focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-paper';

export const linkCls = `inline-flex min-h-11 w-fit items-center rounded-sm text-[15px] text-ash-300 underline-offset-4 hover:text-paper hover:underline ${focusCls}`;

export const inlineLinkCls = `rounded-sm text-paper underline underline-offset-4 hover:opacity-80 ${focusCls}`;

export const primaryButtonCls =
  'inline-flex min-h-12 w-fit items-center gap-2 rounded-full bg-paper px-5 text-[15px] font-semibold text-ink-950 transition-[background-color,transform] duration-150 hover:bg-[#d9d9d9] active:scale-[0.98] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper';

export const secondaryButtonCls =
  'inline-flex min-h-12 w-fit items-center gap-2 rounded-full border border-ink-600 px-5 text-[15px] font-semibold text-paper transition-[background-color,transform] duration-150 hover:bg-ink-850 active:scale-[0.98] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-paper';

export const headingCls =
  'font-display text-[clamp(1.75rem,3vw,2.25rem)] leading-[1.1] font-[650] tracking-[-0.025em] text-paper';
