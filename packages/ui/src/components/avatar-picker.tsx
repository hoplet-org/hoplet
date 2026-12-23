"use client";

import { motion } from "motion/react";
import { useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { cn } from "../lib/utils";
import { useShape } from "../lib/shape-context";
import { spring } from "../lib/springs";
import { AVATAR_PRESETS, avatarPreset, UserAvatar } from "./user-avatar";

export interface AvatarPickerProps {
  /** A preset id, `""`/null for initials, or anything else for a custom image. */
  value?: string | null;
  /** Receives a preset id, or `""` for initials. */
  onChange: (id: string) => void;
  name: string;
  disabled?: boolean;
  className?: string;
  /** Loadable URL of a custom image, for the preview. `value` is never loaded. */
  previewUrl?: string | null;
  hidePreview?: boolean;
  /** Offer the initials option. */
  allowInitials?: boolean;
  /** Turn off when choosing saves immediately: arrows then only move focus. */
  selectOnArrow?: boolean;
}

export function AvatarPicker({
  value,
  onChange,
  name,
  disabled = false,
  className,
  previewUrl,
  hidePreview = false,
  allowInitials = true,
  selectOnArrow = true,
}: AvatarPickerProps) {
  const shape = useShape();
  const ringId = useId();
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const [focused, setFocused] = useState<number | null>(null);

  const current = value ?? "";
  const ids = [...AVATAR_PRESETS.map((p) => p.id), ...(allowInitials ? [""] : [])];
  const checked = ids.indexOf(current);
  const tabStop = focused ?? Math.max(0, checked);
  const preset = avatarPreset(current);
  const caption = preset?.label ?? (current ? "Custom image" : "Initials");

  function choose(id: string) {
    if (!disabled) onChange(id);
  }

  function onKeyDown(e: KeyboardEvent, index: number) {
    const last = ids.length - 1;
    const next =
      e.key === "ArrowRight" || e.key === "ArrowDown"
        ? index === last ? 0 : index + 1
        : e.key === "ArrowLeft" || e.key === "ArrowUp"
          ? index === 0 ? last : index - 1
          : e.key === "Home" ? 0 : e.key === "End" ? last : null;
    if (next === null) return;
    e.preventDefault();
    refs.current[next]?.focus();
    if (selectOnArrow && ids[next] !== current) choose(ids[next]!);
  }

  function radio(id: string, index: number, label: string, children: ReactNode, extra: string) {
    const selected = index === checked;
    return (
      <button
        key={id || "initials"}
        ref={(el) => {
          refs.current[index] = el;
        }}
        type="button"
        role="radio"
        aria-checked={selected}
        aria-label={label}
        aria-disabled={disabled || undefined}
        title={label}
        tabIndex={index === tabStop ? 0 : -1}
        onClick={() => choose(id)}
        onFocus={() => setFocused(index)}
        onKeyDown={(e) => onKeyDown(e, index)}
        className={cn(
          "relative cursor-pointer p-1 outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--focus-ring)] aria-disabled:cursor-default aria-disabled:opacity-50",
          shape.container,
          extra,
        )}
      >
        {children}
        {selected ? (
          <motion.span
            layoutId={ringId}
            aria-hidden
            transition={spring.moderate}
            className={cn("pointer-events-none absolute inset-0 border-2 border-primary", shape.container)}
          />
        ) : null}
      </button>
    );
  }

  return (
    <div className={cn("flex flex-col items-center gap-4 sm:flex-row sm:items-start", className)}>
      {hidePreview ? null : (
        <div className="flex w-24 shrink-0 flex-col items-center gap-1.5">
          <motion.div
            key={current}
            initial={{ scale: 0.8, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            transition={spring.slow}
          >
            <UserAvatar
              name={name}
              avatarUrl={preset ? current : current ? previewUrl : null}
              className={cn("size-20 text-title", shape.container)}
            />
          </motion.div>
          <p className="w-full truncate text-center text-caption text-muted-foreground">{caption}</p>
        </div>
      )}
      <div
        role="radiogroup"
        aria-label="Avatar"
        onBlur={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget)) setFocused(null);
        }}
        // 12 presets fill 4 and 6 columns evenly; initials takes its own row.
        className="grid w-full min-w-0 flex-1 grid-cols-4 gap-1 sm:grid-cols-6"
      >
        {AVATAR_PRESETS.map((p, i) =>
          radio(p.id, i, p.label, <span className={cn("block aspect-square overflow-hidden", shape.item)}>{p.render("size-full block")}</span>, ""),
        )}
        {allowInitials
          ? radio(
              "",
              AVATAR_PRESETS.length,
              "Initials",
              <span className="flex items-center justify-center gap-2 text-caption text-foreground">
                <UserAvatar name={name} className="size-6" />
                Initials
              </span>,
              "col-span-full",
            )
          : null}
      </div>
    </div>
  );
}
