"use client";

import {
  forwardRef,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type SyntheticEvent,
} from "react";
import { LoaderCircle } from "lucide-react";
import { useReducedMotion } from "motion/react";
import { cn } from "../lib/utils";
import { useShape } from "../lib/shape-context";
import { useSizeVariant } from "../lib/size-context";
import { buttonVariants, type ButtonSize } from "./button";

const EMPTY = "inset(0 100% 0 0)";
const FULL = "inset(0 0% 0 0)";
const DRAIN_MS = 160;
const HINT_MS = 1600;
const ARM_MS = 4000;

const tones = {
  danger: {
    rest: "bg-fail/15 not-disabled:hover:bg-fail/20 text-fail-text",
    fill: "bg-fail-text text-background",
  },
  warning: {
    rest: "bg-warn/15 not-disabled:hover:bg-warn/20 text-warn-text",
    fill: "bg-warn-text text-background",
  },
};

interface HoldButtonProps
  extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "type" | "onClick"> {
  /** Called once per completed hold. */
  onHold: () => void;
  tone?: "danger" | "warning";
  /** How long the press must last, in ms. */
  holdMs?: number;
  loading?: boolean;
  /** Omitted, follows the surrounding SizeProvider. */
  size?: ButtonSize;
}

type Hold = { key: string | null; pointerId: number | null; timer: number; done: boolean };

function chain<E extends SyntheticEvent>(theirs: ((e: E) => void) | undefined, ours: (e: E) => void) {
  return (e: E) => {
    theirs?.(e);
    ours(e);
  };
}

