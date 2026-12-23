"use client";

import { useId } from "react";
import { motion } from "motion/react";
import { Check } from "lucide-react";
import { spring } from "../lib/springs";
import { useShape } from "../lib/shape-context";
import { cn } from "../lib/utils";

export interface StepperStep<Id extends string | number = string> {
  id: Id;
  label: string;
  /** Blocks going back to this step, e.g. while a request is pending. */
  disabled?: boolean;
}

export interface StepperProps<Id extends string | number = string> {
  steps: readonly StepperStep<Id>[];
  /** Id of the step being shown. */
  current: Id;
  /** Makes completed steps clickable. Future steps never are. */
  onStepSelect?: (id: Id) => void;
  /** Accessible name of the navigation landmark. */
  "aria-label"?: string;
  className?: string;
}

/** Step indicator. The flow that owns it renders the step content. */
export function Stepper<Id extends string | number = string>({
  steps,
  current,
  onStepSelect,
  "aria-label": ariaLabel = "Steps",
  className,
}: StepperProps<Id>) {
  const shape = useShape();
  const layoutId = useId();
  const currentIndex = steps.findIndex((step) => step.id === current);

  return (
    <nav aria-label={ariaLabel} className={cn("@container/stepper w-full", className)}>
      <ol className="flex items-center gap-2">
        {steps.map((step, index) => {
          const active = index === currentIndex;
          const completed = index < currentIndex;
          const last = index === steps.length - 1;

          const content = (
            <>
              <span
                className={cn(
                  "relative flex size-5 shrink-0 items-center justify-center rounded-full text-micro font-semibold tabular-nums transition-colors duration-160",
                  active
                    ? "text-primary-foreground"
                    : completed
                      ? "bg-primary/20 text-primary"
                      : "border border-border bg-surface text-muted-foreground",
                )}
              >
                {active && (
                  <motion.span
                    aria-hidden
                    layoutId={layoutId}
                    transition={spring.slow}
                    className="absolute inset-0 bg-primary"
                    style={{ borderRadius: 9999 }}
                  />
                )}
                <span className="relative z-10">
                  {completed ? <Check className="size-3" strokeWidth={2.5} aria-hidden /> : index + 1}
                </span>
              </span>
              <span className={cn("truncate", !active && "@max-md/stepper:sr-only")}>{step.label}</span>
              {completed && <span className="sr-only">, completed</span>}
            </>
          );

          const itemClass = cn(
            "flex min-w-0 items-center gap-2 px-1 py-1 text-caption font-medium whitespace-nowrap",
            active || completed ? "text-foreground" : "text-muted-foreground",
          );

          return (
            <li
              key={step.id}
              aria-current={active ? "step" : undefined}
              className={cn(
                "flex items-center gap-2",
                last ? "flex-none" : "flex-auto",
                active ? "min-w-0" : "@max-md/stepper:shrink-0",
                last && active && "shrink",
              )}
            >
              {completed && onStepSelect ? (
                <button
                  type="button"
                  disabled={step.disabled}
                  onClick={() => onStepSelect(step.id)}
                  className={cn(
                    itemClass,
                    shape.item,
                    "cursor-pointer outline-none transition-colors duration-80 hover:bg-hover focus-visible:ring-1 focus-visible:ring-[color:var(--focus-ring)] disabled:pointer-events-none disabled:opacity-50",
                  )}
                >
                  {content}
                </button>
              ) : (
                <span className={itemClass}>{content}</span>
              )}
              {!last && (
                <span
                  aria-hidden
                  className={cn(
                    "h-px min-w-2 flex-1 transition-colors duration-160",
                    completed ? "bg-primary/40" : "bg-border",
                  )}
                />
              )}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}
