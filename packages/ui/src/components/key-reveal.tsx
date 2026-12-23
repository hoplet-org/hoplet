"use client";

import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { Check, Copy, Eye, EyeOff, LoaderCircle } from "lucide-react";
import { useReducedMotion } from "motion/react";
import { copyText } from "../lib/clipboard";
import { cn } from "../lib/utils";
import { useShape } from "../lib/shape-context";
import { useSize, type SizeVariant } from "../lib/size-context";
import { Button } from "./button";

/** Fixed width, so the mask says nothing about the secret's length. */
const MASK = "••••••••••••";
const REVEAL_MS = 200;
const REVEAL_LIMIT = 128;
const COPIED_MS = 1600;

const ERRORS = {
  reveal: "Could not reveal",
  copy: "Could not copy",
  blocked: "Copy blocked. Select the text.",
};

interface KeyRevealProps {
  /** A value already in memory. Stays out of the DOM until revealed. */
  value?: string;
  /** Fetches on first show. A returned string is held only while shown. */
  onReveal?: () => string | void | Promise<string | void>;
  revealed?: boolean;
  onRevealedChange?: (revealed: boolean) => void;
  /** For tokens that are shown once. */
  defaultRevealed?: boolean;
  label?: string;
  /** Names the show and copy buttons when no label is visible, e.g. in a table row. */
  "aria-label"?: string;
  copyable?: boolean;
  onCopy?: () => void;
  /** Supplies the text to copy without revealing it. */
  copyValue?: () => string | Promise<string>;
  /** Multi-line values. Otherwise the value scrolls sideways. */
  wrap?: boolean;
  size?: SizeVariant;
  disabled?: boolean;
  className?: string;
}

