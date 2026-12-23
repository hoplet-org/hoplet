"use client";

import {
  Fragment,
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type InputHTMLAttributes,
} from "react";
import { motion } from "motion/react";
import { cn } from "../lib/utils";
import { useShape } from "../lib/shape-context";
import { spring } from "../lib/springs";

interface CodeSlotsProps
  extends Omit<
    InputHTMLAttributes<HTMLInputElement>,
    "value" | "defaultValue" | "onChange" | "size" | "type" | "maxLength" | "pattern"
  > {
  length?: number;
  /** Draws a separator every N slots. Never part of the value. */
  groupSize?: number;
  mode?: "numeric" | "alphanumeric";
  value?: string;
  defaultValue?: string;
  /** Receives the raw code. */
  onChange?: (value: string) => void;
  /** Fires each time the code becomes complete. */
  onComplete?: (value: string) => void;
  invalid?: boolean;
}

function clean(raw: string, mode: "numeric" | "alphanumeric") {
  return mode === "numeric"
    ? raw.replace(/[^0-9]/g, "")
    : raw.replace(/[^0-9a-z]/gi, "").toUpperCase();
}

const CodeSlots = forwardRef<HTMLInputElement, CodeSlotsProps>(function CodeSlots(
  {
    length = 6,
    groupSize,
    mode = "numeric",
    value,
    defaultValue = "",
    onChange,
    onComplete,
    invalid,
    disabled,
    required,
    className,
    "aria-invalid": ariaInvalid,
    onFocus,
    onBlur,
    onClick,
    onKeyDown,
    onPaste,
    onSelect,
    ...props
  },
  ref
) {
  const shape = useShape();
  const inputRef = useRef<HTMLInputElement>(null);
  useImperativeHandle(ref, () => inputRef.current as HTMLInputElement, []);
  const slots = useRef<(HTMLSpanElement | null)[]>([]);
  const composing = useRef(false);

  const normalise = (raw: string) => clean(raw, mode).slice(0, length);
  const [initial] = useState(() => normalise(value ?? defaultValue));
  const [inner, setInner] = useState(initial);
  const [draft, setDraft] = useState<string | null>(null);
  const [, setRevision] = useState(0);
  const [focused, setFocused] = useState(false);
  const [selection, setSelection] = useState<[number, number]>([0, 0]);

  const code = value !== undefined ? normalise(value) : inner;
  const shownCode = draft ?? code;
  const isInvalid = invalid || ariaInvalid === true || ariaInvalid === "true";

  // The input is uncontrolled in React's eyes so sanitising and IME never fight
  // the caret; this puts the accepted code back after every render.
  useLayoutEffect(() => {
    const input = inputRef.current;
    if (input && !composing.current && input.value !== code) input.value = code;
  });

  /** Selects the character at `index`, or places the caret after the last one. */
  const select = useCallback((index: number) => {
    const input = inputRef.current;
    if (!input) return;
    const n = input.value.length;
    let at = Math.max(0, Math.min(index, n));
    if (at === length) at = length - 1;
    const end = at < n ? at + 1 : at;
    input.setSelectionRange(at, end);
    setSelection([at, end]);
  }, [length]);

  const commit = (next: string) => {
    setRevision((r) => r + 1);
    if (next === code) return;
    if (value === undefined) setInner(next);
    onChange?.(next);
  };

  const accept = () => {
    const input = inputRef.current;
    if (!input) return;
    const raw = input.value;
    const caret = normalise(raw.slice(0, input.selectionStart ?? raw.length)).length;
    const next = normalise(raw);
    if (raw !== next) input.value = next;
    commit(next);
    select(caret);
  };

  const completed = useRef<string | null>(initial.length === length ? initial : null);
  const onCompleteRef = useRef(onComplete);
  onCompleteRef.current = onComplete;
  useEffect(() => {
    if (code.length < length) {
      completed.current = null;
    } else if (completed.current !== code) {
      completed.current = code;
      onCompleteRef.current?.(code);
    }
  }, [code, length]);

  const initialRef = useRef(initial);
  useEffect(() => {
    const form = inputRef.current?.form;
    if (!form || value !== undefined) return;
    const reset = (e: Event) => {
      if (!e.defaultPrevented) setInner(initialRef.current);
    };
    form.addEventListener("reset", reset);
    return () => form.removeEventListener("reset", reset);
  }, [value]);

  return (
    <div
      className={cn(
        "relative inline-flex max-w-full items-center gap-1",
        disabled && "opacity-50",
        className
      )}
    >
      {Array.from({ length }, (_, i) => {
        const char = shownCode[i];
        const [start, end] = selection;
        const active =
          focused && (end > start ? i >= start && i < end : i === Math.min(start, length - 1));
        return (
          <Fragment key={i}>
            {groupSize && i > 0 && i % groupSize === 0 ? (
              <span aria-hidden className="h-px w-2 shrink-0 bg-muted-foreground" />
            ) : null}
            <span
              ref={(node) => {
                slots.current[i] = node;
              }}
              aria-hidden
              className={cn(
                "flex h-11 w-9 min-w-0 shrink items-center justify-center border border-input bg-card/70 font-mono text-subtitle text-foreground tabular-nums",
                shape.input,
                isInvalid && "border-fail ring-1 ring-fail",
                active && "ring-2 ring-[color:var(--focus-ring)]",
                active && !isInvalid && "border-[color:var(--focus-ring)]"
              )}
            >
              {char ? (
                <motion.span
                  key={char}
                  initial={{ opacity: 0, scale: 0.6 }}
                  animate={{ opacity: 1, scale: 1 }}
                  transition={spring.moderate}
                >
                  {char}
                </motion.span>
              ) : active ? (
                <span className="h-5 w-px bg-foreground" />
              ) : null}
            </span>
          </Fragment>
        );
      })}
      <input
        autoComplete="one-time-code"
        autoCapitalize={mode === "numeric" ? "off" : "characters"}
        autoCorrect="off"
        spellCheck={false}
        inputMode={mode === "numeric" ? "numeric" : "text"}
        {...props}
        ref={inputRef}
        type="text"
        defaultValue={initial}
        disabled={disabled}
        required={required}
        pattern={required ? `.{${length}}` : undefined}
        title={required ? `Enter all ${length} characters` : props.title}
        aria-invalid={isInvalid || undefined}
        className="absolute inset-0 z-10 h-full w-full min-w-0 cursor-text text-base opacity-[0.01] disabled:cursor-default"
        onChange={() => {
          if (composing.current) setDraft(normalise(inputRef.current?.value ?? ""));
          else accept();
        }}
        onCompositionStart={() => {
          composing.current = true;
        }}
        onCompositionEnd={() => {
          composing.current = false;
          setDraft(null);
          accept();
        }}
        onPaste={(e) => {
          onPaste?.(e);
          if (e.defaultPrevented || e.currentTarget.readOnly) return;
          e.preventDefault();
          const pasted = clean(e.clipboardData.getData("text"), mode);
          if (!pasted) return;
          const input = e.currentTarget;
          // A whole code replaces whatever is there.
          const whole = pasted.length >= length;
          const from = whole ? 0 : (input.selectionStart ?? input.value.length);
          const to = whole ? input.value.length : (input.selectionEnd ?? from);
          const next = normalise(input.value.slice(0, from) + pasted + input.value.slice(to));
          input.value = next;
          commit(next);
          select(from + pasted.length);
        }}
        onKeyDown={(e) => {
          onKeyDown?.(e);
          if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || composing.current) return;
          // A rejected character would otherwise replace the selected digit
          // and then be stripped, deleting it.
          if (e.key.length === 1 && !clean(e.key, mode)) {
            e.preventDefault();
            return;
          }
          if (e.shiftKey) return;
          const input = e.currentTarget;
          const from = input.selectionStart ?? 0;
          const to = input.selectionEnd ?? from;
          let target: number;
          if (e.key === "ArrowLeft") target = from - 1;
          else if (e.key === "ArrowRight") target = from + 1;
          else if (e.key === "Home") target = 0;
          else if (e.key === "End") target = input.value.length;
          else if (e.key === "Backspace" && to - from === 1 && !input.readOnly) {
            const last = to === input.value.length;
            const next = input.value.slice(0, from) + input.value.slice(to);
            input.value = next;
            commit(next);
            target = last ? next.length : from - 1;
          } else return;
          e.preventDefault();
          select(target);
        }}
        onSelect={(e) => {
          onSelect?.(e);
          if (composing.current) return;
          const from = e.currentTarget.selectionStart ?? 0;
          const to = e.currentTarget.selectionEnd ?? from;
          if (from === to) select(from);
          else setSelection([from, to]);
        }}
        onClick={(e) => {
          onClick?.(e);
          // The hidden text does not line up with the slots, so map by position.
          let index = 0;
          slots.current.slice(0, length).forEach((slot, i) => {
            if (slot && e.clientX >= slot.getBoundingClientRect().left) index = i;
          });
          if (e.detail > 0) select(index);
        }}
        onFocus={(e) => {
          onFocus?.(e);
          setFocused(true);
          select(e.currentTarget.value.length);
        }}
        onBlur={(e) => {
          onBlur?.(e);
          setFocused(false);
        }}
      />
    </div>
  );
});

export { CodeSlots };
export type { CodeSlotsProps };
