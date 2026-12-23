"use client";

import { Ban, CircleCheck, CircleX, Clock, LoaderCircle, RotateCw, type LucideIcon } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useCallback, useSyncExternalStore } from "react";
import { useShape } from "../lib/shape-context";
import { spring } from "../lib/springs";
import { cn } from "../lib/utils";

export type JobStatus = "queued" | "running" | "success" | "error" | "cancelled";

export const JOB_STATUS_LABEL: Record<JobStatus, string> = {
  queued: "Queued",
  running: "Running",
  success: "Succeeded",
  error: "Failed",
  cancelled: "Cancelled",
};

export const JOB_STATUS_ICON: Record<JobStatus, { icon: LucideIcon; className: string }> = {
  queued: { icon: Clock, className: "text-muted-foreground" },
  running: { icon: LoaderCircle, className: "animate-spin text-foreground motion-reduce:animate-none" },
  success: { icon: CircleCheck, className: "text-ok-text" },
  error: { icon: CircleX, className: "text-fail-text" },
  cancelled: { icon: Ban, className: "text-muted-foreground" },
};

// One clock for every mounted chip; it only runs while something is live.
let now = 0;
let timer: ReturnType<typeof setInterval> | undefined;
const listeners = new Set<() => void>();

function subscribeClock(listener: () => void) {
  listeners.add(listener);
  if (timer === undefined) {
    now = Date.now();
    timer = setInterval(() => {
      now = Date.now();
      listeners.forEach((notify) => notify());
    }, 1000);
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) {
      clearInterval(timer);
      timer = undefined;
    }
  };
}

const idle = () => () => {};

function toTime(value: string | number | null | undefined): number | null {
  if (value == null || value === "") return null;
  const time = typeof value === "number" ? value : Date.parse(value);
  return Number.isFinite(time) ? time : null;
}

/**
 * Milliseconds from start to finish, or to now (ticking each second) when
 * there is no finish. Null when a date is missing or unreadable.
 */
export function useElapsed(
  startedAt: string | number | null | undefined,
  finishedAt?: string | number | null,
): number | null {
  const start = toTime(startedAt);
  const end = toTime(finishedAt);
  const live = start !== null && (finishedAt == null || finishedAt === "");
  const current = useSyncExternalStore(
    live ? subscribeClock : idle,
    useCallback(() => (live ? now : 0), [live]),
    () => 0,
  );
  if (start === null) return null;
  const until = live ? current : end;
  return until === null ? null : Math.max(0, until - start);
}

export function formatElapsed(ms: number): string {
  const total = Number.isFinite(ms) ? Math.max(0, Math.floor(ms / 1000)) : 0;
  if (total < 60) return `${total}s`;
  const pad = (n: number) => String(n).padStart(2, "0");
  if (total < 3600) return `${Math.floor(total / 60)}m ${pad(total % 60)}s`;
  return `${Math.floor(total / 3600)}h ${pad(Math.floor((total % 3600) / 60))}m`;
}

export interface JobChipProps {
  status: JobStatus;
  /** Replaces the status word. */
  label?: string;
  startedAt?: string | number | null;
  finishedAt?: string | number | null;
  /** Shows a Retry button while the status is `error`. */
  onRetry?: () => void;
  size?: "default" | "compact";
  className?: string;
}

export function JobChip({
  status,
  label,
  startedAt,
  finishedAt,
  onRetry,
  size = "default",
  className,
}: JobChipProps) {
  const shape = useShape();
  const done = status === "success" || status === "error";
  // A finished job without a finish time has no honest duration.
  const timed = status === "running" || (status !== "queued" && finishedAt != null);
  const elapsed = useElapsed(timed ? startedAt : null, status === "running" ? null : finishedAt);
  const { icon: Icon, className: iconClass } = JOB_STATUS_ICON[status];

  return (
    <span className={cn("inline-flex max-w-full items-center gap-1", className)}>
      <span
        className={cn(
          "relative isolate inline-flex min-w-0 items-center overflow-hidden border border-border text-foreground",
          size === "compact" ? "h-5 gap-1 px-1.5 text-micro" : "h-6 gap-1.5 px-2 text-caption",
          status === "running" && "bg-hover",
          shape.button,
        )}
      >
        <AnimatePresence initial={false}>
          {done && (
            <motion.span
              key={status}
              aria-hidden
              className={cn(
                "absolute inset-0 -z-10 origin-left",
                status === "success" ? "bg-ok/15" : "bg-destructive-light",
              )}
              initial={{ scaleX: 0 }}
              animate={{ scaleX: 1 }}
              exit={{ opacity: 0 }}
              transition={spring.slow}
            />
          )}
        </AnimatePresence>
        <Icon
          aria-hidden
          className={cn("shrink-0", size === "compact" ? "size-3" : "size-3.5", iconClass)}
        />
        <span className="truncate">{label ?? JOB_STATUS_LABEL[status]}</span>
        {elapsed !== null && (
          <span className="shrink-0 tabular-nums text-muted-foreground">{formatElapsed(elapsed)}</span>
        )}
      </span>
      {status === "error" && onRetry && (
        <button
          type="button"
          onClick={onRetry}
          className={cn(
            "inline-flex h-6 min-w-6 shrink-0 cursor-pointer items-center gap-1 px-1.5 text-caption text-muted-foreground outline-none hover:bg-hover hover:text-foreground focus-visible:ring-2 focus-visible:ring-[color:var(--focus-ring)]",
            shape.button,
          )}
        >
          <RotateCw aria-hidden className="size-3" />
          Retry
        </button>
      )}
    </span>
  );
}