const HoldButton = forwardRef<HTMLButtonElement, HoldButtonProps>(function HoldButton(
  {
    onHold,
    tone = "danger",
    holdMs = 900,
    loading = false,
    disabled,
    size,
    className,
    children,
    "aria-label": ariaLabel,
    "aria-describedby": describedBy,
    onPointerDown,
    onPointerUp,
    onPointerMove,
    onPointerLeave,
    onPointerCancel,
    onLostPointerCapture,
    onKeyDown,
    onKeyUp,
    onBlur,
    onContextMenu,
    ...props
  },
  ref
) {
  const shape = useShape();
  const contextSize = useSizeVariant();
  const compact = size
    ? size === "compact" || size === "sm" || size === "icon-compact" || size === "icon-sm"
    : contextSize === "compact";
  const iconOnly = size?.startsWith("icon") ?? false;
  const reducedMotion = useReducedMotion();
  const descriptionId = useId();
  const off = !!disabled || loading;

  const fillRef = useRef<HTMLSpanElement>(null);
  const holdRef = useRef<Hold | null>(null);
  const hintTimer = useRef(0);
  const armTimer = useRef(0);
  const [hint, setHint] = useState(false);
  const [armed, setArmed] = useState(false);

  // The latest callback, so a parent rerender mid-hold cannot fire a stale one.
  const onHoldRef = useRef(onHold);
  onHoldRef.current = onHold;

  const disarm = useCallback(() => {
    window.clearTimeout(armTimer.current);
    setArmed(false);
  }, []);

  const hideHint = useCallback(() => {
    window.clearTimeout(hintTimer.current);
    setHint(false);
  }, []);

  /** Ends the current hold and drains the fill. Returns the hold it ended. */
  const release = useCallback(() => {
    const hold = holdRef.current;
    if (!hold) return null;
    holdRef.current = null;
    window.clearTimeout(hold.timer);
    const fill = fillRef.current;
    if (fill?.animate) {
      const from = getComputedStyle(fill).clipPath;
      fill.getAnimations().forEach((a) => a.cancel());
      fill.animate([{ clipPath: from }, { clipPath: EMPTY }], {
        duration: DRAIN_MS,
        easing: reducedMotion ? "steps(1, start)" : "ease-out",
      });
    }
    return hold;
  }, [reducedMotion]);

  const start = (key: string | null, pointerId: number | null) => {
    if (off || holdRef.current) return;
    hideHint();
    disarm();
    const hold: Hold = { key, pointerId, done: false, timer: 0 };
    // A timer, not the animation, decides completion: rAF may be throttled.
    hold.timer = window.setTimeout(() => {
      hold.done = true;
      onHoldRef.current();
    }, holdMs);
    holdRef.current = hold;
    const fill = fillRef.current;
    fill?.getAnimations?.().forEach((a) => a.cancel());
    // WAAPI, because the global reduced-motion rule flattens CSS transitions
    // and the fill would read as complete the moment the press starts.
    fill?.animate?.([{ clipPath: EMPTY }, { clipPath: FULL }], {
      duration: holdMs,
      easing: reducedMotion ? "steps(4, end)" : "linear",
      fill: "forwards",
    });
  };

  const finish = () => {
    const hold = release();
    if (hold && !hold.done) {
      window.clearTimeout(hintTimer.current);
      setHint(true);
      hintTimer.current = window.setTimeout(() => setHint(false), HINT_MS);
    }
  };

  useEffect(() => {
    if (!off) return;
    release();
    disarm();
    hideHint();
  }, [off, release, disarm, hideHint]);

  useEffect(() => {
    const cancel = () => void release();
    window.addEventListener("blur", cancel);
    return () => window.removeEventListener("blur", cancel);
  }, [release]);

  useEffect(
    () => () => {
      window.clearTimeout(holdRef.current?.timer);
      holdRef.current = null;
      window.clearTimeout(hintTimer.current);
      window.clearTimeout(armTimer.current);
    },
    []
  );

  const content = (
    <span className="inline-grid place-items-center [&>*]:col-start-1 [&>*]:row-start-1">
      <span
        className={cn(
          "inline-flex items-center justify-center gap-1.5 [&_svg]:size-4 [&_svg]:shrink-0",
          (loading || (!iconOnly && (hint || armed))) && "opacity-0"
        )}
      >
        {children}
      </span>
      {!iconOnly && (
        <>
          <span aria-hidden className={cn(!(hint && !armed && !loading) && "invisible")}>
            Hold to confirm
          </span>
          {armed && <span aria-hidden>Press again</span>}
        </>
      )}
      {loading && (
        <LoaderCircle aria-hidden className="size-4 animate-spin motion-reduce:animate-none" />
      )}
    </span>
  );

  return (
    <>
      <button
        {...props}
        ref={ref}
        type="button"
        disabled={off}
        aria-busy={loading || undefined}
        aria-label={armed ? "Press again to confirm" : ariaLabel}
        aria-describedby={cn(describedBy, descriptionId)}
        className={cn(
          buttonVariants({
            variant: "destructive",
            size: iconOnly ? (compact ? "icon-compact" : "icon") : compact ? "compact" : "default",
          }),
          tones[tone].rest,
          "touch-manipulation [-webkit-touch-callout:none] [-webkit-user-select:none]",
          shape.button,
          className
        )}
        onPointerDown={chain(onPointerDown, (e) => {
          if (!e.isPrimary || e.button !== 0 || off) return;
          e.currentTarget.setPointerCapture?.(e.pointerId);
          start(null, e.pointerId);
        })}
        onPointerUp={chain(onPointerUp, (e) => {
          if (holdRef.current?.pointerId === e.pointerId) finish();
        })}
        onPointerMove={chain(onPointerMove, (e) => {
          if (holdRef.current?.pointerId !== e.pointerId) return;
          // Pointer capture suppresses pointerleave, so check the bounds.
          const r = e.currentTarget.getBoundingClientRect();
          if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) {
            release();
          }
        })}
        onPointerLeave={chain(onPointerLeave, (e) => {
          if (holdRef.current?.pointerId === e.pointerId) release();
        })}
        onPointerCancel={chain(onPointerCancel, (e) => {
          if (holdRef.current?.pointerId === e.pointerId) release();
        })}
        onLostPointerCapture={chain(onLostPointerCapture, (e) => {
          if (holdRef.current?.pointerId === e.pointerId) release();
        })}
        onKeyDown={chain(onKeyDown, (e) => {
          if (e.key !== " " && e.key !== "Enter") return;
          e.preventDefault();
          if (!e.repeat) start(e.key, null);
        })}
        onKeyUp={chain(onKeyUp, (e) => {
          if (e.key !== " " && e.key !== "Enter") return;
          e.preventDefault();
          if (holdRef.current?.key === e.key) finish();
        })}
        onBlur={chain(onBlur, () => void release())}
        onContextMenu={chain(onContextMenu, (e) => e.preventDefault())}
        onClick={(e) => {
          // Pointer clicks carry detail >= 1 and our key handling suppresses
          // the native click, so detail 0 is assistive tech or a script.
          if (e.detail !== 0 || off || holdRef.current) return;
          hideHint();
          if (armed) {
            disarm();
            onHoldRef.current();
          } else {
            setArmed(true);
            armTimer.current = window.setTimeout(() => setArmed(false), ARM_MS);
          }
        }}
      >
        {content}
        <span
          ref={fillRef}
          aria-hidden
          className={cn(
            "pointer-events-none absolute inset-0 flex items-center justify-center rounded-[inherit]",
            tones[tone].fill
          )}
          style={{ clipPath: EMPTY }}
        >
          {content}
        </span>
      </button>
      <span id={descriptionId} className="sr-only">
        Press and hold to confirm
      </span>
      <span role="status" className="sr-only">
        {armed ? "Press again to confirm" : hint ? "Hold to confirm" : ""}
      </span>
    </>
  );
});

export { HoldButton };
export type { HoldButtonProps };