function KeyReveal({
  value,
  onReveal,
  revealed,
  onRevealedChange,
  defaultRevealed = false,
  label,
  "aria-label": ariaLabel,
  copyable = true,
  onCopy,
  copyValue,
  wrap = false,
  size,
  disabled = false,
  className,
}: KeyRevealProps) {
  const shape = useShape();
  const compact = useSize(size).variant === "compact";
  const reducedMotion = useReducedMotion();
  const labelId = useId();

  const controlled = revealed !== undefined;
  const [internal, setInternal] = useState(defaultRevealed);
  const [fetched, setFetched] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<keyof typeof ERRORS | null>(null);
  const [copied, setCopied] = useState(false);
  const [resolved, setResolved] = useState<number | null>(null);
  /** Bumped on hide and unmount so late responses are dropped. */
  const request = useRef(0);

  const open = controlled ? revealed : internal;
  const text = value ?? fetched;
  const shown = open && text !== null;

  const setOpen = (next: boolean) => {
    if (!controlled) setInternal(next);
    onRevealedChange?.(next);
  };

  // A parent hiding a controlled row must also drop the fetched secret.
  useEffect(() => {
    if (controlled && !revealed && fetched !== null) setFetched(null);
  }, [controlled, revealed, fetched]);

  useEffect(
    () => () => {
      request.current++;
    },
    []
  );

  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(false), COPIED_MS);
    return () => clearTimeout(t);
  }, [copied]);

  const wasShown = useRef(shown);
  const length = text?.length ?? 0;
  useLayoutEffect(() => {
    const appeared = shown && !wasShown.current;
    wasShown.current = shown;
    if (!appeared || reducedMotion || length > REVEAL_LIMIT) return;
    const startedAt = performance.now();
    setResolved(0);
    const timer = setInterval(() => {
      const t = (performance.now() - startedAt) / REVEAL_MS;
      if (t >= 1) {
        clearInterval(timer);
        setResolved(null);
      } else {
        setResolved(Math.floor(t * length));
      }
    }, 16);
    return () => {
      clearInterval(timer);
      setResolved(null);
    };
    // Runs on the hidden-to-shown edge only.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shown]);

  const hide = () => {
    request.current++;
    setPending(false);
    setFetched(null);
    setError(null);
    setOpen(false);
  };

  const show = async () => {
    setError(null);
    if (value !== undefined || !onReveal) {
      setOpen(true);
      return;
    }
    const id = ++request.current;
    setPending(true);
    try {
      const result = await onReveal();
      if (id !== request.current) return;
      if (typeof result === "string") setFetched(result);
      setOpen(true);
    } catch {
      if (id === request.current) setError("reveal");
    } finally {
      if (id === request.current) setPending(false);
    }
  };

  const copy = async () => {
    setError(null);
    const clipboard = navigator.clipboard as Clipboard | undefined;
    let sourceFailed = false;
    try {
      let ok: boolean;
      if (!copyValue) {
        if (text === null) return;
        ok = await copyText(text);
      } else {
        const source = Promise.resolve()
          .then(copyValue)
          .catch((cause: unknown) => {
            sourceFailed = true;
            throw cause;
          });
        if (typeof ClipboardItem !== "undefined" && clipboard?.write) {
          // WebKit only allows a write started inside the click, so hand it the
          // pending value instead of awaiting it first.
          const blob = source.then((s) => new Blob([s], { type: "text/plain" }));
          blob.catch(() => {});
          ok = await clipboard.write([new ClipboardItem({ "text/plain": blob })]).then(
            () => true,
            async () => copyText(await source)
          );
        } else {
          ok = await copyText(await source);
        }
      }
      if (!ok) {
        setError("blocked");
        return;
      }
      setCopied(true);
      onCopy?.();
    } catch {
      setError(sourceFailed ? "copy" : "blocked");
    }
  };

  const name = ariaLabel ?? label ?? "value";
  const canCopy = copyable && (!!copyValue || value !== undefined || shown);
  const canShow = value !== undefined || !!onReveal || !!onRevealedChange;
  const expanded = shown || pending;
  const display =
    shown && resolved !== null
      ? text.slice(0, resolved) + "•".repeat(text.length - resolved)
      : text;
  const action = compact ? "size-6" : undefined;

  return (
    <div
      role={label ? "group" : undefined}
      aria-labelledby={label ? labelId : undefined}
      className={cn("min-w-0 space-y-1.5", className)}
    >
      {label ? (
        <div id={labelId} className="text-caption font-medium text-muted-foreground">
          {label}
        </div>
      ) : null}
      <div
        className={cn(
          "flex min-w-0 items-center gap-1 border border-border bg-surface/60 pr-1",
          compact ? "min-h-7 pl-2 py-px" : "min-h-9 pl-3 py-[3px]",
          disabled && "opacity-50",
          shape.input
        )}
      >
        <code
          className={cn(
            "min-w-0 flex-1 font-mono text-caption text-foreground",
            shown ? "select-text" : "select-none",
            wrap ? "py-0.5 break-all whitespace-pre-wrap" : "overflow-x-auto py-0.5 whitespace-pre"
          )}
        >
          {shown ? (
            display
          ) : (
            <>
              <span aria-hidden>{MASK}</span>
              <span className="sr-only">Hidden</span>
            </>
          )}
        </code>
        {canShow && (
          <Button
            type="button"
            variant="ghost"
            size="icon-compact"
            className={cn("shrink-0 self-start", action)}
            disabled={disabled}
            aria-busy={pending || undefined}
            aria-label={`${expanded ? "Hide" : "Show"} ${name}`}
            onClick={() => (expanded ? hide() : void show())}
          >
            {pending ? (
              <LoaderCircle aria-hidden className="animate-spin motion-reduce:animate-none" />
            ) : shown ? (
              <EyeOff aria-hidden />
            ) : (
              <Eye aria-hidden />
            )}
          </Button>
        )}
        {canCopy && (
          <Button
            type="button"
            variant="ghost"
            size="icon-compact"
            className={cn("shrink-0 self-start", action)}
            disabled={disabled}
            aria-label={`Copy ${name}`}
            onClick={() => void copy()}
          >
            {copied ? <Check aria-hidden className="text-ok-text" /> : <Copy aria-hidden />}
          </Button>
        )}
      </div>
      <span role="status" className="sr-only">
        {copied ? "Copied" : ""}
      </span>
      {error ? (
        <p role="alert" className="text-caption text-fail-text">
          {ERRORS[error]}
        </p>
      ) : null}
    </div>
  );
}

export { KeyReveal };
export type { KeyRevealProps };
