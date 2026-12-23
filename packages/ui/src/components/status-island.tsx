"use client";

import { Popover } from "@base-ui/react/popover";
import { X } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { Button } from "./button";
import { JobChip, JOB_STATUS_ICON, JOB_STATUS_LABEL, type JobStatus } from "./job-chip";
import { useShape } from "../lib/shape-context";
import { cn } from "../lib/utils";

export interface IslandTask {
  id: string;
  label: string;
  detail?: string;
  status: JobStatus;
  /** 0-100. Pass only a measured value, never an estimate. */
  progress?: number;
  startedAt?: string | number | null;
  finishedAt?: string | number | null;
  onOpen?: () => void;
  onRetry?: () => void;
}

export interface StatusIslandProps {
  tasks: IslandTask[];
  /** Offers a dismiss button on finished tasks. */
  onDismiss?: (id: string) => void;
  className?: string;
}

const PANEL_WIDTH = 320;

function time(task: IslandTask) {
  const value = task.finishedAt ?? task.startedAt;
  const parsed = typeof value === "number" ? value : Date.parse(value ?? "");
  return Number.isFinite(parsed) ? parsed : 0;
}

function headline(tasks: IslandTask[]): IslandTask | undefined {
  const newest = (status?: JobStatus) =>
    tasks
      .filter((task) => !status || task.status === status)
      .sort((a, b) => time(b) - time(a))[0];
  return newest("running") ?? newest("error") ?? newest("queued") ?? newest();
}

/** Speaks status changes only, never the elapsed ticks. */
function useStatusAnnouncement(tasks: IslandTask[]) {
  const seen = useRef(new Map<string, JobStatus>());
  const [message, setMessage] = useState("");

  useEffect(() => {
    const changed = tasks.filter((task) => seen.current.get(task.id) !== task.status);
    seen.current = new Map(tasks.map((task) => [task.id, task.status]));
    if (changed.length) {
      setMessage(
        changed.map((task) => `${task.label}: ${JOB_STATUS_LABEL[task.status]}`).join(". "),
      );
    }
  }, [tasks]);

  return message;
}

export function StatusIsland({ tasks, onDismiss, className }: StatusIslandProps) {
  const shape = useShape();
  const [open, setOpen] = useState(false);
  const [pillScale, setPillScale] = useState(0.5);
  const popupRef = useRef<HTMLDivElement>(null);
  const announcement = useStatusAnnouncement(tasks);
  const current = headline(tasks);

  // Or the panel would reopen by itself when the next task arrives.
  if (!current && open) setOpen(false);
  if (!current) return null;

  const { icon: Icon, className: iconClass } = JOB_STATUS_ICON[current.status];
  const more = tasks.length - 1;

  return (
    <>
      <span className="sr-only" aria-live="polite">
        {announcement}
      </span>
      <Popover.Root open={open} onOpenChange={setOpen}>
        <Popover.Trigger
          className={cn(
            "inline-flex h-7 max-w-56 min-w-0 cursor-pointer items-center gap-1.5 border border-border bg-card px-2.5 text-caption text-foreground outline-none hover:bg-hover focus-visible:ring-2 focus-visible:ring-[color:var(--focus-ring)] aria-expanded:bg-active",
            shape.button,
            className,
          )}
          onClick={(event) =>
            setPillScale(Math.min(1, event.currentTarget.offsetWidth / PANEL_WIDTH))
          }
        >
          <Icon aria-hidden className={cn("size-3.5 shrink-0", iconClass)} />
          <span className="sr-only">Background jobs. {JOB_STATUS_LABEL[current.status]}: </span>
          <span className="truncate">{current.label}</span>
          {more > 0 && (
            <span className="shrink-0 tabular-nums text-muted-foreground">+{more}</span>
          )}
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Positioner
            sideOffset={6}
            collisionPadding={8}
            className="z-[var(--z-popover,60)] outline-none"
          >
            <Popover.Popup
              ref={popupRef}
              aria-label="Background jobs"
              style={{ width: PANEL_WIDTH, "--pill-scale": pillScale } as CSSProperties}
              className={cn(
                "max-h-[min(24rem,var(--available-height))] max-w-[var(--available-width)] origin-[var(--transform-origin)] overflow-y-auto border border-border bg-popover p-1 text-popover-foreground shadow-surface-4 outline-none",
                "transition-[transform,opacity] duration-200 ease-out motion-reduce:transition-none",
                "data-[starting-style]:[transform:scale(var(--pill-scale),0.2)] data-[starting-style]:opacity-0",
                "data-[ending-style]:[transform:scale(var(--pill-scale),0.2)] data-[ending-style]:opacity-0 data-[ending-style]:duration-150",
                shape.container,
              )}
            >
              <ul className="flex flex-col">
                {tasks.map((task) => (
                  <TaskRow
                    key={task.id}
                    task={task}
                    onOpen={
                      task.onOpen &&
                      (() => {
                        task.onOpen?.();
                        setOpen(false);
                      })
                    }
                    onDismiss={
                      onDismiss && task.status !== "running" && task.status !== "queued"
                        ? () => {
                            // The focused button is about to unmount.
                            popupRef.current?.focus();
                            onDismiss(task.id);
                          }
                        : undefined
                    }
                  />
                ))}
              </ul>
            </Popover.Popup>
          </Popover.Positioner>
        </Popover.Portal>
      </Popover.Root>
    </>
  );
}

function TaskRow({
  task,
  onOpen,
  onDismiss,
}: {
  task: IslandTask;
  onOpen?: () => void;
  onDismiss?: () => void;
}) {
  const shape = useShape();
  const progress =
    task.progress !== undefined && Number.isFinite(task.progress)
      ? Math.min(100, Math.max(0, task.progress))
      : null;
  const text = (
    <>
      <span className="block truncate text-body">{task.label}</span>
      {task.detail && (
        <span className="block truncate text-caption text-muted-foreground" title={task.detail}>
          {task.detail}
        </span>
      )}
    </>
  );

  return (
    <li className={cn("relative px-2 py-1.5", onOpen && "hover:bg-hover", shape.item)}>
      <div className="flex items-start gap-1">
        {onOpen ? (
          // ::after stretches the hit target over the whole row.
          <button
            type="button"
            onClick={onOpen}
            className="min-w-0 flex-1 cursor-pointer text-left outline-none after:absolute after:inset-0 after:rounded-[inherit] focus-visible:after:ring-2 focus-visible:after:ring-inset focus-visible:after:ring-[color:var(--focus-ring)]"
          >
            {text}
          </button>
        ) : (
          <div className="min-w-0 flex-1">{text}</div>
        )}
        {onDismiss && (
          <Button
            type="button"
            variant="ghost"
            size="icon-compact"
            className="z-10 shrink-0"
            aria-label={`Dismiss ${task.label}`}
            onClick={onDismiss}
          >
            <X />
          </Button>
        )}
      </div>
      <JobChip
        status={task.status}
        startedAt={task.startedAt}
        finishedAt={task.finishedAt}
        onRetry={task.onRetry}
        size="compact"
        className="pointer-events-none relative z-10 mt-1 [&_button]:pointer-events-auto"
      />
      {progress !== null && (
        <div
          role="progressbar"
          aria-label={`${task.label} progress`}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(progress)}
          className="mt-1.5 h-1 overflow-hidden rounded-full bg-active"
        >
          <div
            className="h-full origin-left bg-primary transition-transform duration-200 motion-reduce:transition-none"
            style={{ transform: `scaleX(${progress / 100})` }}
          />
        </div>
      )}
    </li>
  );
}
