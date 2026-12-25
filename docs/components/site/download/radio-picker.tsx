'use client';

import { useId, type KeyboardEvent } from 'react';
import { cn } from '@/lib/cn';

export function RadioPicker<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: readonly { value: T; label: string }[];
  value: T;
  onChange: (next: T) => void;
}) {
  const groupId = useId();

  const hasSelection = options.some((o) => o.value === value);

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const idx = options.findIndex((o) => o.value === value);
    let next = -1;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (idx + 1) % options.length;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (Math.max(idx, 0) - 1 + options.length) % options.length;
    if (e.key === 'Home') next = 0;
    if (e.key === 'End') next = options.length - 1;
    if (next < 0) return;
    e.preventDefault();
    const target = options[next];
    onChange(target.value);
    document.getElementById(`${groupId}-${target.value}`)?.focus();
  }

  return (
    <div className="flex min-w-0 flex-col gap-2">
      <span id={`${groupId}-label`} className="text-[13px] font-medium text-ash-400">
        {label}
      </span>
      <div
        role="radiogroup"
        aria-labelledby={`${groupId}-label`}
        onKeyDown={onKeyDown}
        className="flex w-fit max-w-full flex-wrap gap-1 rounded-xl border border-ink-700 bg-ink-950 p-1"
      >
        {options.map((opt, i) => {
          const checked = opt.value === value;
          return (
            <button
              key={opt.value}
              id={`${groupId}-${opt.value}`}
              role="radio"
              type="button"
              aria-checked={checked}
              tabIndex={checked || (!hasSelection && i === 0) ? 0 : -1}
              onClick={() => onChange(opt.value)}
              className={cn(
                'min-h-11 rounded-lg px-3 text-[13.5px] font-medium transition-[background-color,color] duration-150 sm:min-h-9 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-paper',
                checked
                  ? 'bg-paper text-ink-950'
                  : 'text-ash-300 hover:bg-ink-850 hover:text-paper',
              )}
            >
              {opt.label}
            </button>
          );
        })}
      </div>
    </div>
  );
}
